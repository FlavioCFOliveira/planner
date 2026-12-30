//! Primitive input DTOs and the output types of the services (LA10).
//!
//! The output types are those of `docs/technical-spec/business-outputs.md`, with the fields
//! named there and no others (LA28). They are plain data: no trait, no logic, no serialisation,
//! no template code. A value whose computation needs the clock or a rule (name to display,
//! token expiry, Gantt positions and axis, rights and state flags) is computed by the business
//! layer; a flag reflects only the caller's rights and the item's own state (LA29). No output
//! carries the `IdP` subject (FR-IDN-027): a user appears as [`UserRef`].

use planner_domain::entities::{AuditEntry, Comment, Release, Sprint, Tag, WorkItem};
use planner_domain::enums::{
    AuditAction, BoardColumnKind, ProjectAuditEntity, ReleaseState, Role, SprintState, TagType,
    TokenKind, UserState, WorkItemKind,
};
use planner_domain::ids::{
    BoardColumnId, BoardId, ProjectId, ReleaseId, SprintId, TokenId, UserId, WorkItemId,
};
use planner_domain::time::{UtcDate, UtcDateTime};
use planner_domain::values::{CliDeviceId, LongText, Name200, ProjectName, Title, WipLimit};

use crate::error::BusinessError;

// ---------------------------------------------------------------------------------------------
// Common types
// ---------------------------------------------------------------------------------------------

/// One page of a list output, with the number of elements of the whole list (web-api.md W3;
/// FR-PLT-025).
///
/// Distinct from `planner_data::Page`, which the presentation layer cannot name
/// (layered-architecture.md, Dependency rules). Every list output, present or future, is a
/// `ResultPage`, except the board read, the Gantt view model, the project overview, the user
/// searches, the filter options, the tag options and the switchers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResultPage<T> {
    /// The items of the page, in the order of the list; empty when `offset` is at or beyond
    /// `total` (web-api.md W3).
    pub items: Vec<T>,
    /// The elements of the whole list under its filter that the caller may consult, whatever
    /// the interval (FR-PLT-025).
    pub total: u32,
    /// The limit applied, the default included (web-api.md W3).
    pub limit: u16,
    /// The offset applied, the default included (web-api.md W3).
    pub offset: u64,
    /// The order that the request gives, as the business layer read it; `None` when it gives none,
    /// and the list is then in its own order. The addresses of the other pages carry it.
    pub order: Option<ListOrder>,
}

/// The order of a list, the parameter `order` (web-api.md Pagination).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListOrder {
    /// `asc`, the default order.
    Asc,
    /// `desc`.
    Desc,
}

impl ListOrder {
    /// The value of the parameter.
    #[must_use]
    pub const fn as_param(self) -> &'static str {
        match self {
            Self::Asc => "asc",
            Self::Desc => "desc",
        }
    }
}

/// A user as it appears in an output (FR-IDN-025, FR-IDN-026, FR-IDN-027).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserRef {
    /// The user `id` (FR-IDN-025, FR-IDN-026).
    pub id: UserId,
    /// `displayname`, else `name`; `None` when the profile has neither, which means the user has
    /// no name: the WEBSITE renders `User #<id>` (LA32), the WEB API and the CLI return the absent
    /// value (FR-IDN-021, FR-IDN-023, FR-IDN-030, FR-IDN-031; web-api.md Representation, Users).
    pub display: Option<String>,
}

/// The version of a user's photo: a short opaque text that every upload changes (FR-IDN-034).
///
/// It makes the address of each photo distinct, so a page never reuses the image of a photo that
/// was replaced. Lowercase hexadecimal digits, safe in an address and in a `style` attribute; it is
/// not the key of the photo, which names its file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhotoVersion(String);

impl PhotoVersion {
    /// The version written `text`, which the business layer derives from the photo.
    #[must_use]
    pub const fn new(text: String) -> Self {
        Self(text)
    }

    /// The text.
    #[must_use]
    pub const fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

/// The result of a user search: the project search and the administrator search
/// (FR-ACC-019, FR-ACC-020, FR-ACC-021; web-api.md User search).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserSearchResult {
    /// The first 20 matches in order, a user without a name ordered as `User #<id>`
    /// (FR-ACC-020, FR-ACC-021; web-api.md User search).
    pub items: Vec<UserRef>,
    /// True when a 21st match exists (FR-ACC-020, FR-ACC-021; web-api.md User search).
    pub more: bool,
}

// ---------------------------------------------------------------------------------------------
// Caller and projects
// ---------------------------------------------------------------------------------------------

/// The session caller, for the layout of every WEBSITE page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallerContext {
    /// The session user, for the layout header (FR-IDN-021).
    pub user: UserRef,
    /// The photo of the session user, for the layout header; `None` without one (FR-IDN-034).
    pub photo: Option<PhotoVersion>,
    /// Shows the administrator navigation and pages (FR-ACC-007).
    pub is_admin: bool,
    /// The session's synchronizer token, base64url, for the forms and the
    /// `hx-headers:inherited` attribute; returned by the Authentication unit with the session
    /// `Caller` (security.md, CSRF, step 2).
    pub csrf_token: String,
}

/// The name and the settings of a project (FR-PRJ-010).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectSettingsView {
    /// The name, as the project has it, however the request wrote it.
    pub name: ProjectName,
    /// The description.
    pub desc: Option<LongText>,
}

/// The project of a project page and the caller's rights on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectContext {
    /// The project of the page, by name (FR-ACC-002, FR-ACC-006; web-api.md W6).
    pub name: ProjectName,
    /// The caller's role; `None` for an administrator without a role
    /// (FR-ACC-002, FR-ACC-006; web-api.md W6).
    pub role: Option<Role>,
    /// Role `member` or `owner`, or administrator (LA29; FR-ACC-004, BR-ACC-003).
    pub can_write: bool,
    /// Role `owner`, or administrator; governs settings, membership, board configuration and
    /// the project user search (LA29; FR-ACC-003, FR-ACC-008, FR-ACC-009, FR-ACC-019,
    /// FR-KBN-016, FR-PRJ-010).
    pub can_manage_settings: bool,
}

/// A project the caller can read (security.md, Authorisation); for an administrator, every
/// project.
///
/// Paged by name by `list_projects` as [`ProjectListView`] (web-api.md Project listing); listed
/// unpaged by [`ProjectSwitcher`] (FR-PRJ-001, FR-PRJ-011, FR-ACC-006, FR-ACC-007).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadableProject {
    /// The project name (FR-PRJ-001, FR-ACC-006, FR-ACC-007).
    pub name: ProjectName,
    /// The caller's role; `None` for an administrator without a role
    /// (FR-PRJ-001, FR-ACC-006, FR-ACC-007).
    pub role: Option<Role>,
}

/// The list of the projects that the caller can read, under its free text (FR-PRJ-011, FR-PRJ-032).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectListView {
    /// The page, by project name in code point order (FR-PRJ-011).
    pub page: ResultPage<ReadableProject>,
    /// The free text applied, trimmed; `None` without one.
    pub search: Option<String>,
    /// Why the page has no project; `None` when it has some.
    pub empty: Option<EmptyPlanningList>,
}

/// Item of the administration list of projects: an active project as an administrator manages it
/// (FR-PRJ-024).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdministeredProject {
    /// The project `id`, by which the central audit log designates it (FR-AUD-008).
    pub id: ProjectId,
    /// The project name (FR-PRJ-005).
    pub name: ProjectName,
    /// The caller's role; `None` without one.
    pub role: Option<Role>,
    /// The number of its members, in any role.
    pub members: u32,
    /// Its owners, by name to display, one without a name as `User #<id>`, ties by user id
    /// (FR-IDN-021, FR-IDN-030).
    pub owners: Vec<UserRef>,
}

/// One active project as its administration page shows it (FR-PRJ-036…038).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectAdministration {
    /// The project `id` (FR-PRJ-037).
    pub id: ProjectId,
    /// Its name and its description.
    pub settings: ProjectSettingsView,
}

/// The administration list of projects (FR-PRJ-024, BR-PRJ-002).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdministeredProjectListView {
    /// The page, by project name in code point order (FR-PRJ-011).
    pub page: ResultPage<AdministeredProject>,
    /// The free text applied, trimmed; `None` without one.
    pub search: Option<String>,
    /// Why the page has no project; `None` when it has some.
    pub empty: Option<EmptyPlanningList>,
}

/// The WEBSITE project switcher: the caller's project list and current project
/// (business-outputs.md, Caller and projects; FR-PRJ-011, FR-PRJ-016, FR-PRJ-018).
///
/// Not a [`ResultPage`]: the project list is unpaged. It feeds the switcher of every full page
/// and the project list page (FR-PRJ-012).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectSwitcher {
    /// The caller's project list, ordered by project name, ascending, by code point
    /// (FR-PRJ-011).
    pub projects: Vec<ReadableProject>,
    /// The remembered project when it names an item of `projects`, otherwise the first item's
    /// name; `None` when `projects` is empty (FR-PRJ-016).
    pub current: Option<ProjectName>,
}

impl ProjectSwitcher {
    /// True when `name` is the current project (FR-PRJ-018).
    #[must_use]
    pub fn is_current(&self, name: &ProjectName) -> bool {
        self.current.as_ref() == Some(name)
    }
}

/// Item of the member list, `ResultPage<ProjectMember>`, and the result of the
/// membership writes (FR-ACC-001, FR-ACC-009, FR-ACC-027, FR-IDN-026).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectMember {
    /// The member (FR-ACC-001, FR-ACC-009, FR-IDN-026).
    pub user: UserRef,
    /// The member's `users.email`; `None` when absent. Shown to every role (FR-ACC-027).
    pub email: Option<String>,
    /// The member's role (FR-ACC-001, FR-ACC-009).
    pub role: Role,
    /// The member has a photo, as [`WorkItemRowView::assignee_has_photo`] (FR-IDN-006, FR-ACC-030).
    pub has_photo: bool,
}

// ---------------------------------------------------------------------------------------------
// Work Items and comments
// ---------------------------------------------------------------------------------------------

/// A Work Item with its assignee: the item of the Work Item list, a
/// `ResultPage<WorkItemView>` whose children are the list filtered by `parent`
/// (FR-VIEW-002, FR-VIEW-035, FR-WI-015; DM7), and the result of `create_work_item`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkItemView {
    /// The Work Item (FR-WI-002).
    pub item: WorkItem,
    /// The assignee, whatever their current role or state; `None` without one (FR-WI-027,
    /// FR-WI-033, FR-WI-037).
    pub assignee: Option<UserRef>,
}

/// The Work Item list: one page under the filter, and the filter as applied, in canonical
/// order, for the filter bar and every URL of the page (FR-VIEW-002, FR-VIEW-035…048;
/// business-outputs.md Work Item filter). `/api/v1` returns `page` only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkItemListView {
    /// The page of Work Items, in id order (web-api.md W3).
    pub page: ResultPage<WorkItemView>,
    /// The filter as applied (FR-VIEW-047, FR-VIEW-048).
    pub filter: AppliedFilter,
}

/// The detail of one Work Item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkItemDetail {
    /// The Work Item (FR-WI-002).
    pub item: WorkItem,
    /// The assignee, whatever their current role or state; `None` without one (FR-WI-027,
    /// FR-WI-033, FR-WI-037).
    pub assignee: Option<UserRef>,
    /// Every tag applied to it (FR-TAG-005).
    pub tags: Vec<Tag>,
    /// The Issues that block it (FR-WI-009, FR-WI-017).
    pub blocked_by: Vec<WorkItemId>,
    /// The Work Items it blocks, only when it is an Issue (FR-WI-009, FR-WI-017).
    pub blocks: Vec<WorkItemId>,
    /// `can_write`, and the Work Item is open (LA29; FR-WI-007, FR-CLS-007).
    pub can_close: bool,
    /// `can_write`, and the Work Item is closed (LA29; FR-WI-008, FR-CLS-008).
    pub can_reopen: bool,
    /// `can_write`, and the Work Item is an Issue; the Blocks form appears only then
    /// (LA29; FR-WI-009).
    pub can_block: bool,
}

/// The outcome of the application of a tag to a Work Item (FR-TAG-016, FR-CLI-024).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagApplication {
    /// The Work Item with its tags as they stand after the operation.
    pub detail: WorkItemDetail,
    /// The tags the operation removed because they have the `name` of the tag applied, in
    /// ascending id; empty when it removed none.
    pub replaced: Vec<Tag>,
}

/// What the board drawer shows of one Work Item besides its comments (FR-KBN-073 to
/// FR-KBN-075): its detail, with the names of what it refers to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkItemPanelView {
    /// The Work Item with its assignee, tags, blocking links and flags.
    pub detail: WorkItemDetail,
    /// The parent; `None` without one (FR-KBN-074).
    pub parent: Option<ParentTitle>,
    /// The Sprint; `None` without one (FR-KBN-074).
    pub sprint: Option<SprintOption>,
    /// The Release; `None` without one (FR-KBN-074).
    pub release: Option<ReleaseOption>,
    /// The number of open Issues that block it (FR-KBN-074, FR-WI-009).
    pub open_blockers: u32,
    /// The progress of its children; `None` without children (FR-KBN-073, FR-VIEW-076).
    pub children: Option<Progress>,
    /// The assignee may still be assigned to Work Items of the project (FR-WI-030); `false` for
    /// one who no longer may (FR-WI-033, FR-WI-034) and without an assignee.
    pub assignee_assignable: bool,
}

/// The parent of a Work Item, by its `title` together with its `id` (FR-KBN-074).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParentTitle {
    /// The parent's id.
    pub id: WorkItemId,
    /// The parent's title.
    pub title: Title,
}

