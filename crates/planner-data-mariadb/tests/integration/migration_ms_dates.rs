//! Central migration 3 and project migration 2, `ms_dates_audit_changes`, against MariaDB 11.8
//! (testing.md Integration tests, Migrations 3 (central) and 2 (project); database-schema.md
//! D30, D31; TOQ-054).
//!
//! A database at the previous version, with rows, migrates: the widened columns hold the old
//! values with `.000`, `changes` is NULL on old entries, `ck_audit_log_changes` exists and
//! refuses invalid JSON, and the runtime account selects and inserts `changes` with the
//! table-level grant it already holds (TOQ-054: the grant covers the new column). The ALTERs
//! load over tables with foreign keys and CHECKs (TOQ-054). Interruption after each step and
//! the provisioned-versus-migrated comparison are covered by the generic tests of
//! `migrator.rs`, which run every catalogue migration.

use crate::schema_support;

use planner_data::migrator::{ISchemaMigrator, SchemaTarget};
use planner_data_mariadb::catalogue::{
    CENTRAL_SCHEMA_VERSION, PROJECT_CATALOGUE, PROJECT_SCHEMA_VERSION,
};
use planner_testkit::clock::now;
use planner_testkit::mariadb::{Conn, DbSet, TestMariaDb};
use schema_support::{
    config, connect, exec, finish_migration, migrator, project, project_at_version_zero, root,
    scalar, setup_central, try_exec,
};

/// MariaDB error 4025, `ER_CONSTRAINT_FAILED` (a CHECK refused the row).
const CHECK_FAILED: u16 = 4025;

/// `DATETIME_PRECISION` of `database.table.column`.
async fn precision(root: &mut Conn, database: &str, table: &str, column: &str) -> i64 {
    scalar(
        root,
        &format!(
            "SELECT CAST(DATETIME_PRECISION AS SIGNED) FROM information_schema.COLUMNS \
             WHERE TABLE_SCHEMA = '{database}' AND TABLE_NAME = '{table}' \
             AND COLUMN_NAME = '{column}'"
        ),
    )
    .await
}

/// The number of CHECK constraints named `ck_audit_log_changes` on `database`.`audit_log`.
async fn changes_check(root: &mut Conn, database: &str) -> i64 {
    scalar(
        root,
        &format!(
            "SELECT COUNT(*) FROM information_schema.CHECK_CONSTRAINTS \
             WHERE CONSTRAINT_SCHEMA = '{database}' AND TABLE_NAME = 'audit_log' \
             AND CONSTRAINT_NAME = 'ck_audit_log_changes'"
        ),
    )
    .await
}

/// The text of a single-value query.
async fn text(conn: &mut Conn, sql: &str) -> Option<String> {
    let sql = conn.sql(sql);
    sqlx::query_scalar::<_, Option<String>>(sqlx::AssertSqlSafe(sql))
        .fetch_one(&mut **conn)
        .await
        .expect("query")
}

/// The checks every migrated `audit_log` passes, in `database`: the old entry keeps its
/// instant with `.000` and a NULL `changes`; invalid JSON is refused by the CHECK; the runtime
/// account inserts and reads a millisecond `createddt` and a `changes` array (TOQ-054).
async fn check_migrated_audit_log(set: &DbSet, database: &str, entity: &str) {
    let mut root = root(set).await;
    assert_eq!(
        precision(&mut root, database, "audit_log", "createddt").await,
        3
    );
    assert_eq!(changes_check(&mut root, database).await, 1);
    assert_eq!(
        text(
            &mut root,
            &format!("SELECT CAST(createddt AS CHAR) FROM `{database}`.`audit_log` WHERE id = 1"),
        )
        .await
        .as_deref(),
        Some("2026-01-01 10:11:12.000"),
        "{database}: the old value with .000"
    );
    assert_eq!(
        scalar(
            &mut root,
            &format!("SELECT COUNT(*) FROM `{database}`.`audit_log` WHERE changes IS NULL"),
        )
        .await,
        1,
        "{database}: the old modify entry has changes NULL (TOQ-051)"
    );
    // The CHECK refuses a value that is not JSON (D31).
    let refused = try_exec(
        &mut root,
        &format!(
            "INSERT INTO `{database}`.`audit_log` \
             (createddt, user_id, deviceid, action, entity, entityid, changes) \
             VALUES ('2026-01-02 00:00:00.000', 1, 'GUI', 'modify', '{entity}', 1, '[{{')"
        ),
    )
    .await;
    assert_eq!(refused, Some(CHECK_FAILED), "{database}");

    // TOQ-054: the runtime account's table-level SELECT, INSERT covers the added column.
    let mut runtime = connect(set, &set.runtime).await;
    exec(
        &mut runtime,
        &format!(
            "INSERT INTO `{database}`.`audit_log` \
             (createddt, user_id, deviceid, action, entity, entityid, changes) \
             VALUES ('2026-12-07 10:15:30.120', 1, 'GUI', 'modify', '{entity}', 2, \
             '[{{\"field\":\"desc\"}}]')"
        ),
    )
    .await;
    assert_eq!(
        text(
            &mut runtime,
            &format!(
                "SELECT CONCAT(CAST(createddt AS CHAR), ' ', changes) \
                 FROM `{database}`.`audit_log` WHERE changes IS NOT NULL"
            ),
        )
        .await
        .as_deref(),
        Some("2026-12-07 10:15:30.120 [{\"field\":\"desc\"}]"),
        "{database}"
    );
    // A runtime grant on the column itself was never needed: no column privilege exists.
    assert_eq!(
        scalar(
            &mut root,
            &format!(
                "SELECT COUNT(*) FROM mysql.columns_priv WHERE Db = '{database}' \
                 AND Table_name = 'audit_log'"
            ),
        )
        .await,
        0
    );
}

