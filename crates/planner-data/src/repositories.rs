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
    AuditEntry, Blocking, BlockingKey, Board, BoardCard, BoardCardKey, BoardColumn, Comment,
    NewAuditEntry, NewBoard, NewBoardColumn, NewComment, NewProject, NewProjectRole, NewRelease,
    NewSprint, NewTag, NewToken, NewTokenGrant, NewUser, NewWorkItem, Project, ProjectRole,
    ProjectSettings, Release, Session, Sprint, Tag, Token, TokenGrant, TokenGrantKey, User,
    WorkItem, WorkItemTag, WorkItemTagKey,
};
use planner_domain::enums::{PlatformAuditEntity, ProjectAuditEntity, ProjectState, WorkItemKind};
use planner_domain::ids::{
    AuditEntryId, BoardColumnId, BoardId, CommentId, ProjectId, ProjectRoleId, ReleaseId, SprintId,
    TagId, TokenId, UserId, WorkItemId,
};
use planner_domain::time::UtcDateTime;
use planner_domain::values::{
    IdpSubject, PhotoKey, ProjectName, SessionIdHash, TagName, TagValue, Title, TokenSecretHash,
};

use crate::backend::IDataBackend;
use crate::capabilities::{
    CentralScope, ICreateRepository, IDeleteRepository, IReadRepository, IRepository,
    IUpdateRepository,
};
use crate::error::DataError;
use crate::page::{LockMode, Page};

// =============================================================================================
// Central database `planner`
// =============================================================================================

// --- users -----------------------------------------------------------------------------------

/// Conditions of a `users` list. No condition is defined yet (R2).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UserFilter {}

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

    /// Active users whose `name`, `displayname` or `email` contains `term`, ignoring case and
    /// diacritics, ordered by the name to display (`displayname`, else `name`, else
    /// `User #<id>`) ignoring case and diacritics, ties by ascending id, at most `limit` rows
    /// (web-api.md User search; FR-ACC-020, FR-IDN-030). Serves both the project search and
    /// the administrator search (FR-ACC-019, FR-ACC-021). Each row is the user id and the name
    /// to display (`displayname`, else `name`; `None` when both are NULL, even though the row
    /// is ordered as `User #<id>`; FR-IDN-031). `term` is the trimmed search term; the data
    /// layer escapes it. Refuses `limit` = 0 (LA19).
    fn search_by_display_name(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        term: &str,
        limit: u16,
    ) -> impl Future<Output = Result<Vec<(UserId, Option<String>)>, DataError>> + Send;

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

/// Repository of `planner`.`tokens` (R C U). The entity is read with its grants; `create` and
/// `update` write only the `tokens` row ([`ITokenGrantRepository`] writes the grants).
pub trait ITokenRepository<B: IDataBackend>:
    IRepository<Scope = CentralScope, Id = TokenId, Entity = Token, Filter = TokenFilter>
    + IReadRepository<B>
    + ICreateRepository<B, New = NewToken>
    + IUpdateRepository<B>
{
    /// The token with this `secret_hash` (`uq_tokens_secret_hash`).
    fn find_by_secret_hash(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        secret_hash: &TokenSecretHash,
    ) -> impl Future<Output = Result<Option<Token>, DataError>> + Send;

    /// Sets `revoked = 1` on the tokens of `user` not yet revoked and returns their ids in
    /// ascending order (FR-IDN-012, FR-AUD-014). It locks those tokens (`SELECT … FOR UPDATE`)
    /// before the `UPDATE`, so it takes the business layer's transaction, not optional, like the
    /// locking reads (LA4, R5).
    fn revoke_all_of_user(
        &self,
        tx: &mut B::Tx<'_>,
        user: UserId,
    ) -> impl Future<Output = Result<Vec<TokenId>, DataError>> + Send;
}

// --- token_grants ----------------------------------------------------------------------------

/// Conditions of a `token_grants` list. The token is required, because the entity
/// ([`TokenGrant`]) does not carry it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenGrantFilter {
    /// Grants of this token.
    pub token: TokenId,
}

