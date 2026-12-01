//! Primitive input DTOs and the output types of the services (LA10).
//!
//! The output types are those of `docs/technical-spec/business-outputs.md`, with the fields
//! named there and no others (LA28). They are plain data: no trait, no logic, no serialisation,
//! no template code. A value whose computation needs the clock or a rule (name to display,
//! token expiry, Gantt positions and axis, rights and state flags) is computed by the business
//! layer; a flag reflects only the caller's rights and the item's own state (LA29). No output
//! carries the `IdP` subject (FR-IDN-027): a user appears as [`UserRef`].

use planner_domain::entities::{AuditEntry, Comment, Release, Sprint, Tag, WorkItem};
use planner_domain::enums::{BoardColumnKind, Role, TokenLevel};
use planner_domain::ids::{
    BoardColumnId, BoardId, ReleaseId, SprintId, TokenId, UserId, WorkItemId,
};
use planner_domain::time::{UtcDate, UtcDateTime};
use planner_domain::values::{CliDeviceId, ExpiryDays, Name200, ProjectName, Title};

// ---------------------------------------------------------------------------------------------
// Common types
// ---------------------------------------------------------------------------------------------

/// One keyset page of a list output (web-api.md W3).
///
/// Distinct from `planner_data::Page`, which the presentation layer cannot name
/// (layered-architecture.md, Dependency rules). Every list output is a `ResultPage`, except the
/// board read, the Gantt view model, the user searches, the token issue choices, the filter
/// options and the tag options.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResultPage<T, K> {
    /// The items of the page, in the order of the list (web-api.md W3).
    pub items: Vec<T>,
    /// The last key of a full page; `None` on a shorter page (web-api.md W3).
    pub next: Option<K>,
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
    /// Shows the administrator navigation and pages (FR-ACC-007).
    pub is_admin: bool,
    /// The session's synchronizer token, base64url, for the forms and the
    /// `hx-headers:inherited` attribute; returned by the Authentication unit with the session
    /// `Caller` (security.md, CSRF, step 2).
    pub csrf_token: String,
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

/// Item of the project list: a project the caller can read (security.md, Authorisation).
///
/// Paged as `ResultPage<ReadableProject, ProjectId>`; for an administrator it is every project,
/// which the administrator project page also uses (FR-PRJ-001, FR-ACC-006, FR-ACC-007).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadableProject {
    /// The project name (FR-PRJ-001, FR-ACC-006, FR-ACC-007).
    pub name: ProjectName,
    /// The caller's role; `None` for an administrator without a role
    /// (FR-PRJ-001, FR-ACC-006, FR-ACC-007).
    pub role: Option<Role>,
}

/// Item of the member list, `ResultPage<ProjectMember, ProjectRoleId>`
/// (FR-ACC-001, FR-ACC-009, FR-IDN-026).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectMember {
    /// The member (FR-ACC-001, FR-ACC-009, FR-IDN-026).
    pub user: UserRef,
    /// The member's role (FR-ACC-001, FR-ACC-009).
    pub role: Role,
}

// ---------------------------------------------------------------------------------------------
// Work Items and comments
// ---------------------------------------------------------------------------------------------

/// The detail of one Work Item.
///
/// The Work Item list is a `ResultPage<WorkItem, WorkItemId>`; children are the list filtered
/// by `parent` (FR-VIEW-002, FR-VIEW-006, FR-WI-015; DM7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkItemDetail {
    /// The Work Item (FR-WI-002).
    pub item: WorkItem,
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

/// Item of the comment list of one Work Item, `ResultPage<CommentView, CommentId>`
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

// ---------------------------------------------------------------------------------------------
// Sprints and Releases
// ---------------------------------------------------------------------------------------------

/// Item of the Sprint list, `ResultPage<SprintView, SprintId>` (FR-SPR-002).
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

/// Item of the Release list, `ResultPage<ReleaseView, ReleaseId>` (FR-REL-002).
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

/// Every Sprint and every Release of the project, unpaged, for the Sprint and Release filters
/// of the Work Item list, the boards and the Gantt chart (FR-VIEW-006, FR-KBN-018; the
/// `sprint` and `release` parameters of web-api.md Resource map).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilterOptions {
    /// Every Sprint of the project (FR-VIEW-006, FR-KBN-018).
    pub sprints: Vec<SprintOption>,
    /// Every Release of the project (FR-VIEW-006, FR-KBN-018).
    pub releases: Vec<ReleaseOption>,
}

