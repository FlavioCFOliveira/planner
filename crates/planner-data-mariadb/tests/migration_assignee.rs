//! Project migration 3, `work_item_assignee`, against MariaDB 11.8 (testing.md Integration
//! tests, Migration 3 (project); database-schema.md D32; TOQ-054; rmp #217, #221).
//!
//! A project database at version 2, with Work Items, migrates: `assignee_id` is a nullable
//! `MEDIUMINT UNSIGNED` placed after `release_id`, NULL on every existing row, with the index
//! `ix_work_items_assignee`; a re-run of the step after an interruption (the statement ran, its
//! counter not updated) is a no-op; the runtime account reads and writes the column with the
//! table-level grant it already holds (TOQ-054: no column privilege). The generic tests of
//! `migrator.rs` resume every catalogue migration after each step and compare a provisioned
//! project with one migrated from migration 1, migration 3 included.

mod schema_support;

use planner_data::migrator::{ISchemaMigrator, SchemaTarget};
use planner_data_mariadb::catalogue::PROJECT_CATALOGUE;
use planner_testkit::mariadb::{DbSet, TestMariaDb};
use schema_support::{
    config, connect, exec, finish_migration, migrator, project, project_at_version_zero, root,
    run_steps, scalar, setup_central,
};
use sqlx::mysql::MySqlConnection;

/// One text value of `sql`.
async fn text(conn: &mut MySqlConnection, sql: &str) -> Option<String> {
    sqlx::query_scalar::<_, Option<String>>(sqlx::AssertSqlSafe(sql.to_owned()))
        .fetch_one(conn)
        .await
        .expect("query")
}

/// `(COLUMN_TYPE, IS_NULLABLE)` of `<database>.work_items.assignee_id`, or `None` when the
/// column is absent.
async fn assignee_column(root: &mut MySqlConnection, database: &str) -> Option<(String, String)> {
    let found = scalar(
        root,
        &format!(
            "SELECT COUNT(*) FROM information_schema.COLUMNS WHERE TABLE_SCHEMA = '{database}' \
             AND TABLE_NAME = 'work_items' AND COLUMN_NAME = 'assignee_id'"
        ),
    )
    .await;
    if found == 0 {
        return None;
    }
    let column_type = text(
        root,
        &format!(
            "SELECT CAST(COLUMN_TYPE AS CHAR) FROM information_schema.COLUMNS \
             WHERE TABLE_SCHEMA = '{database}' AND TABLE_NAME = 'work_items' \
             AND COLUMN_NAME = 'assignee_id'"
        ),
    )
    .await
    .expect("column type");
    let nullable = text(
        root,
        &format!(
            "SELECT CAST(IS_NULLABLE AS CHAR) FROM information_schema.COLUMNS \
             WHERE TABLE_SCHEMA = '{database}' AND TABLE_NAME = 'work_items' \
             AND COLUMN_NAME = 'assignee_id'"
        ),
    )
    .await
    .expect("nullable");
    Some((column_type, nullable))
}

/// The position of `column` in `planner_<db>.work_items`.
async fn position(root: &mut MySqlConnection, database: &str, column: &str) -> i64 {
    scalar(
        root,
        &format!(
            "SELECT CAST(ORDINAL_POSITION AS SIGNED) FROM information_schema.COLUMNS \
             WHERE TABLE_SCHEMA = '{database}' AND TABLE_NAME = 'work_items' \
             AND COLUMN_NAME = '{column}'"
        ),
    )
    .await
}

/// The columns of the index `ix_work_items_assignee`, in order, comma-separated.
async fn assignee_index(root: &mut MySqlConnection, database: &str) -> Option<String> {
    text(
        root,
        &format!(
            "SELECT CAST(GROUP_CONCAT(COLUMN_NAME ORDER BY SEQ_IN_INDEX) AS CHAR) \
             FROM information_schema.STATISTICS WHERE TABLE_SCHEMA = '{database}' \
             AND TABLE_NAME = 'work_items' AND INDEX_NAME = 'ix_work_items_assignee'"
        ),
    )
    .await
}

