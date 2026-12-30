//! Every `I<Table>Repository` (layered-architecture.md#repository-catalogue).
//!
//! One trait per table the business layer reads or writes (LA6), built from the capability
//! traits its table allows (LA5). Central repositories have `Scope = CentralScope`; project
//! repositories have `Scope = ProjectName` and receive the project per call (LA7). `Id`,
//! `Entity` and `New` are domain types (LA8, DM3); composite keys use the domain key structs
//! (R3). Only the `Filter` of each table is defined here (R2).
//!
//! Specific methods are those of the catalogue's "minimum" column. They return facts only (R4);
//! locking methods take `&mut B::Tx<'_>` and return rows in ascending primary key (R5).

use planner_domain::entities::{
    AuditEntry, AuthCode, Blocking, BlockingKey, Board, BoardCard, BoardCardKey, BoardColumn,
    Comment, NewAuditEntry, NewAuthCode, NewBoard, NewBoardColumn, NewComment, NewProject,
    NewProjectRole, NewRefreshCredential, NewRelease, NewSprint, NewTag, NewToken, NewUser,
    NewWorkItem, Project, ProjectRole, ProjectSettings, RefreshCredential, Release, Session,
    Sprint, Tag, Token, User, WorkItem, WorkItemTag, WorkItemTagKey,
};
use planner_domain::enums::{
    PlatformAuditEntity, ProjectAuditEntity, ProjectState, ReleaseState, Role, SprintState,
    TagType, UserState, WorkItemKind,
};
use planner_domain::ids::{
    AuditEntryId, BoardColumnId, BoardId, CommentId, ProjectId, ProjectRoleId, RefreshCredentialId,
    ReleaseId, SprintId, TagId, TokenId, UserId, WorkItemId,
};
use planner_domain::time::{UtcDate, UtcDateTime, UtcDateTimeMs};
use planner_domain::values::{
    CliDeviceId, CredentialHash, IdpSubject, PhotoKey, ProjectName, SessionIdHash, TagName,
    TagValue, Title,
};

use crate::backend::IDataBackend;
use crate::capabilities::{
    CentralScope, ICreateRepository, IDeleteRepository, IReadRepository, IRepository,
    IUpdateRepository,
};
use crate::error::DataError;
use crate::page::{LockMode, Page, PageRequest};
use crate::query::{AuditQuery, NameSearch, WorkItemQuery};

// =============================================================================================
// Central database `planner`
// =============================================================================================

// --- users -----------------------------------------------------------------------------------

/// Conditions of a `users` list. No condition is defined yet (R2).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UserFilter {}

/// The search of [`IUserRepository::search_by_display_name`], as the business layer decides it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UserSearch<'a> {
    /// The trimmed term; the data layer escapes it.
    pub term: &'a str,
    /// Whether deactivated users are left out.
    pub active_only: bool,
    /// The text that, followed by the id, orders a user without a name to display.
    pub nameless_prefix: &'a str,
    /// The most rows returned.
    pub limit: u16,
}

/// A user found by [`IUserRepository::search_by_display_name`], with the two names that the
/// business layer chooses the one to display from (FR-IDN-021).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserFound {
    /// The user.
    pub id: UserId,
    /// Column `name`.
    pub name: Option<String>,
    /// Column `displayname`.
    pub displayname: Option<String>,
}

/// The users that the list of the administrators wants, its conditions combined by AND; the default
/// has none.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UserListFilter {
    /// Only users in this state.
    pub state: Option<UserState>,
    /// Only the users that this free text finds.
    pub search: Option<NameSearch<UserId>>,
}

/// How many users are in each state, as [`IUserRepository::count_by_state`] counts them: a fact row
/// (R4).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UserCounts {
    /// `active`.
    pub active: u32,
    /// `deactivated`.
    pub deactivated: u32,
}

/// Repository of `planner`.`users` (R C U).
pub trait IUserRepository<B: IDataBackend>:
    IRepository<Scope = CentralScope, Id = UserId, Entity = User, Filter = UserFilter>
    + IReadRepository<B>
    + ICreateRepository<B, New = NewUser>
    + IUpdateRepository<B>
{
    /// The user with this `idp_subject` (`uq_users_idp_subject`).
    fn find_by_idp_subject(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        subject: &IdpSubject,
    ) -> impl Future<Output = Result<Option<User>, DataError>> + Send;

    /// Every user with `is_admin = 1`, locked with `mode`, in ascending id (FR-ACC-012,
    /// FR-ACC-016, FR-IDN-020). An empty result still locks the gap.
    fn lock_admins(
        &self,
        tx: &mut B::Tx<'_>,
        mode: LockMode,
    ) -> impl Future<Output = Result<Vec<User>, DataError>> + Send;

    /// The users `search` selects whose `name`, `displayname` or `email` contains its term,
    /// ignoring case and diacritics, ordered by `displayname`, else `name`, else the text `search`
    /// gives, ignoring case and diacritics, ties by ascending id, at most
    /// `limit` rows (web-api.md User search; FR-ACC-020, FR-IDN-030). Serves both the project
    /// search and the administrator search (FR-ACC-019, FR-ACC-021). Each row has both names as
    /// stored, whatever text orders it. Refuses `limit` = 0 (LA19).
    fn search_by_display_name(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        search: &UserSearch<'_>,
    ) -> impl Future<Output = Result<Vec<UserFound>, DataError>> + Send;

    /// A page of the users matching `filter`, with the exact total (R1), in the order of
    /// [`IUserRepository::search_by_display_name`]: `displayname`, `name` in its absence, else
    /// `nameless_prefix` followed by the id, without letter case and accents, then the id; `desc` is
    /// its exact reverse. The free text is compared with `displayname`, with `name` in its absence,
    /// and with `email`. A scan of `users`. Plain read. Refuses `limit` = 0 (LA19).
    fn list_by_display_name(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        filter: &UserListFilter,
        nameless_prefix: &str,
        page: &PageRequest,
    ) -> impl Future<Output = Result<Page<User>, DataError>> + Send;

    /// The users matching `filter` counted by state, in one statement. Plain read.
    fn count_by_state(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        filter: &UserListFilter,
    ) -> impl Future<Output = Result<UserCounts, DataError>> + Send;

    /// The ids of the users, active or not, whose `displayname`, or `name` in its absence, contains
    /// `text`, ignoring letter case and accents, in ascending id. `email` is not searched: the
    /// caller may show the answer to who may not see it. A scan of `users`. Plain read.
    fn ids_by_display_name(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        text: &str,
    ) -> impl Future<Output = Result<Vec<UserId>, DataError>> + Send;

    /// The id and `email` of every active user (`is_deactivated = 0`) whose `email` is not
    /// NULL, in ascending id: the candidates of a membership operation that designates the user
    /// by `email` (web-api.md Member designation, step 2; FR-CLI-018). The comparison is the
    /// caller's (Rust `str::to_lowercase`), not a collation's.
    fn list_active_emails(
        &self,
        tx: Option<&mut B::Tx<'_>>,
    ) -> impl Future<Output = Result<Vec<(UserId, String)>, DataError>> + Send;

    /// The users of `ids` that exist, each once, in ascending id, by primary key, in one statement
    /// whatever their number: the people that one answer names. Plain read.
    fn list_by_ids(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        ids: &[UserId],
    ) -> impl Future<Output = Result<Vec<User>, DataError>> + Send;

    /// Every non-NULL `photo_key` (photo sweep, architecture.md Periodic tasks).
    fn list_photo_keys(
        &self,
        tx: Option<&mut B::Tx<'_>>,
    ) -> impl Future<Output = Result<Vec<PhotoKey>, DataError>> + Send;
}

