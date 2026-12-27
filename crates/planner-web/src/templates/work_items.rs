//! The Work Item list and its row fragments, the Work Item page, the create dialog, and the
//! sections of the drawer and of the page (FR-VIEW-001, FR-VIEW-002, FR-VIEW-006,
//! FR-VIEW-065…088, FR-WI-002…025, FR-CLS-007, FR-CLS-008, FR-TAG-005, FR-TAG-006; web-api.md
//! W3, W7).
//!
//! The structs borrow the business outputs as the services return them (LA28). A row of the list
//! is `fragments/wi_row_body.html`, rendered in the page and out of band after a write from the
//! drawer; the children and the blocking links of the item page use it too. Close and reopen
//! render
//! from `WorkItemDetail::can_close` / `can_reopen`; the other controls from
//! `ProjectContext::can_write` (LA29).

use std::fmt;

use askama::Template;
use planner_business_contracts::dto::{
    AppliedFilter, AssigneeOptions, BulkEditOptions, BulkEditResult, FilterField, FilterOptions,
    FilterValue, FilterView, ProjectContext, ResultPage, TagOptions, TaskProgress, UserRef,
    WorkItemPageView, WorkItemPanelView, WorkItemRowView, WorkItemRowsView, WorkItemState,
};
use planner_business_contracts::error::{BusinessError, ErrorExtension};
use planner_domain::entities::Tag;
use planner_domain::enums::WorkItemKind;
use planner_domain::ids::{TagId, WorkItemId};
use planner_domain::values::ProjectName;

use super::activity::{ACTIVITY, ACTIVITY_ORDER, ACTIVITY_PAGE, Activity, ActivityAt, show_param};
use super::filter_bar::FilterBar;
use super::filters;
use super::layout::PageCaller;
use super::messages::{SAME_NAME, error_message};
use super::pagination::{ListAddress, ListAt, ListOrder, PageAddress, PageBlock, Separator};
use super::urls::{ProjectUrl, project_url};
use crate::error::status_of;
use crate::filter::{Canonical, canonical, canonical_with_state, canonical_with_tag};

/// The eight Work Item kinds with their definitions (BR-WI-001…008, work-items.md Type
/// definitions): the options and the static help of the create form (FR-WI-001).
pub const WORK_ITEM_KINDS: [(WorkItemKind, &str); 8] = [
    (
        WorkItemKind::Epic,
        "A large business initiative that cannot be delivered within a single iteration (Sprint). It is too big to be estimated accurately and must be broken down into smaller parts. Epics and Features are strategic planning types: they group large volumes of work and align development with business goals.",
    ),
    (
        WorkItemKind::Feature,
        "A software component that delivers clear value to the end user and usually fits within a single release cycle (Release).",
    ),
    (
        WorkItemKind::UserStory,
        "A user need from that user's point of view: who needs it, what they need, and why. It is the basic unit of value in agile development.",
    ),
    (
        WorkItemKind::Task,
        "The technical breakdown of a User Story, Defect, Refactoring or Spike. It represents the actual work that developers, testers or designers need to do.",
    ),
    (
        WorkItemKind::Defect,
        "An error or bug: a problem or failure in the software that causes it to behave differently from what is expected. It requires either immediate or planned correction.",
    ),
    (
        WorkItemKind::Refactoring,
        "Technical debt: internal work to improve code quality, performance or architecture without changing the behaviour visible to the user. It prevents the system from becoming slow or hard to maintain.",
    ),
    (
        WorkItemKind::Spike,
        "An investigation: research or the creation of a prototype, used when the team does not know how to implement something and must investigate before it can estimate the real work.",
    ),
    (
        WorkItemKind::Issue,
        "A Work Item that blocks the progress of the team's work.",
    ),
];

/// True when a new Work Item of the kind `kind` may have a parent of the kind `parent`, or none
/// (BR-WI-014): the kinds the create form offers.
#[must_use]
pub fn admits(parent: &Option<WorkItemKind>, kind: &WorkItemKind) -> bool {
    parent.is_none_or(|parent| kind.may_have_parent_of(parent))
}

/// True when a Work Item of the kind `kind` may have a parent of the kind `parent` (BR-WI-014): the
/// parents that the bulk edit offers.
#[must_use]
pub const fn admits_parent(kind: &WorkItemKind, parent: &WorkItemKind) -> bool {
    kind.may_have_parent_of(*parent)
}

/// True when a Work Item of the kind `kind` may have children (BR-WI-014).
#[must_use]
pub fn has_children(kind: WorkItemKind) -> bool {
    WORK_ITEM_KINDS
        .iter()
        .any(|(child, _)| child.may_have_parent_of(kind))
}

