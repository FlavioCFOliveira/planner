//! The Work Item list and its row fragments, the Work Item detail page, the create and edit
//! form, and the tag and blocking-link fragments (FR-VIEW-001, FR-VIEW-002, FR-VIEW-006,
//! FR-WI-002…025, FR-CLS-007, FR-CLS-008, FR-TAG-005, FR-TAG-006; web-api.md W3, W7).
//!
//! The structs borrow the business outputs as the services return them (LA28). The row markup
//! is the `wi_row` macro of `macros.html`, shared by the list page, the following-page fragment
//! and the one-row fragment. Close and reopen render from `WorkItemDetail::can_close` /
//! `can_reopen`; the other controls from `ProjectContext::can_write` (LA29).

use std::fmt;

use askama::Template;
use planner_business_contracts::dto::{
    AssigneeInput, AssigneeOptions, CommentView, FilterOptions, ProjectContext, ResultPage,
    TagOptions, UserRef, WorkItemDetail, WorkItemView,
};
use planner_domain::entities::{Tag, WorkItem};
use planner_domain::enums::WorkItemKind;
use planner_domain::ids::{CommentId, ReleaseId, SprintId, TagId, UserId, WorkItemId};
use planner_domain::values::ProjectName;

use super::filters;
use super::layout::PageCaller;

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

/// The active filters of the Work Item list: `sprint`, `release`, `parent`, `assignee`
/// (FR-VIEW-002, FR-VIEW-006, FR-VIEW-034; web-api.md WEBSITE routes).
///
/// The values are the primitives of the request's query string, echoed into the filter form
/// and the pager URL: the presentation layer never constructs a domain id from input (LA10).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WorkItemFilters {
    /// The Sprint filter (a Sprint id).
    pub sprint: Option<u16>,
    /// The Release filter (a Release id).
    pub release: Option<u16>,
    /// The parent filter (children of one Work Item, FR-WI-015; a Work Item id).
    pub parent: Option<u32>,
    /// The assignee filter: a user id or no assignee (FR-VIEW-034).
    pub assignee: Option<AssigneeInput>,
}

impl WorkItemFilters {
    /// The list URL `/projects/{p}/workitems` with these filters, for the pager (W7 Pages).
    #[must_use]
    pub const fn url(self, project: &ProjectName) -> WorkItemListUrl<'_> {
        WorkItemListUrl {
            project,
            filters: self,
        }
    }
}

/// `/projects/{p}/workitems?sprint=…&release=…&parent=…&assignee=…`, written with only the set
/// filters.
#[derive(Debug, Clone, Copy)]
pub struct WorkItemListUrl<'a> {
    project: &'a ProjectName,
    filters: WorkItemFilters,
}

impl fmt::Display for WorkItemListUrl<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "/projects/{}/workitems", self.project.as_str())?;
        let mut separator = '?';
        if let Some(sprint) = self.filters.sprint {
            write!(f, "{separator}sprint={sprint}")?;
            separator = '&';
        }
        if let Some(release) = self.filters.release {
            write!(f, "{separator}release={release}")?;
            separator = '&';
        }
        if let Some(parent) = self.filters.parent {
            write!(f, "{separator}parent={parent}")?;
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

/// `wi_list.html`: the Work Item list of `/projects/{p}/workitems`, its filter form and, when
/// `can_write`, "New Work Item" loading `…/workitems/new` (FR-VIEW-002, FR-VIEW-006).
#[derive(Debug, Template)]
#[template(path = "wi_list.html")]
pub struct WorkItemList<'a> {
    /// The session caller (layout).
    pub caller: &'a PageCaller,
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The first page of Work Items, with their assignees, under `filters`.
    pub page: &'a ResultPage<WorkItemView, WorkItemId>,
    /// Every Sprint and Release of the project and every assignee of its Work Items: the
    /// options of the filters (FR-VIEW-006, FR-VIEW-034).
    pub options: &'a FilterOptions,
    /// The active filters.
    pub filters: WorkItemFilters,
}

/// `fragments/wi_rows.html`: the rows of a following page, with the pager row carrying the
/// active filters (web-api.md W7 Pages).
#[derive(Debug, Template)]
#[template(path = "fragments/wi_rows.html")]
pub struct WorkItemRows<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// A page of Work Items, with their assignees, under `filters`.
    pub page: &'a ResultPage<WorkItemView, WorkItemId>,
    /// The active filters.
    pub filters: WorkItemFilters,
}

/// `fragments/wi_row.html`: one row, the response to `POST /projects/{p}/workitems`.
#[derive(Debug, Template)]
#[template(path = "fragments/wi_row.html")]
pub struct WorkItemRow<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The created Work Item with its assignee.
    pub item: &'a WorkItemView,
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
    /// The first page of its children with their assignees: the list filtered by `parent`
    /// (FR-WI-015).
    pub children: &'a ResultPage<WorkItemView, WorkItemId>,
    /// The first page of its comments (FR-CMT-002).
    pub comments: &'a ResultPage<CommentView, CommentId>,
    /// Every tag of the project, unpaged: the choices of "Apply a tag" (business-outputs.md
    /// `TagOptions`; FR-TAG-005).
    pub tag_options: &'a TagOptions,
}

impl WorkItemDetailPage<'_> {
    /// The filters of the children list: `parent` = this Work Item (FR-WI-015).
    #[must_use]
    pub const fn child_filters(&self) -> WorkItemFilters {
        WorkItemFilters {
            sprint: None,
            release: None,
            parent: Some(self.detail.item.id.get()),
            assignee: None,
        }
    }
}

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

crate::render_size!(
    WorkItemList<'_>,
    WorkItemRows<'_>,
    WorkItemRow<'_>,
    WorkItemDetailPage<'_>,
    WorkItemSummary<'_>,
    WorkItemForm<'_>,
    WorkItemAssignForm<'_>,
    WorkItemTags<'_>,
    WorkItemBlocks<'_>,
);
