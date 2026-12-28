//! Request and response bodies of the WEB API (web-api.md Representation, Resource map; LA18).
//!
//! serde types only, shared by the server and the CLI. Rules of web-api.md Representation:
//!
//! * Members carry the functional field names (`kind`, `title`, `desc`, `parent`, `planstart`,
//!   `closeddt`, `sprint`, `release`, `wiid`, `author`, …); ids are JSON numbers. A request keeps
//!   the text of a number ([`Number`]), which the business layer reads and refuses (FR-PLT-036).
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
use crate::problem::ProblemData;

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

/// `GET /projects`: paged in project name order (web-api.md Project listing).
pub type ProjectListResponse = Page<ProjectItem>;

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
/// number) or a text, the user's `email` or the digits of the `id`, which the server resolves
/// among the active users (web-api.md W17, W20, Member designation, Work Item assignee;
/// FR-CLI-018). Any other JSON type does not parse (400 `INVALID_REQUEST`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum MemberUser {
    /// The user's `email`, compared without regard to letter case, or the `id` as text
    /// (FR-CLI-018). First, since a [`Number`] reads a text too.
    Text(String),
    /// The user id (FR-IDN-026).
    Id(Number),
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
#[allow(
    clippy::option_option,
    reason = "PATCH: omitted is unchanged, null clears (web-api.md Representation)"
)]
pub struct MemberPatchRequest {
    /// `owner`, `member` or `viewer`.
    /// `null` is refused with `REQUIRED` (FR-PLT-038).
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub role: Option<Option<String>>,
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

/// `GET`, `PATCH /projects/{p}/workitems/{id}`, `POST …/close`, `…/reopen`, `DELETE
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

/// `PUT /projects/{p}/workitems/{id}/tags/{tag_id}`: the Work Item as it stands after the
/// operation, and the tags that the one applied replaced (FR-TAG-016, FR-CLI-024).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TagApplication {
    /// The members of the Work Item, its `tags` included.
    #[serde(flatten)]
    pub detail: WorkItemDetail,
    /// The tags removed because they have the `name` of the tag applied; empty without one.
    pub replaced_tags: Vec<Tag>,
}

/// `GET /projects/{p}/workitems` takes the filter of web-api.md Work Item filter (W21) as raw
/// query pairs (`<field>`, `not[<field>]`, `or[<field>]`, `search`), besides `limit`, `offset`
/// and `order`; it has no typed query struct, since its keys are open-ended and repeatable.
///
/// `POST /projects/{p}/workitems` (FR-WI-002…005, FR-WI-025, FR-WI-038, FR-WI-039). Response:
/// [`WorkItem`].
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
    pub parent: Option<Number>,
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
    pub sprint: Option<Number>,
    /// The Release id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release: Option<Number>,
    /// The assignee: user id or `email`; absent or `null`, no assignee (FR-WI-038; W20).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assignee: Option<MemberUser>,
    /// The tags to apply in the same operation, each by its id or its written form and once;
    /// absent means none (FR-WI-039, FR-TAG-021; W23, W24).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<Number>,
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
    /// `null` is refused with `REQUIRED` (FR-PLT-038).
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub kind: Option<Option<String>>,
    /// The title.
    /// `null` is refused with `REQUIRED` (FR-PLT-038).
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<Option<String>>,
    /// The description.
    /// `null` is refused with `REQUIRED` (FR-PLT-038).
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub desc: Option<Option<String>>,
    /// The parent Work Item id; `null` clears it.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub parent: Option<Option<Number>>,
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
    /// The start date-time that `starteddt` was edited from: when `starteddt` is this value without
    /// its milliseconds, they are kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starteddt_stored: Option<String>,
    /// The Sprint id; `null` clears it.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub sprint: Option<Option<Number>>,
    /// The Release id; `null` clears it.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub release: Option<Option<Number>>,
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
#[allow(
    clippy::option_option,
    reason = "PATCH: omitted is unchanged, null clears (web-api.md Representation)"
)]
pub struct CommentPatchRequest {
    /// The text.
    /// `null` is refused with `REQUIRED` (FR-PLT-038).
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub text: Option<Option<String>>,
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
    /// `null` is refused with `REQUIRED` (FR-PLT-038).
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub name: Option<Option<String>>,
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
    /// `null` is refused with `REQUIRED` (FR-PLT-038).
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub name: Option<Option<String>>,
    /// The goal; `null` clears it.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub goal: Option<Option<String>>,
    /// Start date.
    /// `null` is refused with `REQUIRED` (FR-PLT-038).
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub startdt: Option<Option<String>>,
    /// End date.
    /// `null` is refused with `REQUIRED` (FR-PLT-038).
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub enddt: Option<Option<String>>,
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
    /// `null` is refused with `REQUIRED` (FR-PLT-038).
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub name: Option<Option<String>>,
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
    /// The tag column's WIP limit; `null` without one and for `open` and `closed`
    /// (FR-KBN-036, FR-KBN-037; W22).
    pub wip_limit: Option<u16>,
    /// The column's unfiltered card count exceeds `wip_limit`; `false` without a limit
    /// (FR-KBN-037; W22).
    pub wip_exceeded: bool,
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
    /// What a `PATCH` of the board passes back unchanged (FR-KBN-083).
    pub base: BoardBase,
}

