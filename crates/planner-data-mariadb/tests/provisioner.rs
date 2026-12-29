//! `ProjectProvisioner` against MariaDB 11.8 (testing.md Integration tests, Privileges and
//! Recovery; database-schema.md Project creation, Privileges; D21, A1, LA12).
//!
//! Every operation is idempotent, so a recovery may repeat it: each is run twice and must leave
//! the same state. The creation and deletion sequences around these operations are business
//! (sprint 5).

mod schema_support;

use planner_data::migrator::{
    ISchemaMigrator, MigrationKind, MigrationStatus, SchemaState, SchemaTarget,
};
use planner_data::provisioner::IProjectProvisioner;
use planner_data_mariadb::catalogue::{
    PROJECT_CATALOGUE, PROJECT_SCHEMA_VERSION, RenderContext, Step, create_database_statement,
};
use planner_domain::time::UtcDateTime;
use planner_testkit::mariadb::{DbSet, TestMariaDb};
use schema_support::{
    config, connect, exec, migrator, project, provisioner, root, schema_dump, sessions_of,
    setup_central, table_grant_rows, table_grants,
};
use sqlx::AssertSqlSafe;
use sqlx::mysql::MySqlConnection;
use sqlx::types::time::{Date, PrimitiveDateTime, Time};

/// A fixed UTC date-time, `2026-11-30 12:00:00` plus `offset` seconds.
fn at(offset: u8) -> UtcDateTime {
    // Day 334 of 2026 is 30 November.
    let date = Date::from_ordinal_date(2026, 334).expect("valid date");
    let time = Time::from_hms(12, 0, offset).expect("valid time");
    UtcDateTime::from_whole_seconds(PrimitiveDateTime::new(date, time)).expect("whole seconds")
}

/// A set with the central schema in place (the provisioner needs only the server, but the
/// runtime account and migration history are those of a real installation).
async fn set_with_central() -> DbSet {
    let set = TestMariaDb::fresh_set().await;
    let migrator = migrator(&config(&set));
    setup_central(&migrator).await;
    migrator.close().await.expect("close the migrator");
    set
}

/// The bookkeeping and default rows of `database`, as text, in a fixed order.
async fn rows(root: &mut MySqlConnection, database: &str) -> Vec<String> {
    let queries = [
        format!(
            "SELECT CONCAT_WS('|', 'schema_version', id, version, step, applieddt) \
             FROM `{database}`.`schema_version` ORDER BY id"
        ),
        format!(
            "SELECT CONCAT_WS('|', 'schema_migrations', version, name, app_version, checksum, \
             kind, status, attempts, startdt, IFNULL(finishdt, 'NULL'), \
             IFNULL(last_error, 'NULL')) \
             FROM `{database}`.`schema_migrations` ORDER BY version"
        ),
        format!(
            "SELECT CONCAT_WS('|', 'project_settings', id, IFNULL(description, 'NULL')) \
             FROM `{database}`.`project_settings` ORDER BY id"
        ),
    ];
    let mut out = Vec::new();
    for query in queries {
        let lines: Vec<String> = sqlx::query_scalar(AssertSqlSafe(query.as_str()))
            .fetch_all(&mut *root)
            .await
            .unwrap_or_else(|error| panic!("{query}: {error}"));
        out.extend(lines);
    }
    out
}

/// Whether `database` exists.
async fn exists(root: &mut MySqlConnection, database: &str) -> bool {
    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM information_schema.SCHEMATA WHERE SCHEMA_NAME = ?",
    )
    .bind(database)
    .fetch_one(&mut *root)
    .await
    .expect("query SCHEMATA");
    count == 1
}

