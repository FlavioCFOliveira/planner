//! `SchemaMigrator` against MariaDB 11.8 (testing.md Integration tests, Migrations;
//! database-schema.md Schema versioning; D16, D20, D21, D22, D26, D27).
//!
//! The ordering of migrations and databases, the refusal decisions and the migration log are
//! the Maintenance unit's (sprint 5). These tests drive the migrator's single operations in the
//! order the specification gives, and compare schemas through `information_schema`.

mod schema_support;

use planner_data::error::DataError;
use planner_data::migrator::{
    ISchemaMigrator, MigrationKind, MigrationStatus, SchemaState, SchemaTarget, StepKind,
    VersionedSchema,
};
use planner_data::provisioner::IProjectProvisioner;
use planner_data_mariadb::catalogue::{
    CENTRAL_CATALOGUE, CENTRAL_SCHEMA_VERSION, PROJECT_CATALOGUE, PROJECT_SCHEMA_VERSION,
    RenderContext, Step,
};
use planner_data_mariadb::migrator::SchemaMigrator;
use planner_domain::time::UtcDateTime;
use planner_testkit::mariadb::{DbSet, TestMariaDb};
use schema_support::{
    config, connect, exec, finish_migration, migrate_from, migrator, project,
    project_at_version_zero, provisioner, root, run_steps, scalar, schema_dump, sessions_of,
    setup_central, steps_of, table_grants,
};
use sqlx::mysql::MySqlConnection;

/// The `information_schema` dump of `planner` on `set`.
async fn central_dump(set: &DbSet) -> Vec<String> {
    let mut root = root(set).await;
    schema_dump(&mut root, "planner", &set.runtime.user).await
}

/// The `schema_version` row and history of `target`; panics when it is not versioned.
async fn versioned(migrator: &SchemaMigrator, target: &SchemaTarget) -> VersionedSchema {
    match migrator.inspect(target).await.expect("inspect") {
        SchemaState::Versioned(schema) => schema,
        other => panic!("{target:?} is not versioned: {other:?}"),
    }
}

/// Runs the statements of step `step` of migration 1 of `target` directly on the migration
/// account, without touching `schema_version`: a crash after the statement and before the
/// counter update.
async fn run_statement_only(set: &DbSet, target: &SchemaTarget, step: &Step) {
    let context =
        RenderContext::new(target, &set.runtime.user, &set.account_host).expect("valid account");
    let mut migration = connect(set, &set.migration).await;
    for statement in step.render(&context).expect("renders") {
        exec(&mut migration, &statement).await;
    }
}

/// Index of the DML step of project migration 1 (the `project_settings` row).
fn project_dml_step() -> u16 {
    let index = PROJECT_CATALOGUE[0]
        .steps
        .iter()
        .position(|step| matches!(step, Step::Dml { .. }))
        .expect("project migration 1 has a DML step");
    u16::try_from(index).expect("fits")
}

#[tokio::test]
async fn close_ends_the_migration_session_and_every_later_operation_fails() {
    // architecture.md Startup sequence step 6; database-schema.md Privileges: the migration
    // connection is closed before requests are accepted.
    let set = TestMariaDb::fresh_set().await;
    let mut root = root(&set).await;
    let user = set.migration.user.clone();
    let migrator = migrator(&config(&set));
    setup_central(&migrator).await;
    assert_eq!(
        sessions_of_open(&mut root, &user).await,
        1,
        "open before the close"
    );

    migrator.close().await.expect("close");
    assert_eq!(
        sessions_of(&mut root, &user).await,
        0,
        "no session after the close"
    );
    assert!(migrator.inspect(&SchemaTarget::Central).await.is_err());
    assert!(migrator.bootstrap(UtcDateTime::now()).await.is_err());
    let step = migrator
        .run_step(&SchemaTarget::Central, 1, 0, UtcDateTime::now())
        .await
        .expect_err("run_step after the close");
    assert!(step.statement.is_empty() && step.db_error_code.is_none());
    migrator.close().await.expect("a second close succeeds");
}

#[tokio::test]
async fn migration_session_opens_at_the_first_operation_not_at_construction() {
    // architecture.md Startup sequence: the migration connection opens at step 3, after the
    // instance guard of step 2, so construction (the Container) opens none; step 6 closes it.
    let set = TestMariaDb::fresh_set().await;
    let mut root = root(&set).await;
    let user = set.migration.user.clone();
    let lazy = migrator(&config(&set));
    assert_eq!(
        sessions_of_open(&mut root, &user).await,
        0,
        "no session after construction"
    );
    lazy.inspect(&SchemaTarget::Central)
        .await
        .expect("first operation");
    assert_eq!(
        sessions_of_open(&mut root, &user).await,
        1,
        "one session after the first operation"
    );
    lazy.close().await.expect("close");
    assert_eq!(
        sessions_of(&mut root, &user).await,
        0,
        "no session after the close"
    );

    // A close before any operation opens nothing and succeeds; later operations fail.
    let unused = migrator(&config(&set));
    unused.close().await.expect("close before any operation");
    assert_eq!(sessions_of_open(&mut root, &user).await, 0);
    assert!(unused.inspect(&SchemaTarget::Central).await.is_err());
    assert_eq!(
        sessions_of_open(&mut root, &user).await,
        0,
        "an operation after the close opens no session"
    );
}