/// The configuration of a board that a change of its name or of its tag columns starts from
/// (FR-KBN-068, FR-KBN-083): the `base` of every board returned, passed back unchanged as the
/// `base` of a [`BoardPatchRequest`]. A response always has both members.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoardBase {
    /// The name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The ids of the tags of the tag columns, in column order; a request may also give a tag by
    /// its written form (FR-TAG-021).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<Number>>,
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

/// One page of a column's cards, in card order; `total` equals the column's `count`
/// (web-api.md Board column pages, FR-PLT-033). The response of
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
    /// The column's cards under the filter, every page counted: equal to `cards.total`
    /// (FR-KBN-035; W22).
    pub count: u32,
    /// The tag column's WIP limit; `null` without one and for `open` and `closed`
    /// (FR-KBN-037; W22).
    pub wip_limit: Option<u16>,
    /// `count` > `wip_limit`; `false` without a limit (FR-KBN-037; W22).
    pub wip_exceeded: bool,
    /// The first page of cards under the filter: `offset` 0, `limit` 50.
    pub cards: CardPage,
}

/// `GET /projects/{p}/boards/{id}` (the filter of web-api.md Work Item filter, without
/// `state`): the board read (FR-KBN-004…006, FR-KBN-034, FR-KBN-035, FR-KBN-037). The
/// following card pages, `GET …/columns/{column_id}/cards`, take the same filter with `limit`
/// and `offset` as raw query pairs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardView {
    /// Id, unique within the project.
    pub id: u16,
    /// The name.
    pub name: String,
    /// In board order: `open`, the tag columns by position, `closed`.
    pub columns: Vec<BoardViewColumn>,
    /// What a `PATCH` of the board passes back unchanged (FR-KBN-083).
    pub base: BoardBase,
}

/// The Sprint and Release filters of `GET /projects/{p}/gantt` (FR-VIEW-006), which takes no
/// assignee filter (web-api.md Work Item assignee, Filter).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FilterQuery {
    /// The Sprint id to filter by, as given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sprint: Option<String>,
    /// The Release id to filter by, as given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release: Option<String>,
}

/// `POST /projects/{p}/boards` (FR-KBN-016, FR-KBN-022). Response: [`Board`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoardCreateRequest {
    /// The name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The tags of the intermediate columns, each by its id or its written form, in column
    /// order; absent means none (FR-TAG-021).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<Number>,
}

/// `PATCH /projects/{p}/boards/{id}` (`name`, ordered column tags, `base`) (FR-KBN-003,
/// FR-KBN-022, FR-KBN-023, FR-KBN-083). Response: [`Board`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(
    clippy::option_option,
    reason = "PATCH: omitted is unchanged, null clears (web-api.md Representation)"
)]
pub struct BoardPatchRequest {
    /// The name.
    /// `null` is refused with `REQUIRED` (FR-PLT-038).
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub name: Option<Option<String>>,
    /// The tags of the intermediate columns, each by its id or its written form, in the new
    /// column order (FR-TAG-021).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<Number>>,
    /// The `base` of the board as last read; absent is refused with `REQUIRED`, and a board that
    /// changed since with `KBN_BOARD_CHANGED` (FR-KBN-068, FR-KBN-083).
    /// `null` is refused with `REQUIRED` (FR-PLT-038).
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub base: Option<Option<BoardBase>>,
}

