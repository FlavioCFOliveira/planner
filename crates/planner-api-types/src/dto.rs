//! Request and response bodies of the WEB API (web-api.md Representation, Resource map; LA18).
//!
//! serde types only, shared by the server and the CLI. Rules of web-api.md Representation:
//!
//! * Members carry the functional field names (`kind`, `title`, `desc`, `parent`, `planstart`,
//!   `closeddt`, `sprint`, `release`, `wiid`, `author`, …); ids are JSON numbers.
//! * Every request type is `#[serde(deny_unknown_fields)]`: an unknown member, including a
//!   system field (`id`, `closeddt`, `author`, `createddt`, `editeddt`; FR-WI-013, FR-CMT-011),
//!   fails to parse and planner-web refuses it with 400 `INVALID_REQUEST`.
//! * A required request member is an `Option`, so that its absence reaches the business layer,
//!   which refuses it with `VALIDATION_FAILED` `REQUIRED` (web-api.md Field-error codes; LA10).
//! * A `PATCH` member is `Option<Option<T>>` where `null` clears an optional value: omitted is
//!   `None` (unchanged), `null` is `Some(None)` (cleared).
//! * Dates, date-times, colours, kinds, roles and levels are strings. Input is parsed by the
//!   business layer (`VALIDATION_FAILED` `MALFORMED` for an offset other than `Z` or a fraction);
//!   output is written `YYYY-MM-DDTHH:MM:SSZ` and `YYYY-MM-DD`, colours `#RRGGBB` upper case
//!   (W4); the date-times of FR-PLT-009 (`starteddt`, `closeddt`, audit `createddt`) are
//!   written `YYYY-MM-DDTHH:MM:SS.sssZ`, always three fractional digits (W15).
//! * An absent optional value is `null`, never `""` (FR-PLT-006).
//! * A user appears as [`User`]: `id` and `display`, `display` `null` without a name
//!   (FR-IDN-021, FR-IDN-031). No type carries the `IdP` subject (FR-IDN-027).

use serde::{Deserialize, Deserializer, Serialize};

use crate::pagination::Page;

/// Deserialises a `PATCH` member: present (value or `null`) is `Some(_)`; absent is the
/// `#[serde(default)]` `None` (web-api.md Representation, Update). Also the members of a
/// problem that are present on it with a value possibly `null` (web-api.md Errors).
#[allow(
    clippy::option_option,
    reason = "PATCH: omitted is unchanged, null clears (web-api.md Representation)"
)]
pub(crate) fn present<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

/// Deserialises a query value that is meaningful even when empty: present is `Some`, `""`
/// included; absent is the `#[serde(default)]` `None`. The deserializer of the repeatable list
/// query (`serde_html_form`) turns an empty value into `None` for an `Option`, which would read
/// `assignee=` as "no filter" where web-api.md Work Item assignee, Filter refuses it (400
/// `VALIDATION_FAILED`, `MALFORMED`).
pub(crate) fn present_text<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    String::deserialize(deserializer).map(Some)
}

// ---------------------------------------------------------------------------------------------
// Users
// ---------------------------------------------------------------------------------------------

/// A user wherever one appears: member `user`, comment `author`, Work Item `assignee`, audit
/// `user`, search results, `GET /users/{id}` (FR-IDN-021, FR-IDN-025, FR-IDN-026, FR-AUTH-027).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct User {
    /// The user `id` (FR-IDN-025).
    pub id: u32,
    /// `displayname`, else `name`; `null` when the user has neither, with no text substituted
    /// (FR-IDN-021, FR-IDN-031).
    pub display: Option<String>,
}

/// `GET /projects/{p}/user-search` (`q`) (FR-ACC-019, FR-ACC-020).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UserSearchQuery {
    /// The search term; trimmed and checked by the business layer (FR-ACC-020).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub q: Option<String>,
}

/// The user search response: the first 20 matches and whether more exist; not paged
/// (FR-ACC-020; web-api.md User search).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserSearchResponse {
    /// The first 20 matches in order.
    pub items: Vec<User>,
    /// True when a 21st match exists.
    pub more: bool,
}

// ---------------------------------------------------------------------------------------------
// Projects and members
// ---------------------------------------------------------------------------------------------

/// Item of `GET /projects`: a project the token can read (FR-PRJ-001).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectItem {
    /// The project name (W6).
    pub name: String,
    /// The caller's role (`owner`, `member`, `viewer`); `null` for an administrator without a
    /// role.
    pub role: Option<String>,
}

/// `GET /projects`: paged by project name, `next` the last name of a full page (web-api.md
/// Project listing).
pub type ProjectListResponse = Page<ProjectItem, String>;

/// `GET` and `PATCH /projects/{p}`: the project and its settings (FR-PRJ-010).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectResponse {
    /// The project name (W6).
    pub name: String,
    /// The project description.
    pub desc: Option<String>,
}