/// The sessions of `user` now, without waiting for them to settle.
async fn sessions_of_open(root: &mut MySqlConnection, user: &str) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM information_schema.PROCESSLIST WHERE USER = ?")
        .bind(user)
        .fetch_one(&mut *root)
        .await
        .expect("count PROCESSLIST sessions")
}

#[tokio::test]
async fn initial_setup_runs_the_migrations_and_records_migration_rows() {
    let set = TestMariaDb::fresh_set().await;
    let migrator = migrator(&config(&set));
    let central = SchemaTarget::Central;

    assert_eq!(
        migrator.inspect(&central).await.expect("inspect"),
        SchemaState::Empty
    );
    let at = UtcDateTime::now();
    migrator.bootstrap(at).await.expect("bootstrap");
    let schema = versioned(&migrator, &central).await;
    assert_eq!((schema.version, schema.step), (0, 0));
    assert_eq!(schema.applieddt, at);
    assert_eq!(schema.history, vec![]);

    migrate_from(&migrator, &central, 0).await;
    let schema = versioned(&migrator, &central).await;
    assert_eq!((schema.version, schema.step), (CENTRAL_SCHEMA_VERSION, 0));
    assert_eq!(schema.history.len(), CENTRAL_CATALOGUE.len());
    for (row, entry) in schema.history.iter().zip(CENTRAL_CATALOGUE) {
        assert_eq!(row.version, entry.number);
        assert_eq!(row.name, entry.name);
        assert_eq!(row.app_version, entry.app_version);
        assert_eq!(row.checksum, entry.checksum());
        assert_eq!(row.kind, MigrationKind::Migration, "no baseline row (D26)");
        assert_eq!(row.status, MigrationStatus::Applied);
        assert_eq!(row.attempts, 1);
        assert!(row.finishdt.is_some());
        assert_eq!(row.last_error, None);
    }
    let mut root = root(&set).await;
    let baselines = scalar(
        &mut root,
        "SELECT COUNT(*) FROM planner.schema_migrations WHERE kind = 'baseline'",
    )
    .await;
    assert_eq!(baselines, 0);
    // The migrations created every central table besides the two bookkeeping tables:
    // migration 1 seven, migration 2 dropped `token_grants` and added `refresh_credentials`
    // and `auth_codes` (database-schema.md, Central migration 2).
    let tables = scalar(
        &mut root,
        "SELECT COUNT(*) FROM information_schema.TABLES WHERE TABLE_SCHEMA = 'planner'",
    )
    .await;
    assert_eq!(tables, 10);
}

#[tokio::test]
async fn central_run_resumed_after_each_step_ends_at_the_uninterrupted_schema() {
    let reference = {
        let set = TestMariaDb::fresh_set().await;
        setup_central(&migrator(&config(&set))).await;
        central_dump(&set).await
    };
    let central = SchemaTarget::Central;
    for migration in CENTRAL_CATALOGUE {
        let number = migration.number;
        let index = usize::from(number - 1);
        let steps = u16::try_from(migration.steps.len()).expect("fits");
        for k in 0..=steps {
            // Variant a: stop after k steps; variant b (DDL, GRANT and REVOKE steps): also run the
            // statement of step k without its counter update, as a crash between the two would
            // leave it. A DML step runs with its counter update in one transaction (D20).
            let crash_leaves_statement =
                k < steps && !matches!(migration.steps[usize::from(k)], Step::Dml { .. });
            let variants: &[bool] = if crash_leaves_statement {
                &[false, true]
            } else {
                &[false]
            };
            for &statement_ran in variants {
                let set = TestMariaDb::fresh_set().await;
                let config = config(&set);
                let first = migrator(&config);
                first
                    .bootstrap(UtcDateTime::now())
                    .await
                    .expect("bootstrap");
                for earlier in 1..number {
                    finish_migration(&first, &central, earlier, 0).await;
                }
                run_steps(&first, &central, number, 0, k).await;
                first.close().await.expect("close");
                if statement_ran {
                    run_statement_only(&set, &central, &migration.steps[usize::from(k)]).await;
                }

                let second = migrator(&config);
                let schema = versioned(&second, &central).await;
                assert_eq!((schema.version, schema.step), (number - 1, k));
                assert_eq!(schema.history[index].status, MigrationStatus::Running);
                finish_migration(&second, &central, number, k).await;
                let schema = versioned(&second, &central).await;
                assert_eq!((schema.version, schema.step), (number, 0));
                assert_eq!(schema.history[index].attempts, 2);
                assert_eq!(schema.history[index].status, MigrationStatus::Applied);
                migrate_from(&second, &central, number).await;
                second.close().await.expect("close");
                assert_eq!(
                    central_dump(&set).await,
                    reference,
                    "migration {number} resumed at step {k} (statement ran: {statement_ran})"
                );
            }
        }
    }
}