// --- projects --------------------------------------------------------------------------------

/// Conditions of a `projects` list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProjectFilter {
    /// Only projects in this state.
    pub state: Option<ProjectState>,
}

/// The projects that a list by name wants, its conditions combined by AND; the default has none.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProjectListFilter {
    /// Only projects in this state.
    pub state: Option<ProjectState>,
    /// Only the projects that this free text finds.
    pub search: Option<NameSearch<ProjectId>>,
}

/// Repository of `planner`.`projects` (R C U D).
pub trait IProjectRepository<B: IDataBackend>:
    IRepository<Scope = CentralScope, Id = ProjectId, Entity = Project, Filter = ProjectFilter>
    + IReadRepository<B>
    + ICreateRepository<B, New = NewProject>
    + IUpdateRepository<B>
    + IDeleteRepository<B>
{
    /// The project with this name (`uq_projects_name`).
    fn find_by_name(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        name: &ProjectName,
    ) -> impl Future<Output = Result<Option<Project>, DataError>> + Send;

    /// Takes X on the project `id` when nobody holds or waits for a lock on it: false, at once and
    /// with nothing locked, otherwise, and when there is no such project (`FOR UPDATE NOWAIT`). For
    /// an operation that can do without it and must stop no other.
    fn lock_if_free(
        &self,
        tx: &mut B::Tx<'_>,
        id: ProjectId,
    ) -> impl Future<Output = Result<bool, DataError>> + Send;

    /// A page of the projects matching `filter`, with the exact total (R1), by name in code point
    /// order, or that order reversed. Plain read. Refuses `limit` = 0 (LA19).
    fn list_by_name(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        filter: &ProjectListFilter,
        page: &PageRequest,
    ) -> impl Future<Output = Result<Page<Project>, DataError>> + Send;

    /// Every project in `state`, in ascending id.
    fn list_by_state(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        state: ProjectState,
    ) -> impl Future<Output = Result<Vec<Project>, DataError>> + Send;
}

// --- project_roles ---------------------------------------------------------------------------

/// Conditions of a `project_roles` list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProjectRoleFilter {
    /// Only roles in this project.
    pub project: Option<ProjectId>,
    /// Only roles of this user.
    pub user: Option<UserId>,
}

/// The members of one project that a list wants, its conditions combined by AND (BR-ACC-004).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberFilter {
    /// The project.
    pub project: ProjectId,
    /// Only members with this role.
    pub role: Option<Role>,
    /// Only the members that this free text finds.
    pub search: Option<NameSearch<UserId>>,
}

/// How many members have each role, as [`IProjectRoleRepository::count_members`] counts them: a fact
/// row (R4).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MemberCounts {
    /// `owner`.
    pub owner: u32,
    /// `member`.
    pub member: u32,
    /// `viewer`.
    pub viewer: u32,
}

/// Repository of `planner`.`project_roles` (R C U D).
pub trait IProjectRoleRepository<B: IDataBackend>:
    IRepository<
        Scope = CentralScope,
        Id = ProjectRoleId,
        Entity = ProjectRole,
        Filter = ProjectRoleFilter,
    > + IReadRepository<B>
    + ICreateRepository<B, New = NewProjectRole>
    + IUpdateRepository<B>
    + IDeleteRepository<B>
{
    /// The role of `user` in `project` (`uq_project_roles`).
    fn find_by_project_user(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        project: ProjectId,
        user: UserId,
    ) -> impl Future<Output = Result<Option<ProjectRole>, DataError>> + Send;

    /// The role of `user` in `project`, locked with `mode` through `uq_project_roles`. A missing
    /// row is locked as a gap, which blocks a concurrent insert (data-integrity-and-concurrency.md
    /// Permission check in writes).
    fn lock_by_project_user(
        &self,
        tx: &mut B::Tx<'_>,
        project: ProjectId,
        user: UserId,
        mode: LockMode,
    ) -> impl Future<Output = Result<Option<ProjectRole>, DataError>> + Send;

    /// The users with role `owner` in `project`, in ascending user id.
    fn list_owners(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        project: ProjectId,
    ) -> impl Future<Output = Result<Vec<UserId>, DataError>> + Send;

    /// A page of the roles of the members matching `filter`, with the exact total (R1). The order is
    /// that of [`IUserRepository::search_by_display_name`]: `displayname`, `name` in its absence,
    /// else `nameless_prefix` followed by the user id, without letter case and accents, then the user
    /// id; `desc` is its exact reverse (FR-ACC-028). The free text is compared with `displayname`,
    /// with `name` in its absence, and with `email`. Plain read.
    fn list_members(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        filter: &MemberFilter,
        nameless_prefix: &str,
        page: &PageRequest,
    ) -> impl Future<Output = Result<Page<ProjectRole>, DataError>> + Send;

    /// The members matching `filter` counted by role, in one statement. Plain read.
    fn count_members(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        filter: &MemberFilter,
    ) -> impl Future<Output = Result<MemberCounts, DataError>> + Send;

    /// The number of members of each project of `projects` that has one, in ascending project id, in
    /// one statement whatever their number. Plain read.
    fn count_members_of(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        projects: &[ProjectId],
    ) -> impl Future<Output = Result<Vec<(ProjectId, u32)>, DataError>> + Send;

    /// The owners of the projects of `projects`, in ascending project id, then user id, in one
    /// statement whatever their number. Plain read.
    fn list_owners_of(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        projects: &[ProjectId],
    ) -> impl Future<Output = Result<Vec<(ProjectId, UserId)>, DataError>> + Send;

    /// The projects where `user` has role `owner`, in ascending project id (FR-IDN-018).
    fn list_owned_projects(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        user: UserId,
    ) -> impl Future<Output = Result<Vec<ProjectId>, DataError>> + Send;

    /// Deletes every role of `user` and returns the number of rows deleted (FR-IDN-010).
    fn delete_all_of_user(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        user: UserId,
    ) -> impl Future<Output = Result<u64, DataError>> + Send;
}

// --- tokens ----------------------------------------------------------------------------------

/// Conditions of a `tokens` list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TokenFilter {
    /// Only tokens of this user.
    pub user: Option<UserId>,
}