#[tokio::test]
async fn central_migration_3_widens_createddt_and_adds_changes() {
    let set = TestMariaDb::fresh_set().await;
    let migrator = migrator(&config(&set));
    let central = SchemaTarget::Central;
    migrator.bootstrap(now()).await.expect("bootstrap");
    finish_migration(&migrator, &central, 1, 0).await;
    finish_migration(&migrator, &central, 2, 0).await;
    let mut root = root(&set).await;
    assert_eq!(
        precision(&mut root, "planner", "audit_log", "createddt").await,
        0
    );
    exec(
        &mut root,
        "INSERT INTO planner.audit_log (id, createddt, user_id, deviceid, action, entity, \
         entityid) VALUES (1, '2026-01-01 10:11:12', 1, 'GUI', 'modify', 'user', 1)",
    )
    .await;
    finish_migration(&migrator, &central, 3, 0).await;
    // Migration 4 (`audit_filter`, D36) follows it.
    assert_eq!(CENTRAL_SCHEMA_VERSION, 4);
    check_migrated_audit_log(&set, "planner", "user").await;
    migrator.close().await.expect("close");
}

#[tokio::test]
async fn project_migration_2_widens_the_state_dates_and_the_audit_createddt() {
    let set = TestMariaDb::fresh_set().await;
    let migrator = migrator(&config(&set));
    setup_central(&migrator).await;
    let mut migration = connect(&set, &set.migration).await;
    project_at_version_zero(&mut migration, "old").await;
    let target = SchemaTarget::Project(project("old"));
    finish_migration(&migrator, &target, 1, 0).await;
    let mut root = root(&set).await;
    for column in ["starteddt", "closeddt"] {
        assert_eq!(
            precision(&mut root, "planner_old", "work_items", column).await,
            0
        );
    }
    // Rows under the foreign keys and CHECKs the ALTERs must keep (TOQ-054): a parent and a
    // child (composite FK), a Sprint, and an old audit entry.
    for sql in [
        "INSERT INTO planner_old.sprints (id, name, startdt, enddt) \
         VALUES (1, 'S1', '2026-01-01', '2026-01-14')",
        "INSERT INTO planner_old.work_items (id, kind, title, description) \
         VALUES (1, 'userstory', 'Story', 'd')",
        "INSERT INTO planner_old.work_items (id, kind, title, description, parent_id, \
         parent_kind, starteddt, closeddt, sprint_id) VALUES (2, 'task', 'Task', 'd', 1, \
         'userstory', '2026-01-01 09:00:00', '2026-01-02 17:30:05', 1)",
        "INSERT INTO planner_old.audit_log (id, createddt, user_id, deviceid, action, entity, \
         entityid) VALUES (1, '2026-01-01 10:11:12', 1, 'GUI', 'modify', 'workitem', 2)",
    ] {
        exec(&mut root, sql).await;
    }
    finish_migration(&migrator, &target, 2, 0).await;
    // Migration 2 is `ms_dates_audit_changes`; migration 3 (`work_item_assignee`, D32) follows
    // it since rmp #217, migration 4 (`board_wip_limit`, D33) since rmp #223, migration 5
    // (`list_totals`, D34, D35) since rmp #304 and migration 6 (`audit_filter`, D36, D37).
    let migration_2 = PROJECT_CATALOGUE
        .iter()
        .find(|m| m.number == 2)
        .expect("project migration 2");
    assert_eq!(migration_2.name, "ms_dates_audit_changes");
    assert_eq!(PROJECT_SCHEMA_VERSION, 6);
    for column in ["starteddt", "closeddt"] {
        assert_eq!(
            precision(&mut root, "planner_old", "work_items", column).await,
            3
        );
    }
    assert_eq!(
        text(
            &mut root,
            "SELECT CONCAT(CAST(starteddt AS CHAR), ' ', CAST(closeddt AS CHAR)) \
             FROM planner_old.work_items WHERE id = 2",
        )
        .await
        .as_deref(),
        Some("2026-01-01 09:00:00.000 2026-01-02 17:30:05.000")
    );
    // The foreign keys and CHECKs still hold after the rebuild: a child under a non-existent
    // parent is refused (1452), a Sprint for an Epic too (CHECK, 4025).
    assert_eq!(
        try_exec(
            &mut root,
            "INSERT INTO planner_old.work_items (kind, title, description, parent_id, \
             parent_kind) VALUES ('task', 'T', 'd', 99, 'userstory')",
        )
        .await,
        Some(1452)
    );
    assert_eq!(
        try_exec(
            &mut root,
            "INSERT INTO planner_old.work_items (kind, title, description, sprint_id) \
             VALUES ('epic', 'E', 'd', 1)",
        )
        .await,
        Some(CHECK_FAILED)
    );
    check_migrated_audit_log(&set, "planner_old", "workitem").await;
    // The runtime account writes and reads a millisecond state date (TOQ-054).
    let mut runtime = connect(&set, &set.runtime).await;
    exec(
        &mut runtime,
        "UPDATE planner_old.work_items SET starteddt = '2026-12-07 09:00:00.250' WHERE id = 2",
    )
    .await;
    assert_eq!(
        text(
            &mut runtime,
            "SELECT CAST(starteddt AS CHAR) FROM planner_old.work_items WHERE id = 2"
        )
        .await
        .as_deref(),
        Some("2026-12-07 09:00:00.250")
    );
    migrator.close().await.expect("close");
}