/// The address of a page of the Work Item list: the canonical filter, then the order.
pub type WorkItemListUrl<'a> = ListAddress<ProjectUrl<'a>, Canonical<'a>>;

/// One link of the state selector of the Work Item list (FR-VIEW-052).
#[derive(Debug, Clone, Copy)]
pub struct StateLink<'a> {
    /// `Open`, `Closed` or `All`.
    pub label: &'static str,
    /// The Work Items it shows under the other tokens of the filter.
    pub count: u64,
    /// The list shown is this one.
    pub current: bool,
    /// The list with the `state` token replaced, at its first page.
    pub href: WorkItemListUrl<'a>,
}

/// Why the Work Item list shows no row, which its empty state says (FR-VIEW-062).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmptyList {
    /// The project has no Work Item.
    Project,
    /// Every Work Item is closed and the filter asks for the open ones only.
    Open,
    /// No Work Item satisfies the filter.
    Filter,
}

/// The state that the `state` token of `filter` asks for; `None` without one.
fn filter_state(filter: &AppliedFilter) -> Option<WorkItemState> {
    filter
        .tokens
        .iter()
        .filter(|token| token.field == FilterField::State)
        .flat_map(|token| &token.values)
        .find_map(|value| match value {
            FilterValue::State(state) => Some(*state),
            _ => None,
        })
}

/// The address of the Work Item list under `filter` with the tag `tag` added, its order kept:
/// the link of a tag pill of a row (FR-VIEW-057).
#[must_use]
pub const fn row_tag_link<'a>(
    project: &'a ProjectName,
    filter: &'a AppliedFilter,
    order: &Option<ListOrder>,
    tag: &'a Tag,
) -> WorkItemListUrl<'a> {
    ListAddress {
        path: project_url(project, "/workitems"),
        query: canonical_with_tag(filter, tag),
        order: *order,
    }
}

/// `wi_list.html`: the Work Item list of `/projects/{p}/workitems`, the whole window wide: the
/// top bar (state selector, filter bar, order and, when `can_write`, "Bulk edit" and "New Work
/// Item", which loads the dialog of `…/workitems/new`), then one row per Work Item, which opens
/// the drawer, and the panel of the bulk edit, hidden (FR-VIEW-002, FR-VIEW-035…063,
/// FR-VIEW-090…103).
#[derive(Debug, Template)]
#[template(path = "wi_list.html")]
pub struct WorkItemList<'a> {
    /// The session caller (layout).
    pub caller: &'a PageCaller,
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The page of rows, the filter as applied and the counts of the state selector.
    pub rows: &'a WorkItemRowsView,
    /// The page shown and its order.
    pub at: ListAt,
}

impl WorkItemList<'_> {
    /// The pagination block of the list, whose links keep the canonical filter and the order
    /// (FR-PLT-030, FR-VIEW-048).
    #[must_use]
    pub const fn block(&self) -> PageBlock<ListAddress<ProjectUrl<'_>, Canonical<'_>>> {
        PageBlock::list(
            project_url(&self.project.name, "/workitems"),
            canonical(&self.rows.filter),
            self.at,
            self.rows.page.total,
        )
    }

    /// The filter bar of the list, which keeps its order (FR-VIEW-054).
    #[must_use]
    pub const fn bar(&self) -> FilterBar<'_> {
        FilterBar::new(
            &self.project.name,
            None,
            FilterView::List,
            &self.rows.filter,
        )
        .with_order(self.at.order)
    }

    /// The first page of the list under `query` in the order `order`.
    const fn url<'a>(
        &'a self,
        query: Canonical<'a>,
        order: Option<ListOrder>,
    ) -> WorkItemListUrl<'a> {
        ListAddress {
            path: project_url(&self.project.name, "/workitems"),
            query,
            order,
        }
    }

    /// The state selector: `Open`, `Closed` and `All`, which counts both (FR-VIEW-052).
    #[must_use]
    pub fn states(&self) -> [StateLink<'_>; 3] {
        let shown = filter_state(&self.rows.filter);
        let (open, closed) = (u64::from(self.rows.open), u64::from(self.rows.closed));
        [
            ("Open", open, Some(WorkItemState::Open)),
            ("Closed", closed, Some(WorkItemState::Closed)),
            ("All", open + closed, None),
        ]
        .map(|(label, count, state)| StateLink {
            label,
            count,
            current: shown == state,
            href: self.url(
                canonical_with_state(&self.rows.filter, state),
                self.at.order,
            ),
        })
    }

    /// True when the newest Work Items come first (`order=desc`).
    #[must_use]
    pub const fn newest_first(&self) -> bool {
        matches!(self.at.order, Some(ListOrder::Desc))
    }

    /// The first page of the list in the other order, under the same filter (FR-VIEW-053).
    #[must_use]
    pub const fn other_order(&self) -> WorkItemListUrl<'_> {
        let order = if self.newest_first() {
            ListOrder::Asc
        } else {
            ListOrder::Desc
        };
        self.url(canonical(&self.rows.filter), Some(order))
    }

    /// The list with the `state` token left out: `Show all` of the empty state.
    #[must_use]
    pub const fn all_states(&self) -> WorkItemListUrl<'_> {
        self.url(canonical_with_state(&self.rows.filter, None), self.at.order)
    }

    /// Why the page has no row; `None` when it has rows. A project without Work Items says so
    /// without a filter and under the token `state` `=` `open` alone, which its navigation entry
    /// carries (FR-VIEW-055, FR-VIEW-062).
    #[must_use]
    pub fn empty(&self) -> Option<EmptyList> {
        if !self.rows.page.items.is_empty() {
            return None;
        }
        let filter = &self.rows.filter;
        let open_only = filter.search.is_none()
            && filter.tokens.len() == 1
            && filter_state(filter) == Some(WorkItemState::Open);
        let none = self.rows.open == 0 && self.rows.closed == 0;
        Some(if none && (open_only || filter.is_empty()) {
            EmptyList::Project
        } else if open_only && self.rows.closed > 0 {
            EmptyList::Open
        } else {
            EmptyList::Filter
        })
    }
}

