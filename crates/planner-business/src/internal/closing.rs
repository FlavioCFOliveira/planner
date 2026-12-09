//! Closing rules BR-CLS-001/002, FR-CLS-002…006, used by the `WorkItems` unit (close, reopen)
//! and the `Boards` unit (card move to and from `closed`, FR-KBN-013, FR-KBN-014;
//! layered-architecture.md, Internal components).
//!
//! Locks (data-integrity-and-concurrency.md, Rule enforcement): the caller holds X on the Work
//! Item, and for a reopen S on its Sprint and Release, taken before the Work Item (L3). The
//! checks here take S on the rows the rule depends on: the open children and the open blocking
//! Issues for a close; the parent and the Work Items an Issue blocks for a reopen.

use planner_business_contracts::error::{BusinessError, Code, ErrorExtension};
use planner_data::backend::IDataBackend;
use planner_data::page::LockMode;
use planner_data::repositories::{BlockingFilter, IBlockingRepository, IWorkItemRepository};
use planner_domain::entities::{Release, Sprint, WorkItem};
use planner_domain::enums::{SprintState, WorkItemKind};
use planner_domain::ids::WorkItemId;
use planner_domain::values::ProjectName;

use crate::internal::plumbing::project::{blockings, work_items};
use crate::internal::refusal::{conflict, internal};
use crate::internal::tx_runner::{OnTable, OpError};

/// `CLS_OPEN_CHILDREN` (BR-CLS-001, FR-CLS-001) naming `children`, the ids of the open
/// children in ascending order (web-api.md Errors, `open_children`).
fn open_children(children: &[WorkItemId]) -> BusinessError {
    conflict(
        Code::ClsOpenChildren,
        "BR-CLS-001",
        "The Work Item has open children.",
    )
    .with_extension(ErrorExtension::OpenChildren(ids(children)))
}

/// `CLS_BLOCKED_BY_OPEN_ISSUE` (BR-CLS-002, FR-CLS-001) naming `blockers`, the ids of the open
/// Issues that block the Work Item in ascending order (web-api.md Errors, `blocking_issues`).
fn blocked_by_open_issue(blockers: &[WorkItemId]) -> BusinessError {
    conflict(
        Code::ClsBlockedByOpenIssue,
        "BR-CLS-002",
        "The Work Item is blocked by an open Issue.",
    )
    .with_extension(ErrorExtension::BlockingIssues(ids(blockers)))
}

/// `CLS_PARENT_CLOSED` (FR-CLS-002) naming `parent`, the closed parent (web-api.md Errors,
/// `parent`): the create and the reopen of a Work Item under it.
#[must_use]
pub fn parent_closed(parent: WorkItemId) -> BusinessError {
    conflict(
        Code::ClsParentClosed,
        "FR-CLS-002",
        "The parent Work Item is closed.",
    )
    .with_extension(ErrorExtension::Parent(parent.get()))
}

/// The numeric ids of `items`, in ascending order whatever the order given.
fn ids(items: &[WorkItemId]) -> Vec<u32> {
    let mut ids: Vec<u32> = items.iter().map(|id| id.get()).collect();
    ids.sort_unstable();
    ids
}

/// The closing rules over the Work Item and blocking repositories.
#[derive(Debug)]
pub struct ClosingRules<'a, W, K> {
    work_items: &'a W,
    blockings: &'a K,
}

impl<'a, W, K> ClosingRules<'a, W, K> {
    /// The rules over `work_items` and `blockings`.
    #[must_use]
    pub const fn new(work_items: &'a W, blockings: &'a K) -> Self {
        Self {
            work_items,
            blockings,
        }
    }

