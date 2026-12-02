//! `BoardRepository` on the real storage (task #45; DA3, T2, LA16, LA19; FR-KBN-024).

#![allow(
    clippy::too_many_lines,
    reason = "each test is one storage scenario, read top to bottom"
)]

mod support_repo;

use std::time::{Duration, Instant};

use planner_data::capabilities::{
    ICreateRepository, IDeleteRepository, IReadRepository, IUpdateRepository,
};
use planner_data::page::{LockMode, Order, PageRequest};
use planner_data::repositories::{BoardColumnFilter, BoardFilter, IBoardRepository};
use planner_data_mariadb::repositories::project::{BoardColumnRepository, BoardRepository};
use planner_data_mariadb::validation::RULE_LIMIT;
use planner_domain::entities::{Board, NewBoard};
use planner_domain::enums::BoardColumnKind;
use planner_domain::ids::{BoardId, TagId};
use planner_domain::values::{Name200, ProjectName};
use support_repo::{
    Env, assert_invalid, assert_other, assert_retryable, assert_unique, create_tag,
};

fn kinds(board: &Board) -> Vec<(BoardColumnKind, Option<u8>)> {
    board
        .columns()
        .iter()
        .map(|c| (c.kind, c.position()))
        .collect()
}

fn page(after: Option<BoardId>, limit: u16, order: Order) -> PageRequest<BoardId> {
    PageRequest {
        after,
        limit,
        order,
    }
}

/// Creates the board row and its columns in one transaction, as the business layer does.
async fn create_board(env: &Env, p: &ProjectName, name: &str, tags: &[TagId]) -> BoardId {
    let boards = BoardRepository::new(env.pool.clone());
    let columns = BoardColumnRepository::new(env.pool.clone());
    let new = NewBoard::new(Name200::new(name).expect("valid"), tags.iter().copied())
        .expect("valid board");
    let mut tx = env.begin().await;
    let id = boards
        .create(Some(&mut tx), p, &new)
        .await
        .expect("create board");
    for column in new.columns(id) {
        columns
            .create(Some(&mut tx), p, &column)
            .await
            .expect("create column");
    }
    env.commit(tx).await;
    id
}