/// Where a row of Work Items is shown, which sets the level of its title and its ids.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RowPlace {
    /// The heading level of the title.
    pub heading: u8,
    /// The start of the id of the title, so that a Work Item in two lists of a page keeps its
    /// ids unique.
    pub ids: &'static str,
}

impl RowPlace {
    /// The Work Item list.
    pub const LIST: Self = Self {
        heading: 2,
        ids: "wi-row",
    };
    /// The children of an item page (FR-VIEW-076).
    pub const CHILD: Self = Self {
        heading: 3,
        ids: "wi-child",
    };
    /// The Issues that block the Work Item of an item page (FR-VIEW-077).
    pub const BLOCKER: Self = Self {
        heading: 3,
        ids: "wi-blocker",
    };
    /// The Work Items that the Issue of an item page blocks (FR-VIEW-077).
    pub const BLOCKED: Self = Self {
        heading: 3,
        ids: "wi-blocked",
    };
}

/// No filter: the tag links of the rows of an item page open the list under that tag alone
/// (FR-VIEW-076).
#[must_use]
pub fn no_filter() -> &'static AppliedFilter {
    static NONE: AppliedFilter = AppliedFilter {
        tokens: Vec::new(),
        search: None,
    };
    &NONE
}

/// No order: the list opens in its own.
pub const NO_ORDER: Option<ListOrder> = None;

/// `fragments/wi_row_body.html`: the body of a row of the Work Item list
/// (`.wi-row-body[data-wiid]`), with the main fields of the Work Item: kind, title, `#id`,
/// Sprint, `planend`, tags, state, open blockers and assignee (FR-VIEW-056). With `oob`, the
/// out-of-band swap appended to a drawer write, which replaces the body of the row (FR-VIEW-060).
#[derive(Debug, Template)]
#[template(path = "fragments/wi_row_body.html")]
pub struct WorkItemRowBody<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The row.
    pub row: &'a WorkItemRowView,
    /// The applied filter of the list, for the tag links.
    pub filter: &'a AppliedFilter,
    /// The order the address of the list carries, which the tag links keep.
    pub order: Option<ListOrder>,
    /// Rendered with `hx-swap-oob`.
    pub oob: bool,
    /// Where the row is.
    pub place: RowPlace,
}

/// `wi_detail.html`: the Work Item page of `/projects/{p}/workitems/{id}`: the header, the
/// notice, the description, the details, the children, the blocking links and the activity
/// (FR-VIEW-065 to FR-VIEW-088, FR-WI-002, FR-WI-015).
#[derive(Debug, Template)]
#[template(path = "wi_detail.html")]
pub struct WorkItemDetailPage<'a> {
    /// The session caller (layout).
    pub caller: &'a PageCaller,
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// Everything of the Work Item but its children and its activity.
    pub page: &'a WorkItemPageView,
    /// The page shown of its children: the list filtered by `parent` (FR-WI-015).
    pub children: &'a ResultPage<WorkItemRowView>,
    /// The page number of `children`.
    pub children_page: u32,
    /// The page shown of its activity.
    pub activity: Activity<'a>,
    /// The choices of the fields saved at once; `None` for a caller who may not write, who gets
    /// text only.
    pub choices: Option<PanelChoices<'a>>,
}

