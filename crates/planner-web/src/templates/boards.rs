//! The board list and its item fragments, the Kanban board view, its cards and column pages, and the board create and
//! configuration fragments (FR-KBN-001…024, UC-KBN-001; web-api.md Board column pages, W7).
//!
//! The structs borrow the business outputs as the services return them (LA28). The card lists
//! carry the move and order URLs, built from the board and column ids (business-outputs.md
//! Board read), in the `data-*` attributes `planner.js` reads; they are rendered only when
//! `BoardView::can_move` allows, so `SortableJS` is enabled only then (LA29). Board configuration
//! controls follow `ProjectContext::can_manage_settings` (FR-KBN-016).

use std::fmt;

use askama::Template;
use planner_business_contracts::dto::{
    AssigneeInput, BoardCardView, BoardSummary, BoardView, FilterOptions, ProjectContext,
    ResultPage, TagOptions,
};
use planner_domain::ids::{BoardId, WorkItemId};
use planner_domain::values::ProjectName;

use super::layout::PageCaller;

/// The active filters of a board: `sprint`, `release`, `assignee` (FR-KBN-018, FR-KBN-032);
/// they apply to every column page (web-api.md Board column pages).
///
/// The values are the primitives of the request's query string: the presentation layer never
/// constructs a domain id from input (LA10).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BoardFilters {
    /// The Sprint filter (a Sprint id).
    pub sprint: Option<u16>,
    /// The Release filter (a Release id).
    pub release: Option<u16>,
    /// The assignee filter: a user id or no assignee (FR-KBN-032).
    pub assignee: Option<AssigneeInput>,
}

impl BoardFilters {
    /// The column page URL `/projects/{p}/boards/{id}/columns/{column_id}/cards` with these
    /// filters, for the pager of a column (web-api.md Board column pages).
    #[must_use]
    pub const fn cards_url<'a>(
        self,
        project: &'a ProjectName,
        board: &u16,
        column: &u16,
    ) -> ColumnCardsUrl<'a> {
        ColumnCardsUrl {
            project,
            board: *board,
            column: *column,
            filters: self,
        }
    }
}

/// `/projects/{p}/boards/{id}/columns/{column_id}/cards?sprint=…&release=…&assignee=…`, written
/// with only the set filters.
#[derive(Debug, Clone, Copy)]
pub struct ColumnCardsUrl<'a> {
    project: &'a ProjectName,
    board: u16,
    column: u16,
    filters: BoardFilters,
}

impl fmt::Display for ColumnCardsUrl<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "/projects/{}/boards/{}/columns/{}/cards",
            self.project.as_str(),
            self.board,
            self.column
        )?;
        let mut separator = '?';
        if let Some(sprint) = self.filters.sprint {
            write!(f, "{separator}sprint={sprint}")?;
            separator = '&';
        }
        if let Some(release) = self.filters.release {
            write!(f, "{separator}release={release}")?;
            separator = '&';
        }
        if let Some(assignee) = self.filters.assignee {
            write!(
                f,
                "{separator}assignee={}",
                super::assignee::Param(assignee)
            )?;
        }
        Ok(())
    }
}

/// `boards.html`: the boards of `/projects/{p}/boards`, paged with "Load more"; "New board"
/// loading `…/boards/new` when `can_manage_settings` (FR-KBN-001, FR-KBN-016; web-api.md W3).
#[derive(Debug, Template)]
#[template(path = "boards.html")]
pub struct BoardsPage<'a> {
    /// The session caller (layout).
    pub caller: &'a PageCaller,
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The first page of the project's boards.
    pub page: &'a ResultPage<BoardSummary, BoardId>,
}

/// `fragments/board_items.html`: the items of a following page of boards, with the pager item
/// (web-api.md W7 Pages); `boards.html` includes it for the first page.
#[derive(Debug, Template)]
#[template(path = "fragments/board_items.html")]
pub struct BoardItems<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// A page of boards.
    pub page: &'a ResultPage<BoardSummary, BoardId>,
}

