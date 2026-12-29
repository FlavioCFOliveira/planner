//! The steps that change one Work Item, shared by the `WorkItems` unit, the bulk edit and the
//! Boards unit: its lock with those of its Sprint and Release, its state change, its field changes and
//! the write of what changed with its cards and its audit entry (data-integrity-and-
//! concurrency.md, Rule enforcement; work-items.md, closing-rules.md).

use std::collections::BTreeSet;

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::WorkItemPatch;
use planner_business_contracts::error::{BusinessError, Code, ErrorExtension, FieldCode};
use planner_data::backend::IDataBackend;
use planner_data::error::DataError;
use planner_data::page::LockMode;
use planner_domain::entities::{Board, EntityError, ParentRef, Release, Sprint, WorkItem};
use planner_domain::enums::{ProjectAuditEntity, WorkItemKind};
use planner_domain::ids::{ProjectId, ReleaseId, SprintId, TagId, UserId, WorkItemId};
use planner_domain::time::{UtcDate, UtcDateTimeMs};
use planner_domain::values::{LongText, ProjectName, Title};

use crate::internal::assignee;
use crate::internal::assignment;
use crate::internal::audit_writer::AuditWriter;
use crate::internal::changes::WorkItemChanges;
use crate::internal::clock::IClock;
use crate::internal::designators::NamedUser;
use crate::internal::input::{Fields, trimmed};
use crate::internal::plumbing::project::{project_settings, releases, sprints, work_items};
use crate::internal::refusal::{
    conflict, entity_refusal, internal, reference_not_found, work_item_not_found,
};
use crate::internal::repositories::{ICentralRepositories, IProjectRepositories};
use crate::internal::tx_runner::OpError;

/// A Work Item locked X with its Sprint and Release locked S, and the target Sprint and
/// Release of an assignment change locked S (data-integrity-and-concurrency.md, Rule
/// enforcement: FR-CLS-006, FR-WI-024, FR-SPR-020, FR-REL-015).
#[derive(Debug)]
pub(crate) struct Assigned {
    /// The Work Item, locked X.
    pub item: WorkItem,
    /// Its Sprint, locked S.
    pub sprint: Option<Sprint>,
    /// Its Release, locked S.
    pub release: Option<Release>,
    /// The target Sprint asked for, locked S.
    pub target_sprint: Option<Sprint>,
    /// The target Release asked for, locked S.
    pub target_release: Option<Release>,
}

/// The first lock on project rows of an operation whose rules follow parents and blocking links
/// (L12): the `project_settings` row, S to read them (a close), X to change them or to reopen (a link
/// added or removed, a parent changed, a reopen, a deletion). Closes run beside each other, and none
/// beside a change, so no two of these operations wait for each other's Work Items or links.
pub(crate) async fn lock_relations<B, P>(
    tx: &mut B::Tx<'_>,
    repositories: &P,
    project: &ProjectName,
    mode: LockMode,
) -> Result<(), OpError>
where
    B: IDataBackend,
    P: IProjectRepositories<B>,
{
    project_settings::get_locked::<B, P::Settings>(repositories.settings(), tx, project, &(), mode)
        .await?
        .map(|_| ())
        .ok_or_else(|| internal("an active project has no project_settings row").into())
}

/// The [`lock_relations`] mode of an operation that brings a Work Item, `closed` now, to the state
/// closed (`to_closed`) or open: none when the state does not change.
pub(crate) const fn state_change_mode(closed: bool, to_closed: bool) -> Option<LockMode> {
    match (closed, to_closed) {
        (false, true) => Some(LockMode::Shared),
        (true, false) => Some(LockMode::Exclusive),
        (true, true) | (false, false) => None,
    }
}