/// `PATCH /projects/{p}` (`desc`) (FR-PRJ-010).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(
    clippy::option_option,
    reason = "PATCH: omitted is unchanged, null clears (web-api.md Representation)"
)]
pub struct ProjectPatchRequest {
    /// The description; `null` clears it.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub desc: Option<Option<String>>,
}

/// Item of `GET /projects/{p}/members`; also the response of `POST` and `PATCH` of a member
/// (FR-ACC-001, FR-ACC-009, FR-ACC-027).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Member {
    /// The member (FR-IDN-026).
    pub user: User,
    /// The member's `email`; `null` when absent (FR-ACC-027).
    pub email: Option<String>,
    /// `owner`, `member` or `viewer`.
    pub role: String,
}

/// `GET /projects/{p}/members`.
pub type MemberListResponse = Page<Member>;

/// The user of a membership operation or of a Work Item `assignee`: the user `id` (a JSON
/// number) or the user's `email` (a JSON string), which the server resolves among the active
/// users (web-api.md W17, W20, Member designation, Work Item assignee; FR-CLI-018). Any other
/// JSON type, and a number that does not fit an unsigned 32-bit integer, does not parse (400
/// `INVALID_REQUEST`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum MemberUser {
    /// The user id (FR-IDN-026).
    Id(u32),
    /// The user's `email`, compared without regard to letter case (FR-CLI-018).
    Email(String),
}

/// `POST /projects/{p}/members` (`user`, `role`) (FR-ACC-009, FR-ACC-018).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MemberCreateRequest {
    /// The user: id or `email` (W17).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<MemberUser>,
    /// `owner`, `member` or `viewer`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
}

/// `PATCH /projects/{p}/members/{user_id}` (`role`) (FR-ACC-009).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MemberPatchRequest {
    /// `owner`, `member` or `viewer`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
}

// ---------------------------------------------------------------------------------------------
// Work Items
// ---------------------------------------------------------------------------------------------

/// A Work Item (work-items.md, Inputs / Outputs).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkItem {
    /// Id, unique within the project.
    pub id: u32,
    /// `epic`, `feature`, `userstory`, `task`, `defect`, `refactoring`, `spike` or `issue`.
    pub kind: String,
    /// Title.
    pub title: String,
    /// Description.
    pub desc: String,
    /// The parent Work Item id.
    pub parent: Option<u32>,
    /// Planned start date, `YYYY-MM-DD`.
    pub planstart: Option<String>,
    /// Planned end date, `YYYY-MM-DD`.
    pub planend: Option<String>,
    /// Start date-time, `YYYY-MM-DDTHH:MM:SS.sssZ` (W15).
    pub starteddt: Option<String>,
    /// Close date-time, `YYYY-MM-DDTHH:MM:SS.sssZ` (W15); `null` while open.
    pub closeddt: Option<String>,
    /// The Sprint id.
    pub sprint: Option<u16>,
    /// The Release id.
    pub release: Option<u16>,
    /// The assignee, whatever their current role or state; `null` without one (FR-WI-027,
    /// FR-WI-033, FR-WI-037; W20).
    pub assignee: Option<User>,
}

/// `GET /projects/{p}/workitems`.
pub type WorkItemListResponse = Page<WorkItem>;

/// `GET`, `PATCH /projects/{p}/workitems/{id}`, `POST …/close`, `…/reopen`, `PUT` and `DELETE
/// …/tags/{tag_id}`: the Work Item with its tags and blocking links (FR-WI-009, FR-TAG-005).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkItemDetail {
    /// The Work Item's own members.
    #[serde(flatten)]
    pub item: WorkItem,
    /// Every tag applied to it (FR-TAG-005).
    pub tags: Vec<Tag>,
    /// The ids of the Issues that block it (FR-WI-009, FR-WI-017).
    pub blocked_by: Vec<u32>,
    /// The ids of the Work Items it blocks; empty unless it is an Issue (FR-WI-009).
    pub blocks: Vec<u32>,
}

