//! Privileges of the three accounts against MariaDB 11.8 (testing.md Integration tests,
//! Privileges; database-schema.md Privileges; FR-AUD-006, D17, D19).
//!
//! The schemas are built the production way: the central database by `SchemaMigrator` (bootstrap
//! and migration 1), a project database by `ProjectProvisioner`. The runtime account is then
//! probed on a plain connection.

mod schema_support;

use planner_data::migrator::ISchemaMigrator;
use planner_data::provisioner::IProjectProvisioner;
use planner_domain::time::UtcDateTime;
use planner_testkit::mariadb::TestMariaDb;
use schema_support::{
    TABLE_ACCESS_DENIED, config, connect, exec, migrator, project, provisioner, root, scalar,
    setup_central, table_grant_rows, table_grants, try_exec,
};

/// Project of these tests.
const PROJECT: &str = "priv";
/// Its database.
const PROJECT_DB: &str = "planner_priv";

/// The two databases the runtime account works in.
const DATABASES: [&str; 2] = ["planner", PROJECT_DB];

/// A row the runtime account may append to the central `audit_log`.
const CENTRAL_AUDIT_INSERT: &str = "INSERT INTO `planner`.`audit_log` \
     (createddt, user_id, deviceid, action, entity, entityid) \
     VALUES (UTC_TIMESTAMP(), 1, 'GUI', 'create', 'project', 1)";

/// A row the runtime account may append to the project `audit_log`.
const PROJECT_AUDIT_INSERT: &str = "INSERT INTO `planner_priv`.`audit_log` \
     (createddt, user_id, deviceid, action, entity, entityid) \
     VALUES (UTC_TIMESTAMP(), 1, 'GUI', 'create', 'workitem', 1)";

/// Builds the central schema with the migrator and the project database with the provisioner.
async fn build_schemas(set: &planner_testkit::mariadb::DbSet) {
    let config = config(set);
    let migrator = migrator(&config);
    setup_central(&migrator).await;
    migrator.close().await.expect("close the migrator");
    let provisioner = provisioner(&config);
    provisioner
        .create(&project(PROJECT), UtcDateTime::now())
        .await
        .expect("create the project database");
}

#[tokio::test]
async fn runtime_cannot_update_or_delete_either_audit_log() {
    let set = TestMariaDb::fresh_set().await;
    build_schemas(&set).await;
    let mut runtime = connect(&set, &set.runtime).await;
    exec(&mut runtime, CENTRAL_AUDIT_INSERT).await;
    exec(&mut runtime, PROJECT_AUDIT_INSERT).await;

    for database in DATABASES {
        for sql in [
            format!("UPDATE `{database}`.`audit_log` SET entityid = 2"),
            format!("UPDATE `{database}`.`audit_log` SET entityid = 2 WHERE id = 1"),
            format!("DELETE FROM `{database}`.`audit_log`"),
            format!("DELETE FROM `{database}`.`audit_log` WHERE id = 1"),
            format!("TRUNCATE TABLE `{database}`.`audit_log`"),
            format!("REPLACE INTO `{database}`.`audit_log` SELECT * FROM `{database}`.`audit_log`"),
        ] {
            assert_eq!(
                try_exec(&mut runtime, &sql).await,
                Some(TABLE_ACCESS_DENIED),
                "{sql}"
            );
        }
        // The row is untouched.
        let entityid = scalar(
            &mut runtime,
            &format!("SELECT CAST(entityid AS SIGNED) FROM `{database}`.`audit_log` WHERE id = 1"),
        )
        .await;
        assert_eq!(entityid, 1, "{database}.audit_log row changed");
    }
}

