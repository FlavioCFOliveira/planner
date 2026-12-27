//! The Work Item list and its row fragments, the Work Item detail page, the create and edit
//! form, and the tag and blocking-link fragments (FR-VIEW-001, FR-VIEW-002, FR-VIEW-006,
//! FR-WI-002…025, FR-CLS-007, FR-CLS-008, FR-TAG-005, FR-TAG-006; web-api.md W3, W7).
//!
//! The structs borrow the business outputs as the services return them (LA28). A row of the list
//! is `fragments/wi_row_body.html`, rendered in the page and out of band after a write from the
//! drawer; the children table keeps the `wi_row` macro of `macros.html`. Close and reopen render
//! from `WorkItemDetail::can_close` / `can_reopen`; the other controls from
//! `ProjectContext::can_write` (LA29).

use std::fmt;

use askama::Template;
use planner_business_contracts::dto::{
    AppliedFilter, AssigneeOptions, CommentView, FilterField, FilterOptions, FilterValue,
    FilterView, ProjectContext, ResultPage, TagOptions, UserRef, WorkItemDetail, WorkItemPanelView,
    WorkItemRowView, WorkItemRowsView, WorkItemState, WorkItemView,
};
use planner_domain::entities::{Tag, WorkItem};
use planner_domain::enums::WorkItemKind;
use planner_domain::ids::{ReleaseId, SprintId, TagId, UserId, WorkItemId};
use planner_domain::values::ProjectName;

use super::comments::CommentsAt;
use super::filter_bar::FilterBar;
use super::filters;
use super::layout::PageCaller;
use super::pagination::{ListAddress, ListAt, ListOrder, PageAddress, PageBlock, write_pages};
use super::urls::{ProjectUrl, project_url};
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
/// top bar (state selector, filter bar, order and, when `can_write`, "New Work Item", which loads
/// the dialog of `…/workitems/new`), then one row per Work Item, which opens the drawer
/// (FR-VIEW-002, FR-VIEW-035…063).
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
}

/// `wi_detail.html`: the Work Item page of `/projects/{p}/workitems/{id}`: the summary, the
/// tags, the blocking links, the children and the comments (FR-WI-002, FR-WI-015, FR-CMT-002).
#[derive(Debug, Template)]
#[template(path = "wi_detail.html")]
pub struct WorkItemDetailPage<'a> {
    /// The session caller (layout).
    pub caller: &'a PageCaller,
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The Work Item with its tags, blocking links and flags.
    pub detail: &'a WorkItemDetail,
    /// The page shown of its children with their assignees: the list filtered by `parent`
    /// (FR-WI-015).
    pub children: &'a ResultPage<WorkItemView>,
    /// The page number of `children`.
    pub children_page: u32,
    /// The page shown of its comments (FR-CMT-002).
    pub comments: &'a ResultPage<CommentView>,
    /// The page number of `comments`.
    pub comments_page: u32,
    /// Every tag of the project, unpaged: the choices of "Apply a tag" (business-outputs.md
    /// `TagOptions`; FR-TAG-005).
    pub tag_options: &'a TagOptions,
}

impl WorkItemDetailPage<'_> {
    /// The pagination block of the children, whose links keep the page of the comments
    /// (FR-PLT-030).
    #[must_use]
    pub const fn children_block(&self) -> PageBlock<ChildrenAddress<'_>> {
        PageBlock {
            label: "Children pagination",
            total: self.children.total,
            page: self.children_page,
            address: ChildrenAddress {
                project: &self.project.name,
                wiid: self.detail.item.id,
                comments_page: self.comments_page,
            },
            swap: None,
        }
    }

    /// The place of the comments section.
    #[must_use]
    pub const fn comments_at(&self) -> CommentsAt {
        CommentsAt {
            page: self.comments_page,
            children_page: self.children_page,
            drawer: false,
        }
    }
}

/// The addresses of the pages of the children of a Work Item: its item page at
/// `children_page`, the page of the comments kept, at `#children` (web-api.md List pages).
#[derive(Debug, Clone, Copy)]
pub struct ChildrenAddress<'a> {
    project: &'a ProjectName,
    wiid: WorkItemId,
    comments_page: u32,
}