/// `GET /projects/{p}/workitems` (`sprint`, `release`, `parent`, `kind` repeatable, `title`,
/// `state`, `assignee`, `no_assignee`, `after`, `limit`, `order`) (FR-VIEW-002, FR-VIEW-006,
/// FR-VIEW-028…034, FR-WI-015; web-api.md W10, W20, Work Item list filters). Parsed with a
/// deserializer that collects a repeated key into a `Vec` (`kind`) and refuses a repeated
/// scalar.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkItemListQuery {
    /// The Sprint id to filter by.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sprint: Option<u16>,
    /// The Release id to filter by.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release: Option<u16>,
    /// The parent Work Item id: its children.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<u32>,
    /// The kinds to keep, repeatable: `?kind=userstory&kind=defect` (FR-VIEW-030).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kind: Vec<String>,
    /// The text the title contains, ignoring letter case (FR-VIEW-031).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// `open` or `closed` (FR-VIEW-032).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    /// The assignee to filter by: only digits, a user id; any other value, an `email`; present
    /// and empty, refused (FR-VIEW-034; web-api.md Work Item assignee).
    #[serde(
        default,
        deserialize_with = "present_text",
        skip_serializing_if = "Option::is_none"
    )]
    pub assignee: Option<String>,
    /// `true`: only the Work Items with no assignee (FR-VIEW-034); never with `assignee`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub no_assignee: Option<bool>,
    /// See [`crate::pagination::PageQuery::after`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<u32>,
    /// See [`crate::pagination::PageQuery::limit`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
    /// See [`crate::pagination::PageQuery::order`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<String>,
}

/// `POST /projects/{p}/workitems` (FR-WI-002…005, FR-WI-025, FR-WI-038). Response: [`WorkItem`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkItemCreateRequest {
    /// The kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// The title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desc: Option<String>,
    /// The parent Work Item id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<u32>,
    /// Planned start date, `YYYY-MM-DD`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planstart: Option<String>,
    /// Planned end date, `YYYY-MM-DD`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planend: Option<String>,
    /// Start date-time, `YYYY-MM-DDTHH:MM:SSZ`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starteddt: Option<String>,
    /// The Sprint id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sprint: Option<u16>,
    /// The Release id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release: Option<u16>,
    /// The assignee: user id or `email`; absent or `null`, no assignee (FR-WI-038; W20).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assignee: Option<MemberUser>,
}

/// `PATCH /projects/{p}/workitems/{id}` (FR-WI-022). `kind` is accepted so that a change is
/// refused with `WI_KIND_IMMUTABLE` (FR-WI-010). Response: [`WorkItemDetail`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(
    clippy::option_option,
    reason = "PATCH: omitted is unchanged, null clears (web-api.md Representation)"
)]
pub struct WorkItemPatchRequest {
    /// The kind; any change is refused (FR-WI-010).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// The title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desc: Option<String>,
    /// The parent Work Item id; `null` clears it.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub parent: Option<Option<u32>>,
    /// Planned start date; `null` clears it.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub planstart: Option<Option<String>>,
    /// Planned end date; `null` clears it.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub planend: Option<Option<String>>,
    /// Start date-time; `null` clears it.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub starteddt: Option<Option<String>>,
    /// The Sprint id; `null` clears it.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub sprint: Option<Option<u16>>,
    /// The Release id; `null` clears it.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub release: Option<Option<u16>>,
    /// The assignee: user id or `email` assigns, `null` unassigns (FR-WI-028, FR-WI-034; W20).
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub assignee: Option<Option<MemberUser>>,
}

// ---------------------------------------------------------------------------------------------
// Comments
// ---------------------------------------------------------------------------------------------

/// A comment (comments.md, Inputs / Outputs).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Comment {
    /// Id, unique within the project.
    pub id: u32,
    /// The Work Item the comment belongs to.
    pub wiid: u32,
    /// The comment type.
    pub kind: String,
    /// The text.
    pub text: String,
    /// The author (FR-CMT-011, FR-IDN-026).
    pub author: User,
    /// Creation date-time, `YYYY-MM-DDTHH:MM:SSZ`.
    pub createddt: String,
    /// Last edit date-time; `null` until the first edit.
    pub editeddt: Option<String>,
}

/// `GET /projects/{p}/workitems/{id}/comments`.
pub type CommentListResponse = Page<Comment>;

/// `POST /projects/{p}/workitems/{id}/comments` (FR-CMT-004, FR-CMT-005). Response:
/// [`Comment`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommentCreateRequest {
    /// The comment type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// The text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

/// `PATCH /projects/{p}/comments/{id}` (FR-CMT-006, FR-CMT-008). Response: [`Comment`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommentPatchRequest {
    /// The text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

// ---------------------------------------------------------------------------------------------
// Tags
// ---------------------------------------------------------------------------------------------

/// A tag (tags.md, Inputs / Outputs).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tag {
    /// Id, unique within the project.
    pub id: u16,
    /// The name.
    pub name: String,
    /// The sub-value of a scoped tag.
    pub value: Option<String>,
    /// The colour, `#RRGGBB` upper case.
    pub color: Option<String>,
    /// The description.
    pub desc: Option<String>,
}

/// `GET /projects/{p}/tags`.
pub type TagListResponse = Page<Tag>;

/// `POST /projects/{p}/tags` (FR-TAG-002). Response: [`Tag`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TagCreateRequest {
    /// The name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The sub-value of a scoped tag.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// The colour, `#RRGGBB` in either case.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desc: Option<String>,
}