/// Repository of `planner`.`tokens` (R C U). A token carries no grant (D29); `create` and
/// `update` write only the `tokens` row ([`IRefreshCredentialRepository`] writes the refresh
/// credentials of a `login` token).
pub trait ITokenRepository<B: IDataBackend>:
    IRepository<Scope = CentralScope, Id = TokenId, Entity = Token, Filter = TokenFilter>
    + IReadRepository<B>
    + ICreateRepository<B, New = NewToken>
    + IUpdateRepository<B>
{
    /// The token whose current access credential, or setup token, has this SHA-256
    /// (`uq_tokens_access_hash`; security.md, Request authentication).
    fn find_by_access_hash(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        access_hash: &CredentialHash,
    ) -> impl Future<Output = Result<Option<Token>, DataError>> + Send;

    /// A page of the active tokens of `user` at `now` (not revoked, `expiresdt` after `now`),
    /// in id order (`page.order`), and their total, as `list` (R1; the token list,
    /// FR-AUTH-044). Refuses `limit` = 0 (LA19).
    fn list_active_of_user(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        user: UserId,
        now: UtcDateTime,
        page: &PageRequest,
    ) -> impl Future<Output = Result<Page<Token>, DataError>> + Send;

    /// The active tokens of kind `login` of `user` bound to `deviceid` at `now`, locked X, in
    /// ascending id (FR-AUTH-048; security.md, Code exchange, step 3). The locking read goes
    /// through `ix_tokens_user`, so it locks every token row of the user it visits.
    fn lock_active_logins_on_device(
        &self,
        tx: &mut B::Tx<'_>,
        user: UserId,
        deviceid: &CliDeviceId,
        now: UtcDateTime,
    ) -> impl Future<Output = Result<Vec<Token>, DataError>> + Send;

    /// Sets `revoked = 1` on the tokens of `user` not yet revoked and returns their ids and
    /// devices, in ascending id (FR-IDN-012, FR-AUD-014, FR-AUD-016: each revocation is audited
    /// with the token's `DEVICE-ID`). It locks those tokens (`SELECT … FOR UPDATE`) before the
    /// `UPDATE`, so it takes the business layer's transaction, not optional, like the locking
    /// reads (LA4, R5).
    fn revoke_all_of_user(
        &self,
        tx: &mut B::Tx<'_>,
        user: UserId,
    ) -> impl Future<Output = Result<Vec<(TokenId, CliDeviceId)>, DataError>> + Send;
}

// --- refresh_credentials ---------------------------------------------------------------------

/// Conditions of a `refresh_credentials` list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RefreshCredentialFilter {
    /// Only the credentials of this token.
    pub token: Option<TokenId>,
}

/// Repository of `planner`.`refresh_credentials` (R C U D; D29, security.md Refresh). Every
/// refresh credential of a `login` token, current (`replaced = 0`) and replaced, so that the
/// reuse of a replaced one is recognised (FR-AUTH-053).
pub trait IRefreshCredentialRepository<B: IDataBackend>:
    IRepository<
        Scope = CentralScope,
        Id = RefreshCredentialId,
        Entity = RefreshCredential,
        Filter = RefreshCredentialFilter,
    > + IReadRepository<B>
    + ICreateRepository<B, New = NewRefreshCredential>
    + IUpdateRepository<B>
    + IDeleteRepository<B>
{
    /// The credential with this SHA-256 (`uq_refresh_credentials_hash`), plain read.
    fn find_by_secret_hash(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        secret_hash: &CredentialHash,
    ) -> impl Future<Output = Result<Option<RefreshCredential>, DataError>> + Send;

    /// Deletes the replaced credentials issued at or before `issued_until` (30 days old or
    /// more) and returns the number of rows deleted (FR-AUTH-070; the hourly purge,
    /// architecture.md Periodic tasks).
    fn delete_replaced_until(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        issued_until: UtcDateTime,
    ) -> impl Future<Output = Result<u64, DataError>> + Send;
}

// --- auth_codes ------------------------------------------------------------------------------

/// Conditions of an `auth_codes` list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AuthCodeFilter {
    /// Only the codes of this user.
    pub user: Option<UserId>,
}

/// Repository of `planner`.`auth_codes` (R C U D; D29, security.md Consent, Code exchange).
/// A login code is keyed by its SHA-256, supplied by the business layer (DM3).
pub trait IAuthCodeRepository<B: IDataBackend>:
    IRepository<
        Scope = CentralScope,
        Id = CredentialHash,
        Entity = AuthCode,
        Filter = AuthCodeFilter,
    > + IReadRepository<B>
    + ICreateRepository<B, New = NewAuthCode>
    + IUpdateRepository<B>
    + IDeleteRepository<B>
{
    /// Deletes the codes whose `expiresdt` is at or before `now` and returns the number of rows
    /// deleted (FR-AUTH-052; the hourly purge, architecture.md Periodic tasks).
    fn delete_expired(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        now: UtcDateTime,
    ) -> impl Future<Output = Result<u64, DataError>> + Send;
}

// --- sessions --------------------------------------------------------------------------------

/// Conditions of a `sessions` list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SessionFilter {
    /// Only sessions of this user.
    pub user: Option<UserId>,
}

/// Repository of `planner`.`sessions` (R C U D). A session is created as itself: its key is
/// computed by the business layer (DM3).
pub trait ISessionRepository<B: IDataBackend>:
    IRepository<Scope = CentralScope, Id = SessionIdHash, Entity = Session, Filter = SessionFilter>
    + IReadRepository<B>
    + ICreateRepository<B, New = Session>
    + IUpdateRepository<B>
    + IDeleteRepository<B>
{
    /// Sets `lastseendt` of the session, only while it is not earlier than the session's
    /// `createddt` (`ck_sessions_seen`, guarded in the statement). Returns false, and changes
    /// nothing, when no session has this id or its `createddt` is later than `lastseendt`; a
    /// touch with the unchanged value returns true.
    fn touch(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        id: &SessionIdHash,
        lastseendt: UtcDateTime,
    ) -> impl Future<Output = Result<bool, DataError>> + Send;

    /// Deletes every session of `user` and returns the number of rows deleted (FR-IDN-014).
    fn delete_all_of_user(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        user: UserId,
    ) -> impl Future<Output = Result<u64, DataError>> + Send;

    /// Deletes the sessions whose `lastseendt` is before `idle_before` and those whose
    /// `createddt` is before `created_before`, and returns the number of rows deleted
    /// (architecture.md Periodic tasks).
    fn delete_expired(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        idle_before: UtcDateTime,
        created_before: UtcDateTime,
    ) -> impl Future<Output = Result<u64, DataError>> + Send;
}

// --- audit_log (central) ---------------------------------------------------------------------

/// Conditions of a central `audit_log` list. No condition is defined yet (R2).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CentralAuditLogFilter {}

/// How many entries of an audit log have each action: a fact row (R4).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ActionCounts {
    /// `create`.
    pub create: u32,
    /// `modify`.
    pub modify: u32,
    /// `delete`.
    pub delete: u32,
}

/// One page of an audit log, read by [`ICentralAuditLogRepository::page`] and
/// [`IProjectAuditLogRepository::page`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditPage<E> {
    /// The page, with the exact total of the entries that the query wants (FR-PLT-025).
    pub page: Page<AuditEntry<E>>,
    /// The entries that the query finds without its action, by action.
    pub counts: ActionCounts,
    /// The entries that the counts of a whole project log had to read one by one: those after the
    /// stored counts ([`IProjectAuditLogRepository::store_count`]); 0 with a free text or a date.
    pub counted: u32,
}