/// One row of the WEBSITE's Work Item list: the main fields of the Work Item only (FR-VIEW-049).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkItemRowView {
    /// The Work Item (FR-WI-002).
    pub item: WorkItem,
    /// The assignee, whatever their current role or state; `None` without one (FR-WI-027,
    /// FR-WI-033, FR-WI-037).
    pub assignee: Option<UserRef>,
    /// The assignee has a photo, shown from `/users/{id}/photo`; otherwise a placeholder
    /// (FR-IDN-006). `false` without an assignee.
    pub assignee_has_photo: bool,
    /// Every tag applied to it (FR-TAG-005).
    pub tags: Vec<Tag>,
    /// The Sprint, by id and name; `None` without one.
    pub sprint: Option<SprintOption>,
    /// `planend` is earlier than the current UTC date and the Work Item is open (FR-PLT-005).
    pub overdue: bool,
    /// The number of open Issues that block the Work Item (FR-WI-009).
    pub open_blockers: u32,
}

/// The WEBSITE's Work Item list: one page of rows under the filter, the filter as applied, and
/// the counts of its state selector (FR-VIEW-035, FR-VIEW-048, FR-VIEW-049).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkItemRowsView {
    /// The page of rows, in id order (web-api.md W3).
    pub page: ResultPage<WorkItemRowView>,
    /// The filter as applied (FR-VIEW-047, FR-VIEW-048).
    pub filter: AppliedFilter,
    /// The open Work Items under the applied filter without its `state` token.
    pub open: u32,
    /// The closed Work Items under the applied filter without its `state` token.
    pub closed: u32,
    /// The Work Items under the applied filter without its `state` token: `open` and `closed`
    /// together (FR-VIEW-052).
    pub all: u32,
    /// Why the page has no row; `None` when it has rows (FR-VIEW-062).
    pub empty: Option<EmptyList>,
}

/// Why a page of the Work Item list has no row (FR-VIEW-062).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmptyList {
    /// The project has no Work Item: no filter, or the token `state` `=` `open` alone, which the
    /// navigation entry of the list carries (FR-VIEW-055).
    Project,
    /// Every Work Item is closed, and the filter asks for the open ones only.
    Open,
    /// No Work Item satisfies the filter.
    Filter,
}

/// The comments of one Work Item, with its id, which the application does not build from the
/// address (LA10).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommentListView {
    /// The Work Item.
    pub wiid: WorkItemId,
    /// The page of its comments.
    pub page: ResultPage<CommentView>,
}

/// Item of the comment list of one Work Item, `ResultPage<CommentView>`
/// (FR-CMT-002).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommentView {
    /// The comment (FR-CMT-002).
    pub comment: Comment,
    /// The author (FR-CMT-011, FR-CMT-013, FR-IDN-026).
    pub author: UserRef,
    /// The caller is the author and holds `member` or `owner`; or holds `owner`; or is an
    /// administrator (LA29; FR-CMT-006, FR-CMT-007, FR-CMT-010).
    pub can_edit: bool,
    /// The caller is the author and holds `member` or `owner`; or holds `owner`; or is an
    /// administrator (LA29; FR-CMT-006, FR-CMT-007, FR-CMT-010).
    pub can_delete: bool,
}

/// Everything the WEBSITE's Work Item page shows but its children, which are the list of
/// [`WorkItemRowView`] filtered by `parent`, and its activity ([`WorkItemActivityView`])
/// (FR-WI-002, FR-WI-009, FR-AUD-010).
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "the flags are the fields of business-outputs.md (LA28, LA29)"
)]
pub struct WorkItemPageView {
    /// The Work Item as the drawer shows it (FR-KBN-073 to FR-KBN-075).
    pub panel: WorkItemPanelView,
    /// The assignee has a photo, as [`WorkItemRowView::assignee_has_photo`] (FR-IDN-006).
    pub assignee_has_photo: bool,
    /// As [`WorkItemRowView::overdue`] (FR-PLT-005).
    pub overdue: bool,
    /// Its kind admits children (BR-WI-014, FR-VIEW-076).
    pub admits_children: bool,
    /// `can_write`, the Work Item is open and its kind admits children (LA29; FR-VIEW-076,
    /// FR-CLS-002).
    pub can_add_child: bool,
    /// Its kind may block other Work Items, whatever the rights of the caller (FR-WI-009,
    /// FR-VIEW-077).
    pub may_block: bool,
    /// The Issues that block it, in ascending id (FR-WI-009, FR-WI-017).
    pub blocked_by: Vec<WorkItemRowView>,
    /// The Work Items it blocks, in ascending id (FR-WI-009, FR-WI-017).
    pub blocks: Vec<WorkItemRowView>,
    /// Its `create` entry; `None` when the audit log has none (FR-AUD-002).
    pub created: Option<AuditEntryView<ProjectAuditEntity>>,
    /// The newest `workitem` entry of the Work Item, the `create` entry when nothing changed
    /// since; `None` when the audit log has none (FR-AUD-002).
    pub updated: Option<AuditEntryView<ProjectAuditEntity>>,
}

/// One page of the activity of a Work Item: its comments and the audit entries of the Work Item
/// itself, merged by date (FR-CMT-002, FR-AUD-010).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkItemActivityView {
    /// The page, oldest first by default and for `asc`, newest first for `desc` (web-api.md W3);
    /// `total` counts what [`ActivityInput::show`] selects.
    pub page: ResultPage<ActivityItem>,
    /// The comments of the Work Item, whatever `show`.
    pub comments: u32,
    /// The audit entries of the Work Item, whatever `show`.
    pub changes: u32,
    /// The comments and the audit entries together, whatever `show` (FR-VIEW-081).
    pub all: u32,
    /// The names of what the entries of the page refer to.
    pub names: ActivityNames,
}

/// One item of the activity of a Work Item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActivityItem {
    /// A comment, as the comment list has it (FR-CMT-002).
    Comment(CommentView),
    /// An audit entry of the Work Item, with its actor (FR-AUD-010).
    Change(AuditEntryView<ProjectAuditEntity>),
}

/// What the items of an activity page refer to and still exists, each list in ascending id and
/// without repetition. An id an entry names and no list has no longer exists; it is shown as
/// `#<id>`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ActivityNames {
    /// The actors, the comment authors and the assignees of the changes (FR-IDN-026).
    pub users: Vec<UserRef>,
    /// Those of `users` who have a photo (FR-IDN-006).
    pub with_photo: Vec<UserId>,
    /// The tags of the `tags` changes.
    pub tags: Vec<Tag>,
    /// The Sprints of the `sprint` changes.
    pub sprints: Vec<SprintOption>,
    /// The Releases of the `release` changes.
    pub releases: Vec<ReleaseOption>,
    /// The Work Items of the `parent`, `blocked_by` and `blocks` changes.
    pub work_items: Vec<ParentTitle>,
    /// The boards of the `board_column` changes (FR-AUD-021).
    pub boards: Vec<BoardRef>,
    /// The columns of the `board_column` changes (FR-AUD-021).
    pub columns: Vec<ColumnName>,
}

/// A board column by what names it: its kind, and its tag when it is a tag column (FR-KBN-002,
/// FR-KBN-003).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnName {
    /// The column id.
    pub id: BoardColumnId,
    /// The column kind.
    pub kind: BoardColumnKind,
    /// The whole tag of a tag column; `None` for `open` and `closed`.
    pub tag: Option<Tag>,
}

// ---------------------------------------------------------------------------------------------
// Sprints and Releases
// ---------------------------------------------------------------------------------------------

/// Item of the Sprint list, [`SprintListView`] (FR-SPR-002).
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "the flags are the fields of business-outputs.md (LA28, LA29)"
)]
pub struct SprintView {
    /// The Sprint (FR-SPR-002).
    pub sprint: Sprint,
    /// `can_write`, and the Sprint is not `closed` (LA29; FR-SPR-022, FR-SPR-023).
    pub can_edit: bool,
    /// `can_write`, and the Sprint is `planned` (LA29; FR-SPR-007).
    pub can_activate: bool,
    /// `can_write`, and the Sprint is `active` (LA29; FR-SPR-007).
    pub can_close: bool,
    /// `can_write`, and the Sprint is not `closed` (LA29; FR-SPR-022, FR-SPR-023).
    pub can_delete: bool,
}

/// Item of the Release list, [`ReleaseListView`] (FR-REL-002).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseView {
    /// The Release (FR-REL-002).
    pub release: Release,
    /// `can_write`, and the Release is unreleased (LA29; FR-REL-013, FR-REL-019, FR-REL-020).
    pub can_edit: bool,
    /// `can_write`, and the Release is unreleased (LA29; FR-REL-013, FR-REL-019, FR-REL-020).
    pub can_release: bool,
    /// `can_write`, and the Release is unreleased (LA29; FR-REL-013, FR-REL-019, FR-REL-020).
    pub can_delete: bool,
}

/// The Sprint list: one page under the filter, the filter as applied, and the counts of its state
/// selector (FR-SPR-002, FR-SPR-038).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SprintListView {
    /// The page, in id order (web-api.md W3).
    pub page: ResultPage<SprintView>,
    /// The state applied; `None` for every state.
    pub state: Option<SprintState>,
    /// The free text applied, trimmed; `None` without one.
    pub search: Option<String>,
    /// The `planned` Sprints under the filter without its state.
    pub planned: u32,
    /// The `active` Sprints under the filter without its state.
    pub active: u32,
    /// The `closed` Sprints under the filter without its state.
    pub closed: u32,
    /// The Sprints under the filter without its state: the three counts together.
    pub all: u32,
    /// Why the page has no Sprint; `None` when it has some.
    pub empty: Option<EmptyPlanningList>,
}

/// The Release list, as [`SprintListView`] (FR-REL-002, FR-REL-031).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseListView {
    /// The page, in id order (web-api.md W3).
    pub page: ResultPage<ReleaseView>,
    /// The state applied; `None` for every state.
    pub state: Option<ReleaseState>,
    /// The free text applied, trimmed; `None` without one.
    pub search: Option<String>,
    /// The unreleased Releases under the filter without its state.
    pub unreleased: u32,
    /// The released Releases under the filter without its state.
    pub released: u32,
    /// The Releases under the filter without its state: both counts together.
    pub all: u32,
    /// Why the page has no Release; `None` when it has some.
    pub empty: Option<EmptyPlanningList>,
}

/// The tag list, as [`SprintListView`], with the type in the place of the state (FR-TAG-001,
/// FR-TAG-022, BR-TAG-004).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagListView {
    /// The page, by `name` and then by `value`, a simple tag before the scoped ones of its name
    /// (FR-TAG-022).
    pub page: ResultPage<Tag>,
    /// The type applied; `None` for every type.
    pub tag_type: Option<TagType>,
    /// The free text applied, trimmed; `None` without one.
    pub search: Option<String>,
    /// The simple tags under the filter without its type.
    pub simple: u32,
    /// The scoped tags under the filter without its type.
    pub scoped: u32,
    /// The tags under the filter without its type: both counts together.
    pub all: u32,
    /// Why the page has no tag; `None` when it has some.
    pub empty: Option<EmptyPlanningList>,
}

/// The member list, as [`SprintListView`], with the role in the place of the state (FR-ACC-027,
/// FR-ACC-028, BR-ACC-004).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberListView {
    /// The page, by name to display, letter case and accents ignored (FR-ACC-028).
    pub page: ResultPage<ProjectMember>,
    /// The role applied; `None` for every role.
    pub role: Option<Role>,
    /// The free text applied, trimmed; `None` without one.
    pub search: Option<String>,
    /// The members with the role `owner` under the filter without its role.
    pub owner: u32,
    /// The members with the role `member` under the filter without its role.
    pub member: u32,
    /// The members with the role `viewer` under the filter without its role.
    pub viewer: u32,
    /// The members under the filter without its role: the three counts together.
    pub all: u32,
    /// Why the page has no member; `None` when it has some.
    pub empty: Option<EmptyPlanningList>,
}

/// Why a page of the Sprint, the Release, the tag, the member, the board, the user, the project, the
/// administered project or an audit list has no item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmptyPlanningList {
    /// The list has no filter and there is none: in the project, in the platform for the
    /// administered projects, the users and the central audit log, or among those that the caller can
    /// read for the projects.
    Project,
    /// Any other empty page: none satisfies the filter, or the page is beyond the list.
    Filter,
}

/// Every Sprint and every Release of the project, unpaged, for the Sprint and Release filters
/// of the Work Item list, the boards and the Gantt chart (FR-VIEW-006, FR-KBN-018; the
/// `sprint` and `release` parameters of web-api.md Resource map).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilterOptions {
    /// Every Sprint of the project (FR-VIEW-006, FR-KBN-018).
    pub sprints: Vec<SprintOption>,
    /// Every Release of the project (FR-VIEW-006, FR-KBN-018).
    pub releases: Vec<ReleaseOption>,
    /// Every user assigned to at least one Work Item of the project, whatever their current role
    /// or state, former members included, ordered by name to display compared in lower case (a
    /// user without one as `User #<id>`), ties by id (FR-VIEW-034, FR-KBN-032, FR-WI-033).
    pub assignees: Vec<UserRef>,
}

/// The users who may be assigned to a Work Item of the project: its members holding `owner` or
/// `member` (FR-WI-030), for the assignee form and the create form of the WEBSITE, ordered as
/// [`FilterOptions::assignees`] (business-outputs.md, Sprints and Releases).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssigneeOptions {
    /// The assignable members (FR-WI-028, FR-WI-030, FR-WI-038).
    pub members: Vec<UserRef>,
}