/// Central migration 2 `cli_login` on a database at version 1 holding a token with a grant:
/// the token is revoked, filled with `kind` `login`, `refresheddt` = `access_expiresdt` =
/// `issueddt`, and `token_grants` is gone with its grant (database-schema.md, Central migration
/// 2; D29; TOQ-048).
#[tokio::test]
async fn migration_2_revokes_the_tokens_issued_with_grants() {
    let set = TestMariaDb::fresh_set().await;
    let migrator = migrator(&config(&set));
    let central = SchemaTarget::Central;
    migrator
        .bootstrap(UtcDateTime::now())
        .await
        .expect("bootstrap");
    finish_migration(&migrator, &central, 1, 0).await;
    let mut root = root(&set).await;
    for sql in [
        "INSERT INTO planner.users (id, idp_subject) VALUES (1, 'u')",
        "INSERT INTO planner.projects (id, name, state) VALUES (1, 'p', 'active')",
        "INSERT INTO planner.tokens (id, user_id, secret_hash, deviceid, issueddt, expiresdt) \
         VALUES (1, 1, UNHEX(SHA2('t', 256)), 'AbCdEfGhIjKlMnOpQrStUv12', \
         '2026-01-01 00:00:00', '2026-02-01 00:00:00')",
        "INSERT INTO planner.token_grants (token_id, project_id, level) VALUES (1, 1, 'read')",
    ] {
        exec(&mut root, sql).await;
    }
    finish_migration(&migrator, &central, 2, 0).await;
    let schema = versioned(&migrator, &central).await;
    assert_eq!((schema.version, schema.step), (2, 0));
    assert_eq!(
        scalar(
            &mut root,
            "SELECT COUNT(*) FROM planner.tokens WHERE id = 1 AND revoked = 1 \
             AND kind = 'login' AND refresheddt = issueddt AND access_expiresdt = issueddt \
             AND access_hash = UNHEX(SHA2('t', 256))",
        )
        .await,
        1
    );
    assert_eq!(
        scalar(
            &mut root,
            "SELECT COUNT(*) FROM information_schema.TABLES \
             WHERE TABLE_SCHEMA = 'planner' AND TABLE_NAME = 'token_grants'",
        )
        .await,
        0
    );
    // The runtime account's grant on the dropped table was revoked, not left behind.
    assert_eq!(
        scalar(
            &mut root,
            "SELECT COUNT(*) FROM mysql.tables_priv \
             WHERE Db = 'planner' AND Table_name = 'token_grants'",
        )
        .await,
        0
    );
    migrator.close().await.expect("close");
}

/// Central migration 2 re-run after its REVOKE step ran but before its counter moved (a crash
/// between the two): the second REVOKE meets MariaDB error 1147 (the grant is already gone),
/// which the REVOKE step kind counts as success, and the migration completes with no runtime
/// grant on `token_grants` (database-schema.md, Step kinds, Central migration 2; TOQ-049).
#[tokio::test]
async fn migration_2_rerun_after_its_revoke_step_ran() {
    let set = TestMariaDb::fresh_set().await;
    let config = config(&set);
    let central = SchemaTarget::Central;
    let revoke = CENTRAL_CATALOGUE[1]
        .steps
        .iter()
        .position(|step| matches!(step, Step::Revoke { .. }))
        .expect("migration 2 has a REVOKE step");
    let revoke_k = u16::try_from(revoke).expect("fits");
    let first = migrator(&config);
    first
        .bootstrap(UtcDateTime::now())
        .await
        .expect("bootstrap");
    finish_migration(&first, &central, 1, 0).await;
    let mut root = root(&set).await;
    let grant_rows = "SELECT COUNT(*) FROM mysql.tables_priv \
                      WHERE Db = 'planner' AND Table_name = 'token_grants'";
    assert_eq!(
        scalar(&mut root, grant_rows).await,
        1,
        "migration 1 granted it"
    );
    run_steps(&first, &central, 2, 0, revoke_k).await;
    first.close().await.expect("close");
    // The REVOKE statement runs, its counter update does not.
    run_statement_only(&set, &central, &CENTRAL_CATALOGUE[1].steps[revoke]).await;
    assert_eq!(scalar(&mut root, grant_rows).await, 0);

    let second = migrator(&config);
    let schema = versioned(&second, &central).await;
    assert_eq!((schema.version, schema.step), (1, revoke_k));
    finish_migration(&second, &central, 2, revoke_k).await;
    let schema = versioned(&second, &central).await;
    assert_eq!((schema.version, schema.step), (2, 0));
    assert_eq!(schema.history[1].status, MigrationStatus::Applied);
    second.close().await.expect("close");
    assert_eq!(scalar(&mut root, grant_rows).await, 0);
    let grants = table_grants(&mut root, "planner", &set.runtime.user).await;
    assert_eq!(grants.len(), 9, "{grants:#?}");
}

