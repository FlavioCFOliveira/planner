//! Fake of `IBoardService`.

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{
    BoardCardView, BoardPatch, BoardReadInput, BoardSummary, BoardSwitcher, BoardView,
    CardMoveInput, CardPageInput, ColumnOrderInput, ColumnPatch, ColumnPlaceInput, FilterInput,
    NewBoardInput, NewColumnInput, PageInput, RememberedBoard, ResultPage, WorkItemDetail,
};
use planner_business_contracts::error::BusinessError;
use planner_business_contracts::services::boards::IBoardService;

use super::fake_service;

fake_service! {
    /// The fake [`IBoardService`] (module [`crate::services`]).
    FakeBoardService: IBoardService {
        fn list_boards(
            caller: &Caller => Caller,
            project: &str => String,
            page: &PageInput => PageInput,
        ) -> ResultPage<BoardSummary>;
        fn create_board(
            caller: &Caller => Caller,
            project: &str => String,
            input: &NewBoardInput => NewBoardInput,
        ) -> BoardSummary;
        fn get_board(
            caller: &Caller => Caller,
            project: &str => String,
            id: u16 => u16,
            input: &BoardReadInput => BoardReadInput,
        ) -> BoardView;
        fn board_summary(
            caller: &Caller => Caller,
            project: &str => String,
            id: u16 => u16,
        ) -> BoardSummary;
        fn board_configuration(
            caller: &Caller => Caller,
            project: &str => String,
            id: u16 => u16,
        ) -> BoardSummary;
        fn column_cards(
            caller: &Caller => Caller,
            project: &str => String,
            id: u16 => u16,
            column_id: u16 => u16,
            input: &CardPageInput => CardPageInput,
        ) -> ResultPage<BoardCardView>;
        fn update_board(
            caller: &Caller => Caller,
            project: &str => String,
            id: u16 => u16,
            patch: &BoardPatch => BoardPatch,
        ) -> BoardSummary;
        fn add_column(
            caller: &Caller => Caller,
            project: &str => String,
            id: u16 => u16,
            input: &NewColumnInput => NewColumnInput,
        ) -> ();
        fn remove_column(
            caller: &Caller => Caller,
            project: &str => String,
            id: u16 => u16,
            column_id: u16 => u16,
        ) -> ();
        fn place_column(
            caller: &Caller => Caller,
            project: &str => String,
            id: u16 => u16,
            column_id: u16 => u16,
            input: &ColumnPlaceInput => ColumnPlaceInput,
        ) -> ();
        fn delete_board(caller: &Caller => Caller, project: &str => String, id: u16 => u16) -> ();
        fn move_card(
            caller: &Caller => Caller,
            project: &str => String,
            id: u16 => u16,
            input: &CardMoveInput => CardMoveInput,
        ) -> WorkItemDetail;
        fn reorder_column(
            caller: &Caller => Caller,
            project: &str => String,
            id: u16 => u16,
            column_id: u16 => u16,
            input: &ColumnOrderInput => ColumnOrderInput,
        ) -> ();
        fn set_wip_limit(
            caller: &Caller => Caller,
            project: &str => String,
            id: u16 => u16,
            column_id: u16 => u16,
            patch: &ColumnPatch => ColumnPatch,
        ) -> BoardSummary;
        fn board_switcher(
            caller: &Caller => Caller,
            project: &str => String,
            recent: &[u16] => Vec<u16>,
            q: Option<&str> => Option<String>,
        ) -> BoardSwitcher;
        fn remembered_board(
            caller: &Caller => Caller,
            project: &str => String,
            board: u16 => u16,
            filter: &FilterInput => FilterInput,
        ) -> Option<RememberedBoard>;
    }
}