/// What the create dialog of a Work Item offers (FR-VIEW-063, FR-VIEW-076).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreationOptions {
    /// The project of the new Work Item.
    pub project: ProjectName,
    /// The parent asked for, which admits children; `None` without one.
    pub parent: Option<WorkItemId>,
    /// The kinds of the new Work Item, in FR-WI-001 order: those that the parent admits
    /// (BR-WI-014), or all of them without one.
    pub kinds: Vec<WorkItemKind>,
    /// Every Sprint of the project (FR-WI-018).
    pub sprints: Vec<SprintOption>,
    /// Every Release of the project (FR-WI-019).
    pub releases: Vec<ReleaseOption>,
    /// Who may be assigned, as [`AssigneeOptions::members`] (FR-WI-038).
    pub assignees: Vec<UserRef>,
}

/// The column of a board from which a Work Item is created, and what may be created there
/// (FR-KBN-042).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreationColumn {
    /// The column, as the board list gives it.
    pub column: BoardColumnSummary,
    /// The kinds of the new Work Item, in FR-WI-001 order (FR-WI-005).
    pub kinds: Vec<WorkItemKind>,
}

/// Every tag of the project, unpaged, for the "Apply a tag" control of the Work Item detail and
/// the bulk edit (FR-TAG-005). The tag list page is paged instead; the board forms take
/// [`BoardTagOptions`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagOptions {
    /// Every tag of the project (FR-TAG-005).
    pub tags: Vec<Tag>,
}

/// The Sprints and Releases that a bulk edit offers (FR-VIEW-095).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BulkEditOptions {
    /// Every Sprint of the project that is not closed (FR-SPR-020).
    pub sprints: Vec<SprintOption>,
    /// Every Release of the project that is not released (FR-REL-015).
    pub releases: Vec<ReleaseOption>,
}

/// What a bulk edit admits for Work Items of the kinds given, all together (FR-VIEW-096).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BulkEditFields {
    /// A Sprint: every kind may join one (FR-SPR-011).
    pub sprint: bool,
    /// A Release: every kind may join one (FR-REL-007).
    pub release: bool,
    /// A parent (BR-WI-014, BR-WI-016).
    pub parent: BulkEditParents,
}

/// The parents that Work Items of several kinds can share (BR-WI-014).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BulkEditParents {
    /// These kinds, at least one, in FR-WI-001 order.
    Kinds(Vec<WorkItemKind>),
    /// None: one of the kinds never has a parent (BR-WI-016).
    Never,
    /// None: each kind may have a parent, but no kind is allowed for all of them.
    NoneInCommon,
}

/// What a new blocking link says of the Work Item it is added from (FR-VIEW-078).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkRole {
    /// It is blocked by the Issue chosen.
    BlockedBy,
    /// It, an Issue, blocks the Work Item chosen.
    Blocks,
}

impl LinkRole {
    /// The literal of the role.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::BlockedBy => "blocked_by",
            Self::Blocks => "blocks",
        }
    }

    /// The role of a literal; `None` for any other text.
    #[must_use]
    pub fn from_literal(text: &str) -> Option<Self> {
        [Self::BlockedBy, Self::Blocks]
            .into_iter()
            .find(|role| role.as_str() == text)
    }
}

/// The Work Items that a search found among those that may be chosen: for a blocking link
/// (FR-VIEW-078) or as the parent of a bulk edit (FR-VIEW-095).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorkItemCandidates {
    /// The first 20, in ascending id.
    pub items: Vec<WorkItem>,
    /// More match.
    pub more: bool,
}

/// One Sprint option of a filter (FR-VIEW-006, FR-KBN-018).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SprintOption {
    /// The Sprint id, the filter value.
    pub id: SprintId,
    /// The Sprint name, the option label (FR-SPR-024).
    pub name: Name200,
}

/// One Release option of a filter (FR-VIEW-006, FR-KBN-018).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseOption {
    /// The Release id, the filter value.
    pub id: ReleaseId,
    /// The Release name, the option label (FR-REL-021).
    pub name: Name200,
}

// ---------------------------------------------------------------------------------------------
// Board read
// ---------------------------------------------------------------------------------------------

/// A card page read of a column (FR-KBN-050, FR-PLT-033; business-outputs.md Board read).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnCardsView {
    /// The cards of the interval, in card order; `total` is the column's count under the filter.
    pub page: ResultPage<BoardCardView>,
    /// The applied filter, for every URL of the cards and of the next page (FR-KBN-034).
    pub filter: AppliedFilter,
    /// The caller may move and reorder cards, as [`BoardView::can_move`].
    pub can_move: bool,
}

/// Where the cards of one Work Item are on a board, under a filter, and what every column of the
/// board then counts: what the board shows after a move of the card (FR-KBN-004…006, FR-KBN-019,
/// FR-KBN-034, FR-KBN-035, FR-KBN-037, BR-KBN-003).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardPlacesView {
    /// Every column of the board, in board order.
    pub columns: Vec<CardColumnView>,
    /// The card, the same in each column that shows it; `None` when none does.
    pub card: Option<BoardCardView>,
    /// The applied filter, for the tag links of the card (FR-KBN-041).
    pub filter: AppliedFilter,
    /// The caller may move and reorder cards, as [`BoardView::can_move`].
    pub can_move: bool,
}

/// One column of a [`CardPlacesView`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardColumnView {
    /// The column id.
    pub id: BoardColumnId,
    /// The column kind.
    pub kind: BoardColumnKind,
    /// As [`BoardColumnView::count`].
    pub count: u32,
    /// As [`BoardColumnView::wip_limit`].
    pub wip_limit: Option<WipLimit>,
    /// As [`BoardColumnView::wip_exceeded`].
    pub wip_exceeded: bool,
    /// The place of the card in the column; `None` when the column does not show it.
    pub place: Option<CardPlace>,
}

/// The place of a card in the order of a column under a filter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CardPlace {
    /// The card right before it, by `wiid`; `None` when it is the first one.
    pub after: Option<WorkItemId>,
}

/// The board read.
///
/// The board `id` and the column `id`s are the move and reorder targets; the template builds
/// the move and order URLs of the WEBSITE route map from them (UC-KBN-001, FR-KBN-015; W7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardView {
    /// The board id, a move and reorder target (UC-KBN-001, FR-KBN-015; W7).
    pub id: BoardId,
    /// The board name, 1 to 200 characters (FR-KBN-022).
    pub name: Name200,
    /// In board order: `open`, the tag columns by position, `closed` (FR-KBN-002, FR-KBN-023).
    pub columns: Vec<BoardColumnView>,
    /// `can_write` (LA29; FR-KBN-015, FR-KBN-043, UC-KBN-001).
    pub can_move: bool,
    /// The applied filter, for the filter bar and every URL of the page (FR-KBN-034,
    /// FR-VIEW-047, FR-VIEW-048).
    pub filter: AppliedFilter,
    /// The board switcher of the page (FR-KBN-053, FR-KBN-054, FR-KBN-058).
    pub switcher: BoardSwitcher,
}

/// One column of the board read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardColumnView {
    /// The column id, a move and reorder target (UC-KBN-001, FR-KBN-015; W7).
    pub id: BoardColumnId,
    /// The column kind (FR-KBN-002, FR-KBN-003).
    pub kind: BoardColumnKind,
    /// The tag that defines a tag column; `None` for `open` and `closed` (FR-KBN-003).
    pub tag: Option<Tag>,
    /// The column's cards under the filter, every page counted (FR-KBN-035).
    pub count: u32,
    /// The tag column's WIP limit; `None` without one and for `open` and `closed`
    /// (FR-KBN-036, FR-KBN-037).
    pub wip_limit: Option<WipLimit>,
    /// `count` > `wip_limit`; `false` without a limit (FR-KBN-037).
    pub wip_exceeded: bool,
    /// `can_write`, and the column is not `closed`: a Work Item may be created from the column
    /// (LA29; FR-KBN-042).
    pub can_create: bool,
    /// The caller may configure the board, and this is a tag column: its place, its WIP limit and
    /// its removal (LA29; FR-KBN-016, FR-KBN-036, FR-KBN-047, FR-KBN-049).
    pub can_configure: bool,
    /// The column's first page in card order, under the filter; `total` = `count`. A
    /// following page is a `ResultPage<BoardCardView>` alone (FR-KBN-004…006, FR-KBN-015,
    /// FR-KBN-034; web-api.md Board column pages).
    pub cards: ResultPage<BoardCardView>,
}

/// The board switcher of a board page (FR-KBN-053, FR-KBN-054, FR-KBN-058;
/// business-outputs.md Board read). The WEBSITE marks the current board.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BoardSwitcher {
    /// The first 200 boards of the project (of those whose name contains the search, when
    /// given), ordered by `name` after `str::to_lowercase`, ties by id (FR-KBN-053, FR-KBN-054).
    pub boards: Vec<BoardRef>,
    /// True when other boards match beyond the first 200 (FR-KBN-054).
    pub more: bool,
    /// The recent boards given that still name a board of the project, in the given order, at
    /// most [`RECENT_BOARDS`]; empty with a search, and unless the project has more than 10 boards
    /// (FR-KBN-058).
    pub recent: Vec<BoardRef>,
}

/// The most recent boards the switcher lists (FR-KBN-058).
pub const RECENT_BOARDS: usize = 4;

/// A board as the switcher lists it (FR-KBN-053).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardRef {
    /// The board id.
    pub id: BoardId,
    /// The board name (FR-KBN-022).
    pub name: Name200,
}

/// The remembered board of a project, validated for the caller: the board and its filter
/// resolved in lenient mode, each stale or invalid token dropped (FR-KBN-061, FR-KBN-063;
/// security.md Remembered-board cookie).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RememberedBoard {
    /// The board, a board of the project.
    pub board: BoardId,
    /// The filter, in canonical order, without the dropped tokens.
    pub filter: AppliedFilter,
}

/// A board's configuration: its columns in board order, each tag column with its whole tag
/// (FR-KBN-027; business-outputs.md Board read, W13). The output of the board list, of board
/// creation and of a board configuration change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardSummary {
    /// The board id.
    pub id: BoardId,
    /// The board name, 1 to 200 characters (FR-KBN-022).
    pub name: Name200,
    /// In board order: `open`, the tag columns by position, `closed` (FR-KBN-002, FR-KBN-023,
    /// FR-KBN-027).
    pub columns: Vec<BoardColumnSummary>,
}

/// The list of the boards of a project, under its free text (FR-KBN-001, FR-KBN-085).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardListView {
    /// The page, by name ignoring letter case, equal names by id: the order of the board switcher
    /// (FR-KBN-053).
    pub page: ResultPage<BoardSummary>,
    /// The free text applied, trimmed; `None` without one.
    pub search: Option<String>,
    /// Why the page has no board; `None` when it has some.
    pub empty: Option<EmptyPlanningList>,
}

/// One column of a [`BoardSummary`], and of the `columns` of `KBN_SOURCE_AMBIGUOUS`
/// (FR-KBN-027, FR-KBN-030).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardColumnSummary {
    /// The column id.
    pub id: BoardColumnId,
    /// The column kind (FR-KBN-002, FR-KBN-003).
    pub kind: BoardColumnKind,
    /// The whole tag of a tag column; `None` for `open` and `closed` (FR-KBN-027, BR-KBN-001).
    pub tag: Option<Tag>,
    /// The tag column's WIP limit; `None` without one and for `open` and `closed`
    /// (FR-KBN-036, FR-KBN-037).
    pub wip_limit: Option<WipLimit>,
    /// The column's unfiltered card count exceeds `wip_limit`; `false` without a limit
    /// (FR-KBN-037; W22).
    pub wip_exceeded: bool,
}

/// One card of a board column (FR-KBN-040).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardCardView {
    /// The Work Item of the card (FR-KBN-004…006).
    pub item: WorkItem,
    /// The assignee of the Work Item; `None` without one (FR-KBN-040, FR-WI-037).
    pub assignee: Option<UserRef>,
    /// The assignee has a photo, shown from `/users/{id}/photo`; otherwise a placeholder
    /// (FR-KBN-040, FR-IDN-006). `false` without an assignee.
    pub assignee_has_photo: bool,
    /// Every tag of the Work Item, including those of other columns (FR-KBN-005, FR-KBN-019).
    pub tags: Vec<Tag>,
    /// The Work Item's Sprint, by id and name (FR-KBN-040).
    pub sprint: Option<SprintOption>,
    /// The Work Item's Release, by id and name (FR-KBN-040).
    pub release: Option<ReleaseOption>,
    /// `planend` is earlier than the current UTC date and the Work Item is open (FR-KBN-040,
    /// FR-PLT-005).
    pub overdue: bool,
    /// The number of open Issues that block the Work Item; 0 shows no indicator (FR-KBN-040,
    /// FR-WI-009).
    pub open_blockers: u32,
    /// `(closed, total)` of the Work Item's direct children; `None` without children
    /// (FR-KBN-040).
    pub children: Option<(u32, u32)>,
}

// ---------------------------------------------------------------------------------------------
// Work Item filter
// ---------------------------------------------------------------------------------------------
//
// The filter of the Work Item list and the board reads (FR-VIEW-035…048, FR-KBN-034;
// business-outputs.md Work Item filter; web-api.md W21). The input is the decoded query pairs;
// the output is the filter as applied, resolved and in canonical order.

/// How the business layer treats a filter that breaks a rule (business-outputs.md Work Item
/// filter, Mode).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FilterMode {
    /// A filter given in a request: the first failing step refuses (FR-VIEW-036…045).
    Request,
    /// A filter restored from the remembered board: a failing token is dropped, the others
    /// kept; never refuses (FR-KBN-063).
    Remembered,
}

/// The view a filter applies to (FR-VIEW-042).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FilterView {
    /// The Work Item list: every field, `state` included.
    List,
    /// A Kanban board: every field but `state` (FR-KBN-034).
    Board,
}

