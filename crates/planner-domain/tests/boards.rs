//! Unit tests of `Board`, `BoardColumn` and `NewBoard` (testing.md T1; domain-model.md Board;
//! FR-KBN-002, FR-KBN-003, FR-KBN-020, FR-KBN-023, FR-KBN-024).

use planner_domain::entities::{
    Board, BoardColumn, EntityError, MAX_TAG_COLUMNS, NewBoard, NewBoardColumn,
};
use planner_domain::enums::BoardColumnKind;
use planner_domain::ids::{BoardColumnId, BoardId, TagId};
use planner_domain::values::Name200;

const BOARD: BoardId = BoardId::new(7);
const OPEN: BoardColumnId = BoardColumnId::new(1000);
const CLOSED: BoardColumnId = BoardColumnId::new(1001);

fn name() -> Name200 {
    Name200::new("Flow").unwrap()
}

fn tag(n: u16) -> TagId {
    TagId::new(n)
}

fn col(n: u16) -> BoardColumnId {
    BoardColumnId::new(n)
}

/// A stored board whose tag columns have ids and tags 1..=n at positions 1..=n.
fn board(n: u16) -> Board {
    Board::restore(
        BOARD,
        name(),
        OPEN,
        (1..=n).map(|i| (col(i), tag(i), u8::try_from(i).unwrap(), None)),
        CLOSED,
    )
    .unwrap()
}

/// The tag columns of `board` as (column id, tag, position).
fn tag_columns(board: &Board) -> Vec<(u16, u16, Option<u8>)> {
    board
        .columns()
        .iter()
        .filter_map(|c| c.kind.tag_id().map(|t| (c.id.get(), t.get(), c.position())))
        .collect()
}

/// No tag at all.
const NO_TAGS: [TagId; 0] = [];

/// No column moved.
const NONE_MOVED: [(u16, Option<u8>); 0] = [];

/// Columns returned as moved, as (column id, new position).
fn moved(columns: &[BoardColumn]) -> Vec<(u16, Option<u8>)> {
    columns.iter().map(|c| (c.id.get(), c.position())).collect()
}

/// Checks the FR-KBN-002 shape: `open` first, `closed` last, exactly one of each, every column
/// on `BOARD`, positions only on tag columns.
fn assert_shape(board: &Board) {
    let columns = board.columns();
    assert!(columns.len() >= 2);
    assert_eq!(
        columns.first().map(|c| (c.id, c.kind)),
        Some((OPEN, BoardColumnKind::Open))
    );
    assert_eq!(
        columns.last().map(|c| (c.id, c.kind)),
        Some((CLOSED, BoardColumnKind::Closed))
    );
    for column in &columns[1..columns.len() - 1] {
        assert!(matches!(column.kind, BoardColumnKind::Tag(_)), "{column:?}");
        assert!(column.position().is_some());
    }
    assert_eq!(columns[0].position(), None);
    assert_eq!(columns[columns.len() - 1].position(), None);
    assert!(columns.iter().all(|c| c.board() == BOARD));
}

// ------------------------------------------------------------------------------------------
// NewBoard
// ------------------------------------------------------------------------------------------

#[test]
fn fr_kbn_024_max_tag_columns_is_50() {
    assert_eq!(MAX_TAG_COLUMNS, 50);
}

#[test]
fn fr_kbn_002_new_board_without_tags_has_open_and_closed() {
    let new = NewBoard::new(name(), []).unwrap();
    assert_eq!(new.name().as_str(), "Flow");
    assert_eq!(new.tags(), NO_TAGS);
    let columns = new.columns(BOARD);
    let kinds: Vec<_> = columns
        .iter()
        .map(|c| (c.board(), c.kind(), c.position()))
        .collect();
    assert_eq!(
        kinds,
        [
            (BOARD, BoardColumnKind::Open, None),
            (BOARD, BoardColumnKind::Closed, None)
        ]
    );
}