/// `PATCH /projects/{p}/tags/{id}` (FR-TAG-009). Response: [`Tag`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(
    clippy::option_option,
    reason = "PATCH: omitted is unchanged, null clears (web-api.md Representation)"
)]
pub struct TagPatchRequest {
    /// The name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The sub-value; `null` clears it.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub value: Option<Option<String>>,
    /// The colour; `null` clears it.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub color: Option<Option<String>>,
    /// The description; `null` clears it.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub desc: Option<Option<String>>,
}

// ---------------------------------------------------------------------------------------------
// Sprints
// ---------------------------------------------------------------------------------------------

/// A Sprint (sprints.md, Inputs / Outputs).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sprint {
    /// Id, unique within the project.
    pub id: u16,
    /// The name.
    pub name: String,
    /// The goal.
    pub goal: Option<String>,
    /// Start date, `YYYY-MM-DD`.
    pub startdt: String,
    /// End date, `YYYY-MM-DD`.
    pub enddt: String,
    /// `planned`, `active` or `closed`.
    pub state: String,
}

/// `GET /projects/{p}/sprints`.
pub type SprintListResponse = Page<Sprint>;

/// `POST /projects/{p}/sprints` (FR-SPR-003). Response: [`Sprint`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SprintCreateRequest {
    /// The name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The goal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal: Option<String>,
    /// Start date, `YYYY-MM-DD`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub startdt: Option<String>,
    /// End date, `YYYY-MM-DD`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enddt: Option<String>,
}

/// `PATCH /projects/{p}/sprints/{id}` (FR-SPR-022). Response: [`Sprint`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(
    clippy::option_option,
    reason = "PATCH: omitted is unchanged, null clears (web-api.md Representation)"
)]
pub struct SprintPatchRequest {
    /// The name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The goal; `null` clears it.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub goal: Option<Option<String>>,
    /// Start date.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub startdt: Option<String>,
    /// End date.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enddt: Option<String>,
}

// ---------------------------------------------------------------------------------------------
// Releases
// ---------------------------------------------------------------------------------------------

/// A Release (releases.md, Inputs / Outputs).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Release {
    /// Id, unique within the project.
    pub id: u16,
    /// The name, which is its version.
    pub name: String,
    /// The description.
    pub desc: Option<String>,
    /// Planned release date, `YYYY-MM-DD`.
    pub plandt: Option<String>,
    /// Release date, `YYYY-MM-DD`; `null` while unreleased.
    pub releaseddt: Option<String>,
}

/// `GET /projects/{p}/releases`.
pub type ReleaseListResponse = Page<Release>;

/// `POST /projects/{p}/releases` (FR-REL-002). `releaseddt` is accepted so that the business
/// layer refuses it with `VALIDATION_FAILED` `NOT_SETTABLE` (DM6; web-api.md Resource map,
/// Releases). Response: [`Release`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReleaseCreateRequest {
    /// The name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desc: Option<String>,
    /// Planned release date, `YYYY-MM-DD`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plandt: Option<String>,
    /// Refused when present (DM6).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub releaseddt: Option<String>,
}

/// `PATCH /projects/{p}/releases/{id}` (FR-REL-019). `releaseddt` is accepted so that the
/// business layer refuses it (`NOT_SETTABLE` FR-REL-013, `REL_UNRELEASE` FR-REL-014,
/// `REL_FROZEN` FR-REL-019). Response: [`Release`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(
    clippy::option_option,
    reason = "PATCH: omitted is unchanged, null clears (web-api.md Representation)"
)]
pub struct ReleasePatchRequest {
    /// The name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The description; `null` clears it.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub desc: Option<Option<String>>,
    /// Planned release date; `null` clears it.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub plandt: Option<Option<String>>,
    /// Release date; see the type documentation.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub releaseddt: Option<Option<String>>,
}

/// `POST /projects/{p}/releases/{id}/release` (`releaseddt`) (FR-REL-004, FR-REL-013).
/// Response: [`Release`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReleaseReleaseRequest {
    /// Release date, `YYYY-MM-DD`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub releaseddt: Option<String>,
}

// ---------------------------------------------------------------------------------------------
// Boards
// ---------------------------------------------------------------------------------------------

/// A column of a board's configuration (FR-KBN-002, FR-KBN-003, FR-KBN-027; W13), also the
/// items of `columns` in a `KBN_SOURCE_AMBIGUOUS` problem (FR-KBN-030).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardColumn {
    /// Id, unique within the project; a move and reorder target.
    pub id: u16,
    /// `open`, `tag` or `closed`.
    pub kind: String,
    /// The whole tag of a tag column, as the tag resource; `null` for `open` and `closed`.
    pub tag: Option<Tag>,
}