/// Repository of `planner`.`audit_log` (R C). No update or delete exists (FR-AUD-006).
pub trait ICentralAuditLogRepository<B: IDataBackend>:
    IRepository<
        Scope = CentralScope,
        Id = AuditEntryId,
        Entity = AuditEntry<PlatformAuditEntity>,
        Filter = CentralAuditLogFilter,
    > + IReadRepository<B>
    + ICreateRepository<B, New = NewAuditEntry<PlatformAuditEntity>>
{
    /// Inserts every entry of `entries`. The business layer builds them with one `createddt`
    /// (L5).
    fn create_many(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        entries: &[NewAuditEntry<PlatformAuditEntity>],
    ) -> impl Future<Output = Result<(), DataError>> + Send;

    /// A page of the entries matching `query`, by id, with its exact total and the counts by
    /// action, on one snapshot (R1). The log stores no count, so `counted` is 0. Plain read.
    /// Refuses `limit` = 0 (LA19).
    fn page(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        query: &AuditQuery,
        page: &PageRequest,
    ) -> impl Future<Output = Result<AuditPage<PlatformAuditEntity>, DataError>> + Send;
}

// =============================================================================================
// Project database `planner_<project>`
// =============================================================================================

// --- project_settings ------------------------------------------------------------------------

/// Conditions of a `project_settings` list. No condition exists: the table has one row.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProjectSettingsFilter {}

/// Repository of `planner_<project>`.`project_settings` (R U). The X lock on id 1, the
/// serialisation point of FR-WI-023, is `get_locked`.
///
/// The table has the single row `id = 1`, so `Id` is `()`: its only value names that row.
pub trait IProjectSettingsRepository<B: IDataBackend>:
    IRepository<
        Scope = ProjectName,
        Id = (),
        Entity = ProjectSettings,
        Filter = ProjectSettingsFilter,
    > + IReadRepository<B>
    + IUpdateRepository<B>
{
}

// --- sprints ---------------------------------------------------------------------------------

/// Conditions of a `sprints` list, combined by AND (R2); the default has none.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SprintFilter {
    /// Only Sprints in this state.
    pub state: Option<SprintState>,
    /// Only the Sprints that this free text finds.
    pub search: Option<NameSearch<SprintId>>,
}

/// How many Sprints are in each state, as [`ISprintRepository::count_by_state`] counts them: a fact
/// row (R4).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SprintCounts {
    /// `planned`.
    pub planned: u32,
    /// `active`.
    pub active: u32,
    /// `closed`.
    pub closed: u32,
}

/// Repository of `planner_<project>`.`sprints` (R C U D).
pub trait ISprintRepository<B: IDataBackend>:
    IRepository<Scope = ProjectName, Id = SprintId, Entity = Sprint, Filter = SprintFilter>
    + IReadRepository<B>
    + ICreateRepository<B, New = NewSprint>
    + IUpdateRepository<B>
    + IDeleteRepository<B>
{
    /// The Sprint in state `active`, if any (FR-SPR-008).
    fn get_active(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        project: &ProjectName,
    ) -> impl Future<Output = Result<Option<Sprint>, DataError>> + Send;

    /// The id of the Sprint in state `active`, if any, by a locking read with `mode` through
    /// `uq_sprints_one_active` (`active_marker = 1`): with no match the read locks the gap, so a
    /// concurrent activation's index insert waits (FR-SPR-008; data-integrity-and-concurrency.md
    /// Rule enforcement).
    fn lock_active(
        &self,
        tx: &mut B::Tx<'_>,
        project: &ProjectName,
        mode: LockMode,
    ) -> impl Future<Output = Result<Option<SprintId>, DataError>> + Send;

    /// The Sprints matching `filter` counted by state, in one statement. Plain read.
    fn count_by_state(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        project: &ProjectName,
        filter: &SprintFilter,
    ) -> impl Future<Output = Result<SprintCounts, DataError>> + Send;
}

// --- releases --------------------------------------------------------------------------------

/// Conditions of a `releases` list, combined by AND (R2); the default has none.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReleaseFilter {
    /// Only Releases in this state.
    pub state: Option<ReleaseState>,
    /// Only the Releases that this free text finds.
    pub search: Option<NameSearch<ReleaseId>>,
}

/// How many Releases are in each state, as [`IReleaseRepository::count_by_state`] counts them: a fact
/// row (R4).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ReleaseCounts {
    /// Without a `releaseddt`.
    pub unreleased: u32,
    /// With a `releaseddt`.
    pub released: u32,
}

/// Repository of `planner_<project>`.`releases` (R C U D).
pub trait IReleaseRepository<B: IDataBackend>:
    IRepository<Scope = ProjectName, Id = ReleaseId, Entity = Release, Filter = ReleaseFilter>
    + IReadRepository<B>
    + ICreateRepository<B, New = NewRelease>
    + IUpdateRepository<B>
    + IDeleteRepository<B>
{
    /// The Releases matching `filter` counted by state, in one statement. Plain read.
    fn count_by_state(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        project: &ProjectName,
        filter: &ReleaseFilter,
    ) -> impl Future<Output = Result<ReleaseCounts, DataError>> + Send;
}

// --- work_items ------------------------------------------------------------------------------

/// Conditions of a `work_items` list, combined by AND: the conditions of the rule checks
/// (layered-architecture.md Repository catalogue). `parent` alone selects every child, open and
/// closed, for `list_locked` in Work Item deletion. The view filter of the Work Item list is the
/// [`WorkItemQuery`] of [`IWorkItemRepository::list_view`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorkItemFilter {
    /// Only Work Items assigned to this Sprint.
    pub sprint: Option<SprintId>,
    /// Only Work Items assigned to this Release.
    pub release: Option<ReleaseId>,
    /// Only children of this Work Item.
    pub parent: Option<WorkItemId>,
}

/// The children of one Work Item, as [`IWorkItemRepository::child_progress`] counts them
/// (FR-KBN-040): a fact row (R4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChildProgress {
    /// The parent Work Item.
    pub parent: WorkItemId,
    /// The number of its children, at least 1.
    pub total: u32,
    /// The number of those children that are closed.
    pub closed: u32,
}

/// How many Work Items share a kind, a state, a Sprint and the presence of an assignee: a fact row
/// (R4), not an entity, read by [`IWorkItemRepository::list_counts`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkItemCount {
    /// The kind.
    pub kind: WorkItemKind,
    /// Whether they are closed (`closeddt` set).
    pub closed: bool,
    /// The Sprint, as stored.
    pub sprint: Option<SprintId>,
    /// Whether they have an assignee.
    pub assigned: bool,
    /// The number of Work Items, at least 1.
    pub count: u32,
}

/// What Work Items are assigned to, for [`IWorkItemRepository::list_assigned`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssignedTo {
    /// A Sprint (`sprint_id`).
    Sprint(SprintId),
    /// A Release (`release_id`).
    Release(ReleaseId),
}

/// One Work Item assigned to a Sprint or a Release (layered-architecture.md Assigned Work Items;
/// FR-SPR-030…032, FR-REL-027): a fact row (R4), not an entity, read by
/// [`IWorkItemRepository::list_assigned`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssignedWorkItem {
    /// The Work Item id.
    pub id: WorkItemId,
    /// The kind.
    pub kind: WorkItemKind,
    /// The title.
    pub title: Title,
    /// Whether the Work Item is closed (`closeddt` set).
    pub closed: bool,
    /// The assignee, as stored.
    pub assignee: Option<UserId>,
}

/// One open Work Item of an assignee, with what places it among the others: a fact row (R4), not
/// an entity, read by [`IWorkItemRepository::list_open_of_assignee`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenWorkItem {
    /// The Work Item id.
    pub id: WorkItemId,
    /// The planned end.
    pub planend: Option<UtcDate>,
    /// The Sprint, as stored.
    pub sprint: Option<SprintId>,
}