/// `board.html`: the board of `/projects/{p}/boards/{id}`: the Sprint and Release filters
/// (FR-KBN-018), one `<section>` per column in board order (FR-KBN-002), each with its first
/// card page; "Configure" loading `…/boards/{id}/edit` when `can_manage_settings`.
#[derive(Debug, Template)]
#[template(path = "board.html")]
pub struct BoardPage<'a> {
    /// The session caller (layout).
    pub caller: &'a PageCaller,
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The board read.
    pub board: &'a BoardView,
    /// Every Sprint and Release of the project: the options of the filters.
    pub options: &'a FilterOptions,
    /// The active filters.
    pub filters: BoardFilters,
}

/// `fragments/card.html`: one card (id, kind, title, every tag) with `data-wiid`
/// (FR-KBN-004…006, FR-KBN-019).
#[derive(Debug, Template)]
#[template(path = "fragments/card.html")]
pub struct CardFragment<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The card.
    pub card: &'a BoardCardView,
}

/// `fragments/column_cards.html`: the cards of a following column page, the response to
/// `GET …/columns/{column_id}/cards`, with the pager item carrying `after=<wiid>` and the
/// filters (FR-KBN-015; web-api.md Board column pages). A `BOARD_CURSOR_STALE` refusal is the
/// error fragment of `layout.rs`, rendered by the handler.
#[derive(Debug, Template)]
#[template(path = "fragments/column_cards.html")]
pub struct ColumnCards<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The board.
    pub board_id: u16,
    /// The column.
    pub column_id: u16,
    /// A page of the column's cards.
    pub page: &'a ResultPage<BoardCardView, WorkItemId>,
    /// The active filters.
    pub filters: BoardFilters,
}

/// `fragments/board_new.html`: the create form of `/projects/{p}/boards/new`: the name and the
/// ordered tag columns, sent as the repeated field `tag` in column order (`planner.js` adds,
/// moves and removes them), posted to `/projects/{p}/boards`, whose success is a 200 with
/// `HX-Redirect` to the new board ([`redirect`](crate::website::render::redirect)). Offered only
/// when `can_manage_settings` (FR-KBN-003, FR-KBN-016, FR-KBN-022, FR-KBN-023; W7).
#[derive(Debug, Template)]
#[template(path = "fragments/board_new.html")]
pub struct BoardNew<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// Every tag of the project, unpaged: the choices of a new tag column
    /// (business-outputs.md `TagOptions`; FR-KBN-003).
    pub tags: &'a TagOptions,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

/// `fragments/board_config.html`: the configuration form of `/projects/{p}/boards/{id}/edit`
/// and the response to `PATCH /projects/{p}/boards/{id}`: the name and the tag columns in
/// order, sent as the repeated field `tag` (`planner.js` adds, moves and removes them), between
/// the fixed `open` and `closed` (FR-KBN-002); delete with a confirmation, whose success is a
/// 200 with `HX-Redirect: /projects/{p}/boards`
/// ([`redirect`](crate::website::render::redirect)). Offered only when `can_manage_settings`
/// (FR-KBN-003, FR-KBN-016, FR-KBN-020, FR-KBN-022…024; W7).
#[derive(Debug, Template)]
#[template(path = "fragments/board_config.html")]
pub struct BoardConfig<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The board with its columns.
    pub board: &'a BoardSummary,
    /// Every tag of the project, unpaged: they name the tag columns and are the choices of a
    /// new one (business-outputs.md `TagOptions`; FR-KBN-003, FR-KBN-023).
    pub tags: &'a TagOptions,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

crate::render_size!(
    BoardsPage<'_>,
    BoardItems<'_>,
    BoardPage<'_>,
    CardFragment<'_>,
    ColumnCards<'_>,
    BoardNew<'_>,
    BoardConfig<'_>,
);
