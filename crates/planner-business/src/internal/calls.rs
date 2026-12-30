//! The specific methods of the project repositories that the units call outside the generated
//! plumbing (layered-architecture.md, Repository catalogue), each tagging its `DataError` with
//! the table and returning a future declared `Send`.
//!
//! A unit's future that awaits such a method directly is not provably `Send` once the backend
//! is a concrete type: auto-trait leakage through `&mut B::Tx<'_>` hits rustc's limitation
//! rust-lang/rust#100013 ("lifetime bound not satisfied"). Declared `Send` here, the bound is
//! proven once, generically, as the generated plumbing does.

use planner_data::backend::IDataBackend;
use planner_data::capabilities::CentralScope;
use planner_data::error::DataError;
use planner_data::page::{LockMode, Page, PageRequest};
use planner_data::query::{AuditQuery, WorkItemQuery};
use planner_data::repositories::{
    ActivityFilter, ActivityPage, AssignedTo, AssignedWorkItem, AuditPage, ChildProgress,
    DatedWorkItem, IAuthCodeRepository, IBlockingRepository, IBoardCardRepository,
    IBoardRepository, ICentralAuditLogRepository, ICommentRepository, IProjectAuditLogRepository,
    IProjectRepository, IProjectRoleRepository, IRefreshCredentialRepository, IReleaseRepository,
    ISessionRepository, ISprintRepository, ITagRepository, ITokenRepository, IUserRepository,
    IWorkItemRepository, IWorkItemTagRepository, MemberCounts, MemberFilter, OpenWorkItem,
    ProjectListFilter, ReleaseCounts, ReleaseFilter, SprintCounts, SprintFilter, TagCounts,
    TagFilter, UserCounts, UserFound, UserListFilter, UserSearch, WorkItemCount, WorkItemEnds,
    WorkItemFilter,
};
use std::collections::{BTreeMap, BTreeSet};

use planner_domain::entities::{
    AuditEntry, Blocking, Board, BoardCard, Comment, NewUser, Project, ProjectRole,
    RefreshCredential, Sprint, Tag, Token, User, WorkItem, WorkItemTag,
};
use planner_domain::enums::{PlatformAuditEntity, ProjectAuditEntity, ProjectState};
use planner_domain::ids::{
    AuditEntryId, BoardColumnId, BoardId, CommentId, ProjectId, ReleaseId, SprintId, TagId,
    TokenId, UserId, WorkItemId,
};
use planner_domain::time::UtcDateTime;
use planner_domain::values::{
    CliDeviceId, CredentialHash, IdpSubject, PhotoKey, ProjectName, SessionIdHash, TagName,
    TagValue,
};

use crate::internal::outputs::NAMELESS_PREFIX;
use crate::internal::plumbing::central::{
    auth_codes, project_roles, projects, refresh_credentials, sessions, tokens, users,
};
use crate::internal::plumbing::project::{
    audit_log, blockings, board_cards, boards, comments, releases, sprints, tags, work_item_tags,
    work_items,
};
use crate::internal::tx_runner::{OnTable, OpError};

/// `IWorkItemTagRepository::list_tags_of_work_item`, plain read.
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn tags_of_work_item<'a, B, R>(
    repository: &'a R,
    project: &'a ProjectName,
    wiid: WorkItemId,
) -> impl Future<Output = Result<Vec<TagId>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IWorkItemTagRepository<B> + Sync,
{
    async move {
        repository
            .list_tags_of_work_item(None, project, wiid)
            .await
            .on(work_item_tags::TABLE)
    }
}

/// `IBlockingRepository::lock_is_reachable` (FR-WI-023; L7).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn lock_is_reachable<'a, B, R>(
    repository: &'a R,
    tx: &'a mut B::Tx<'_>,
    project: &'a ProjectName,
    (from, to): (WorkItemId, WorkItemId),
    mode: LockMode,
) -> impl Future<Output = Result<bool, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IBlockingRepository<B> + Sync,
{
    async move {
        repository
            .lock_is_reachable(tx, project, from, to, mode)
            .await
            .on(blockings::TABLE)
    }
}

/// `ISprintRepository::lock_active` (FR-SPR-008).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn lock_active_sprint<'a, B, R>(
    repository: &'a R,
    tx: &'a mut B::Tx<'_>,
    project: &'a ProjectName,
    mode: LockMode,
) -> impl Future<Output = Result<Option<SprintId>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: ISprintRepository<B> + Sync,
{
    async move {
        repository
            .lock_active(tx, project, mode)
            .await
            .on(sprints::TABLE)
    }
}

/// `ISprintRepository::count_by_state`, plain read in `tx`: the Sprints of `filter` by state.
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn sprints_by_state<'a, B, R>(
    repository: &'a R,
    tx: &'a mut B::Tx<'_>,
    project: &'a ProjectName,
    filter: &'a SprintFilter,
) -> impl Future<Output = Result<SprintCounts, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: ISprintRepository<B> + Sync,
{
    async move {
        repository
            .count_by_state(Some(tx), project, filter)
            .await
            .on(sprints::TABLE)
    }
}

/// `ITagRepository::list_by_name`, plain read in `tx`: a page of the tags of `filter`.
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn tags_by_name<'a, B, R>(
    repository: &'a R,
    tx: &'a mut B::Tx<'_>,
    project: &'a ProjectName,
    filter: &'a TagFilter,
    page: &'a PageRequest,
) -> impl Future<Output = Result<Page<Tag>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: ITagRepository<B> + Sync,
{
    async move {
        repository
            .list_by_name(Some(tx), project, filter, page)
            .await
            .on(tags::TABLE)
    }
}