/// TOQ-054: the runtime account writes and reads `assignee_id` of `planner_old` with its
/// table-level grant, a MEDIUMINT boundary value included; no column privilege exists.
async fn check_runtime_account(set: &DbSet, root: &mut MySqlConnection) {
    let mut runtime = connect(set, &set.runtime).await;
    exec(
        &mut runtime,
        "UPDATE planner_old.work_items SET assignee_id = 16777215 WHERE id = 2",
    )
    .await;
    exec(
        &mut runtime,
        "INSERT INTO planner_old.work_items (kind, title, description, assignee_id) \
         VALUES ('task', 'New', 'd', 256)",
    )
    .await;
    assert_eq!(
        text(
            &mut runtime,
            "SELECT CAST(GROUP_CONCAT(COALESCE(assignee_id, 'null') ORDER BY id) AS CHAR) \
             FROM planner_old.work_items"
        )
        .await
        .as_deref(),
        Some("null,16777215,null,256")
    );
    exec(
        &mut runtime,
        "UPDATE planner_old.work_items SET assignee_id = NULL WHERE id = 2",
    )
    .await;
    assert_eq!(
        scalar(
            root,
            "SELECT COUNT(*) FROM mysql.columns_priv WHERE Db = 'planner_old' \
             AND Table_name = 'work_items'"
        )
        .await,
        0
    );
}

#[tokio::test]
async fn project_migration_3_adds_the_nullable_assignee_and_its_index() {
    let set = TestMariaDb::fresh_set().await;
    let migrator = migrator(&config(&set));
    setup_central(&migrator).await;
    let mut migration = connect(&set, &set.migration).await;
    project_at_version_zero(&mut migration, "old").await;
    let target = SchemaTarget::Project(project("old"));
    finish_migration(&migrator, &target, 1, 0).await;
    finish_migration(&migrator, &target, 2, 0).await;
    let database = "planner_old";
    let mut root = root(&set).await;
    assert_eq!(
        assignee_column(&mut root, database).await,
        None,
        "version 2"
    );

    // Work Items at version 2: a parent, a child in a Sprint, a closed one.
    for sql in [
        "INSERT INTO planner_old.sprints (id, name, startdt, enddt) \
         VALUES (1, 'S1', '2026-01-01', '2026-01-14')",
        "INSERT INTO planner_old.work_items (id, kind, title, description) \
         VALUES (1, 'userstory', 'Story', 'd')",
        "INSERT INTO planner_old.work_items (id, kind, title, description, parent_id, \
         parent_kind, sprint_id) VALUES (2, 'task', 'Task', 'd', 1, 'userstory', 1)",
        "INSERT INTO planner_old.work_items (id, kind, title, description, closeddt) \
         VALUES (3, 'defect', 'Defect', 'd', '2026-01-02 17:30:05.250')",
    ] {
        exec(&mut root, sql).await;
    }

    // Migration 3 is `work_item_assignee` (D32), followed since rmp #223 by migration 4
    // (`migration_wip_limit.rs`, D33), so the current project version is past it.
    let migration_3 = PROJECT_CATALOGUE
        .iter()
        .find(|m| m.number == 3)
        .expect("project migration 3");
    assert_eq!(migration_3.name, "work_item_assignee");
    assert!(
        PROJECT_CATALOGUE.iter().any(|m| m.number == 4),
        "migration 4 follows (D33)"
    );
    assert_eq!(
        migration_3.steps.len(),
        1,
        "one DDL step, no GRANT step (TOQ-054)"
    );

    // An interruption after the step's statement ran but before its counter moved: the step is
    // run again on resumption, which its IF NOT EXISTS clauses make a no-op (D20).
    run_steps(&migrator, &target, 3, 0, 0).await;
    migrator.close().await.expect("close");
    exec(
        &mut root,
        "ALTER TABLE planner_old.work_items ADD COLUMN IF NOT EXISTS assignee_id \
         MEDIUMINT UNSIGNED NULL AFTER release_id, \
         ADD INDEX IF NOT EXISTS ix_work_items_assignee (assignee_id)",
    )
    .await;
    let second = schema_support::migrator(&config(&set));
    finish_migration(&second, &target, 3, 0).await;

    assert_eq!(
        assignee_column(&mut root, database).await,
        Some(("mediumint(8) unsigned".to_owned(), "YES".to_owned()))
    );
    assert_eq!(
        position(&mut root, database, "assignee_id").await,
        position(&mut root, database, "release_id").await + 1,
        "after release_id"
    );
    assert_eq!(
        assignee_index(&mut root, database).await.as_deref(),
        Some("assignee_id")
    );
    assert_eq!(
        scalar(
            &mut root,
            "SELECT COUNT(*) FROM planner_old.work_items WHERE assignee_id IS NULL"
        )
        .await,
        3,
        "NULL on every existing row"
    );

    check_runtime_account(&set, &mut root).await;
    second.close().await.expect("close");
}