/// Locks the Work Item `id` in L3 order (the relations, then the Sprint and Release rows, then the
/// Work Item): a plain read gives its Sprint, its Release and its state; the relations are locked
/// with the mode `relations` gives for it, if any ([`lock_relations`]); its Sprint and Release are
/// locked S with `target_sprint` and `target_release` (ascending id per table), then the Work
/// Item is locked X. If its Sprint, its Release or that mode changed meanwhile, the whole transaction is
/// re-run (`Retryable`, L4). `NOT_FOUND` when the Work Item is absent; `REFERENCE_NOT_FOUND` when a
/// target is absent.
pub(crate) async fn lock_assigned<B, P>(
    tx: &mut B::Tx<'_>,
    repositories: &P,
    project: &ProjectName,
    id: WorkItemId,
    (target_sprint, target_release): (Option<SprintId>, Option<ReleaseId>),
    relations: impl Fn(&WorkItem) -> Option<LockMode> + Send,
) -> Result<Assigned, OpError>
where
    B: IDataBackend,
    P: IProjectRepositories<B>,
{
    let Some(seen) =
        work_items::get::<B, P::WorkItems>(repositories.work_items(), Some(&mut *tx), project, &id)
            .await?
    else {
        return Err(work_item_not_found().into());
    };
    let mode = relations(&seen);
    if let Some(mode) = mode {
        lock_relations::<B, P>(&mut *tx, repositories, project, mode).await?;
    }
    let sprint_ids: BTreeSet<SprintId> = seen.sprint().into_iter().chain(target_sprint).collect();
    let mut sprint_rows = Vec::new();
    for sid in &sprint_ids {
        let row = sprints::get_locked::<B, P::Sprints>(
            repositories.sprints(),
            tx,
            project,
            sid,
            LockMode::Shared,
        )
        .await?;
        sprint_rows.push((*sid, row));
    }
    let release_ids: BTreeSet<ReleaseId> =
        seen.release().into_iter().chain(target_release).collect();
    let mut release_rows = Vec::new();
    for rid in &release_ids {
        let row = releases::get_locked::<B, P::Releases>(
            repositories.releases(),
            tx,
            project,
            rid,
            LockMode::Shared,
        )
        .await?;
        release_rows.push((*rid, row));
    }
    // A write of the state checks the foreign keys of the Sprint and the Release again, whose indexes
    // hold `closeddt`: S on their rows, which are held already, before the Work Item (L3).
    let Some(item) = work_items::get_locked::<B, P::WorkItems>(
        repositories.work_items(),
        tx,
        project,
        &id,
        LockMode::Exclusive,
    )
    .await?
    else {
        return Err(work_item_not_found().into());
    };
    if item.sprint() != seen.sprint()
        || item.release() != seen.release()
        || relations(&item) != mode
    {
        // The assignment, or the state that chose the relations lock, changed between the plain read
        // and the lock: re-run (L4).
        return Err(OpError::Data {
            error: DataError::Retryable,
            table: None,
        });
    }
    let sprint_of = |wanted: Option<SprintId>| {
        wanted.and_then(|w| {
            sprint_rows
                .iter()
                .find(|(sid, _)| *sid == w)
                .and_then(|(_, row)| row.clone())
        })
    };
    let release_of = |wanted: Option<ReleaseId>| {
        wanted.and_then(|w| {
            release_rows
                .iter()
                .find(|(rid, _)| *rid == w)
                .and_then(|(_, row)| row.clone())
        })
    };
    let sprint = sprint_of(item.sprint());
    let release = release_of(item.release());
    if item.sprint().is_some() && sprint.is_none() || item.release().is_some() && release.is_none()
    {
        return Err(internal("a Work Item names a Sprint or Release that does not exist").into());
    }
    let target_sprint_row = sprint_of(target_sprint);
    if target_sprint.is_some() && target_sprint_row.is_none() {
        return Err(reference_not_found("The Sprint does not exist.").into());
    }
    let target_release_row = release_of(target_release);
    if target_release.is_some() && target_release_row.is_none() {
        return Err(reference_not_found("The Release does not exist.").into());
    }
    Ok(Assigned {
        item,
        sprint,
        release,
        target_sprint: target_sprint_row,
        target_release: target_release_row,
    })
}

/// The kind of an input (FR-WI-001): one of the eight literals, after trimming.
pub(crate) fn kind_input(fields: &mut Fields, value: Option<&str>) -> Option<WorkItemKind> {
    let text = fields.required("kind", value, "FR-WI-005")?.trim();
    if text.is_empty() {
        fields.refuse("kind", FieldCode::Required, "FR-PLT-006");
        return None;
    }
    let kind = WorkItemKind::from_literal(text);
    if kind.is_none() {
        fields.refuse("kind", FieldCode::Malformed, "FR-WI-001");
    }
    kind
}