/// A board with its columns in board order: item of `GET /projects/{p}/boards`, and the response
/// of `POST` and `PATCH` (FR-KBN-001, FR-KBN-016, FR-KBN-023).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Board {
    /// Id, unique within the project.
    pub id: u16,
    /// The name.
    pub name: String,
    /// `open`, the tag columns by position, `closed`.
    pub columns: Vec<BoardColumn>,
}

/// `GET /projects/{p}/boards`.
pub type BoardListResponse = Page<Board>;

/// A card of a board column: the Work Item, its assignee among its members, and every tag it
/// carries (FR-KBN-004…006, FR-KBN-019, FR-KBN-033).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Card {
    /// The Work Item's own members.
    #[serde(flatten)]
    pub item: WorkItem,
    /// Every tag of the Work Item (FR-KBN-005, FR-KBN-019).
    pub tags: Vec<Tag>,
}

/// One page of a column's cards, in card order; `next` is the `wiid` cursor
/// (web-api.md Board column pages). The response of
/// `GET /projects/{p}/boards/{id}/columns/{column_id}/cards`.
pub type CardPage = Page<Card>;

/// A column of the board read, with its first page of cards (web-api.md Board column pages).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardViewColumn {
    /// Id, unique within the project.
    pub id: u16,
    /// `open`, `tag` or `closed`.
    pub kind: String,
    /// The tag of a tag column; `null` for `open` and `closed`.
    pub tag: Option<Tag>,
    /// The first page of cards under the Sprint and Release filters.
    pub cards: CardPage,
}

/// `GET /projects/{p}/boards/{id}` (`sprint`, `release`, `assignee`, `no_assignee`): the board
/// read (FR-KBN-004…006, FR-KBN-018, FR-KBN-032).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardView {
    /// Id, unique within the project.
    pub id: u16,
    /// The name.
    pub name: String,
    /// In board order: `open`, the tag columns by position, `closed`.
    pub columns: Vec<BoardViewColumn>,
}

/// The Sprint and Release filters of `GET /projects/{p}/gantt` (FR-VIEW-006), which takes no
/// assignee filter (web-api.md Work Item assignee, Filter).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FilterQuery {
    /// The Sprint id to filter by.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sprint: Option<u16>,
    /// The Release id to filter by.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release: Option<u16>,
}

/// The Sprint, Release and assignee filters of `GET /projects/{p}/boards/{id}` (FR-KBN-018,
/// FR-KBN-032; web-api.md Work Item assignee, Filter).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoardQuery {
    /// The Sprint id to filter by.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sprint: Option<u16>,
    /// The Release id to filter by.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release: Option<u16>,
    /// The assignee to filter by: only digits, a user id; any other value, an `email`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assignee: Option<String>,
    /// `true`: only the cards of Work Items with no assignee; never with `assignee`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub no_assignee: Option<bool>,
}

/// `GET /projects/{p}/boards/{id}/columns/{column_id}/cards` (`sprint`, `release`, `assignee`,
/// `no_assignee`, `after`, `limit`) (FR-KBN-015, FR-KBN-032; web-api.md Board column pages).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CardPageQuery {
    /// The Sprint id to filter by.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sprint: Option<u16>,
    /// The Release id to filter by.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release: Option<u16>,
    /// As [`BoardQuery::assignee`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assignee: Option<String>,
    /// As [`BoardQuery::no_assignee`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub no_assignee: Option<bool>,
    /// The `wiid` of the card after which the page starts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<u32>,
    /// See [`crate::pagination::PageQuery::limit`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

/// `POST /projects/{p}/boards` (FR-KBN-016, FR-KBN-022). Response: [`Board`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoardCreateRequest {
    /// The name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The tag ids of the intermediate columns, in column order; absent means none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<u16>,
}

/// `PATCH /projects/{p}/boards/{id}` (`name`, ordered column tags) (FR-KBN-003, FR-KBN-022,
/// FR-KBN-023). Response: [`Board`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoardPatchRequest {
    /// The name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The tag ids of the intermediate columns, in the new column order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<u16>>,
}

/// `POST /projects/{p}/boards/{id}/moves` (`wiid`, `to` column ids; optional `from`, `anchor`,
/// `place`) (UC-KBN-001, FR-KBN-026, FR-KBN-029). Response: 200 [`WorkItemDetail`]
/// (FR-KBN-028, W12).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CardMoveRequest {
    /// The Work Item of the card.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wiid: Option<u32>,
    /// The source column id; absent, the column of the board holding the card (FR-KBN-029).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<u16>,
    /// The target column id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<u16>,
    /// The `wiid` of the neighbour card in the target column; given with `place` or not at
    /// all (FR-KBN-026).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<u32>,
    /// `before` or `after` the `anchor`; given with `anchor` or not at all (FR-KBN-026).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<String>,
}