#[tokio::test]
async fn created_project_is_at_the_expected_version_with_baseline_rows_settings_and_grants() {
    let set = set_with_central().await;
    let config = config(&set);
    let provisioner = provisioner(&config);
    provisioner
        .create(&project("alpha"), at(0))
        .await
        .expect("create");

    let migrator = migrator(&config);
    let SchemaState::Versioned(schema) = migrator
        .inspect(&SchemaTarget::Project(project("alpha")))
        .await
        .expect("inspect")
    else {
        panic!("planner_alpha is not versioned");
    };
    assert_eq!((schema.version, schema.step), (PROJECT_SCHEMA_VERSION, 0));
    assert_eq!(schema.applieddt, at(0));
    let expected: Vec<u16> = PROJECT_CATALOGUE
        .iter()
        .map(|migration| migration.number)
        .filter(|number| *number <= PROJECT_SCHEMA_VERSION)
        .collect();
    assert_eq!(
        schema
            .history
            .iter()
            .map(|row| row.version)
            .collect::<Vec<_>>(),
        expected
    );
    for (row, entry) in schema.history.iter().zip(PROJECT_CATALOGUE) {
        assert_eq!(row.name, entry.name);
        assert_eq!(row.app_version, entry.app_version);
        assert_eq!(row.checksum, entry.checksum());
        assert_eq!(row.kind, MigrationKind::Baseline);
        assert_eq!(row.status, MigrationStatus::Applied);
        assert_eq!(row.attempts, 1);
        assert_eq!(row.startdt, at(0));
        assert_eq!(row.finishdt, Some(at(0)));
        assert_eq!(row.last_error, None);
    }

    let mut root = root(&set).await;
    let settings = rows(&mut root, "planner_alpha").await;
    assert!(
        settings.contains(&"project_settings|1|NULL".to_owned()),
        "{settings:#?}"
    );
    assert_eq!(
        settings
            .iter()
            .filter(|line| line.starts_with("project_settings|"))
            .count(),
        1
    );

    // The runtime grants of database-schema.md Privileges, nothing on schema_migrations.
    let host = &set.account_host;
    let full = "Select,Insert,Update,Delete";
    let mut expected_grants: Vec<String> = [
        "blockings",
        "board_cards",
        "board_columns",
        "boards",
        "comments",
        "project_settings",
        "releases",
        "sprints",
        "tags",
        "work_item_tags",
        "work_items",
    ]
    .iter()
    .map(|table| format!("{table}|{host}|{full}|"))
    .collect();
    expected_grants.push(format!("audit_checkpoint|{host}|Select,Update|"));
    expected_grants.push(format!("audit_log|{host}|Select,Insert|"));
    expected_grants.push(format!("schema_version|{host}|Select|"));
    expected_grants.sort();
    let grants = table_grants(&mut root, "planner_alpha", &set.runtime.user).await;
    assert_eq!(grants, expected_grants);
    let tables: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM information_schema.TABLES WHERE TABLE_SCHEMA = 'planner_alpha'",
    )
    .fetch_one(&mut root)
    .await
    .expect("count tables");
    assert_eq!(tables, 15);

    // The runtime account can use the project.
    let mut runtime = connect(&set, &set.runtime).await;
    exec(
        &mut runtime,
        "SELECT COUNT(*) FROM `planner_alpha`.`work_items`",
    )
    .await;
}

#[tokio::test]
async fn create_revoke_and_drop_twice_each_leave_the_same_state() {
    let set = set_with_central().await;
    let config = config(&set);
    let name = project("beta");
    let mut root = root(&set).await;
    let provisioner = provisioner(&config);

    provisioner.create(&name, at(0)).await.expect("create");
    let dump = schema_dump(&mut root, "planner_beta", &set.runtime.user).await;
    let data = rows(&mut root, "planner_beta").await;
    // A repeat, later: nothing changes, not even the recorded date-times.
    provisioner
        .create(&name, at(30))
        .await
        .expect("create again");
    assert_eq!(
        schema_dump(&mut root, "planner_beta", &set.runtime.user).await,
        dump
    );
    assert_eq!(rows(&mut root, "planner_beta").await, data);

    provisioner.revoke_grants(&name).await.expect("revoke");
    assert_eq!(table_grant_rows(&mut root, "planner_beta").await, 0);
    provisioner
        .revoke_grants(&name)
        .await
        .expect("revoke again");
    assert_eq!(table_grant_rows(&mut root, "planner_beta").await, 0);
    assert!(exists(&mut root, "planner_beta").await);

    provisioner.drop_database(&name).await.expect("drop");
    assert!(!exists(&mut root, "planner_beta").await);
    provisioner.drop_database(&name).await.expect("drop again");
    assert!(!exists(&mut root, "planner_beta").await);
    // Revoking after the drop is still accepted (a recovery may repeat it).
    provisioner
        .revoke_grants(&name)
        .await
        .expect("revoke after drop");
    assert_eq!(table_grant_rows(&mut root, "planner_beta").await, 0);

    let migrator = migrator(&config);
    assert_eq!(
        migrator
            .inspect(&SchemaTarget::Project(name))
            .await
            .expect("inspect"),
        SchemaState::Absent
    );
}