/// A validated `PATCH` (FR-WI-022): `None` leaves a field unchanged; `Some(None)` clears an
/// optional one.
#[derive(Debug, Default)]
#[allow(
    clippy::option_option,
    reason = "PATCH: omitted is unchanged, null clears (web-api.md Representation)"
)]
pub(crate) struct Edit {
    pub kind: Option<WorkItemKind>,
    pub title: Option<Title>,
    pub desc: Option<LongText>,
    pub parent: Option<Option<WorkItemId>>,
    pub planstart: Option<Option<UtcDate>>,
    pub planend: Option<Option<UtcDate>>,
    pub starteddt: Option<Option<UtcDateTimeMs>>,
    pub sprint: Option<Option<SprintId>>,
    pub release: Option<Option<ReleaseId>>,
    /// The user id, not in the patch parsed ([`Edit::parse`]); [`assignee_change`] checks it.
    pub assignee: Option<Option<u32>>,
}

impl Edit {
    /// Parses `patch`; every refused field in one `VALIDATION_FAILED`. The change of the assignee
    /// comes apart, for the caller to give its user id.
    #[allow(
        clippy::option_option,
        clippy::type_complexity,
        reason = "PATCH: omitted is unchanged, null clears (web-api.md Representation)"
    )]
    pub fn parse(
        patch: &WorkItemPatch,
    ) -> Result<(Self, Option<Option<NamedUser>>), BusinessError> {
        let mut fields = Fields::new();
        let kind = fields
            .not_cleared("kind", patch.kind.as_ref())
            .and_then(|kind| kind_input(&mut fields, Some(kind)));
        let title = fields
            .not_cleared("title", patch.title.as_ref())
            .and_then(|t| fields.check("title", Title::new(t), "FR-WI-025"));
        let desc = fields
            .not_cleared("desc", patch.desc.as_ref())
            .and_then(|t| fields.check("desc", LongText::new(t), "FR-WI-025"));
        let planstart = fields.patch_date("planstart", patch.planstart.as_ref(), "FR-WI-011");
        let planend = fields.patch_date("planend", patch.planend.as_ref(), "FR-WI-011");
        let starteddt =
            fields.patch_date_time_ms("starteddt", patch.starteddt.as_ref(), "FR-WI-012");
        // The value read, as every output writes it (FR-PLT-009): a value entered in another form
        // that the same reading takes is refused.
        let stored = fields.date_time_ms(
            "starteddt_stored",
            patch.starteddt_stored.as_deref(),
            "FR-WI-026",
        );
        if let Some(at) = stored
            && trimmed(patch.starteddt_stored.as_deref()) != Some(at.format().as_str())
        {
            fields.refuse("starteddt_stored", FieldCode::Malformed, "FR-WI-026");
        }
        let parent = fields.patch_number("parent", patch.parent.as_ref(), "FR-WI-015");
        let sprint = fields.patch_number("sprint", patch.sprint.as_ref(), "FR-SPR-010");
        let release = fields.patch_number("release", patch.release.as_ref(), "FR-REL-006");
        let assignee = fields.patch_user("assignee", patch.assignee.as_ref(), "FR-WI-028");
        fields.finish()?;
        let parent = match parent {
            Some(Some(parent)) => Some(Some(parent_id(parent)?)),
            Some(None) => Some(None),
            None => None,
        };
        let edit = Self {
            kind,
            title,
            desc,
            parent,
            planstart,
            planend,
            starteddt: starteddt.map(|given| given.map(|at| with_milliseconds(at, stored))),
            sprint: sprint.map(|s| s.map(SprintId::new)),
            release: release.map(|r| r.map(ReleaseId::new)),
            assignee: None,
        };
        Ok((edit, assignee))
    }
}

impl Edit {
    /// Copies the plain fields of the edit (title, description, dates) into `item`.
    fn apply_fields(&self, item: &mut WorkItem) {
        if let Some(title) = &self.title {
            item.title = title.clone();
        }
        if let Some(desc) = &self.desc {
            item.desc = desc.clone();
        }
        if let Some(planstart) = self.planstart {
            item.planstart = planstart;
        }
        if let Some(planend) = self.planend {
            item.planend = planend;
        }
        if let Some(starteddt) = self.starteddt {
            item.starteddt = starteddt;
        }
    }
}

/// The start date-time `given`, edited from `stored` by a control that shows whole seconds: `stored`
/// when `given` is it without its milliseconds, so that a value left as it was shown keeps them
/// (TOQ-050, FR-WI-026) and nothing changes (FR-AUD-017).
fn with_milliseconds(given: UtcDateTimeMs, stored: Option<UtcDateTimeMs>) -> UtcDateTimeMs {
    stored
        .filter(|stored| {
            given.millisecond() == 0 && given.to_whole_seconds() == stored.to_whole_seconds()
        })
        .unwrap_or(given)
}