#[test]
fn fr_kbn_003_fr_kbn_023_new_board_columns_follow_the_tag_order() {
    let new = NewBoard::new(name(), [tag(9), tag(3), tag(5)]).unwrap();
    assert_eq!(new.tags(), [tag(9), tag(3), tag(5)]);
    let kinds: Vec<_> = new
        .columns(BOARD)
        .iter()
        .map(|c| (c.kind(), c.position()))
        .collect();
    assert_eq!(
        kinds,
        [
            (BoardColumnKind::Open, None),
            (BoardColumnKind::Tag(tag(9)), Some(1)),
            (BoardColumnKind::Tag(tag(3)), Some(2)),
            (BoardColumnKind::Tag(tag(5)), Some(3)),
            (BoardColumnKind::Closed, None),
        ]
    );
}

#[test]
fn fr_kbn_020_new_board_refuses_a_tag_given_twice() {
    let err = NewBoard::new(name(), [tag(1), tag(2), tag(1)]).unwrap_err();
    assert_eq!(err, EntityError::BoardDuplicateTagColumn(tag(1)));
    assert_eq!(err.requirement(), Some("FR-KBN-020"));
}

#[test]
fn fr_kbn_024_new_board_accepts_50_tags_with_positions_1_to_50() {
    let new = NewBoard::new(name(), (1..=50).map(tag)).unwrap();
    let columns = new.columns(BOARD);
    assert_eq!(columns.len(), 52);
    let positions: Vec<_> = columns[1..51]
        .iter()
        .map(NewBoardColumn::position)
        .collect();
    let expected: Vec<_> = (1..=50).map(Some).collect();
    assert_eq!(positions, expected);
}

#[test]
fn fr_kbn_024_new_board_refuses_51_tags() {
    let err = NewBoard::new(name(), (1..=51).map(tag)).unwrap_err();
    assert_eq!(err, EntityError::BoardTooManyTagColumns);
    assert_eq!(err.requirement(), Some("FR-KBN-024"));
}

// ------------------------------------------------------------------------------------------
// Board::restore, BoardColumn::restore (LA8, DM4)
// ------------------------------------------------------------------------------------------

#[test]
fn la8_board_column_restore_keeps_every_field() {
    let column = BoardColumn::restore(col(3), BOARD, BoardColumnKind::Tag(tag(4)), Some(2), None);
    assert_eq!(
        (column.id, column.board(), column.kind, column.position()),
        (col(3), BOARD, BoardColumnKind::Tag(tag(4)), Some(2))
    );
    let open = BoardColumn::restore(OPEN, BOARD, BoardColumnKind::Open, None, None);
    assert_eq!(open.position(), None);
}

#[test]
fn dm4_fr_kbn_002_board_restore_orders_tag_columns_by_position() {
    let restored = Board::restore(
        BOARD,
        name(),
        OPEN,
        [
            (col(3), tag(30), 3, None),
            (col(1), tag(10), 1, None),
            (col(2), tag(20), 2, None),
        ],
        CLOSED,
    )
    .unwrap();
    assert_eq!((restored.id, restored.name.as_str()), (BOARD, "Flow"));
    assert_shape(&restored);
    assert_eq!(
        tag_columns(&restored),
        [(1, 10, Some(1)), (2, 20, Some(2)), (3, 30, Some(3))]
    );
}

#[test]
fn dm4_fr_kbn_002_board_restore_without_tag_columns() {
    let restored = board(0);
    assert_shape(&restored);
    assert_eq!(restored.columns().len(), 2);
}

#[test]
fn dm4_fr_kbn_020_board_restore_refuses_a_repeated_tag() {
    let err = Board::restore(
        BOARD,
        name(),
        OPEN,
        [(col(1), tag(5), 1, None), (col(2), tag(5), 2, None)],
        CLOSED,
    )
    .unwrap_err();
    assert_eq!(err, EntityError::BoardDuplicateTagColumn(tag(5)));
}

// ------------------------------------------------------------------------------------------
// add_tag_column
// ------------------------------------------------------------------------------------------