/// A field of the filter, in the canonical order (web-api.md Work Item filter, Canonical form).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FilterField {
    /// `assignee` (FR-WI-027).
    Assignee,
    /// `tag` (FR-TAG-005).
    Tag,
    /// `sprint` (FR-WI-018).
    Sprint,
    /// `release` (FR-WI-019).
    Release,
    /// `kind` (FR-WI-001).
    Kind,
    /// `parent` (FR-WI-015).
    Parent,
    /// `state`, on the Work Item list only (FR-VIEW-042).
    State,
}

impl FilterField {
    /// Every field, in the canonical order.
    pub const ALL: [Self; 7] = [
        Self::Assignee,
        Self::Tag,
        Self::Sprint,
        Self::Release,
        Self::Kind,
        Self::Parent,
        Self::State,
    ];

    /// The field's name, as its key carries it (`assignee`, `not[tag]`, …).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Assignee => "assignee",
            Self::Tag => "tag",
            Self::Sprint => "sprint",
            Self::Release => "release",
            Self::Kind => "kind",
            Self::Parent => "parent",
            Self::State => "state",
        }
    }

    /// The field named `name`, exact and lower case.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.as_str() == name)
    }

    /// The operators the field takes, in the canonical order (Filter tokens table).
    #[must_use]
    pub const fn operators(self) -> &'static [FilterOp] {
        match self {
            Self::Assignee | Self::Tag | Self::Kind => {
                &[FilterOp::Is, FilterOp::IsNot, FilterOp::IsOneOf]
            }
            Self::Sprint | Self::Release | Self::Parent => &[FilterOp::Is, FilterOp::IsNot],
            Self::State => &[FilterOp::Is],
        }
    }

    /// Whether the field takes one value only with `op` (FR-VIEW-038, FR-VIEW-042).
    #[must_use]
    pub const fn takes_one(self, op: FilterOp) -> bool {
        match op {
            FilterOp::Is => !matches!(self, Self::Tag | Self::Kind),
            FilterOp::IsNot => matches!(self, Self::Sprint | Self::Release | Self::Parent),
            FilterOp::IsOneOf => false,
        }
    }

    /// The special values the field takes, in the order of the Values table.
    #[must_use]
    pub const fn special_values(self) -> &'static [SpecialValue] {
        match self {
            Self::Assignee => &[SpecialValue::None, SpecialValue::Any, SpecialValue::Me],
            Self::Tag | Self::Parent => &[SpecialValue::None, SpecialValue::Any],
            Self::Sprint => &[SpecialValue::None, SpecialValue::Any, SpecialValue::Current],
            Self::Release => &[
                SpecialValue::None,
                SpecialValue::Any,
                SpecialValue::Unreleased,
                SpecialValue::Released,
            ],
            Self::Kind | Self::State => &[],
        }
    }
}

/// An operator of a token (FR-VIEW-037), in the canonical order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FilterOp {
    /// `=`, "is": key `<field>`.
    Is,
    /// `!=`, "is not one of": key `not[<field>]`.
    IsNot,
    /// `||`, "is one of": key `or[<field>]`.
    IsOneOf,
}

impl FilterOp {
    /// The key of `field` under this operator, in its canonical, unencoded form (`tag`,
    /// `not[tag]`, `or[tag]`).
    #[must_use]
    pub fn key(self, field: FilterField) -> String {
        match self {
            Self::Is => field.as_str().to_owned(),
            Self::IsNot => format!("not[{}]", field.as_str()),
            Self::IsOneOf => format!("or[{}]", field.as_str()),
        }
    }

    /// The operator's symbol: `=`, `!=` or `||` (FR-VIEW-047).
    #[must_use]
    pub const fn symbol(self) -> &'static str {
        match self {
            Self::Is => "=",
            Self::IsNot => "!=",
            Self::IsOneOf => "||",
        }
    }

    /// The suggestion parameter value of the operator: `eq`, `not` or `or` (web-api.md WEBSITE
    /// routes, `/projects/{p}/filter-values`).
    #[must_use]
    pub const fn as_param(self) -> &'static str {
        match self {
            Self::Is => "eq",
            Self::IsNot => "not",
            Self::IsOneOf => "or",
        }
    }
}

/// A special value (FR-VIEW-039), written exactly as given, letter case included.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SpecialValue {
    /// The field is empty.
    None,
    /// The field is set.
    Any,
    /// The user who makes the request.
    Me,
    /// The `active` Sprint of the project.
    Current,
    /// Any Release of the project that is not released.
    Unreleased,
    /// Any Release of the project that is released.
    Released,
}

impl SpecialValue {
    /// Every special value.
    pub const ALL: [Self; 6] = [
        Self::None,
        Self::Any,
        Self::Me,
        Self::Current,
        Self::Unreleased,
        Self::Released,
    ];

    /// The literal (`None`, `Any`, `Me`, `Current`, `Unreleased`, `Released`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Any => "Any",
            Self::Me => "Me",
            Self::Current => "Current",
            Self::Unreleased => "Unreleased",
            Self::Released => "Released",
        }
    }

    /// Whether it must be the only value of its key: `None` and `Any` (FR-VIEW-039).
    #[must_use]
    pub const fn stands_alone(self) -> bool {
        matches!(self, Self::None | Self::Any)
    }

    /// The special value written exactly `text`, letter case included.
    #[must_use]
    pub fn from_literal(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|v| v.as_str() == text)
    }
}

/// The state value of the `state` field (FR-VIEW-042).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum WorkItemState {
    /// `open`: `closeddt` empty.
    Open,
    /// `closed`: `closeddt` set.
    Closed,
}

impl WorkItemState {
    /// The literal: `open` or `closed`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Closed => "closed",
        }
    }

    /// The state written exactly `text`, letter case included.
    #[must_use]
    pub fn from_literal(text: &str) -> Option<Self> {
        [Self::Open, Self::Closed]
            .into_iter()
            .find(|state| state.as_str() == text)
    }
}

/// A value of an applied token, resolved (business-outputs.md Work Item filter, Resolve).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FilterValue {
    /// A special value; `Me` and `Current` are kept as such in the output.
    Special(SpecialValue),
    /// A user, whatever their role or state (FR-VIEW-040).
    User(UserRef),
    /// A tag of the project.
    Tag(Tag),
    /// A Sprint of the project.
    Sprint(SprintOption),
    /// A Release of the project.
    Release(ReleaseOption),
    /// A Work Item type.
    Kind(WorkItemKind),
    /// A Work Item of the project (`parent`).
    WorkItem(WorkItemId),
    /// A state.
    State(WorkItemState),
}

/// One applied token: a field, an operator and its values, de-duplicated and in canonical
/// order (FR-VIEW-035, FR-VIEW-048).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppliedToken {
    /// The field.
    pub field: FilterField,
    /// The operator.
    pub op: FilterOp,
    /// The values, special values first, then entities in canonical order.
    pub values: Vec<FilterValue>,
}

/// The filter as applied, in canonical order (FR-VIEW-048): the tokens, then the free text.
/// No token and no free text: no filter.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AppliedFilter {
    /// The tokens, by field then operator (web-api.md Work Item filter, Canonical form).
    pub tokens: Vec<AppliedToken>,
    /// The free text, trimmed; `None` when absent (FR-VIEW-041).
    pub search: Option<String>,
}

impl AppliedFilter {
    /// True when the filter holds no token and no free text.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.tokens.is_empty() && self.search.is_none()
    }

    /// Where the value `tag` of the key `tag` `=` goes when it is added to the filter, in the
    /// canonical order (FR-VIEW-048, FR-KBN-041): right before the value at (token, value), a
    /// token past the last one, or a value past the last of its token, being the end. `None` when
    /// the filter already holds it.
    #[must_use]
    pub fn place_of_tag(&self, tag: &Tag) -> Option<(usize, usize)> {
        let key = (FilterField::Tag, FilterOp::Is);
        let at = self
            .tokens
            .partition_point(|token| (token.field, token.op) < key);
        let Some(token) = self
            .tokens
            .get(at)
            .filter(|token| (token.field, token.op) == key)
        else {
            return Some((at, 0));
        };
        let held = |value: &FilterValue| matches!(value, FilterValue::Tag(t) if t.id == tag.id);
        if token.values.iter().any(held) {
            return None;
        }
        // The special values come first.
        let before = |value: &FilterValue| match value {
            FilterValue::Tag(other) => other.cmp_written(tag).is_lt(),
            _ => true,
        };
        Some((at, token.values.partition_point(before)))
    }
}

/// The suggestions of the filter bar (FR-VIEW-047; business-outputs.md Work Item filter):
/// without a field, the fields of the view; with a field, its operators; with a field and an
/// operator, its values.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FilterSuggestions {
    /// The field asked for, as read; `None` without one.
    pub field: Option<FilterField>,
    /// The operator asked for of `field`, as read; `None` without one.
    pub op: Option<FilterOp>,
    /// The fields of the view, in table order.
    pub fields: Vec<FilterField>,
    /// The operators of the field.
    pub ops: Vec<FilterOp>,
    /// The values: special values first, then the first 20 entities whose label contains the
    /// text typed.
    pub values: Vec<FilterValue>,
    /// The values of a field that takes only one with the operator: choosing one replaces the
    /// others of the same key (FR-VIEW-038). `None` and `Any` always do (FR-VIEW-039,
    /// [`FilterSuggestions::replaces`]).
    pub single: bool,
    /// True when a 21st entity matches.
    pub more: bool,
}

impl FilterSuggestions {
    /// Whether the suggested `value`, once chosen, replaces the other values of its key: the
    /// operator takes one value, or the value stands alone (FR-VIEW-038, FR-VIEW-039).
    #[must_use]
    pub const fn replaces(&self, value: &FilterValue) -> bool {
        self.single || matches!(value, FilterValue::Special(special) if special.stands_alone())
    }
}

// ---------------------------------------------------------------------------------------------
// Gantt view model
// ---------------------------------------------------------------------------------------------
//
// Built by the Views unit. Every position (`u32`) is a whole number of UTC calendar days from
// `GanttAxis::start` (offset 0); a date-time contributes its UTC date; the current UTC date
// comes from the business clock (FR-PLT-005, FR-VIEW-010). The presentation layer only scales
// offsets to pixels (business-outputs.md, Gantt view model).

/// The Gantt view model (FR-VIEW-006, FR-VIEW-007, FR-VIEW-008, FR-VIEW-016, FR-VIEW-018).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GanttView {
    /// The Sprint filter applied (FR-VIEW-006).
    pub sprint: Option<SprintId>,
    /// The Release filter applied (FR-VIEW-006).
    pub release: Option<ReleaseId>,
    /// Set when at least one row, Sprint or Release is drawn; `None` when nothing is drawn,
    /// and the page shows "Nothing to show for these filters" and no axis
    /// (FR-VIEW-016, FR-VIEW-018).
    pub axis: Option<GanttAxis>,
    /// One row per Work Item selected by the Sprint and Release filters that has at least one
    /// bar or marker, by ascending `id`; no row for any other (FR-VIEW-006, FR-VIEW-015).
    pub rows: Vec<GanttRow>,
    /// Every Sprint, `startdt` to `enddt`, whatever the filters (FR-VIEW-007, FR-VIEW-017).
    pub sprints: Vec<GanttSprint>,
    /// Every Release with `plandt` or `releaseddt` set, whatever the filters
    /// (FR-VIEW-008, FR-VIEW-009, FR-VIEW-017).
    pub releases: Vec<GanttRelease>,
}

/// The Gantt axis (FR-VIEW-016).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GanttAxis {
    /// The earliest drawn date, offset 0 (FR-VIEW-016).
    pub start: UtcDate,
    /// The number of days from `start` to the latest drawn date, both included; an open
    /// history bar draws the current UTC date (FR-VIEW-016).
    pub days: u32,
    /// For each first day of a month within the axis, its offset and date (FR-VIEW-016).
    pub month_labels: Vec<GanttLabel>,
}

/// A month label of the Gantt axis (FR-VIEW-016).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GanttLabel {
    /// The offset of the first day of the month from the axis start (FR-VIEW-016).
    pub day: u32,
    /// The first day of the month, written `YYYY-MM-DD` by the presentation layer
    /// (FR-VIEW-016; LA31).
    pub date: UtcDate,
}

/// A Gantt bar: `from` ≤ `to` (FR-VIEW-014, FR-WI-014).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GanttSpan {
    /// The offset of the earlier of the two dates (FR-VIEW-014, FR-WI-014).
    pub from: u32,
    /// The offset of the later of the two dates (FR-VIEW-014, FR-WI-014).
    pub to: u32,
    /// True when the UTC date of the field that starts the bar is after the UTC date of the
    /// field that ends it; on the same date the bar is a normal one-day bar
    /// (FR-VIEW-014, FR-WI-014).
    pub inverted: bool,
}

/// One row of the Gantt chart; the presentation layer writes the label `#<id> <title>`
/// (FR-VIEW-006, FR-VIEW-015).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GanttRow {
    /// The Work Item id (FR-VIEW-006).
    pub wiid: WorkItemId,
    /// The Work Item title (FR-VIEW-006).
    pub title: Title,
    /// `planstart` to `planend`, when both are set (FR-VIEW-004, FR-VIEW-014).
    pub plan: Option<GanttSpan>,
    /// The date of the one of `planstart` and `planend` that is set, when exactly one is
    /// (FR-VIEW-011).
    pub plan_marker: Option<u32>,
    /// Open with `starteddt`: `starteddt` to the current UTC date, `open = true`
    /// (FR-VIEW-012, FR-VIEW-014); closed with `starteddt`: `starteddt` to `closeddt`,
    /// `open = false` (FR-VIEW-005, FR-VIEW-014); without `starteddt`: `None`
    /// (FR-VIEW-012, FR-VIEW-013).
    pub history: Option<GanttHistory>,
    /// The date of `closeddt`, when closed without `starteddt` (FR-VIEW-013).
    pub close_marker: Option<u32>,
}