/// `POST /projects/{p}/boards/{id}/columns` (`tag`) (FR-KBN-084). Response: 200 [`Board`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ColumnCreateRequest {
    /// The tag of the new column, by its id or its written form (FR-TAG-021).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<Number>,
}

/// `PUT /projects/{p}/boards/{id}/columns/{column_id}/place` (`anchor`, `place`) (FR-KBN-070,
/// FR-KBN-084). Response: 200 [`Board`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ColumnPlaceRequest {
    /// The id of the neighbour column; the column itself, or one that is no tag column of the
    /// board, sends the column last.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<Number>,
    /// `before` or `after` the `anchor`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<String>,
}

/// `POST /projects/{p}/boards/{id}/moves` (`wiid`, `to` column ids; optional `from`, `anchor`,
/// `place`) (UC-KBN-001, FR-KBN-026, FR-KBN-029). Response: 200 [`WorkItemDetail`]
/// (FR-KBN-028, W12).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CardMoveRequest {
    /// The Work Item of the card.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wiid: Option<Number>,
    /// The source column id; absent, the column of the board holding the card (FR-KBN-029).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<Number>,
    /// The target column id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<Number>,
    /// The `wiid` of the neighbour card in the target column; given with `place` or not at
    /// all (FR-KBN-026).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<Number>,
    /// `before` or `after` the `anchor`; given with `anchor` or not at all (FR-KBN-026).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<String>,
}

/// `POST /projects/{p}/workitems/bulk` (W25; FR-VIEW-098…105): the Work Items, and the changes made
/// to each. An omitted member changes nothing; `null` clears a field. Response: [`BulkResult`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(
    clippy::option_option,
    reason = "PATCH: omitted is unchanged, null clears (web-api.md Representation)"
)]
pub struct BulkEditRequest {
    /// The Work Items, at most 100, each once; absent or empty is refused with `REQUIRED`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub wiids: Vec<Number>,
    /// `open` or `closed`.
    /// `null` is refused with `REQUIRED` (FR-PLT-038).
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub state: Option<Option<String>>,
    /// The assignee, a user id or an `email` (W20); `null` unassigns.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub assignee: Option<Option<MemberUser>>,
    /// The tags to apply, each by its id or its written form (FR-TAG-021).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub add_tags: Vec<Number>,
    /// The tags to remove, given as in `add_tags`; one that is in both ends removed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub remove_tags: Vec<Number>,
    /// The Sprint id; `null` clears it.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub sprint: Option<Option<Number>>,
    /// The Release id; `null` clears it.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub release: Option<Option<Number>>,
    /// The parent Work Item id; `null` clears it.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub parent: Option<Option<Number>>,
}

/// `POST /projects/{p}/sprints/{id}/assign`, `…/unassign`, `/projects/{p}/releases/{id}/assign`,
/// `…/unassign` (W11; FR-SPR-025…029, FR-REL-022…026), shorter forms of the bulk edit. Response:
/// [`BulkResult`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BulkAssignmentRequest {
    /// The Work Items, as in [`BulkEditRequest`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wiids: Option<Vec<Number>>,
}

/// The 200 body of a bulk edit, a bulk assignment or a bulk unassignment that was not refused as a
/// whole (FR-VIEW-105): each Work Item named is in exactly one of `changed`, `unchanged` and
/// `refused`, each in request order.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BulkResult {
    /// `all`: every Work Item was accepted; `some`: some were, and `refused` has the others;
    /// `none`: every one was refused, and nothing changed.
    pub outcome: String,
    /// What was done.
    #[serde(flatten)]
    pub items: BulkItems,
}