/// `ITagRepository::count_by_type`, plain read in `tx`: the tags of `filter` by type.
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn tags_by_type<'a, B, R>(
    repository: &'a R,
    tx: &'a mut B::Tx<'_>,
    project: &'a ProjectName,
    filter: &'a TagFilter,
) -> impl Future<Output = Result<TagCounts, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: ITagRepository<B> + Sync,
{
    async move {
        repository
            .count_by_type(Some(tx), project, filter)
            .await
            .on(tags::TABLE)
    }
}

/// `IProjectRoleRepository::list_members`, plain read in `tx`: a page of the members of `filter`, by
/// name to display; `User #<id>` orders a user without one (FR-ACC-028, FR-IDN-030).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn members<'a, B, R>(
    repository: &'a R,
    tx: &'a mut B::Tx<'_>,
    filter: &'a MemberFilter,
    page: &'a PageRequest,
) -> impl Future<Output = Result<Page<ProjectRole>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IProjectRoleRepository<B> + Sync,
{
    async move {
        repository
            .list_members(Some(tx), filter, NAMELESS_PREFIX, page)
            .await
            .on(project_roles::TABLE)
    }
}

/// `IProjectRoleRepository::count_members`, plain read in `tx`: the members of `filter` by role.
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn members_by_role<'a, B, R>(
    repository: &'a R,
    tx: &'a mut B::Tx<'_>,
    filter: &'a MemberFilter,
) -> impl Future<Output = Result<MemberCounts, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IProjectRoleRepository<B> + Sync,
{
    async move {
        repository
            .count_members(Some(tx), filter)
            .await
            .on(project_roles::TABLE)
    }
}

/// `IProjectRoleRepository::find_by_project_user`, plain read in `tx`: the role of `user` in
/// `project`.
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn role_of<'a, B, R>(
    repository: &'a R,
    tx: &'a mut B::Tx<'_>,
    project: ProjectId,
    user: UserId,
) -> impl Future<Output = Result<Option<ProjectRole>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IProjectRoleRepository<B> + Sync,
{
    async move {
        repository
            .find_by_project_user(Some(tx), project, user)
            .await
            .on(project_roles::TABLE)
    }
}

/// `IReleaseRepository::count_by_state`, plain read in `tx`: the Releases of `filter` by state.
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn releases_by_state<'a, B, R>(
    repository: &'a R,
    tx: &'a mut B::Tx<'_>,
    project: &'a ProjectName,
    filter: &'a ReleaseFilter,
) -> impl Future<Output = Result<ReleaseCounts, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IReleaseRepository<B> + Sync,
{
    async move {
        repository
            .count_by_state(Some(tx), project, filter)
            .await
            .on(releases::TABLE)
    }
}

/// `IWorkItemRepository::lock_ids_assigned` (FR-SPR-021, FR-REL-016).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn lock_ids_assigned<'a, B, R>(
    repository: &'a R,
    tx: &'a mut B::Tx<'_>,
    project: &'a ProjectName,
    to: AssignedTo,
    mode: LockMode,
) -> impl Future<Output = Result<Vec<WorkItemId>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IWorkItemRepository<B> + Sync,
{
    async move {
        repository
            .lock_ids_assigned(tx, project, to, mode)
            .await
            .on(work_items::TABLE)
    }
}

/// `IWorkItemRepository::lock_open_of_sprint` (FR-SPR-009).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn lock_open_of_sprint<'a, B, R>(
    repository: &'a R,
    tx: &'a mut B::Tx<'_>,
    project: &'a ProjectName,
    sprint: SprintId,
    mode: LockMode,
) -> impl Future<Output = Result<Vec<WorkItemId>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IWorkItemRepository<B> + Sync,
{
    async move {
        repository
            .lock_open_of_sprint(tx, project, sprint, mode)
            .await
            .on(work_items::TABLE)
    }
}

/// `IWorkItemRepository::lock_open_of_release` (FR-REL-005).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn lock_open_of_release<'a, B, R>(
    repository: &'a R,
    tx: &'a mut B::Tx<'_>,
    project: &'a ProjectName,
    release: ReleaseId,
    mode: LockMode,
) -> impl Future<Output = Result<Vec<WorkItemId>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IWorkItemRepository<B> + Sync,
{
    async move {
        repository
            .lock_open_of_release(tx, project, release, mode)
            .await
            .on(work_items::TABLE)
    }
}

/// `IWorkItemRepository::clear_parent_of_children` in `tx` (FR-WI-021).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn clear_parent_of_children<'a, B, R>(
    repository: &'a R,
    tx: &'a mut B::Tx<'_>,
    project: &'a ProjectName,
    parent: WorkItemId,
) -> impl Future<Output = Result<(), OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IWorkItemRepository<B> + Sync,
{
    async move {
        repository
            .clear_parent_of_children(Some(tx), project, parent)
            .await
            .on(work_items::TABLE)
    }
}

/// `IWorkItemRepository::list_assignees`: the distinct assignees of the project's Work Items,
/// ascending (FR-VIEW-034).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn list_assignees<'a, B, R>(
    repository: &'a R,
    tx: Option<&'a mut B::Tx<'_>>,
    project: &'a ProjectName,
) -> impl Future<Output = Result<Vec<UserId>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IWorkItemRepository<B> + Sync,
{
    async move {
        repository
            .list_assignees(tx, project)
            .await
            .on(work_items::TABLE)
    }
}