/// The history bar of a Gantt row (FR-VIEW-005, FR-VIEW-012, FR-VIEW-014).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GanttHistory {
    /// The bar (FR-VIEW-005, FR-VIEW-012, FR-VIEW-014).
    pub span: GanttSpan,
    /// True when the Work Item is open and the bar ends at the current UTC date
    /// (FR-VIEW-012).
    pub open: bool,
}

/// A Sprint drawn on the Gantt chart, `startdt` to `enddt` (FR-VIEW-007, FR-VIEW-017).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GanttSprint {
    /// The Sprint id (FR-VIEW-007).
    pub id: SprintId,
    /// The Sprint name, the label of the band (FR-VIEW-007; U, 2026-12-01).
    pub name: Name200,
    /// `startdt` to `enddt` (FR-VIEW-007).
    pub span: GanttSpan,
}

/// A Release drawn on the Gantt chart (FR-VIEW-008, FR-VIEW-009, FR-VIEW-017).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GanttRelease {
    /// The Release id (FR-VIEW-008, FR-VIEW-009).
    pub id: ReleaseId,
    /// The Release name, the label of its markers (FR-VIEW-008, FR-VIEW-009; U, 2026-12-01).
    pub name: Name200,
    /// The date of `plandt`, when set (FR-VIEW-008).
    pub planned: Option<u32>,
    /// The date of `releaseddt`, when set (FR-VIEW-009).
    pub released: Option<u32>,
}

// ---------------------------------------------------------------------------------------------
// Planning items
// ---------------------------------------------------------------------------------------------
//
// The Work Items assigned to a Sprint or a Release, for its item page, built by the Views unit
// (FR-SPR-030…037, FR-REL-027…030; business-outputs.md, Planning items).

/// What Work Items are assigned to: the subject of an item page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanningTarget {
    /// A Sprint.
    Sprint(SprintId),
    /// A Release.
    Release(ReleaseId),
}

/// Every Work Item assigned to a Sprint or a Release, unpaged, in the three groups of FR-SPR-030.
/// Each is in exactly one group, and each group is in ascending `id` (FR-SPR-032). The lengths
/// are the counts of the groups (FR-SPR-031).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlanningItems {
    /// "Unstarted": open, without an assignee.
    pub unstarted: Vec<PlanningItem>,
    /// "Ongoing": open, with an assignee, whatever their role or state (FR-WI-033).
    pub ongoing: Vec<PlanningItem>,
    /// "Completed": closed, with or without an assignee.
    pub completed: Vec<PlanningItem>,
    /// The open Work Items: those of the first two groups (FR-SPR-035).
    pub open: u32,
    /// The progress over the three groups; `None` without a Work Item (FR-SPR-034).
    pub progress: Option<Progress>,
}

/// A Work Item of [`PlanningItems`] or of [`OpenIssues`], with what its list shows of it
/// (FR-SPR-032, FR-VIEW-114).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanningItem {
    /// The Work Item id; the title links to the Work Item from it.
    pub id: WorkItemId,
    /// The kind.
    pub kind: WorkItemKind,
    /// The title.
    pub title: Title,
    /// The assignee; `None` when unassigned (FR-WI-037).
    pub assignee: Option<UserRef>,
}

// ---------------------------------------------------------------------------------------------
// Project overview
// ---------------------------------------------------------------------------------------------
//
// The blocks of the project Overview page, built by the Views unit from one read snapshot
// (FR-VIEW-019, FR-VIEW-106…121; business-outputs.md, Project overview).

/// The blocks of the project Overview page (FR-VIEW-106).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectOverview {
    /// The cards at the top, the same for every caller (FR-VIEW-116).
    pub totals: WorkItemTotals,
    /// "My work"; `None` when the block is not shown (FR-VIEW-110).
    pub my_work: Option<MyWork>,
    /// "Current Sprint".
    pub sprint: OverviewSprint,
    /// "Open Issues".
    pub issues: OpenIssues,
}

/// The totals of the Work Items of the project, of every kind (FR-VIEW-116…121).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorkItemTotals {
    /// The open Work Items (FR-VIEW-117).
    pub open: KindCounts,
    /// Those of `open` with an assignee (FR-SPR-030).
    pub ongoing: u32,
    /// Those of `open` that at least one open Issue blocks (FR-WI-009).
    pub blocked: u32,
    /// The closed Work Items (FR-VIEW-118).
    pub completed: KindCounts,
    /// `completed` among every Work Item; `None` without a Work Item.
    pub progress: Option<Progress>,
    /// The open Work Items in no Sprint, of `backlog_kinds` (FR-VIEW-119).
    pub backlog: KindCounts,
    /// The kinds that `backlog` counts, those that may join a Sprint (FR-SPR-011), for its link
    /// (FR-VIEW-121).
    pub backlog_kinds: Vec<WorkItemKind>,
    /// The average velocity; `None` without a closed Sprint (FR-VIEW-120).
    pub velocity: Option<Velocity>,
}

/// A number of Work Items and its division by kind (FR-VIEW-121).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KindCounts {
    /// The number of Work Items: the sum of the counts of `kinds`.
    pub total: u32,
    /// The kinds with at least one Work Item, in the order of FR-WI-001.
    pub kinds: Vec<KindCount>,
}

/// The Work Items of one kind in a [`KindCounts`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KindCount {
    /// The kind.
    pub kind: WorkItemKind,
    /// The number of Work Items, at least 1.
    pub count: u32,
    /// Where its slice of the circle starts, in thousandths: the sum of the lengths before it.
    pub start: u32,
    /// The length of its slice, in thousandths of the circle: no less than what can be seen and
    /// pointed at, and 1000 for a single kind.
    pub length: u32,
}

/// The average velocity over the last closed Sprints (FR-VIEW-120).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Velocity {
    /// Tenths of a closed Work Item per day, rounded half up.
    pub tenths: u32,
    /// The number of closed Sprints averaged, 1 to 5.
    pub sprints: u32,
}

/// The open Work Items, of every kind, assigned to the caller (FR-VIEW-107).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MyWork {
    /// The first 10, in the order of FR-VIEW-108 (FR-VIEW-109).
    pub rows: Vec<WorkItemRowView>,
    /// The number of all of them, not only of `rows`.
    pub total: u32,
    /// The number of all of them that are overdue, not only of `rows`.
    pub overdue: u32,
    /// The open Work Items without an assignee to offer instead; `Some` only when `total` is 0
    /// (FR-VIEW-110).
    pub unassigned: Option<UnassignedWork>,
}

/// Which open Work Items without an assignee an empty [`MyWork`] offers (FR-VIEW-110).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnassignedWork {
    /// Those of the `active` Sprint, which has at least one.
    CurrentSprint,
    /// Those of the project, which has at least one, none of them in the `active` Sprint.
    Project,
}

/// The "Current Sprint" block (FR-VIEW-111, FR-VIEW-113).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OverviewSprint {
    /// The `active` Sprint.
    Active(ActiveSprint),
    /// No Sprint is `active`: the next `planned` one, by `startdt`, then `id`.
    Next(Sprint),
    /// No Sprint is `active` or `planned`.
    None,
}

/// The `active` Sprint, with counts of its Work Items and not the Work Items (FR-VIEW-111).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveSprint {
    /// The Sprint.
    pub sprint: Sprint,
    /// The time left until its `enddt`.
    pub time: SprintTime,
    /// The progress over its Work Items; `None` without one (FR-SPR-034).
    pub progress: Option<Progress>,
    /// The number of its Work Items in "Unstarted" (FR-SPR-030).
    pub unstarted: u32,
    /// The number of its Work Items in "Ongoing" (FR-SPR-030).
    pub ongoing: u32,
    /// The number of its Work Items in "Completed" (FR-SPR-030).
    pub completed: u32,
}

/// `enddt` of the `active` Sprint against the current UTC date, in days (FR-VIEW-112).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SprintTime {
    /// It ends in this number of days, at least 1.
    Left(u32),
    /// It ends today.
    EndsToday,
    /// It ended this number of days ago, at least 1.
    EndedAgo(u32),
}

/// The open Issues of the project (FR-VIEW-114).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OpenIssues {
    /// The first 5, in ascending `id`.
    pub items: Vec<PlanningItem>,
    /// The number of all of them, not only of `items`.
    pub total: u32,
}

/// How many Work Items of a set are closed: the children of one (FR-VIEW-076), those of a Sprint or
/// a Release (FR-SPR-034), or those of the project (FR-VIEW-118). `0 ≤ closed ≤ total`, `total ≥ 1`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    /// The number of closed Work Items.
    pub closed: u32,
    /// The number of Work Items.
    pub total: u32,
    /// ⌊100 × `closed` / `total`⌋, so 100 only when every one is closed.
    pub percent: u8,
}

// ---------------------------------------------------------------------------------------------
// Audit entries
// ---------------------------------------------------------------------------------------------

/// Item of an [`AuditListView`]. Structured fields only; the readable description is presentation (LA30).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditEntryView<E> {
    /// The audit entry (FR-AUD-010, FR-AUD-011).
    pub entry: AuditEntry<E>,
    /// The actor (FR-IDN-026).
    pub user: UserRef,
}

/// An audit list, with the filter as applied and the number of entries of each action: that of a
/// project, of [`ProjectAuditEntity`] (FR-AUD-010), or the central one, of `PlatformAuditEntity`
/// (FR-AUD-011); FR-AUD-023, BR-AUD-003.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditListView<E> {
    /// The page, by entry `id` (FR-AUD-023).
    pub page: ResultPage<AuditEntryView<E>>,
    /// The action applied; `None` for every action.
    pub action: Option<AuditAction>,
    /// The free text applied, trimmed; `None` without one.
    pub search: Option<String>,
    /// The first date applied, UTC, included; `None` without one.
    pub from: Option<UtcDate>,
    /// The last date applied, UTC, included; `None` without one.
    pub to: Option<UtcDate>,
    /// The order applied, the one given or the default of the caller: newest first for a session,
    /// oldest first for a token (FR-AUD-023, FR-PLT-035).
    pub order: ListOrder,
    /// The `create` entries under the filter without its action.
    pub create: u32,
    /// The `modify` entries under the filter without its action.
    pub modify: u32,
    /// The `delete` entries under the filter without its action.
    pub delete: u32,
    /// The entries under the filter without its action: the three counts together.
    pub all: u32,
    /// Why the page has no entry; `None` when it has some.
    pub empty: Option<EmptyPlanningList>,
}

// ---------------------------------------------------------------------------------------------
// Tokens
// ---------------------------------------------------------------------------------------------

/// Item of the caller's token list, `ResultPage<TokenView>`: the caller's active
/// tokens only; no credential or hash (FR-AUTH-005, FR-AUTH-041, FR-AUTH-044).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenView {
    /// The token id.
    pub id: TokenId,
    /// The kind (FR-AUTH-062).
    pub kind: TokenKind,
    /// The `DEVICE-ID` the token is bound to (FR-AUTH-009).
    pub deviceid: CliDeviceId,
    /// The creation date-time (FR-AUTH-025).
    pub issueddt: UtcDateTime,
    /// `refresheddt` for a `login` token; `None` for a setup token, which shows no last use
    /// (FR-AUTH-044, FR-AUTH-049).
    pub last_use: Option<UtcDateTime>,
    /// The expiry date-time (FR-AUTH-026, FR-AUTH-059).
    pub expiresdt: UtcDateTime,
    /// The token is revoked: never in the list, which holds active tokens only; always in the row
    /// answering a revocation (FR-AUTH-004).
    pub revoked: bool,
    /// The token is not revoked (LA29; FR-AUTH-028).
    pub can_revoke: bool,
}

/// The parameters of a valid authorization request, echoed by the consent form as hidden
/// fields (security.md, Authorization request, Consent).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorizeRequest {
    /// `response_type`: `code`.
    pub response_type: String,
    /// `client_id`: `planner`.
    pub client_id: String,
    /// `redirect_uri`: the loopback URI or `PLANNER_PUBLIC_URL` + `/oauth/code`.
    pub redirect_uri: String,
    /// `code_challenge`.
    pub code_challenge: String,
    /// `code_challenge_method`: `S256`.
    pub code_challenge_method: String,
    /// `state`.
    pub state: String,
    /// `device_id`.
    pub device_id: String,
    /// `token_kind`: `login` or `setup-token`.
    pub token_kind: String,
}

/// The consent page of a CLI login (FR-AUTH-032; security.md, Consent).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsentView {
    /// The `DEVICE-ID` of the device that requests the authorisation.
    pub deviceid: CliDeviceId,
    /// The signed-in user, with the name to display (FR-IDN-021, FR-IDN-030).
    pub user: UserRef,
    /// The requested kind of token (FR-AUTH-062).
    pub kind: TokenKind,
    /// The validated parameters, echoed as hidden fields.
    pub request: AuthorizeRequest,
}

/// The answer to `GET /oauth/authorize` (security.md, Authorization request).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthorizeOutcome {
    /// The consent page.
    Consent(Box<ConsentView>),
    /// A parameter other than `client_id` and `redirect_uri` is invalid in the loopback mode:
    /// 303 to `redirect_uri?error=invalid_request&state=…`.
    Redirect {
        /// The redirect target.
        location: String,
    },
}

/// The answer to the consent `POST` (FR-AUTH-033, FR-AUTH-035, FR-AUTH-056; security.md,
/// Consent). The login code is shown once and never stored in clear.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConsentOutcome {
    /// The hand-back page to the loopback listener: `redirect_uri` with `code` and `state`, or
    /// with `error` and `state` (SE12: a page, never a redirect).
    HandBack {
        /// The target of the meta refresh and of the link.
        location: String,
    },
    /// The code page of the pasted-code mode, showing `<code>#<state>`.
    CodePage {
        /// The value to paste: the login code, `#`, the `state`.
        value: String,
    },
    /// The refusal page of the pasted-code mode, with no code (FR-AUTH-035).
    Refused,
}

