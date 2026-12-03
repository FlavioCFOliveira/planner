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
use planner_data::page::{LockMode, Page};
use planner_data::repositories::{
    BoardCardFilter, IBlockingRepository, IBoardCardRepository, IBoardRepository,
    IProjectRepository, IProjectRoleRepository, IReleaseRepository, ISessionRepository,
    ISprintRepository, ITokenGrantRepository, ITokenRepository, IUserRepository,
    IWorkItemRepository, IWorkItemTagRepository, WorkItemFilter, WorkItemOutline,
};
use planner_domain::entities::{
    Board, BoardCard, NewUser, Project, ProjectRole, Release, Sprint, Token, User, WorkItem,
};
use planner_domain::enums::ProjectState;
use planner_domain::ids::{
    BoardColumnId, BoardId, ProjectId, ReleaseId, SprintId, TagId, TokenId, UserId, WorkItemId,
};
use planner_domain::time::UtcDateTime;
use planner_domain::values::{IdpSubject, PhotoKey, ProjectName, SessionIdHash, TokenSecretHash};

use crate::internal::plumbing::central::{
    project_roles, projects, sessions, token_grants, tokens, users,
};
use crate::internal::plumbing::project::{
    blockings, board_cards, boards, releases, sprints, work_item_tags, work_items,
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

/// `IBoardCardRepository::renumber` in `tx` (FR-KBN-015).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn renumber<'a, B, R>(
    repository: &'a R,
    tx: &'a mut B::Tx<'_>,
    project: &'a ProjectName,
    column: BoardColumnId,
    wiids: &'a [WorkItemId],
) -> impl Future<Output = Result<(), OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IBoardCardRepository<B> + Sync,
{
    async move {
        repository
            .renumber(Some(tx), project, column, wiids)
            .await
            .on(board_cards::TABLE)
    }
}

/// `IBoardCardRepository::page_after`, plain read; the `DataError` is returned as is, so the
/// caller decides `NotFound` (`BOARD_CURSOR_STALE`).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn page_after<'a, B, R>(
    repository: &'a R,
    project: &'a ProjectName,
    column: BoardColumnId,
    filter: &'a BoardCardFilter,
    after: Option<WorkItemId>,
    limit: u16,
) -> impl Future<Output = Result<Page<BoardCard, WorkItemId>, DataError>> + Send + 'a
where
    B: IDataBackend,
    R: IBoardCardRepository<B> + Sync,
{
    async move {
        repository
            .page_after(None, project, column, filter, after, limit)
            .await
    }
}

/// `ISprintRepository::list_all`, plain read: every Sprint in ascending id (FR-VIEW-007,
/// FR-VIEW-006).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn all_sprints<'a, B, R>(
    repository: &'a R,
    project: &'a ProjectName,
) -> impl Future<Output = Result<Vec<Sprint>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: ISprintRepository<B> + Sync,
{
    async move { repository.list_all(None, project).await.on(sprints::TABLE) }
}

/// `IReleaseRepository::list_all`, plain read: every Release in ascending id (FR-VIEW-008,
/// FR-VIEW-009, FR-VIEW-006).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn all_releases<'a, B, R>(
    repository: &'a R,
    project: &'a ProjectName,
) -> impl Future<Output = Result<Vec<Release>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IReleaseRepository<B> + Sync,
{
    async move { repository.list_all(None, project).await.on(releases::TABLE) }
}

/// `IWorkItemRepository::list_all`, plain read: every Work Item matching `filter`, in
/// ascending id (FR-VIEW-006, FR-VIEW-015).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn all_work_items<'a, B, R>(
    repository: &'a R,
    project: &'a ProjectName,
    filter: &'a WorkItemFilter,
) -> impl Future<Output = Result<Vec<WorkItem>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IWorkItemRepository<B> + Sync,
{
    async move {
        repository
            .list_all(None, project, filter)
            .await
            .on(work_items::TABLE)
    }
}

/// `IWorkItemRepository::list_outline`, plain read: the outline of every non-Issue Work Item,
/// open and closed, in ascending id (business-outputs.md, Work Item tree).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn work_item_outline<'a, B, R>(
    repository: &'a R,
    project: &'a ProjectName,
) -> impl Future<Output = Result<Vec<WorkItemOutline>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IWorkItemRepository<B> + Sync,
{
    async move {
        repository
            .list_outline(None, project)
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

/// `ICreateRepository::create` on `users` in `tx`; the `DataError` is returned as is, so the
/// caller maps `uq_users_idp_subject` (FR-IDN-004).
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

/// `IUserRepository::search_by_display_name`, plain read (FR-ACC-007, FR-ACC-018).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn search_users<'a, B, R>(
    repository: &'a R,
    term: &'a str,
    limit: u16,
) -> impl Future<Output = Result<Vec<(UserId, Option<String>)>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IUserRepository<B> + Sync,
{
    async move {
        repository
            .search_by_display_name(None, term, limit)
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

/// `ITokenGrantRepository::lock_tokens_on_project` (FR-AUD-014; L7).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn lock_tokens_on_project<'a, B, R>(
    repository: &'a R,
    tx: &'a mut B::Tx<'_>,
    project: ProjectId,
    mode: LockMode,
) -> impl Future<Output = Result<Vec<TokenId>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: ITokenGrantRepository<B> + Sync,
{
    async move {
        repository
            .lock_tokens_on_project(tx, project, mode)
            .await
            .on(token_grants::TABLE)
    }
}

/// `ITokenRepository::find_by_secret_hash`, plain read (security.md, CLI tokens, Validation).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn token_by_secret_hash<'a, B, R>(
    repository: &'a R,
    hash: &'a TokenSecretHash,
) -> impl Future<Output = Result<Option<Token>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: ITokenRepository<B> + Sync,
{
    async move {
        repository
            .find_by_secret_hash(None, hash)
            .await
            .on(tokens::TABLE)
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
) -> impl Future<Output = Result<Vec<TokenId>, OpError>> + Send + 'a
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
