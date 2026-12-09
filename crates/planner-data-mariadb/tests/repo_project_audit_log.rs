//! `ProjectAuditLogRepository` on the real storage (task #45; DA3, T2, LA16, LA19; L5).

#![allow(
    clippy::too_many_lines,
    reason = "each test is one storage scenario, read top to bottom"
)]

mod support_repo;

use planner_data::capabilities::{ICreateRepository, IReadRepository};
use planner_data::page::{LockMode, Order, PageRequest};
use planner_data::repositories::{IProjectAuditLogRepository, ProjectAuditLogFilter};
use planner_data_mariadb::repositories::project::ProjectAuditLogRepository;
use planner_data_mariadb::validation::{RULE_DATE_RANGE, RULE_LIMIT};
use planner_domain::entities::{AuditChange, AuditEntry, NewAuditEntry};
use planner_domain::enums::{AuditAction, ProjectAuditEntity};
use planner_domain::ids::{AuditEntryId, BoardColumnId, UserId};
use planner_domain::time::UtcDateTimeMs;
use planner_domain::values::DeviceId;
use support_repo::{
    Env, MEDIUMINT_MAX, assert_invalid, assert_other, database, dt_ms, set_auto_increment,
};

/// The `changes` every test entry records: one name-only field of each entity used here.
fn changes(entity: ProjectAuditEntity) -> Vec<AuditChange> {
    match entity {
        ProjectAuditEntity::Comment => vec![AuditChange::name_only("text")],
        ProjectAuditEntity::Board => vec![AuditChange::card_order(BoardColumnId::new(3))],
        ProjectAuditEntity::Sprint => vec![AuditChange::name_only("goal")],
        ProjectAuditEntity::WorkItem
        | ProjectAuditEntity::Tag
        | ProjectAuditEntity::Release
        | ProjectAuditEntity::Project => vec![AuditChange::name_only("desc")],
    }
}

fn entry(
    at: UtcDateTimeMs,
    device: &str,
    entity: ProjectAuditEntity,
    entityid: u32,
) -> NewAuditEntry<ProjectAuditEntity> {
    NewAuditEntry::new(
        at,
        UserId::new(MEDIUMINT_MAX).expect("in range"),
        DeviceId::new(device).expect("valid device"),
        AuditAction::Modify,
        entity,
        entityid,
        Some(changes(entity)),
    )
    .expect("modify entry with changes")
}

fn id(n: u32) -> AuditEntryId {
    AuditEntryId::new(n)
}

fn ids(entries: &[AuditEntry<ProjectAuditEntity>]) -> Vec<AuditEntryId> {
    entries.iter().map(|e| e.id).collect()
}

fn page(after: Option<AuditEntryId>, limit: u16, order: Order) -> PageRequest<AuditEntryId> {
    PageRequest {
        after,
        limit,
        order,
    }
}

