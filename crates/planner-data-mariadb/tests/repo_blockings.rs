//! `BlockingRepository` on the real storage (task #45; DA3, T2, LA16, LA19; BR-CLS-002,
//! FR-WI-023).

#![allow(
    clippy::too_many_lines,
    reason = "each test is one storage scenario, read top to bottom"
)]

mod support_repo;

use planner_data::capabilities::{
    ICreateRepository, IDeleteRepository, IReadRepository, IUpdateRepository,
};
use planner_data::error::{DataError, ForeignKeyKind};
use planner_data::page::{LockMode, Order, PageRequest};
use planner_data::repositories::{BlockingFilter, IBlockingRepository};
use planner_data_mariadb::repositories::project::{BlockingRepository, WorkItemRepository};
use planner_data_mariadb::validation::RULE_LIMIT;
use planner_domain::entities::{Blocking, BlockingKey};
use planner_domain::enums::WorkItemKind;
use planner_domain::ids::WorkItemId;
use planner_domain::values::ProjectName;
use std::time::{Duration, Instant};

use support_repo::{
    Env, MEDIUMINT_MAX, assert_fk, assert_invalid, assert_other, assert_retryable, assert_unique,
    create_work_item, database, dt_ms, set_auto_increment,
};

fn link(from: WorkItemId, to: WorkItemId) -> Blocking {
    Blocking::new((from, WorkItemKind::Issue), to).expect("valid link")
}

/// `lock_is_reachable` (shared) in a transaction of its own, rolled back.
async fn reachable(
    env: &Env,
    repo: &BlockingRepository,
    p: &ProjectName,
    from: WorkItemId,
    to: WorkItemId,
) -> bool {
    let mut tx = env.begin().await;
    let found = repo
        .lock_is_reachable(&mut tx, p, from, to, LockMode::Shared)
        .await
        .expect("reachable");
    env.rollback(tx).await;
    found
}

fn key(from: WorkItemId, to: WorkItemId) -> BlockingKey {
    BlockingKey {
        blocker: from,
        blocked: to,
    }
}

fn keys(links: &[Blocking]) -> Vec<BlockingKey> {
    links.iter().map(Blocking::key).collect()
}

fn page(after: Option<BlockingKey>, limit: u16, order: Order) -> PageRequest<BlockingKey> {
    PageRequest {
        after,
        limit,
        order,
    }
}