/// `POST /projects/{p}/sprints/{id}/assign`, `…/unassign`, `/projects/{p}/releases/{id}/assign`,
/// `…/unassign` (W11; FR-SPR-025…029, FR-REL-022…026). Response:
/// [`BulkAssignmentResponse`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BulkAssignmentRequest {
    /// The Work Items, in request order; absent or empty is refused with `REQUIRED`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wiids: Option<Vec<u32>>,
}

/// The 200 body of an applied bulk assignment: the changed and the unchanged Work Items, each
/// in request order (web-api.md Bulk assignment).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BulkAssignmentResponse {
    /// The Work Items whose `sprint` (`release`) changed.
    pub changed: Vec<u32>,
    /// The Work Items already in the target of an assign, left unchanged.
    pub unchanged: Vec<u32>,
}

/// `PUT /projects/{p}/boards/{id}/columns/{column_id}/order` (ordered `wiid` list)
/// (FR-KBN-015, FR-KBN-025).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ColumnOrderRequest {
    /// The `wiid`s of the cards named, in their new relative order.
    #[serde(default)]
    pub wiids: Vec<u32>,
}

// ---------------------------------------------------------------------------------------------
// Gantt
// ---------------------------------------------------------------------------------------------
//
// The Gantt view model of business-outputs.md, Gantt view model: every position is a whole
// number of UTC calendar days from `axis.start` (offset 0). Not paged (web-api.md Pagination).

/// `GET /projects/{p}/gantt` (`sprint`, `release`) (FR-VIEW-003…010).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GanttResponse {
    /// `null` when nothing is drawn (FR-VIEW-016, FR-VIEW-018).
    pub axis: Option<GanttAxis>,
    /// One row per selected Work Item with a bar or marker, by ascending `id`.
    pub rows: Vec<GanttRow>,
    /// Every Sprint, whatever the filters (FR-VIEW-007, FR-VIEW-017).
    pub sprints: Vec<GanttSprint>,
    /// Every Release with `plandt` or `releaseddt`, whatever the filters (FR-VIEW-008,
    /// FR-VIEW-009).
    pub releases: Vec<GanttRelease>,
}

/// The Gantt axis (FR-VIEW-016).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GanttAxis {
    /// The earliest drawn date, `YYYY-MM-DD`, offset 0.
    pub start: String,
    /// The number of days from `start` to the latest drawn date, both included.
    pub days: u32,
    /// The first day of each month within the axis.
    pub month_labels: Vec<GanttLabel>,
}

/// A month label of the Gantt axis (FR-VIEW-016).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GanttLabel {
    /// The offset from the axis start.
    pub day: u32,
    /// The first day of the month, `YYYY-MM-DD`.
    pub date: String,
}

/// A Gantt bar, `from` ≤ `to` (FR-VIEW-014, FR-WI-014).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GanttSpan {
    /// The offset of the earlier date.
    pub from: u32,
    /// The offset of the later date.
    pub to: u32,
    /// True when the field that starts the bar is after the field that ends it.
    pub inverted: bool,
}

/// One row of the Gantt chart (FR-VIEW-006, FR-VIEW-015).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GanttRow {
    /// The Work Item id.
    pub wiid: u32,
    /// The Work Item title.
    pub title: String,
    /// `planstart` to `planend`, when both are set (FR-VIEW-004).
    pub plan: Option<GanttSpan>,
    /// The offset of the one plan date that is set, when exactly one is (FR-VIEW-011).
    pub plan_marker: Option<u32>,
    /// The history bar (FR-VIEW-005, FR-VIEW-012).
    pub history: Option<GanttHistory>,
    /// The offset of `closeddt`, when closed without `starteddt` (FR-VIEW-013).
    pub close_marker: Option<u32>,
}

/// The history bar of a Gantt row (FR-VIEW-005, FR-VIEW-012, FR-VIEW-014).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GanttHistory {
    /// The bar.
    pub span: GanttSpan,
    /// True when the Work Item is open and the bar ends at the current UTC date.
    pub open: bool,
}

/// A Sprint drawn on the Gantt chart (FR-VIEW-007).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GanttSprint {
    /// The Sprint id.
    pub id: u16,
    /// The Sprint name.
    pub name: String,
    /// `startdt` to `enddt`.
    pub span: GanttSpan,
}

/// A Release drawn on the Gantt chart (FR-VIEW-008, FR-VIEW-009).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GanttRelease {
    /// The Release id.
    pub id: u16,
    /// The Release name.
    pub name: String,
    /// The offset of `plandt`, when set.
    pub planned: Option<u32>,
    /// The offset of `releaseddt`, when set.
    pub released: Option<u32>,
}

// ---------------------------------------------------------------------------------------------
// Audit
// ---------------------------------------------------------------------------------------------