#[test]
fn fr_kbn_023_add_tag_column_at_0_moves_every_tag_column_up() {
    let mut b = board(3);
    let (new, moved_columns) = b.add_tag_column(tag(99), 0).unwrap();
    assert_eq!(
        (new.board(), new.kind(), new.position()),
        (BOARD, BoardColumnKind::Tag(tag(99)), Some(1))
    );
    assert_eq!(
        moved(&moved_columns),
        [(1, Some(2)), (2, Some(3)), (3, Some(4))]
    );
    assert_eq!(
        tag_columns(&b),
        [(1, 1, Some(2)), (2, 2, Some(3)), (3, 3, Some(4))]
    );
    assert_shape(&b);
}

#[test]
fn fr_kbn_023_add_tag_column_in_the_middle_moves_the_later_ones() {
    let mut b = board(3);
    let (new, moved_columns) = b.add_tag_column(tag(99), 1).unwrap();
    assert_eq!(new.position(), Some(2));
    assert_eq!(moved(&moved_columns), [(2, Some(3)), (3, Some(4))]);
    // The new column is not part of the board until read back.
    assert_eq!(
        tag_columns(&b),
        [(1, 1, Some(1)), (2, 2, Some(3)), (3, 3, Some(4))]
    );
}

#[test]
fn fr_kbn_023_add_tag_column_at_n_appends_and_moves_nothing() {
    let mut b = board(3);
    let (new, moved_columns) = b.add_tag_column(tag(99), 3).unwrap();
    assert_eq!(new.position(), Some(4));
    assert_eq!(moved(&moved_columns), NONE_MOVED);
    assert_eq!(b, board(3));
}

#[test]
fn fr_kbn_003_add_tag_column_to_an_empty_board() {
    let mut b = board(0);
    let (new, moved_columns) = b.add_tag_column(tag(1), 0).unwrap();
    assert_eq!(new.position(), Some(1));
    assert_eq!(moved(&moved_columns), NONE_MOVED);
}

#[test]
fn fr_kbn_023_add_tag_column_refuses_an_index_past_n() {
    let mut b = board(3);
    let err = b.add_tag_column(tag(99), 4).unwrap_err();
    assert_eq!(
        err,
        EntityError::BoardColumnIndexOutOfRange {
            index: 4,
            tag_columns: 3
        }
    );
    assert_eq!(err.requirement(), Some("FR-KBN-023"));
    assert!(b.add_tag_column(tag(99), usize::MAX).is_err());
    assert_eq!(b, board(3));
}

#[test]
fn fr_kbn_020_add_tag_column_refuses_a_tag_already_on_the_board() {
    let mut b = board(3);
    let err = b.add_tag_column(tag(2), 0).unwrap_err();
    assert_eq!(err, EntityError::BoardDuplicateTagColumn(tag(2)));
    assert_eq!(b, board(3));
}

#[test]
fn fr_kbn_024_add_tag_column_accepts_the_50th_tag_column() {
    let mut b = board(49);
    let (new, moved_columns) = b.add_tag_column(tag(50), 49).unwrap();
    assert_eq!(new.position(), Some(50));
    assert_eq!(moved(&moved_columns), NONE_MOVED);
    let mut b = board(49);
    let (new, moved_columns) = b.add_tag_column(tag(50), 0).unwrap();
    assert_eq!(new.position(), Some(1));
    assert_eq!(
        moved_columns.last().map(BoardColumn::position),
        Some(Some(50))
    );
}

#[test]
fn fr_kbn_024_add_tag_column_refuses_a_51st_tag_column() {
    let mut b = board(50);
    for index in [0, 25, 50] {
        let err = b.add_tag_column(tag(51), index).unwrap_err();
        assert_eq!(err, EntityError::BoardTooManyTagColumns);
        assert_eq!(err.requirement(), Some("FR-KBN-024"));
    }
    assert_eq!(b, board(50));
}

// ------------------------------------------------------------------------------------------
// remove_tag_column
// ------------------------------------------------------------------------------------------