/// Repository of `planner`.`token_grants` (R C). Grants are fixed at issue (FR-AUTH-007); the
/// business layer creates each one from `NewToken::grants` in the token's transaction.
pub trait ITokenGrantRepository<B: IDataBackend>:
    IRepository<
        Scope = CentralScope,
        Id = TokenGrantKey,
        Entity = TokenGrant,
        Filter = TokenGrantFilter,
    > + IReadRepository<B>
    + ICreateRepository<B, New = NewTokenGrant>
{
    /// The grants of `token`, in ascending project id.
    fn list_by_token(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        token: TokenId,
    ) -> impl Future<Output = Result<Vec<TokenGrant>, DataError>> + Send;

    /// The tokens holding a grant on `project`, in ascending token id (FR-AUD-014), by a
    /// locking read: the grants on `project` locked with `mode`, current whatever the
    /// transaction's snapshot (data-integrity-and-concurrency.md L7).
    fn lock_tokens_on_project(
        &self,
        tx: &mut B::Tx<'_>,
        project: ProjectId,
        mode: LockMode,
    ) -> impl Future<Output = Result<Vec<TokenId>, DataError>> + Send;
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

/// Conditions of a `sprints` list. No condition is defined yet (R2).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SprintFilter {}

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

    /// Every Sprint, in ascending id, unpaginated: the Gantt view needs every element
    /// (web-api.md Pagination; FR-VIEW-003…010).
    fn list_all(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        project: &ProjectName,
    ) -> impl Future<Output = Result<Vec<Sprint>, DataError>> + Send;
}

// --- releases --------------------------------------------------------------------------------

/// Conditions of a `releases` list. No condition is defined yet (R2).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReleaseFilter {}

/// Repository of `planner_<project>`.`releases` (R C U D).
pub trait IReleaseRepository<B: IDataBackend>:
    IRepository<Scope = ProjectName, Id = ReleaseId, Entity = Release, Filter = ReleaseFilter>
    + IReadRepository<B>
    + ICreateRepository<B, New = NewRelease>
    + IUpdateRepository<B>
    + IDeleteRepository<B>
{
    /// Every Release, in ascending id, unpaginated: the Gantt view needs every element
    /// (web-api.md Pagination; FR-VIEW-003…010).
    fn list_all(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        project: &ProjectName,
    ) -> impl Future<Output = Result<Vec<Release>, DataError>> + Send;
}

// --- work_items ------------------------------------------------------------------------------

/// Conditions of a `work_items` list (web-api.md Resource map, FR-VIEW-006). `parent` selects
/// every child, open and closed, for `list_locked` in Work Item deletion.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorkItemFilter {
    /// Only Work Items assigned to this Sprint.
    pub sprint: Option<SprintId>,
    /// Only Work Items assigned to this Release.
    pub release: Option<ReleaseId>,
    /// Only children of this Work Item.
    pub parent: Option<WorkItemId>,
    /// Only Work Items of this kind.
    pub kind: Option<WorkItemKind>,
    /// Only open Work Items (`closeddt` NULL) when true; false selects open and closed ones.
    pub open_only: bool,
}

/// One row of the Work Item outline, the only read of the Work Item tree
/// (layered-architecture.md Work Item outline; FR-VIEW-021…025): a fact row (R4), not an
/// entity, read by [`IWorkItemRepository::list_outline`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkItemOutline {
    /// The Work Item id.
    pub id: WorkItemId,
    /// The kind; never [`WorkItemKind::Issue`].
    pub kind: WorkItemKind,
    /// The parent Work Item id, as stored.
    pub parent: Option<WorkItemId>,
    /// Whether the Work Item is closed (`closeddt` set).
    pub closed: bool,
    /// The title of an open Work Item; `None` when closed, since closed Work Items are never
    /// shown (FR-VIEW-021).
    pub title: Option<Title>,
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

    /// Every Work Item matching `filter`, in ascending id, unpaginated: the Gantt view needs
    /// every element (web-api.md Pagination; FR-VIEW-003…010).
    fn list_all(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        project: &ProjectName,
        filter: &WorkItemFilter,
    ) -> impl Future<Output = Result<Vec<WorkItem>, DataError>> + Send;

    /// The outline of every non-Issue Work Item, open and closed, in ascending id, unpaginated:
    /// one primary-key scan for the Work Item tree (layered-architecture.md Work Item outline;
    /// FR-VIEW-021…025). The title is read for open rows only.
    fn list_outline(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        project: &ProjectName,
    ) -> impl Future<Output = Result<Vec<WorkItemOutline>, DataError>> + Send;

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
}