/// What a bulk edit did to the Work Items it treated.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BulkItems {
    /// The Work Items changed.
    pub changed: Vec<u32>,
    /// The Work Items accepted and left unchanged: everything asked was already so (FR-VIEW-100).
    pub unchanged: Vec<u32>,
    /// The Work Items of `changed` that lost a tag because it has the name of one applied
    /// (FR-TAG-016, FR-CLI-024).
    pub replaced_tags: Vec<ReplacedTags>,
    /// The Work Items refused, which are unchanged.
    pub refused: Vec<BulkRefusal>,
}

/// The tags that a bulk edit removed from a Work Item because each has the name of a tag applied.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplacedTags {
    /// The Work Item.
    pub id: u32,
    /// The tags removed, in ascending id.
    pub tags: Vec<Tag>,
}

/// A Work Item refused in a bulk edit: the refusal of the same change on that Work Item alone, with
/// the data it names (FR-VIEW-105, FR-PLT-010).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BulkRefusal {
    /// The id as given, which may name no Work Item.
    pub id: u32,
    /// The code of the refusal, as in a problem.
    pub code: String,
    /// The requirement it enforces, when one applies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requirement: Option<String>,
    /// One human sentence.
    pub detail: String,
    /// What it names.
    #[serde(flatten)]
    pub data: ProblemData,
}

/// What a bulk edit did before a failure, not a refusal, ended it: `bulk_progress` of that problem
/// (web-api.md Bulk edit). Each Work Item named is in one of `changed`, `unchanged`, `refused`,
/// `failed` and `not_reached`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BulkProgress {
    /// What was done, which stays.
    #[serde(flatten)]
    pub items: BulkItems,
    /// The Work Item at which it failed: read it, since its change may have been made.
    pub failed: u32,
    /// The Work Items not reached, which are unchanged.
    pub not_reached: Vec<u32>,
}

/// `PUT /projects/{p}/boards/{id}/columns/{column_id}/order`: an ordered `wiid` list
/// (FR-KBN-015, FR-KBN-025), or one `wiid` with `place` `start` or `end` (FR-KBN-043, W23).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ColumnOrderRequest {
    /// The `wiid`s of the cards named, in their new relative order; absent is the empty array.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub wiids: Vec<Number>,
    /// The one card of a reorder to an end, given with `place` (FR-KBN-043).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wiid: Option<Number>,
    /// `start` or `end`, given with `wiid` (FR-KBN-043).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<String>,
}

/// `PATCH /projects/{p}/boards/{id}/columns/{column_id}` (`wip_limit`) (FR-KBN-036; W22).
/// Response: [`Board`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(
    clippy::option_option,
    reason = "absent is refused, null clears (web-api.md Board column pages)"
)]
pub struct ColumnPatchRequest {
    /// The WIP limit: a JSON number, or its text, kept as text so that the business layer refuses
    /// one that is not a whole number from 1 to 65,535, as it does for the WEBSITE form; `null`
    /// or an empty text clears it; absent is refused with `REQUIRED`. Another JSON type is 400
    /// `INVALID_REQUEST`.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present"
    )]
    pub wip_limit: Option<Option<Number>>,
}

/// The text of a JSON number, or a JSON string as received: the business layer reads it and refuses
/// one that is not the number its field takes, naming the field (FR-PLT-036; web-api.md Field
/// numbers), as it does with the text of a form. It is also the type of a tag, by its id or its
/// written form (FR-TAG-021). A number with a fraction or an exponent keeps the fraction (`5.0`), so
/// that it is not taken for the digits of an id. Any other JSON type does not parse (400
/// `INVALID_REQUEST`).
///
/// Written as a JSON number when that number has the same text, else as a string: `007` stays
/// `"007"`, so that a refusal names what was given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Number(pub String);

impl Serialize for Number {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self
            .0
            .parse::<u64>()
            .ok()
            .filter(|n| n.to_string() == self.0)
        {
            Some(n) => serializer.serialize_u64(n),
            None => serializer.serialize_str(&self.0),
        }
    }
}

impl<'de> Deserialize<'de> for Number {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(NumberVisitor)
    }
}

/// Reads a [`Number`].
struct NumberVisitor;

