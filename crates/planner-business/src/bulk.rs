//! Bulk assignment and unassignment of Work Items to one Sprint or one Release
//! (FR-SPR-025…029, FR-REL-022…026; web-api.md Bulk assignment; data-integrity-and-
//! concurrency.md, Other composite operations, Bulk assignment).
//!
//! One transaction, all-or-nothing: the permission check; for an assign, a plain read of the
//! named Work Items' current Sprint (Release), which only chooses the rows to lock; S on the
//! target and on every current Sprint (Release) found, ascending id (L3); X on each named Work
//! Item that exists, ascending id, a Work Item now naming a Sprint (Release) not locked making
//! the transaction re-run (L4); every item checked under those locks, each failing item with
//! its first failing reason; any failure rolls back with the problem listing them all;
//! otherwise the changed Work Items are updated with one `modify` entry each, `sprint`
//! (`release`) before and after, all with one instant read after the locks (L5, L9).

use std::collections::{BTreeMap, BTreeSet};

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{BulkAssignmentInput, BulkAssignmentResult};
use planner_business_contracts::error::{
    BulkFailure, BusinessError, Code, ErrorExtension, ErrorKind, FieldCode,
};
use planner_data::backend::IDataBackend;
use planner_data::error::DataError;
use planner_data::page::LockMode;
use planner_domain::entities::WorkItem;
use planner_domain::enums::{ProjectAuditEntity, SprintState};
use planner_domain::ids::{ReleaseId, SprintId, WorkItemId};
use planner_domain::values::ProjectName;

use crate::internal::audit_writer::AuditWriter;
use crate::internal::changes;
use crate::internal::clock::IClock;
use crate::internal::input::invalid_field;
use crate::internal::permission::Need;
use crate::internal::plumbing::project::{releases, sprints, work_items};
use crate::internal::refusal::{entity_refusal, not_found};
use crate::internal::repositories::{ICentralRepositories, IProjectRepositories};
use crate::internal::tx_runner::OpError;
use crate::internal::unit::{check_write, write_audit};

/// The target of a bulk operation: a Sprint or a Release (raw id, as in the path).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Target {
    /// `…/sprints/{id}/assign|unassign`.
    Sprint(u16),
    /// `…/releases/{id}/assign|unassign`.
    Release(u16),
}

/// The direction of a bulk operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Direction {
    /// Set the field to the target (FR-SPR-025, FR-REL-022).
    Assign,
    /// Clear the field, each item being in the target (FR-SPR-026, FR-REL-023).
    Unassign,
}

impl Target {
    /// The requirement of the whole operation's refusals (FR-SPR-027, FR-REL-024).
    const fn requirement(self) -> &'static str {
        match self {
            Self::Sprint(_) => "FR-SPR-027",
            Self::Release(_) => "FR-REL-024",
        }
    }

    /// The raw id of the target.
    const fn raw(self) -> u16 {
        match self {
            Self::Sprint(id) | Self::Release(id) => id,
        }
    }

    /// The assignment of `item` to a target of this kind, as a raw id.
    fn of(self, item: &WorkItem) -> Option<u16> {
        match self {
            Self::Sprint(_) => item.sprint().map(SprintId::get),
            Self::Release(_) => item.release().map(ReleaseId::get),
        }
    }

    /// Whether a Work Item of `item`'s kind may join a target of this kind (FR-SPR-011,
    /// FR-REL-007).
    const fn kind_allowed(self, item: &WorkItem) -> bool {
        match self {
            Self::Sprint(_) => item.kind().may_join_sprint(),
            Self::Release(_) => item.kind().may_join_release(),
        }
    }

    /// `(code, requirement)` of the kind refusal.
    const fn kind_refusal(self) -> (Code, &'static str) {
        match self {
            Self::Sprint(_) => (Code::SprKindNotAllowed, "FR-SPR-011"),
            Self::Release(_) => (Code::RelKindNotAllowed, "FR-REL-007"),
        }
    }

    /// `(code, requirement)` of the frozen refusal.
    const fn frozen_refusal(self) -> (Code, &'static str) {
        match self {
            Self::Sprint(_) => (Code::SprAssignmentFrozen, "FR-SPR-020"),
            Self::Release(_) => (Code::RelAssignmentFrozen, "FR-REL-015"),
        }
    }

    /// `(code, requirement)` of an unassigned item.
    const fn not_assigned_refusal(self) -> (Code, &'static str) {
        match self {
            Self::Sprint(_) => (Code::SprNotAssigned, "FR-SPR-026"),
            Self::Release(_) => (Code::RelNotAssigned, "FR-REL-023"),
        }
    }

    /// The refusal of the whole operation, carrying `failures`.
    fn refused(self, failures: Vec<BulkFailure>) -> BusinessError {
        let code = match self {
            Self::Sprint(_) => Code::SprBulkRefused,
            Self::Release(_) => Code::RelBulkRefused,
        };
        BusinessError::new(
            ErrorKind::Conflict,
            code,
            "One or more Work Items cannot be assigned or unassigned; nothing changed.",
        )
        .with_requirement(self.requirement())
        .with_extension(ErrorExtension::Failures(failures))
    }
}