#[tokio::test]
async fn read_create_delete_and_reachability() {
    let (env, p) = Env::project().await;
    let repo = BlockingRepository::new(env.pool.clone());
    let wa = create_work_item(&env, &p, WorkItemKind::Issue).await;
    let wb = create_work_item(&env, &p, WorkItemKind::Issue).await;
    let wc = create_work_item(&env, &p, WorkItemKind::Issue).await;
    let wd = create_work_item(&env, &p, WorkItemKind::Issue).await;
    let task = create_work_item(&env, &p, WorkItemKind::Task).await;

    assert_eq!(
        repo.create(None, &p, &link(wa, wb)).await.expect("wa→wb"),
        key(wa, wb)
    );
    repo.create(None, &p, &link(wb, wc)).await.expect("wb→wc");
    repo.create(None, &p, &link(wa, task))
        .await
        .expect("wa→task");

    assert_eq!(
        repo.get(None, &p, &key(wa, wb)).await.expect("get"),
        Some(link(wa, wb))
    );
    assert!(
        repo.get(None, &p, &key(wb, wa))
            .await
            .expect("get")
            .is_none()
    );
    assert!(repo.exists(None, &p, &key(wb, wc)).await.expect("exists"));
    assert!(!repo.exists(None, &p, &key(wc, wb)).await.expect("exists"));

    // Constraints.
    assert_unique(repo.create(None, &p, &link(wa, wb)).await, "PRIMARY");
    assert_fk(
        repo.create(None, &p, &Blocking::restore(task, wa)).await,
        "fk_blockings_blocker",
        ForeignKeyKind::Missing,
    );
    let missing = WorkItemId::new(9_999).expect("in range");
    assert_fk(
        repo.create(None, &p, &link(wa, missing)).await,
        "fk_blockings_blocked",
        ForeignKeyKind::Missing,
    );

    // Reachability along blocker → blocked, paths of one or more links.
    assert!(reachable(&env, &repo, &p, wa, wb).await);
    assert!(reachable(&env, &repo, &p, wa, wc).await);
    assert!(!reachable(&env, &repo, &p, wc, wa).await);
    assert!(!reachable(&env, &repo, &p, wb, wa).await);
    assert!(!reachable(&env, &repo, &p, wa, wd).await);
    // FR-WI-023 checks wa new link blocker → blocked with is_reachable(blocked, blocker):
    // wb → wa would close A→B→A, wc → wa would close A→B→C→A, wd → wa closes nothing.
    assert!(reachable(&env, &repo, &p, wa, wb).await);
    assert!(reachable(&env, &repo, &p, wa, wc).await);
    assert!(!reachable(&env, &repo, &p, wa, wd).await);
    // On wa stored cycle the recursion still ends.
    repo.create(None, &p, &link(wc, wa)).await.expect("wc→wa");
    assert!(reachable(&env, &repo, &p, wa, wa).await);
    assert!(reachable(&env, &repo, &p, wc, wb).await);
    assert!(!reachable(&env, &repo, &p, wa, wd).await);
    assert!(!reachable(&env, &repo, &p, wd, wd).await);

    // Pages on the composite key, involving filter.
    let all = BlockingFilter::default();
    let first = repo
        .list(None, &p, &all, &page(None, 2, Order::Asc))
        .await
        .expect("page");
    assert_eq!(
        (keys(&first.items), first.next),
        (vec![key(wa, wb), key(wa, task)], Some(key(wa, task)))
    );
    let rest = repo
        .list(None, &p, &all, &page(first.next, 5, Order::Asc))
        .await
        .expect("page");
    assert_eq!(
        (keys(&rest.items), rest.next),
        (vec![key(wb, wc), key(wc, wa)], None)
    );
    let desc = repo
        .list(None, &p, &all, &page(Some(key(wb, wc)), 5, Order::Desc))
        .await
        .expect("page");
    assert_eq!(keys(&desc.items), [key(wa, task), key(wa, wb)]);
    let involving_b = repo
        .list(
            None,
            &p,
            &BlockingFilter {
                involving: Some(wb),
            },
            &page(None, 5, Order::Asc),
        )
        .await
        .expect("page");
    assert_eq!(keys(&involving_b.items), [key(wa, wb), key(wb, wc)]);
    assert_invalid(
        repo.list(None, &p, &all, &page(None, 0, Order::Asc)).await,
        "blockings",
        "limit",
        RULE_LIMIT,
    );

    // A self-link is refused before any statement (ck_blockings_not_self).
    let closed = BlockingRepository::new(env.closed_pool().await);
    for r in [&repo, &closed] {
        assert_invalid(
            r.create(None, &p, &Blocking::restore(wa, wa)).await,
            "blockings",
            "blocked_id",
            "ck_blockings_not_self",
        );
        assert_invalid(
            r.list(None, &p, &all, &page(None, 0, Order::Asc)).await,
            "blockings",
            "limit",
            RULE_LIMIT,
        );
    }
    assert_other(closed.exists(None, &p, &key(wa, wb)).await);

    // Delete; deleting wa Work Item cascades to its links.
    assert!(repo.delete(None, &p, &key(wc, wa)).await.expect("delete"));
    assert!(
        !repo
            .delete(None, &p, &key(wc, wa))
            .await
            .expect("delete again")
    );
    assert!(
        WorkItemRepository::new(env.pool.clone())
            .delete(None, &p, &task)
            .await
            .expect("delete work item")
    );
    assert!(
        !repo
            .exists(None, &p, &key(wa, task))
            .await
            .expect("cascaded")
    );
}