/// `IBoardRepository::lock_with_columns` in `tx`: the boards and columns step of L3 for the
/// board `id`, the board locked with `board` and its columns with `columns`.
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn lock_board<'a, B, R>(
    repository: &'a R,
    tx: &'a mut B::Tx<'_>,
    project: &'a ProjectName,
    id: BoardId,
    (board, columns): (LockMode, LockMode),
) -> impl Future<Output = Result<Option<Board>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IBoardRepository<B> + Sync,
{
    async move {
        repository
            .lock_with_columns(tx, project, id, board, columns)
            .await
            .on(boards::TABLE)
    }
}

/// `IBoardRepository::lock_all_with_columns` in `tx`: the boards and columns step of L3 for
/// every board, the boards locked with `board_mode` and the columns with `column_mode`.
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn lock_boards<'a, B, R>(
    repository: &'a R,
    tx: &'a mut B::Tx<'_>,
    project: &'a ProjectName,
    (board_mode, column_mode): (LockMode, LockMode),
) -> impl Future<Output = Result<Vec<Board>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IBoardRepository<B> + Sync,
{
    async move {
        repository
            .lock_all_with_columns(tx, project, board_mode, column_mode)
            .await
            .on(boards::TABLE)
    }
}

/// `IBoardCardRepository::page`, plain read, in `tx` when given: each card with its Work Item,
/// one statement, without the total (business-outputs.md Board read).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn card_page<'a, B, R>(
    repository: &'a R,
    tx: Option<&'a mut B::Tx<'_>>,
    project: &'a ProjectName,
    (column, query): (BoardColumnId, &'a WorkItemQuery),
    offset: u64,
    limit: u16,
) -> impl Future<Output = Result<Vec<(BoardCard, WorkItem)>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IBoardCardRepository<B> + Sync,
{
    async move {
        repository
            .page(tx, project, column, query, offset, limit)
            .await
            .on(board_cards::TABLE)
    }
}

/// `IBoardCardRepository::page_up_to`, plain read in `tx` when given: `card`, then the cards
/// before it in its column, the nearest first, those that match `query` only.
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn cards_up_to<'a, B, R>(
    repository: &'a R,
    tx: Option<&'a mut B::Tx<'_>>,
    project: &'a ProjectName,
    card: &'a BoardCard,
    query: &'a WorkItemQuery,
    limit: u16,
) -> impl Future<Output = Result<Vec<(BoardCard, WorkItem)>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IBoardCardRepository<B> + Sync,
{
    async move {
        repository
            .page_up_to(tx, project, card, query, limit)
            .await
            .on(board_cards::TABLE)
    }
}

/// `IBoardCardRepository::count_by_column`, plain read in `tx` when given: the cards of each
/// of `columns`, under `query` when given (FR-KBN-035, FR-KBN-037).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn count_by_column<'a, B, R>(
    repository: &'a R,
    tx: Option<&'a mut B::Tx<'_>>,
    project: &'a ProjectName,
    columns: &'a [BoardColumnId],
    query: Option<&'a WorkItemQuery>,
) -> impl Future<Output = Result<BTreeMap<BoardColumnId, u32>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IBoardCardRepository<B> + Sync,
{
    async move {
        Ok(repository
            .count_by_column(tx, project, columns, query)
            .await
            .on(board_cards::TABLE)?
            .into_iter()
            .collect())
    }
}

/// `IWorkItemRepository::list_view`, plain read: one page of the filtered Work Item list
/// (FR-VIEW-002, FR-VIEW-035).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn list_view<'a, B, R>(
    repository: &'a R,
    tx: Option<&'a mut B::Tx<'_>>,
    project: &'a ProjectName,
    query: &'a WorkItemQuery,
    page: &'a PageRequest,
) -> impl Future<Output = Result<Page<WorkItem>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IWorkItemRepository<B> + Sync,
{
    async move {
        repository
            .list_view(tx, project, query, page)
            .await
            .on(work_items::TABLE)
    }
}

/// `IWorkItemRepository::count_view`, plain read in `tx` when given: the Work Items that match
/// `query`, open and closed (FR-VIEW-062, FR-KBN-035).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn count_view<'a, B, R>(
    repository: &'a R,
    tx: Option<&'a mut B::Tx<'_>>,
    project: &'a ProjectName,
    query: &'a WorkItemQuery,
) -> impl Future<Output = Result<u32, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IWorkItemRepository<B> + Sync,
{
    async move {
        repository
            .count_view(tx, project, query)
            .await
            .on(work_items::TABLE)
    }
}

/// `IWorkItemRepository::list_dated`, plain read: the Work Items of `filter` that have a date, for
/// the Gantt chart (FR-VIEW-003).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn dated_work_items<'a, B, R>(
    repository: &'a R,
    project: &'a ProjectName,
    filter: &'a WorkItemFilter,
) -> impl Future<Output = Result<Vec<DatedWorkItem>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IWorkItemRepository<B> + Sync,
{
    async move {
        repository
            .list_dated(None, project, filter)
            .await
            .on(work_items::TABLE)
    }
}

/// `IUserRepository::list_by_ids`, plain read in `tx` when given: the users that one answer names,
/// by id, in one statement.
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn users_by_ids<'a, B, R>(
    repository: &'a R,
    tx: Option<&'a mut B::Tx<'_>>,
    ids: &'a [UserId],
) -> impl Future<Output = Result<BTreeMap<UserId, User>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IUserRepository<B> + Sync,
{
    async move {
        Ok(repository
            .list_by_ids(tx, ids)
            .await
            .on(users::TABLE)?
            .into_iter()
            .map(|user| (user.id, user))
            .collect())
    }
}

