//! `BoardCardRepository` on the real storage (task #45; DA3, T2, LA16, LA19; FR-KBN-015,
//! FR-KBN-021; web-api.md Board column pages).
//!
//! A stale cursor of `page_after` (the card of `after` is not in the column) is
//! `DataError::NotFound`, as the trait states; the task text of #45 says `None` (superseded by
//! #148/#190).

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
use planner_data::query::{Condition, WorkItemQuery};
use planner_data::repositories::{BoardCardFilter, IBoardCardRepository};
use planner_data_mariadb::repositories::project::{
    BoardCardRepository, BoardColumnRepository, BoardRepository,
};
use planner_data_mariadb::validation::{RULE_LIMIT, RULE_RANGE};
use planner_domain::entities::{BoardCard, BoardCardKey, NewBoard, WorkItem};
use planner_domain::enums::WorkItemKind;
use planner_domain::ids::{BoardColumnId, WorkItemId};
use planner_domain::values::{Name200, ProjectName};
use std::time::{Duration, Instant};

use support_repo::{
    Env, MEDIUMINT_MAX, assert_fk, assert_invalid, assert_retryable, assert_unique, create_release,
    create_sprint, create_work_item, create_work_item_with, database, new_work_item,
    set_auto_increment,
};

/// Creates a board with no tag column; returns its open and closed columns.
async fn columns(env: &Env, p: &ProjectName) -> (BoardColumnId, BoardColumnId) {
    let new = NewBoard::new(Name200::new("B").expect("valid"), []).expect("valid");
    let board = BoardRepository::new(env.pool.clone())
        .create(None, p, &new)
        .await
        .expect("create board");
    let repo = BoardColumnRepository::new(env.pool.clone());
    let mut ids = Vec::new();
    for column in new.columns(board) {
        ids.push(repo.create(None, p, &column).await.expect("create column"));
    }
    (ids[0], ids[1])
}

/// `lock_max_position` of `column` (shared) in a transaction of its own, rolled back.
async fn max(
    env: &Env,
    repo: &BoardCardRepository,
    p: &ProjectName,
    column: BoardColumnId,
) -> Option<u32> {
    let mut tx = env.begin().await;
    let max = repo
        .lock_max_position(&mut tx, p, column, LockMode::Shared)
        .await
        .expect("max");
    env.rollback(tx).await;
    max
}

fn key(column: BoardColumnId, wiid: WorkItemId) -> BoardCardKey {
    BoardCardKey { column, wiid }
}

/// The Work Items of plain cards (`list`, `list_locked`).
fn card_wiids(cards: &[BoardCard]) -> Vec<WorkItemId> {
    cards.iter().map(BoardCard::wiid).collect()
}

/// The Work Items of a card page; each card's joined Work Item is its own (card page read).
fn wiids(cards: &[(BoardCard, WorkItem)]) -> Vec<WorkItemId> {
    cards
        .iter()
        .map(|(card, item)| {
            assert_eq!(card.wiid(), item.id, "the joined Work Item is the card's");
            card.wiid()
        })
        .collect()
}