#[tokio::test]
async fn project_run_resumed_after_each_step_ends_at_the_uninterrupted_schema() {
    let set = TestMariaDb::fresh_set().await;
    let config = config(&set);
    let central_migrator = migrator(&config);
    setup_central(&central_migrator).await;
    central_migrator.close().await.expect("close");
    let mut migration_account = connect(&set, &set.migration).await;
    let mut root = root(&set).await;

    project_at_version_zero(&mut migration_account, "reference").await;
    let reference_target = SchemaTarget::Project(project("reference"));
    let reference_migrator = migrator(&config);
    migrate_from(&reference_migrator, &reference_target, 0).await;
    reference_migrator.close().await.expect("close");
    let reference = schema_dump(&mut root, "planner_reference", &set.runtime.user).await;

    for migration in PROJECT_CATALOGUE {
        let number = migration.number;
        let steps = u16::try_from(migration.steps.len()).expect("fits");
        for k in 0..=steps {
            // As the central test: a crash between a DDL, GRANT or REVOKE statement and its
            // counter update can leave the statement run; a DML step commits with its counter.
            let crash_leaves_statement =
                k < steps && !matches!(migration.steps[usize::from(k)], Step::Dml { .. });
            let variants: &[bool] = if crash_leaves_statement {
                &[false, true]
            } else {
                &[false]
            };
            for &statement_ran in variants {
                let name = format!("r{number}_{k}_{}", u8::from(statement_ran));
                let target = SchemaTarget::Project(project(&name));
                project_at_version_zero(&mut migration_account, &name).await;
                let first = migrator(&config);
                for earlier in 1..number {
                    finish_migration(&first, &target, earlier, 0).await;
                }
                run_steps(&first, &target, number, 0, k).await;
                first.close().await.expect("close");
                if statement_ran {
                    run_statement_only(&set, &target, &migration.steps[usize::from(k)]).await;
                }

                let second = migrator(&config);
                let schema = versioned(&second, &target).await;
                assert_eq!((schema.version, schema.step), (number - 1, k));
                finish_migration(&second, &target, number, k).await;
                let schema = versioned(&second, &target).await;
                assert_eq!((schema.version, schema.step), (number, 0));
                migrate_from(&second, &target, number).await;
                second.close().await.expect("close");

                let database = format!("planner_{name}");
                assert_eq!(
                    schema_dump(&mut root, &database, &set.runtime.user).await,
                    reference,
                    "migration {number} resumed at step {k} (statement ran: {statement_ran})"
                );
                let settings = scalar(
                    &mut root,
                    &format!("SELECT COUNT(*) FROM `{database}`.`project_settings` WHERE id = 1"),
                )
                .await;
                assert_eq!(settings, 1, "{database}");
            }
        }
    }
}

