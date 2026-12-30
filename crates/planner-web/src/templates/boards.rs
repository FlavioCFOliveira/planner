//! The board list and its item fragments, the Kanban board page (GitLab-style: board switcher,
//! filter bar, columns with counts and WIP limits, rich cards), its fragments (column pages,
//! column header, switcher items, card body), and the board, column create, configuration
//! and Work Item create forms (FR-KBN-001…064, UC-KBN-001…005; architecture.md, Board page;
//! web-api.md Board column pages, W7; board-dom-contract.md).
//!
//! The structs borrow the business outputs as the services return them (LA28). Every address
//! built from the filter is its canonical form ([`crate::filter`], FR-VIEW-048). The card lists
//! carry the move and order URLs in the `data-*` attributes `planner.js` reads, rendered only
//! when the caller may move cards (`can_move`, LA29), so `SortableJS` is enabled only then.
//! The controls that configure the board (configure, create a list or a board) follow
//! `ProjectContext::can_manage_settings` (FR-KBN-016, FR-KBN-048), and those of one column (drag, WIP
//! limit, removal) its `BoardColumnView::can_configure` (FR-KBN-036, FR-KBN-047, FR-KBN-049).

use std::fmt;

use askama::Template;
use planner_business_contracts::dto::{
    AppliedFilter, BoardCardView, BoardColumnSummary, BoardColumnView, BoardListView, BoardSummary,
    BoardSwitcher, BoardTagOptions, BoardView, CardColumnView, CardPlacesView, EmptyPlanningList,
    FilterView, ProjectContext, ResultPage,
};
use planner_domain::entities::Tag;
use planner_domain::enums::WorkItemKind;
use planner_domain::ids::TagId;
use planner_domain::values::ProjectName;

use super::filter_bar::{BarPath, FieldBar, FieldListUrl, FilterBar};
use super::filters;
use super::layout::PageCaller;
use super::pagination::{ListAt, PageBlock};
use super::urls::project_url;
use crate::filter;
use crate::filter::{ALL_BOARDS, ListQuery, QueryText};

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

/// The tag that defines the column a card is rendered in, which the card does not show
/// (FR-KBN-040). The default, no tag, hides none: the cards of `open` and `closed`, and the
/// markup `planner.js` completes for the column it lands in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ColumnTag(Option<TagId>);

impl ColumnTag {
    /// The tag of `column`.
    #[must_use]
    pub const fn of(column: &BoardColumnView) -> Self {
        Self(column.kind.tag_id())
    }

    /// The tag of `column`, of the answer to a card move.
    #[must_use]
    pub const fn of_place(column: &CardColumnView) -> Self {
        Self(column.kind.tag_id())
    }

    /// True when `tag` defines the column.
    #[must_use]
    pub fn is(self, tag: &Tag) -> bool {
        self.0 == Some(tag.id)
    }

    /// True when a card with `tags` shows no tag in the column.
    #[must_use]
    pub fn hides_all(self, tags: &[Tag]) -> bool {
        tags.iter().all(|tag| self.is(tag))
    }
}

/// A text shown with its first character in upper case and the rest as given. A first character
/// without a single upper-case character (a digit, `ß`) stays as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capitalised<'a>(&'a str);

/// `text` with its first character in upper case.
#[must_use]
pub const fn capitalised(text: &str) -> Capitalised<'_> {
    Capitalised(text)
}

impl fmt::Display for Capitalised<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut rest = self.0.chars();
        let Some(first) = rest.next() else {
            return Ok(());
        };
        let mut upper = first.to_uppercase();
        let capital = match (upper.next(), upper.next()) {
            (Some(capital), None) => capital,
            _ => first,
        };
        write!(f, "{capital}{}", rest.as_str())
    }
}

/// The title of `column` (FR-KBN-065): the `value` of its tag, else the tag's `name`, else
/// `open` or `closed`, capitalised.
#[must_use]
pub fn column_title(column: &BoardColumnView) -> Capitalised<'_> {
    Capitalised(column.tag.as_ref().map_or(column.kind.as_str(), |tag| {
        tag.value
            .as_ref()
            .map_or(tag.name.as_str(), |value| value.as_str())
    }))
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