impl PageAddress for ChildrenAddress<'_> {
    fn write(&self, page: u32, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let item = ItemUrl {
            project: self.project.as_str(),
            wiid: self.wiid.get(),
            children_page: page,
            comments_page: self.comments_page,
        };
        write!(f, "{item}#children")
    }
}

/// The address of an item page, `/projects/{p}/workitems/{id}`, with `children_page` and
/// `comments_page` when they are above 1 (FR-PLT-030; web-api.md List pages).
#[derive(Debug, Clone, Copy)]
pub struct ItemUrl<'a> {
    /// The project's name.
    pub project: &'a str,
    /// The Work Item.
    pub wiid: u32,
    /// The page of the children.
    pub children_page: u32,
    /// The page of the comments.
    pub comments_page: u32,
}

impl fmt::Display for ItemUrl<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_pages(
            f,
            format_args!("/projects/{}/workitems/{}", self.project, self.wiid),
            &[
                (CHILDREN_PAGE, self.children_page),
                (COMMENTS_PAGE, self.comments_page),
            ],
        )
    }
}

/// The parameter of the page of the children on an item page (web-api.md List pages).
pub const CHILDREN_PAGE: &str = "children_page";

/// The parameter of the page of the comments on an item page (web-api.md List pages).
pub const COMMENTS_PAGE: &str = "comments_page";

/// `fragments/wi_summary.html`: the Work Item block, the response to `PATCH`, `close` and
/// `reopen`; edit and delete when `can_write`, close when `can_close`, reopen when
/// `can_reopen` (LA29; FR-WI-007, FR-WI-008, FR-WI-020, FR-WI-022).
#[derive(Debug, Template)]
#[template(path = "fragments/wi_summary.html")]
pub struct WorkItemSummary<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The Work Item with its flags.
    pub detail: &'a WorkItemDetail,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

/// `fragments/wi_form.html`: the create dialog of `…/workitems/new` (`item` = `None`: kind,
/// title, desc, parent, `planstart`, `planend`, `starteddt`, Sprint, Release, assignee), loaded
/// into the dialog slot of the list (FR-VIEW-063; rules of FR-KBN-066 and FR-KBN-067), and the
/// edit form of `…/workitems/{id}/edit` (the same fields without the kind, FR-WI-010, and
/// without the assignee, which the assignee form changes; never `closeddt`, FR-WI-013).
#[derive(Debug, Template)]
#[template(path = "fragments/wi_form.html")]
pub struct WorkItemForm<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The Work Item to edit; `None` for the create form.
    pub item: Option<&'a WorkItem>,
    /// Every Sprint and Release of the project: the options of the Sprint and Release
    /// fields (business-outputs.md `FilterOptions`; FR-WI-018, FR-WI-019).
    pub options: &'a FilterOptions,
    /// The assignable members, the options of the create form's assignee select
    /// (business-outputs.md `AssigneeOptions`; FR-WI-038); `None` for the edit form.
    pub assignees: Option<&'a AssigneeOptions>,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

impl WorkItemForm<'_> {
    /// True when the edited Work Item is assigned to the Sprint `id` (selected option).
    #[must_use]
    pub fn is_sprint(&self, id: &SprintId) -> bool {
        self.item.and_then(WorkItem::sprint).as_ref() == Some(id)
    }

    /// True when the edited Work Item is assigned to the Release `id` (selected option).
    #[must_use]
    pub fn is_release(&self, id: &ReleaseId) -> bool {
        self.item.and_then(WorkItem::release).as_ref() == Some(id)
    }
}

/// `fragments/wi_assign_form.html`: the assignee form of `…/workitems/{id}/assign`, which
/// replaces the summary card and submits `PATCH …/workitems/{id}` with `assignee` only: "No
/// assignee" (empty, unassigns) then the assignable members; a current assignee who is not
/// among them is one more option, selected, labelled " (not assignable)" (FR-WI-028,
/// FR-WI-030, FR-WI-034; web-api.md WEBSITE routes, Assignee controls).
#[derive(Debug, Template)]
#[template(path = "fragments/wi_assign_form.html")]
pub struct WorkItemAssignForm<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The Work Item with its current assignee.
    pub detail: &'a WorkItemDetail,
    /// The assignable members (business-outputs.md `AssigneeOptions`).
    pub options: &'a AssigneeOptions,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

