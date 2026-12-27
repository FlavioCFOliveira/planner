//! The board list and its item fragments, the Kanban board page (GitLab-style: board switcher,
//! filter bar, columns with counts and WIP limits, rich cards), its fragments (column pages,
//! column header, switcher items, card body), and the board, column create and configuration
//! forms (FR-KBN-001…064, UC-KBN-001…005; architecture.md, Board page; web-api.md Board column
//! pages, W7; board-dom-contract.md).
//!
//! The structs borrow the business outputs as the services return them (LA28). Every address
//! built from the filter is its canonical form ([`crate::filter`], FR-VIEW-048). The card lists
//! carry the move and order URLs in the `data-*` attributes `planner.js` reads, rendered only
//! when the caller may move cards (`can_write`, LA29), so `SortableJS` is enabled only then.
//! Board configuration controls (configure, create and remove lists, WIP limits, column drag)
//! follow `ProjectContext::can_manage_settings` (FR-KBN-016, FR-KBN-047…049).

use std::fmt;

use askama::Template;
use planner_business_contracts::dto::{
    AppliedFilter, BoardCardView, BoardColumnView, BoardSummary, BoardSwitcher, BoardView,
    FilterView, ProjectContext, ResultPage, TagOptions,
};
use planner_domain::entities::Tag;
use planner_domain::enums::WorkItemKind;
use planner_domain::values::ProjectName;

use super::filter_bar::{BarPath, FilterBar};
use super::filters;
use super::layout::PageCaller;
use super::pagination::{ListAddress, ListAt, PageBlock};
use super::urls::{ProjectUrl, project_url};
use crate::filter;
use crate::filter::QueryText;

/// The icon of a Work Item kind on a card (architecture.md, Board page, kind icons).
#[must_use]
pub const fn kind_icon(kind: WorkItemKind) -> &'static str {
    match kind {
        WorkItemKind::Epic => "crown",
        WorkItemKind::Feature => "bulb",
        WorkItemKind::UserStory => "book",
        WorkItemKind::Task => "checkbox",
        WorkItemKind::Defect => "bug",
        WorkItemKind::Refactoring => "tool",
        WorkItemKind::Spike => "flask",
        WorkItemKind::Issue => "alert-octagon",
    }
}

/// The canonical address of a board under `filter` with the tag `tag` added (FR-KBN-041): the
/// link of a tag pill on a card.
#[must_use]
pub const fn tag_link<'a>(
    project: &'a ProjectName,
    board: &u16,
    filter: &'a AppliedFilter,
    tag: &'a Tag,
) -> filter::Address<'a, BarPath<'a>> {
    filter::Address {
        path: BarPath {
            project,
            board: Some(*board),
        },
        query: filter::canonical_with_tag(filter, tag),
    }
}

/// The ids of the tag columns of `columns` other than the tag `exclude`, in board order: the
/// hidden `tag` fields of the `Remove list` form (FR-KBN-049; board-dom-contract.md §5).
pub fn other_tags(columns: &[BoardColumnView], exclude: u16) -> impl Iterator<Item = u16> + '_ {
    columns
        .iter()
        .filter_map(|c| c.kind.tag_id().map(planner_domain::ids::TagId::get))
        .filter(move |t| *t != exclude)
}

/// `/projects/{p}/boards/{id}/columns/{column_id}/cards?<canonical filter>`: the URL of a
/// column's following pages (web-api.md Board column pages); `offset` is added by the pager.
#[derive(Debug, Clone, Copy)]
pub struct ColumnCardsUrl<'a, Q> {
    project: &'a ProjectName,
    board: u16,
    column: u16,
    query: Q,
}

impl<Q: QueryText> fmt::Display for ColumnCardsUrl<'_, Q> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "/projects/{}/boards/{}/columns/{}/cards",
            self.project.as_str(),
            self.board,
            self.column
        )?;
        if !self.query.is_empty() {
            write!(f, "?{}", self.query)?;
        }
        Ok(())
    }
}