#[tokio::test]
async fn failing_dml_step_leaves_data_and_step_unchanged_and_is_recorded() {
    let set = TestMariaDb::fresh_set().await;
    let config = config(&set);
    let migrator = migrator(&config);
    setup_central(&migrator).await;
    let mut migration = connect(&set, &set.migration).await;
    project_at_version_zero(&mut migration, "fail").await;
    let target = SchemaTarget::Project(project("fail"));
    let dml = project_dml_step();

    // Steps before the DML step, then a column the DML step does not fill: its INSERT fails
    // under STRICT_TRANS_TABLES with 1364.
    run_steps(&migrator, &target, 1, 0, dml).await;
    exec(
        &mut migration,
        "ALTER TABLE `planner_fail`.`project_settings` ADD COLUMN extra INT NOT NULL",
    )
    .await;

    let error = migrator
        .run_step(&target, 1, dml, UtcDateTime::now())
        .await
        .expect_err("the DML step fails");
    // The fields the data layer gives to `migration_failed` (operations.md Migration log).
    let Step::Dml { statements } = PROJECT_CATALOGUE[0].steps[usize::from(dml)] else {
        unreachable!("project_dml_step returns a DML step");
    };
    assert_eq!(error.database, target);
    assert_eq!(error.migration, 1);
    assert_eq!(error.step, dml);
    assert_eq!(error.step_kind, Some(StepKind::Dml));
    assert_eq!(error.statement, statements[0].replace("{project}", "fail"));
    assert_eq!(error.db_error_code, Some(1364));
    assert_eq!(error.sqlstate.as_deref(), Some("HY000"));
    assert!(error.message.contains("extra"), "{}", error.message);

    // D20: no data written, `step` unchanged.
    let mut root = root(&set).await;
    let rows = scalar(
        &mut root,
        "SELECT COUNT(*) FROM `planner_fail`.`project_settings`",
    )
    .await;
    assert_eq!(rows, 0);
    let schema = versioned(&migrator, &target).await;
    assert_eq!((schema.version, schema.step), (0, dml));
    assert_eq!(schema.history[0].status, MigrationStatus::Running);
    assert_eq!(schema.history[0].attempts, 1);

    // D21: failed with the summary, then a resumed attempt that succeeds.
    let summary = format!(
        "{} {} step {}: {}",
        error.db_error_code.unwrap_or_default(),
        error.sqlstate.as_deref().unwrap_or_default(),
        error.step,
        error.message
    );
    migrator
        .record_failure(&target, 1, &summary)
        .await
        .expect("record_failure");
    let row = &versioned(&migrator, &target).await.history[0];
    assert_eq!(row.status, MigrationStatus::Failed);
    assert_eq!(row.last_error.as_deref(), Some(summary.as_str()));
    assert_eq!(row.attempts, 1);
    assert_eq!(row.finishdt, None);

    exec(
        &mut migration,
        "ALTER TABLE `planner_fail`.`project_settings` DROP COLUMN extra",
    )
    .await;
    migrator
        .start_migration(&target, 1, UtcDateTime::now())
        .await
        .expect("start_migration");
    let row = &versioned(&migrator, &target).await.history[0];
    assert_eq!(row.status, MigrationStatus::Running);
    assert_eq!(row.attempts, 2);
    for step in dml..steps_of(&migrator, &target, 1) {
        migrator
            .run_step(&target, 1, step, UtcDateTime::now())
            .await
            .unwrap_or_else(|error| panic!("run_step {step}: {error}"));
    }
    migrator
        .complete_migration(&target, 1, UtcDateTime::now())
        .await
        .expect("complete_migration");
    let schema = versioned(&migrator, &target).await;
    assert_eq!((schema.version, schema.step), (1, 0));
    let row = &schema.history[0];
    assert_eq!(row.status, MigrationStatus::Applied);
    assert_eq!(row.attempts, 2);
    assert!(row.finishdt.is_some());
    assert_eq!(row.kind, MigrationKind::Migration);
    let rows = scalar(
        &mut root,
        "SELECT COUNT(*) FROM `planner_fail`.`project_settings` WHERE id = 1",
    )
    .await;
    assert_eq!(rows, 1);
}

#[tokio::test]
async fn dml_step_is_rolled_back_when_its_counter_update_fails() {
    // D20: the data statements and the counter commit together or not at all. The counter
    // update is made to miss by moving `step` back, so the INSERT that succeeded must be
    // rolled back.
    let set = TestMariaDb::fresh_set().await;
    let config = config(&set);
    let migrator = migrator(&config);
    setup_central(&migrator).await;
    let mut migration = connect(&set, &set.migration).await;
    project_at_version_zero(&mut migration, "atomic").await;
    let target = SchemaTarget::Project(project("atomic"));
    let dml = project_dml_step();
    run_steps(&migrator, &target, 1, 0, dml).await;
    exec(
        &mut migration,
        "UPDATE `planner_atomic`.`schema_version` SET step = step - 1",
    )
    .await;

    let error = migrator
        .run_step(&target, 1, dml, UtcDateTime::now())
        .await
        .expect_err("the counter update misses");
    assert_eq!(error.step_kind, Some(StepKind::Dml));
    assert_eq!(error.db_error_code, None);
    assert!(
        error.statement.contains("schema_version"),
        "{}",
        error.statement
    );
    let mut root = root(&set).await;
    let rows = scalar(
        &mut root,
        "SELECT COUNT(*) FROM `planner_atomic`.`project_settings`",
    )
    .await;
    assert_eq!(rows, 0, "the INSERT was not rolled back");
    let schema = versioned(&migrator, &target).await;
    assert_eq!(schema.step, dml - 1);
}