/// Item of `GET /projects/{p}/audit`: the structured fields only, no readable description
/// (audit-log.md; FR-AUD-010; LA30; W14).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditEntry {
    /// Id.
    pub id: u32,
    /// Date-time of the operation, `YYYY-MM-DDTHH:MM:SS.sssZ` (W15, FR-AUD-020).
    pub createddt: String,
    /// The user who performed it (FR-IDN-026).
    pub user: User,
    /// The `DEVICE-ID` the request came from (`GUI` for the WEBSITE).
    pub deviceid: String,
    /// `create`, `modify` or `delete`.
    pub action: String,
    /// The type of object affected.
    pub entity: String,
    /// The id of the object affected.
    pub entityid: u32,
    /// The changed fields of a `modify` entry, in the entity's field order; `null` for
    /// `create` and `delete`, and for a `modify` entry written before the migration
    /// (FR-AUD-017…021; W14).
    pub changes: Option<Vec<AuditChange>>,
}

/// One change object of an audit entry's `changes` (web-api.md Audit entries). The variants
/// are told apart by their members.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum AuditChange {
    /// The board column of a moved card: `{"field": "board_column", "board", "before",
    /// "after"}` (FR-AUD-021).
    BoardColumn {
        /// `board_column`.
        field: String,
        /// The board of the move.
        board: u16,
        /// The source column.
        before: u16,
        /// The target column.
        after: u16,
    },
    /// The card order of a column: `{"field": "card_order", "column"}` (FR-AUD-019).
    CardOrder {
        /// `card_order`.
        field: String,
        /// The reordered column.
        column: u16,
    },
    /// A long-text field, by name only: `{"field"}` (FR-AUD-019).
    NameOnly {
        /// The field name.
        field: String,
    },
    /// A field with its previous and new value, both always present, `null` for an absent
    /// value (FR-AUD-018).
    Values {
        /// The field name.
        field: String,
        /// The previous value.
        before: Option<AuditValue>,
        /// The new value.
        after: Option<AuditValue>,
    },
}

/// A non-null value of a changed field, in the field's own API form (web-api.md Audit
/// entries): a boolean, an id, a set or list of ids, or a text (names, dates, date-times,
/// colours, literals).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum AuditValue {
    /// `admin`, `revoked`.
    Bool(bool),
    /// A reference by id.
    Id(u32),
    /// A set (ascending) or an ordered list of ids.
    Ids(Vec<u32>),
    /// Any text form.
    Text(String),
}

/// `GET /projects/{p}/audit`.
pub type AuditListResponse = Page<AuditEntry>;

// ---------------------------------------------------------------------------------------------
// CLI login: token endpoint and own user (web-api.md W9, CLI login endpoints)
// ---------------------------------------------------------------------------------------------

/// The success body of `POST /api/v1/oauth/token`, both grants (RFC 6749 §5.1; web-api.md,
/// Token endpoint). `token_kind`, `access_expiresdt`, `expiresdt` and `device_id` are
/// extension members.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OAuthTokenResponse {
    /// The access credential `plnr_at_…`, or the setup token `plnr_st_…`.
    pub access_token: String,
    /// Always `Bearer`.
    pub token_type: String,
    /// Seconds until `access_expiresdt`: `28800` for `login`.
    pub expires_in: u64,
    /// The refresh credential `plnr_rt_…`; absent for a setup token.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_token: Option<String>,
    /// `login` or `setup-token`.
    pub token_kind: String,
    /// Expiry of the access credential, `YYYY-MM-DDTHH:MM:SSZ`.
    pub access_expiresdt: String,
    /// Expiry of the refresh credential (`login`) or of the setup token.
    pub expiresdt: String,
    /// The token's `DEVICE-ID`.
    pub device_id: String,
}

/// The error body of `POST /api/v1/oauth/token`: RFC 6749 §5.2 with the W2 members `code`,
/// `requirement` and `request_id` (web-api.md W9).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OAuthErrorResponse {
    /// `invalid_request`, `unsupported_grant_type`, `invalid_client` or `invalid_grant`.
    pub error: String,
    /// One human sentence.
    pub error_description: String,
    /// The stable planner code, for example `AUTH_CODE_INVALID`.
    pub code: String,
    /// The requirement the refusal enforces, when one applies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requirement: Option<String>,
    /// The request id (P7).
    pub request_id: String,
}

/// The token's own user in `GET /api/v1/me` (FR-AUTH-064).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeUser {
    /// The user `id`.
    pub id: u32,
    /// The profile `name`; `null` when absent.
    pub name: Option<String>,
    /// The name to display (FR-IDN-021); `null` without a name.
    pub display: Option<String>,
    /// The profile `displayname`; `null` when absent.
    pub displayname: Option<String>,
    /// The profile `email`; `null` when absent.
    pub email: Option<String>,
}

