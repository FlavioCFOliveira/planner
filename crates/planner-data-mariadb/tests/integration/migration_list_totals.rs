//! Project migration 5, `list_totals`, against MariaDB 11.8 (testing.md Integration tests, Migration 5
//! (project); database-schema.md D34, D35; rmp #304).
//!
//! A project database at version 4, the one of release 0.2.0, with Work Items and an audit log that has
//! unused ids, migrates: `audit_checkpoint` holds the count of the log as it is and the total of a page
//! is that of `COUNT(*)`; `work_items` has the index `ix_work_items_state`; no row changes; a re-run of
//! any step after an interruption changes nothing; the runtime account reads and updates the row and
//! can neither add nor remove one. The generic tests of `migrator.rs` resume every catalogue
//! migration after each step and compare a provisioned project with one migrated from migration 1.

use crate::schema_support;

use planner_data::migrator::{ISchemaMigrator, SchemaTarget};
use planner_data::page::{Order, PageRequest};
use planner_data::query::AuditQuery;
use planner_data::repositories::IProjectAuditLogRepository;
use planner_data_mariadb::catalogue::{PROJECT_CATALOGUE, PROJECT_SCHEMA_VERSION};
use planner_data_mariadb::pool::open_pool;
use planner_data_mariadb::repositories::project::ProjectAuditLogRepository;
use planner_testkit::mariadb::TestMariaDb;
use schema_support::{
    config, connect, exec, finish_migration, migrator, project, project_at_version_zero, root,
    run_steps, scalar, setup_central, try_exec,
};

/// `ER_TABLEACCESS_DENIED_ERROR`.
const TABLE_ACCESS_DENIED: u16 = 1142;

/// Entries of the log before the migration, of ids 1 to 900 without every tenth.
const ENTRIES: i64 = 810;

#[allow(
    clippy::too_many_lines,
    reason = "one storage scenario, read top to bottom"
)]
#[tokio::test]
async fn project_migration_5_counts_the_log_and_indexes_the_state() {
    let set = TestMariaDb::fresh_set().await;
    let migrator = migrator(&config(&set));
    setup_central(&migrator).await;
    let mut migration = connect(&set, &set.migration).await;
    project_at_version_zero(&mut migration, "old").await;
    let target = SchemaTarget::Project(project("old"));
    for number in 1..=4 {
        finish_migration(&migrator, &target, number, 0).await;
    }
    let mut root = root(&set).await;
    for sql in [
        "INSERT INTO planner_old.work_items (kind, title, description, closeddt) \
         SELECT 'task', CONCAT('w', seq), 'd', IF(seq % 4, '2026-01-02 17:30:05.250', NULL) \
         FROM planner_old.seq_1_to_400",
        "INSERT INTO planner_old.audit_log (id, createddt, user_id, deviceid, action, entity, \
         entityid) SELECT seq, '2026-01-02 17:30:05.250', 1, 'GUI', 'create', 'workitem', seq \
         FROM planner_old.seq_1_to_900 WHERE seq % 10",
    ] {
        exec(&mut root, sql).await;
    }
    let sums = "SELECT CAST(SUM(CRC32(CONCAT_WS('|', id, kind, title, closeddt))) AS SIGNED) \
                FROM planner_old.work_items";
    let before = scalar(&mut root, sums).await;

    let migration_5 = PROJECT_CATALOGUE
        .iter()
        .find(|m| m.number == 5)
        .expect("project migration 5");
    assert_eq!(migration_5.name, "list_totals");
    assert_eq!(PROJECT_SCHEMA_VERSION, 6);
    let steps = u16::try_from(migration_5.steps.len()).expect("few steps");
    assert_eq!(steps, 4, "the table, its grant, its row, the index");

    // Interrupted after the table was created but before the counter of its step moved, then after
    // the index was added: each statement runs again and changes nothing (D20).
    run_steps(&migrator, &target, 5, 0, 1).await;
    exec(
        &mut root,
        "UPDATE planner_old.schema_version SET step = 0 WHERE id = 1",
    )
    .await;
    migrator.close().await.expect("close");
    let second = schema_support::migrator(&config(&set));
    run_steps(&second, &target, 5, 0, steps - 1).await;
    exec(
        &mut root,
        "ALTER TABLE planner_old.work_items \
         ADD INDEX IF NOT EXISTS ix_work_items_state (closeddt, kind)",
    )
    .await;
    second.close().await.expect("close");
    let third = schema_support::migrator(&config(&set));
    finish_migration(&third, &target, 5, steps - 1).await;
    // The repository reads the columns of migration 6 (`migration_audit_filter.rs`).
    finish_migration(&third, &target, 6, 0).await;
    third.close().await.expect("close");

    for (sql, expected) in [
        (sums, before),
        ("SELECT COUNT(*) FROM planner_old.audit_log", ENTRIES),
        ("SELECT COUNT(*) FROM planner_old.audit_checkpoint", 1),
        (
            "SELECT CAST(entries AS SIGNED) FROM planner_old.audit_checkpoint",
            ENTRIES,
        ),
        (
            "SELECT CAST(upto_id AS SIGNED) FROM planner_old.audit_checkpoint",
            899,
        ),
        (
            "SELECT COUNT(*) FROM information_schema.STATISTICS WHERE TABLE_SCHEMA = 'planner_old' \
             AND INDEX_NAME = 'ix_work_items_state' AND (SEQ_IN_INDEX, COLUMN_NAME) IN \
             ((1, 'closeddt'), (2, 'kind'))",
            2,
        ),
    ] {
        assert_eq!(scalar(&mut root, sql).await, expected, "{sql}");
    }

    // The total, before and after a write of the runtime account.
    let pool = open_pool(&config(&set)).await.expect("runtime pool");
    let log = ProjectAuditLogRepository::new(pool);
    let name = project("old");
    let total = async || {
        let request = PageRequest {
            offset: 0,
            limit: 10,
            order: Order::Desc,
        };
        let page = log
            .page(None, &name, &AuditQuery::default(), &request)
            .await
            .expect("page");
        (i64::from(page.page.total), page.counted)
    };
    assert_eq!(total().await, (ENTRIES, 0));
    let mut runtime = connect(&set, &set.runtime).await;
    exec(
        &mut runtime,
        "INSERT INTO planner_old.audit_log (createddt, user_id, deviceid, action, entity, entityid) \
         VALUES ('2026-01-03 00:00:00', 1, 'GUI', 'create', 'workitem', 1)",
    )
    .await;
    assert_eq!(total().await, (ENTRIES + 1, 1));
    let last = log.last_id(None, &name).await.expect("last").expect("some");
    assert!(log.store_count(None, &name, last).await.expect("store"));
    assert_eq!(total().await, (ENTRIES + 1, 0));
    for sql in [
        "INSERT INTO planner_old.audit_checkpoint (id, upto_id, entries) VALUES (1, 0, 0)",
        "DELETE FROM planner_old.audit_checkpoint",
    ] {
        assert_eq!(
            try_exec(&mut runtime, sql).await,
            Some(TABLE_ACCESS_DENIED),
            "{sql}"
        );
    }
}
