//! `BoardColumnRepository` on the real storage (task #45; DA3, T2, LA16, LA19;
//! data-integrity-and-concurrency.md Tag deletion).

#![allow(
    clippy::too_many_lines,
    reason = "each test is one storage scenario, read top to bottom"
)]

use crate::support_repo;

use planner_data::capabilities::{
    ICreateRepository, IDeleteRepository, IReadRepository, IUpdateRepository,
};
use planner_data::error::ForeignKeyKind;
use planner_data::page::{LockMode, Order, PageRequest};
use planner_data::repositories::{BoardColumnFilter, IBoardColumnRepository};
use planner_data_mariadb::repositories::project::{
    BoardColumnRepository, BoardRepository, TagRepository,
};
use planner_data_mariadb::validation::RULE_LIMIT;
use planner_domain::entities::{BoardColumn, NewBoard};
use planner_domain::enums::BoardColumnKind;
use planner_domain::ids::{BoardColumnId, BoardId, TagId};
use planner_domain::values::{Name200, ProjectName};
use support_repo::{Env, assert_fk, assert_invalid, assert_other, assert_unique, create_tag};

fn new_board(name: &str, tags: &[TagId]) -> NewBoard {
    NewBoard::new(Name200::new(name).expect("valid"), tags.iter().copied()).expect("valid")
}

fn ids(columns: &[BoardColumn]) -> Vec<BoardColumnId> {
    columns.iter().map(|c| c.id).collect()
}

fn page(offset: u64, limit: u16, order: Order) -> PageRequest {
    PageRequest {
        offset,
        limit,
        order,
    }
}

/// Creates the board row and its columns; returns the board and the column ids in order.
async fn create_board(
    env: &Env,
    p: &ProjectName,
    name: &str,
    tags: &[TagId],
) -> (BoardId, Vec<BoardColumnId>) {
    let boards = BoardRepository::new(env.pool.clone());
    let repo = BoardColumnRepository::new(env.pool.clone());
    let new = new_board(name, tags);
    let board = boards.create(None, p, &new).await.expect("create board");
    let mut columns = Vec::new();
    for column in new.columns(board) {
        columns.push(repo.create(None, p, &column).await.expect("create column"));
    }
    (board, columns)
}