/// True when `board` has a tag column, whose tags its row in the list shows (FR-KBN-087).
#[must_use]
pub fn has_tag_column(board: &BoardSummary) -> bool {
    board.columns.iter().any(|column| column.tag.is_some())
}

/// The canonical query of the filter applied to the list of boards, with the pair that keeps an address
/// of the list from opening the remembered board (FR-KBN-061, FR-KBN-086).
#[must_use]
pub fn board_query(list: &BoardListView) -> ListQuery<'_> {
    ListQuery {
        always: Some(ALL_BOARDS),
        ..ListQuery::text(list.search.as_deref())
    }
}

/// `boards.html`: the boards of `/projects/{p}/boards`, as the Sprint list
/// ([`super::planning::SprintsPage`]), with a free text alone as filter; "New board" loads the dialog
/// of `…/boards/new` when `can_manage_settings` (FR-KBN-001, FR-KBN-016, FR-KBN-085…089).
#[derive(Debug, Template)]
#[template(path = "boards.html")]
pub struct BoardsPage<'a> {
    /// The session caller (layout).
    pub caller: &'a PageCaller,
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The page of the project's boards and the filter as applied.
    pub list: &'a BoardListView,
    /// The page shown, its order and its size.
    pub at: ListAt,
}

impl BoardsPage<'_> {
    /// The filter bar, a free text alone, whose links keep the order, the page size and `all=1`
    /// (FR-KBN-086).
    #[must_use]
    pub fn bar(&self) -> FieldBar<'_> {
        FieldBar::search_only(
            project_url(&self.project.name, "/boards"),
            "Search boards",
            board_query(self.list),
            self.at,
        )
    }

    /// The list in the other order (FR-KBN-086).
    #[must_use]
    pub fn other_order(&self) -> FieldListUrl<'_> {
        self.bar().other_order()
    }

    /// Why the page has no row, as the business layer says; `None` when it has rows (FR-KBN-089).
    #[must_use]
    pub const fn empty(&self) -> Option<EmptyPlanningList> {
        self.list.empty
    }

    /// The pagination block of the list, whose links keep the filter and the order (FR-PLT-027).
    #[must_use]
    pub fn block(&self) -> PageBlock<FieldListUrl<'_>> {
        self.bar().block(&self.list.page)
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
/// /projects/{p}/boards/switcher` (`q`, `current`, the filter), which every search asks
/// (FR-KBN-054).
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
    /// The tag of that column, hidden on the card (FR-KBN-040).
    pub column_tag: ColumnTag,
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
    /// The tag of that column, hidden on the card (FR-KBN-040); none for an out-of-band body,
    /// in which `planner.js` hides the tag of each column it is swapped into.
    pub column_tag: ColumnTag,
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
    /// The tag of the column, hidden on its cards (FR-KBN-040); none in the response to a
    /// column load, in which `planner.js` hides it before the swap.
    pub column_tag: ColumnTag,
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

/// `fragments/card_places.html`: the answer to a card move from the board page: per column of the
/// board, its count as the header shows it, the end marker of its list, and the card when the
/// column shows it, with the card right before it. `planner.js` puts each at its place on the
/// board and works nothing out (FR-KBN-004…006, FR-KBN-019, FR-KBN-035, FR-KBN-037, FR-KBN-040,
/// BR-KBN-003).
#[derive(Debug, Template)]
#[template(path = "fragments/card_places.html")]
pub struct CardPlaces<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The board.
    pub board_id: u16,
    /// Where the cards of the Work Item moved are.
    pub places: &'a CardPlacesView,
}

/// `fragments/column_order.html`: the answer to the drag of a column: the columns of the board, in
/// order, which `planner.js` gives the page (FR-KBN-047, FR-KBN-070, LA36).
#[derive(Debug, Template)]
#[template(path = "fragments/column_order.html")]
pub struct ColumnOrder<'a> {
    /// Every column of the board, in board order.
    pub columns: &'a [BoardColumnSummary],
}

/// `fragments/column_header.html`: the header of a column: collapse button, title, count
/// (`n` or `n/limit`, red and stated in text when the WIP limit is exceeded), "+", which opens
/// the dialog of [`ColumnItemNew`], and for the owner the list actions (FR-KBN-035…037,
/// FR-KBN-042, FR-KBN-045, FR-KBN-049). Included by `board.html`; the response to `PATCH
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