#[tokio::test]
async fn append_max_position_renumber_and_page_after() {
    let (env, p) = Env::project().await;
    let repo = BoardCardRepository::new(env.pool.clone());
    let (open, closed_col) = columns(&env, &p).await;
    let sprint = create_sprint(&env, &p, "S").await;
    let release = create_release(&env, &p, "R").await;
    let mut w = Vec::new();
    for i in 0..5 {
        let sprint = (i % 2 == 0).then_some(sprint);
        let release = (i < 2).then_some(release);
        w.push(
            create_work_item_with(
                &env,
                &p,
                &new_work_item(WorkItemKind::Task, "t", None, sprint, release),
            )
            .await,
        );
    }

    // MAX(position) of an empty column, then append in the given order.
    assert_eq!(max(&env, &repo, &p, open).await, None);
    let mut tx = env.begin().await;
    repo.append(Some(&mut tx), &p, open, 1, &[w[2], w[0], w[1]])
        .await
        .expect("append");
    assert_eq!(
        repo.lock_max_position(&mut tx, &p, open, LockMode::Exclusive)
            .await
            .expect("max"),
        Some(3)
    );
    env.commit(tx).await;
    repo.append(None, &p, open, 4, &[w[3], w[4]])
        .await
        .expect("append");
    repo.append(None, &p, open, 6, &[])
        .await
        .expect("empty append");
    assert_eq!(max(&env, &repo, &p, open).await, Some(5));
    assert_eq!(max(&env, &repo, &p, closed_col).await, None);
    assert_eq!(
        repo.get(None, &p, &key(open, w[0])).await.expect("get"),
        Some(BoardCard::restore(open, w[0], 2))
    );

    // Pages in (position, work_item_id) order, after a card.
    let page = |after: Option<WorkItemId>, limit: u16, query: WorkItemQuery| {
        let repo = repo.clone();
        let p = p.clone();
        async move { repo.page_after(None, &p, open, &query, after, limit).await }
    };
    let all = WorkItemQuery::default();
    let first = page(None, 2, all.clone()).await.expect("page");
    assert_eq!(
        (wiids(&first.items), first.next),
        (vec![w[2], w[0]], Some(w[0]))
    );
    let second = page(first.next, 2, all.clone()).await.expect("page");
    assert_eq!(
        (wiids(&second.items), second.next),
        (vec![w[1], w[3]], Some(w[3]))
    );
    let last = page(second.next, 2, all.clone()).await.expect("page");
    assert_eq!((wiids(&last.items), last.next), (vec![w[4]], None));
    let exact = page(Some(w[1]), 2, all.clone()).await.expect("page");
    assert_eq!(
        (wiids(&exact.items), exact.next),
        (vec![w[3], w[4]], Some(w[4]))
    );

    // Sprint / release conditions; the cursor card is read without the query.
    let in_sprint = WorkItemQuery {
        conditions: vec![Condition::SprintIs(sprint)],
        search: None,
    };
    assert_eq!(
        wiids(&page(None, 10, in_sprint.clone()).await.expect("page").items),
        [w[2], w[0], w[4]]
    );
    assert_eq!(
        wiids(&page(Some(w[1]), 10, in_sprint).await.expect("page").items),
        [w[4]],
        "after a card outside the filter"
    );
    let in_release = WorkItemQuery {
        conditions: vec![Condition::ReleaseIs(release)],
        search: None,
    };
    assert_eq!(
        wiids(&page(None, 10, in_release).await.expect("page").items),
        [w[0], w[1]]
    );

    // Stale cursor: the card of `after` is not in the column → NotFound (trait contract).
    match page(
        Some(WorkItemId::new(9_999).expect("in range")),
        2,
        all.clone(),
    )
    .await
    {
        Err(DataError::NotFound) => {}
        other => panic!("expected NotFound for a stale cursor, got {other:?}"),
    }
    assert_invalid(
        page(None, 0, all.clone()).await,
        "board_cards",
        "limit",
        RULE_LIMIT,
    );

    // Ties on position are broken by work_item_id, also after a cursor.
    let mut tie = repo
        .get(None, &p, &key(open, w[3]))
        .await
        .expect("get")
        .expect("exists");
    tie.set_position(2);
    assert!(repo.update(None, &p, &tie).await.expect("update"));
    // Positions now: w2=1, w0=2, w3=2, w1=3, w4=5.
    let tied = page(None, 3, all.clone()).await.expect("page");
    assert_eq!(wiids(&tied.items), [w[2], w[0], w[3]]);
    assert_eq!(
        wiids(&page(Some(w[0]), 1, all.clone()).await.expect("page").items),
        [w[3]]
    );

    // Renumber to 1…n in the given order.
    repo.renumber(None, &p, open, &[w[4], w[3], w[2], w[1], w[0]])
        .await
        .expect("renumber");
    let renumbered = page(None, 10, all.clone()).await.expect("page");
    assert_eq!(wiids(&renumbered.items), [w[4], w[3], w[2], w[1], w[0]]);
    assert_eq!(
        renumbered
            .items
            .iter()
            .map(|(card, _)| card.position())
            .collect::<Vec<_>>(),
        [1, 2, 3, 4, 5]
    );
    assert_eq!(max(&env, &repo, &p, open).await, Some(5));
}

