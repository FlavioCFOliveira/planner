//! `IBoardService`: contract of the boards business unit (layered-architecture.md#business-units).
//!
//! functional-spec/kanban-boards.md: boards, columns, card pages, card
//! move, manual card order.

use planner_domain::ids::{BoardId, WorkItemId};

use crate::caller::Caller;
use crate::dto::{
    BoardCardView, BoardPatch, BoardSummary, BoardView, CardMoveInput, CardPageInput,
    ColumnOrderInput, FilterInput, NewBoardInput, PageInput, ResultPage, WorkItemDetail,
};
use crate::error::BusinessError;

/// The boards unit (layered-architecture.md, Business units).
///
/// Reads need `read`. Board configuration needs `read+write` and the `owner` role, or an
/// administrator (FR-KBN-016, FR-KBN-023); card moves and manual order need `read+write`
/// (FR-KBN-015, UC-KBN-001).
pub trait IBoardService: Send + Sync {
    /// The boards of the project, each with its columns and the whole tag of each tag column
    /// (FR-KBN-001, FR-KBN-027). `GET /projects/{p}/boards`.
    fn list_boards(
        &self,
        caller: &Caller,
        project: &str,
        page: &PageInput<u16>,
    ) -> impl Future<Output = Result<ResultPage<BoardSummary, BoardId>, BusinessError>> + Send;

    /// Creates a board with its ordered tag columns (FR-KBN-001…003, FR-KBN-016, FR-KBN-020,
    /// FR-KBN-022, FR-KBN-024). `POST /projects/{p}/boards`.
    fn create_board(
        &self,
        caller: &Caller,
        project: &str,
        input: &NewBoardInput,
    ) -> impl Future<Output = Result<BoardSummary, BusinessError>> + Send;

    /// The board read: its columns in board order, each with its first card page under the
    /// filters (FR-KBN-002…006, FR-KBN-015, FR-KBN-018, FR-KBN-019; web-api.md Board column
    /// pages). `GET /projects/{p}/boards/{id}`.
    fn get_board(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
        filter: &FilterInput,
    ) -> impl Future<Output = Result<BoardView, BusinessError>> + Send;

    /// The board with its columns, for the configuration form, refused with `FORBIDDEN`
    /// unless the caller may configure it: the form has the level and role of the write
    /// (FR-KBN-016, FR-KBN-023; web-api.md WEBSITE routes, Forms).
    /// `GET /projects/{p}/boards/{id}/edit`.
    fn board_configuration(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
    ) -> impl Future<Output = Result<BoardSummary, BusinessError>> + Send;

    /// The following card page of a column, after the card `after`, under the filters
    /// (FR-KBN-015, FR-KBN-018; web-api.md Board column pages).
    /// `GET /projects/{p}/boards/{id}/columns/{column_id}/cards`.
    fn column_cards(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
        column_id: u16,
        input: &CardPageInput,
    ) -> impl Future<Output = Result<ResultPage<BoardCardView, WorkItemId>, BusinessError>> + Send;

    /// Renames a board or sets its ordered tag columns (FR-KBN-003, FR-KBN-016, FR-KBN-020,
    /// FR-KBN-022…024). `PATCH /projects/{p}/boards/{id}`.
    fn update_board(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
        patch: &BoardPatch,
    ) -> impl Future<Output = Result<BoardSummary, BusinessError>> + Send;

    /// Deletes a board (FR-KBN-016). `DELETE /projects/{p}/boards/{id}`.
    fn delete_board(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
    ) -> impl Future<Output = Result<(), BusinessError>> + Send;

    /// Moves a card from one column to another, changing the Work Item's tags and, at
    /// `closed`, its state (FR-KBN-007…014, FR-KBN-019, FR-KBN-021, UC-KBN-001); the source
    /// column, when absent, is the column holding the card (FR-KBN-029, FR-KBN-030). Returns
    /// the moved card's Work Item as it stands after the move, read in the move's transaction
    /// (FR-KBN-028). `POST /projects/{p}/boards/{id}/moves`.
    fn move_card(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
        input: &CardMoveInput,
    ) -> impl Future<Output = Result<WorkItemDetail, BusinessError>> + Send;

    /// Reorders a subset of a column's cards among the positions they occupy (FR-KBN-015,
    /// FR-KBN-025). `PUT /projects/{p}/boards/{id}/columns/{column_id}/order`.
    fn reorder_column(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
        column_id: u16,
        input: &ColumnOrderInput,
    ) -> impl Future<Output = Result<(), BusinessError>> + Send;
}
