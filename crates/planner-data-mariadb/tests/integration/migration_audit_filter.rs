//! Central migration 4 and project migration 6, `audit_filter`, against MariaDB 11.8 (testing.md
//! Integration tests; database-schema.md D36, D37).
//!
//! Databases of the version before, whose logs hold entries, migrate: the entries do not change; each log
//! has the indexes of its filter, and no longer `ix_audit_log_createddt`; the stored count of a
//! project's log is divided by action up to the point where it was, which is before the end of the log;
//! a re-run of any step after an interruption changes nothing; the runtime account reads the logs with
//! every filter and stores a new count, and its grants are those it had.

use crate::schema_support;

use planner_data::migrator::{ISchemaMigrator, SchemaTarget};
use planner_data::page::{Order, PageRequest};
use planner_data::query::{AuditQuery, AuditSearch};
use planner_data::repositories::{
    ActionCounts, ICentralAuditLogRepository, IProjectAuditLogRepository,
};
use planner_data_mariadb::catalogue::{
    CENTRAL_CATALOGUE, CENTRAL_SCHEMA_VERSION, PROJECT_CATALOGUE, PROJECT_SCHEMA_VERSION,
};
use planner_data_mariadb::pool::open_pool;
use planner_data_mariadb::repositories::central::CentralAuditLogRepository;
use planner_data_mariadb::repositories::project::ProjectAuditLogRepository;
use planner_domain::enums::AuditAction;
use planner_domain::ids::UserId;
use planner_domain::time::UtcDate;
use planner_testkit::clock::now;
use planner_testkit::mariadb::{Conn, TestMariaDb};
use schema_support::{
    config, connect, exec, finish_migration, migrator, project, project_at_version_zero, root,
    run_steps, scalar, setup_central, table_grants,
};

/// The columns of the indexes of the filter, in order, as `information_schema` gives them; and no
/// row for the index that they replace.
async fn check_indexes(root: &mut Conn, database: &str) {
    for (index, columns) in [
        ("ix_audit_log_action", &["action"][..]),
        ("ix_audit_log_user", &["user_id", "action", "createddt"]),
        ("ix_audit_log_date", &["createddt", "action"]),
        ("ix_audit_log_createddt", &[]),
    ] {
        let of = format!(
            "SELECT COUNT(*) FROM information_schema.STATISTICS WHERE TABLE_SCHEMA = '{database}' \
             AND TABLE_NAME = 'audit_log' AND INDEX_NAME = '{index}'"
        );
        let count = i64::try_from(columns.len()).expect("few");
        assert_eq!(scalar(root, &of).await, count, "{database}: {index}");
        for (at, column) in (1..).zip(columns) {
            let one = format!("{of} AND SEQ_IN_INDEX = {at} AND COLUMN_NAME = '{column}'");
            assert_eq!(scalar(root, &one).await, 1, "{database}: {index} {column}");
        }
    }
}

/// The entries 1 to 900 of the log of `database` without every tenth: one action in three each, users 1
/// and 2, one entry an hour from the start of 2026.
async fn fill(root: &mut Conn, database: &str, entity: &str) {
    exec(
        root,
        &format!(
            "INSERT INTO {database}.audit_log (id, createddt, user_id, deviceid, action, entity, \
             entityid) SELECT seq, '2026-01-01' + INTERVAL seq HOUR, 1 + seq % 2, 'GUI', \
             ELT(1 + seq % 3, 'create', 'modify', 'delete'), '{entity}', seq \
             FROM {database}.seq_1_to_900 WHERE seq % 10"
        ),
    )
    .await;
}

/// A sum over every column of every entry of the log of `database`.
async fn sum(root: &mut Conn, database: &str) -> i64 {
    let sql = format!(
        "SELECT CAST(SUM(CRC32(CONCAT_WS('|', id, createddt, user_id, deviceid, action, entity, \
         entityid, IFNULL(changes, '-')))) AS SIGNED) FROM {database}.audit_log"
    );
    scalar(root, &sql).await
}

/// The number of entries of the log of `database` under `condition`.
async fn count(root: &mut Conn, database: &str, condition: &str) -> u32 {
    let sql = format!("SELECT COUNT(*) FROM {database}.audit_log WHERE {condition}");
    u32::try_from(scalar(root, &sql).await).expect("few")
}