#[tokio::test]
async fn read_create_update_delete_constraints_and_rules() {
    let (env, p) = Env::project().await;
    let repo = BoardCardRepository::new(env.pool.clone());
    let (open, closed_col) = columns(&env, &p).await;
    let w1 = create_work_item(&env, &p, WorkItemKind::Task).await;
    let w2 = create_work_item(&env, &p, WorkItemKind::Task).await;

    assert_eq!(
        repo.create(None, &p, &BoardCard::new(open, w1, 1))
            .await
            .expect("create"),
        key(open, w1)
    );
    repo.create(None, &p, &BoardCard::new(closed_col, w2, u32::MAX))
        .await
        .expect("position at the INT UNSIGNED maximum");
    assert_eq!(
        repo.get(None, &p, &key(closed_col, w2)).await.expect("get"),
        Some(BoardCard::restore(closed_col, w2, u32::MAX))
    );
    assert!(
        repo.get(None, &p, &key(open, w2))
            .await
            .expect("get")
            .is_none()
    );
    assert!(repo.exists(None, &p, &key(open, w1)).await.expect("exists"));
    assert!(
        !repo
            .exists(None, &p, &key(closed_col, w1))
            .await
            .expect("exists")
    );

    // Constraints.
    assert_unique(
        repo.create(None, &p, &BoardCard::new(open, w1, 9)).await,
        "PRIMARY",
    );
    assert_fk(
        repo.create(
            None,
            &p,
            &BoardCard::new(open, WorkItemId::new(9_999).expect("in range"), 2),
        )
        .await,
        "fk_board_cards_work_item",
        ForeignKeyKind::Missing,
    );
    assert_fk(
        repo.create(None, &p, &BoardCard::new(BoardColumnId::new(999), w1, 2))
            .await,
        "fk_board_cards_column",
        ForeignKeyKind::Missing,
    );
    assert_fk(
        repo.append(
            None,
            &p,
            open,
            5,
            &[WorkItemId::new(9_999).expect("in range")],
        )
        .await,
        "fk_board_cards_work_item",
        ForeignKeyKind::Missing,
    );

    // Update and delete.
    let mut moved = BoardCard::restore(open, w1, 1);
    moved.set_position(10);
    assert!(repo.update(None, &p, &moved).await.expect("update"));
    assert!(
        repo.update(None, &p, &moved)
            .await
            .expect("unchanged update")
    );
    assert!(
        !repo
            .update(None, &p, &BoardCard::restore(open, w2, 1))
            .await
            .expect("update missing")
    );

    // Keyset list, filters, locking reads.
    let list_page = |after: Option<BoardCardKey>, limit: u16, order: Order| PageRequest {
        after,
        limit,
        order,
    };
    let all = BoardCardFilter::default();
    let first = repo
        .list(None, &p, &all, &list_page(None, 1, Order::Asc))
        .await
        .expect("page");
    assert_eq!(
        (card_wiids(&first.items), first.next),
        (vec![w1], Some(key(open, w1)))
    );
    let rest = repo
        .list(None, &p, &all, &list_page(first.next, 5, Order::Asc))
        .await
        .expect("page");
    assert_eq!((card_wiids(&rest.items), rest.next), (vec![w2], None));
    let of_w2 = repo
        .list(
            None,
            &p,
            &BoardCardFilter {
                wiid: Some(w2),
                ..BoardCardFilter::default()
            },
            &list_page(None, 5, Order::Desc),
        )
        .await
        .expect("page");
    assert_eq!(card_wiids(&of_w2.items), [w2]);
    let mut tx = env.begin().await;
    assert_eq!(
        card_wiids(
            &repo
                .list_locked(
                    &mut tx,
                    &p,
                    &BoardCardFilter {
                        column: Some(open),
                        ..BoardCardFilter::default()
                    },
                    LockMode::Exclusive
                )
                .await
                .expect("list locked")
        ),
        [w1]
    );
    assert!(
        repo.get_locked(&mut tx, &p, &key(closed_col, w2), LockMode::Shared)
            .await
            .expect("get locked")
            .is_some()
    );
    assert!(
        repo.delete(Some(&mut tx), &p, &key(open, w1))
            .await
            .expect("delete in tx")
    );
    env.rollback(tx).await;
    assert!(
        repo.exists(None, &p, &key(open, w1))
            .await
            .expect("rolled back")
    );

    // Position overflow and limits are refused before any statement.
    let closed = BoardCardRepository::new(env.closed_pool().await);
    for r in [&repo, &closed] {
        assert_invalid(
            r.append(None, &p, open, u32::MAX, &[w1, w2]).await,
            "board_cards",
            "position",
            RULE_RANGE,
        );
        assert_invalid(
            r.page_after(None, &p, open, &WorkItemQuery::default(), None, 0)
                .await,
            "board_cards",
            "limit",
            RULE_LIMIT,
        );
        assert_invalid(
            r.list(None, &p, &all, &list_page(None, 0, Order::Asc))
                .await,
            "board_cards",
            "limit",
            RULE_LIMIT,
        );
    }

    // Deleting a column cascades to its cards.
    assert!(repo.delete(None, &p, &key(open, w1)).await.expect("delete"));
    assert!(
        !repo
            .delete(None, &p, &key(open, w1))
            .await
            .expect("delete again")
    );
    assert!(
        BoardColumnRepository::new(env.pool.clone())
            .delete(None, &p, &closed_col)
            .await
            .expect("delete column")
    );
    assert!(
        !repo
            .exists(None, &p, &key(closed_col, w2))
            .await
            .expect("cascaded")
    );
}