impl WorkItemDetailPage<'_> {
    /// The pagination block of the children, whose links keep the activity shown (FR-PLT-030).
    #[must_use]
    pub const fn children_block(&self) -> PageBlock<ChildrenAddress<'_>> {
        PageBlock {
            label: "Children pagination",
            total: self.children.total,
            page: self.children_page,
            address: ChildrenAddress {
                project: &self.project.name,
                wiid: self.page.panel.detail.item.id,
                activity: self.activity.at,
            },
            swap: None,
        }
    }

    /// The section of the children is shown: the Work Item has some, or may (FR-VIEW-076).
    #[must_use]
    pub fn shows_children(&self) -> bool {
        self.children.total > 0 || has_children(self.page.panel.detail.item.kind())
    }

    /// `New child` is offered: to a writer, on an open Work Item whose kind admits children
    /// (FR-VIEW-076, FR-CLS-002).
    #[must_use]
    pub fn can_add_child(&self) -> bool {
        let item = &self.page.panel.detail.item;
        self.project.can_write && item.closeddt().is_none() && has_children(item.kind())
    }

    /// The part of its children that is closed, in whole percent.
    #[must_use]
    pub fn children_percent(&self) -> u64 {
        let (closed, total) = self.page.panel.children.unwrap_or_default();
        super::overview::percent(&TaskProgress { closed, total })
    }

    /// The sections of the details, on the page.
    #[must_use]
    pub const fn place(&self) -> PanelPlace {
        PanelPlace::of_page(self.page)
    }
}

/// The addresses of the pages of the children of a Work Item: its item page at
/// `children_page`, the activity shown kept, at `#children` (web-api.md List pages).
#[derive(Debug, Clone, Copy)]
pub struct ChildrenAddress<'a> {
    project: &'a ProjectName,
    wiid: WorkItemId,
    activity: ActivityAt,
}

impl PageAddress for ChildrenAddress<'_> {
    fn write(&self, page: u32, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let item = ItemUrl {
            project: self.project.as_str(),
            wiid: self.wiid.get(),
            children_page: page,
            activity: self.activity,
        };
        write!(f, "{item}#children")
    }
}

/// The address of an item page, `/projects/{p}/workitems/{id}`, with the page of the children
/// and the activity shown, each parameter only when it is not the default (FR-PLT-030,
/// FR-VIEW-083; web-api.md List pages).
#[derive(Debug, Clone, Copy)]
pub struct ItemUrl<'a> {
    /// The project's name.
    pub project: &'a str,
    /// The Work Item.
    pub wiid: u32,
    /// The page of the children.
    pub children_page: u32,
    /// The part of the activity shown.
    pub activity: ActivityAt,
}

impl<'a> ItemUrl<'a> {
    /// The item page as it opens, without parameters.
    #[must_use]
    pub const fn new(project: &'a str, wiid: u32) -> Self {
        Self {
            project,
            wiid,
            children_page: 1,
            activity: ActivityAt::FIRST,
        }
    }
}

impl fmt::Display for ItemUrl<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "/projects/{}/workitems/{}", self.project, self.wiid)?;
        let ActivityAt { show, order, page } = self.activity;
        let mut separator = Separator::new();
        if self.children_page > 1 {
            separator.write(f)?;
            write!(f, "{CHILDREN_PAGE}={}", self.children_page)?;
        }
        if let Some(show) = show_param(show) {
            separator.write(f)?;
            write!(f, "{ACTIVITY}={show}")?;
        }
        if order == ListOrder::Asc {
            separator.write(f)?;
            write!(f, "{ACTIVITY_ORDER}={}", order.as_param())?;
        }
        if page > 1 {
            separator.write(f)?;
            write!(f, "{ACTIVITY_PAGE}={page}")?;
        }
        Ok(())
    }
}

/// The parameter of the page of the children on an item page (web-api.md List pages).
pub const CHILDREN_PAGE: &str = "children_page";

/// `fragments/wi_form.html`: the create dialog of `…/workitems/new` (kind, title, desc, parent,
/// `planstart`, `planend`, `starteddt`, Sprint, Release, assignee), loaded into the dialog slot
/// of the list (FR-VIEW-063; rules of FR-KBN-066 and FR-KBN-067) and of the item page of the
/// `parent`, which is filled in and limits the kinds (FR-VIEW-076).
#[derive(Debug, Template)]
#[template(path = "fragments/wi_form.html")]
pub struct WorkItemForm<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The parent of the new Work Item, with its kind; `None` when the form does not come from
    /// an item page.
    pub parent: Option<(WorkItemId, WorkItemKind)>,
    /// Every Sprint and Release of the project: the options of the Sprint and Release
    /// fields (business-outputs.md `FilterOptions`; FR-WI-018, FR-WI-019).
    pub options: &'a FilterOptions,
    /// The assignable members, the options of the assignee select (business-outputs.md
    /// `AssigneeOptions`; FR-WI-038).
    pub assignees: &'a AssigneeOptions,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

