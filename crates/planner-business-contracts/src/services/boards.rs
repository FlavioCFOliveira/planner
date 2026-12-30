//! `IBoardService`: contract of the boards business unit (layered-architecture.md#business-units).
//!
//! functional-spec/kanban-boards.md: boards, columns, card pages, card
//! move, manual card order.

use planner_domain::ids::WorkItemId;

use crate::caller::Caller;
use crate::dto::{
    BoardConfiguration, BoardListView, BoardPatch, BoardReadInput, BoardSummary, BoardSwitcher,
    BoardTagOptions, BoardView, CardMoveInput, CardPageInput, CardPlacesView, ColumnCardsView,
    ColumnOrderInput, ColumnPatch, ColumnPlaceInput, CreationColumn, FilterInput, NewBoardInput,
    NewColumnInput, PlanningListInput, RememberedBoard, WorkItemDetail,
};
use crate::error::BusinessError;

/// The boards unit (layered-architecture.md, Business units).
///
/// Reads need `read`. Board configuration needs `read+write` and the `owner` role, or an
/// administrator (FR-KBN-016, FR-KBN-023); card moves and manual order need `read+write`
/// (FR-KBN-015, UC-KBN-001).
pub trait IBoardService: Send + Sync {
    /// The boards of the project, each with its columns and the whole tag of each tag column
    /// (FR-KBN-001, FR-KBN-027), in the order of the board switcher. The free text `search` of `input`
    /// keeps those whose name contains it, ignoring letter case, and `#<id>` the board of that id
    /// (FR-KBN-085). `GET /projects/{p}/boards`.
    fn list_boards(
        &self,
        caller: &Caller,
        project: &str,
        input: &PlanningListInput,
    ) -> impl Future<Output = Result<BoardListView, BusinessError>> + Send;

    /// Creates a board with its ordered tag columns (FR-KBN-001…003, FR-KBN-016, FR-KBN-020,
    /// FR-KBN-022, FR-KBN-024). `POST /projects/{p}/boards`.
    fn create_board(
        &self,
        caller: &Caller,
        project: &str,
        input: &NewBoardInput,
    ) -> impl Future<Output = Result<BoardSummary, BusinessError>> + Send;

    /// The board read: its columns in board order, each with its count, its WIP state and its
    /// first card page under the filter, the card contents, the applied filter and the board
    /// switcher (FR-KBN-002…006, FR-KBN-015, FR-KBN-019, FR-KBN-034, FR-KBN-035, FR-KBN-037,
    /// FR-KBN-040, FR-KBN-053, FR-KBN-054, FR-KBN-058; web-api.md Board column pages).
    /// `GET /projects/{p}/boards/{id}`.
    fn get_board(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
        input: &BoardReadInput,
    ) -> impl Future<Output = Result<BoardView, BusinessError>> + Send;

    /// The column of a board from which a Work Item is created, as the board list gives it, and
    /// the kinds that may be created there: a column that takes new Work Items, so not `closed` (FR-KBN-042); any other one, or a board
    /// absent from the project, is `NOT_FOUND`. Level **W**.
    /// `GET /projects/{p}/boards/{id}/columns/{column_id}/new` (WEBSITE).
    fn creation_column(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
        column_id: u16,
    ) -> impl Future<Output = Result<CreationColumn, BusinessError>> + Send;

    /// The board with its columns and the tags it may still take, for the configuration form and
    /// for `Create list`, refused with `FORBIDDEN` unless the caller may configure it: the forms
    /// have the level and role of the write (FR-KBN-016, FR-KBN-020, FR-KBN-023, FR-KBN-048,
    /// FR-KBN-066; web-api.md WEBSITE routes, Forms). `GET /projects/{p}/boards/{id}/edit`,
    /// `GET /projects/{p}/boards/{id}/columns/new` (WEBSITE).
    fn board_configuration(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
    ) -> impl Future<Output = Result<BoardConfiguration, BusinessError>> + Send;

    /// The tags a new board may take, every one of them offered (FR-KBN-003, FR-KBN-066). Level
    /// **W**, role `owner`. `GET /projects/{p}/boards/new` (WEBSITE).
    fn new_board_tags(
        &self,
        caller: &Caller,
        project: &str,
    ) -> impl Future<Output = Result<BoardTagOptions, BusinessError>> + Send;

    /// A card page of a column, by `limit` and `offset` in card order under the filter; `total`
    /// is the column's count; with the applied filter and the right to move cards (FR-KBN-015,
    /// FR-KBN-034, FR-KBN-035, FR-KBN-040, FR-KBN-050, FR-PLT-033; web-api.md Board column
    /// pages).
    /// `GET /projects/{p}/boards/{id}/columns/{column_id}/cards`.
    fn column_cards(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
        column_id: u16,
        input: &CardPageInput,
    ) -> impl Future<Output = Result<ColumnCardsView, BusinessError>> + Send;