#[test]
fn fr_kbn_003_remove_tag_column_moves_the_later_ones_down() {
    let mut b = board(4);
    let moved_columns = b.remove_tag_column(col(2)).unwrap();
    assert_eq!(moved(&moved_columns), [(3, Some(2)), (4, Some(3))]);
    assert_eq!(
        tag_columns(&b),
        [(1, 1, Some(1)), (3, 3, Some(2)), (4, 4, Some(3))]
    );
    assert_shape(&b);
}

#[test]
fn fr_kbn_003_remove_first_and_last_tag_column() {
    let mut b = board(3);
    assert_eq!(
        moved(&b.remove_tag_column(col(1)).unwrap()),
        [(2, Some(1)), (3, Some(2))]
    );
    assert_eq!(moved(&b.remove_tag_column(col(3)).unwrap()), NONE_MOVED);
    assert_eq!(tag_columns(&b), [(2, 2, Some(1))]);
    assert_eq!(moved(&b.remove_tag_column(col(2)).unwrap()), NONE_MOVED);
    assert_eq!(b, board(0));
}

#[test]
fn fr_kbn_002_remove_tag_column_refuses_open_and_closed() {
    let mut b = board(2);
    for fixed in [OPEN, CLOSED] {
        let err = b.remove_tag_column(fixed).unwrap_err();
        assert_eq!(err, EntityError::BoardFixedColumn(fixed));
        assert_eq!(err.requirement(), Some("FR-KBN-002"));
    }
    assert_eq!(b, board(2));
}

#[test]
fn remove_tag_column_of_a_column_not_on_the_board_is_not_found() {
    let mut b = board(2);
    let err = b.remove_tag_column(col(77)).unwrap_err();
    assert_eq!(err, EntityError::BoardColumnNotOnBoard(col(77)));
    assert_eq!(err.requirement(), None);
    assert_eq!(b, board(2));
}

// ------------------------------------------------------------------------------------------
// reorder_tag_columns
// ------------------------------------------------------------------------------------------

#[test]
fn fr_kbn_023_reorder_sets_positions_and_returns_only_moved_columns() {
    let mut b = board(4);
    let moved_columns = b
        .reorder_tag_columns(&[col(1), col(3), col(2), col(4)])
        .unwrap();
    assert_eq!(moved(&moved_columns), [(3, Some(2)), (2, Some(3))]);
    assert_eq!(
        tag_columns(&b),
        [
            (1, 1, Some(1)),
            (3, 3, Some(2)),
            (2, 2, Some(3)),
            (4, 4, Some(4))
        ]
    );
    assert_shape(&b);
}

#[test]
fn fr_kbn_023_reorder_with_the_current_order_moves_nothing() {
    let mut b = board(3);
    assert_eq!(
        moved(&b.reorder_tag_columns(&[col(1), col(2), col(3)]).unwrap()),
        NONE_MOVED
    );
    assert_eq!(b, board(3));
    let mut empty = board(0);
    assert_eq!(moved(&empty.reorder_tag_columns(&[]).unwrap()), NONE_MOVED);
}

#[test]
fn fr_kbn_023_reorder_reverses_all_columns() {
    let mut b = board(3);
    let moved_columns = b.reorder_tag_columns(&[col(3), col(2), col(1)]).unwrap();
    assert_eq!(moved(&moved_columns), [(3, Some(1)), (1, Some(3))]);
}

#[test]
fn fr_kbn_023_reorder_refuses_anything_but_a_permutation() {
    let mut b = board(3);
    for order in [
        vec![],
        vec![col(1), col(2)],
        vec![col(1), col(2), col(3), col(3)],
        vec![col(1), col(1), col(2)],
        vec![col(1), col(2), col(9)],
        vec![OPEN, col(2), col(3)],
        vec![col(1), col(2), CLOSED],
    ] {
        let err = b.reorder_tag_columns(&order).unwrap_err();
        assert_eq!(err, EntityError::BoardOrderNotPermutation, "{order:?}");
        assert_eq!(err.requirement(), Some("FR-KBN-023"));
    }
    assert_eq!(b, board(3));
}