impl WorkItemForm<'_> {
    /// The kind of the parent.
    #[must_use]
    pub fn parent_kind(&self) -> Option<WorkItemKind> {
        self.parent.map(|(_, kind)| kind)
    }
}

/// True when the tag `id` is among `tags`, the tags applied to the Work Item: its checkbox in the
/// list of tags is checked (FR-KBN-076).
#[must_use]
pub fn is_applied(tags: &[Tag], id: &TagId) -> bool {
    tags.iter().any(|tag| tag.id == *id)
}

/// `fragments/wi_links.html`: the section `#links` of the item page, the response to `PUT` and
/// `DELETE …/blocks/{blocked_id}` (FR-VIEW-077, FR-WI-009, FR-WI-017, FR-WI-023, FR-WI-040).
#[derive(Debug, Template)]
#[template(path = "fragments/wi_links.html")]
pub struct WorkItemLinks<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The Work Item with the rows at the other end of its links.
    pub page: &'a WorkItemPageView,
}

/// What a new blocking link says of the Work Item shown (FR-VIEW-078).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkRole {
    /// It is blocked by the Issue chosen.
    BlockedBy,
    /// It, an Issue, blocks the Work Item chosen.
    Blocks,
}

impl LinkRole {
    /// The value of the parameter `role`.
    #[must_use]
    pub const fn as_param(self) -> &'static str {
        match self {
            Self::BlockedBy => "blocked_by",
            Self::Blocks => "blocks",
        }
    }

    /// The kind of the dialog that asks before such a link is removed.
    #[must_use]
    pub const fn dialog_kind(self) -> &'static str {
        match self {
            Self::BlockedBy => "link-blocked_by",
            Self::Blocks => "link-blocks",
        }
    }

    /// The role named by the parameter value `text`.
    #[must_use]
    pub fn from_param(text: &str) -> Option<Self> {
        [Self::BlockedBy, Self::Blocks]
            .into_iter()
            .find(|role| role.as_param() == text)
    }
}

/// The address of the blocking link between the Work Item `shown` on its page and `other`, whose
/// answer is the section of `shown` (web-api.md WEBSITE routes, Blocking-link requests).
#[must_use]
pub fn link_url<'a>(
    project: &'a ProjectName,
    role: &LinkRole,
    shown: &u32,
    other: &u32,
) -> LinkUrl<'a> {
    let (id, blocked) = match role {
        LinkRole::BlockedBy => (*other, *shown),
        LinkRole::Blocks => (*shown, *other),
    };
    LinkUrl {
        project,
        id,
        blocked,
        shown: *shown,
    }
}

/// The address of one blocking link (see [`link_url`]).
#[derive(Debug, Clone, Copy)]
pub struct LinkUrl<'a> {
    project: &'a ProjectName,
    /// The Issue that blocks.
    id: u32,
    blocked: u32,
    shown: u32,
}

impl fmt::Display for LinkUrl<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "/projects/{}/workitems/{}/blocks/{}?shown={}&place=page",
            self.project.as_str(),
            self.id,
            self.blocked,
            self.shown
        )
    }
}

/// `fragments/wi_links_form.html`: the form of `…/links/new`, which finds the other Work Item and
/// adds the link (FR-VIEW-078). `planner.js` sends the `PUT` of the result chosen.
#[derive(Debug, Template)]
#[template(path = "fragments/wi_links_form.html")]
pub struct WorkItemLinksForm<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The Work Item shown.
    pub wiid: WorkItemId,
    /// `WorkItemDetail::can_block`: it is an Issue, which can also block (FR-WI-009).
    pub can_block: bool,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

/// `fragments/wi_links_results.html`: the answer of `…/links/search`: the Work Items found, as
/// the choices of the form (FR-VIEW-078).
#[derive(Debug, Template)]
#[template(path = "fragments/wi_links_results.html")]
pub struct WorkItemLinksResults<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The Work Item shown.
    pub wiid: WorkItemId,
    /// What the link says.
    pub role: LinkRole,
    /// The first results.
    pub items: &'a [WorkItemRowView],
    /// More Work Items match.
    pub more: bool,
}

/// Where a section of a Work Item is rendered, with what only the item page shows of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelPlace {
    /// The drawer of a board or of the Work Item list: its writes carry `drawer=1`.
    Drawer,
    /// The item page (FR-VIEW-071 to FR-VIEW-073): its writes carry `place=page`.
    Page {
        /// The assignee has a photo.
        photo: bool,
        /// The planned end has passed and the Work Item is open (FR-KBN-040).
        overdue: bool,
    },
}