/// The credentials a successful code exchange or refresh issues (web-api.md, Token endpoint).
/// The credentials are shown once and never stored in clear.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssuedToken {
    /// The access credential (`plnr_at_…`) or the setup token (`plnr_st_…`).
    pub access_token: String,
    /// The refresh credential (`plnr_rt_…`) of a `login` token; `None` for a setup token.
    pub refresh_token: Option<String>,
    /// The kind (FR-AUTH-062).
    pub kind: TokenKind,
    /// The expiry of the access credential (FR-AUTH-002, FR-AUTH-059).
    pub access_expiresdt: UtcDateTime,
    /// The expiry of the token: of the refresh credential for `login` (FR-AUTH-026), of the
    /// setup token otherwise (FR-AUTH-059).
    pub expiresdt: UtcDateTime,
    /// Seconds from the issue to `access_expiresdt` (`expires_in`).
    pub expires_in: u64,
    /// The `DEVICE-ID` the token is bound to (FR-AUTH-009).
    pub deviceid: CliDeviceId,
}

/// The token's own user, `GET /api/v1/me` (FR-AUTH-064): the only read of `email` through a
/// token, limited to the token's own user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnUser {
    /// The user `id` (FR-IDN-025).
    pub id: UserId,
    /// The profile `name`.
    pub name: Option<String>,
    /// The name to display (FR-IDN-021).
    pub display: Option<String>,
    /// The profile `displayname`.
    pub displayname: Option<String>,
    /// The profile `email`.
    pub email: Option<String>,
}

/// The token of the request, `GET /api/v1/me` (FR-AUTH-064).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnToken {
    /// The token id.
    pub id: TokenId,
    /// The kind (FR-AUTH-062).
    pub kind: TokenKind,
    /// The `DEVICE-ID` the token is bound to.
    pub deviceid: CliDeviceId,
    /// The creation date-time (FR-AUTH-025).
    pub issueddt: UtcDateTime,
    /// The last use (FR-AUTH-049).
    pub refresheddt: UtcDateTime,
    /// The expiry of the token (FR-AUTH-026, FR-AUTH-059).
    pub expiresdt: UtcDateTime,
    /// The expiry of the access credential (FR-AUTH-002, FR-AUTH-059).
    pub access_expiresdt: UtcDateTime,
}

/// `GET /api/v1/me`: the token's own user and the token (FR-AUTH-064; web-api.md, Own user and
/// token).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeView {
    /// The token's user.
    pub user: OwnUser,
    /// The token.
    pub token: OwnToken,
}

// ---------------------------------------------------------------------------------------------
// Administration
// ---------------------------------------------------------------------------------------------

/// Item of the administration list of users, [`UserListView`]
/// (FR-ACC-007, FR-ACC-013, FR-IDN-010, FR-IDN-015, FR-IDN-035).
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "the flags are the fields of business-outputs.md (LA28, LA29)"
)]
pub struct AdminUserView {
    /// The user (FR-ACC-007, FR-IDN-026).
    pub user: UserRef,
    /// The `email`; `None` without one (FR-IDN-037).
    pub email: Option<String>,
    /// The user has a photo, as [`WorkItemRowView::assignee_has_photo`] (FR-IDN-006, FR-IDN-037).
    pub has_photo: bool,
    /// True when the user is an administrator (FR-ACC-013).
    pub is_admin: bool,
    /// True when the user is deactivated (FR-IDN-010, FR-IDN-015).
    pub is_deactivated: bool,
    /// The user is active (LA29; FR-IDN-010, FR-IDN-015, FR-IDN-028, FR-IDN-029).
    pub can_deactivate: bool,
    /// The user is deactivated (LA29; FR-IDN-010, FR-IDN-015, FR-IDN-028, FR-IDN-029).
    pub can_reactivate: bool,
    /// The user is not an administrator (LA29; FR-ACC-013).
    pub can_grant_admin: bool,
    /// The user is an administrator (LA29; FR-ACC-013).
    pub can_remove_admin: bool,
}

/// The administration list of users, with the filter as applied and the number of users in each
/// state (FR-IDN-035, BR-IDN-002).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserListView {
    /// The page, by name to display, letter case and accents ignored (FR-IDN-035, FR-ACC-028).
    pub page: ResultPage<AdminUserView>,
    /// The state applied; `None` for both.
    pub state: Option<UserState>,
    /// The free text applied, trimmed; `None` without one.
    pub search: Option<String>,
    /// The active users under the filter without its state.
    pub active: u32,
    /// The deactivated users under the filter without its state.
    pub deactivated: u32,
    /// The users under the filter without its state: both counts together.
    pub all: u32,
    /// Why the page has no user; `None` when it has some.
    pub empty: Option<EmptyPlanningList>,
}

// ---------------------------------------------------------------------------------------------
// Users and profiles
// ---------------------------------------------------------------------------------------------

/// The user card of `/users/{id}` (FR-IDN-006, FR-IDN-021, FR-IDN-030, FR-AUTH-027).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserCard {
    /// The user and the name to display (FR-IDN-021, FR-IDN-030).
    pub user: UserRef,
    /// True when the user has a photo to show from `/users/{id}/photo` (FR-IDN-006,
    /// FR-AUTH-027).
    pub has_photo: bool,
}

/// A profile, shown at `/profile` (own) or `/admin/users/{id}` (administrator)
/// (FR-IDN-006, FR-IDN-007, FR-IDN-022).
///
/// It does not carry the domain `User`, whose `IdP` subject must not be exposed (FR-IDN-027).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileView {
    /// The user `id` and name to display; the page title uses the name to display, or
    /// `User #<id>` (LA32; FR-IDN-021, FR-IDN-030).
    pub user: UserRef,
    /// The profile `name` the page shows and edits (FR-IDN-006, FR-IDN-007, FR-IDN-022).
    pub name: Option<String>,
    /// The profile `email` the page shows and edits (FR-IDN-006, FR-IDN-007, FR-IDN-022).
    pub email: Option<String>,
    /// The profile `displayname` the page shows and edits (FR-IDN-006, FR-IDN-007, FR-IDN-022).
    pub displayname: Option<Name200>,
    /// The photo of the profile, `None` without one; the photo and its "Remove photo" control are
    /// shown only when it has one (FR-IDN-006, FR-IDN-007, FR-IDN-034).
    pub photo: Option<PhotoVersion>,
}

// ---------------------------------------------------------------------------------------------
// Outputs not rendered by the WEBSITE
// ---------------------------------------------------------------------------------------------
//
// The WEBSITE login redirects rather than renders (security.md, OIDC login): these outputs
// carry the values the business layer produces and the presentation layer only places in a
// redirect or a cookie (P8). They are outside LA28, which governs the rendered outputs.

/// The start of a WEBSITE login, `GET /auth/login` (security.md, OIDC login, step 2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginRedirect {
    /// The authorization endpoint URL with `response_type`, `scope`, `client_id`,
    /// `redirect_uri`, `state`, `nonce`, `code_challenge` and `code_challenge_method`
    /// (security.md, OIDC login, step 2).
    pub authorization_url: String,
    /// The content of the pre-login cookie (`state`, `nonce`, PKCE verifier, expiry), produced
    /// by the business layer; the presentation layer only seals it (P8; security.md,
    /// Pre-login cookie).
    pub prelogin: String,
    /// The cookie `Max-Age` in seconds: how long `prelogin` is accepted (security.md, Pre-login
    /// cookie).
    pub max_age: u32,
}

/// The session created by a successful login, `GET /auth/callback` (security.md, OIDC login,
/// step 6; Website sessions).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginSession {
    /// The session id, 32 CSPRNG bytes in base64url without padding: the cookie value
    /// (security.md, Website sessions).
    pub session_id: String,
    /// The cookie `Max-Age` in seconds: the remaining absolute lifetime of the session
    /// (security.md SE2, Website sessions).
    pub max_age: u32,
    /// The `return` path kept in the pre-login cookie, the redirect target after sign-in;
    /// `None` for the WEBSITE home (security.md, OIDC login, step 6; FR-AUTH-031).
    pub return_to: Option<String>,
}

// ---------------------------------------------------------------------------------------------
// Input DTOs
// ---------------------------------------------------------------------------------------------
//
// LA10: the presentation layer parses only the transport format (JSON, form, query string,
// path) into these DTOs of primitive types and never constructs a domain value from input; the
// business layer validates every rule and refuses with `VALIDATION_FAILED` (LA22). A required
// member is an `Option` so that its absence reaches the business layer, which refuses it with
// `REQUIRED` (web-api.md Field-error codes). A number in a body or a query string is the text the
// request carries, so that the business layer refuses one that is not the number its field takes
// (FR-PLT-036; web-api.md Field numbers); empty is absent (FR-PLT-006). In a PATCH DTO an omitted member is `None`
// (unchanged) and an optional member cleared with `null` is `Some(None)` (web-api.md
// Representation, Update). Dates, date-times, colours, kinds, roles and levels are the strings
// the request carries; the business layer parses them (web-api.md WEBSITE routes, Request
// bodies). Path parameters are passed to the operations as primitives, not as DTOs.

/// A user that a request names (FR-CLI-018, FR-IDN-026), as given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UserInput {
    /// A user `id`, the text of a number: the only form of the WEBSITE (FR-IDN-026).
    Id(String),
    /// A text of the WEB API: only digits are a user `id`, anything else the `email` of an active
    /// user, compared without regard to letter case.
    IdOrEmail(String),
}

impl From<u32> for UserInput {
    fn from(id: u32) -> Self {
        Self::Id(id.to_string())
    }
}

/// The elements of a page of a list when the request gives no `limit`, on every interface
/// (web-api.md Pagination, List pages; FR-PLT-024, FR-PLT-039). The cards of a board column have
/// their own, [`DEFAULT_CARD_LIMIT`].
pub const DEFAULT_PAGE_LIMIT: u16 = 100;

/// The cards of a board column that a request without `limit` gets, and the first ones that a board
/// shows, on every interface (FR-PLT-033, FR-KBN-050).
pub const DEFAULT_CARD_LIMIT: u16 = 50;

/// The most elements a page of a list may have, the cards of a board column included (web-api.md
/// Pagination; FR-PLT-024).
pub const MAX_PAGE_LIMIT: u16 = 1_000;

/// The page sizes that the WEBSITE offers, ascending; a request may give any other `limit` that
/// the rule accepts (FR-PLT-039).
pub const PAGE_SIZES: [u16; 4] = [50, 100, 500, 1_000];

/// The most Work Items of one bulk edit (FR-VIEW-098).
pub const MAX_BULK_ITEMS: u32 = 100;

/// The fewest characters of a user search term (FR-ACC-020, FR-ACC-021).
pub const MIN_SEARCH_CHARS: usize = 2;

/// The results a user search shows, at most (FR-ACC-020).
pub const USER_SEARCH_RESULTS: u16 = 20;

/// The most bytes of a photo file, 2 MiB (FR-IDN-006).
pub const MAX_PHOTO_BYTES: usize = 2_097_152;

/// The page parameters of a list as the request carries them, as text: `limit`, `offset`,
/// `order` (web-api.md W3, Pagination; LA10), and the number of the page that an address of the
/// WEBSITE states. `None` when absent; an empty value is `Some("")`.
///
/// The business layer parses them and refuses with `VALIDATION_FAILED`, one entry per parameter
/// refused, all together. `limit` is a whole number from 1 to [`MAX_PAGE_LIMIT`], default
/// [`DEFAULT_PAGE_LIMIT`], and `offset` one of at least 0, default 0, without an upper limit:
/// anything else is `MALFORMED` (not a whole number) or `OUT_OF_RANGE`, with `value` and requirement
/// FR-PLT-024. `order` is `asc` (default) or `desc`, else `MALFORMED`, requirement W3.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PageInput {
    /// The greatest number of items to return (FR-PLT-024).
    pub limit: Option<String>,
    /// The number of items to skip from the start of the list, or of `page` when it is given
    /// (FR-PLT-024).
    pub offset: Option<String>,
    /// The page to start at, 1-based, each of `limit` items: how an address of the WEBSITE states
    /// its place in a list (FR-PLT-030). Which items it holds depends on the limit applied, so the
    /// business layer finds them. `None` is the start of the list, and always so on the WEB API,
    /// which gives `offset`.
    pub page: Option<u32>,
    /// `asc` or `desc` (web-api.md Pagination).
    pub order: Option<String>,
}

/// The Sprint and Release filters of the Gantt chart (FR-VIEW-006; the `sprint` and `release`
/// parameters of `GET /projects/{p}/gantt`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GanttFilterInput {
    /// The Sprint id to filter by.
    pub sprint: Option<String>,
    /// The Release id to filter by.
    pub release: Option<String>,
}

/// The filter of a Work Item list or board read as the request carries it: every query pair
/// other than the page parameters of the route, percent-decoded, in request order (web-api.md
/// W21 and Work Item filter, Keys; LA10). The business layer parses and validates it,
/// deprecated aliases included (FR-VIEW-046), and resolves its values. A caller by token may name
/// the user of an `assignee` value by `email`, a session may not (FR-VIEW-040, FR-IDN-026).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FilterInput {
    /// `(key, value)`, decoded, in request order.
    pub pairs: Vec<(String, String)>,
}

/// The Work Item list request: the filter and the page (FR-VIEW-002, FR-VIEW-035…046;
/// web-api.md Work Item filter).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorkItemListInput {
    /// The filter (FR-VIEW-035).
    pub filter: FilterInput,
    /// The page (web-api.md Pagination).
    pub page: PageInput,
}