/// The column page URL of `column` of `board`, under the canonical filter query `query`.
#[must_use]
pub const fn cards_url<'a, Q: QueryText>(
    project: &'a ProjectName,
    board: &u16,
    column: &u16,
    query: &Q,
) -> ColumnCardsUrl<'a, Q> {
    ColumnCardsUrl {
        project,
        board: *board,
        column: *column,
        query: *query,
    }
}

/// The offset of the cards that follow `page` in its column, `None` on the last page (FR-KBN-050,
/// FR-PLT-033; web-api.md Board column pages).
#[must_use]
pub fn next_offset(page: &ResultPage<BoardCardView>) -> Option<u64> {
    let shown = u64::try_from(page.items.len()).ok()?;
    let next = page.offset.checked_add(shown)?;
    (shown > 0 && next < u64::from(page.total)).then_some(next)
}

/// `boards.html`: the boards of `/projects/{p}/boards`, with the pagination block; "New board"
/// loading `…/boards/new` when `can_manage_settings` (FR-KBN-001, FR-KBN-016; web-api.md W3).
#[derive(Debug, Template)]
#[template(path = "boards.html")]
pub struct BoardsPage<'a> {
    /// The session caller (layout).
    pub caller: &'a PageCaller,
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The page shown of the project's boards.
    pub page: &'a ResultPage<BoardSummary>,
    /// The page shown and its order.
    pub at: ListAt,
}

impl BoardsPage<'_> {
    /// The pagination block of the list (FR-PLT-027). Every link carries `all=1`: an empty query
    /// opens the remembered board (FR-KBN-061).
    #[must_use]
    pub const fn block(&self) -> PageBlock<ListAddress<ProjectUrl<'_>, &'static str>> {
        PageBlock::list(
            project_url(&self.project.name, "/boards"),
            "all=1",
            self.at,
            self.page.total,
        )
    }
}

/// `board.html`: the board of `/projects/{p}/boards/{id}`, the whole window wide: the top bar
/// (board switcher, filter bar, `Configure`, `Create list`, focus mode), then one `<section>`
/// per column in board order (FR-KBN-002), each with its header and its first card page
/// (FR-KBN-034…058; architecture.md, Board page).
#[derive(Debug, Template)]
#[template(path = "board.html")]
pub struct BoardPage<'a> {
    /// The session caller (layout).
    pub caller: &'a PageCaller,
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The board read, with its applied filter and switcher.
    pub board: &'a BoardView,
}

impl BoardPage<'_> {
    /// The canonical filter query of the page (FR-VIEW-048).
    #[must_use]
    pub const fn query(&self) -> filter::Canonical<'_> {
        filter::canonical(&self.board.filter)
    }

    /// The filter bar of the board.
    #[must_use]
    pub const fn bar(&self) -> FilterBar<'_> {
        FilterBar::new(
            &self.project.name,
            Some(self.board.id.get()),
            FilterView::Board,
            &self.board.filter,
        )
    }
}

/// `fragments/board_switcher.html`: the items of the board switcher, `Recent` (when given) then
/// `All boards`, the current board marked, each linking with the canonical filter `query`
/// (FR-KBN-053…058). Included by `board.html`; the response to `GET
/// /projects/{p}/boards/switcher` (`q`, `current`, the filter) when the project has more than
/// 200 boards (FR-KBN-054).
#[derive(Debug, Template)]
#[template(path = "fragments/board_switcher.html")]
pub struct BoardSwitcherItems<'a> {
    /// The project's name.
    pub project_name: &'a ProjectName,
    /// The switcher.
    pub switcher: &'a BoardSwitcher,
    /// The board shown, marked current.
    pub current: Option<u16>,
    /// The canonical filter query the links keep (FR-KBN-055).
    pub query: &'a str,
}