impl PanelPlace {
    /// The sections of the item page of `page`.
    #[must_use]
    pub const fn of_page(page: &WorkItemPageView) -> Self {
        Self::Page {
            photo: page.assignee_has_photo,
            overdue: page.overdue,
        }
    }

    /// True on the item page.
    #[must_use]
    pub const fn is_page(&self) -> bool {
        matches!(self, Self::Page { .. })
    }

    /// The photo of the assignee is shown.
    #[must_use]
    pub const fn photo(&self) -> bool {
        matches!(self, Self::Page { photo: true, .. })
    }

    /// The planned end is marked as overdue.
    #[must_use]
    pub const fn overdue(&self) -> bool {
        matches!(self, Self::Page { overdue: true, .. })
    }
}

/// A section of the board drawer that is rendered on its own: `GET …/panel/{section}`, and the
/// `section` of a write from the drawer (FR-KBN-073 to FR-KBN-077; web-api.md WEBSITE routes).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelSection {
    /// Title, state, notice of blocking and description.
    Main,
    /// The assignee.
    Assignee,
    /// The tags.
    Tags,
    /// `planend`.
    PlanEnd,
    /// The Sprint.
    Sprint,
    /// The Release.
    Release,
    /// `planstart`.
    PlanStart,
    /// `starteddt`.
    Started,
    /// The parent.
    Parent,
}

impl PanelSection {
    /// The fields always shown, in the order of FR-KBN-073.
    pub const FIELDS: [Self; 5] = [
        Self::Assignee,
        Self::Tags,
        Self::PlanEnd,
        Self::Sprint,
        Self::Release,
    ];

    /// The fields of "More details" (FR-KBN-075).
    pub const DETAILS: [Self; 3] = [Self::PlanStart, Self::Started, Self::Parent];

    /// The details of the item page, in the order of FR-VIEW-071.
    pub const PAGE: [Self; 8] = [
        Self::Assignee,
        Self::Tags,
        Self::Parent,
        Self::Sprint,
        Self::Release,
        Self::PlanStart,
        Self::PlanEnd,
        Self::Started,
    ];

    /// The name of the section in paths, forms and ids; for a field of the Work Item, the name of
    /// its form field too.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Main => "main",
            Self::Assignee => "assignee",
            Self::Tags => "tags",
            Self::PlanEnd => "planend",
            Self::Sprint => "sprint",
            Self::Release => "release",
            Self::PlanStart => "planstart",
            Self::Started => "starteddt",
            Self::Parent => "parent",
        }
    }

    /// The section named `name` ([`PanelSection::as_str`]).
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        std::iter::once(Self::Main)
            .chain(Self::FIELDS)
            .chain(Self::DETAILS)
            .find(|section| section.as_str() == name)
    }

    /// The label of the field.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Main => "Title and description",
            Self::Assignee => "Assignee",
            Self::Tags => "Tags",
            Self::PlanEnd => "Planned end",
            Self::Sprint => "Sprint",
            Self::Release => "Release",
            Self::PlanStart => "Planned start",
            Self::Started => "Started",
            Self::Parent => "Parent",
        }
    }

    /// The label of the field's control in its edit form, which states the UTC time zone
    /// (FR-PLT-007) and that a parent is entered by id.
    #[must_use]
    pub const fn input_label(self) -> &'static str {
        match self {
            Self::PlanEnd => "Planned end (UTC date)",
            Self::PlanStart => "Planned start (UTC date)",
            Self::Started => "Started (UTC)",
            Self::Parent => "Parent id",
            _ => self.label(),
        }
    }

    /// True for the section edited in place by a form with `Save` and `Cancel` (FR-KBN-077).
    #[must_use]
    pub const fn has_form(self) -> bool {
        !self.has_choices()
    }

    /// True for the section saved as soon as a value is chosen (FR-KBN-076), which needs
    /// [`PanelChoices`].
    #[must_use]
    pub const fn has_choices(self) -> bool {
        matches!(
            self,
            Self::Assignee | Self::Tags | Self::Sprint | Self::Release
        )
    }

    /// True for the tags, whose control is a list and not a select.
    #[must_use]
    pub const fn is_tags(self) -> bool {
        matches!(self, Self::Tags)
    }

    /// The id stored for the assignee, the Sprint or the Release; `None` without one, and for any
    /// other section.
    #[must_use]
    pub fn saved(self, view: &WorkItemPanelView) -> Option<u32> {
        match self {
            Self::Assignee => view.detail.assignee.as_ref().map(|a| a.id.get()),
            Self::Sprint => view.sprint.as_ref().map(|s| s.id.get().into()),
            Self::Release => view.release.as_ref().map(|r| r.id.get().into()),
            _ => None,
        }
    }

    /// True when `id` is the one stored ([`PanelSection::saved`]; selected option).
    #[must_use]
    pub fn is_saved(self, view: &WorkItemPanelView, id: u32) -> bool {
        self.saved(view) == Some(id)
    }

    /// False when the field has no value and reads `None` (FR-KBN-074).
    #[must_use]
    pub fn has_value(self, view: &WorkItemPanelView) -> bool {
        match self {
            Self::Main => true,
            Self::Assignee | Self::Sprint | Self::Release => self.saved(view).is_some(),
            Self::Tags => !view.detail.tags.is_empty(),
            Self::PlanEnd => view.detail.item.planend.is_some(),
            Self::PlanStart => view.detail.item.planstart.is_some(),
            Self::Started => view.detail.item.starteddt.is_some(),
            Self::Parent => view.parent.is_some(),
        }
    }
}