/// `IUserRepository::list_by_display_name`, plain read in `tx`: a page of the users of `filter`, in
/// the order of the member list (FR-IDN-035, FR-ACC-028, FR-IDN-030).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn users_by_name<'a, B, R>(
    repository: &'a R,
    tx: &'a mut B::Tx<'_>,
    filter: &'a UserListFilter,
    page: &'a PageRequest,
) -> impl Future<Output = Result<Page<User>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IUserRepository<B> + Sync,
{
    async move {
        repository
            .list_by_display_name(Some(tx), filter, NAMELESS_PREFIX, page)
            .await
            .on(users::TABLE)
    }
}

/// `IUserRepository::count_by_state`, plain read in `tx`: the users of `filter` by state.
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn users_by_state<'a, B, R>(
    repository: &'a R,
    tx: &'a mut B::Tx<'_>,
    filter: &'a UserListFilter,
) -> impl Future<Output = Result<UserCounts, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IUserRepository<B> + Sync,
{
    async move {
        repository
            .count_by_state(Some(tx), filter)
            .await
            .on(users::TABLE)
    }
}

/// `IUserRepository::ids_by_display_name`, plain read: the users that the free text of an audit log
/// finds (BR-AUD-003).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn users_named<'a, B, R>(
    repository: &'a R,
    text: &'a str,
) -> impl Future<Output = Result<Vec<UserId>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IUserRepository<B> + Sync,
{
    async move {
        repository
            .ids_by_display_name(None, text)
            .await
            .on(users::TABLE)
    }
}

/// `IProjectRepository::list_by_name`, plain read in `tx`: a page of the projects of `filter`
/// (FR-PRJ-024).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn projects_by_name<'a, B, R>(
    repository: &'a R,
    tx: &'a mut B::Tx<'_>,
    filter: &'a ProjectListFilter,
    page: &'a PageRequest,
) -> impl Future<Output = Result<Page<Project>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IProjectRepository<B> + Sync,
{
    async move {
        repository
            .list_by_name(Some(tx), filter, page)
            .await
            .on(projects::TABLE)
    }
}

/// `IProjectRoleRepository::count_members_of`, plain read in `tx`: the number of members of each of
/// `projects` that has one.
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn member_counts<'a, B, R>(
    repository: &'a R,
    tx: &'a mut B::Tx<'_>,
    projects: &'a [ProjectId],
) -> impl Future<Output = Result<BTreeMap<ProjectId, u32>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IProjectRoleRepository<B> + Sync,
{
    async move {
        Ok(repository
            .count_members_of(Some(tx), projects)
            .await
            .on(project_roles::TABLE)?
            .into_iter()
            .collect())
    }
}

/// `IProjectRoleRepository::list_owners_of`, plain read in `tx`: the owners of `projects`.
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn owners_of<'a, B, R>(
    repository: &'a R,
    tx: &'a mut B::Tx<'_>,
    projects: &'a [ProjectId],
) -> impl Future<Output = Result<Vec<(ProjectId, UserId)>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IProjectRoleRepository<B> + Sync,
{
    async move {
        repository
            .list_owners_of(Some(tx), projects)
            .await
            .on(project_roles::TABLE)
    }
}

/// `ICentralAuditLogRepository::page`, plain read: a page of the central log under `query`, with the
/// counts by action (FR-AUD-011, FR-AUD-023).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn central_audit_page<'a, B, R>(
    repository: &'a R,
    query: &'a AuditQuery,
    page: &'a PageRequest,
) -> impl Future<Output = Result<AuditPage<PlatformAuditEntity>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: ICentralAuditLogRepository<B> + Sync,
{
    async move {
        repository
            .page(None, query, page)
            .await
            .on(audit_log::TABLE)
    }
}

/// `IProjectAuditLogRepository::page`, plain read: a page of the project's log under `query`, its
/// exact total, the counts by action and how many entries they had to read (FR-AUD-010, FR-AUD-023,
/// FR-PLT-025).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn audit_page<'a, B, R>(
    repository: &'a R,
    project: &'a ProjectName,
    query: &'a AuditQuery,
    page: &'a PageRequest,
) -> impl Future<Output = Result<AuditPage<ProjectAuditEntity>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IProjectAuditLogRepository<B> + Sync,
{
    async move {
        repository
            .page(None, project, query, page)
            .await
            .on(audit_log::TABLE)
    }
}

/// `IProjectRepository::lock_if_free` in `tx`.
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn lock_project_if_free<'a, B, R>(
    repository: &'a R,
    tx: &'a mut B::Tx<'_>,
    id: ProjectId,
) -> impl Future<Output = Result<bool, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IProjectRepository<B> + Sync,
{
    async move { repository.lock_if_free(tx, id).await.on(projects::TABLE) }
}

/// `IProjectAuditLogRepository::last_id` in `tx`.
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn last_audit_id<'a, B, R>(
    repository: &'a R,
    tx: &'a mut B::Tx<'_>,
    project: &'a ProjectName,
) -> impl Future<Output = Result<Option<AuditEntryId>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IProjectAuditLogRepository<B> + Sync,
{
    async move {
        repository
            .last_id(Some(tx), project)
            .await
            .on(audit_log::TABLE)
    }
}

/// `IProjectAuditLogRepository::store_count`, on a pooled connection: `upto` is the last entry of a
/// moment at which no write of the project was in progress (data-integrity-and-concurrency.md, Total
/// of the audit log).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn store_audit_count<'a, B, R>(
    repository: &'a R,
    project: &'a ProjectName,
    upto: AuditEntryId,
) -> impl Future<Output = Result<bool, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IProjectAuditLogRepository<B> + Sync,
{
    async move {
        repository
            .store_count(None, project, upto)
            .await
            .on(audit_log::TABLE)
    }
}