#[tokio::test]
async fn runtime_cannot_run_ddl() {
    let set = TestMariaDb::fresh_set().await;
    build_schemas(&set).await;
    let mut runtime = connect(&set, &set.runtime).await;

    for database in DATABASES {
        for sql in [
            format!("CREATE TABLE `{database}`.`intruder` (id INT PRIMARY KEY) ENGINE=InnoDB"),
            format!("CREATE TABLE `{database}`.`audit_copy` LIKE `{database}`.`audit_log`"),
            format!("ALTER TABLE `{database}`.`audit_log` ADD COLUMN extra INT NULL"),
            format!("ALTER TABLE `{database}`.`audit_log` ADD INDEX ix_extra (deviceid)"),
            format!(
                "ALTER TABLE `{database}`.`schema_version` DROP CONSTRAINT ck_schema_version_single"
            ),
            format!("DROP TABLE `{database}`.`audit_log`"),
            format!("DROP TABLE `{database}`.`schema_version`"),
            format!("RENAME TABLE `{database}`.`audit_log` TO `{database}`.`audit_old`"),
        ] {
            assert_eq!(
                try_exec(&mut runtime, &sql).await,
                Some(TABLE_ACCESS_DENIED),
                "{sql}"
            );
        }
    }
    // Nothing was created or dropped.
    let mut root = root(&set).await;
    for database in DATABASES {
        let tables = scalar(
            &mut root,
            &format!(
                "SELECT COUNT(*) FROM information_schema.TABLES WHERE TABLE_SCHEMA = '{database}' \
                 AND TABLE_NAME IN ('intruder', 'audit_copy', 'audit_old')"
            ),
        )
        .await;
        assert_eq!(tables, 0, "{database}");
        let columns = scalar(
            &mut root,
            &format!(
                "SELECT COUNT(*) FROM information_schema.COLUMNS WHERE TABLE_SCHEMA = '{database}' \
                 AND TABLE_NAME = 'audit_log' AND COLUMN_NAME = 'extra'"
            ),
        )
        .await;
        assert_eq!(columns, 0, "{database}");
    }
}

#[tokio::test]
async fn runtime_cannot_access_schema_migrations() {
    let set = TestMariaDb::fresh_set().await;
    build_schemas(&set).await;
    let mut runtime = connect(&set, &set.runtime).await;

    for database in DATABASES {
        let table = format!("`{database}`.`schema_migrations`");
        for sql in [
            format!("SELECT * FROM {table}"),
            format!("SELECT COUNT(*) FROM {table}"),
            format!(
                "INSERT INTO {table} (version, name, app_version, checksum, kind, status, \
                 startdt) VALUES (99, 'x', '0.0.0', REPEAT('0', 64), 'migration', 'applied', \
                 UTC_TIMESTAMP())"
            ),
            format!("UPDATE {table} SET status = 'failed'"),
            format!("DELETE FROM {table}"),
        ] {
            assert_eq!(
                try_exec(&mut runtime, &sql).await,
                Some(TABLE_ACCESS_DENIED),
                "{sql}"
            );
        }
    }
    // Not even visible in information_schema.
    let visible = scalar(
        &mut runtime,
        "SELECT COUNT(*) FROM information_schema.TABLES WHERE TABLE_NAME = 'schema_migrations'",
    )
    .await;
    assert_eq!(visible, 0);
}

#[tokio::test]
async fn runtime_can_append_audit_log_and_read_schema_version() {
    let set = TestMariaDb::fresh_set().await;
    build_schemas(&set).await;
    let mut runtime = connect(&set, &set.runtime).await;

    exec(&mut runtime, CENTRAL_AUDIT_INSERT).await;
    exec(&mut runtime, PROJECT_AUDIT_INSERT).await;
    for database in DATABASES {
        let rows = scalar(
            &mut runtime,
            &format!("SELECT COUNT(*) FROM `{database}`.`audit_log`"),
        )
        .await;
        assert_eq!(rows, 1, "{database}.audit_log");
        let version = scalar(
            &mut runtime,
            &format!("SELECT CAST(version AS SIGNED) FROM `{database}`.`schema_version`"),
        )
        .await;
        // Each catalogue at its expected version (D23).
        let expected = if database == "planner" {
            i64::from(planner_data_mariadb::catalogue::CENTRAL_SCHEMA_VERSION)
        } else {
            i64::from(planner_data_mariadb::catalogue::PROJECT_SCHEMA_VERSION)
        };
        assert_eq!(version, expected, "{database}.schema_version");
        // SELECT only: the version row cannot be written.
        for sql in [
            format!("UPDATE `{database}`.`schema_version` SET step = 1"),
            format!("DELETE FROM `{database}`.`schema_version`"),
        ] {
            assert_eq!(
                try_exec(&mut runtime, &sql).await,
                Some(TABLE_ACCESS_DENIED),
                "{sql}"
            );
        }
    }
}