/// The number of entries of each action under `condition`.
async fn counts(root: &mut Conn, database: &str, condition: &str) -> ActionCounts {
    let mut of = async |action: &str| {
        count(
            root,
            database,
            &format!("action = '{action}' AND {condition}"),
        )
        .await
    };
    ActionCounts {
        create: of("create").await,
        modify: of("modify").await,
        delete: of("delete").await,
    }
}

/// The filters read after a migration, each with the condition that selects the same entries.
fn queries() -> Vec<(AuditQuery, &'static str)> {
    let day = |text: &str| Some(UtcDate::parse(text).expect("a date"));
    let user = UserId::new(2).expect("in range");
    vec![
        (AuditQuery::default(), "TRUE"),
        (
            AuditQuery {
                search: Some(AuditSearch::Object(44)),
                ..AuditQuery::default()
            },
            "entityid = 44",
        ),
        (
            AuditQuery {
                search: Some(AuditSearch::Users(vec![user])),
                ..AuditQuery::default()
            },
            "user_id = 2",
        ),
        (
            AuditQuery {
                from: day("2026-01-10"),
                to: day("2026-01-12"),
                ..AuditQuery::default()
            },
            "createddt >= '2026-01-10' AND createddt < '2026-01-13'",
        ),
        (
            AuditQuery {
                search: Some(AuditSearch::Users(vec![user])),
                from: day("2026-01-10"),
                ..AuditQuery::default()
            },
            "user_id = 2 AND createddt >= '2026-01-10'",
        ),
    ]
}

const FIRST: PageRequest = PageRequest {
    offset: 0,
    limit: 10,
    order: Order::Desc,
};

#[tokio::test]
async fn central_migration_4_indexes_the_filter_of_the_audit_log() {
    let set = TestMariaDb::fresh_set().await;
    let first = migrator(&config(&set));
    let central = SchemaTarget::Central;
    first.bootstrap(now()).await.expect("bootstrap");
    for number in 1..=3 {
        finish_migration(&first, &central, number, 0).await;
    }
    let mut root = root(&set).await;
    fill(&mut root, "planner", "user").await;
    let before = sum(&mut root, "planner").await;
    let grants = table_grants(&mut root, "planner", &set.runtime.user).await;

    let migration = CENTRAL_CATALOGUE
        .iter()
        .find(|m| m.number == 4)
        .expect("central migration 4");
    assert_eq!(migration.name, "audit_filter");
    assert_eq!((CENTRAL_SCHEMA_VERSION, migration.steps.len()), (4, 1));

    // Interrupted after the statement ran, its counter not moved: it runs again, a no-op (D20).
    exec(
        &mut root,
        "ALTER TABLE planner.audit_log ADD INDEX IF NOT EXISTS ix_audit_log_action (action), \
         ADD INDEX IF NOT EXISTS ix_audit_log_user (user_id, action, createddt), \
         ADD INDEX IF NOT EXISTS ix_audit_log_date (createddt, action), \
         DROP INDEX IF EXISTS ix_audit_log_createddt",
    )
    .await;
    finish_migration(&first, &central, 4, 0).await;
    first.close().await.expect("close");

    check_indexes(&mut root, "planner").await;
    assert_eq!(sum(&mut root, "planner").await, before);
    assert_eq!(
        table_grants(&mut root, "planner", &set.runtime.user).await,
        grants
    );
    let pool = open_pool(&config(&set)).await.expect("runtime pool");
    let log = CentralAuditLogRepository::new(pool);
    for (query, condition) in queries() {
        let page = log.page(None, &query, &FIRST).await.expect("page");
        let expected = counts(&mut root, "planner", condition).await;
        assert_eq!(page.counts, expected, "{condition}");
        let total = expected.create + expected.modify + expected.delete;
        assert!(total > 0, "{condition}");
        assert_eq!(page.page.total, total, "{condition}");
    }
}