/// `fragments/card.html`: one card, `li[data-wiid]` holding the card body and, when the caller
/// may move cards, the `Move to start` / `Move to end` menu (FR-KBN-040…044).
#[derive(Debug, Template)]
#[template(path = "fragments/card.html")]
pub struct CardFragment<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The board.
    pub board_id: u16,
    /// The column of the card.
    pub column_id: u16,
    /// The card.
    pub card: &'a BoardCardView,
    /// The applied filter, for the tag links (FR-KBN-041).
    pub filter: &'a AppliedFilter,
    /// The caller may move and reorder cards (`BoardView::can_move`): the `Move to start` /
    /// `Move to end` menu (FR-KBN-043, LA29).
    pub can_move: bool,
}

/// `fragments/card_body.html`: the body of a card (`.planner-card-body[data-wiid]`): title,
/// tags, kind, `#id`, Sprint, Release, `planend`, blockers, children progress and assignee
/// (FR-KBN-040). With `oob`, the out-of-band swap appended to a drawer write, which replaces
/// the body of every card of the Work Item (FR-KBN-044; web-api.md Write responses).
#[derive(Debug, Template)]
#[template(path = "fragments/card_body.html")]
pub struct CardBody<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The board.
    pub board_id: u16,
    /// The column of the card; `None` for an out-of-band body, which serves every column.
    pub body_column: Option<u16>,
    /// The card.
    pub card: &'a BoardCardView,
    /// The applied filter, for the tag links (FR-KBN-041).
    pub filter: &'a AppliedFilter,
    /// Rendered with `hx-swap-oob`.
    pub oob: bool,
}

/// `fragments/column_cards.html`: the cards of a column page with its pager item, which loads
/// the next page when revealed and keeps its button (FR-KBN-015, FR-KBN-050), or "Showing all
/// Work Items" on the last page. Included by `board.html` for the first page; the response to
/// `GET …/columns/{column_id}/cards` for the following ones (web-api.md Board column pages).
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
    pub page: &'a ResultPage<BoardCardView>,
    /// The applied filter (canonical pager URL, tag links).
    pub filter: &'a AppliedFilter,
    /// A following page (always ends with the end marker when it is the last).
    pub following: bool,
    /// The caller may move and reorder cards (`BoardView::can_move`): each card's `Move to
    /// start` / `Move to end` menu (FR-KBN-043, LA29).
    pub can_move: bool,
}

/// `fragments/column_header.html`: the header of a column: collapse button, title, count
/// (`n` or `n/limit`, red and stated in text when the WIP limit is exceeded), "+" create from
/// the column, and for the owner the list actions (FR-KBN-035…037, FR-KBN-042, FR-KBN-045,
/// FR-KBN-049). Included by `board.html`; the response to `PATCH
/// …/columns/{column_id}` (W22).
#[derive(Debug, Template)]
#[template(path = "fragments/column_header.html")]
pub struct ColumnHeader<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The board.
    pub board_id: u16,
    /// The column.
    pub column: &'a BoardColumnView,
}

/// `fragments/column_new.html`: the `Create list` form of `GET …/boards/{id}/columns/new`: the
/// board's tag ids as hidden `tag` fields, then a select of the project's tags that define no
/// column of the board, and `context=board` (FR-KBN-048; web-api.md WEBSITE routes).
#[derive(Debug, Template)]
#[template(path = "fragments/column_new.html")]
pub struct ColumnNew<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The board with its columns.
    pub board: &'a BoardSummary,
    /// Every tag of the project.
    pub tags: &'a TagOptions,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

impl ColumnNew<'_> {
    /// True when the tag `tag` defines a column of the board.
    #[must_use]
    pub fn on_board(&self, tag: &Tag) -> bool {
        self.board
            .columns
            .iter()
            .any(|c| c.kind.tag_id() == Some(tag.id))
    }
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
/// 200 with `HX-Redirect: /projects/{p}/boards?all=1`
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
    BoardPage<'_>,
    BoardSwitcherItems<'_>,
    CardFragment<'_>,
    CardBody<'_>,
    ColumnCards<'_>,
    ColumnHeader<'_>,
    ColumnNew<'_>,
    BoardNew<'_>,
    BoardConfig<'_>,
);
