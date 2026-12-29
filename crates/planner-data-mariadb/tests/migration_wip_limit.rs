//! Project migration 4, `board_wip_limit`, against MariaDB 11.8 (testing.md Integration tests,
//! Migration 4 (project); database-schema.md D33, Project migration 4; TOQ-056; rmp #223).
//!
//! A project database at version 3, with a board, migrates: `wip_limit` is a nullable
//! `SMALLINT UNSIGNED` placed after `position`, NULL on every existing column, and
//! `ck_board_columns_wip` refuses a limit on `open` and `closed` and a 0; an interruption after
//! each step resumes (the column's `IF NOT EXISTS`, the constraint's guard); the runtime account
//! reads and writes `wip_limit` with the table-level grant it already holds (TOQ-056: no column
//! privilege). The generic tests of `migrator.rs` resume every catalogue migration after each
//! step and compare a provisioned project with one migrated from migration 1, migration 4
//! included.

mod schema_support;

use planner_data::migrator::{ISchemaMigrator, SchemaTarget};
use planner_data_mariadb::catalogue::{PROJECT_CATALOGUE, PROJECT_SCHEMA_VERSION};
use planner_testkit::mariadb::{DbSet, TestMariaDb};
use schema_support::{
    config, connect, exec, finish_migration, migrator, project, project_at_version_zero, root,
    run_steps, scalar, setup_central,
};
use sqlx::mysql::MySqlConnection;

/// One text value of `sql`; `None` without a row or for NULL.
async fn text(conn: &mut MySqlConnection, sql: &str) -> Option<String> {
    sqlx::query_scalar::<_, Option<String>>(sqlx::AssertSqlSafe(sql.to_owned()))
        .fetch_optional(conn)
        .await
        .expect("query")
        .flatten()
}

/// The error of `sql`, which must fail.
async fn refused(conn: &mut MySqlConnection, sql: &str) -> String {
    match sqlx::raw_sql(sqlx::AssertSqlSafe(sql)).execute(conn).await {
        Ok(_) => panic!("{sql}: accepted"),
        Err(error) => error.to_string(),
    }
}

/// `(COLUMN_TYPE, IS_NULLABLE, position)` of `<database>.board_columns.wip_limit`, or `None`.
async fn wip_column(root: &mut MySqlConnection, database: &str) -> Option<(String, String)> {
    text(
        root,
        &format!(
            "SELECT CAST(CONCAT(COLUMN_TYPE, '|', IS_NULLABLE) AS CHAR) \
             FROM information_schema.COLUMNS WHERE TABLE_SCHEMA = '{database}' \
             AND TABLE_NAME = 'board_columns' AND COLUMN_NAME = 'wip_limit'"
        ),
    )
    .await
    .map(|t| {
        let (ty, null) = t.split_once('|').expect("pair");
        (ty.to_owned(), null.to_owned())
    })
}

/// The position of `column` in `<database>.board_columns`.
async fn position(root: &mut MySqlConnection, database: &str, column: &str) -> i64 {
    scalar(
        root,
        &format!(
            "SELECT CAST(ORDINAL_POSITION AS SIGNED) FROM information_schema.COLUMNS \
             WHERE TABLE_SCHEMA = '{database}' AND TABLE_NAME = 'board_columns' \
             AND COLUMN_NAME = '{column}'"
        ),
    )
    .await
}

/// The number of CHECK constraints named `ck_board_columns_wip` on `<database>.board_columns`.
async fn wip_checks(root: &mut MySqlConnection, database: &str) -> i64 {
    scalar(
        root,
        &format!(
            "SELECT COUNT(*) FROM information_schema.TABLE_CONSTRAINTS \
             WHERE CONSTRAINT_SCHEMA = '{database}' AND TABLE_NAME = 'board_columns' \
             AND CONSTRAINT_NAME = 'ck_board_columns_wip' AND CONSTRAINT_TYPE = 'CHECK'"
        ),
    )
    .await
}