/// The request of the Sprint, the Release, the tag, the member, the board, the user, the project, the
/// administered project or an audit list: the filter and the page. The fields of the filter are `search` and `state`
/// (FR-SPR-038, FR-SPR-039, BR-SPR-004, FR-REL-031, BR-REL-003; the users, FR-IDN-035, BR-IDN-002),
/// `type` for the tags (FR-TAG-022, BR-TAG-004), `role` for the members (FR-ACC-028, BR-ACC-004) or
/// `action` for the audit logs (FR-AUD-023, FR-AUD-024, BR-AUD-003), which also take `from` and `to`,
/// two UTC dates `YYYY-MM-DD`, both included, and whose order, when none is given, is the newest first
/// for a session and the oldest first for a token; the projects (FR-PRJ-032), the administered
/// projects (FR-PRJ-025, BR-PRJ-002) and the boards (FR-KBN-085) have `search` alone.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlanningListInput {
    /// The filter, as the request carries it.
    pub filter: FilterInput,
    /// The page (web-api.md Pagination).
    pub page: PageInput,
}

/// Which items the activity of a Work Item shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum ActivityShow {
    /// The comments and the changes.
    #[default]
    All,
    /// The comments only.
    Comments,
    /// The changes only.
    History,
}

/// The activity request of a Work Item: what to show, and the page (web-api.md Pagination).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ActivityInput {
    /// What to show; everything by default.
    pub show: ActivityShow,
    /// The page: `asc`, the default, is oldest first, `desc` newest first (FR-VIEW-082).
    pub page: PageInput,
}

/// The board read request: the filter and the recent boards of the switcher (FR-KBN-034,
/// FR-KBN-058; business-outputs.md Board read).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BoardReadInput {
    /// The filter, without `state` (FR-KBN-034, FR-VIEW-042).
    pub filter: FilterInput,
    /// The boards shown before on this browser, most recent first, from the remembered-board
    /// cookie; empty on `/api/v1` (FR-KBN-058, FR-KBN-059).
    pub recent: Vec<u16>,
}

/// A card page of a board column: the filter, `limit` and `offset`, as text and with the rules
/// of [`PageInput`], but for the default `limit`, [`DEFAULT_CARD_LIMIT`]; the cards have one order (FR-KBN-015, FR-KBN-034, FR-PLT-033; web-api.md
/// Board column pages).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CardPageInput {
    /// The filter, without `state` (FR-KBN-034).
    pub filter: FilterInput,
    /// The greatest number of cards to return (FR-PLT-024).
    pub limit: Option<String>,
    /// The number of cards to skip in card order, those the filter excludes not counted
    /// (FR-PLT-024, FR-KBN-034).
    pub offset: Option<String>,
}

/// `PATCH /projects/{p}` (`desc`): the project settings (FR-PRJ-010, FR-ACC-008).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[allow(
    clippy::option_option,
    reason = "PATCH: omitted is unchanged, null clears (web-api.md Representation)"
)]
pub struct ProjectSettingsPatch {
    /// The project description (FR-PRJ-010).
    pub desc: Option<Option<String>>,
}

/// `POST /admin/projects` (`name`, owner user ids): a new project (FR-PRJ-005, FR-PRJ-008,
/// FR-ACC-015).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NewProjectInput {
    /// The project name (FR-PRJ-005, FR-PRJ-006).
    pub name: Option<String>,
    /// The user ids of the initial owners, at least one (FR-ACC-015, FR-ACC-018).
    pub owners: Vec<String>,
}

/// The role that the form that adds a member shows already chosen (FR-ACC-032). It is not a default of
/// the operation: a request without a role is refused on every interface (FR-PLT-034).
pub const NEW_MEMBER_FORM_ROLE: Role = Role::Viewer;

/// `POST /projects/{p}/members` (`user`, `role`) (FR-ACC-009, FR-ACC-018).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NewMemberInput {
    /// The user (FR-IDN-026, FR-CLI-018).
    pub user: Option<UserInput>,
    /// `owner`, `member` or `viewer` (FR-ACC-002).
    pub role: Option<String>,
}

/// `PATCH /projects/{p}/members/{user_id}` (`role`) (FR-ACC-009, FR-ACC-014).
///
/// Here and in every other `PATCH` below, `Some(None)` is `null`: it clears an optional field, and
/// on one that cannot be cleared it is refused with `REQUIRED`, as an empty text is (FR-PLT-038).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[allow(
    clippy::option_option,
    reason = "PATCH: omitted is unchanged, null clears (web-api.md Representation)"
)]
pub struct MemberPatch {
    /// `owner`, `member` or `viewer` (FR-ACC-002); absent is refused too.
    pub role: Option<Option<String>>,
}

/// `POST /projects/{p}/workitems`: a new Work Item (FR-WI-002…005, FR-WI-025; work-items.md
/// Inputs / Outputs). `id` and `closeddt` are not input (FR-WI-003, FR-WI-013).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NewWorkItemInput {
    /// The kind (FR-WI-001, FR-WI-005).
    pub kind: Option<String>,
    /// The title (FR-WI-005, FR-WI-025).
    pub title: Option<String>,
    /// The description (FR-WI-005, FR-WI-025).
    pub desc: Option<String>,
    /// The parent Work Item id (FR-WI-015, FR-WI-016, FR-CLS-002).
    pub parent: Option<String>,
    /// The planned start date, `YYYY-MM-DD` (FR-WI-011).
    pub planstart: Option<String>,
    /// The planned end date, `YYYY-MM-DD` (FR-WI-011).
    pub planend: Option<String>,
    /// The start date-time, UTC (FR-WI-012).
    pub starteddt: Option<String>,
    /// The Sprint id (FR-WI-018, FR-SPR-011, FR-SPR-020).
    pub sprint: Option<String>,
    /// The Release id (FR-WI-019, FR-REL-007, FR-REL-015).
    pub release: Option<String>,
    /// The assignee (FR-WI-038, FR-WI-030, FR-WI-031, FR-CLI-018).
    pub assignee: Option<UserInput>,
    /// The tags to apply in the same operation, each once, by id or by written form (FR-WI-039,
    /// FR-TAG-021).
    pub tags: Vec<String>,
}

/// `PATCH /projects/{p}/workitems/{id}` (FR-WI-022). `kind` is accepted so that a change is
/// refused with `WI_KIND_IMMUTABLE` (FR-WI-010).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[allow(
    clippy::option_option,
    reason = "PATCH: omitted is unchanged, null clears (web-api.md Representation)"
)]
pub struct WorkItemPatch {
    /// The kind; any change is refused (FR-WI-010).
    pub kind: Option<Option<String>>,
    /// The title (FR-WI-025).
    pub title: Option<Option<String>>,
    /// The description (FR-WI-025).
    pub desc: Option<Option<String>>,
    /// The parent Work Item id, or cleared (FR-WI-022, FR-WI-016, FR-CLS-005).
    pub parent: Option<Option<String>>,
    /// The planned start date (FR-WI-011).
    pub planstart: Option<Option<String>>,
    /// The planned end date (FR-WI-011).
    pub planend: Option<Option<String>>,
    /// The start date-time (FR-WI-012).
    pub starteddt: Option<Option<String>>,
    /// The start date-time that `starteddt` was edited from, by a control that shows whole
    /// seconds: when `starteddt` is this value without its milliseconds, it is this value
    /// (TOQ-050, FR-WI-026).
    pub starteddt_stored: Option<String>,
    /// The Sprint id, or cleared (FR-WI-018, FR-SPR-012, FR-SPR-020).
    pub sprint: Option<Option<String>>,
    /// The Release id, or cleared (FR-WI-019, FR-REL-015).
    pub release: Option<Option<String>>,
    /// The assignee, or cleared: unassigned (FR-WI-028, FR-WI-030, FR-WI-031, FR-WI-034,
    /// FR-CLI-018).
    pub assignee: Option<Option<UserInput>>,
}

/// `POST /projects/{p}/workitems/{id}/comments` (FR-CMT-004, FR-CMT-005). `author` is not
/// input (FR-CMT-011).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NewCommentInput {
    /// The comment type (FR-CMT-003, BR-CMT-001).
    pub kind: Option<String>,
    /// The text (FR-CMT-005, FR-CMT-012).
    pub text: Option<String>,
}

/// `PATCH /projects/{p}/comments/{id}`: the text (FR-CMT-006, FR-CMT-008).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[allow(
    clippy::option_option,
    reason = "PATCH: omitted is unchanged, null clears (web-api.md Representation)"
)]
pub struct CommentPatch {
    /// The text (FR-CMT-012).
    pub text: Option<Option<String>>,
}

/// `POST /projects/{p}/tags`: a new tag (FR-TAG-002, FR-TAG-012…015).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NewTagInput {
    /// The name (FR-TAG-002, FR-TAG-012, FR-TAG-014).
    pub name: Option<String>,
    /// The description (FR-TAG-002).
    pub desc: Option<String>,
    /// The colour, `#RRGGBB` (FR-TAG-013, FR-TAG-015).
    pub color: Option<String>,
    /// The sub-value of a scoped tag (FR-TAG-004, FR-TAG-012, FR-TAG-014).
    pub value: Option<String>,
}

/// `PATCH /projects/{p}/tags/{id}` (FR-TAG-009).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[allow(
    clippy::option_option,
    reason = "PATCH: omitted is unchanged, null clears (web-api.md Representation)"
)]
pub struct TagPatch {
    /// The name (FR-TAG-012, FR-TAG-014).
    pub name: Option<Option<String>>,
    /// The description.
    pub desc: Option<Option<String>>,
    /// The colour (FR-TAG-013, FR-TAG-015).
    pub color: Option<Option<String>>,
    /// The sub-value (FR-TAG-014).
    pub value: Option<Option<String>>,
}

/// `POST /projects/{p}/sprints`: a new Sprint (FR-SPR-003, FR-SPR-017, FR-SPR-024).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NewSprintInput {
    /// The name (FR-SPR-003, FR-SPR-016, FR-SPR-024).
    pub name: Option<String>,
    /// The goal (FR-SPR-024).
    pub goal: Option<String>,
    /// The start date, `YYYY-MM-DD` (FR-SPR-003, FR-SPR-024).
    pub startdt: Option<String>,
    /// The end date, `YYYY-MM-DD` (FR-SPR-003, FR-SPR-017, FR-SPR-024).
    pub enddt: Option<String>,
}

/// `PATCH /projects/{p}/sprints/{id}` (FR-SPR-022). `state` changes only through activate and
/// close (FR-SPR-007).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[allow(
    clippy::option_option,
    reason = "PATCH: omitted is unchanged, null clears (web-api.md Representation)"
)]
pub struct SprintPatch {
    /// The name (FR-SPR-016, FR-SPR-024).
    pub name: Option<Option<String>>,
    /// The goal (FR-SPR-024).
    pub goal: Option<Option<String>>,
    /// The start date (FR-SPR-017, FR-SPR-024).
    pub startdt: Option<Option<String>>,
    /// The end date (FR-SPR-017, FR-SPR-024).
    pub enddt: Option<Option<String>>,
}

/// `POST /projects/{p}/releases`: a new, unreleased Release (FR-REL-010, FR-REL-011,
/// FR-REL-021; DM6).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NewReleaseInput {
    /// The name (FR-REL-011, FR-REL-012, FR-REL-021).
    pub name: Option<String>,
    /// The description (FR-REL-021).
    pub desc: Option<String>,
    /// The planned date, `YYYY-MM-DD` (FR-REL-017, FR-REL-021).
    pub plandt: Option<String>,
    /// The release date; any value that is not empty (FR-PLT-006) is refused with `NOT_SETTABLE`,
    /// requirement DM6: a Release is always created unreleased (web-api.md Resource map, Releases).
    pub releaseddt: Option<String>,
}

/// `PATCH /projects/{p}/releases/{id}` (FR-REL-019). `releaseddt` is accepted so that setting it
/// on an unreleased Release is refused with `NOT_SETTABLE` (FR-REL-013), clearing it on a
/// released one with `REL_UNRELEASE` (FR-REL-014) and changing it on a released one with
/// `REL_FROZEN` (FR-REL-019) (web-api.md Resource map, Releases).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[allow(
    clippy::option_option,
    reason = "PATCH: omitted is unchanged, null clears (web-api.md Representation)"
)]
pub struct ReleasePatch {
    /// The name (FR-REL-012, FR-REL-021).
    pub name: Option<Option<String>>,
    /// The description (FR-REL-021).
    pub desc: Option<Option<String>>,
    /// The planned date (FR-REL-017, FR-REL-021).
    pub plandt: Option<Option<String>>,
    /// The release date (FR-REL-014, FR-REL-019).
    pub releaseddt: Option<Option<String>>,
}

/// `POST /projects/{p}/releases/{id}/release` (`releaseddt`) (FR-REL-004, FR-REL-005,
/// FR-REL-013, FR-REL-018).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReleaseInput {
    /// The release date, `YYYY-MM-DD` (FR-REL-013, FR-REL-017, FR-REL-018).
    pub releaseddt: Option<String>,
}

/// `POST /projects/{p}/boards`: a new board with its ordered tag columns (FR-KBN-003,
/// FR-KBN-016, FR-KBN-020, FR-KBN-022, FR-KBN-024).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NewBoardInput {
    /// The name (FR-KBN-022).
    pub name: Option<String>,
    /// The tags of the intermediate columns, by id or by written form, in column order
    /// (FR-KBN-003, FR-KBN-023, FR-TAG-021).
    pub tags: Vec<String>,
}