/// The named `wiids` of `input`: `REQUIRED` when absent or empty (FR-SPR-027, FR-REL-024).
pub(crate) fn named(
    input: &BulkAssignmentInput,
    target: Target,
) -> Result<Vec<u32>, BusinessError> {
    match input.wiids.as_deref() {
        Some(wiids) if !wiids.is_empty() => Ok(wiids.to_vec()),
        _ => Err(invalid_field(
            "wiids",
            FieldCode::Required,
            target.requirement(),
        )),
    }
}

/// The frozen state of a locked Sprint or Release: closed (FR-SPR-020) or released
/// (FR-REL-015). `None` when the row does not exist.
async fn lock_frozen<B, P>(
    tx: &mut B::Tx<'_>,
    repositories: &P,
    name: &ProjectName,
    target: Target,
    id: u16,
) -> Result<Option<bool>, OpError>
where
    B: IDataBackend,
    P: IProjectRepositories<B>,
{
    Ok(match target {
        Target::Sprint(_) => sprints::get_locked::<B, P::Sprints>(
            repositories.sprints(),
            tx,
            name,
            &SprintId::new(id),
            LockMode::Shared,
        )
        .await?
        .map(|s| s.state() == SprintState::Closed),
        Target::Release(_) => releases::get_locked::<B, P::Releases>(
            repositories.releases(),
            tx,
            name,
            &ReleaseId::new(id),
            LockMode::Shared,
        )
        .await?
        .map(|r| r.releaseddt().is_some()),
    })
}