#[tokio::test]
async fn read_create_update_delete_with_columns() {
    let (env, p) = Env::project().await;
    let repo = BoardRepository::new(env.pool.clone());
    let columns = BoardColumnRepository::new(env.pool.clone());
    let (ta, tb, tc) = (
        create_tag(&env, &p, "ta").await,
        create_tag(&env, &p, "tb").await,
        create_tag(&env, &p, "tc").await,
    );

    let b1 = create_board(&env, &p, "Board", &[ta, tb]).await;
    let b2 = create_board(&env, &p, "Plain", &[]).await;
    let b3 = create_board(&env, &p, "Third", &[tc]).await;

    let got = repo.get(None, &p, &b1).await.expect("get").expect("exists");
    assert_eq!(got.name.as_str(), "Board");
    assert_eq!(
        kinds(&got),
        [
            (BoardColumnKind::Open, None),
            (BoardColumnKind::Tag(ta), Some(1)),
            (BoardColumnKind::Tag(tb), Some(2)),
            (BoardColumnKind::Closed, None)
        ]
    );
    assert!(got.columns().iter().all(|c| c.board() == b1));
    assert_eq!(
        kinds(&repo.get(None, &p, &b2).await.expect("get").expect("exists")),
        [
            (BoardColumnKind::Open, None),
            (BoardColumnKind::Closed, None)
        ]
    );
    assert!(
        repo.get(None, &p, &BoardId::new(999))
            .await
            .expect("get")
            .is_none()
    );
    assert!(repo.exists(None, &p, &b3).await.expect("exists"));
    assert!(
        !repo
            .exists(None, &p, &BoardId::new(999))
            .await
            .expect("exists")
    );

    // Name unique ignoring case and accents.
    assert_unique(
        repo.create(
            None,
            &p,
            &NewBoard::new(Name200::new("BOÁRD").expect("valid"), []).expect("valid"),
        )
        .await,
        "uq_boards_name",
    );

    // Rename (update writes the board row) and add a tag column under the X lock (FR-KBN-024).
    let mut tx = env.begin().await;
    let mut locked = repo
        .get_locked(&mut tx, &p, &b1, LockMode::Exclusive)
        .await
        .expect("get locked")
        .expect("exists");
    assert_eq!(locked, got);
    locked.name = Name200::new("Renamed").expect("valid");
    assert!(
        repo.update(Some(&mut tx), &p, &locked)
            .await
            .expect("update")
    );
    let (new_column, moved) = locked.add_tag_column(tc, 0).expect("add column");
    columns
        .create(Some(&mut tx), &p, &new_column)
        .await
        .expect("create column");
    for column in &moved {
        assert!(
            columns
                .update(Some(&mut tx), &p, column)
                .await
                .expect("move column")
        );
    }
    env.commit(tx).await;
    let after = repo.get(None, &p, &b1).await.expect("get").expect("exists");
    assert_eq!(after.name.as_str(), "Renamed");
    assert_eq!(
        kinds(&after),
        [
            (BoardColumnKind::Open, None),
            (BoardColumnKind::Tag(tc), Some(1)),
            (BoardColumnKind::Tag(ta), Some(2)),
            (BoardColumnKind::Tag(tb), Some(3)),
            (BoardColumnKind::Closed, None)
        ]
    );
    assert!(
        repo.update(None, &p, &after)
            .await
            .expect("unchanged update")
    );
    let ghost = Board::restore(
        BoardId::new(999),
        Name200::new("ghost").expect("valid"),
        got.columns()[0].id,
        [],
        got.columns()[3].id,
    )
    .expect("valid");
    assert!(!repo.update(None, &p, &ghost).await.expect("update missing"));

    // Pages, each board with its columns.
    let first = repo
        .list(None, &p, &BoardFilter {}, &page(None, 2, Order::Asc))
        .await
        .expect("page");
    assert_eq!(
        first.items.iter().map(|b| b.id).collect::<Vec<_>>(),
        [b1, b2]
    );
    assert_eq!(first.next, Some(b2));
    assert_eq!(first.items[0], after);
    let desc = repo
        .list(None, &p, &BoardFilter {}, &page(None, 5, Order::Desc))
        .await
        .expect("page");
    assert_eq!(
        desc.items
            .iter()
            .map(|b| (b.id, b.columns().len()))
            .collect::<Vec<_>>(),
        [(b3, 3), (b2, 2), (b1, 5)]
    );
    assert_eq!(desc.next, None);
    let closed = BoardRepository::new(env.closed_pool().await);
    for r in [&repo, &closed] {
        assert_invalid(
            r.list(None, &p, &BoardFilter {}, &page(None, 0, Order::Asc))
                .await,
            "boards",
            "limit",
            RULE_LIMIT,
        );
    }
    assert_other(closed.get(None, &p, &b1).await);

    let mut tx = env.begin().await;
    let locked_all = repo
        .list_locked(&mut tx, &p, &BoardFilter {}, LockMode::Shared)
        .await
        .expect("list locked");
    assert_eq!(
        locked_all.iter().map(|b| b.id).collect::<Vec<_>>(),
        [b1, b2, b3]
    );
    assert_eq!(locked_all[0], after);
    env.rollback(tx).await;

    // Delete cascades to the columns.
    assert!(repo.delete(None, &p, &b3).await.expect("delete"));
    assert!(!repo.delete(None, &p, &b3).await.expect("delete again"));
    support_repo::assert_empty(
        &columns
            .list(
                None,
                &p,
                &BoardColumnFilter { board: Some(b3) },
                &PageRequest {
                    after: None,
                    limit: 10,
                    order: Order::Asc,
                },
            )
            .await
            .expect("columns")
            .items,
    );
}

#[tokio::test]
async fn aggregate_reads_without_a_transaction_end_their_read_only_transaction() {
    // NC5 (task #163): `get` and `list` with `tx = None` read the board and its columns in one
    // read-only transaction, which ends before the connection goes back to the pool: with a
    // single pooled connection, a later autocommit write runs on that same connection.
    let env = Env::central_with_pool_max(std::num::NonZeroU32::MIN).await;
    let p = env.provision("p").await;
    let repo = BoardRepository::new(env.pool.clone());
    let ta = create_tag(&env, &p, "ta").await;
    let b1 = create_board(&env, &p, "Board", &[ta]).await;

    let got = repo.get(None, &p, &b1).await.expect("get").expect("exists");
    assert_eq!(got.columns().len(), 3);
    assert!(
        repo.get(None, &p, &BoardId::new(999))
            .await
            .expect("get missing")
            .is_none()
    );
    let listed = repo
        .list(None, &p, &BoardFilter {}, &page(None, 5, Order::Asc))
        .await
        .expect("list");
    assert_eq!(listed.items, [got]);

    let mut renamed = listed.items[0].clone();
    renamed.name = Name200::new("Renamed").expect("valid");
    assert!(
        repo.update(None, &p, &renamed)
            .await
            .expect("autocommit write after the read-only reads")
    );
    assert_eq!(
        repo.get(None, &p, &b1)
            .await
            .expect("get")
            .map(|b| b.name.as_str().to_owned()),
        Some("Renamed".to_owned())
    );
}