/// Every tag of the project, unpaged, for the "Apply a tag" control of the Work Item detail and
/// the tag columns of the board create and configuration forms (FR-TAG-005, FR-KBN-003,
/// FR-KBN-023). The tag and board list pages are paged instead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagOptions {
    /// Every tag of the project (FR-TAG-005, FR-KBN-003, FR-KBN-023).
    pub tags: Vec<Tag>,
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
    /// `can_write` (LA29; FR-KBN-015, UC-KBN-001).
    pub can_move: bool,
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
    /// The column's first page in card order, under the Sprint and Release filters; `next` is
    /// the `wiid` cursor. A following page is a `ResultPage<BoardCardView, WorkItemId>` alone
    /// (FR-KBN-004…006, FR-KBN-015, FR-KBN-018; web-api.md Board column pages).
    pub cards: ResultPage<BoardCardView, WorkItemId>,
}

/// One card of a board column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardCardView {
    /// The Work Item of the card (FR-KBN-004…006).
    pub item: WorkItem,
    /// Every tag of the Work Item, including those of other columns (FR-KBN-005, FR-KBN-019).
    pub tags: Vec<Tag>,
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
// Audit entries
// ---------------------------------------------------------------------------------------------

/// Item of an audit list: `ResultPage<AuditEntryView<ProjectAuditEntity>, AuditEntryId>`
/// (FR-AUD-010) or `ResultPage<AuditEntryView<PlatformAuditEntity>, AuditEntryId>`
/// (FR-AUD-011). Structured fields only; the readable description is presentation (LA30).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditEntryView<E> {
    /// The audit entry (FR-AUD-010, FR-AUD-011).
    pub entry: AuditEntry<E>,
    /// The actor (FR-IDN-026).
    pub user: UserRef,
}

// ---------------------------------------------------------------------------------------------
// Tokens
// ---------------------------------------------------------------------------------------------

/// Item of the caller's token list, `ResultPage<TokenView, TokenId>`; no secret or hash
/// (FR-AUTH-005, FR-AUTH-017).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenView {
    /// The token id (FR-AUTH-005).
    pub id: TokenId,
    /// The CLI device the token was issued for (FR-AUTH-005).
    pub deviceid: CliDeviceId,
    /// The issue date-time (FR-AUTH-005).
    pub issueddt: UtcDateTime,
    /// The expiry date-time (FR-AUTH-005).
    pub expiresdt: UtcDateTime,
    /// True when the token is revoked (FR-AUTH-005).
    pub revoked: bool,
    /// `expiresdt` ≤ the current UTC date-time, from the business clock (FR-AUTH-026).
    pub expired: bool,
    /// One per covered project, with its name and level (FR-AUTH-006, FR-AUTH-007).
    pub grants: Vec<TokenGrantView>,
    /// The token is not revoked (LA29; FR-AUTH-004, FR-AUTH-028).
    pub can_revoke: bool,
}

/// One grant of a token (FR-AUTH-006, FR-AUTH-007).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenGrantView {
    /// The covered project, by name (FR-AUTH-006, FR-AUTH-007).
    pub project: ProjectName,
    /// The level granted on it (FR-AUTH-006, FR-AUTH-007).
    pub level: TokenLevel,
}

/// The choices offered when the caller issues a token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenIssueChoices {
    /// The projects the caller can read (security.md, Authorisation): for an administrator
    /// every project, otherwise those where the caller holds a role
    /// (FR-AUTH-006, FR-AUTH-008, FR-AUTH-022).
    pub projects: Vec<ProjectName>,
    /// 30 days (FR-AUTH-002).
    pub default_expiry: ExpiryDays,
}

// ---------------------------------------------------------------------------------------------
// Administration
// ---------------------------------------------------------------------------------------------

/// Item of the administrator user list, `ResultPage<AdminUserView, UserId>`
/// (FR-ACC-007, FR-ACC-013, FR-IDN-010, FR-IDN-015).
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "the flags are the fields of business-outputs.md (LA28, LA29)"
)]
pub struct AdminUserView {
    /// The user (FR-ACC-007, FR-IDN-026).
    pub user: UserRef,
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
    /// True when the profile has a photo; the photo and its "Remove photo" control are shown
    /// only then (FR-IDN-006, FR-IDN-007).
    pub has_photo: bool,
}
