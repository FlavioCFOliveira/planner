//! The Work Item list and its row fragments, the Work Item detail page, the create and edit
//! form, and the tag and blocking-link fragments (FR-VIEW-001, FR-VIEW-002, FR-VIEW-006,
//! FR-WI-002…025, FR-CLS-007, FR-CLS-008, FR-TAG-005, FR-TAG-006; web-api.md W3, W7).
//!
//! The structs borrow the business outputs as the services return them (LA28). The row markup
//! is the `wi_row` macro of `macros.html`, shared by the list page and the children table. Close and reopen render from `WorkItemDetail::can_close` /
//! `can_reopen`; the other controls from `ProjectContext::can_write` (LA29).

use std::fmt;

use askama::Template;
use planner_business_contracts::dto::{
    AppliedFilter, AssigneeOptions, CommentView, FilterOptions, FilterView, ProjectContext,
    ResultPage, TagOptions, UserRef, WorkItemDetail, WorkItemView,
};
use planner_domain::entities::{Tag, WorkItem};
use planner_domain::enums::WorkItemKind;
use planner_domain::ids::{ReleaseId, SprintId, TagId, UserId, WorkItemId};
use planner_domain::values::ProjectName;

use super::comments::CommentsAt;
use super::filter_bar::FilterBar;
use super::filters;
use super::layout::PageCaller;
use super::pagination::{ListAddress, ListAt, PageAddress, PageBlock, write_pages};
use super::urls::{ProjectUrl, project_url};
use crate::filter::{Canonical, canonical};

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

/// The prefix of the control ids of a Work Item form, as a [`fmt::Display`]: `wi-col-<column
/// id>` in a board column, `wi-panel` in the drawer, `wi` otherwise.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IdPrefix {
    /// The board column of a create form.
    pub column: Option<u16>,
    /// The form is in the drawer.
    pub drawer: bool,
}

impl fmt::Display for IdPrefix {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (self.column, self.drawer) {
            (Some(column), _) => write!(f, "wi-col-{column}"),
            (None, true) => f.write_str("wi-panel"),
            (None, false) => f.write_str("wi"),
        }
    }
}

/// The board column a create form belongs to (FR-KBN-042): the form posts with
/// `context=board` and, in a tag column, the column's tag.
#[derive(Debug, Clone, Copy)]
pub struct ColumnTarget<'a> {
    /// The column.
    pub column_id: u16,
    /// The column's tag; `None` for `open`.
    pub tag: Option<&'a Tag>,
}

/// `wi_list.html`: the Work Item list of `/projects/{p}/workitems`, its filter bar and, when
/// `can_write`, "New Work Item" loading `…/workitems/new` (FR-VIEW-002, FR-VIEW-035…048).
#[derive(Debug, Template)]
#[template(path = "wi_list.html")]
pub struct WorkItemList<'a> {
    /// The session caller (layout).
    pub caller: &'a PageCaller,
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The page shown of the Work Items, with their assignees, under `filter`.
    pub page: &'a ResultPage<WorkItemView>,
    /// The page shown and its order.
    pub at: ListAt,
    /// The filter as applied (FR-VIEW-047, FR-VIEW-048).
    pub filter: &'a AppliedFilter,
}

impl WorkItemList<'_> {
    /// The pagination block of the list, whose links keep the canonical filter and the order
    /// (FR-PLT-030, FR-VIEW-048).
    #[must_use]
    pub const fn block(&self) -> PageBlock<ListAddress<ProjectUrl<'_>, Canonical<'_>>> {
        PageBlock::list(
            project_url(&self.project.name, "/workitems"),
            canonical(self.filter),
            self.at,
            self.page.total,
        )
    }

    /// The filter bar of the list.
    #[must_use]
    pub const fn bar(&self) -> FilterBar<'_> {
        FilterBar::new(&self.project.name, None, FilterView::List, self.filter)
    }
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
    /// Rendered in the board drawer: every control carries `drawer=1` (FR-KBN-044).
    pub drawer: bool,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

/// `fragments/wi_form.html`: the create form of `…/workitems/new` (`item` = `None`: kind,
/// title, desc, parent, `planstart`, `planend`, `starteddt`, Sprint, Release, assignee) and the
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
    /// The board column of a create form opened from a column (FR-KBN-042); `None` otherwise.
    pub column: Option<ColumnTarget<'a>>,
    /// Rendered in the board drawer: the edit form carries `drawer=1` (FR-KBN-044).
    pub drawer: bool,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

impl WorkItemForm<'_> {
    /// The prefix of the control ids, unique on the page: `wi`, `wi-panel` in the drawer,
    /// `wi-col-<column id>` in a board column.
    #[must_use]
    pub const fn ids(&self) -> IdPrefix {
        IdPrefix {
            column: match self.column {
                Some(column) => Some(column.column_id),
                None => None,
            },
            drawer: self.drawer,
        }
    }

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
    /// Rendered in the board drawer: the form carries `drawer=1` (FR-KBN-044).
    pub drawer: bool,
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
    /// Rendered in the board drawer: every control carries `drawer=1` (FR-KBN-044).
    pub drawer: bool,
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
    /// Rendered in the board drawer: every control carries `drawer=1` (FR-KBN-044).
    pub drawer: bool,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

/// `fragments/wi_panel.html`: the body of the board drawer, the response to `GET
/// /projects/{p}/workitems/{id}/panel`: the item page's summary, tags and blocking links with
/// their controls, each rendered with `drawer=1`, and the comments, loaded by their own
/// request (FR-KBN-044; web-api.md WEBSITE routes).
#[derive(Debug, Template)]
#[template(path = "fragments/wi_panel.html")]
pub struct WorkItemPanel<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The Work Item with its tags, blocking links and flags.
    pub detail: &'a WorkItemDetail,
    /// Every tag of the project, unpaged: the choices of "Apply a tag".
    pub tag_options: &'a TagOptions,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

crate::render_size!(
    WorkItemList<'_>,
    WorkItemDetailPage<'_>,
    WorkItemSummary<'_>,
    WorkItemForm<'_>,
    WorkItemAssignForm<'_>,
    WorkItemTags<'_>,
    WorkItemBlocks<'_>,
    WorkItemPanel<'_>,
);