/// `IWorkItemRepository::child_progress`, plain read in `tx` when given: `(closed, total)` of
/// the children of each of `parents` that has children (FR-KBN-040).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn child_progress<'a, B, R>(
    repository: &'a R,
    tx: Option<&'a mut B::Tx<'_>>,
    project: &'a ProjectName,
    parents: &'a [WorkItemId],
) -> impl Future<Output = Result<BTreeMap<WorkItemId, (u32, u32)>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IWorkItemRepository<B> + Sync,
{
    async move {
        Ok(repository
            .child_progress(tx, project, parents)
            .await
            .on(work_items::TABLE)?
            .into_iter()
            .map(
                |ChildProgress {
                     parent,
                     total,
                     closed,
                 }| (parent, (closed, total)),
            )
            .collect())
    }
}

/// `IBlockingRepository::open_blocker_counts`, plain read in `tx` when given: the open Issues
/// blocking each of `blocked` (FR-KBN-040).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn open_blocker_counts<'a, B, R>(
    repository: &'a R,
    tx: Option<&'a mut B::Tx<'_>>,
    project: &'a ProjectName,
    blocked: &'a [WorkItemId],
) -> impl Future<Output = Result<BTreeMap<WorkItemId, u32>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IBlockingRepository<B> + Sync,
{
    async move {
        Ok(repository
            .open_blocker_counts(tx, project, blocked)
            .await
            .on(blockings::TABLE)?
            .into_iter()
            .collect())
    }
}

/// `ISprintRepository::get_active`, plain read in `tx` when given: the `active` Sprint, if any
/// (FR-SPR-008; the `Current` special value, FR-VIEW-039).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn active_sprint<'a, B, R>(
    repository: &'a R,
    tx: Option<&'a mut B::Tx<'_>>,
    project: &'a ProjectName,
) -> impl Future<Output = Result<Option<Sprint>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: ISprintRepository<B> + Sync,
{
    async move { repository.get_active(tx, project).await.on(sprints::TABLE) }
}

/// `ITagRepository::find_by_name_value`, plain read in `tx` when given: the tag written
/// `name` or `name::value` (BR-TAG-002; the `tag` filter values, FR-VIEW-040).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn tag_by_written_form<'a, B, R>(
    repository: &'a R,
    tx: Option<&'a mut B::Tx<'_>>,
    project: &'a ProjectName,
    (name, value): (&'a TagName, Option<&'a TagValue>),
) -> impl Future<Output = Result<Option<Tag>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: ITagRepository<B> + Sync,
{
    async move {
        repository
            .find_by_name_value(tx, project, name, value)
            .await
            .on(tags::TABLE)
    }
}

/// `IWorkItemTagRepository::list_tags_of_work_items`, plain read in `tx` when given: the tags
/// of every Work Item of `wiids` with their rows, one statement.
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn tags_with_rows<'a, B, R>(
    repository: &'a R,
    tx: Option<&'a mut B::Tx<'_>>,
    project: &'a ProjectName,
    wiids: &'a [WorkItemId],
) -> impl Future<Output = Result<Vec<(WorkItemId, Tag)>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IWorkItemTagRepository<B> + Sync,
{
    async move {
        repository
            .list_tags_of_work_items(tx, project, wiids)
            .await
            .on(work_item_tags::TABLE)
    }
}

/// `ITagRepository::lock_ids_of_name`: the ids of every tag with this name, S on the range of the
/// name.
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn lock_ids_of_name<'a, B, R>(
    repository: &'a R,
    tx: &'a mut B::Tx<'_>,
    project: &'a ProjectName,
    name: &'a TagName,
) -> impl Future<Output = Result<Vec<TagId>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: ITagRepository<B> + Sync,
{
    async move {
        repository
            .lock_ids_of_name(tx, project, name)
            .await
            .on(tags::TABLE)
    }
}

/// `IWorkItemTagRepository::lock_tags_of_work_items` of one Work Item: its exact tag set until
/// the commit (L8).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn lock_tag_set<'a, B, R>(
    repository: &'a R,
    tx: &'a mut B::Tx<'_>,
    project: &'a ProjectName,
    wiid: WorkItemId,
    mode: LockMode,
) -> impl Future<Output = Result<BTreeSet<TagId>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IWorkItemTagRepository<B> + Sync,
{
    async move {
        Ok(repository
            .lock_tags_of_work_items(tx, project, &[wiid], mode)
            .await
            .on(work_item_tags::TABLE)?
            .iter()
            .map(WorkItemTag::tag)
            .collect())
    }
}

/// `IWorkItemTagRepository::lock_tags_of_work_items`: the exact tag sets of `wiids` until the
/// commit (L8), every Work Item of `wiids` present, with an empty set when it has no tag.
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn lock_tag_sets<'a, B, R>(
    repository: &'a R,
    tx: &'a mut B::Tx<'_>,
    project: &'a ProjectName,
    wiids: &'a [WorkItemId],
    mode: LockMode,
) -> impl Future<Output = Result<BTreeMap<WorkItemId, BTreeSet<TagId>>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IWorkItemTagRepository<B> + Sync,
{
    async move {
        let mut sets: BTreeMap<WorkItemId, BTreeSet<TagId>> =
            wiids.iter().map(|w| (*w, BTreeSet::new())).collect();
        for assignment in repository
            .lock_tags_of_work_items(tx, project, wiids, mode)
            .await
            .on(work_item_tags::TABLE)?
        {
            sets.entry(assignment.wiid())
                .or_default()
                .insert(assignment.tag());
        }
        Ok(sets)
    }
}