/// The transaction of a bulk assignment or unassignment (module documentation).
#[expect(
    clippy::too_many_lines,
    reason = "the five steps of data-integrity-and-concurrency.md, Bulk assignment, in one \
              transaction"
)]
pub(crate) async fn bulk_in_tx<B, C, R, P>(
    tx: &mut B::Tx<'_>,
    (central, clock, repositories): (&R, &C, &P),
    caller: &Caller,
    name: &ProjectName,
    (target, direction): (Target, Direction),
    wiids: &[u32],
) -> Result<BulkAssignmentResult, OpError>
where
    B: IDataBackend,
    C: IClock,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    check_write::<B, R, C>(&mut *tx, central, clock, caller, name, Need::Write).await?;
    let target_id = target.raw();
    // The distinct valid ids, ascending; an id beyond the range names no Work Item.
    let ids: BTreeSet<WorkItemId> = wiids
        .iter()
        .filter_map(|raw| WorkItemId::new(*raw).ok())
        .collect();
    // (1) For an assign, a plain read of the current Sprint (Release) chooses the rows to lock.
    let mut to_lock: BTreeSet<u16> = BTreeSet::from([target_id]);
    if direction == Direction::Assign {
        for id in &ids {
            if let Some(item) = work_items::get::<B, P::WorkItems>(
                repositories.work_items(),
                Some(&mut *tx),
                name,
                id,
            )
            .await?
                && let Some(current) = target.of(&item)
            {
                to_lock.insert(current);
            }
        }
    }
    // (2) S on the target and the current Sprints (Releases), ascending (L3).
    let mut frozen: BTreeMap<u16, bool> = BTreeMap::new();
    for id in &to_lock {
        if let Some(state) = lock_frozen::<B, P>(&mut *tx, repositories, name, target, *id).await? {
            frozen.insert(*id, state);
        }
    }
    let Some(&target_frozen) = frozen.get(&target_id) else {
        return Err(not_found(match target {
            Target::Sprint(_) => "The Sprint does not exist.",
            Target::Release(_) => "The Release does not exist.",
        })
        .into());
    };
    // (3) X on each named Work Item that exists, ascending id (L7).
    let mut items: BTreeMap<WorkItemId, WorkItem> = BTreeMap::new();
    for id in &ids {
        if let Some(item) = work_items::get_locked::<B, P::WorkItems>(
            repositories.work_items(),
            &mut *tx,
            name,
            id,
            LockMode::Exclusive,
        )
        .await?
        {
            if direction == Direction::Assign
                && target
                    .of(&item)
                    .is_some_and(|current| !frozen.contains_key(&current))
            {
                // Its Sprint (Release) changed after the plain read: re-run (L4), which locks
                // the new one in L3 order.
                return Err(OpError::Data {
                    error: DataError::Retryable,
                    table: None,
                });
            }
            items.insert(*id, item);
        }
    }
    // (4) Every item checked, in first-occurrence order, its first failing reason only.
    let mut occurrences: BTreeMap<u32, usize> = BTreeMap::new();
    for raw in wiids {
        *occurrences.entry(*raw).or_default() += 1;
    }
    let mut failures = Vec::new();
    let mut seen: BTreeSet<u32> = BTreeSet::new();
    let (mut changed, mut unchanged) = (Vec::new(), Vec::new());
    let requirement = target.requirement();
    for raw in wiids {
        if !seen.insert(*raw) {
            continue;
        }
        let failure = |(code, requirement): (Code, &'static str)| BulkFailure {
            wiid: *raw,
            code,
            requirement,
            frozen_source: None,
        };
        if occurrences.get(raw).copied().unwrap_or(0) > 1 {
            failures.push(failure((Code::Repeated, requirement)));
            continue;
        }
        let Some(item) = WorkItemId::new(*raw).ok().and_then(|id| items.get(&id)) else {
            failures.push(failure((Code::NotFound, requirement)));
            continue;
        };
        let current = target.of(item);
        let current_frozen = current
            .and_then(|c| frozen.get(&c).copied())
            .unwrap_or(false);
        match direction {
            Direction::Assign if current == Some(target_id) => unchanged.push(item.id),
            Direction::Assign if !target.kind_allowed(item) => {
                failures.push(failure(target.kind_refusal()));
            }
            Direction::Assign if target_frozen || current_frozen => {
                // `closed_sprint` / `released_release`: the frozen current Sprint (Release)
                // the item would leave; `null` for an assign to a frozen target from one that
                // is not frozen or from none (web-api.md Bulk assignment).
                failures.push(BulkFailure {
                    frozen_source: current.filter(|_| current_frozen).map(u32::from),
                    ..failure(target.frozen_refusal())
                });
            }
            Direction::Unassign if current != Some(target_id) => {
                failures.push(failure(target.not_assigned_refusal()));
            }
            Direction::Unassign if target_frozen => {
                // The item would leave the frozen `{id}`, which the entry names.
                failures.push(BulkFailure {
                    frozen_source: Some(u32::from(target_id)),
                    ..failure(target.frozen_refusal())
                });
            }
            Direction::Assign | Direction::Unassign => changed.push(item.id),
        }
    }
    if !failures.is_empty() {
        return Err(target.refused(failures).into());
    }
    // (5) The changed Work Items written, one `modify` entry each.
    let mut audit = AuditWriter::for_caller(caller);
    for id in &changed {
        let Some(before) = items.get(id) else {
            continue;
        };
        let mut item = before.clone();
        match (target, direction) {
            (Target::Sprint(_), Direction::Assign) => {
                item.set_sprint(Some(SprintId::new(target_id)))
            }
            (Target::Sprint(_), Direction::Unassign) => item.set_sprint(None),
            (Target::Release(_), Direction::Assign) => {
                item.set_release(Some(ReleaseId::new(target_id)))
            }
            (Target::Release(_), Direction::Unassign) => item.set_release(None),
        }
        .map_err(entity_refusal)?;
        work_items::update::<B, P::WorkItems>(repositories.work_items(), &mut *tx, name, &item)
            .await?;
        audit.project_modify(
            ProjectAuditEntity::WorkItem,
            id.get(),
            changes::work_item(before, &item),
        );
    }
    write_audit::<B, P, C>(&mut *tx, repositories, clock, name, audit).await?;
    Ok(BulkAssignmentResult { changed, unchanged })
}