#[allow(
    clippy::too_many_lines,
    reason = "one storage scenario, read top to bottom"
)]
#[tokio::test]
async fn project_migration_6_indexes_the_filter_and_divides_the_count() {
    let set = TestMariaDb::fresh_set().await;
    let first = migrator(&config(&set));
    setup_central(&first).await;
    let mut migration = connect(&set, &set.migration).await;
    project_at_version_zero(&mut migration, "old").await;
    let target = SchemaTarget::Project(project("old"));
    for number in 1..=5 {
        finish_migration(&first, &target, number, 0).await;
    }
    let database = "planner_old";
    let mut root = root(&set).await;
    fill(&mut root, database, "workitem").await;
    // A count stored at entry 600, as the periodic task of version 5 leaves it, and entries after it.
    exec(
        &mut root,
        "UPDATE planner_old.audit_checkpoint SET upto_id = 600, \
         entries = (SELECT COUNT(*) FROM planner_old.audit_log WHERE id <= 600) WHERE id = 1",
    )
    .await;
    let before = sum(&mut root, database).await;
    let grants = table_grants(&mut root, database, &set.runtime.user).await;

    let migration_6 = PROJECT_CATALOGUE
        .iter()
        .find(|m| m.number == 6)
        .expect("project migration 6");
    assert_eq!(migration_6.name, "audit_filter");
    assert_eq!(PROJECT_SCHEMA_VERSION, 6);
    assert_eq!(
        migration_6.steps.len(),
        4,
        "the indexes, the columns, the counts, the CHECK"
    );

    // Interrupted after each statement ran and before the counter of its step moved: each runs
    // again and changes nothing (D20).
    run_steps(&first, &target, 6, 0, 3).await;
    exec(
        &mut root,
        "UPDATE planner_old.schema_version SET step = 0 WHERE id = 1",
    )
    .await;
    first.close().await.expect("close");
    let second = migrator(&config(&set));
    run_steps(&second, &target, 6, 0, 3).await;
    exec(
        &mut root,
        "ALTER TABLE planner_old.audit_checkpoint ADD CONSTRAINT ck_audit_checkpoint_actions \
         CHECK (create_entries + modify_entries + delete_entries = entries)",
    )
    .await;
    second.close().await.expect("close");
    let third = migrator(&config(&set));
    finish_migration(&third, &target, 6, 3).await;
    third.close().await.expect("close");

    check_indexes(&mut root, database).await;
    assert_eq!(sum(&mut root, database).await, before);
    assert_eq!(
        table_grants(&mut root, database, &set.runtime.user).await,
        grants
    );
    let stored = counts(&mut root, database, "id <= 600").await;
    for (column, expected) in [
        ("upto_id", 600),
        ("entries", count(&mut root, database, "id <= 600").await),
        ("create_entries", stored.create),
        ("modify_entries", stored.modify),
        ("delete_entries", stored.delete),
    ] {
        let sql = format!("SELECT CAST({column} AS SIGNED) FROM planner_old.audit_checkpoint");
        assert_eq!(
            scalar(&mut root, &sql).await,
            i64::from(expected),
            "{column}"
        );
    }

    // The runtime account reads with every filter, stores a new count and reads the same numbers.
    let pool = open_pool(&config(&set)).await.expect("runtime pool");
    let log = ProjectAuditLogRepository::new(pool);
    let name = project("old");
    let unread = count(&mut root, database, "id > 600").await;
    for counted in [unread, 0] {
        for (query, condition) in queries() {
            for action in [None, Some(AuditAction::Modify)] {
                let query = AuditQuery {
                    action,
                    ..query.clone()
                };
                let page = log.page(None, &name, &query, &FIRST).await.expect("page");
                let expected = counts(&mut root, database, condition).await;
                assert_eq!(page.counts, expected, "{condition}");
                let total = match action {
                    None => expected.create + expected.modify + expected.delete,
                    Some(_) => expected.modify,
                };
                assert_eq!(page.page.total, total, "{condition}");
                let whole = query.search.is_none() && query.from.is_none();
                assert_eq!(page.counted, if whole { counted } else { 0 }, "{condition}");
            }
        }
        let last = log.last_id(None, &name).await.expect("last").expect("some");
        let stored = log.store_count(None, &name, last).await.expect("store");
        assert_eq!(stored, counted > 0, "stored once");
    }
}
