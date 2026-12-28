//! One Work Item with its tags, its blocking links, its assignee and the flags of the caller
//! (business-outputs.md, `WorkItemDetail`), the output of the reads and of the writes of the
//! `WorkItems` and the Boards units.

use std::collections::BTreeSet;

use planner_business_contracts::dto::WorkItemDetail;
use planner_data::backend::IDataBackend;
use planner_data::page::LockMode;
use planner_data::repositories::BlockingFilter;
use planner_domain::entities::{Blocking, WorkItem};
use planner_domain::enums::WorkItemKind;
use planner_domain::ids::WorkItemId;
use planner_domain::values::ProjectName;

use crate::internal::assignee;
use crate::internal::calls;
use crate::internal::permission::{EffectivePermission, Need};
use crate::internal::plumbing::project::blockings;
use crate::internal::repositories::{ICentralRepositories, IProjectRepositories};
use crate::internal::tx_runner::OpError;

/// Whether a Work Item of `kind` may block others: an Issue (FR-WI-009).
#[must_use]
pub const fn may_block(kind: WorkItemKind) -> bool {
    matches!(kind, WorkItemKind::Issue)
}

/// The flags of a Work Item for a caller who may write or not (business-outputs.md, Rights and
/// state flags; LA29): `can_close`, `can_reopen`, `can_block`.
const fn flags(item: &WorkItem, can_write: bool) -> (bool, bool, bool) {
    let closed = item.closeddt().is_some();
    (
        can_write && !closed,
        can_write && closed,
        can_write && may_block(item.kind()),
    )
}

/// The `blocked_by` and `blocks` sets of `wiid` among `links` (FR-WI-009).
pub fn link_sets(
    links: &[Blocking],
    wiid: WorkItemId,
) -> (BTreeSet<WorkItemId>, BTreeSet<WorkItemId>) {
    let blocked_by = links
        .iter()
        .filter(|l| l.blocked() == wiid)
        .map(Blocking::blocker)
        .collect();
    let blocks = links
        .iter()
        .filter(|l| l.blocker() == wiid)
        .map(Blocking::blocked)
        .collect();
    (blocked_by, blocks)
}

/// The [`WorkItemDetail`] of `item` for a caller with `permission`: its assignee's name by a plain
/// read (FR-WI-037), its tags with their rows (one statement) and its blocking links.
///
/// In the transaction `tx`, after its writes, the links come by a locking read (L7), so that the
/// detail is current (FR-KBN-028); without one, by a plain read (reads that decide nothing,
/// layered-architecture.md Transactions).
///
/// # Errors
///
/// A data failure, or `INTERNAL` for an assignee without a `users` row.
pub async fn read<B, R, P>(
    mut tx: Option<&mut B::Tx<'_>>,
    (central, repositories): (&R, &P),
    name: &ProjectName,
    item: WorkItem,
    permission: &EffectivePermission,
) -> Result<WorkItemDetail, OpError>
where
    B: IDataBackend,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    let refs = assignee::user_refs::<B, R>(tx.as_deref_mut(), central, item.assignee()).await?;
    let tags = calls::tags_with_rows::<B, P::WorkItemTags>(
        repositories.work_item_tags(),
        tx.as_deref_mut(),
        name,
        &[item.id],
    )
    .await?
    .into_iter()
    .map(|(_, tag)| tag)
    .collect();
    let links = if let Some(tx) = tx {
        calls::lock_links_of::<B, P::Blockings>(
            repositories.blockings(),
            tx,
            name,
            item.id,
            LockMode::Shared,
        )
        .await?
    } else {
        let filter = BlockingFilter {
            involving: Some(item.id),
        };
        blockings::list_all::<B, P::Blockings>(repositories.blockings(), None, name, &filter)
            .await?
    };
    let (blocked_by, blocks) = link_sets(&links, item.id);
    let (can_close, can_reopen, can_block) = flags(&item, permission.allows(Need::Write));
    Ok(WorkItemDetail {
        assignee: assignee::lookup(&refs, item.assignee()),
        item,
        tags,
        blocked_by: blocked_by.into_iter().collect(),
        blocks: blocks.into_iter().collect(),
        can_close,
        can_reopen,
        can_block,
    })
}