/// The new `ParentRef` of `item`, locked X, for the parent `parent` asked for (FR-WI-022): the
/// parent row is locked S after the Work Item (no row is locked S first and X later, L3); an
/// open Work Item cannot get a closed parent, `CLS_NEW_PARENT_CLOSED` (FR-CLS-005).
async fn parent_change<B, P>(
    tx: &mut B::Tx<'_>,
    repositories: &P,
    name: &ProjectName,
    item: &WorkItem,
    parent: Option<WorkItemId>,
) -> Result<Option<ParentRef>, OpError>
where
    B: IDataBackend,
    P: IProjectRepositories<B>,
{
    let Some(pid) = parent else {
        return Ok(None);
    };
    if Some(pid) == item.parent().map(|p| p.id) {
        return Ok(item.parent());
    }
    let row = work_items::get_locked::<B, P::WorkItems>(
        repositories.work_items(),
        tx,
        name,
        &pid,
        LockMode::Shared,
    )
    .await?
    .ok_or_else(|| reference_not_found("The parent Work Item does not exist."))?;
    if item.closeddt().is_none() && row.closeddt().is_some() {
        return Err(conflict(
            Code::ClsNewParentClosed,
            "FR-CLS-005",
            "The new parent Work Item is closed.",
        )
        .with_extension(ErrorExtension::Parent(row.id.get()))
        .into());
    }
    Ok(Some(ParentRef {
        id: row.id,
        kind: row.kind(),
    }))
}

/// The parent id of an input; an id beyond the `work_items` id range names no Work Item, the
/// refusal of the foreign key, `REFERENCE_NOT_FOUND`.
pub(crate) fn parent_id(id: u32) -> Result<WorkItemId, BusinessError> {
    WorkItemId::new(id).map_err(|_| reference_not_found("The parent Work Item does not exist."))
}

/// Closes `item`, which the caller holds X (FR-WI-007): `CLS_ALREADY_CLOSED` first
/// (FR-CLS-007, DM5), then the closing rules (BR-CLS-001, BR-CLS-002), whose locking reads may
/// wait for another operation; only then is the clock read (L9), so `closeddt` is no earlier
/// than the close it waited for (FR-WI-026). Returns that instant, the operation's one instant
/// (L5). Changes `item` only; the caller writes it, syncs its cards and audits.
pub(crate) async fn close_locked<B, P, C>(
    tx: &mut B::Tx<'_>,
    repositories: &P,
    name: &ProjectName,
    item: &mut WorkItem,
    clock: &C,
) -> Result<UtcDateTimeMs, OpError>
where
    B: IDataBackend,
    P: IProjectRepositories<B>,
    C: IClock,
{
    if item.closeddt().is_some() {
        return Err(entity_refusal(EntityError::WorkItemAlreadyClosed).into());
    }
    repositories
        .closing()
        .check_close::<B>(tx, name, item)
        .await?;
    let now = clock.now();
    item.close(now).map_err(entity_refusal)?;
    Ok(now)
}

/// Reopens the Work Item of `assigned`, held X with its Sprint and Release held S (FR-WI-008):
/// `CLS_NOT_CLOSED` first (FR-CLS-008, DM5), then the reopen rules (FR-CLS-002, FR-CLS-003,
/// FR-CLS-006). Changes the Work Item only; the caller writes it, syncs its cards and audits.
pub(crate) async fn reopen_locked<B, P>(
    tx: &mut B::Tx<'_>,
    repositories: &P,
    name: &ProjectName,
    assigned: &mut Assigned,
) -> Result<(), OpError>
where
    B: IDataBackend,
    P: IProjectRepositories<B>,
{
    if assigned.item.closeddt().is_none() {
        return Err(entity_refusal(EntityError::WorkItemNotClosed).into());
    }
    repositories
        .closing()
        .check_reopen::<B>(
            tx,
            name,
            &assigned.item,
            assigned.sprint.as_ref(),
            assigned.release.as_ref(),
        )
        .await?;
    assigned.item.reopen().map_err(entity_refusal)?;
    Ok(())
}