/// The dates of one Work Item and the title that names them: a fact row (R4), not an entity, read
/// by [`IWorkItemRepository::list_dated`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatedWorkItem {
    /// The Work Item id.
    pub id: WorkItemId,
    /// The title.
    pub title: Title,
    /// The planned start.
    pub planstart: Option<UtcDate>,
    /// The planned end.
    pub planend: Option<UtcDate>,
    /// The start.
    pub starteddt: Option<UtcDateTimeMs>,
    /// The close.
    pub closeddt: Option<UtcDateTimeMs>,
}

/// Repository of `planner_<project>`.`work_items` (R C U D).
pub trait IWorkItemRepository<B: IDataBackend>:
    IRepository<Scope = ProjectName, Id = WorkItemId, Entity = WorkItem, Filter = WorkItemFilter>
    + IReadRepository<B>
    + ICreateRepository<B, New = NewWorkItem>
    + IUpdateRepository<B>
    + IDeleteRepository<B>
{
    /// The open children of `parent`, locked with `mode`, in ascending id (BR-CLS-001;
    /// `ix_work_items_parent`).
    fn lock_open_children(
        &self,
        tx: &mut B::Tx<'_>,
        project: &ProjectName,
        parent: WorkItemId,
        mode: LockMode,
    ) -> impl Future<Output = Result<Vec<WorkItemId>, DataError>> + Send;

    /// The open Work Items assigned to `sprint`, locked with `mode`, in ascending id
    /// (FR-SPR-009; `ix_work_items_sprint`).
    fn lock_open_of_sprint(
        &self,
        tx: &mut B::Tx<'_>,
        project: &ProjectName,
        sprint: SprintId,
        mode: LockMode,
    ) -> impl Future<Output = Result<Vec<WorkItemId>, DataError>> + Send;

    /// The open Work Items assigned to `release`, locked with `mode`, in ascending id
    /// (FR-REL-005; `ix_work_items_release`).
    fn lock_open_of_release(
        &self,
        tx: &mut B::Tx<'_>,
        project: &ProjectName,
        release: ReleaseId,
        mode: LockMode,
    ) -> impl Future<Output = Result<Vec<WorkItemId>, DataError>> + Send;

    /// The ids of every Work Item assigned to `to`, open and closed, locked with `mode` in
    /// `ix_work_items_sprint` or `ix_work_items_release` alone, in ascending id (FR-SPR-021,
    /// FR-REL-016). A change of a Work Item locks its row and then its index entries, so a read that
    /// went from the entry to the row could wait for it while it waits for the read (L3).
    fn lock_ids_assigned(
        &self,
        tx: &mut B::Tx<'_>,
        project: &ProjectName,
        to: AssignedTo,
        mode: LockMode,
    ) -> impl Future<Output = Result<Vec<WorkItemId>, DataError>> + Send;

    /// Every Work Item of the project, open and closed, counted by kind, state, Sprint and presence
    /// of an assignee, in no particular order, in one statement (FR-VIEW-116). A group without a
    /// Work Item is absent. Plain read.
    fn list_counts(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        project: &ProjectName,
    ) -> impl Future<Output = Result<Vec<WorkItemCount>, DataError>> + Send;

    /// Every Work Item assigned to `to`, open and closed, in ascending id, unpaginated, in one
    /// statement through `ix_work_items_sprint` or `ix_work_items_release`
    /// (layered-architecture.md Assigned Work Items; FR-SPR-030…034, FR-REL-027, FR-REL-028).
    /// Empty for an unknown Sprint or Release. Plain read.
    fn list_assigned(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        project: &ProjectName,
        to: AssignedTo,
    ) -> impl Future<Output = Result<Vec<AssignedWorkItem>, DataError>> + Send;

    /// Every open Work Item assigned to `assignee`, of every kind, in ascending id, unpaginated,
    /// in one statement through `ix_work_items_assignee` (FR-VIEW-107). Empty for an unknown user.
    /// Plain read. Refuses an id beyond its column (LA19).
    fn list_open_of_assignee(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        project: &ProjectName,
        assignee: UserId,
    ) -> impl Future<Output = Result<Vec<OpenWorkItem>, DataError>> + Send;

    /// A page of the Work Items matching `query`, in id order (`page.order`), and their total,
    /// as `list` (R1; the filtered Work Item list, layered-architecture.md Work Item query;
    /// FR-VIEW-002, FR-VIEW-035…046). Refuses `limit` = 0, an empty list in a condition and an
    /// id beyond its column (LA19).
    fn list_view(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        project: &ProjectName,
        query: &WorkItemQuery,
        page: &PageRequest,
    ) -> impl Future<Output = Result<Page<WorkItem>, DataError>> + Send;

    /// The number of Work Items matching `query` (R1; the counts of the Work Item list and of the
    /// `closed` column of a board, FR-VIEW-062, FR-KBN-035), through `ix_work_items_state` when the
    /// query states the state. Plain read. Refuses an invalid query (LA19).
    fn count_view(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        project: &ProjectName,
        query: &WorkItemQuery,
    ) -> impl Future<Output = Result<u32, DataError>> + Send;

    /// Every Work Item matching `filter` that has at least one of its four dates, with no more than
    /// a chart of dates shows, in ascending id, unpaginated, in one statement (FR-VIEW-003, FR-VIEW-015).
    /// Plain read.
    fn list_dated(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        project: &ProjectName,
        filter: &WorkItemFilter,
    ) -> impl Future<Output = Result<Vec<DatedWorkItem>, DataError>> + Send;

    /// For each Work Item of `parents` that has at least one child, its children's total and
    /// closed count, in ascending parent id: one `GROUP BY parent_id` statement through
    /// `ix_work_items_parent` (FR-KBN-040). A Work Item without children is absent. Plain read.
    fn child_progress(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        project: &ProjectName,
        parents: &[WorkItemId],
    ) -> impl Future<Output = Result<Vec<ChildProgress>, DataError>> + Send;

    /// The distinct users assigned to at least one Work Item of the project, in ascending id,
    /// through `ix_work_items_assignee` (FR-VIEW-034; the WEBSITE assignee filter options).
    fn list_assignees(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        project: &ProjectName,
    ) -> impl Future<Output = Result<Vec<UserId>, DataError>> + Send;

    /// The Work Items of `ids` that exist, each once, in ascending id, by primary key: the ends
    /// of the blocking links of one Work Item (FR-WI-009) and the Work Items an activity page
    /// names (FR-AUD-018). Plain read.
    fn list_by_ids(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        project: &ProjectName,
        ids: &[WorkItemId],
    ) -> impl Future<Output = Result<Vec<WorkItem>, DataError>> + Send;

    /// Clears `parent_id` and `parent_kind` of every child of `parent` (FR-WI-021,
    /// data-integrity-and-concurrency.md Work Item deletion step 3).
    fn clear_parent_of_children(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        project: &ProjectName,
        parent: WorkItemId,
    ) -> impl Future<Output = Result<(), DataError>> + Send;
}

// --- blockings -------------------------------------------------------------------------------

/// Conditions of a `blockings` list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BlockingFilter {
    /// Only links where this Work Item is the blocker or the blocked one (for `list_locked` in
    /// Work Item deletion, whose other end gives each counterpart).
    pub involving: Option<WorkItemId>,
}