/// `IBlockingRepository::lock_links_of`: every link of `wiid`, its exact `blocks` and
/// `blocked_by` sets until the commit (L8).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn lock_links_of<'a, B, R>(
    repository: &'a R,
    tx: &'a mut B::Tx<'_>,
    project: &'a ProjectName,
    wiid: WorkItemId,
    mode: LockMode,
) -> impl Future<Output = Result<Vec<Blocking>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IBlockingRepository<B> + Sync,
{
    async move {
        repository
            .lock_links_of(tx, project, wiid, mode)
            .await
            .on(blockings::TABLE)
    }
}

/// `IWorkItemRepository::list_counts`, plain read in `tx`: the Work Items of the project counted by
/// kind, state, Sprint and presence of an assignee (FR-VIEW-116).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn work_item_counts<'a, B, R>(
    repository: &'a R,
    tx: &'a mut B::Tx<'_>,
    project: &'a ProjectName,
) -> impl Future<Output = Result<Vec<WorkItemCount>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IWorkItemRepository<B> + Sync,
{
    async move {
        repository
            .list_counts(Some(tx), project)
            .await
            .on(work_items::TABLE)
    }
}

/// `IBlockingRepository::count_open_blocked`, plain read in `tx`: the open Work Items that an open
/// Issue blocks (FR-WI-009, FR-VIEW-117).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn count_open_blocked<'a, B, R>(
    repository: &'a R,
    tx: &'a mut B::Tx<'_>,
    project: &'a ProjectName,
) -> impl Future<Output = Result<u32, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IBlockingRepository<B> + Sync,
{
    async move {
        repository
            .count_open_blocked(Some(tx), project)
            .await
            .on(blockings::TABLE)
    }
}

/// `IWorkItemRepository::list_assigned`, plain read: every Work Item assigned to `to`, open and
/// closed, in ascending id (business-outputs.md, Planning items).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn list_assigned<'a, B, R>(
    repository: &'a R,
    project: &'a ProjectName,
    to: AssignedTo,
) -> impl Future<Output = Result<Vec<AssignedWorkItem>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IWorkItemRepository<B> + Sync,
{
    async move {
        repository
            .list_assigned(None, project, to)
            .await
            .on(work_items::TABLE)
    }
}

/// `IWorkItemRepository::list_open_of_assignee`, plain read in `tx`: the open Work Items assigned to
/// `assignee`, in ascending id (FR-VIEW-107).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn open_of_assignee<'a, B, R>(
    repository: &'a R,
    tx: &'a mut B::Tx<'_>,
    project: &'a ProjectName,
    assignee: UserId,
) -> impl Future<Output = Result<Vec<OpenWorkItem>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IWorkItemRepository<B> + Sync,
{
    async move {
        repository
            .list_open_of_assignee(Some(tx), project, assignee)
            .await
            .on(work_items::TABLE)
    }
}

/// `ISessionRepository::delete_expired`, autocommit: the number of sessions deleted
/// (architecture.md, Periodic tasks).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn delete_expired_sessions<B, R>(
    repository: &R,
    idle_before: UtcDateTime,
    created_before: UtcDateTime,
) -> impl Future<Output = Result<u64, OpError>> + Send
where
    B: IDataBackend,
    R: ISessionRepository<B> + Sync,
{
    async move {
        repository
            .delete_expired(None, idle_before, created_before)
            .await
            .on(sessions::TABLE)
    }
}

/// `IUserRepository::list_photo_keys`, plain read: every current `photo_key` (photo sweep,
/// architecture.md, Periodic tasks).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn photo_keys<B, R>(
    repository: &R,
) -> impl Future<Output = Result<Vec<PhotoKey>, OpError>> + Send
where
    B: IDataBackend,
    R: IUserRepository<B> + Sync,
{
    async move { repository.list_photo_keys(None).await.on(users::TABLE) }
}

/// `IUserRepository::lock_admins` in `tx`: every `users` row with `is_admin = 1`, locked with
/// `mode`; the read has no index, so it locks every row and gap (FR-ACC-012, FR-ACC-016,
/// FR-IDN-020).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn lock_admins<'a, B, R>(
    repository: &'a R,
    tx: &'a mut B::Tx<'_>,
    mode: LockMode,
) -> impl Future<Output = Result<Vec<User>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IUserRepository<B> + Sync,
{
    async move { repository.lock_admins(tx, mode).await.on(users::TABLE) }
}

/// `IUserRepository::find_by_idp_subject` in `tx`: the profile of `subject`, if any (security.md,
/// OIDC login, step 5).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn user_by_idp_subject<'a, B, R>(
    repository: &'a R,
    tx: &'a mut B::Tx<'_>,
    subject: &'a IdpSubject,
) -> impl Future<Output = Result<Option<User>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IUserRepository<B> + Sync,
{
    async move {
        repository
            .find_by_idp_subject(Some(tx), subject)
            .await
            .on(users::TABLE)
    }
}

/// `ICreateRepository::create` on `users` in `tx`; the `DataError` is returned as is, so that the
/// caller re-runs a login that lost to another of the same `sub` (FR-IDN-004).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn create_user<'a, B, R>(
    repository: &'a R,
    tx: &'a mut B::Tx<'_>,
    new: &'a NewUser,
) -> impl Future<Output = Result<UserId, DataError>> + Send + 'a
where
    B: IDataBackend,
    R: IUserRepository<B> + Sync,
{
    async move { repository.create(Some(tx), &CentralScope, new).await }
}