/// Writes what an operation changed in `item`, held X, from `before`, and in its tags, from
/// `tags_before` to `tags_after`, whose rows the caller has written: the Work Item when a field
/// of its own changed; one `modify` `workitem` entry with every change, stamped `now` (L5,
/// FR-AUD-014); and last, since they lock columns, its cards on `boards` (as
/// `CardMaintenance::boards` returned them) when its state or its tags did (FR-KBN-004…006,
/// FR-KBN-021). Nothing when nothing changed. Returns whether something changed.
pub(crate) async fn write_changes<B, P>(
    tx: &mut B::Tx<'_>,
    repositories: &P,
    caller: &Caller,
    (name, boards): (&ProjectName, &[Board]),
    (before, item): (&WorkItem, &WorkItem),
    (tags_before, tags_after): (&BTreeSet<TagId>, &BTreeSet<TagId>),
    now: UtcDateTimeMs,
) -> Result<bool, OpError>
where
    B: IDataBackend,
    P: IProjectRepositories<B>,
{
    let retagged = tags_before != tags_after;
    if item == before && !retagged {
        return Ok(false);
    }
    if item != before {
        work_items::update::<B, P::WorkItems>(repositories.work_items(), &mut *tx, name, item)
            .await?;
    }
    let mut audit = AuditWriter::for_caller(caller);
    audit.project_modify(
        ProjectAuditEntity::WorkItem,
        item.id.get(),
        WorkItemChanges::new()
            .fields(before, item)
            .tags(tags_before, tags_after)
            .finish(),
    );
    audit
        .finish_at(now)?
        .write_project::<B, P::AuditLog>(&mut *tx, repositories.audit_log(), name)
        .await?;
    if retagged || item.closeddt() != before.closeddt() {
        repositories
            .cards()
            .sync_work_item::<B>(tx, name, boards, item, None)
            .await?;
    }
    Ok(true)
}

/// The new assignee of a write that `assignee` asks for, checked after the permission check and
/// before any project row, even when it is the current one (FR-WI-030, FR-WI-031, FR-WI-034); an
/// unassignment examines nothing.
#[allow(
    clippy::option_option,
    reason = "PATCH: omitted is unchanged, null clears (web-api.md Representation)"
)]
pub(crate) async fn assignee_change<B, R>(
    tx: &mut B::Tx<'_>,
    central: &R,
    project: ProjectId,
    assignee: Option<Option<u32>>,
) -> Result<Option<Option<UserId>>, OpError>
where
    B: IDataBackend,
    R: ICentralRepositories<B>,
{
    Ok(match assignee {
        None => None,
        Some(None) => Some(None),
        Some(Some(user)) => Some(Some(
            assignee::check_eligible::<B, R>(tx, central, project, user).await?,
        )),
    })
}

/// Applies `edit` to the Work Item of `assigned`, as [`lock_assigned`] locked it with the target
/// Sprint and Release of `edit`, under the rules of FR-WI-010, FR-WI-016, FR-CLS-005, FR-SPR-011,
/// FR-SPR-020, FR-REL-007 and FR-REL-015; `new_assignee` comes from [`assignee_change`]. Changes
/// the Work Item only; the caller writes it with [`write_changes`].
#[allow(
    clippy::option_option,
    reason = "PATCH: omitted is unchanged, null clears (web-api.md Representation)"
)]
pub(crate) async fn edit_locked<B, P>(
    tx: &mut B::Tx<'_>,
    repositories: &P,
    name: &ProjectName,
    assigned: &mut Assigned,
    edit: &Edit,
    new_assignee: Option<Option<UserId>>,
) -> Result<(), OpError>
where
    B: IDataBackend,
    P: IProjectRepositories<B>,
{
    let item = &mut assigned.item;
    if edit.kind.is_some_and(|k| k != item.kind()) {
        return Err(conflict(
            Code::WiKindImmutable,
            "FR-WI-010",
            "The kind of a Work Item cannot change.",
        )
        .into());
    }
    edit.apply_fields(item);
    if let Some(parent) = edit.parent {
        let parent_ref = parent_change::<B, P>(&mut *tx, repositories, name, item, parent).await?;
        item.set_parent(parent_ref).map_err(entity_refusal)?;
    }
    if let Some(sprint) = edit.sprint
        && sprint != item.sprint()
    {
        assignment::check_sprint(
            item.kind(),
            assigned.sprint.as_ref(),
            assigned.target_sprint.as_ref(),
        )?;
        item.set_sprint(sprint).map_err(entity_refusal)?;
    }
    if let Some(release) = edit.release
        && release != item.release()
    {
        assignment::check_release(
            item.kind(),
            assigned.release.as_ref(),
            assigned.target_release.as_ref(),
        )?;
        item.set_release(release).map_err(entity_refusal)?;
    }
    // FR-WI-035: no freeze or state check applies to the assignee.
    if let Some(assignee) = new_assignee {
        item.set_assignee(assignee);
    }
    Ok(())
}
