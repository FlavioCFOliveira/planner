//! The specific methods of the project repositories that the units call outside the generated
//! plumbing (layered-architecture.md, Repository catalogue), each tagging its `DataError` with
//! the table and returning a future declared `Send`.
//!
//! A unit's future that awaits such a method directly is not provably `Send` once the backend
//! is a concrete type: auto-trait leakage through `&mut B::Tx<'_>` hits rustc's limitation
//! rust-lang/rust#100013 ("lifetime bound not satisfied"). Declared `Send` here, the bound is
//! proven once, generically, as the generated plumbing does.

use planner_data::backend::IDataBackend;
use planner_data::page::{LockMode, Page};
use planner_data::repositories::{
    BoardCardFilter, IBlockingRepository, IBoardCardRepository, IBoardColumnRepository,
    IReleaseRepository, ISessionRepository, ISprintRepository, IUserRepository,
    IWorkItemRepository, IWorkItemTagRepository, WorkItemFilter,
};
use planner_domain::entities::{BoardCard, Release, Sprint, WorkItem};
use planner_domain::ids::{BoardColumnId, BoardId, ReleaseId, SprintId, TagId, WorkItemId};
use planner_domain::time::UtcDateTime;
use planner_domain::values::{PhotoKey, ProjectName};

use crate::internal::plumbing::central::{sessions, users};
use crate::internal::plumbing::project::{
    blockings, board_cards, board_columns, releases, sprints, work_item_tags, work_items,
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

/// `IBlockingRepository::is_reachable` in `tx` (FR-WI-023).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn is_reachable<'a, B, R>(
    repository: &'a R,
    tx: &'a mut B::Tx<'_>,
    project: &'a ProjectName,
    from: WorkItemId,
    to: WorkItemId,
) -> impl Future<Output = Result<bool, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IBlockingRepository<B> + Sync,
{
    async move {
        repository
            .is_reachable(Some(tx), project, from, to)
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

/// `IBoardColumnRepository::list_columns_of_tag` in `tx` (Tag deletion step 1).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send (rust-lang/rust#100013, module documentation)"
)]
pub fn columns_of_tag<'a, B, R>(
    repository: &'a R,
    tx: &'a mut B::Tx<'_>,
    project: &'a ProjectName,
    tag: TagId,
) -> impl Future<Output = Result<Vec<(BoardId, BoardColumnId)>, OpError>> + Send + 'a
where
    B: IDataBackend,
    R: IBoardColumnRepository<B> + Sync,
{
    async move {
        repository
            .list_columns_of_tag(Some(tx), project, tag)
            .await
            .on(board_columns::TABLE)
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
) -> impl Future<Output = Result<Page<BoardCard, WorkItemId>, planner_data::error::DataError>> + Send + 'a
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