/// Repository of `planner_<project>`.`blockings` (R C D). `create` takes the link itself and
/// returns its key.
pub trait IBlockingRepository<B: IDataBackend>:
    IRepository<Scope = ProjectName, Id = BlockingKey, Entity = Blocking, Filter = BlockingFilter>
    + IReadRepository<B>
    + ICreateRepository<B, New = Blocking>
    + IDeleteRepository<B>
{
    /// The open Issues blocking `blocked`, locked with `mode`, in ascending id (BR-CLS-002).
    fn lock_open_blockers(
        &self,
        tx: &mut B::Tx<'_>,
        project: &ProjectName,
        blocked: WorkItemId,
        mode: LockMode,
    ) -> impl Future<Output = Result<Vec<WorkItemId>, DataError>> + Send;

    /// Every link where `wiid` is the blocker or the blocked one, by a locking read of the two
    /// index ranges (`blockings` primary key prefix `blocker_id` and `ix_blockings_blocked`)
    /// with `mode`, in ascending key: the exact `blocks` and `blocked_by` sets of `wiid` until
    /// the commit (data-integrity-and-concurrency.md L8).
    fn lock_links_of(
        &self,
        tx: &mut B::Tx<'_>,
        project: &ProjectName,
        wiid: WorkItemId,
        mode: LockMode,
    ) -> impl Future<Output = Result<Vec<Blocking>, DataError>> + Send;

    /// Whether `to` is reachable from `from` by following links from blocker to blocked
    /// (`WITH RECURSIVE`; FR-WI-023), by a locking read: every link followed is locked with
    /// `mode`, so the answer is current whatever the transaction's snapshot
    /// (data-integrity-and-concurrency.md L7).
    fn lock_is_reachable(
        &self,
        tx: &mut B::Tx<'_>,
        project: &ProjectName,
        from: WorkItemId,
        to: WorkItemId,
        mode: LockMode,
    ) -> impl Future<Output = Result<bool, DataError>> + Send;

    /// For each Work Item of `blocked` that at least one open Issue blocks, the number of open
    /// Issues blocking it, in ascending id: one `GROUP BY blocked_id` statement through
    /// `ix_blockings_blocked` (FR-KBN-040, FR-WI-009). A Work Item no open Issue blocks is
    /// absent. Plain read.
    fn open_blocker_counts(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        project: &ProjectName,
        blocked: &[WorkItemId],
    ) -> impl Future<Output = Result<Vec<(WorkItemId, u32)>, DataError>> + Send;

    /// The number of open Work Items that at least one open Issue blocks, each counted once
    /// (FR-WI-009, FR-VIEW-117). One statement, plain read.
    fn count_open_blocked(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        project: &ProjectName,
    ) -> impl Future<Output = Result<u32, DataError>> + Send;
}

// --- tags ------------------------------------------------------------------------------------

/// Conditions of a `tags` list, combined by AND (R2); the default has none.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TagFilter {
    /// Only tags of this type (BR-TAG-004).
    pub tag_type: Option<TagType>,
    /// Only the tags that this free text finds, over the written form.
    pub search: Option<NameSearch<TagId>>,
}

/// How many tags are of each type, as [`ITagRepository::count_by_type`] counts them: a fact row
/// (R4).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TagCounts {
    /// Without a `value`.
    pub simple: u32,
    /// With a `value`.
    pub scoped: u32,
}

/// Repository of `planner_<project>`.`tags` (R C U D).
pub trait ITagRepository<B: IDataBackend>:
    IRepository<Scope = ProjectName, Id = TagId, Entity = Tag, Filter = TagFilter>
    + IReadRepository<B>
    + ICreateRepository<B, New = NewTag>
    + IUpdateRepository<B>
    + IDeleteRepository<B>
{
    /// The tag with this name and value (`uq_tags_name_value`); `None` is a simple tag.
    fn find_by_name_value(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        project: &ProjectName,
        name: &TagName,
        value: Option<&TagValue>,
    ) -> impl Future<Output = Result<Option<Tag>, DataError>> + Send;

    /// The ids of every tag with this name, simple and scoped, ascending, by an S locking read of
    /// the range of `name` in `uq_tags_name_value`: until the commit no other transaction renames
    /// or deletes one of them, nor, at REPEATABLE READ, which locks the gaps too, renames a tag into
    /// `name` or creates one with it (data-integrity-and-concurrency.md, One tag of each name). Always S and never the
    /// `tags` rows themselves, which a rename holds X while it waits for this range: a read that
    /// also locked the rows would deadlock with it.
    fn lock_ids_of_name(
        &self,
        tx: &mut B::Tx<'_>,
        project: &ProjectName,
        name: &TagName,
    ) -> impl Future<Output = Result<Vec<TagId>, DataError>> + Send;

    /// A page of the tags matching `filter`, with the exact total (R1), by `name` and then by
    /// `value`, each compared by code point, the tag without a `value` first; `desc` is the exact
    /// reverse (FR-TAG-022). Plain read.
    fn list_by_name(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        project: &ProjectName,
        filter: &TagFilter,
        page: &PageRequest,
    ) -> impl Future<Output = Result<Page<Tag>, DataError>> + Send;

    /// The tags matching `filter` counted by type, in one statement. Plain read.
    fn count_by_type(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        project: &ProjectName,
        filter: &TagFilter,
    ) -> impl Future<Output = Result<TagCounts, DataError>> + Send;
}

// --- work_item_tags --------------------------------------------------------------------------

/// Conditions of a `work_item_tags` list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorkItemTagFilter {
    /// Only assignments to this Work Item.
    pub wiid: Option<WorkItemId>,
    /// Only assignments of this tag.
    pub tag: Option<TagId>,
}

/// Repository of `planner_<project>`.`work_item_tags` (R C D). `create` takes the assignment
/// itself and returns its key.
pub trait IWorkItemTagRepository<B: IDataBackend>:
    IRepository<
        Scope = ProjectName,
        Id = WorkItemTagKey,
        Entity = WorkItemTag,
        Filter = WorkItemTagFilter,
    > + IReadRepository<B>
    + ICreateRepository<B, New = WorkItemTag>
    + IDeleteRepository<B>
{
    /// The Work Items carrying `tag`, in ascending id (`ix_work_item_tags_tag`).
    fn list_work_items_of_tag(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        project: &ProjectName,
        tag: TagId,
    ) -> impl Future<Output = Result<Vec<WorkItemId>, DataError>> + Send;

    /// The tags of `wiid`, in ascending id.
    fn list_tags_of_work_item(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        project: &ProjectName,
        wiid: WorkItemId,
    ) -> impl Future<Output = Result<Vec<TagId>, DataError>> + Send;

    /// The tag assignments of every Work Item of `wiids`, by a locking read of each one's
    /// primary-key range (prefix `work_item_id`) with `mode`, in ascending (`work_item_id`,
    /// `tag_id`): the exact tag sets of those Work Items until the commit
    /// (data-integrity-and-concurrency.md L8). One statement.
    fn lock_tags_of_work_items(
        &self,
        tx: &mut B::Tx<'_>,
        project: &ProjectName,
        wiids: &[WorkItemId],
        mode: LockMode,
    ) -> impl Future<Output = Result<Vec<WorkItemTag>, DataError>> + Send;

    /// Every tag of every Work Item of `wiids`, each with its [`Tag`] row, in ascending
    /// (`work_item_id`, `tag_id`): `work_item_tags` joined with `tags` in one statement (the
    /// card page read, business-outputs.md Board read). Plain read.
    fn list_tags_of_work_items(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        project: &ProjectName,
        wiids: &[WorkItemId],
    ) -> impl Future<Output = Result<Vec<(WorkItemId, Tag)>, DataError>> + Send;
}