/// `PATCH /projects/{p}/boards/{id}` (`name`, ordered column tags) (FR-KBN-003, FR-KBN-016,
/// FR-KBN-022, FR-KBN-023, FR-KBN-068).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[allow(
    clippy::option_option,
    reason = "PATCH: omitted is unchanged, null clears (web-api.md Representation)"
)]
pub struct BoardPatch {
    /// The name (FR-KBN-022).
    pub name: Option<Option<String>>,
    /// The tags of the intermediate columns, by id or by written form, in the new column order
    /// (FR-KBN-003, FR-KBN-020, FR-KBN-023, FR-KBN-024, FR-TAG-021); `None` leaves the columns as they are, an empty list
    /// removes every tag column.
    pub tags: Option<Vec<String>>,
    /// The configuration the change started from: required with `name` or `tags` (`REQUIRED`,
    /// FR-KBN-083); a board that no longer has it is refused with `KBN_BOARD_CHANGED`
    /// (FR-KBN-068). `Some(None)` is refused with `REQUIRED` whatever the change (FR-PLT-038).
    pub base: Option<Option<BoardBase>>,
}

/// The configuration form of a board: the board, and the tags its columns are chosen from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardConfiguration {
    /// The board.
    pub board: BoardSummary,
    /// Every tag of the project, those that define a column of the board not offered.
    pub tags: BoardTagOptions,
}

/// The tags from which the tag columns of a board are chosen (FR-KBN-003, FR-KBN-020,
/// FR-KBN-066).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BoardTagOptions {
    /// Every tag of the project, unpaged, in the order of [`TagOptions`].
    pub tags: Vec<BoardTagOption>,
    /// At least one of `tags` is offered.
    pub any_offered: bool,
}

/// One tag of a [`BoardTagOptions`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardTagOption {
    /// The tag.
    pub tag: Tag,
    /// The tag may still define a column: none of the board does (FR-KBN-020).
    pub offered: bool,
}

/// The configuration of a board that a change starts from (FR-KBN-068, FR-KBN-083): given with
/// every board ([`BoardSummary::base`], [`BoardView::base`]) and passed back unchanged. Both
/// members are required.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BoardBase {
    /// The name.
    pub name: Option<String>,
    /// The tags of the tag columns, by id or by written form (FR-TAG-021), in column order.
    pub tags: Option<Vec<String>>,
}

impl BoardBase {
    /// The configuration of a board named `name` with columns of the kinds `columns`.
    fn of(name: &Name200, columns: impl Iterator<Item = BoardColumnKind>) -> Self {
        Self {
            name: Some(name.as_str().to_owned()),
            tags: Some(
                columns
                    .filter_map(|kind| kind.tag_id().map(|tag| tag.get().to_string()))
                    .collect(),
            ),
        }
    }
}

impl BoardSummary {
    /// The configuration that a change of this board starts from (FR-KBN-083).
    #[must_use]
    pub fn base(&self) -> BoardBase {
        BoardBase::of(&self.name, self.columns.iter().map(|c| c.kind))
    }
}

impl BoardView {
    /// The configuration that a change of this board starts from (FR-KBN-083).
    #[must_use]
    pub fn base(&self) -> BoardBase {
        BoardBase::of(&self.name, self.columns.iter().map(|c| c.kind))
    }
}

/// `POST /projects/{p}/boards/{id}/columns` (`tag`): the tag column added after the last one, on
/// the WEBSITE by `Create list` (FR-KBN-048, FR-KBN-070, FR-KBN-084).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NewColumnInput {
    /// The tag, by id or by written form (FR-TAG-021); absent or empty is refused with `REQUIRED` on `tags`.
    pub tag: Option<String>,
}

/// `PUT /projects/{p}/boards/{id}/columns/{column_id}/place` (`anchor`, `place`): the new place
/// of a tag column (FR-KBN-047, FR-KBN-070, FR-KBN-084). Both members are required.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ColumnPlaceInput {
    /// The neighbour, by column id; the column itself, or one that is no tag column of the
    /// board, sends the column after the last one.
    pub anchor: Option<String>,
    /// `before` or `after` the `anchor`.
    pub place: Option<String>,
}

/// `POST /projects/{p}/boards/{id}/moves` (`wiid`, `to` column id; optional `from` column id,
/// `anchor`, `place`) (UC-KBN-001, FR-KBN-007…014, FR-KBN-026, FR-KBN-029).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CardMoveInput {
    /// The Work Item of the card.
    pub wiid: Option<String>,
    /// The source column id (FR-KBN-007); absent, the column of the board holding the card
    /// (FR-KBN-029, FR-KBN-030).
    pub from: Option<String>,
    /// The target column id (FR-KBN-007).
    pub to: Option<String>,
    /// The neighbour card of the position in the target column, by `wiid`; given with
    /// `place` or not at all (FR-KBN-026; web-api.md, Board column pages).
    pub anchor: Option<String>,
    /// `before` or `after` the `anchor`; given with `anchor` or not at all (FR-KBN-026).
    pub place: Option<String>,
}

/// `PATCH /projects/{p}/boards/{id}/columns/{column_id}` (`wip_limit`) (FR-KBN-036; W22): the
/// limit as the text of the JSON number or of the WEBSITE form field, as received; the business
/// layer parses it (a whole number from 1 to 65,535). `None`: absent, refused with `REQUIRED`;
/// `Some(None)`: `null` or an empty field, which clears the limit.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[allow(
    clippy::option_option,
    reason = "PATCH: omitted is refused, null clears (web-api.md Board column pages)"
)]
pub struct ColumnPatch {
    /// The WIP limit (FR-KBN-036).
    pub wip_limit: Option<Option<String>>,
}

/// `POST …/sprints/{id}/assign`, `…/unassign`, `…/releases/{id}/assign`, `…/unassign`
/// (`wiids`): the Work Items of a bulk assignment, a shorter form of the bulk edit, as given
/// (FR-SPR-025…029, FR-REL-022…026; web-api.md Bulk edit).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BulkAssignmentInput {
    /// The named Work Items, in request order; `None` when the member is absent.
    pub wiids: Option<Vec<String>>,
}

/// The bulk edit, `POST /projects/{p}/workitems/bulk`: the Work Items and the changes made to each
/// of them (FR-VIEW-095…102, FR-VIEW-104). `None`, an empty value and an empty list of tags change
/// nothing; `Some(None)` clears, and is refused for `state`, which cannot be cleared (FR-PLT-038,
/// FR-VIEW-102).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[allow(
    clippy::option_option,
    reason = "as a PATCH: omitted is unchanged, null clears (web-api.md Representation)"
)]
pub struct BulkEditInput {
    /// The Work Items, each once, at most 100 (FR-VIEW-098, FR-VIEW-102).
    pub wiids: Vec<String>,
    /// `open` or `closed` (FR-WI-007, FR-WI-008).
    pub state: Option<Option<String>>,
    /// The assignee, or cleared (FR-WI-028, FR-WI-030, FR-WI-031, FR-CLI-018).
    pub assignee: Option<Option<UserInput>>,
    /// The tags to apply, each by its id or its written form (FR-TAG-005, FR-TAG-021).
    pub add_tags: Vec<String>,
    /// The tags to remove, given as in `add_tags`; one that is in both ends removed (FR-VIEW-101).
    pub remove_tags: Vec<String>,
    /// The Sprint id, or cleared (FR-WI-018, FR-SPR-020).
    pub sprint: Option<Option<String>>,
    /// The Release id, or cleared (FR-WI-019, FR-REL-015).
    pub release: Option<Option<String>>,
    /// The parent Work Item id, or cleared (FR-WI-016, FR-CLS-005).
    pub parent: Option<Option<String>>,
}

/// The outcome of a bulk edit that was not refused as a whole (FR-VIEW-099, FR-VIEW-103): each
/// Work Item named is in exactly one place, each list in request order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BulkEditResult {
    /// The Work Items changed.
    pub changed: Vec<BulkEditChange>,
    /// The Work Items accepted and left unchanged (FR-VIEW-100).
    pub unchanged: Vec<WorkItemId>,
    /// The Work Items refused, which are unchanged.
    pub refused: Vec<BulkEditRefusal>,
    /// The failure that ended the operation after at least one Work Item was accepted.
    pub failure: Option<BulkEditFailure>,
}

impl BulkEditResult {
    /// How many Work Items were accepted, those left unchanged included.
    #[must_use]
    pub const fn accepted(&self) -> usize {
        self.changed.len() + self.unchanged.len()
    }

    /// Whether every Work Item, only some or none was accepted (FR-VIEW-105).
    #[must_use]
    pub const fn outcome(&self) -> BulkOutcome {
        if self.refused.is_empty() && self.failure.is_none() {
            BulkOutcome::All
        } else if self.accepted() > 0 {
            BulkOutcome::Some
        } else {
            BulkOutcome::None
        }
    }
}

/// How many of the Work Items of a bulk edit were accepted (FR-VIEW-105).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BulkOutcome {
    /// Every one.
    All,
    /// Some, but not every one.
    Some,
    /// None.
    None,
}

impl BulkOutcome {
    /// The literal of the outcome: `all`, `some` or `none`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Some => "some",
            Self::None => "none",
        }
    }
}

/// A Work Item that a bulk edit changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BulkEditChange {
    /// The Work Item.
    pub id: WorkItemId,
    /// The tags removed because they have the name of a tag applied, in ascending id (FR-TAG-016,
    /// FR-CLI-024).
    pub replaced: Vec<Tag>,
}

/// A Work Item named in a bulk edit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BulkEditItem {
    /// The id as given, which may name no Work Item.
    pub wiid: u32,
    /// The title when the operation began; `None` for a Work Item that did not exist.
    pub title: Option<Title>,
}

/// A Work Item refused in a bulk edit, with the refusal the same change gives on it alone
/// (FR-VIEW-101, FR-PLT-010).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BulkEditRefusal {
    /// The Work Item.
    pub item: BulkEditItem,
    /// The refusal.
    pub error: BusinessError,
}

/// A failure, not a refusal, that ended a bulk edit before its end: the Work Items accepted
/// before it stay updated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BulkEditFailure {
    /// The failure.
    pub error: BusinessError,
    /// The Work Item being updated, whose state is not known when the commit itself failed.
    pub at: BulkEditItem,
    /// The Work Items not reached, which are unchanged.
    pub not_reached: Vec<BulkEditItem>,
}

/// `PUT /projects/{p}/boards/{id}/columns/{column_id}/order`: an ordered `wiid` list
/// (FR-KBN-015, FR-KBN-025), or one card and `start` or `end` (FR-KBN-043, W23).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ColumnOrderInput {
    /// The cards named, in their new relative order (FR-KBN-025).
    pub wiids: Vec<String>,
    /// The one card of a reorder to an end, given with `place` (FR-KBN-043).
    pub wiid: Option<String>,
    /// `start` or `end`, given with `wiid` (FR-KBN-043).
    pub place: Option<String>,
}

/// `PATCH /profile` and `PATCH /admin/users/{id}` (`name`, `email`, `displayname`)
/// (FR-IDN-006, FR-IDN-007, FR-IDN-022).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[allow(
    clippy::option_option,
    reason = "PATCH: omitted is unchanged, null clears (web-api.md Representation)"
)]
pub struct ProfilePatch {
    /// The profile `name` (FR-IDN-022).
    pub name: Option<Option<String>>,
    /// The profile `email` (FR-IDN-022).
    pub email: Option<Option<String>>,
    /// The profile `displayname` (FR-IDN-006, FR-IDN-022).
    pub displayname: Option<Option<String>>,
}

/// `PUT /profile/photo` and `PUT /admin/users/{id}/photo`: the uploaded file of the field
/// `photo` (FR-IDN-006; architecture.md, User photo storage).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PhotoInput {
    /// The file content; its type is decided by content (architecture.md, User photo storage).
    pub content: Vec<u8>,
}

/// `GET /oauth/authorize` and the consent `POST /oauth/authorize`: every parameter of the
/// query string or form, in order, as the request carries them; the consent form also carries
/// `decision` (security.md, Authorization request, Consent). The business layer parses them,
/// refusing a missing or repeated parameter.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AuthorizeInput {
    /// The parameters, `(name, value)` in request order; `csrf_token` excluded.
    pub params: Vec<(String, String)>,
}

/// `POST /api/v1/oauth/token` with `grant_type=authorization_code` (web-api.md, Token
/// endpoint): the members, each present at most once (P6), and the `X-Device-Id` header.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CodeExchangeInput {
    /// `client_id`.
    pub client_id: Option<String>,
    /// `code`: the login code, `plnr_ac_…`.
    pub code: Option<String>,
    /// `code_verifier`: the PKCE verifier.
    pub code_verifier: Option<String>,
    /// `redirect_uri`, as in the authorization request.
    pub redirect_uri: Option<String>,
    /// `token_kind`: `login` or `setup-token`.
    pub token_kind: Option<String>,
    /// `replaced_refresh_token`: the refresh credential the CLI holds (FR-AUTH-048).
    pub replaced_refresh_token: Option<String>,
    /// The `X-Device-Id` header (FR-AUTH-014).
    pub device_id: Option<String>,
}

/// `POST /api/v1/oauth/token` with `grant_type=refresh_token` (web-api.md, Token endpoint).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RefreshInput {
    /// `client_id`.
    pub client_id: Option<String>,
    /// `refresh_token`: `plnr_rt_…`.
    pub refresh_token: Option<String>,
    /// The `X-Device-Id` header (FR-AUTH-014).
    pub device_id: Option<String>,
}

/// `GET /auth/callback`: the unsealed pre-login cookie and the callback parameters
/// (security.md, OIDC login, step 3).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LoginCallbackInput {
    /// The content of the pre-login cookie, as [`LoginRedirect::prelogin`] produced it; `None`
    /// when the cookie is absent or fails decryption (P8).
    pub prelogin: Option<String>,
    /// The `state` parameter.
    pub state: Option<String>,
    /// The `code` parameter.
    pub code: Option<String>,
    /// The `error` parameter, present when the provider refused or the user cancelled
    /// (security.md, OIDC login, Login refusals).
    pub error: Option<String>,
}