#[tokio::test]
async fn interrupted_bootstrap_is_completed_and_ends_at_the_uninterrupted_schema() {
    let (reference, reference_history) = {
        let set = TestMariaDb::fresh_set().await;
        let migrator = migrator(&config(&set));
        setup_central(&migrator).await;
        let history = versioned(&migrator, &SchemaTarget::Central).await.history;
        (central_dump(&set).await, history)
    };
    // Each state a crash during the bootstrap can leave (D26), as statements that bring a
    // completed bootstrap back to it; the last one is a crash after the bootstrap's last action.
    let states: [(&str, &[&str], bool); 4] = [
        (
            "only schema_version",
            &[
                "DROP TABLE planner.schema_migrations",
                "DELETE FROM planner.schema_version",
            ],
            true,
        ),
        (
            "only schema_migrations",
            &["DROP TABLE planner.schema_version"],
            true,
        ),
        (
            "both tables, no schema_version row",
            &["DELETE FROM planner.schema_version"],
            true,
        ),
        ("bootstrap row written, no migration started", &[], false),
    ];
    let central = SchemaTarget::Central;
    for (label, statements, in_progress) in states {
        let set = TestMariaDb::fresh_set().await;
        let config = config(&set);
        let first = migrator(&config);
        first
            .bootstrap(UtcDateTime::now())
            .await
            .expect("bootstrap");
        first.close().await.expect("close");
        let mut migration = connect(&set, &set.migration).await;
        for statement in statements {
            exec(&mut migration, statement).await;
        }

        let second = migrator(&config);
        let state = second.inspect(&central).await.expect("inspect");
        if in_progress {
            assert_eq!(state, SchemaState::BootstrapInProgress, "{label}");
        } else {
            assert!(matches!(state, SchemaState::Versioned(_)), "{label}");
        }
        second
            .bootstrap(UtcDateTime::now())
            .await
            .expect("bootstrap again");
        let schema = versioned(&second, &central).await;
        assert_eq!((schema.version, schema.step), (0, 0), "{label}");
        assert_eq!(schema.history, vec![], "{label}");
        migrate_from(&second, &central, 0).await;
        let history = versioned(&second, &central).await.history;
        assert_eq!(history.len(), reference_history.len(), "{label}");
        for (row, expected) in history.iter().zip(&reference_history) {
            assert_eq!(
                (
                    row.version,
                    row.checksum,
                    row.kind,
                    row.status,
                    row.attempts
                ),
                (
                    expected.version,
                    expected.checksum,
                    expected.kind,
                    expected.status,
                    expected.attempts
                ),
                "{label}"
            );
        }
        assert_eq!(central_dump(&set).await, reference, "{label}");
    }
}

#[tokio::test]
async fn tables_without_a_version_row_are_an_unknown_state() {
    // D26: only the bookkeeping tables without a row are a bootstrap in progress; any other
    // table without a `schema_version` row is unknown (reported as `Unversioned`).
    let states: [(&str, &[&str]); 4] = [
        (
            "another table only",
            &["CREATE TABLE planner.extra (id INT PRIMARY KEY)"],
        ),
        (
            "bootstrap tables, no row, and another table",
            &[
                "DELETE FROM planner.schema_version",
                "CREATE TABLE planner.extra (id INT PRIMARY KEY)",
            ],
        ),
        (
            "schema_version without row, and another table",
            &[
                "DROP TABLE planner.schema_migrations",
                "DELETE FROM planner.schema_version",
                "CREATE TABLE planner.extra (id INT PRIMARY KEY)",
            ],
        ),
        (
            "schema_migrations and another table",
            &[
                "DROP TABLE planner.schema_version",
                "CREATE TABLE planner.extra (id INT PRIMARY KEY)",
            ],
        ),
    ];
    for (label, statements) in states {
        let set = TestMariaDb::fresh_set().await;
        let migrator = migrator(&config(&set));
        if label != "another table only" {
            migrator
                .bootstrap(UtcDateTime::now())
                .await
                .expect("bootstrap");
        }
        let mut migration = connect(&set, &set.migration).await;
        for statement in statements {
            exec(&mut migration, statement).await;
        }
        assert_eq!(
            migrator
                .inspect(&SchemaTarget::Central)
                .await
                .expect("inspect"),
            SchemaState::Unversioned,
            "{label}"
        );
    }
}

