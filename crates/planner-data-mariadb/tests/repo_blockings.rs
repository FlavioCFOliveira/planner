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
use planner_data::error::ForeignKeyKind;
use planner_data::page::{LockMode, Order, PageRequest};
use planner_data::repositories::{BlockingFilter, IBlockingRepository};
use planner_data_mariadb::repositories::project::{BlockingRepository, WorkItemRepository};
use planner_data_mariadb::validation::RULE_LIMIT;
use planner_domain::entities::{Blocking, BlockingKey};
use planner_domain::enums::WorkItemKind;
use planner_domain::ids::WorkItemId;
use support_repo::{
    Env, MEDIUMINT_MAX, assert_fk, assert_invalid, assert_other, assert_unique, create_work_item,
    database, dt, set_auto_increment,
};

fn link(from: WorkItemId, to: WorkItemId) -> Blocking {
    Blocking::new((from, WorkItemKind::Issue), to).expect("valid link")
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
    assert!(repo.is_reachable(None, &p, wa, wb).await.expect("wa→wb"));
    assert!(repo.is_reachable(None, &p, wa, wc).await.expect("wa→wb→wc"));
    assert!(!repo.is_reachable(None, &p, wc, wa).await.expect("wc↛wa"));
    assert!(!repo.is_reachable(None, &p, wb, wa).await.expect("wb↛wa"));
    assert!(!repo.is_reachable(None, &p, wa, wd).await.expect("wa↛wd"));
    // FR-WI-023 checks wa new link blocker → blocked with is_reachable(blocked, blocker):
    // wb → wa would close A→B→A, wc → wa would close A→B→C→A, wd → wa closes nothing.
    assert!(repo.is_reachable(None, &p, wa, wb).await.expect("A→B→A"));
    assert!(repo.is_reachable(None, &p, wa, wc).await.expect("A→B→C→A"));
    assert!(!repo.is_reachable(None, &p, wa, wd).await.expect("no cycle"));
    // On wa stored cycle the recursion still ends.
    repo.create(None, &p, &link(wc, wa)).await.expect("wc→wa");
    assert!(
        repo.is_reachable(None, &p, wa, wa)
            .await
            .expect("cycle wa→wa")
    );
    assert!(repo.is_reachable(None, &p, wc, wb).await.expect("wc→wa→wb"));
    assert!(!repo.is_reachable(None, &p, wa, wd).await.expect("wa↛wd"));
    assert!(!repo.is_reachable(None, &p, wd, wd).await.expect("wd↛wd"));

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
    closed_issue.close(dt(2026, 12, 1, 0, 0, 0)).expect("close");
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
        repo.is_reachable(Some(&mut tx), &p, i1, i2)
            .await
            .expect("reachable")
    );
    assert!(
        repo.delete(Some(&mut tx), &p, &key(i3, blocked))
            .await
            .expect("delete")
    );
    env.rollback(tx).await;
    assert!(
        !repo
            .is_reachable(None, &p, i1, i2)
            .await
            .expect("rolled back")
    );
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
    assert!(
        repo.is_reachable(None, &p, big1, big2)
            .await
            .expect("reachable")
    );
    let mut tx = env.begin().await;
    assert_eq!(
        repo.lock_open_blockers(&mut tx, &p, big2, LockMode::Shared)
            .await
            .expect("blockers"),
        [big1]
    );
    env.rollback(tx).await;
}