#[tokio::test]
async fn create_create_many_read_and_pages() {
    let (env, p) = Env::project().await;
    let repo = ProjectAuditLogRepository::new(env.pool.clone());
    // Milliseconds are stored and read back (FR-AUD-020, D30).
    let at = dt_ms(2026, 11, 30, (9, 30, 0), 120);
    let cli = "ABCDEFGHIJKLMNOPQRSTUVWX";
    let filter = ProjectAuditLogFilter {};

    let first = repo
        .create(None, &p, &entry(at, "GUI", ProjectAuditEntity::WorkItem, 1))
        .await
        .expect("create");
    assert_eq!(first, id(1));
    let got = repo
        .get(None, &p, &first)
        .await
        .expect("get")
        .expect("exists");
    assert_eq!(got.createddt(), at);
    assert_eq!(
        got.changes(),
        Some(changes(ProjectAuditEntity::WorkItem).as_slice())
    );
    assert_eq!(got.user(), UserId::new(MEDIUMINT_MAX).expect("in range"));
    assert_eq!(got.deviceid().as_str(), "GUI");
    assert_eq!(got.action(), AuditAction::Modify);
    assert_eq!(
        (got.entity(), got.entityid()),
        (ProjectAuditEntity::WorkItem, 1)
    );

    // create_many in slice order; entityid at the INT UNSIGNED maximum.
    let batch = [
        entry(at, cli, ProjectAuditEntity::Comment, 2),
        entry(at, "GUI", ProjectAuditEntity::Board, u32::MAX),
        entry(at, cli, ProjectAuditEntity::Project, 4),
    ];
    let mut tx = env.begin().await;
    repo.create_many(Some(&mut tx), &p, &batch)
        .await
        .expect("create many");
    env.commit(tx).await;
    repo.create_many(None, &p, &[]).await.expect("empty batch");
    for (n, expected) in (2..).zip(&batch) {
        let stored = repo
            .get(None, &p, &id(n))
            .await
            .expect("get")
            .expect("exists");
        assert_eq!(
            (
                stored.deviceid(),
                stored.entity(),
                stored.entityid(),
                stored.createddt(),
                stored.changes()
            ),
            (
                expected.deviceid(),
                expected.entity(),
                expected.entityid(),
                at,
                expected.changes()
            )
        );
    }
    assert!(repo.exists(None, &p, &id(4)).await.expect("exists"));
    assert!(!repo.exists(None, &p, &id(5)).await.expect("exists"));

    // Pages.
    let asc = repo
        .list(None, &p, &filter, &page(Some(id(1)), 2, Order::Asc))
        .await
        .expect("page");
    assert_eq!(
        (ids(&asc.items), asc.next),
        (vec![id(2), id(3)], Some(id(3)))
    );
    let desc = repo
        .list(None, &p, &filter, &page(Some(id(2)), 2, Order::Desc))
        .await
        .expect("page");
    assert_eq!((ids(&desc.items), desc.next), (vec![id(1)], None));

    // A 1,200-entry batch (two statements) in a transaction, then rolled back.
    let big: Vec<_> = (0..1_200)
        .map(|n| entry(at, "GUI", ProjectAuditEntity::Tag, n))
        .collect();
    let mut tx = env.begin().await;
    repo.create_many(Some(&mut tx), &p, &big)
        .await
        .expect("create many");
    assert_eq!(
        repo.list_locked(&mut tx, &p, &filter, LockMode::Shared)
            .await
            .expect("list locked")
            .len(),
        1_204
    );
    assert_eq!(
        repo.get_locked(&mut tx, &p, &id(1_204), LockMode::Exclusive)
            .await
            .expect("get locked")
            .map(|e| e.entityid()),
        Some(1_199)
    );
    env.rollback(tx).await;
    assert!(!repo.exists(None, &p, &id(5)).await.expect("rolled back"));
}

#[tokio::test]
async fn column_rules_and_full_range_ids() {
    let (env, p) = Env::project().await;
    let repo = ProjectAuditLogRepository::new(env.pool.clone());
    let closed = ProjectAuditLogRepository::new(env.closed_pool().await);
    let filter = ProjectAuditLogFilter {};

    repo.create(
        None,
        &p,
        &entry(
            dt_ms(1000, 1, 1, (0, 0, 0), 0),
            "GUI",
            ProjectAuditEntity::Sprint,
            0,
        ),
    )
    .await
    .expect("lower bound");
    repo.create(
        None,
        &p,
        &entry(
            dt_ms(9999, 12, 31, (23, 59, 59), 0),
            "GUI",
            ProjectAuditEntity::Release,
            0,
        ),
    )
    .await
    .expect("upper bound");
    let early = entry(
        dt_ms(999, 12, 31, (23, 59, 59), 0),
        "GUI",
        ProjectAuditEntity::Sprint,
        0,
    );
    for r in [&repo, &closed] {
        assert_invalid(
            r.create(None, &p, &early).await,
            "audit_log",
            "createddt",
            RULE_DATE_RANGE,
        );
        let batch = [
            entry(
                dt_ms(2026, 1, 1, (0, 0, 0), 0),
                "GUI",
                ProjectAuditEntity::Sprint,
                0,
            ),
            early.clone(),
        ];
        assert_invalid(
            r.create_many(None, &p, &batch).await,
            "audit_log",
            "createddt",
            RULE_DATE_RANGE,
        );
        assert_invalid(
            r.list(None, &p, &filter, &page(None, 0, Order::Asc)).await,
            "audit_log",
            "limit",
            RULE_LIMIT,
        );
    }
    assert_other(closed.get(None, &p, &id(1)).await);
    assert_eq!(
        ids(&repo
            .list(None, &p, &filter, &page(None, 10, Order::Asc))
            .await
            .expect("list")
            .items),
        [id(1), id(2)],
        "refused batches inserted nothing"
    );

    // `audit_log.id` is INT UNSIGNED in a project database: the full u32.
    set_auto_increment(&env, &database(&p), "audit_log", u32::MAX).await;
    let max = repo
        .create(
            None,
            &p,
            &entry(
                dt_ms(2026, 1, 1, (0, 0, 0), 0),
                "GUI",
                ProjectAuditEntity::Tag,
                1,
            ),
        )
        .await
        .expect("create");
    assert_eq!(max, id(u32::MAX));
    assert!(repo.get(None, &p, &max).await.expect("get").is_some());
    let last = repo
        .list(None, &p, &filter, &page(None, 1, Order::Desc))
        .await
        .expect("page");
    assert_eq!((ids(&last.items), last.next), (vec![max], Some(max)));
}