impl WorkItemAssignForm<'_> {
    /// True when `id` is the current assignee (selected option).
    #[must_use]
    pub fn is_current(&self, id: &UserId) -> bool {
        self.detail.assignee.as_ref().is_some_and(|a| a.id == *id)
    }

    /// The current assignee when they are not among the assignable members (no longer `owner`
    /// or `member`, or deactivated; FR-WI-033).
    #[must_use]
    pub fn not_assignable(&self) -> Option<&UserRef> {
        self.detail
            .assignee
            .as_ref()
            .filter(|a| !self.options.members.iter().any(|m| m.id == a.id))
    }
}

/// True when the tag `id` is among `tags`, the tags applied to the Work Item: "Apply a tag"
/// offers only the project tags not yet applied (web-api.md WEBSITE routes, applying a tag).
#[must_use]
pub fn is_applied(tags: &[Tag], id: &TagId) -> bool {
    tags.iter().any(|tag| tag.id == *id)
}

/// `fragments/wi_tags.html`: the Work Item's tags, the response to `PUT` and `DELETE
/// …/tags/{tag_id}`; with `can_write`, remove per tag and "Apply a tag": one `hx-put` button
/// per project tag not yet applied (FR-TAG-005, FR-TAG-006; W7).
#[derive(Debug, Template)]
#[template(path = "fragments/wi_tags.html")]
pub struct WorkItemTags<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The Work Item.
    pub wiid: WorkItemId,
    /// The tags applied to it (`WorkItemDetail::tags`).
    pub tags: &'a [Tag],
    /// Every tag of the project, unpaged: the choices of "Apply a tag" (business-outputs.md
    /// `TagOptions`; FR-TAG-005).
    pub tag_options: &'a TagOptions,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

/// `fragments/wi_blocks.html`: the Work Item's blocking links, the response to `PUT` and
/// `DELETE …/blocks/{blocked_id}` (FR-WI-009, FR-WI-017, FR-WI-023). The "Blocked by" add form
/// renders with `can_write`; the "Blocks" add form only with `can_block` (LA29).
///
/// Each add form carries the `PUT /projects/{p}/workitems/{id}/blocks/{blocked_id}` URL
/// template in `data-block-url` and the role of the shown Work Item in `data-block-role`
/// (`blocked` or `blocker`); `planner.js` substitutes the typed id (W7, blocking link).
#[derive(Debug, Template)]
#[template(path = "fragments/wi_blocks.html")]
pub struct WorkItemBlocks<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The Work Item.
    pub wiid: WorkItemId,
    /// The Issues that block it (`WorkItemDetail::blocked_by`).
    pub blocked_by: &'a [WorkItemId],
    /// The Work Items it blocks (`WorkItemDetail::blocks`).
    pub blocks: &'a [WorkItemId],
    /// `WorkItemDetail::can_block`: `can_write`, and the Work Item is an Issue; shows the
    /// "Blocks" add form (LA29; FR-WI-009).
    pub can_block: bool,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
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
    /// The current assignee when they are not among the assignable members (FR-WI-033), as in
    /// [`WorkItemAssignForm::not_assignable`].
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
/// title and the description (FR-KBN-073, FR-KBN-074, FR-KBN-077).
#[derive(Debug, Template)]
#[template(path = "fragments/wi_panel_main.html")]
pub struct WorkItemPanelMain<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The Work Item with the names of what it refers to.
    pub view: &'a WorkItemPanelView,
    /// Render the edit form.
    pub edit: bool,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

/// `fragments/wi_panel_field.html`: one field of the drawer, any [`PanelSection`] but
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

crate::render_size!(
    WorkItemList<'_>,
    WorkItemRowBody<'_>,
    WorkItemDetailPage<'_>,
    WorkItemSummary<'_>,
    WorkItemForm<'_>,
    WorkItemAssignForm<'_>,
    WorkItemTags<'_>,
    WorkItemBlocks<'_>,
    WorkItemPanel<'_>,
    WorkItemPanelMain<'_>,
    WorkItemPanelField<'_>,
    WorkItemPanelTags<'_>,
);