    /// Where the cards of the Work Item `wiid` are on the board under the filter, and the count
    /// and WIP state of every column, in one consistent read: what the board shows after a card
    /// move (FR-KBN-004…006, FR-KBN-034, FR-KBN-035, FR-KBN-037, FR-KBN-040, BR-KBN-003). A Work
    /// Item absent from the project is `NOT_FOUND`. Level **R**. Read by
    /// `POST /projects/{p}/boards/{id}/moves` (WEBSITE) after [`Self::move_card`].
    fn card_places(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
        wiid: u32,
        filter: &FilterInput,
    ) -> impl Future<Output = Result<CardPlacesView, BusinessError>> + Send;

    /// Renames a board or sets its ordered tag columns (FR-KBN-003, FR-KBN-016, FR-KBN-020,
    /// FR-KBN-022…024). A change without the configuration it started from, `base`, is refused
    /// with `REQUIRED` on `base` (FR-KBN-083), and one of a board that no longer has that
    /// configuration with `KBN_BOARD_CHANGED`; nothing changes (FR-KBN-068).
    /// `PATCH /projects/{p}/boards/{id}`.
    fn update_board(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
        patch: &BoardPatch,
    ) -> impl Future<Output = Result<BoardSummary, BusinessError>> + Send;

    /// Adds one tag column after the last tag column; the others are kept as they are
    /// (FR-KBN-020, FR-KBN-024, FR-KBN-048, FR-KBN-070, FR-KBN-084). Returns the board as
    /// changed. Level **W**, role `owner`, as the two operations below.
    /// `POST /projects/{p}/boards/{id}/columns`.
    fn add_column(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
        input: &NewColumnInput,
    ) -> impl Future<Output = Result<BoardSummary, BusinessError>> + Send;

    /// Removes one tag column; the others are kept as they are (FR-KBN-049, FR-KBN-070,
    /// FR-KBN-084). A column no longer on the board is `NOT_FOUND` citing FR-KBN-070; `open` and
    /// `closed` are refused (FR-KBN-002). Returns the board as changed.
    /// `DELETE /projects/{p}/boards/{id}/columns/{column_id}`.
    fn remove_column(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
        column_id: u16,
    ) -> impl Future<Output = Result<BoardSummary, BusinessError>> + Send;

    /// Moves one tag column beside another, or after the last one when that neighbour is the
    /// column itself or no tag column of the board; the others keep their order (FR-KBN-047,
    /// FR-KBN-070, FR-KBN-084). Returns the board as changed. Refusals of the column as
    /// [`Self::remove_column`].
    /// `PUT /projects/{p}/boards/{id}/columns/{column_id}/place`.
    fn place_column(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
        column_id: u16,
        input: &ColumnPlaceInput,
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
    /// FR-KBN-025), or moves one card to the start or the end of the column (FR-KBN-043) and gives
    /// that card; `None` for the first form.
    /// `PUT /projects/{p}/boards/{id}/columns/{column_id}/order`.
    fn reorder_column(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
        column_id: u16,
        input: &ColumnOrderInput,
    ) -> impl Future<Output = Result<Option<WorkItemId>, BusinessError>> + Send;

    /// Sets or clears the WIP limit of a tag column (FR-KBN-016, FR-KBN-036, FR-KBN-039); returns
    /// the board as the board list gives it (W22). Level **W**, role `owner`.
    /// `PATCH /projects/{p}/boards/{id}/columns/{column_id}`.
    fn set_wip_limit(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
        column_id: u16,
        patch: &ColumnPatch,
    ) -> impl Future<Output = Result<BoardSummary, BusinessError>> + Send;

    /// The board switcher: the boards of the project ordered by name ignoring letter case, the
    /// first 200 of those whose name contains `q`, trimmed, ignoring letter case, and, without a
    /// search, the `recent` boards that still exist when the project has more than 10 boards (FR-KBN-053, FR-KBN-054,
    /// FR-KBN-058). Level **R**. `GET /projects/{p}/boards/switcher` (WEBSITE).
    fn board_switcher(
        &self,
        caller: &Caller,
        project: &str,
        recent: &[u16],
        q: Option<&str>,
    ) -> impl Future<Output = Result<BoardSwitcher, BusinessError>> + Send;

    /// The remembered board of the project for the caller: `None` when `board` is not a board
    /// of the project; otherwise the board with `filter` resolved in lenient mode, each stale
    /// or invalid token dropped (FR-KBN-061, FR-KBN-063, BR-KBN-007). Level **R**. WEBSITE only
    /// (FR-KBN-059).
    fn remembered_board(
        &self,
        caller: &Caller,
        project: &str,
        board: u16,
        filter: &FilterInput,
    ) -> impl Future<Output = Result<Option<RememberedBoard>, BusinessError>> + Send;
}