#[tokio::test]
async fn no_provisioning_connection_is_held_after_an_operation() {
    // DA1; database-schema.md Privileges: a provisioning connection is opened for each sequence
    // and closed after it, so none is held between sequences or left to the idle timeout.
    let set = set_with_central().await;
    let config = config(&set);
    let mut root = root(&set).await;
    let user = set.provisioning.user.clone();
    let name = project("gamma");

    let provisioner = provisioner(&config);
    assert_eq!(sessions_of(&mut root, &user).await, 0, "none when built");

    // Creation sequence.
    provisioner.create(&name, at(0)).await.expect("create");
    assert_eq!(sessions_of(&mut root, &user).await, 0, "none after create");
    assert!(exists(&mut root, "planner_gamma").await);

    // Deletion sequence (and the recovery's): revoke, then drop.
    provisioner.revoke_grants(&name).await.expect("revoke");
    assert_eq!(sessions_of(&mut root, &user).await, 0, "none after revoke");
    provisioner.drop_database(&name).await.expect("drop");
    assert_eq!(sessions_of(&mut root, &user).await, 0, "none after drop");
    assert!(!exists(&mut root, "planner_gamma").await);

    // A failed operation releases its connection too: the account loses `DROP`, so the drop
    // of an existing database is refused by the server.
    provisioner
        .create(&name, at(1))
        .await
        .expect("create again");
    exec(
        &mut root,
        &format!(
            "REVOKE DROP ON `planner\\_%`.* FROM '{user}'@'{}'",
            set.account_host
        ),
    )
    .await;
    assert!(provisioner.drop_database(&name).await.is_err());
    assert_eq!(
        sessions_of(&mut root, &user).await,
        0,
        "none after a failure"
    );
}

#[tokio::test]
async fn create_after_a_partial_create_completes_the_database() {
    let set = set_with_central().await;
    let config = config(&set);
    let mut root = root(&set).await;
    let provisioner = provisioner(&config);

    // The reference: one uninterrupted create.
    provisioner
        .create(&project("whole"), at(0))
        .await
        .expect("create");
    let reference = schema_dump(&mut root, "planner_whole", &set.runtime.user).await;
    let reference_rows = rows(&mut root, "planner_whole").await;

    // A crash part-way: the database and the first half of the tables, nothing else (as the
    // provisioning account would have left them).
    let name = project("partial");
    let target = SchemaTarget::Project(name.clone());
    let context =
        RenderContext::new(&target, &set.runtime.user, &set.account_host).expect("valid account");
    let mut provisioning = connect(&set, &set.provisioning).await;
    exec(&mut provisioning, &create_database_statement(&name)).await;
    let ddl: Vec<&Step> = PROJECT_CATALOGUE[0]
        .steps
        .iter()
        .filter(|step| matches!(step, Step::Ddl { .. }))
        .collect();
    for step in &ddl[..ddl.len() / 2] {
        for statement in step.render(&context).expect("renders") {
            exec(&mut provisioning, &statement).await;
        }
    }
    let partial_tables: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM information_schema.TABLES WHERE TABLE_SCHEMA = 'planner_partial'",
    )
    .fetch_one(&mut root)
    .await
    .expect("count tables");
    assert_eq!(partial_tables, i64::try_from(ddl.len() / 2).expect("fits"));

    provisioner.create(&name, at(0)).await.expect("complete");
    assert_eq!(
        schema_dump(&mut root, "planner_partial", &set.runtime.user).await,
        reference
    );
    assert_eq!(rows(&mut root, "planner_partial").await, reference_rows);

    // Some tables missing from an otherwise complete database are recreated too.
    exec(
        &mut provisioning,
        "DROP TABLE `planner_partial`.`board_cards`",
    )
    .await;
    exec(&mut provisioning, "DROP TABLE `planner_partial`.`comments`").await;
    provisioner
        .create(&name, at(5))
        .await
        .expect("complete again");
    assert_eq!(
        schema_dump(&mut root, "planner_partial", &set.runtime.user).await,
        reference
    );
    assert_eq!(rows(&mut root, "planner_partial").await, reference_rows);
}