/// What the drawer offers for the fields saved as soon as a value is chosen (FR-KBN-076); read
/// only for a caller who may write.
#[derive(Debug, Clone, Copy)]
pub struct PanelChoices<'a> {
    /// The assignable members (FR-WI-030).
    pub assignees: &'a AssigneeOptions,
    /// Every Sprint and Release of the project.
    pub options: &'a FilterOptions,
    /// Every tag of the project, unpaged.
    pub tags: &'a TagOptions,
}

impl PanelChoices<'_> {
    /// The current assignee when they are not among the assignable members: no longer `owner` or
    /// `member`, or deactivated (FR-WI-033, FR-WI-034).
    #[must_use]
    pub fn not_assignable<'v>(&self, view: &'v WorkItemPanelView) -> Option<&'v UserRef> {
        view.detail
            .assignee
            .as_ref()
            .filter(|a| !self.assignees.members.iter().any(|m| m.id == a.id))
    }
}

/// `fragments/wi_panel.html`: the content of the board drawer, the response to `GET
/// /projects/{p}/workitems/{id}/panel`: its header, out of band, the fields used most, "More
/// details", and the comments, loaded by their own request (FR-KBN-073 to FR-KBN-075;
/// web-api.md WEBSITE routes).
#[derive(Debug, Template)]
#[template(path = "fragments/wi_panel.html")]
pub struct WorkItemPanel<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The Work Item with the names of what it refers to.
    pub view: &'a WorkItemPanelView,
    /// The choices of the fields saved at once; `None` for a caller who may not write, who gets
    /// text only.
    pub choices: Option<PanelChoices<'a>>,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

/// `fragments/wi_panel_main.html`: the section `main` of the drawer, or the edit form of the
/// title and the description (FR-KBN-073, FR-KBN-074, FR-KBN-077); on the item page, whose header
/// holds the title and the state, the description or the same form (FR-VIEW-073).
#[derive(Debug, Template)]
#[template(path = "fragments/wi_panel_main.html")]
pub struct WorkItemPanelMain<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The Work Item with the names of what it refers to.
    pub view: &'a WorkItemPanelView,
    /// Render the edit form.
    pub edit: bool,
    /// Where the section is.
    pub place: PanelPlace,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

/// `fragments/wi_panel_field.html`: one field of the drawer or of the details of the item page, any [`PanelSection`] but
/// [`PanelSection::Main`], or its edit form (FR-KBN-073 to FR-KBN-077).
#[derive(Debug, Template)]
#[template(path = "fragments/wi_panel_field.html")]
pub struct WorkItemPanelField<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The Work Item with the names of what it refers to.
    pub view: &'a WorkItemPanelView,
    /// The field.
    pub section: PanelSection,
    /// Render the edit form, for a section with one ([`PanelSection::has_form`]).
    pub edit: bool,
    /// Append the link to the parent, out of band: the answer to a saved parent.
    pub oob_parent: bool,
    /// Where the field is.
    pub place: PanelPlace,
    /// The choices of a section saved at once; `None` renders text.
    pub choices: Option<PanelChoices<'a>>,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

/// `fragments/wi_panel_tags.html`: the tags shown in the drawer, the response to `PUT` and
/// `DELETE …/tags/{tag_id}` from it (FR-KBN-076).
#[derive(Debug, Template)]
#[template(path = "fragments/wi_panel_tags.html")]
pub struct WorkItemPanelTags<'a> {
    /// The tags applied to the Work Item (`WorkItemDetail::tags`).
    pub tags: &'a [Tag],
}

/// A list of tags of the bulk edit (FR-VIEW-095).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BulkTags {
    /// `Add tags`.
    Add,
    /// `Remove tags`.
    Remove,
}

impl BulkTags {
    /// Both, in the order of the panel.
    pub const ALL: [Self; 2] = [Self::Add, Self::Remove];