#[tokio::test]
async fn checksum_is_the_same_for_two_runtime_account_names() {
    // D27: the recorded checksum covers the template text, so it does not depend on the runtime
    // account the GRANT steps name.
    let first_history = {
        let set = TestMariaDb::fresh_set().await;
        let migrator = migrator(&config(&set));
        setup_central(&migrator).await;
        versioned(&migrator, &SchemaTarget::Central).await.history
    };

    let set = TestMariaDb::fresh_set().await;
    let mut root = root(&set).await;
    exec(&mut root, "DROP USER IF EXISTS 'zz_other_runtime'@'%'").await;
    exec(
        &mut root,
        "CREATE USER 'zz_other_runtime'@'%' IDENTIFIED BY 'zz-other-runtime-pw'",
    )
    .await;
    let mut config = config(&set);
    config.runtime.user = "zz_other_runtime".to_owned();
    config.runtime.password = "zz-other-runtime-pw".to_owned();
    let migrator = migrator(&config);
    setup_central(&migrator).await;
    let second_history = versioned(&migrator, &SchemaTarget::Central).await.history;
    migrator.close().await.expect("close");

    // The grants went to the other account, the checksums are identical.
    let grants = table_grants(&mut root, "planner", "zz_other_runtime").await;
    let default_grants = table_grants(&mut root, "planner", &set.runtime.user).await;
    exec(&mut root, "DROP USER 'zz_other_runtime'@'%'").await;
    // Eight tables of migration 1 less `token_grants`, whose grant migration 2 revokes before
    // dropping the table (a dropped table's grant would stay in `mysql.tables_priv`, TOQ-048),
    // and two tables of migration 2.
    assert_eq!(grants.len(), 9, "{grants:#?}");
    assert!(
        !grants.iter().any(|g| g.starts_with("token_grants|")),
        "{grants:#?}"
    );
    assert_eq!(default_grants, Vec::<String>::new());
    let checksums = |history: &[planner_data::migrator::MigrationHistoryRow]| {
        history.iter().map(|row| row.checksum).collect::<Vec<_>>()
    };
    assert_eq!(checksums(&first_history), checksums(&second_history));
    assert_eq!(
        checksums(&second_history),
        CENTRAL_CATALOGUE
            .iter()
            .map(planner_data_mariadb::catalogue::CatalogueMigration::checksum)
            .collect::<Vec<_>>()
    );
}

#[tokio::test]
async fn inspect_reports_the_facts_of_each_state() {
    let set = TestMariaDb::fresh_set().await;
    let migrator = migrator(&config(&set));
    let central = SchemaTarget::Central;
    let mut migration = connect(&set, &set.migration).await;

    assert_eq!(
        migrator
            .inspect(&SchemaTarget::Project(project("missing")))
            .await
            .expect("inspect"),
        SchemaState::Absent
    );
    assert_eq!(
        migrator.inspect(&central).await.expect("inspect"),
        SchemaState::Empty
    );
    exec(
        &mut migration,
        "CREATE TABLE planner.extra (id INT PRIMARY KEY)",
    )
    .await;
    assert_eq!(
        migrator.inspect(&central).await.expect("inspect"),
        SchemaState::Unversioned
    );
    exec(&mut migration, "DROP TABLE planner.extra").await;

    setup_central(&migrator).await;
    let schema = versioned(&migrator, &central).await;
    assert_eq!((schema.version, schema.step), (CENTRAL_SCHEMA_VERSION, 0));
    assert_eq!(
        schema.history[0].checksum,
        migrator
            .catalogue(planner_data::migrator::CatalogueKind::Central)
            .migrations[0]
            .checksum
    );

    // A newer database: the version is reported as found.
    exec(
        &mut migration,
        "UPDATE planner.schema_version SET version = 99, step = 3",
    )
    .await;
    let schema = versioned(&migrator, &central).await;
    assert_eq!((schema.version, schema.step), (99, 3));
    exec(
        &mut migration,
        &format!("UPDATE planner.schema_version SET version = {CENTRAL_SCHEMA_VERSION}, step = 0"),
    )
    .await;

    // A changed checksum is reported as stored, for the caller to compare.
    exec(
        &mut migration,
        "UPDATE planner.schema_migrations SET checksum = REPEAT('ab', 32) WHERE version = 1",
    )
    .await;
    let schema = versioned(&migrator, &central).await;
    assert_eq!(schema.history[0].checksum.0, [0xab; 32]);
    assert_ne!(schema.history[0].checksum, CENTRAL_CATALOGUE[0].checksum());
}