#[tokio::test]
async fn read_create_update_delete_and_columns_of_tag() {
    let (env, p) = Env::project().await;
    let repo = BoardColumnRepository::new(env.pool.clone());
    let (ta, tb) = (
        create_tag(&env, &p, "ta").await,
        create_tag(&env, &p, "tb").await,
    );
    let (b1, c1) = create_board(&env, &p, "One", &[ta, tb]).await;
    let (b2, c2) = create_board(&env, &p, "Two", &[ta]).await;

    let open = repo
        .get(None, &p, &c1[0])
        .await
        .expect("get")
        .expect("exists");
    assert_eq!(
        (open.board(), open.kind, open.position()),
        (b1, BoardColumnKind::Open, None)
    );
    let tag_b = repo
        .get(None, &p, &c1[2])
        .await
        .expect("get")
        .expect("exists");
    assert_eq!(
        (tag_b.board(), tag_b.kind, tag_b.position()),
        (b1, BoardColumnKind::Tag(tb), Some(2))
    );
    assert!(
        repo.get(None, &p, &BoardColumnId::new(999))
            .await
            .expect("get")
            .is_none()
    );
    assert!(repo.exists(None, &p, &c2[1]).await.expect("exists"));
    assert!(
        !repo
            .exists(None, &p, &BoardColumnId::new(999))
            .await
            .expect("exists")
    );

    // Constraints: one column per tag and per fixed kind on a board; existing board and tag.
    let again = new_board("again", &[ta]);
    let dup = again.columns(b1);
    assert_unique(
        repo.create(None, &p, &dup[0]).await,
        "uq_board_columns_fixed",
    );
    assert_unique(repo.create(None, &p, &dup[1]).await, "uq_board_columns_tag");
    assert_fk(
        repo.create(None, &p, &again.columns(BoardId::new(999))[0])
            .await,
        "fk_board_columns_board",
        ForeignKeyKind::Missing,
    );
    assert_fk(
        repo.create(None, &p, &new_board("x", &[TagId::new(999)]).columns(b2)[1])
            .await,
        "fk_board_columns_tag",
        ForeignKeyKind::Missing,
    );

    // list_columns_of_tag: each with its board, ascending column id.
    assert_eq!(
        repo.list_columns_of_tag(None, &p, ta)
            .await
            .expect("of tag"),
        [(b1, c1[1]), (b2, c2[1])]
    );
    assert_eq!(
        repo.list_columns_of_tag(None, &p, tb)
            .await
            .expect("of tag"),
        [(b1, c1[2])]
    );

    // Update of the position (the only mutable column).
    let moved = BoardColumn::restore(c1[2], b1, BoardColumnKind::Tag(tb), Some(7), None);
    assert!(repo.update(None, &p, &moved).await.expect("update"));
    assert!(
        repo.update(None, &p, &moved)
            .await
            .expect("unchanged update")
    );
    assert_eq!(
        repo.get(None, &p, &c1[2])
            .await
            .expect("get")
            .and_then(|c| c.position()),
        Some(7)
    );
    let ghost = BoardColumn::restore(
        BoardColumnId::new(999),
        b1,
        BoardColumnKind::Tag(tb),
        Some(1),
        None,
    );
    assert!(!repo.update(None, &p, &ghost).await.expect("update missing"));

    // Pages and the board filter.
    let first = repo
        .list(
            None,
            &p,
            &BoardColumnFilter::default(),
            &page(0, 3, Order::Asc),
        )
        .await
        .expect("page");
    assert_eq!(
        (ids(&first.items), first.total),
        (
            c1[..3].to_vec(),
            u32::try_from(c1.len() + c2.len()).expect("few")
        )
    );
    let of_b2 = repo
        .list(
            None,
            &p,
            &BoardColumnFilter { board: Some(b2) },
            &page(0, 5, Order::Desc),
        )
        .await
        .expect("page");
    assert_eq!(ids(&of_b2.items), [c2[2], c2[1], c2[0]]);

    // Row rules ck_board_columns_tag / ck_board_columns_position, before any statement.
    let closed = BoardColumnRepository::new(env.closed_pool().await);
    let positioned_open = BoardColumn::restore(c1[0], b1, BoardColumnKind::Open, Some(1), None);
    let unpositioned_tag = BoardColumn::restore(c1[1], b1, BoardColumnKind::Tag(ta), None, None);
    for r in [&repo, &closed] {
        assert_invalid(
            r.update(None, &p, &positioned_open).await,
            "board_columns",
            "position",
            "ck_board_columns_position",
        );
        assert_invalid(
            r.update(None, &p, &unpositioned_tag).await,
            "board_columns",
            "position",
            "ck_board_columns_position",
        );
        assert_invalid(
            r.list(
                None,
                &p,
                &BoardColumnFilter::default(),
                &page(0, 0, Order::Asc),
            )
            .await,
            "board_columns",
            "limit",
            RULE_LIMIT,
        );
    }
    assert_other(closed.get(None, &p, &c1[0]).await);

    // Locking reads and Some(tx).
    let mut tx = env.begin().await;
    assert_eq!(
        ids(&repo
            .list_locked(
                &mut tx,
                &p,
                &BoardColumnFilter { board: Some(b1) },
                LockMode::Exclusive
            )
            .await
            .expect("list locked")),
        c1
    );
    assert!(
        repo.get_locked(&mut tx, &p, &c2[0], LockMode::Shared)
            .await
            .expect("get locked")
            .is_some()
    );
    assert!(
        repo.delete(Some(&mut tx), &p, &c1[1])
            .await
            .expect("delete in tx")
    );
    assert_eq!(
        repo.list_columns_of_tag(Some(&mut tx), &p, ta)
            .await
            .expect("of tag"),
        [(b2, c2[1])]
    );
    env.rollback(tx).await;

    // Delete; deleting a tag cascades to the columns it defines.
    assert!(repo.delete(None, &p, &c1[2]).await.expect("delete"));
    assert!(!repo.delete(None, &p, &c1[2]).await.expect("delete again"));
    assert!(
        TagRepository::new(env.pool.clone())
            .delete(None, &p, &ta)
            .await
            .expect("delete tag")
    );
    support_repo::assert_empty(
        &repo
            .list_columns_of_tag(None, &p, ta)
            .await
            .expect("of tag"),
    );
    assert!(!repo.exists(None, &p, &c2[1]).await.expect("cascaded"));
}