    /// The checks of a close of `item`, which the caller holds X (FR-CLS-001): S on its open
    /// children (`CLS_OPEN_CHILDREN`, BR-CLS-001) and on the open Issues that block it
    /// (`CLS_BLOCKED_BY_OPEN_ISSUE`, BR-CLS-002).
    #[expect(
        clippy::manual_async_fn,
        reason = "the future is declared Send so callers need no auto-trait leakage through \
                  `&mut B::Tx<'_>`, which rustc cannot prove (rust-lang/rust#100013)"
    )]
    pub fn check_close<B>(
        &self,
        tx: &mut B::Tx<'_>,
        project: &ProjectName,
        item: &WorkItem,
    ) -> impl Future<Output = Result<(), OpError>> + Send
    where
        B: IDataBackend,
        W: IWorkItemRepository<B> + Sync,
        K: IBlockingRepository<B> + Sync,
    {
        async move {
            let children = self
                .work_items
                .lock_open_children(&mut *tx, project, item.id, LockMode::Shared)
                .await
                .on(work_items::TABLE)?;
            if !children.is_empty() {
                return Err(open_children(&children).into());
            }
            let blockers = self
                .blockings
                .lock_open_blockers(&mut *tx, project, item.id, LockMode::Shared)
                .await
                .on(blockings::TABLE)?;
            if !blockers.is_empty() {
                return Err(blocked_by_open_issue(&blockers).into());
            }
            Ok(())
        }
    }

    /// The checks of a reopen of `item`, which the caller holds X, with its Sprint and Release
    /// held S: neither closed nor released (`CLS_REOPEN_FROZEN`, FR-CLS-006); S on the parent,
    /// not closed (`CLS_PARENT_CLOSED`, FR-CLS-002); for an Issue, S on the Work Items it
    /// blocks, none closed (`CLS_BLOCKS_CLOSED_ITEM`, FR-CLS-003).
    pub fn check_reopen<B>(
        &self,
        tx: &mut B::Tx<'_>,
        project: &ProjectName,
        item: &WorkItem,
        sprint: Option<&Sprint>,
        release: Option<&Release>,
    ) -> impl Future<Output = Result<(), OpError>> + Send
    where
        B: IDataBackend,
        W: IWorkItemRepository<B> + Sync,
        K: IBlockingRepository<B> + Sync,
    {
        // FR-CLS-006: the closed Sprint, the released Release, or both.
        let closed_sprint = sprint
            .filter(|s| s.state() == SprintState::Closed)
            .map(|s| u32::from(s.id.get()));
        let released_release = release
            .filter(|r| r.releaseddt().is_some())
            .map(|r| u32::from(r.id.get()));
        async move {
            if closed_sprint.is_some() || released_release.is_some() {
                return Err(conflict(
                    Code::ClsReopenFrozen,
                    "FR-CLS-006",
                    "The Work Item is in a closed Sprint or a released Release.",
                )
                .with_extension(ErrorExtension::Frozen {
                    closed_sprint,
                    released_release,
                })
                .into());
            }
            if let Some(parent) = item.parent() {
                let row = self
                    .work_items
                    .get_locked(&mut *tx, project, &parent.id, LockMode::Shared)
                    .await
                    .on(work_items::TABLE)?
                    .ok_or_else(|| internal("a Work Item names a parent that does not exist"))?;
                if row.closeddt().is_some() {
                    return Err(parent_closed(row.id).into());
                }
            }
            if item.kind() == WorkItemKind::Issue {
                let filter = BlockingFilter {
                    involving: Some(item.id),
                };
                let links = self
                    .blockings
                    .list_locked(&mut *tx, project, &filter, LockMode::Shared)
                    .await
                    .on(blockings::TABLE)?;
                let mut blocked: Vec<_> = links
                    .iter()
                    .filter(|l| l.blocker() == item.id)
                    .map(planner_domain::entities::Blocking::blocked)
                    .collect();
                blocked.sort();
                // Every blocked Work Item is locked and read, so the refusal names each closed
                // one (FR-CLS-003).
                let mut closed = Vec::new();
                for id in &blocked {
                    let row = self
                        .work_items
                        .get_locked(&mut *tx, project, id, LockMode::Shared)
                        .await
                        .on(work_items::TABLE)?;
                    if row.is_some_and(|w| w.closeddt().is_some()) {
                        closed.push(*id);
                    }
                }
                if !closed.is_empty() {
                    return Err(conflict(
                        Code::ClsBlocksClosedItem,
                        "FR-CLS-003",
                        "The Issue blocks a closed Work Item.",
                    )
                    .with_extension(ErrorExtension::ClosedItems(ids(&closed)))
                    .into());
                }
            }
            Ok(())
        }
    }
}