// --- comments --------------------------------------------------------------------------------

/// Conditions of a `comments` list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommentFilter {
    /// Only comments of this Work Item (FR-CMT-002; `list_locked` in Work Item deletion).
    pub work_item: Option<WorkItemId>,
}

/// Repository of `planner_<project>`.`comments` (R C U D).
pub trait ICommentRepository<B: IDataBackend>:
    IRepository<Scope = ProjectName, Id = CommentId, Entity = Comment, Filter = CommentFilter>
    + IReadRepository<B>
    + ICreateRepository<B, New = NewComment>
    + IUpdateRepository<B>
    + IDeleteRepository<B>
{
    /// The comments of `ids` that exist, each once, in ascending id, by primary key: the
    /// comments of an activity page ([`IProjectAuditLogRepository::list_work_item_activity`]).
    /// Plain read.
    fn list_by_ids(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        project: &ProjectName,
        ids: &[CommentId],
    ) -> impl Future<Output = Result<Vec<Comment>, DataError>> + Send;
}

// --- boards ----------------------------------------------------------------------------------

/// Conditions of a `boards` list. No condition is defined yet (R2).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BoardFilter {}

/// Repository of `planner_<project>`.`boards` (R C U D). The entity is read with its columns;
/// `create` and `update` write only the `boards` row ([`IBoardColumnRepository`] writes the
/// columns). The X lock on the board before a column change (FR-KBN-024) is `get_locked` with
/// [`LockMode::Exclusive`]; `get_locked` and `list_locked` lock the columns with the board's
/// mode.
///
/// The boards and columns step of L3 (data-integrity-and-concurrency.md) locks the `boards`
/// rows and their `board_columns` rows in one step, each with its own mode: X on both for a
/// board configuration change or a tag deletion. An operation that only maintains cards reads the
/// boards without a lock (the project row it holds S keeps them, L11) and locks, later, only the
/// columns whose cards it orders.
pub trait IBoardRepository<B: IDataBackend>:
    IRepository<Scope = ProjectName, Id = BoardId, Entity = Board, Filter = BoardFilter>
    + IReadRepository<B>
    + ICreateRepository<B, New = NewBoard>
    + IUpdateRepository<B>
    + IDeleteRepository<B>
{
    /// The board `id` with its columns, read with locking reads (L7): the `boards` row locked
    /// with `board`, then its `board_columns` rows locked with `columns`, in ascending id (L3).
    /// `None`, with nothing beyond the board's key locked, when the board does not exist.
    fn lock_with_columns(
        &self,
        tx: &mut B::Tx<'_>,
        project: &ProjectName,
        id: BoardId,
        board: LockMode,
        columns: LockMode,
    ) -> impl Future<Output = Result<Option<Board>, DataError>> + Send;

    /// Every board of `project` with its columns, read with locking reads (L7): all `boards`
    /// rows locked with `boards`, then all `board_columns` rows locked with `columns`, each
    /// table in ascending id (L3).
    fn lock_all_with_columns(
        &self,
        tx: &mut B::Tx<'_>,
        project: &ProjectName,
        boards: LockMode,
        columns: LockMode,
    ) -> impl Future<Output = Result<Vec<Board>, DataError>> + Send;
}

// --- board_columns ---------------------------------------------------------------------------

/// Conditions of a `board_columns` list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BoardColumnFilter {
    /// Only columns of this board.
    pub board: Option<BoardId>,
}

/// Repository of `planner_<project>`.`board_columns` (R C U D). Under the X lock on the board,
/// the business layer creates the columns of `NewBoard::columns` and `Board::add_tag_column`,
/// deletes a column after `Board::remove_tag_column`, and updates the `position` of each column
/// a `Board` method moved.
pub trait IBoardColumnRepository<B: IDataBackend>:
    IRepository<
        Scope = ProjectName,
        Id = BoardColumnId,
        Entity = BoardColumn,
        Filter = BoardColumnFilter,
    > + IReadRepository<B>
    + ICreateRepository<B, New = NewBoardColumn>
    + IUpdateRepository<B>
    + IDeleteRepository<B>
{
    /// The columns defined by `tag`, each with its board, in ascending column id
    /// (data-integrity-and-concurrency.md Tag deletion step 1).
    fn list_columns_of_tag(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        project: &ProjectName,
        tag: TagId,
    ) -> impl Future<Output = Result<Vec<(BoardId, BoardColumnId)>, DataError>> + Send;
}

// --- board_cards -----------------------------------------------------------------------------

/// Conditions of a `board_cards` list. The filter of a card page is the [`WorkItemQuery`] of
/// [`IBoardCardRepository::page`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BoardCardFilter {
    /// Only cards of this column.
    pub column: Option<BoardColumnId>,
    /// Only cards of this Work Item.
    pub wiid: Option<WorkItemId>,
}