#[tokio::test]
async fn exhausted_id_space_names_the_table() {
    // G1 (task #163): error 167 on the insert is `IdSpaceExhausted { table: "boards" }`.
    let (env, p) = Env::project().await;
    let repo = BoardRepository::new(env.pool.clone());
    support_repo::set_auto_increment(&env, &support_repo::database(&p), "boards", 65_535).await;
    let last = repo
        .create(
            None,
            &p,
            &NewBoard::new(Name200::new("Last").expect("valid"), []).expect("valid"),
        )
        .await
        .expect("last id");
    assert_eq!(last, BoardId::new(65_535));
    let result = repo
        .create(
            None,
            &p,
            &NewBoard::new(Name200::new("Over").expect("valid"), []).expect("valid"),
        )
        .await;
    assert!(
        matches!(
            result,
            Err(planner_data::error::DataError::IdSpaceExhausted { table: "boards" })
        ),
        "{result:?}"
    );
}

/// Locks the `boards` row `id` with S in `tx` (`LOCK IN SHARE MODE`), outside the repository,
/// to probe which mode another transaction holds on the board alone.
async fn share_board_row(
    tx: &mut support_repo::Tx,
    p: &ProjectName,
    id: BoardId,
) -> Result<(), sqlx::Error> {
    let db = support_repo::database(p);
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT `id` FROM `{db}`.`boards` WHERE `id` = ? LOCK IN SHARE MODE"
    )))
    .bind(id.get())
    .fetch_all(&mut **tx)
    .await
    .map(drop)
}

#[tokio::test]
async fn locking_reads_take_separate_modes_on_boards_and_columns() {
    // L3 (task #181): the boards and columns step locks the board rows and their column rows
    // in one step, each with its own mode. Under S on the board and X on its columns, another
    // transaction may lock the board S but waits for any lock on a column (1205 after the 5 s
    // `innodb_lock_wait_timeout`, DA8 → Retryable). Under S on both, a column S is granted.
    let (env, p) = Env::project().await;
    let repo = BoardRepository::new(env.pool.clone());
    let columns = BoardColumnRepository::new(env.pool.clone());
    let ta = create_tag(&env, &p, "ta").await;
    let b1 = create_board(&env, &p, "Board", &[ta]).await;
    let b2 = create_board(&env, &p, "Other", &[]).await;

    for all in [false, true] {
        let mut holder = env.begin().await;
        let board = if all {
            let boards = repo
                .lock_all_with_columns(&mut holder, &p, LockMode::Shared, LockMode::Exclusive)
                .await
                .expect("lock all");
            assert_eq!(boards.iter().map(|b| b.id).collect::<Vec<_>>(), [b1, b2]);
            boards[0].clone()
        } else {
            repo.lock_with_columns(&mut holder, &p, b1, LockMode::Shared, LockMode::Exclusive)
                .await
                .expect("lock one")
                .expect("exists")
        };
        assert_eq!(
            Some(&board),
            repo.get(None, &p, &b1).await.expect("get").as_ref()
        );
        let open = board.columns()[0].id;

        let mut other = env.begin().await;
        share_board_row(&mut other, &p, b1)
            .await
            .expect("S on the board is compatible with the holder's S");
        let started = Instant::now();
        assert_retryable(
            columns
                .get_locked(&mut other, &p, &open, LockMode::Shared)
                .await,
        );
        assert!(
            started.elapsed() >= Duration::from_secs(4),
            "S on a column waited for the holder's X ({:?})",
            started.elapsed()
        );
        env.rollback(other).await;
        env.rollback(holder).await;
    }

    // S on both: a column S is granted at once; the board X waits.
    let mut holder = env.begin().await;
    repo.lock_with_columns(&mut holder, &p, b1, LockMode::Shared, LockMode::Shared)
        .await
        .expect("lock S S")
        .expect("exists");
    let mut other = env.begin().await;
    let open = repo
        .get(None, &p, &b1)
        .await
        .expect("get")
        .expect("exists")
        .columns()[0]
        .id;
    assert!(
        columns
            .get_locked(&mut other, &p, &open, LockMode::Shared)
            .await
            .expect("S on a column is compatible with the holder's S")
            .is_some()
    );
    let started = Instant::now();
    assert_retryable(
        repo.lock_with_columns(&mut other, &p, b1, LockMode::Exclusive, LockMode::Exclusive)
            .await,
    );
    assert!(started.elapsed() >= Duration::from_secs(4));
    env.rollback(other).await;
    env.rollback(holder).await;

    // A missing board: `None`.
    let mut tx = env.begin().await;
    assert!(
        repo.lock_with_columns(
            &mut tx,
            &p,
            BoardId::new(999),
            LockMode::Shared,
            LockMode::Exclusive
        )
        .await
        .expect("lock missing")
        .is_none()
    );
    env.rollback(tx).await;
}
