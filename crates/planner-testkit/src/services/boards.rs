//! Fake of `IBoardService`.

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{
    BoardConfiguration, BoardListView, BoardPatch, BoardReadInput, BoardSummary, BoardSwitcher,
    BoardTagOptions, BoardView, CardMoveInput, CardPageInput, CardPlacesView, ColumnCardsView,
    ColumnOrderInput, ColumnPatch, ColumnPlaceInput, CreationColumn, FilterInput, NewBoardInput,
    NewColumnInput, PlanningListInput, RememberedBoard, WorkItemDetail,
};
use planner_business_contracts::error::BusinessError;
use planner_business_contracts::services::boards::IBoardService;
use planner_domain::ids::WorkItemId;

use super::fake_service;

fake_service! {
    /// The fake [`IBoardService`] (module [`crate::services`]).
    FakeBoardService: IBoardService {
        fn list_boards(
            caller: &Caller => Caller,
            project: &str => String,
            input: &PlanningListInput => PlanningListInput,
        ) -> BoardListView;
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
        fn creation_column(
            caller: &Caller => Caller,
            project: &str => String,
            id: u16 => u16,
            column_id: u16 => u16,
        ) -> CreationColumn;
        fn board_configuration(
            caller: &Caller => Caller,
            project: &str => String,
            id: u16 => u16,
        ) -> BoardConfiguration;
        fn new_board_tags(caller: &Caller => Caller, project: &str => String) -> BoardTagOptions;
        fn column_cards(
            caller: &Caller => Caller,
            project: &str => String,
            id: u16 => u16,
            column_id: u16 => u16,
            input: &CardPageInput => CardPageInput,
        ) -> ColumnCardsView;
        fn card_places(
            caller: &Caller => Caller,
            project: &str => String,
            id: u16 => u16,
            wiid: u32 => u32,
            filter: &FilterInput => FilterInput,
        ) -> CardPlacesView;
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
        ) -> BoardSummary;
        fn remove_column(
            caller: &Caller => Caller,
            project: &str => String,
            id: u16 => u16,
            column_id: u16 => u16,
        ) -> BoardSummary;
        fn place_column(
            caller: &Caller => Caller,
            project: &str => String,
            id: u16 => u16,
            column_id: u16 => u16,
            input: &ColumnPlaceInput => ColumnPlaceInput,
        ) -> BoardSummary;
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
        ) -> Option<WorkItemId>;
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