/// `fragments/column_new.html`: the `Create list` dialog of `GET …/boards/{id}/columns/new`: a
/// picker of the project's tags that define no column of the board, posted to
/// `…/boards/{id}/columns` (FR-KBN-048, FR-KBN-066, FR-KBN-070, FR-KBN-072; web-api.md WEBSITE
/// routes).
#[derive(Debug, Template)]
#[template(path = "fragments/column_new.html")]
pub struct ColumnNew<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The board with its columns.
    pub board: &'a BoardSummary,
    /// Every tag of the project, and which of them the board may still take.
    pub tags: &'a BoardTagOptions,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

/// `fragments/column_item_new.html`: the dialog of `GET …/boards/{id}/columns/{column_id}/new`,
/// which creates a Work Item from a column with the mandatory fields only (`kind`, `title`,
/// `desc`), posted to `/projects/{p}/workitems` with `context=board` and, in a tag column, the
/// column's tag, shown in its title (FR-KBN-042, FR-KBN-066, FR-KBN-067, FR-KBN-072, FR-WI-005,
/// FR-WI-039).
#[derive(Debug, Template)]
#[template(path = "fragments/column_item_new.html")]
pub struct ColumnItemNew<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The column, `open` or a tag column.
    pub column: &'a BoardColumnSummary,
    /// The kinds that may be created there.
    pub kinds: &'a [WorkItemKind],
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

/// `fragments/board_new.html`: the dialog with the create form of `/projects/{p}/boards/new`: the name and the
/// ordered tag columns, sent as the repeated field `tag` in column order (`planner.js` adds,
/// reorders and removes them), posted to `/projects/{p}/boards`, whose success is a 200 with
/// `HX-Redirect` to the new board ([`redirect`](crate::website::render::redirect)). Offered only
/// when `can_manage_settings` (FR-KBN-003, FR-KBN-016, FR-KBN-022, FR-KBN-023,
/// FR-KBN-066; W7).
#[derive(Debug, Template)]
#[template(path = "fragments/board_new.html")]
pub struct BoardNew<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// Every tag of the project, each of them offered (FR-KBN-003).
    pub tags: &'a BoardTagOptions,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

/// `fragments/board_config.html`: the configuration dialog of `/projects/{p}/boards/{id}/edit`:
/// the name and the tag columns in order, sent as the repeated field `tag` (`planner.js` adds,
/// reorders and removes them), between the fixed `open` and `closed` (FR-KBN-002), the marker
/// `columns` stating that the form lists them, and the board the form was opened with in `base`, `base_name` and `base_tag` (FR-KBN-068); a second step
/// confirms the deletion, whose success is a 200 with `HX-Redirect: /projects/{p}/boards?all=1`
/// ([`redirect`](crate::website::render::redirect); FR-KBN-069). Offered only when
/// `can_manage_settings` (FR-KBN-003, FR-KBN-016, FR-KBN-020, FR-KBN-022…024, FR-KBN-066,
/// FR-KBN-067; W7).
#[derive(Debug, Template)]
#[template(path = "fragments/board_config.html")]
pub struct BoardConfig<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The board with its columns.
    pub board: &'a BoardSummary,
    /// Every tag of the project, and which of them the board may still take (FR-KBN-003,
    /// FR-KBN-066).
    pub tags: &'a BoardTagOptions,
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
    CardPlaces<'_>,
    ColumnOrder<'_>,
    ColumnHeader<'_>,
    ColumnNew<'_>,
    ColumnItemNew<'_>,
    BoardNew<'_>,
    BoardConfig<'_>,
);

#[cfg(test)]
mod tests {
    use super::Capitalised;

    /// FR-KBN-065: only the first character changes, and only when it has a capital form.
    #[test]
    fn capitalised_changes_the_first_character_only() {
        for (text, want) in [
            ("doing", "Doing"),
            ("in-review_QA", "In-review_QA"),
            ("x", "X"),
            ("équipe", "Équipe"),
            ("Done", "Done"),
            ("1-critical", "1-critical"),
            ("_later", "_later"),
            ("ßa", "ßa"),
            ("", ""),
        ] {
            assert_eq!(Capitalised(text).to_string(), want);
        }
    }
}