#[tokio::test]
async fn locking_reads_and_transactions() {
    let (env, p) = Env::project().await;
    let repo = BlockingRepository::new(env.pool.clone());
    let items = WorkItemRepository::new(env.pool.clone());
    let i1 = create_work_item(&env, &p, WorkItemKind::Issue).await;
    let i2 = create_work_item(&env, &p, WorkItemKind::Issue).await;
    let i3 = create_work_item(&env, &p, WorkItemKind::Issue).await;
    let blocked = create_work_item(&env, &p, WorkItemKind::Task).await;
    for blocker in [i3, i1, i2] {
        repo.create(None, &p, &link(blocker, blocked))
            .await
            .expect("link");
    }
    let mut closed_issue = items
        .get(None, &p, &i2)
        .await
        .expect("get")
        .expect("exists");
    closed_issue
        .close(dt_ms(2026, 12, 1, (0, 0, 0), 0))
        .expect("close");
    assert!(items.update(None, &p, &closed_issue).await.expect("update"));

    let mut tx = env.begin().await;
    assert_eq!(
        repo.lock_open_blockers(&mut tx, &p, blocked, LockMode::Shared)
            .await
            .expect("open blockers"),
        [i1, i3],
        "open Issues only, ascending"
    );
    support_repo::assert_empty(
        &repo
            .lock_open_blockers(&mut tx, &p, i1, LockMode::Exclusive)
            .await
            .expect("none"),
    );
    assert_eq!(
        keys(
            &repo
                .list_locked(
                    &mut tx,
                    &p,
                    &BlockingFilter {
                        involving: Some(blocked)
                    },
                    LockMode::Exclusive
                )
                .await
                .expect("list locked")
        ),
        [key(i1, blocked), key(i2, blocked), key(i3, blocked)]
    );
    assert!(
        repo.get_locked(&mut tx, &p, &key(i1, blocked), LockMode::Shared)
            .await
            .expect("get locked")
            .is_some()
    );
    repo.create(Some(&mut tx), &p, &link(i1, i2))
        .await
        .expect("link in tx");
    assert!(
        repo.lock_is_reachable(&mut tx, &p, i1, i2, LockMode::Shared)
            .await
            .expect("reachable")
    );
    assert!(
        repo.delete(Some(&mut tx), &p, &key(i3, blocked))
            .await
            .expect("delete")
    );
    env.rollback(tx).await;
    assert!(!reachable(&env, &repo, &p, i1, i2).await);
    assert!(
        repo.exists(None, &p, &key(i3, blocked))
            .await
            .expect("kept")
    );

    // Work Item ids above 255.
    set_auto_increment(&env, &database(&p), "work_items", MEDIUMINT_MAX - 1).await;
    let big1 = create_work_item(&env, &p, WorkItemKind::Issue).await;
    let big2 = create_work_item(&env, &p, WorkItemKind::Task).await;
    repo.create(None, &p, &link(big1, big2))
        .await
        .expect("link");
    assert_eq!(
        repo.get(None, &p, &key(big1, big2)).await.expect("get"),
        Some(link(big1, big2))
    );
    assert!(reachable(&env, &repo, &p, big1, big2).await);
    let mut tx = env.begin().await;
    assert_eq!(
        repo.lock_open_blockers(&mut tx, &p, big2, LockMode::Shared)
            .await
            .expect("blockers"),
        [big1]
    );
    env.rollback(tx).await;
}

/// L7 (task #186): `lock_is_reachable`, run after a consistent read opened the transaction's snapshot and a
/// concurrent commit changed the answer, never returns the snapshot's answer, in either mode:
/// it returns the current answer, or `Retryable` when `innodb_snapshot_isolation` refuses a
/// locking read of a record newer than the snapshot (1020), which re-runs the transaction
/// (L4). Run as the first statement of a transaction, it returns the current answer and keeps
/// the links it followed locked, so deleting one waits for the lock (1205 after the 5 s
/// `innodb_lock_wait_timeout`, DA8 → Retryable).
#[tokio::test]
async fn lock_is_reachable_never_reads_the_snapshot_and_locks_the_path() {
    let (env, p) = Env::project().await;
    let repo = BlockingRepository::new(env.pool.clone());
    let wa = create_work_item(&env, &p, WorkItemKind::Issue).await;
    let wb = create_work_item(&env, &p, WorkItemKind::Issue).await;
    let wc = create_work_item(&env, &p, WorkItemKind::Issue).await;
    repo.create(None, &p, &link(wa, wb)).await.expect("wa→wb");

    for mode in [LockMode::Shared, LockMode::Exclusive] {
        let mut tx = env.begin().await;
        assert!(
            !repo
                .exists(Some(&mut tx), &p, &key(wb, wc))
                .await
                .expect("exists")
        );
        repo.create(None, &p, &link(wb, wc)).await.expect("wb→wc");
        assert!(
            !repo
                .exists(Some(&mut tx), &p, &key(wb, wc))
                .await
                .expect("exists"),
            "the snapshot predates the link"
        );
        let after_snapshot = repo.lock_is_reachable(&mut tx, &p, wa, wc, mode).await;
        eprintln!("lock_is_reachable {mode:?} after the snapshot: {after_snapshot:?}");
        assert!(
            matches!(after_snapshot, Ok(true) | Err(DataError::Retryable)),
            "{mode:?}: {after_snapshot:?}"
        );
        env.rollback(tx).await;

        let mut tx = env.begin().await;
        assert!(
            repo.lock_is_reachable(&mut tx, &p, wa, wc, mode)
                .await
                .expect("reachable"),
            "{mode:?}: the committed link is seen"
        );
        let started = Instant::now();
        assert_retryable(repo.delete(None, &p, &key(wb, wc)).await);
        assert!(
            started.elapsed() >= Duration::from_secs(4),
            "{mode:?}: the delete waited for the lock ({:?})",
            started.elapsed()
        );
        env.rollback(tx).await;
        assert!(repo.delete(None, &p, &key(wb, wc)).await.expect("delete"));
    }
}
