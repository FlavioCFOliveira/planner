//! `ProjectAuditLogRepository` on the real storage (task #45; DA3, T2, LA16, LA19; L5).

#![allow(
    clippy::too_many_lines,
    reason = "each test is one storage scenario, read top to bottom"
)]

use crate::support_repo;

use planner_data::capabilities::{ICreateRepository, IReadRepository};
use planner_data::page::{LockMode, Order, PageRequest};
use planner_data::query::{AuditQuery, AuditSearch};
use planner_data::repositories::{
    ActivityFilter, ActivityKey, ActivityPage, ICommentRepository, IProjectAuditLogRepository,
    ProjectAuditLogFilter,
};
use planner_data_mariadb::repositories::project::{CommentRepository, ProjectAuditLogRepository};
use planner_data_mariadb::validation::{RULE_DATE_RANGE, RULE_LIMIT};
use planner_domain::entities::{AuditChange, AuditEntry, NewAuditEntry, NewComment};
use planner_domain::enums::{AuditAction, CommentKind, ProjectAuditEntity, WorkItemKind};
use planner_domain::ids::{AuditEntryId, BoardColumnId, CommentId, UserId, WorkItemId};
use planner_domain::time::UtcDateTimeMs;
use planner_domain::values::{DeviceId, LongText, ProjectName};
use support_repo::{
    Env, MEDIUMINT_MAX, assert_empty, assert_invalid, assert_other, audit_entries, audit_queries,
    create_work_item, database, dt, dt_ms, set_auto_increment, wanted,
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

fn page(offset: u64, limit: u16, order: Order) -> PageRequest {
    PageRequest {
        offset,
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
        .list(None, &p, &filter, &page(1, 2, Order::Asc))
        .await
        .expect("page");
    assert_eq!((ids(&asc.items), asc.total), (vec![id(2), id(3)], 4));
    let desc = repo
        .list(None, &p, &filter, &page(3, 2, Order::Desc))
        .await
        .expect("page");
    assert_eq!((ids(&desc.items), desc.total), (vec![id(1)], 4));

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
            r.list(None, &p, &filter, &page(0, 0, Order::Asc)).await,
            "audit_log",
            "limit",
            RULE_LIMIT,
        );
    }
    assert_other(closed.get(None, &p, &id(1)).await);
    assert_eq!(
        ids(&repo
            .list(None, &p, &filter, &page(0, 10, Order::Asc))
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
        .list(None, &p, &filter, &page(0, 1, Order::Desc))
        .await
        .expect("page");
    assert_eq!(ids(&last.items), [max]);
}

/// A comment of `wiid` created at 09:30:`second`.
async fn comment(env: &Env, p: &ProjectName, wiid: WorkItemId, second: u8) -> ActivityKey {
    let new = NewComment::new(
        wiid,
        CommentKind::Note,
        LongText::new("note").expect("valid"),
        UserId::new(7).expect("in range"),
        dt(2026, 11, 30, 9, 30, second),
    );
    let id = CommentRepository::new(env.pool.clone())
        .create(None, p, &new)
        .await
        .expect("create comment");
    ActivityKey::Comment(id)
}

/// The activity of a Work Item merges its comments and its own entries by second, an entry
/// before a comment of the same second, then by id; `desc` is the exact reverse; the counts do
/// not depend on the filter or the page (FR-CMT-002, FR-AUD-010).
#[tokio::test]
async fn work_item_activity_order_filters_and_pages() {
    let (env, p) = Env::project().await;
    let repo = ProjectAuditLogRepository::new(env.pool.clone());
    let wiid = create_work_item(&env, &p, WorkItemKind::Task).await;
    let other = create_work_item(&env, &p, WorkItemKind::Task).await;
    let at = |second, ms| dt_ms(2026, 11, 30, (9, 30, second), ms);
    let log = async |at, entity, entityid| {
        ActivityKey::Entry(
            repo.create(None, &p, &entry(at, "GUI", entity, entityid))
                .await
                .expect("create entry"),
        )
    };
    let item = ProjectAuditEntity::WorkItem;

    // Written out of date order. Seconds 1 and 3 hold one type each; second 2 holds two
    // comments, stored as 09:30:02.000, and two entries with later milliseconds, the first
    // written with the later ones.
    let late = log(at(3, 0), item, wiid.get()).await;
    let c1 = comment(&env, &p, wiid, 2).await;
    let e1 = log(at(2, 900), item, wiid.get()).await;
    let c2 = comment(&env, &p, wiid, 2).await;
    let e2 = log(at(2, 100), item, wiid.get()).await;
    let early = comment(&env, &p, wiid, 1).await;
    // Not of this activity: another Work Item, and other entities with the same id.
    log(at(2, 0), item, other.get()).await;
    comment(&env, &p, other, 2).await;
    log(at(2, 0), ProjectAuditEntity::Comment, wiid.get()).await;
    log(at(2, 0), ProjectAuditEntity::Sprint, wiid.get()).await;

    let read = async |wiid, filter, page: PageRequest| {
        let ActivityPage {
            items,
            comments,
            entries,
        } = repo
            .list_work_item_activity(None, &p, wiid, filter, &page)
            .await
            .expect("activity");
        (items, comments, entries)
    };
    for (filter, asc) in [
        (ActivityFilter::All, vec![early, e1, e2, c1, c2, late]),
        (ActivityFilter::Comments, vec![early, c1, c2]),
        (ActivityFilter::Entries, vec![e1, e2, late]),
    ] {
        let desc: Vec<ActivityKey> = asc.iter().rev().copied().collect();
        for (order, expected) in [(Order::Asc, asc), (Order::Desc, desc)] {
            assert_eq!(
                read(wiid, filter, page(0, 50, order)).await,
                (expected.clone(), 3, 3),
                "{filter:?} {order:?}"
            );
            // Consecutive pages give the whole list, each item once.
            let mut paged = Vec::new();
            for offset in (0..expected.len()).step_by(2) {
                let offset = u64::try_from(offset).expect("offset");
                let (items, comments, entries) = read(wiid, filter, page(offset, 2, order)).await;
                assert!(items.len() <= 2);
                assert_eq!((comments, entries), (3, 3));
                paged.extend(items);
            }
            assert_eq!(paged, expected, "{filter:?} {order:?}");
            // At and beyond the end.
            let end = u64::try_from(expected.len()).expect("offset");
            for offset in [end, end + 10, u64::MAX] {
                assert_eq!(
                    read(wiid, filter, page(offset, 2, order)).await,
                    (Vec::new(), 3, 3)
                );
            }
        }
    }
    let (items, comments, entries) =
        read(other, ActivityFilter::All, page(0, 50, Order::Asc)).await;
    assert_eq!((items.len(), comments, entries), (2, 1, 1));
    let unknown = WorkItemId::new(MEDIUMINT_MAX).expect("in range");
    assert_eq!(
        read(unknown, ActivityFilter::All, page(0, 50, Order::Asc)).await,
        (Vec::new(), 0, 0)
    );
    // In the caller's transaction too.
    let mut tx = env.begin().await;
    let first = repo
        .list_work_item_activity(
            Some(&mut tx),
            &p,
            wiid,
            ActivityFilter::All,
            &page(0, 1, Order::Asc),
        )
        .await
        .expect("activity");
    env.rollback(tx).await;
    assert_eq!(first.items, [early]);
    assert_invalid(
        repo.list_work_item_activity(None, &p, wiid, ActivityFilter::All, &page(0, 0, Order::Asc))
            .await,
        "audit_log",
        "limit",
        RULE_LIMIT,
    );
}

/// The reads by id give each existing row once, in ascending id, over more than one statement;
/// the ends of a Work Item are its `create` entry and its newest by date.
#[tokio::test]
async fn reads_by_ids_and_work_item_ends() {
    let (env, p) = Env::project().await;
    let repo = ProjectAuditLogRepository::new(env.pool.clone());
    let comments = CommentRepository::new(env.pool.clone());
    let wiid = create_work_item(&env, &p, WorkItemKind::Task).await;
    let item = ProjectAuditEntity::WorkItem;
    let at = |ms| dt_ms(2026, 11, 30, (9, 30, 0), ms);

    let none = repo.work_item_ends(None, &p, wiid).await.expect("ends");
    assert_eq!((none.created, none.newest), (None, None));

    let create = NewAuditEntry::new(
        at(100),
        UserId::new(7).expect("in range"),
        DeviceId::new("GUI").expect("valid device"),
        AuditAction::Create,
        item,
        wiid.get(),
        None,
    )
    .expect("create entry");
    let created = repo.create(None, &p, &create).await.expect("create");
    let ends = repo.work_item_ends(None, &p, wiid).await.expect("ends");
    assert_eq!(ends.created.map(|e| e.id), Some(created));
    assert_eq!(ends.newest.map(|e| e.id), Some(created));

    // The newest is by date, not by id; another Work Item and another entity do not count.
    let newest = repo
        .create(None, &p, &entry(at(300), "GUI", item, wiid.get()))
        .await
        .expect("create");
    for other in [
        entry(at(200), "GUI", item, wiid.get()),
        entry(at(400), "GUI", item, wiid.get() + 1),
        entry(at(400), "GUI", ProjectAuditEntity::Tag, wiid.get()),
    ] {
        repo.create(None, &p, &other).await.expect("create");
    }
    let ends = repo.work_item_ends(None, &p, wiid).await.expect("ends");
    assert_eq!(ends.created.map(|e| e.id), Some(created));
    assert_eq!(ends.newest.map(|e| e.id), Some(newest));

    let wanted = [id(3), id(1), id(3), id(99_999)];
    assert_eq!(
        ids(&repo.list_by_ids(None, &p, &wanted).await.expect("by ids")),
        [id(1), id(3)]
    );
    assert_empty(&repo.list_by_ids(None, &p, &[]).await.expect("no id"));
    // 1,200 ids: two statements, the existing ones in both ends of the order.
    let many: Vec<AuditEntryId> = (1..=1_200).rev().map(id).collect();
    assert_eq!(
        ids(&repo.list_by_ids(None, &p, &many).await.expect("many")),
        [id(1), id(2), id(3), id(4), id(5)]
    );

    comment(&env, &p, wiid, 1).await;
    comment(&env, &p, wiid, 2).await;
    let wanted = [2, 99, 1, 2].map(CommentId::new);
    let found = comments
        .list_by_ids(None, &p, &wanted)
        .await
        .expect("by ids");
    let found: Vec<CommentId> = found.iter().map(|c| c.id).collect();
    assert_eq!(found, [1, 2].map(CommentId::new));
}

/// D34: the total of a page is that of `COUNT(*)` before and after a count is stored, with ids
/// missing in the log, as a rollback leaves them; `counted` tells what the total read one by one. A
/// count is stored once: not behind the stored point, nor twice by two calls at once.
#[tokio::test]
async fn d34_the_total_is_exact_whatever_count_is_stored() {
    let (env, p) = Env::project().await;
    let repo = ProjectAuditLogRepository::new(env.pool.clone());
    let at = dt_ms(2026, 12, 29, (9, 0, 0), 1);
    let some = |n: u32| -> Vec<_> {
        (0..n)
            .map(|k| entry(at, "GUI", ProjectAuditEntity::WorkItem, k + 1))
            .collect()
    };
    let read = async |offset| {
        let found = repo
            .page(
                None,
                &p,
                &AuditQuery::default(),
                &page(offset, 2, Order::Desc),
            )
            .await
            .expect("page");
        let all = repo
            .list_all(None, &p, &ProjectAuditLogFilter {})
            .await
            .expect("every entry");
        assert_eq!(usize::try_from(found.page.total).expect("few"), all.len());
        (found.page.total, found.counted)
    };
    assert_eq!(repo.last_id(None, &p).await.expect("last"), None);
    assert_eq!(read(0).await, (0, 0), "an empty log");

    repo.create_many(None, &p, &some(5)).await.expect("create");
    let mut tx = env.begin().await;
    repo.create_many(Some(&mut tx), &p, &some(3))
        .await
        .expect("create");
    env.rollback(tx).await;
    repo.create_many(None, &p, &some(4)).await.expect("create");
    assert_eq!(read(0).await, (9, 9), "no count stored");

    let last = repo.last_id(None, &p).await.expect("last").expect("some");
    assert!(last.get() > 9, "the rollback left ids unused: {last:?}");
    let (one, two) = tokio::join!(
        repo.store_count(None, &p, last),
        repo.store_count(None, &p, last)
    );
    assert_eq!(
        [one, two]
            .into_iter()
            .filter(|stored| matches!(stored, Ok(true)))
            .count(),
        1,
        "stored once"
    );
    assert_eq!(read(0).await, (9, 0), "every entry is in the stored count");
    assert!(
        !repo.store_count(None, &p, id(3)).await.expect("store"),
        "not back to an earlier entry"
    );
    repo.create_many(None, &p, &some(2)).await.expect("create");
    assert_eq!(read(0).await, (11, 2));
    // The counts by action come with every page, so the last one reads the entries too (D37).
    assert_eq!(read(10).await, (11, 2), "the last page");
    assert_eq!(read(50).await, (11, 2), "beyond the end");

    // In a transaction that began before a new count was stored, the count and the entries are
    // those of its snapshot.
    let mut tx = env.begin().await;
    let before = repo
        .page(
            Some(&mut tx),
            &p,
            &AuditQuery::default(),
            &page(0, 1, Order::Asc),
        )
        .await
        .expect("page");
    repo.create_many(None, &p, &some(6)).await.expect("create");
    let last = repo.last_id(None, &p).await.expect("last").expect("some");
    assert!(repo.store_count(None, &p, last).await.expect("store"));
    let after = repo
        .page(
            Some(&mut tx),
            &p,
            &AuditQuery::default(),
            &page(0, 1, Order::Asc),
        )
        .await
        .expect("page");
    assert_eq!(after, before);
    env.rollback(tx).await;
    assert_eq!(read(0).await, (17, 0));
}

/// BR-AUD-003, FR-AUD-023, FR-AUD-025: the pages, the totals and the counts by action of every
/// filter are those of the whole log read entry by entry, in both orders, before and after a count is
/// stored in the middle of the log and at its end (D36, D37).
#[tokio::test]
async fn br_aud_003_the_pages_and_counts_of_every_filter() {
    let (env, p) = Env::project().await;
    let repo = ProjectAuditLogRepository::new(env.pool.clone());
    let new = audit_entries(&ProjectAuditEntity::ALL, |entity| Some(changes(entity)));
    repo.create_many(None, &p, &new).await.expect("create");
    for stored in [None, Some(id(25)), Some(id(60))] {
        if let Some(upto) = stored {
            assert!(repo.store_count(None, &p, upto).await.expect("store"));
        }
        let log = repo
            .list_all(None, &p, &ProjectAuditLogFilter {})
            .await
            .expect("every entry");
        assert_eq!(log.len(), 60);
        for query in audit_queries() {
            let (mut expected, counts) = wanted(&log, &query);
            for order in [Order::Asc, Order::Desc] {
                for offset in [0, 4] {
                    let found = repo
                        .page(None, &p, &query, &page(offset, 7, order))
                        .await
                        .expect("page");
                    let at = usize::try_from(offset).expect("small");
                    let part: Vec<AuditEntryId> =
                        expected.iter().copied().skip(at).take(7).collect();
                    assert_eq!(ids(&found.page.items), part, "{query:?} {order:?} {offset}");
                    assert_eq!(found.page.total as usize, expected.len(), "{query:?}");
                    assert_eq!(found.counts, counts, "{query:?}");
                }
                expected.reverse();
            }
        }
    }
    // A list of users far beyond the parameters of a statement.
    let users = (1..=70_000)
        .map(|n| UserId::new(n).expect("in range"))
        .collect();
    let query = AuditQuery {
        search: Some(AuditSearch::Users(users)),
        ..AuditQuery::default()
    };
    let found = repo
        .page(None, &p, &query, &page(0, 1, Order::Asc))
        .await
        .expect("page");
    assert_eq!(found.page.total, 60);
    assert_invalid(
        repo.page(None, &p, &AuditQuery::default(), &page(0, 0, Order::Asc))
            .await,
        "audit_log",
        "limit",
        RULE_LIMIT,
    );
}