#[tokio::test]
async fn work_item_ids_above_255_and_large_appends() {
    let (env, p) = Env::project().await;
    let repo = BoardCardRepository::new(env.pool.clone());
    let (open, _) = columns(&env, &p).await;
    set_auto_increment(&env, &database(&p), "work_items", MEDIUMINT_MAX - 1_499).await;
    let mut w = Vec::new();
    for _ in 0..1_500 {
        w.push(create_work_item(&env, &p, WorkItemKind::Task).await);
    }
    assert_eq!(w.last().map(|id| id.get()), Some(MEDIUMINT_MAX));

    // 1,500 cards: two multi-row statements (chunks of 1,000), atomic in the transaction.
    let mut tx = env.begin().await;
    repo.append(Some(&mut tx), &p, open, 1, &w)
        .await
        .expect("append");
    repo.renumber(
        Some(&mut tx),
        &p,
        open,
        &w.iter().rev().copied().collect::<Vec<_>>(),
    )
    .await
    .expect("renumber");
    env.commit(tx).await;
    assert_eq!(max(&env, &repo, &p, open).await, Some(1_500));
    let first = repo
        .page_after(None, &p, open, &WorkItemQuery::default(), None, 2)
        .await
        .expect("page");
    assert_eq!(wiids(&first.items), [w[1_499], w[1_498]]);
    assert_eq!(first.next, Some(w[1_498]));
    assert_eq!(
        repo.get(None, &p, &key(open, w[0])).await.expect("get"),
        Some(BoardCard::restore(open, w[0], 1_500))
    );
}

/// L7 (task #186): `lock_max_position`, run after a consistent read opened the transaction's snapshot and a
/// concurrent commit changed the answer, never returns the snapshot's answer, in either mode:
/// it returns the current answer, or `Retryable` when `innodb_snapshot_isolation` refuses a
/// locking read of a record newer than the snapshot (1020), which re-runs the transaction
/// (L4). Run as the first statement of a transaction, it returns the current answer and keeps
/// the column's last card locked, so deleting it waits for the lock (1205 after the 5 s
/// `innodb_lock_wait_timeout`, DA8 → Retryable).
#[tokio::test]
async fn lock_max_position_never_reads_the_snapshot_and_locks_the_last_card() {
    let (env, p) = Env::project().await;
    let repo = BoardCardRepository::new(env.pool.clone());
    let (open, _) = columns(&env, &p).await;
    let mut w = Vec::new();
    for _ in 0..3 {
        w.push(create_work_item(&env, &p, WorkItemKind::Task).await);
    }
    repo.append(None, &p, open, 1, &[w[0]])
        .await
        .expect("append");

    for (mode, entering, position) in [(LockMode::Shared, 1, 2), (LockMode::Exclusive, 2, 3)] {
        let mut tx = env.begin().await;
        assert!(
            repo.exists(Some(&mut tx), &p, &key(open, w[0]))
                .await
                .expect("exists")
        );
        repo.append(None, &p, open, position, &[w[entering]])
            .await
            .expect("append");
        assert!(
            !repo
                .exists(Some(&mut tx), &p, &key(open, w[entering]))
                .await
                .expect("exists"),
            "the snapshot predates the append"
        );
        let after_snapshot = repo.lock_max_position(&mut tx, &p, open, mode).await;
        eprintln!("lock_max_position {mode:?} after the snapshot: {after_snapshot:?}");
        assert!(
            matches!(after_snapshot, Err(DataError::Retryable))
                || matches!(after_snapshot, Ok(Some(max)) if max == position),
            "{mode:?}: {after_snapshot:?}"
        );
        env.rollback(tx).await;

        let mut tx = env.begin().await;
        assert_eq!(
            repo.lock_max_position(&mut tx, &p, open, mode)
                .await
                .expect("max"),
            Some(position),
            "{mode:?}: the committed card is seen"
        );
        let started = Instant::now();
        assert_retryable(repo.delete(None, &p, &key(open, w[entering])).await);
        assert!(
            started.elapsed() >= Duration::from_secs(4),
            "{mode:?}: the delete waited for the lock ({:?})",
            started.elapsed()
        );
        env.rollback(tx).await;
    }
    assert_eq!(max(&env, &repo, &p, open).await, Some(3));
}