#[tokio::test]
async fn provisioned_project_equals_one_migrated_from_migration_1() {
    let set = TestMariaDb::fresh_set().await;
    let config = config(&set);
    let migrator = migrator(&config);
    setup_central(&migrator).await;

    let mut migration = connect(&set, &set.migration).await;
    project_at_version_zero(&mut migration, "migrated").await;
    let migrated = SchemaTarget::Project(project("migrated"));
    migrate_from(&migrator, &migrated, 0).await;

    let provisioner = provisioner(&config);
    provisioner
        .create(&project("built"), UtcDateTime::now())
        .await
        .expect("create");
    let built = SchemaTarget::Project(project("built"));

    let mut root = root(&set).await;
    let migrated_dump = schema_dump(&mut root, "planner_migrated", &set.runtime.user).await;
    let built_dump = schema_dump(&mut root, "planner_built", &set.runtime.user).await;
    assert_eq!(built_dump, migrated_dump);
    assert_eq!(
        built_dump
            .iter()
            .filter(|line| line.starts_with("grant|"))
            .count(),
        13
    );
    // The dump sees every kind of fact, so an equal dump is a meaningful comparison.
    for label in [
        "schema|",
        "table|",
        "column|",
        "index|",
        "constraint|",
        "check|",
        "foreign_key|",
        "key_column|",
    ] {
        assert!(
            built_dump.iter().any(|line| line.starts_with(label)),
            "no {label} line in the dump"
        );
    }

    // Same version and rows; the history differs only in kind (D21).
    let migrated_schema = versioned(&migrator, &migrated).await;
    let built_schema = versioned(&migrator, &built).await;
    assert_eq!(
        (built_schema.version, built_schema.step),
        (migrated_schema.version, migrated_schema.step)
    );
    assert_eq!(built_schema.version, PROJECT_SCHEMA_VERSION);
    let summary = |schema: &VersionedSchema| {
        schema
            .history
            .iter()
            .map(|row| (row.version, row.name.clone(), row.checksum, row.status))
            .collect::<Vec<_>>()
    };
    assert_eq!(summary(&built_schema), summary(&migrated_schema));
    assert!(
        built_schema
            .history
            .iter()
            .all(|row| row.kind == MigrationKind::Baseline)
    );
    assert!(
        migrated_schema
            .history
            .iter()
            .all(|row| row.kind == MigrationKind::Migration)
    );
    for database in ["planner_migrated", "planner_built"] {
        let settings: Vec<(u8, Option<String>)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT id, description FROM `{database}`.`project_settings`"
        )))
        .fetch_all(&mut root)
        .await
        .expect("read project_settings");
        assert_eq!(settings, vec![(1, None)], "{database}");
    }
    assert_eq!(
        steps_of(&migrator, &built, 1),
        steps_of(&migrator, &migrated, 1)
    );

    // And a structural difference is seen.
    exec(
        &mut migration,
        "ALTER TABLE `planner_migrated`.`tags` ADD COLUMN extra INT NULL",
    )
    .await;
    assert_ne!(
        schema_dump(&mut root, "planner_migrated", &set.runtime.user).await,
        built_dump
    );
}

#[tokio::test]
async fn undeclared_migration_or_step_is_a_step_error_not_a_panic() {
    // NC4 (task #163): the migrator refuses, it does not panic, and issues no statement.
    let set = TestMariaDb::fresh_set().await;
    let config = config(&set);
    let migrator = migrator(&config);
    setup_central(&migrator).await;
    let target = SchemaTarget::Central;

    let error = migrator
        .run_step(&target, 999, 0, UtcDateTime::now())
        .await
        .expect_err("migration 999 is not in the catalogue");
    assert_eq!(error.database, target);
    assert_eq!((error.migration, error.step), (999, 0));
    assert_eq!(error.step_kind, None);
    assert!(error.statement.is_empty(), "{}", error.statement);
    assert_eq!(
        (error.db_error_code, error.sqlstate.as_deref()),
        (None, None)
    );
    assert!(error.message.contains("migration 999"), "{}", error.message);

    let steps = steps_of(&migrator, &target, 1);
    let error = migrator
        .run_step(&target, 1, steps, UtcDateTime::now())
        .await
        .expect_err("migration 1 has no such step");
    assert_eq!((error.migration, error.step), (1, steps));
    assert_eq!(error.step_kind, None);
    assert!(error.statement.is_empty(), "{}", error.statement);
    assert!(
        error.message.contains(&format!("no step {steps}")),
        "{}",
        error.message
    );

    // Nothing was run: the schema is still at its expected version.
    let schema = versioned(&migrator, &target).await;
    assert_eq!((schema.version, schema.step), (CENTRAL_SCHEMA_VERSION, 0));
}

#[tokio::test]
async fn over_long_failure_summary_is_refused_before_any_statement() {
    // NC1 (task #163): `last_error` is TEXT (65,535 bytes). A longer summary is refused with
    // `InvalidInput` (LA19) and the row is left as it was; the Maintenance unit truncates the
    // summary before calling (database-schema.md D21).
    let set = TestMariaDb::fresh_set().await;
    let config = config(&set);
    let migrator = migrator(&config);
    setup_central(&migrator).await;
    let target = SchemaTarget::Central;
    let before = versioned(&migrator, &target).await.history[0].clone();
    assert_eq!(before.status, MigrationStatus::Applied);

    let over = "é".repeat(32_768); // 65,536 bytes
    let error = migrator
        .record_failure(&target, 1, &over)
        .await
        .expect_err("an over-long summary is refused");
    assert!(
        matches!(
            error,
            DataError::InvalidInput {
                column: "last_error",
                ..
            }
        ),
        "{error:?}"
    );
    assert_eq!(versioned(&migrator, &target).await.history[0], before);

    // A summary of exactly 65,535 bytes fits and is stored unchanged.
    let fits = "x".repeat(65_535);
    migrator
        .record_failure(&target, 1, &fits)
        .await
        .expect("record_failure");
    let row = &versioned(&migrator, &target).await.history[0];
    assert_eq!(row.status, MigrationStatus::Failed);
    assert_eq!(row.last_error.as_deref(), Some(fits.as_str()));
}