/// Repository of `planner_<project>`.`board_cards` (R C U D). `create` takes the card itself
/// and returns its key.
pub trait IBoardCardRepository<B: IDataBackend>:
    IRepository<
        Scope = ProjectName,
        Id = BoardCardKey,
        Entity = BoardCard,
        Filter = BoardCardFilter,
    > + IReadRepository<B>
    + ICreateRepository<B, New = BoardCard>
    + IUpdateRepository<B>
    + IDeleteRepository<B>
{
    /// `MAX(position)` of `column`, `None` when the column has no card (FR-KBN-021). Plain read, in
    /// a transaction of `IDataSource::begin_read_committed` that holds X on the column, which keeps
    /// every other writer of its positions out: a lock on its last card would only stop the
    /// operation that takes this card away (data-integrity-and-concurrency.md L10).
    fn max_position(
        &self,
        tx: &mut B::Tx<'_>,
        project: &ProjectName,
        column: BoardColumnId,
    ) -> impl Future<Output = Result<Option<u32>, DataError>> + Send;

    /// Every card of `column`, each row locked X through the primary key and through no other index,
    /// in ascending Work Item id. The deletion of a card locks its row and then its index entries, so
    /// a read that took an index entry first could wait for it while it waits for the read (L3).
    fn lock_cards_of_column(
        &self,
        tx: &mut B::Tx<'_>,
        project: &ProjectName,
        column: BoardColumnId,
    ) -> impl Future<Output = Result<Vec<BoardCard>, DataError>> + Send;

    /// Inserts a card in `column` for each of `wiids`, in order, at `first_position`,
    /// `first_position + 1`, … (FR-KBN-021). The business layer computes `first_position` from
    /// [`IBoardCardRepository::max_position`] under the X lock on the column (R6, L7).
    fn append(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        project: &ProjectName,
        column: BoardColumnId,
        first_position: u32,
        wiids: &[WorkItemId],
    ) -> impl Future<Output = Result<(), DataError>> + Send;

    /// Sets the position of each card of `positions` in `column`, in statements of many rows; the
    /// other cards of the column are not read or written, and a card that is not there is passed
    /// over. The business layer computes the positions (FR-KBN-015, FR-KBN-025) and gives only
    /// those that change, under the X lock on the column.
    fn set_positions(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        project: &ProjectName,
        column: BoardColumnId,
        positions: &[(WorkItemId, u32)],
    ) -> impl Future<Output = Result<(), DataError>> + Send;

    /// At most `limit` cards of `column` whose Work Item matches `query`, after skipping
    /// `offset` of them, in `(position, work_item_id)` order (`ix_board_cards_order`; web-api.md
    /// Board column pages), each with its Work Item: `board_cards` joined with `work_items` in
    /// one statement (business-outputs.md Board read, card page read; FR-KBN-034). Without a
    /// total: the business layer takes it from [`IBoardCardRepository::count_by_column`] in the
    /// same transaction. Refuses `limit` = 0 and an invalid query (LA19).
    fn page(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        project: &ProjectName,
        column: BoardColumnId,
        query: &WorkItemQuery,
        offset: u64,
        limit: u16,
    ) -> impl Future<Output = Result<Vec<(BoardCard, WorkItem)>, DataError>> + Send;

    /// At most `limit` cards of the column of `card`, from the place of `card` upwards: `card`
    /// itself first, then the ones before it in `(position, work_item_id)` order, the nearest
    /// first, each with its Work Item and only when it matches `query`. One statement over the
    /// range of the column in `ix_board_cards_order` (the place of a card on a filtered board,
    /// FR-KBN-034). Plain read. Refuses `limit` = 0 and an invalid query (LA19).
    fn page_up_to(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        project: &ProjectName,
        card: &BoardCard,
        query: &WorkItemQuery,
        limit: u16,
    ) -> impl Future<Output = Result<Vec<(BoardCard, WorkItem)>, DataError>> + Send;

    /// The number of cards of each of `columns`, under `query` when given (the cards whose Work
    /// Item matches it), in ascending column id, a column without such cards absent: one
    /// `GROUP BY column_id` statement (FR-KBN-035, FR-KBN-037). Plain read. Refuses an invalid
    /// query (LA19).
    fn count_by_column(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        project: &ProjectName,
        columns: &[BoardColumnId],
        query: Option<&WorkItemQuery>,
    ) -> impl Future<Output = Result<Vec<(BoardColumnId, u32)>, DataError>> + Send;
}

// --- audit_log (project) ---------------------------------------------------------------------

/// Conditions of a project `audit_log` list. No condition is defined yet (R2).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProjectAuditLogFilter {}

/// Which items [`IProjectAuditLogRepository::list_work_item_activity`] lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ActivityFilter {
    /// The comments and the audit entries.
    All,
    /// The comments only.
    Comments,
    /// The audit entries only.
    Entries,
}

/// One item of the activity of a Work Item, by its key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ActivityKey {
    /// An `audit_log` row with entity `workitem`.
    Entry(AuditEntryId),
    /// A `comments` row.
    Comment(CommentId),
}

/// One page of the activity of a Work Item, and what it has in all: fact rows (R4), read by
/// [`IProjectAuditLogRepository::list_work_item_activity`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActivityPage {
    /// The items of the page, in its order; empty at or beyond the end of the list.
    pub items: Vec<ActivityKey>,
    /// The comments of the Work Item, whatever the filter.
    pub comments: u32,
    /// The `workitem` audit entries of the Work Item, whatever the filter.
    pub entries: u32,
}

/// The two ends of the audit log of one Work Item, read by
/// [`IProjectAuditLogRepository::work_item_ends`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkItemEnds {
    /// Its `create` entry, if the log has one.
    pub created: Option<AuditEntry<ProjectAuditEntity>>,
    /// Its newest entry, whatever the action.
    pub newest: Option<AuditEntry<ProjectAuditEntity>>,
}

/// Repository of `planner_<project>`.`audit_log` (R C). No update or delete exists
/// (FR-AUD-006). The number of its oldest entries is stored in `audit_checkpoint` (D34), so that
/// a total does not count the whole log.
pub trait IProjectAuditLogRepository<B: IDataBackend>:
    IRepository<
        Scope = ProjectName,
        Id = AuditEntryId,
        Entity = AuditEntry<ProjectAuditEntity>,
        Filter = ProjectAuditLogFilter,
    > + IReadRepository<B>
    + ICreateRepository<B, New = NewAuditEntry<ProjectAuditEntity>>
{
    /// Inserts every entry of `entries`. The business layer builds them with one `createddt`
    /// (L5).
    fn create_many(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        project: &ProjectName,
        entries: &[NewAuditEntry<ProjectAuditEntity>],
    ) -> impl Future<Output = Result<(), DataError>> + Send;

    /// A page of the entries matching `query`, by id, with its exact total and the counts by
    /// action, on one snapshot (R1), and how many entries the counts read. Plain read. Refuses
    /// `limit` = 0 (LA19).
    fn page(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        project: &ProjectName,
        query: &AuditQuery,
        page: &PageRequest,
    ) -> impl Future<Output = Result<AuditPage<ProjectAuditEntity>, DataError>> + Send;

    /// The highest id in the log, `None` when it is empty. Plain read.
    fn last_id(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        project: &ProjectName,
    ) -> impl Future<Output = Result<Option<AuditEntryId>, DataError>> + Send;

    /// Stores the number of entries of each action up to `upto`, counting only those after the point stored
    /// before; false when that point is not before `upto`, or when another call moved it meanwhile.
    /// No transaction may still insert an entry with an id up to `upto`: the caller makes sure of
    /// it (data-integrity-and-concurrency.md, Total of the audit log), and no entry is ever deleted.
    fn store_count(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        project: &ProjectName,
        upto: AuditEntryId,
    ) -> impl Future<Output = Result<bool, DataError>> + Send;

    /// A page of the activity of `wiid`: its comments and its own audit entries (entity
    /// `workitem`), merged in ascending (`createddt` truncated to the second, entry before
    /// comment, id), or that order reversed (FR-CMT-002, FR-AUD-010). The dates are compared by
    /// the second because a comment stores no milliseconds and an entry does (D30). The page is one
    /// statement and the two counts, whatever `filter` and `page`, another, on one snapshot
    /// (R1); `ix_audit_log_entity` and `ix_comments_work_item`. Empty for an unknown Work Item.
    /// Plain read. Refuses `limit` = 0 (LA19).
    fn list_work_item_activity(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        project: &ProjectName,
        wiid: WorkItemId,
        filter: ActivityFilter,
        page: &PageRequest,
    ) -> impl Future<Output = Result<ActivityPage, DataError>> + Send;

    /// The entries of `ids` that exist, each once, in ascending id, by primary key: the entries
    /// of an activity page. Plain read.
    fn list_by_ids(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        project: &ProjectName,
        ids: &[AuditEntryId],
    ) -> impl Future<Output = Result<Vec<AuditEntry<ProjectAuditEntity>>, DataError>> + Send;

    /// The `create` entry and the newest entry (`createddt`, then id) of the Work Item `wiid`,
    /// through `ix_audit_log_entity` (FR-AUD-002). Plain read.
    fn work_item_ends(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        project: &ProjectName,
        wiid: WorkItemId,
    ) -> impl Future<Output = Result<WorkItemEnds, DataError>> + Send;
}