#[tokio::test]
async fn provisioner_creates_grants_revokes_and_drops_a_project_database() {
    let set = TestMariaDb::fresh_set().await;
    let config = config(&set);
    let migrator = migrator(&config);
    setup_central(&migrator).await;
    migrator.close().await.expect("close the migrator");

    let mut root = root(&set).await;
    let mut runtime = connect(&set, &set.runtime).await;
    let name = project(PROJECT);
    let provisioner = provisioner(&config);

    // Create: the database exists and the runtime account holds its table grants.
    provisioner
        .create(&name, UtcDateTime::now())
        .await
        .expect("create");
    let exists = scalar(
        &mut root,
        "SELECT COUNT(*) FROM information_schema.SCHEMATA WHERE SCHEMA_NAME = 'planner_priv'",
    )
    .await;
    assert_eq!(exists, 1);
    let grants = table_grants(&mut root, PROJECT_DB, &set.runtime.user).await;
    assert_eq!(grants.len(), 13, "{grants:#?}");
    exec(
        &mut runtime,
        "SELECT COUNT(*) FROM `planner_priv`.`work_items`",
    )
    .await;
    exec(&mut runtime, PROJECT_AUDIT_INSERT).await;

    // Revoke: no table grant is left, and the runtime account is refused.
    provisioner.revoke_grants(&name).await.expect("revoke");
    assert_eq!(table_grant_rows(&mut root, PROJECT_DB).await, 0);
    // A new session: privileges are checked per statement, but take a fresh connection anyway
    // so nothing cached on the old one can mask a refusal.
    drop(runtime);
    let mut runtime = connect(&set, &set.runtime).await;
    assert!(
        try_exec(
            &mut runtime,
            "SELECT COUNT(*) FROM `planner_priv`.`work_items`"
        )
        .await
        .is_some(),
        "runtime still reads the project after revoke"
    );

    // Drop: the database is gone, and mysql.tables_priv has no row for it.
    provisioner.drop_database(&name).await.expect("drop");
    let exists = scalar(
        &mut root,
        "SELECT COUNT(*) FROM information_schema.SCHEMATA WHERE SCHEMA_NAME = 'planner_priv'",
    )
    .await;
    assert_eq!(exists, 0);
    assert_eq!(table_grant_rows(&mut root, PROJECT_DB).await, 0);
}

#[tokio::test]
async fn table_grants_survive_drop_database_without_revoke() {
    // The reason project deletion revokes explicitly (database-schema.md Privileges, [S22]).
    let set = TestMariaDb::fresh_set().await;
    let config = config(&set);
    let migrator = migrator(&config);
    setup_central(&migrator).await;
    migrator.close().await.expect("close the migrator");

    let mut root = root(&set).await;
    let name = project(PROJECT);
    let provisioner = provisioner(&config);
    provisioner
        .create(&name, UtcDateTime::now())
        .await
        .expect("create");
    provisioner.drop_database(&name).await.expect("drop");
    assert_eq!(table_grant_rows(&mut root, PROJECT_DB).await, 13);
    provisioner.revoke_grants(&name).await.expect("revoke");
    assert_eq!(table_grant_rows(&mut root, PROJECT_DB).await, 0);
}