// --- tags ------------------------------------------------------------------------------------

/// Conditions of a `tags` list. No condition is defined yet (R2).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TagFilter {}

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
}

// --- comments --------------------------------------------------------------------------------

/// Conditions of a `comments` list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommentFilter {
    /// Only comments of this Work Item (FR-CMT-002; `list_locked` in Work Item deletion).
    pub work_item: Option<WorkItemId>,
}

/// Repository of `planner_<project>`.`comments` (R C U D). No specific method.
pub trait ICommentRepository<B: IDataBackend>:
    IRepository<Scope = ProjectName, Id = CommentId, Entity = Comment, Filter = CommentFilter>
    + IReadRepository<B>
    + ICreateRepository<B, New = NewComment>
    + IUpdateRepository<B>
    + IDeleteRepository<B>
{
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
/// rows and their `board_columns` rows in one step, each with its own mode: S on the boards
/// and X on the columns for an operation that maintains cards or reorders a column, S on both
/// for a Work Item deletion, X on both for a board configuration change or a tag deletion. A
/// column is never locked S by a transaction that later needs it X.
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

/// Conditions of a `board_cards` list or card page.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BoardCardFilter {
    /// Only cards of this column.
    pub column: Option<BoardColumnId>,
    /// Only cards of this Work Item.
    pub wiid: Option<WorkItemId>,
    /// Only cards of Work Items assigned to this Sprint (web-api.md Board column pages).
    pub sprint: Option<SprintId>,
    /// Only cards of Work Items assigned to this Release (web-api.md Board column pages).
    pub release: Option<ReleaseId>,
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
    /// `MAX(position)` of `column`, `None` when the column has no card (FR-KBN-021), by a
    /// locking read: the column's last cards are locked with `mode`, so the maximum is current
    /// whatever the transaction's snapshot (data-integrity-and-concurrency.md L7).
    fn lock_max_position(
        &self,
        tx: &mut B::Tx<'_>,
        project: &ProjectName,
        column: BoardColumnId,
        mode: LockMode,
    ) -> impl Future<Output = Result<Option<u32>, DataError>> + Send;

    /// Inserts a card in `column` for each of `wiids`, in order, at `first_position`,
    /// `first_position + 1`, … (FR-KBN-021). The business layer computes `first_position` from
    /// [`IBoardCardRepository::lock_max_position`] under the X lock on the column (R6, L7).
    fn append(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        project: &ProjectName,
        column: BoardColumnId,
        first_position: u32,
        wiids: &[WorkItemId],
    ) -> impl Future<Output = Result<(), DataError>> + Send;

    /// Rewrites the positions of `column` to `1…n` in the order of `wiids` (FR-KBN-015).
    fn renumber(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        project: &ProjectName,
        column: BoardColumnId,
        wiids: &[WorkItemId],
    ) -> impl Future<Output = Result<(), DataError>> + Send;

    /// At most `limit` cards of `column` matching `filter`, after the card of `after`, in
    /// `(position, work_item_id)` order (`ix_board_cards_order`; web-api.md Board column pages).
    /// `next` is the Work Item of the last card of a full page. Returns
    /// [`DataError::NotFound`] when the card of `after` is not in the column. Refuses `limit` =
    /// 0 (LA19).
    fn page_after(
        &self,
        tx: Option<&mut B::Tx<'_>>,
        project: &ProjectName,
        column: BoardColumnId,
        filter: &BoardCardFilter,
        after: Option<WorkItemId>,
        limit: u16,
    ) -> impl Future<Output = Result<Page<BoardCard, WorkItemId>, DataError>> + Send;
}

// --- audit_log (project) ---------------------------------------------------------------------

/// Conditions of a project `audit_log` list. No condition is defined yet (R2).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProjectAuditLogFilter {}

/// Repository of `planner_<project>`.`audit_log` (R C). No update or delete exists
/// (FR-AUD-006).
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
}