impl serde::de::Visitor<'_> for NumberVisitor {
    type Value = Number;

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a number or a text")
    }

    fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<Number, E> {
        Ok(Number(v.to_string()))
    }

    fn visit_i64<E: serde::de::Error>(self, v: i64) -> Result<Number, E> {
        Ok(Number(v.to_string()))
    }

    fn visit_f64<E: serde::de::Error>(self, v: f64) -> Result<Number, E> {
        Ok(Number(format!("{v:?}")))
    }

    fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<Number, E> {
        Ok(Number(v.to_owned()))
    }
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
    /// The WIP limit of a tag column: `{"field": "wip_limit", "tag", "before", "after"}`, each
    /// limit a number or `null` (no limit) (FR-KBN-039).
    WipLimit {
        /// `wip_limit`.
        field: String,
        /// The tag of the column.
        tag: u16,
        /// The previous limit.
        before: Option<u16>,
        /// The new limit.
        after: Option<u16>,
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
        assert_eq!(set.parent, Some(Some(Number("7".to_owned()))));
        assert_eq!(
            serde_json::to_string(&cleared).unwrap(),
            r#"{"parent":null}"#
        );
        assert_eq!(serde_json::to_string(&omitted).unwrap(), "{}");
    }

    /// FR-PLT-036: the text of a number is kept for the business layer; a string is a number only
    /// where the member takes a text too.
    #[test]
    fn numbers_keep_their_text() {
        let read = |json: &str| serde_json::from_str::<Vec<Number>>(json).ok();
        let numbers = |texts: &[&str]| -> Vec<Number> {
            texts.iter().map(|t| Number((*t).to_owned())).collect()
        };
        assert_eq!(
            read(r#"[5,-1,1.5,5.0,1e2,4294967296,"12"," 12 ","abc","1e2",""]"#),
            Some(numbers(&[
                "5",
                "-1",
                "1.5",
                "5.0",
                "100.0",
                "4294967296",
                "12",
                " 12 ",
                "abc",
                "1e2",
                ""
            ]))
        );
        for refused in ["[true]", "[null]", "[[5]]", r#"[{"id":5}]"#] {
            assert_eq!(read(refused), None, "{refused}");
        }
        // A number is written as one only when that number has the same text, so that no tag is
        // written as another and a refusal names what was given.
        assert_eq!(
            serde_json::to_string(&numbers(&[
                "5",
                "007",
                "-1",
                "1.5",
                "1e2",
                "+5",
                "abc",
                "",
                "99999999999999999999"
            ]))
            .unwrap(),
            r#"[5,"007","-1","1.5","1e2","+5","abc","","99999999999999999999"]"#
        );
    }

    /// FR-CLI-018: a number is a user id; a text is an e-mail address, or an id as text.
    #[test]
    fn a_user_is_a_number_or_a_text() {
        let read = |json| serde_json::from_str::<MemberUser>(json).ok();
        assert_eq!(read("1.5"), Some(MemberUser::Id(Number("1.5".to_owned()))));
        assert_eq!(read(r#""7""#), Some(MemberUser::Text("7".to_owned())));
        assert_eq!(read("true"), None);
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

    /// FR-PLT-025: exactly the four members, and an offset of any 64-bit size.
    #[test]
    fn a_page_carries_items_total_limit_and_offset() {
        let page = Page::<u8> {
            items: vec![1],
            total: 120,
            limit: 50,
            offset: u64::MAX,
        };
        let text = r#"{"items":[1],"total":120,"limit":50,"offset":18446744073709551615}"#;
        assert_eq!(serde_json::to_string(&page).unwrap(), text);
        assert_eq!(serde_json::from_str::<Page<u8>>(text).unwrap(), page);
    }

    /// LA10, FR-PLT-024: the bounds and the number form are business validation, so the text
    /// is kept as given; no cursor parameter exists.
    #[test]
    fn page_parameters_are_kept_as_text_and_after_is_unknown() {
        use crate::pagination::PageQuery;
        let query: PageQuery = serde_json::from_str(r#"{"limit":"x","offset":"-1"}"#).unwrap();
        assert_eq!(query.limit.as_deref(), Some("x"));
        assert_eq!(query.offset.as_deref(), Some("-1"));
        assert_eq!(query.order, None);
        assert!(serde_json::from_str::<PageQuery>(r#"{"after":"1"}"#).is_err());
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