/// TOQ-056: the runtime account sets, reads and clears `wip_limit` of `planner_old` with its
/// table-level grant, the `SMALLINT UNSIGNED` maximum included, and the CHECK refuses it on
/// `open`, on `closed` and a 0; no column privilege exists.
async fn check_runtime_account(set: &DbSet, root: &mut MySqlConnection) {
    let mut runtime = connect(set, &set.runtime).await;
    exec(
        &mut runtime,
        "UPDATE planner_old.board_columns SET wip_limit = 65535 WHERE id = 2",
    )
    .await;
    exec(
        &mut runtime,
        "UPDATE planner_old.board_columns SET wip_limit = 1 WHERE id = 3",
    )
    .await;
    assert_eq!(
        text(
            &mut runtime,
            "SELECT CAST(GROUP_CONCAT(COALESCE(wip_limit, 'null') ORDER BY id) AS CHAR) \
             FROM planner_old.board_columns"
        )
        .await
        .as_deref(),
        Some("null,65535,1,null")
    );
    for sql in [
        "UPDATE planner_old.board_columns SET wip_limit = 3 WHERE id = 1",
        "UPDATE planner_old.board_columns SET wip_limit = 3 WHERE id = 4",
        "UPDATE planner_old.board_columns SET wip_limit = 0 WHERE id = 2",
    ] {
        let error = refused(&mut runtime, sql).await;
        assert!(
            error.contains("ck_board_columns_wip") || error.contains("4025"),
            "{sql}: {error}"
        );
    }
    exec(
        &mut runtime,
        "UPDATE planner_old.board_columns SET wip_limit = NULL WHERE id IN (2, 3)",
    )
    .await;
    assert_eq!(
        scalar(
            root,
            "SELECT COUNT(*) FROM mysql.columns_priv WHERE Db = 'planner_old' \
             AND Table_name = 'board_columns'"
        )
        .await,
        0
    );
}

#[tokio::test]
async fn project_migration_4_adds_the_wip_limit_and_its_check() {
    let set = TestMariaDb::fresh_set().await;
    let migrator = migrator(&config(&set));
    setup_central(&migrator).await;
    let mut migration = connect(&set, &set.migration).await;
    project_at_version_zero(&mut migration, "old").await;
    let target = SchemaTarget::Project(project("old"));
    for number in 1..=3 {
        finish_migration(&migrator, &target, number, 0).await;
    }
    let database = "planner_old";
    let mut root = root(&set).await;
    assert_eq!(wip_column(&mut root, database).await, None, "version 3");

    // A board at version 3: `open`, two tag columns, `closed`.
    for sql in [
        "INSERT INTO planner_old.tags (id, name) VALUES (1, 'doing'), (2, 'review')",
        "INSERT INTO planner_old.boards (id, name) VALUES (1, 'B')",
        "INSERT INTO planner_old.board_columns (id, board_id, kind, tag_id, position) VALUES \
         (1, 1, 'open', NULL, NULL), (2, 1, 'tag', 1, 0), (3, 1, 'tag', 2, 1), \
         (4, 1, 'closed', NULL, NULL)",
    ] {
        exec(&mut root, sql).await;
    }

    // Migration 4 is `board_wip_limit` (D33): two DDL steps, no GRANT step (TOQ-056). Migration 5
    // (`migration_list_totals.rs`) follows it.
    let migration_4 = PROJECT_CATALOGUE
        .iter()
        .find(|m| m.number == 4)
        .expect("project migration 4");
    assert_eq!(migration_4.name, "board_wip_limit");
    assert_eq!(PROJECT_SCHEMA_VERSION, 5);
    assert_eq!(migration_4.steps.len(), 2);

    // Interrupted after step 0's statement ran, its counter not moved: step 0 runs again on
    // resumption, a no-op by `IF NOT EXISTS` (D20).
    run_steps(&migrator, &target, 4, 0, 0).await;
    migrator.close().await.expect("close");
    exec(
        &mut root,
        "ALTER TABLE planner_old.board_columns ADD COLUMN IF NOT EXISTS wip_limit \
         SMALLINT UNSIGNED NULL AFTER position",
    )
    .await;
    // Step 0 resumed, then interrupted after step 1's statement ran, its counter not moved:
    // on resumption the guard sees the constraint and skips the step.
    let second = schema_support::migrator(&config(&set));
    run_steps(&second, &target, 4, 0, 1).await;
    second.close().await.expect("close");
    assert_eq!(wip_checks(&mut root, database).await, 0, "after step 0");
    exec(
        &mut root,
        "ALTER TABLE planner_old.board_columns ADD CONSTRAINT ck_board_columns_wip \
         CHECK (wip_limit IS NULL OR (kind = 'tag' AND wip_limit >= 1))",
    )
    .await;
    assert_eq!(wip_checks(&mut root, database).await, 1);
    let third = schema_support::migrator(&config(&set));
    finish_migration(&third, &target, 4, 1).await;
    assert_eq!(wip_checks(&mut root, database).await, 1, "one constraint");

    assert_eq!(
        wip_column(&mut root, database).await,
        Some(("smallint(5) unsigned".to_owned(), "YES".to_owned()))
    );
    assert_eq!(
        position(&mut root, database, "wip_limit").await,
        position(&mut root, database, "position").await + 1,
        "after position"
    );
    assert_eq!(
        scalar(
            &mut root,
            "SELECT COUNT(*) FROM planner_old.board_columns WHERE wip_limit IS NULL"
        )
        .await,
        4,
        "NULL on every existing column"
    );

    check_runtime_account(&set, &mut root).await;
    third.close().await.expect("close");
}