    /// The name of its form field, repeated for each tag, and of the field of a refusal.
    #[must_use]
    pub const fn field(self) -> &'static str {
        match self {
            Self::Add => "add_tags",
            Self::Remove => "remove_tags",
        }
    }

    /// The label of the field.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Add => "Add tags",
            Self::Remove => "Remove tags",
        }
    }
}

/// `fragments/wi_bulk.html`: the fields of the bulk edit of the Work Item list, the response to
/// `GET /projects/{p}/workitems/bulk` (FR-VIEW-095, FR-VIEW-096).
#[derive(Debug, Template)]
#[template(path = "fragments/wi_bulk.html")]
pub struct WorkItemBulk<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The assignable members (FR-WI-030).
    pub assignees: &'a AssigneeOptions,
    /// The Sprints that are not closed and the Releases that are not released.
    pub options: &'a BulkEditOptions,
    /// Every tag of the project, unpaged.
    pub tags: &'a TagOptions,
}

/// `fragments/wi_bulk_parents.html`: the answer of `…/workitems/bulk/parents`: the Work Items
/// that can be the parent of the selected ones (FR-VIEW-095).
#[derive(Debug, Template)]
#[template(path = "fragments/wi_bulk_parents.html")]
pub struct WorkItemBulkParents<'a> {
    /// The first results.
    pub items: &'a [WorkItemRowView],
    /// More Work Items match.
    pub more: bool,
}

/// `fragments/wi_bulk_result.html`: the outcome of a bulk edit, the response to `POST
/// /projects/{p}/workitems/bulk` (FR-VIEW-103).
#[derive(Debug, Template)]
#[template(path = "fragments/wi_bulk_result.html")]
pub struct WorkItemBulkResult<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The outcome.
    pub result: &'a BulkEditResult,
    /// The id of the request, which the message of a failure asks for (P7).
    pub request_id: &'a str,
}

impl WorkItemBulkResult<'_> {
    /// True when every Work Item was accepted, which closes the panel.
    #[must_use]
    pub const fn complete(&self) -> bool {
        self.result.refused.is_empty() && self.result.failure.is_none()
    }
}

/// The message of `error`, as the operation on one Work Item shows it (architecture.md Error
/// messages).
#[must_use]
pub fn refusal_text(error: &BusinessError) -> &'static str {
    error_message(
        error.code().as_str(),
        error.requirement(),
        status_of(error).as_u16(),
    )
}

/// What a refusal names besides its message (FR-PLT-010).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RefusalNames<'a> {
    /// What `items` are.
    pub label: &'static str,
    /// The Work Items that are the reason.
    pub items: &'a [u32],
    /// The tags to apply that have the same name (FR-TAG-017), by their written form.
    pub tags: &'a [String],
    /// The closed Sprint of the Work Item.
    pub sprint: Option<u32>,
    /// The released Release of the Work Item.
    pub release: Option<u32>,
}

impl<'a> RefusalNames<'a> {
    /// What `error` names.
    #[must_use]
    pub fn of(error: &'a BusinessError) -> Self {
        let items = |label, items| Self {
            label,
            items,
            ..Self::default()
        };
        match error.extension() {
            Some(ErrorExtension::OpenChildren(ids)) => items("Open children", ids.as_slice()),
            Some(ErrorExtension::BlockingIssues(ids)) => items("Open Issues", ids),
            Some(ErrorExtension::ClosedItems(ids)) => items("Closed Work Items", ids),
            Some(ErrorExtension::Parent(id)) => items("Parent", std::slice::from_ref(id)),
            Some(ErrorExtension::ConflictingTags(tags)) => Self {
                label: SAME_NAME,
                tags,
                ..Self::default()
            },
            Some(ErrorExtension::ClosedSprint(id)) => Self {
                sprint: *id,
                ..Self::default()
            },
            Some(ErrorExtension::ReleasedRelease(id)) => Self {
                release: *id,
                ..Self::default()
            },
            Some(ErrorExtension::Frozen {
                closed_sprint,
                released_release,
            }) => Self {
                sprint: *closed_sprint,
                release: *released_release,
                ..Self::default()
            },
            _ => Self::default(),
        }
    }
}

crate::render_size!(
    WorkItemList<'_>,
    WorkItemBulk<'_>,
    WorkItemBulkParents<'_>,
    WorkItemBulkResult<'_>,
    WorkItemRowBody<'_>,
    WorkItemDetailPage<'_>,
    WorkItemForm<'_>,
    WorkItemLinks<'_>,
    WorkItemLinksForm<'_>,
    WorkItemLinksResults<'_>,
    WorkItemPanel<'_>,
    WorkItemPanelMain<'_>,
    WorkItemPanelField<'_>,
    WorkItemPanelTags<'_>,
);