/// `IUserRepository::list_active_emails`, plain read (web-api.md Member designation, step 2;
/// FR-CLI-018).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn active_emails<'a, B, R>(
    repository: &'a R,
    tx: Option<&'a mut B::Tx<'_>>,
) -> impl Future<Output = Result<Vec<(UserId, String)>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IUserRepository<B> + Sync,
{
    async move { repository.list_active_emails(tx).await.on(users::TABLE) }
}

/// `IUserRepository::search_by_display_name`, plain read (FR-ACC-007, FR-ACC-018).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn search_users<'a, B, R>(
    repository: &'a R,
    search: &'a UserSearch<'_>,
) -> impl Future<Output = Result<Vec<UserFound>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IUserRepository<B> + Sync,
{
    async move {
        repository
            .search_by_display_name(None, search)
            .await
            .on(users::TABLE)
    }
}

/// `IProjectRoleRepository::lock_by_project_user` in `tx`: the role of `user` in `project`,
/// locked with `mode`.
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn lock_role<'a, B, R>(
    repository: &'a R,
    tx: &'a mut B::Tx<'_>,
    project: ProjectId,
    user: UserId,
    mode: LockMode,
) -> impl Future<Output = Result<Option<ProjectRole>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IProjectRoleRepository<B> + Sync,
{
    async move {
        repository
            .lock_by_project_user(tx, project, user, mode)
            .await
            .on(project_roles::TABLE)
    }
}

/// `IProjectRoleRepository::list_owned_projects` in `tx` (FR-IDN-018).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn owned_projects<'a, B, R>(
    repository: &'a R,
    tx: &'a mut B::Tx<'_>,
    user: UserId,
) -> impl Future<Output = Result<Vec<ProjectId>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IProjectRoleRepository<B> + Sync,
{
    async move {
        repository
            .list_owned_projects(Some(tx), user)
            .await
            .on(project_roles::TABLE)
    }
}

/// `IProjectRoleRepository::delete_all_of_user` in `tx` (FR-IDN-010).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn delete_roles_of_user<'a, B, R>(
    repository: &'a R,
    tx: &'a mut B::Tx<'_>,
    user: UserId,
) -> impl Future<Output = Result<u64, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IProjectRoleRepository<B> + Sync,
{
    async move {
        repository
            .delete_all_of_user(Some(tx), user)
            .await
            .on(project_roles::TABLE)
    }
}

/// `IProjectRepository::find_by_name` in `tx`.
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn project_by_name<'a, B, R>(
    repository: &'a R,
    tx: &'a mut B::Tx<'_>,
    name: &'a ProjectName,
) -> impl Future<Output = Result<Option<Project>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IProjectRepository<B> + Sync,
{
    async move {
        repository
            .find_by_name(Some(tx), name)
            .await
            .on(projects::TABLE)
    }
}

/// `IProjectRepository::list_by_state`, plain read: every project in `state`, ascending id.
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn projects_in_state<B, R>(
    repository: &R,
    state: ProjectState,
) -> impl Future<Output = Result<Vec<Project>, OpError>> + Send
where
    B: IDataBackend,
    R: IProjectRepository<B> + Sync,
{
    async move {
        repository
            .list_by_state(None, state)
            .await
            .on(projects::TABLE)
    }
}

/// `ITokenRepository::find_by_access_hash`, plain read (security.md, Request
/// authentication, Validation).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn token_by_access_hash<'a, B, R>(
    repository: &'a R,
    hash: &'a CredentialHash,
) -> impl Future<Output = Result<Option<Token>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: ITokenRepository<B> + Sync,
{
    async move {
        repository
            .find_by_access_hash(None, hash)
            .await
            .on(tokens::TABLE)
    }
}

/// `ITokenRepository::list_active_of_user`, plain read (FR-AUTH-044).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn active_tokens_of_user<'a, B, R>(
    repository: &'a R,
    user: UserId,
    now: UtcDateTime,
    page: &'a PageRequest,
) -> impl Future<Output = Result<Page<Token>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: ITokenRepository<B> + Sync,
{
    async move {
        repository
            .list_active_of_user(None, user, now, page)
            .await
            .on(tokens::TABLE)
    }
}

/// `ITokenRepository::lock_active_logins_on_device` in `tx` (FR-AUTH-048).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn lock_logins_on_device<'a, B, R>(
    repository: &'a R,
    tx: &'a mut B::Tx<'_>,
    user: UserId,
    deviceid: &'a CliDeviceId,
    now: UtcDateTime,
) -> impl Future<Output = Result<Vec<Token>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: ITokenRepository<B> + Sync,
{
    async move {
        repository
            .lock_active_logins_on_device(tx, user, deviceid, now)
            .await
            .on(tokens::TABLE)
    }
}

/// `IRefreshCredentialRepository::find_by_secret_hash`, plain read in `tx` (security.md,
/// Refresh; Code exchange, step 3).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn refresh_by_secret_hash<'a, B, R>(
    repository: &'a R,
    tx: &'a mut B::Tx<'_>,
    hash: &'a CredentialHash,
) -> impl Future<Output = Result<Option<RefreshCredential>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IRefreshCredentialRepository<B> + Sync,
{
    async move {
        repository
            .find_by_secret_hash(Some(tx), hash)
            .await
            .on(refresh_credentials::TABLE)
    }
}