/// The database-level privileges of `user`@`host`, as `(database, privilege, grantable)`
/// sorted, from `information_schema.SCHEMA_PRIVILEGES`.
async fn schema_privileges(
    root: &mut sqlx::MySqlConnection,
    user: &str,
    host: &str,
) -> Vec<(String, String, String)> {
    let mut rows: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT TABLE_SCHEMA, PRIVILEGE_TYPE, IS_GRANTABLE \
         FROM information_schema.SCHEMA_PRIVILEGES WHERE GRANTEE = ?",
    )
    .bind(format!("'{user}'@'{host}'"))
    .fetch_all(&mut *root)
    .await
    .expect("read SCHEMA_PRIVILEGES");
    rows.sort();
    rows
}

/// `(database, privilege, "YES")` for each of `privileges`, sorted.
fn expected(database: &str, privileges: &[&str]) -> Vec<(String, String, String)> {
    let mut rows: Vec<_> = privileges
        .iter()
        .map(|p| (database.to_owned(), (*p).to_owned(), "YES".to_owned()))
        .collect();
    rows.sort();
    rows
}

#[tokio::test]
async fn provisioning_and_migration_accounts_hold_exactly_the_documented_privileges() {
    // G2 (task #163; database-schema.md Privileges): provisioning has ALTER on `planner\_%`;
    // the migration account has no INDEX. Every grant is WITH GRANT OPTION, so each
    // privilege reads as grantable.
    let set = TestMariaDb::fresh_set().await;
    let mut root = root(&set).await;
    let projects = r"planner\_%";

    let provisioning =
        schema_privileges(&mut root, &set.provisioning.user, &set.account_host).await;
    assert_eq!(
        provisioning,
        expected(
            projects,
            &[
                "CREATE", "ALTER", "DROP", "SELECT", "INSERT", "UPDATE", "DELETE"
            ]
        )
    );

    let migration = schema_privileges(&mut root, &set.migration.user, &set.account_host).await;
    let migration_privileges = [
        "CREATE", "ALTER", "DROP", "SELECT", "INSERT", "UPDATE", "DELETE",
    ];
    let mut both = expected("planner", &migration_privileges);
    both.extend(expected(projects, &migration_privileges));
    both.sort();
    assert_eq!(migration, both);
    assert!(
        migration
            .iter()
            .all(|(_, privilege, _)| privilege != "INDEX")
    );

    // The runtime account holds no database-level privilege (D19).
    assert_eq!(
        schema_privileges(&mut root, &set.runtime.user, &set.account_host).await,
        []
    );
}

#[tokio::test]
async fn provisioning_may_alter_and_migration_adds_indexes_with_alter_only() {
    // G2 (task #163): ALTER permits `ALTER TABLE ... ADD INDEX` / `DROP INDEX` [S13]; without
    // INDEX, `CREATE INDEX` is refused (D20 excludes it from migration steps).
    let set = TestMariaDb::fresh_set().await;
    build_schemas(&set).await;

    let mut provisioning = connect(&set, &set.provisioning).await;
    exec(
        &mut provisioning,
        "ALTER TABLE `planner_priv`.`audit_log` ADD INDEX ix_probe (deviceid)",
    )
    .await;
    exec(
        &mut provisioning,
        "ALTER TABLE `planner_priv`.`audit_log` DROP INDEX ix_probe",
    )
    .await;

    let mut migration = connect(&set, &set.migration).await;
    for database in DATABASES {
        exec(
            &mut migration,
            &format!("ALTER TABLE `{database}`.`audit_log` ADD INDEX ix_probe (deviceid)"),
        )
        .await;
        exec(
            &mut migration,
            &format!("ALTER TABLE `{database}`.`audit_log` DROP INDEX ix_probe"),
        )
        .await;
        let sql = format!("CREATE INDEX ix_probe ON `{database}`.`audit_log` (deviceid)");
        assert_eq!(
            try_exec(&mut migration, &sql).await,
            Some(TABLE_ACCESS_DENIED),
            "{sql}"
        );
    }
}
