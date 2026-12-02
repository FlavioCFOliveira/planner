//! Fake of `IBoardService`.

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{
    BoardCardView, BoardPatch, BoardView, CardMoveInput, CardPageInput, ColumnOrderInput,
    FilterInput, NewBoardInput, PageInput, ResultPage,
};
use planner_business_contracts::error::BusinessError;
use planner_business_contracts::services::boards::IBoardService;
use planner_domain::entities::Board;
use planner_domain::ids::{BoardId, WorkItemId};

use super::fake_service;

fake_service! {
    /// The fake [`IBoardService`] (module [`crate::services`]).
    FakeBoardService: IBoardService {
        fn list_boards(
            caller: &Caller => Caller,
            project: &str => String,
            page: &PageInput<u16> => PageInput<u16>,
        ) -> ResultPage<Board, BoardId>;
        fn create_board(
            caller: &Caller => Caller,
            project: &str => String,
            input: &NewBoardInput => NewBoardInput,
        ) -> Board;
        fn get_board(
            caller: &Caller => Caller,
            project: &str => String,
            id: u16 => u16,
            filter: &FilterInput => FilterInput,
        ) -> BoardView;
        fn board_configuration(
            caller: &Caller => Caller,
            project: &str => String,
            id: u16 => u16,
        ) -> Board;
        fn column_cards(
            caller: &Caller => Caller,
            project: &str => String,
            id: u16 => u16,
            column_id: u16 => u16,
            input: &CardPageInput => CardPageInput,
        ) -> ResultPage<BoardCardView, WorkItemId>;
        fn update_board(
            caller: &Caller => Caller,
            project: &str => String,
            id: u16 => u16,
            patch: &BoardPatch => BoardPatch,
        ) -> Board;
        fn delete_board(caller: &Caller => Caller, project: &str => String, id: u16 => u16) -> ();
        fn move_card(
            caller: &Caller => Caller,
            project: &str => String,
            id: u16 => u16,
            input: &CardMoveInput => CardMoveInput,
        ) -> ();
        fn reorder_column(
            caller: &Caller => Caller,
            project: &str => String,
            id: u16 => u16,
            column_id: u16 => u16,
            input: &ColumnOrderInput => ColumnOrderInput,
        ) -> ();
    }
}