/// `IRefreshCredentialRepository::delete_replaced_until`, autocommit (FR-AUTH-070).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn delete_replaced_refresh<B, R>(
    repository: &R,
    issued_until: UtcDateTime,
) -> impl Future<Output = Result<u64, OpError>> + Send + '_
where
    B: IDataBackend,
    R: IRefreshCredentialRepository<B> + Sync,
{
    async move {
        repository
            .delete_replaced_until(None, issued_until)
            .await
            .on(refresh_credentials::TABLE)
    }
}

/// `IAuthCodeRepository::delete_expired`, autocommit (FR-AUTH-052).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn delete_expired_codes<B, R>(
    repository: &R,
    now: UtcDateTime,
) -> impl Future<Output = Result<u64, OpError>> + Send + '_
where
    B: IDataBackend,
    R: IAuthCodeRepository<B> + Sync,
{
    async move {
        repository
            .delete_expired(None, now)
            .await
            .on(auth_codes::TABLE)
    }
}

/// `ITokenRepository::revoke_all_of_user` in `tx` (FR-IDN-012).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn revoke_tokens_of_user<'a, B, R>(
    repository: &'a R,
    tx: &'a mut B::Tx<'_>,
    user: UserId,
) -> impl Future<Output = Result<Vec<(TokenId, CliDeviceId)>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: ITokenRepository<B> + Sync,
{
    async move {
        repository
            .revoke_all_of_user(tx, user)
            .await
            .on(tokens::TABLE)
    }
}

/// `ISessionRepository::delete`, autocommit: whether the session `id` existed.
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn delete_session<'a, B, R>(
    repository: &'a R,
    id: &'a SessionIdHash,
) -> impl Future<Output = Result<bool, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: ISessionRepository<B> + Sync,
{
    async move {
        repository
            .delete(None, &CentralScope, id)
            .await
            .on(sessions::TABLE)
    }
}

/// `ISessionRepository::touch`, autocommit: whether the session `id` was updated.
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn touch_session<'a, B, R>(
    repository: &'a R,
    id: &'a SessionIdHash,
    at: UtcDateTime,
) -> impl Future<Output = Result<bool, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: ISessionRepository<B> + Sync,
{
    async move { repository.touch(None, id, at).await.on(sessions::TABLE) }
}

/// `ISessionRepository::delete_all_of_user` in `tx` (FR-IDN-014).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn delete_sessions_of_user<'a, B, R>(
    repository: &'a R,
    tx: &'a mut B::Tx<'_>,
    user: UserId,
) -> impl Future<Output = Result<u64, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: ISessionRepository<B> + Sync,
{
    async move {
        repository
            .delete_all_of_user(Some(tx), user)
            .await
            .on(sessions::TABLE)
    }
}

/// `IWorkItemRepository::list_by_ids`, plain read in `tx`.
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn work_items_by_ids<'a, B, R>(
    repository: &'a R,
    tx: &'a mut B::Tx<'_>,
    project: &'a ProjectName,
    ids: &'a [WorkItemId],
) -> impl Future<Output = Result<Vec<WorkItem>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IWorkItemRepository<B> + Sync,
{
    async move {
        repository
            .list_by_ids(Some(tx), project, ids)
            .await
            .on(work_items::TABLE)
    }
}

/// `ICommentRepository::list_by_ids`, plain read in `tx`.
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn comments_by_ids<'a, B, R>(
    repository: &'a R,
    tx: &'a mut B::Tx<'_>,
    project: &'a ProjectName,
    ids: &'a [CommentId],
) -> impl Future<Output = Result<Vec<Comment>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: ICommentRepository<B> + Sync,
{
    async move {
        repository
            .list_by_ids(Some(tx), project, ids)
            .await
            .on(comments::TABLE)
    }
}

/// `IProjectAuditLogRepository::list_by_ids`, plain read in `tx`.
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn entries_by_ids<'a, B, R>(
    repository: &'a R,
    tx: &'a mut B::Tx<'_>,
    project: &'a ProjectName,
    ids: &'a [AuditEntryId],
) -> impl Future<Output = Result<Vec<AuditEntry<ProjectAuditEntity>>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IProjectAuditLogRepository<B> + Sync,
{
    async move {
        repository
            .list_by_ids(Some(tx), project, ids)
            .await
            .on(audit_log::TABLE)
    }
}

/// `IProjectAuditLogRepository::list_work_item_activity`, plain read in `tx`: one page of the
/// comments and entries of `wiid` by key, and the count of each (FR-CMT-002, FR-AUD-010).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn work_item_activity<'a, B, R>(
    repository: &'a R,
    tx: &'a mut B::Tx<'_>,
    project: &'a ProjectName,
    (wiid, filter): (WorkItemId, ActivityFilter),
    page: &'a PageRequest,
) -> impl Future<Output = Result<ActivityPage, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IProjectAuditLogRepository<B> + Sync,
{
    async move {
        repository
            .list_work_item_activity(Some(tx), project, wiid, filter, page)
            .await
            .on(audit_log::TABLE)
    }
}

/// `IProjectAuditLogRepository::work_item_ends`, plain read in `tx`: the `create` entry and the
/// newest entry of `wiid` (FR-AUD-002).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn work_item_ends<'a, B, R>(
    repository: &'a R,
    tx: &'a mut B::Tx<'_>,
    project: &'a ProjectName,
    wiid: WorkItemId,
) -> impl Future<Output = Result<WorkItemEnds, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IProjectAuditLogRepository<B> + Sync,
{
    async move {
        repository
            .work_item_ends(Some(tx), project, wiid)
            .await
            .on(audit_log::TABLE)
    }
}