/// The token of the request in `GET /api/v1/me` (FR-AUTH-064).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeToken {
    /// The token id.
    pub id: u32,
    /// `login` or `setup-token`.
    pub kind: String,
    /// The token's `DEVICE-ID`.
    pub deviceid: String,
    /// Creation, `YYYY-MM-DDTHH:MM:SSZ`.
    pub issueddt: String,
    /// Last use (creation or latest refresh).
    pub refresheddt: String,
    /// Expiry of the token.
    pub expiresdt: String,
    /// Expiry of the access credential.
    pub access_expiresdt: String,
}

/// `GET /api/v1/me` (web-api.md, Own user and token).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeResponse {
    /// The token's user.
    pub user: MeUser,
    /// The token.
    pub token: MeToken,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_and_system_members_are_refused() {
        for body in [
            r#"{"title":"t","id":1}"#,
            r#"{"title":"t","closeddt":"2026-01-01T00:00:00Z"}"#,
            r#"{"title":"t","bogus":true}"#,
        ] {
            assert!(serde_json::from_str::<WorkItemCreateRequest>(body).is_err());
        }
        for body in [
            r#"{"text":"t","author":1}"#,
            r#"{"text":"t","createddt":"x"}"#,
        ] {
            assert!(serde_json::from_str::<CommentCreateRequest>(body).is_err());
        }
        assert!(serde_json::from_str::<CommentPatchRequest>(r#"{"editeddt":"x"}"#).is_err());
    }

    #[test]
    fn patch_distinguishes_omitted_from_null() {
        let omitted: WorkItemPatchRequest = serde_json::from_str("{}").unwrap();
        assert_eq!(omitted.parent, None);
        let cleared: WorkItemPatchRequest = serde_json::from_str(r#"{"parent":null}"#).unwrap();
        assert_eq!(cleared.parent, Some(None));
        let set: WorkItemPatchRequest = serde_json::from_str(r#"{"parent":7}"#).unwrap();
        assert_eq!(set.parent, Some(Some(7)));
        assert_eq!(
            serde_json::to_string(&cleared).unwrap(),
            r#"{"parent":null}"#
        );
        assert_eq!(serde_json::to_string(&omitted).unwrap(), "{}");
    }

    #[test]
    fn a_user_without_name_has_a_null_display() {
        let user = User {
            id: 3,
            display: None,
        };
        assert_eq!(
            serde_json::to_string(&user).unwrap(),
            r#"{"id":3,"display":null}"#
        );
    }

    #[test]
    fn a_page_carries_items_and_next() {
        let page = Page::<u8> {
            items: vec![1],
            next: None,
        };
        assert_eq!(
            serde_json::to_string(&page).unwrap(),
            r#"{"items":[1],"next":null}"#
        );
    }

    #[test]
    fn page_parameters_are_integers_only() {
        assert!(serde_json::from_str::<crate::pagination::PageQuery>(r#"{"limit":"x"}"#).is_err());
        let query: crate::pagination::PageQuery = serde_json::from_str(r#"{"limit":500}"#).unwrap();
        assert_eq!(query.limit, Some(500), "the bound is business validation");
    }
}

#[cfg(test)]
mod audit_change_tests {
    use super::{AuditChange, AuditValue};

    #[test]
    fn each_change_object_form_round_trips_to_its_variant() {
        let json = r#"[
            {"field": "board_column", "board": 2, "before": 5, "after": 6},
            {"field": "card_order", "column": 4},
            {"field": "desc"},
            {"field": "parent", "before": null, "after": 7},
            {"field": "tags", "before": [1, 3], "after": []},
            {"field": "admin", "before": false, "after": true},
            {"field": "closeddt", "before": null, "after": "2026-12-07T10:15:30.120Z"}
        ]"#;
        let changes: Vec<AuditChange> = serde_json::from_str(json).unwrap();
        assert!(matches!(
            changes[0],
            AuditChange::BoardColumn { board: 2, .. }
        ));
        assert!(matches!(
            changes[1],
            AuditChange::CardOrder { column: 4, .. }
        ));
        assert!(matches!(&changes[2], AuditChange::NameOnly { field } if field == "desc"));
        assert_eq!(
            changes[3],
            AuditChange::Values {
                field: "parent".to_owned(),
                before: None,
                after: Some(AuditValue::Id(7)),
            }
        );
        assert!(matches!(
            &changes[4],
            AuditChange::Values { after: Some(AuditValue::Ids(ids)), .. } if ids.is_empty()
        ));
        assert!(matches!(
            changes[5],
            AuditChange::Values {
                before: Some(AuditValue::Bool(false)),
                ..
            }
        ));
        let back: serde_json::Value = serde_json::to_value(&changes).unwrap();
        let original: serde_json::Value = serde_json::from_str(json).unwrap();
        assert_eq!(back, original);
    }
}
