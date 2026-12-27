//! The `WorkItems` unit: Work Item create, read, list, update, close, reopen and delete, blocking
//! links and tag application (layered-architecture.md, Business units; work-items.md,
//! closing-rules.md, tags.md).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{
    ActivityInput, ActivityItem, ActivityShow, BulkEditInput, BulkEditResult, FilterMode,
    FilterView, NewWorkItemInput, ParentTitle, ReleaseOption, ResultPage, SprintOption,
    WorkItemActivityView, WorkItemDetail, WorkItemListInput, WorkItemListView, WorkItemPageView,
    WorkItemPanelView, WorkItemPatch, WorkItemRowView, WorkItemRowsView, WorkItemState,
    WorkItemView,
};
use planner_business_contracts::error::{BusinessError, Code, ErrorExtension, FieldCode};
use planner_business_contracts::services::work_items::IWorkItemService;
use planner_data::backend::IDataBackend;
use planner_data::error::DataError;
use planner_data::page::{LockMode, Order, PageRequest};
use planner_data::query::{Condition, WorkItemQuery};
use planner_data::repositories::{
    ActivityFilter, ActivityKey, BlockingFilter, CommentFilter, WorkItemEnds, WorkItemFilter,
};
use planner_data::source::IDataSource;
use planner_domain::entities::{
    Blocking, BlockingKey, Board, EntityError, NewWorkItem, ParentRef, Release, Sprint, WorkItem,
    WorkItemTag,
};
use planner_domain::enums::{AuditAction, ProjectAuditEntity, WorkItemKind};
use planner_domain::ids::{ProjectId, ReleaseId, SprintId, TagId, UserId, WorkItemId};
use planner_domain::time::{UtcDate, UtcDateTimeMs};
use planner_domain::values::{LongText, ProjectName, Title};

use crate::bulk_edit;
use crate::comments::view as comment_view;
use crate::internal::activity::{self, References};
use crate::internal::assignee;
use crate::internal::audit_writer::AuditWriter;
use crate::internal::calls;
use crate::internal::changes::{self, WorkItemChanges};
use crate::internal::clock::IClock;
use crate::internal::closing;
use crate::internal::filter;
use crate::internal::input::{Fields, page_request, project_path};
use crate::internal::permission::{EffectivePermission, Need};
use crate::internal::plumbing::project::{
    blockings, comments, project_settings, releases, sprints, tags, work_item_tags, work_items,
};
use crate::internal::refusal::{
    conflict, entity_refusal, from_op, internal, not_found, reference_not_found,
};
use crate::internal::repositories::{ICentralRepositories, IProjectRepositories};
use crate::internal::rows::{self, RowContext};
use crate::internal::tx_runner::OpError;
use crate::internal::unit::{ProjectDeps, check_read_in, check_write, result_page, write_audit};

/// The `WorkItems` unit (LA2 naming: `IWorkItemService` / `WorkItemService`), over the data
/// source `D`, the clock `C`, the central repositories `R` and the project repositories `P`
/// (layered-architecture.md, Business units).
#[derive(Debug)]
pub struct WorkItemService<B, D, C, R, P> {
    deps: ProjectDeps<B, D, C, R, P>,
}

impl<B, D, C, R, P> WorkItemService<B, D, C, R, P> {
    /// The unit over its dependencies, each shared by the container (LA20).
    #[must_use]
    pub const fn new(source: Arc<D>, clock: Arc<C>, central: Arc<R>, project: Arc<P>) -> Self {
        Self {
            deps: ProjectDeps::new(source, clock, central, project),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Refusals and small rules
// ---------------------------------------------------------------------------------------------

/// `NOT_FOUND` for a Work Item id that names no Work Item.
pub(crate) fn work_item_not_found() -> BusinessError {
    not_found("The Work Item does not exist.")
}

/// The Work Item named by a path parameter; an id beyond the `work_items` id range names no
/// Work Item, `NOT_FOUND`.
pub(crate) fn work_item_path(id: u32) -> Result<WorkItemId, BusinessError> {
    WorkItemId::new(id).map_err(|_| work_item_not_found())
}

/// `SPR_ASSIGNMENT_FROZEN` (FR-SPR-020) naming `closed_sprint`: the Work Item's current Sprint
/// when it is closed (a removal, or a move out of it), `None` for an assignment to a closed
/// Sprint from one that is not closed or from none (web-api.md Errors).
fn sprint_frozen(closed_sprint: Option<SprintId>) -> BusinessError {
    conflict(
        Code::SprAssignmentFrozen,
        "FR-SPR-020",
        "The assignments of a closed Sprint are frozen.",
    )
    .with_extension(ErrorExtension::ClosedSprint(
        closed_sprint.map(|id| u32::from(id.get())),
    ))
}

/// `REL_ASSIGNMENT_FROZEN` (FR-REL-015) naming `released_release`, as [`sprint_frozen`] for the
/// Work Item's current Release when it is released.
fn release_frozen(released_release: Option<ReleaseId>) -> BusinessError {
    conflict(
        Code::RelAssignmentFrozen,
        "FR-REL-015",
        "The assignments of a released Release are frozen.",
    )
    .with_extension(ErrorExtension::ReleasedRelease(
        released_release.map(|id| u32::from(id.get())),
    ))
}

/// Whether `sprint` is closed (FR-SPR-020, FR-CLS-006).
pub(crate) fn sprint_closed(sprint: Option<&Sprint>) -> bool {
    sprint.is_some_and(|s| s.state() == planner_domain::enums::SprintState::Closed)
}

/// Whether `release` is released (FR-REL-015, FR-CLS-006).
pub(crate) fn release_released(release: Option<&Release>) -> bool {
    release.is_some_and(|r| r.releaseddt().is_some())
}

/// The flags of a Work Item for a caller who may write or not (business-outputs.md, Rights and
/// state flags; LA29): `can_close`, `can_reopen`, `can_block`.
const fn flags(item: &WorkItem, can_write: bool) -> (bool, bool, bool) {
    let closed = item.closeddt().is_some();
    (
        can_write && !closed,
        can_write && closed,
        can_write && matches!(item.kind(), WorkItemKind::Issue),
    )
}

// ---------------------------------------------------------------------------------------------
// Locks
// ---------------------------------------------------------------------------------------------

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

/// Locks the Work Item `id` in L3 order (Sprint and Release rows before Work Item rows): a
/// plain read gives its Sprint and Release, which are locked S with `target_sprint` and
/// `target_release` (ascending id per table), then the Work Item is locked X; if its Sprint or
/// Release changed meanwhile, the whole transaction is re-run (`Retryable`, L4). `NOT_FOUND`
/// when the Work Item is absent; `REFERENCE_NOT_FOUND` when a target is absent.
pub(crate) async fn lock_assigned<B, P>(
    tx: &mut B::Tx<'_>,
    repositories: &P,
    project: &ProjectName,
    id: WorkItemId,
    target_sprint: Option<SprintId>,
    target_release: Option<ReleaseId>,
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
    if item.sprint() != seen.sprint() || item.release() != seen.release() {
        // The assignment changed between the plain read and the lock: re-run (L4).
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

// ---------------------------------------------------------------------------------------------
// Input
// ---------------------------------------------------------------------------------------------

/// The kind of an input (FR-WI-001): one of the eight literals, after trimming.
fn kind_input(fields: &mut Fields, value: Option<&str>) -> Option<WorkItemKind> {
    let text = fields.required("kind", value, "FR-WI-005")?.trim();
    if text.is_empty() {
        fields.refuse("kind", FieldCode::Required, "FR-PLT-006");
        return None;
    }
    let kind = WorkItemKind::from_db_str(text);
    if kind.is_none() {
        fields.refuse("kind", FieldCode::Malformed, "FR-WI-001");
    }
    kind
}

/// A validated creation input (FR-WI-002…005, FR-WI-011, FR-WI-012, FR-WI-025).
#[derive(Debug)]
struct NewItem {
    kind: WorkItemKind,
    title: Title,
    desc: LongText,
    parent: Option<u32>,
    planstart: Option<UtcDate>,
    planend: Option<UtcDate>,
    starteddt: Option<UtcDateTimeMs>,
    sprint: Option<SprintId>,
    release: Option<ReleaseId>,
    assignee: Option<u32>,
    /// The tag ids to apply, each once, in ascending id (FR-WI-039; L3 locks them in that
    /// order).
    tags: Vec<u32>,
}

impl NewItem {
    /// Parses `input`; every refused field in one `VALIDATION_FAILED`.
    fn parse(input: &NewWorkItemInput) -> Result<Self, BusinessError> {
        let mut fields = Fields::new();
        let kind = kind_input(&mut fields, input.kind.as_deref());
        let title = fields.text(
            "title",
            input.title.as_deref(),
            Title::new,
            "FR-WI-005",
            "FR-WI-025",
        );
        let desc = fields.text(
            "desc",
            input.desc.as_deref(),
            LongText::new,
            "FR-WI-005",
            "FR-WI-025",
        );
        let planstart = fields.date("planstart", input.planstart.as_deref(), "FR-WI-011");
        let planend = fields.date("planend", input.planend.as_deref(), "FR-WI-011");
        let starteddt = fields.date_time_ms("starteddt", input.starteddt.as_deref(), "FR-WI-012");
        fields.finish()?;
        match (kind, title, desc) {
            (Some(kind), Some(title), Some(desc)) => Ok(Self {
                kind,
                title,
                desc,
                parent: input.parent,
                planstart,
                planend,
                starteddt,
                sprint: input.sprint.map(SprintId::new),
                release: input.release.map(ReleaseId::new),
                assignee: input.assignee,
                tags: {
                    // A tag named more than once is applied once (FR-WI-039).
                    let mut tags = input.tags.clone();
                    tags.sort_unstable();
                    tags.dedup();
                    tags
                },
            }),
            _ => Err(internal("Work Item input accepted without a value")),
        }
    }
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
    /// The user id as given; [`assignee_change`] checks it.
    pub assignee: Option<Option<u32>>,
}

impl Edit {
    /// Parses `patch`; every refused field in one `VALIDATION_FAILED`.
    fn parse(patch: &WorkItemPatch) -> Result<Self, BusinessError> {
        let mut fields = Fields::new();
        let kind = match patch.kind.as_deref() {
            None => None,
            some => kind_input(&mut fields, some),
        };
        let title = patch
            .title
            .as_deref()
            .and_then(|t| fields.check("title", Title::new(t), "FR-WI-025"));
        let desc = patch
            .desc
            .as_deref()
            .and_then(|t| fields.check("desc", LongText::new(t), "FR-WI-025"));
        let planstart = fields.patch_date("planstart", patch.planstart.as_ref(), "FR-WI-011");
        let planend = fields.patch_date("planend", patch.planend.as_ref(), "FR-WI-011");
        let starteddt =
            fields.patch_date_time_ms("starteddt", patch.starteddt.as_ref(), "FR-WI-012");
        fields.finish()?;
        let parent = match patch.parent {
            Some(Some(parent)) => Some(Some(parent_id(parent)?)),
            Some(None) => Some(None),
            None => None,
        };
        Ok(Self {
            kind,
            title,
            desc,
            parent,
            planstart,
            planend,
            starteddt,
            sprint: patch.sprint.map(|s| s.map(SprintId::new)),
            release: patch.release.map(|r| r.map(ReleaseId::new)),
            assignee: patch.assignee,
        })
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
fn parent_id(id: u32) -> Result<WorkItemId, BusinessError> {
    WorkItemId::new(id).map_err(|_| reference_not_found("The parent Work Item does not exist."))
}

/// The `blocked_by` and `blocks` sets of `wiid` among `links` (FR-WI-009).
pub(crate) fn link_sets(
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

/// The [`WorkItemDetail`] of `item` read in the transaction `tx`, after its writes: its tags
/// with their rows (one statement), its blocking links by a locking read (L7), so the detail is
/// current (FR-KBN-028), and its assignee's name by a plain read (FR-WI-037).
pub(crate) async fn detail_in_tx<B, R, P>(
    tx: &mut B::Tx<'_>,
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
    let refs = assignee::user_refs::<B, R>(Some(&mut *tx), central, item.assignee()).await?;
    let item_tags = calls::tags_with_rows::<B, P::WorkItemTags>(
        repositories.work_item_tags(),
        Some(&mut *tx),
        name,
        &[item.id],
    )
    .await?
    .into_iter()
    .map(|(_, tag)| tag)
    .collect();
    let links = calls::lock_links_of::<B, P::Blockings>(
        repositories.blockings(),
        tx,
        name,
        item.id,
        LockMode::Shared,
    )
    .await?;
    let (blocked_by, blocks) = link_sets(&links, item.id);
    let (can_close, can_reopen, can_block) = flags(&item, permission.allows(Need::Write));
    Ok(WorkItemDetail {
        assignee: assignee::lookup(&refs, item.assignee()),
        item,
        tags: item_tags,
        blocked_by: blocked_by.into_iter().collect(),
        blocks: blocks.into_iter().collect(),
        can_close,
        can_reopen,
        can_block,
    })
}

// ---------------------------------------------------------------------------------------------
// Operations
// ---------------------------------------------------------------------------------------------

// ---------------------------------------------------------------------------------------------
// Rows of the WEBSITE's Work Item list
// ---------------------------------------------------------------------------------------------

/// The state `query` selects, and the query of the one state still to count: `query` without
/// its `state` condition and with the other state, `open` when it has none (FR-VIEW-042,
/// FR-VIEW-049). The total of `query` and the total of the returned query give both counts.
fn state_to_count(query: &WorkItemQuery) -> (Option<WorkItemState>, WorkItemQuery) {
    let mut other = query.clone();
    let mut applied = None;
    other.conditions.retain(|condition| match condition {
        Condition::Open => {
            applied = Some(WorkItemState::Open);
            false
        }
        Condition::Closed => {
            applied = Some(WorkItemState::Closed);
            false
        }
        _ => true,
    });
    other.conditions.push(match applied {
        Some(WorkItemState::Open) => Condition::Closed,
        Some(WorkItemState::Closed) | None => Condition::Open,
    });
    (applied, other)
}

/// The rows of `items`, in their order, read in `tx`: the project's Sprints in one statement,
/// then [`rows::read`]; nothing for no item (FR-VIEW-049).
async fn row_views<B, R, P>(
    tx: &mut B::Tx<'_>,
    (central, repositories): (&R, &P),
    name: &ProjectName,
    today: UtcDate,
    items: Vec<WorkItem>,
) -> Result<Vec<WorkItemRowView>, OpError>
where
    B: IDataBackend,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    if items.is_empty() {
        return Ok(Vec::new());
    }
    let context = RowContext::read::<B, P>(&mut *tx, repositories, name, today).await?;
    rows::read::<B, R, P>(
        &mut *tx,
        (central, repositories),
        (&mut BTreeMap::new(), &context),
        name,
        items,
    )
    .await
}

/// The Work Item list of the WEBSITE in `tx`, every statement on its one connection and
/// snapshot: the permission check, the filter (refusal steps 1–6, view `List`), the page, the
/// count its total does not give, and the rows. The statement count does not depend on the
/// number of rows, but for one primary-key read per distinct assignee (FR-VIEW-049).
async fn rows_in_tx<B, C, R, P>(
    tx: &mut B::Tx<'_>,
    (central, clock, repositories): (&R, &C, &P),
    caller: &Caller,
    name: &ProjectName,
    (input, request): (&WorkItemListInput, &PageRequest),
) -> Result<WorkItemRowsView, OpError>
where
    B: IDataBackend,
    C: IClock,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    check_read_in::<B, R, C>(&mut *tx, central, clock, caller, name, Need::Read).await?;
    let parsed = filter::parse(&input.filter, FilterView::List, FilterMode::Request)?;
    let resolved = filter::resolve::<B, R, P>(
        Some(&mut *tx),
        (central, repositories),
        name,
        caller.user(),
        parsed,
    )
    .await?;
    let page = calls::list_view::<B, P::WorkItems>(
        repositories.work_items(),
        Some(&mut *tx),
        name,
        &resolved.query,
        request,
    )
    .await?;
    let (applied, other) = state_to_count(&resolved.query);
    // Only the total is wanted: the smallest page the data layer accepts.
    let counted = calls::list_view::<B, P::WorkItems>(
        repositories.work_items(),
        Some(&mut *tx),
        name,
        &other,
        &PageRequest {
            offset: 0,
            limit: 1,
            order: Order::Asc,
        },
    )
    .await?
    .total;
    let (open, closed) = match applied {
        Some(WorkItemState::Open) => (page.total, counted),
        Some(WorkItemState::Closed) => (counted, page.total),
        // Both totals come from one snapshot, so the open ones are among all of them.
        None => (counted, page.total.saturating_sub(counted)),
    };
    let items = row_views::<B, R, P>(
        &mut *tx,
        (central, repositories),
        name,
        clock.today(),
        page.items,
    )
    .await?;
    Ok(WorkItemRowsView {
        page: ResultPage {
            items,
            total: page.total,
            limit: request.limit,
            offset: request.offset,
        },
        filter: resolved.applied,
        open,
        closed,
    })
}

/// The row of the Work Item `id` in `tx`: the permission check, the Work Item (`NOT_FOUND` when
/// absent) and its row (FR-VIEW-049).
async fn row_in_tx<B, C, R, P>(
    tx: &mut B::Tx<'_>,
    (central, clock, repositories): (&R, &C, &P),
    caller: &Caller,
    name: &ProjectName,
    id: u32,
) -> Result<WorkItemRowView, OpError>
where
    B: IDataBackend,
    C: IClock,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    check_read_in::<B, R, C>(&mut *tx, central, clock, caller, name, Need::Read).await?;
    let id = work_item_path(id)?;
    let item =
        work_items::get::<B, P::WorkItems>(repositories.work_items(), Some(&mut *tx), name, &id)
            .await?
            .ok_or_else(work_item_not_found)?;
    row_views::<B, R, P>(
        &mut *tx,
        (central, repositories),
        name,
        clock.today(),
        vec![item],
    )
    .await?
    .pop()
    .ok_or_else(|| internal("a Work Item row is missing").into())
}

// ---------------------------------------------------------------------------------------------
// The WEBSITE's Work Item page
// ---------------------------------------------------------------------------------------------

/// What the Work Item page shows besides the drawer's part, read in `tx`: the row of the Work
/// Item of `detail` and of those at the other end of its links, by id, and the ends of its audit
/// log (FR-WI-009, FR-AUD-002).
async fn page_parts_in_tx<B, C, R, P>(
    tx: &mut B::Tx<'_>,
    (central, clock, repositories): (&R, &C, &P),
    name: &ProjectName,
    detail: &WorkItemDetail,
) -> Result<
    (
        BTreeMap<WorkItemId, WorkItemRowView>,
        WorkItemEnds,
        activity::Users,
    ),
    OpError,
>
where
    B: IDataBackend,
    C: IClock,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    let linked: Vec<WorkItemId> = detail
        .blocked_by
        .iter()
        .chain(&detail.blocks)
        .copied()
        .collect();
    let mut items = calls::work_items_by_ids::<B, P::WorkItems>(
        repositories.work_items(),
        &mut *tx,
        name,
        &linked,
    )
    .await?;
    items.push(detail.item.clone());
    let rows = row_views::<B, R, P>(
        &mut *tx,
        (central, repositories),
        name,
        clock.today(),
        items,
    )
    .await?
    .into_iter()
    .map(|row| (row.item.id, row))
    .collect();
    let ends = calls::work_item_ends::<B, P::AuditLog>(
        repositories.audit_log(),
        &mut *tx,
        name,
        detail.item.id,
    )
    .await?;
    let actors: Vec<UserId> = [&ends.created, &ends.newest]
        .into_iter()
        .flatten()
        .map(planner_domain::entities::AuditEntry::user)
        .collect();
    let users = activity::read_users::<B, R>(&mut *tx, central, actors).await?;
    Ok((rows, ends, users))
}

/// One page of the activity of the Work Item `id` in `tx`: the permission check, the Work Item
/// (`NOT_FOUND` when absent), the keys of the page and the counts, the comments and entries of
/// those keys, and the names the entries need (FR-CMT-002, FR-AUD-010).
async fn activity_in_tx<B, C, R, P>(
    tx: &mut B::Tx<'_>,
    (central, clock, repositories): (&R, &C, &P),
    caller: &Caller,
    (name, id): (&ProjectName, u32),
    (show, request): (ActivityShow, &PageRequest),
) -> Result<WorkItemActivityView, OpError>
where
    B: IDataBackend,
    C: IClock,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    let grant =
        check_read_in::<B, R, C>(&mut *tx, central, clock, caller, name, Need::Read).await?;
    let id = work_item_path(id)?;
    if !work_items::exists::<B, P::WorkItems>(repositories.work_items(), Some(&mut *tx), name, &id)
        .await?
    {
        return Err(work_item_not_found().into());
    }
    let filter = match show {
        ActivityShow::All => ActivityFilter::All,
        ActivityShow::Comments => ActivityFilter::Comments,
        ActivityShow::History => ActivityFilter::Entries,
    };
    let page = calls::work_item_activity::<B, P::AuditLog>(
        repositories.audit_log(),
        &mut *tx,
        name,
        (id, filter),
        request,
    )
    .await?;
    let (mut entry_ids, mut comment_ids) = (Vec::new(), Vec::new());
    for key in &page.items {
        match key {
            ActivityKey::Entry(id) => entry_ids.push(*id),
            ActivityKey::Comment(id) => comment_ids.push(*id),
        }
    }
    let mut references = References::default();
    let mut entries = BTreeMap::new();
    for entry in calls::entries_by_ids::<B, P::AuditLog>(
        repositories.audit_log(),
        &mut *tx,
        name,
        &entry_ids,
    )
    .await?
    {
        references.add_entry(&entry);
        entries.insert(entry.id, entry);
    }
    let mut comments = BTreeMap::new();
    for comment in calls::comments_by_ids::<B, P::Comments>(
        repositories.comments(),
        &mut *tx,
        name,
        &comment_ids,
    )
    .await?
    {
        references.add_user(comment.author());
        comments.insert(comment.id, comment);
    }
    let (users, names) =
        activity::read_names::<B, R, P>(&mut *tx, (central, repositories), name, &references)
            .await?;
    let mut items = Vec::with_capacity(page.items.len());
    for key in page.items {
        // The keys and their rows are read on one snapshot.
        let missing = || internal("an activity item has no row");
        items.push(match key {
            ActivityKey::Entry(id) => {
                let entry = entries.remove(&id).ok_or_else(missing)?;
                ActivityItem::Change(activity::entry_view(&users, entry)?)
            }
            ActivityKey::Comment(id) => {
                let comment = comments.remove(&id).ok_or_else(missing)?;
                let author = activity::known_user(&users, comment.author())?;
                ActivityItem::Comment(comment_view(comment, author, caller, grant.permission))
            }
        });
    }
    Ok(WorkItemActivityView {
        page: ResultPage {
            items,
            total: match show {
                ActivityShow::All => page.comments.saturating_add(page.entries),
                ActivityShow::Comments => page.comments,
                ActivityShow::History => page.entries,
            },
            limit: request.limit,
            offset: request.offset,
        },
        comments: page.comments,
        changes: page.entries,
        names,
    })
}

impl<B, D, C, R, P> WorkItemService<B, D, C, R, P>
where
    B: IDataBackend,
    D: IDataSource<B>,
    C: IClock,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    /// The [`WorkItemDetail`] of `item` for a caller with `permission`, read after the write
    /// with plain reads (reads that decide nothing, layered-architecture.md Transactions).
    pub(crate) async fn detail(
        &self,
        project: &ProjectName,
        item: WorkItem,
        permission: &EffectivePermission,
    ) -> Result<WorkItemDetail, BusinessError> {
        let repositories = &*self.deps.project;
        let item_tags = calls::tags_with_rows::<B, P::WorkItemTags>(
            repositories.work_item_tags(),
            None,
            project,
            &[item.id],
        )
        .await
        .map_err(from_op)?
        .into_iter()
        .map(|(_, tag)| tag)
        .collect();
        let filter = BlockingFilter {
            involving: Some(item.id),
        };
        let links = blockings::list_all::<B, P::Blockings>(
            repositories.blockings(),
            None,
            project,
            &filter,
        )
        .await
        .map_err(from_op)?;
        let blocked_by = links
            .iter()
            .filter(|l| l.blocked() == item.id)
            .map(planner_domain::entities::Blocking::blocker)
            .collect();
        let blocks = links
            .iter()
            .filter(|l| l.blocker() == item.id)
            .map(planner_domain::entities::Blocking::blocked)
            .collect();
        let refs = assignee::user_refs::<B, R>(None, &*self.deps.central, item.assignee())
            .await
            .map_err(from_op)?;
        let (can_close, can_reopen, can_block) = flags(&item, permission.allows(Need::Write));
        Ok(WorkItemDetail {
            assignee: assignee::lookup(&refs, item.assignee()),
            item,
            tags: item_tags,
            blocked_by,
            blocks,
            can_close,
            can_reopen,
            can_block,
        })
    }

    /// The Work Items of the project with their assignees, under the filter, every token and
    /// the free text applying, and the filter as applied (FR-VIEW-002, FR-VIEW-035…046,
    /// FR-WI-015; business-outputs.md Work Item filter): the read permission check, then the
    /// filter's refusal steps 1–6 (mode `Request`, view `List`), then one page.
    pub(crate) async fn list(
        &self,
        caller: &Caller,
        project: &str,
        input: &WorkItemListInput,
    ) -> Result<WorkItemListView, BusinessError> {
        let request = page_request(&input.page)?;
        let grant = self.deps.check_read(caller, project, Need::Read).await?;
        let parsed = filter::parse(&input.filter, FilterView::List, FilterMode::Request)?;
        let central = &*self.deps.central;
        let repositories = &*self.deps.project;
        let name = grant.project.name();
        let resolved =
            filter::resolve::<B, R, P>(None, (central, repositories), name, caller.user(), parsed)
                .await
                .map_err(from_op)?;
        let page = calls::list_view::<B, P::WorkItems>(
            repositories.work_items(),
            None,
            name,
            &resolved.query,
            &request,
        )
        .await
        .map_err(from_op)?;
        let refs = assignee::user_refs::<B, R>(
            None,
            central,
            page.items.iter().filter_map(WorkItem::assignee),
        )
        .await
        .map_err(from_op)?;
        Ok(WorkItemListView {
            page: result_page(page, &request, |item| WorkItemView {
                assignee: assignee::lookup(&refs, item.assignee()),
                item,
            }),
            filter: resolved.applied,
        })
    }

    /// One Work Item with its tags, blocking links and flags.
    pub(crate) async fn get(
        &self,
        caller: &Caller,
        project: &str,
        id: u32,
    ) -> Result<WorkItemDetail, BusinessError> {
        let grant = self.deps.check_read(caller, project, Need::Read).await?;
        let id = work_item_path(id)?;
        let name = grant.project.name();
        let item =
            work_items::get::<B, P::WorkItems>(self.deps.project.work_items(), None, name, &id)
                .await
                .map_err(from_op)?
                .ok_or_else(work_item_not_found)?;
        self.detail(name, item, &grant.permission).await
    }

    /// One Work Item as the board drawer shows it (FR-KBN-073 to FR-KBN-075), with plain reads
    /// (reads that decide nothing, layered-architecture.md Transactions): its detail, its
    /// parent, Sprint and Release, its open blockers and its child progress. A parent, Sprint
    /// or Release deleted since the Work Item was read is `None`.
    pub(crate) async fn panel(
        &self,
        caller: &Caller,
        project: &str,
        id: u32,
    ) -> Result<WorkItemPanelView, BusinessError> {
        let grant = self.deps.check_read(caller, project, Need::Read).await?;
        let id = work_item_path(id)?;
        let name = grant.project.name();
        let repositories = &*self.deps.project;
        let item = work_items::get::<B, P::WorkItems>(repositories.work_items(), None, name, &id)
            .await
            .map_err(from_op)?
            .ok_or_else(work_item_not_found)?;
        let detail = self.detail(name, item, &grant.permission).await?;
        let parent = match detail.item.parent() {
            Some(parent) => work_items::get::<B, P::WorkItems>(
                repositories.work_items(),
                None,
                name,
                &parent.id,
            )
            .await
            .map_err(from_op)?
            .map(|parent| ParentTitle {
                id: parent.id,
                title: parent.title,
            }),
            None => None,
        };
        let sprint = match detail.item.sprint() {
            Some(sprint) => {
                sprints::get::<B, P::Sprints>(repositories.sprints(), None, name, &sprint)
                    .await
                    .map_err(from_op)?
                    .map(|sprint| SprintOption {
                        id: sprint.id,
                        name: sprint.name().clone(),
                    })
            }
            None => None,
        };
        let release = match detail.item.release() {
            Some(release) => {
                releases::get::<B, P::Releases>(repositories.releases(), None, name, &release)
                    .await
                    .map_err(from_op)?
                    .map(|release| ReleaseOption {
                        id: release.id,
                        name: release.name().clone(),
                    })
            }
            None => None,
        };
        let open_blockers = calls::open_blocker_counts::<B, P::Blockings>(
            repositories.blockings(),
            None,
            name,
            &[id],
        )
        .await
        .map_err(from_op)?
        .get(&id)
        .copied()
        .unwrap_or(0);
        let children =
            calls::child_progress::<B, P::WorkItems>(repositories.work_items(), None, name, &[id])
                .await
                .map_err(from_op)?
                .get(&id)
                .copied();
        Ok(WorkItemPanelView {
            detail,
            parent,
            sprint,
            release,
            open_blockers,
            children,
        })
    }

    /// The Work Item list as the WEBSITE shows it (FR-VIEW-049): the checks and refusals of
    /// [`Self::list`] in the same order, then the page, the counts and the rows. One
    /// transaction, plain reads only, so that they agree with each other
    /// (layered-architecture.md R1; as the board read).
    pub(crate) async fn rows(
        &self,
        caller: &Caller,
        project: &str,
        input: &WorkItemListInput,
    ) -> Result<WorkItemRowsView, BusinessError> {
        let request = page_request(&input.page)?;
        let name = project_path(project)?;
        let (central, clock, repositories) =
            (&*self.deps.central, &*self.deps.clock, &*self.deps.project);
        let (name, request) = (&name, &request);
        self.deps
            .runner()
            .run(|mut tx| async move {
                let result = rows_in_tx::<B, C, R, P>(
                    &mut tx,
                    (central, clock, repositories),
                    caller,
                    name,
                    (input, request),
                )
                .await;
                (tx, result)
            })
            .await
    }

    /// One row of the WEBSITE's Work Item list (FR-VIEW-049), in one transaction of plain
    /// reads as [`Self::rows`], with the refusals of [`Self::get`].
    pub(crate) async fn row(
        &self,
        caller: &Caller,
        project: &str,
        id: u32,
    ) -> Result<WorkItemRowView, BusinessError> {
        let name = project_path(project)?;
        let (central, clock, repositories) =
            (&*self.deps.central, &*self.deps.clock, &*self.deps.project);
        let name = &name;
        self.deps
            .runner()
            .run(|mut tx| async move {
                let result = row_in_tx::<B, C, R, P>(
                    &mut tx,
                    (central, clock, repositories),
                    caller,
                    name,
                    id,
                )
                .await;
                (tx, result)
            })
            .await
    }

    /// The Work Item as its page of the WEBSITE shows it (FR-WI-002, FR-WI-009, FR-AUD-010):
    /// [`Self::panel`], whose checks and refusals decide, then the rest in one transaction of
    /// plain reads. A Work Item deleted between the two is absent from the links.
    pub(crate) async fn page(
        &self,
        caller: &Caller,
        project: &str,
        id: u32,
    ) -> Result<WorkItemPageView, BusinessError> {
        let panel = self.panel(caller, project, id).await?;
        let name = project_path(project)?;
        let (central, clock, repositories) =
            (&*self.deps.central, &*self.deps.clock, &*self.deps.project);
        let (name, detail) = (&name, &panel.detail);
        let (rows, ends, users) = self
            .deps
            .runner()
            .run(|mut tx| async move {
                let result = page_parts_in_tx::<B, C, R, P>(
                    &mut tx,
                    (central, clock, repositories),
                    name,
                    detail,
                )
                .await;
                (tx, result)
            })
            .await?;
        let own = rows
            .get(&detail.item.id)
            .ok_or_else(|| internal("a Work Item row is missing"))?;
        let linked = |ids: &[WorkItemId]| {
            let ids: BTreeSet<WorkItemId> = ids.iter().copied().collect();
            ids.iter().filter_map(|id| rows.get(id).cloned()).collect()
        };
        let entry = |entry: Option<_>| {
            entry
                .map(|entry| activity::entry_view(&users, entry))
                .transpose()
        };
        Ok(WorkItemPageView {
            assignee_has_photo: own.assignee_has_photo,
            overdue: own.overdue,
            blocked_by: linked(&detail.blocked_by),
            blocks: linked(&detail.blocks),
            created: entry(ends.created)?,
            updated: entry(ends.newest)?,
            panel,
        })
    }

    /// One page of the activity of a Work Item (FR-CMT-002, FR-AUD-010), in one transaction of
    /// plain reads as [`Self::rows`], with the refusals of [`Self::get`] and of the page.
    pub(crate) async fn activity(
        &self,
        caller: &Caller,
        project: &str,
        id: u32,
        input: &ActivityInput,
    ) -> Result<WorkItemActivityView, BusinessError> {
        let request = page_request(&input.page)?;
        let name = project_path(project)?;
        let (central, clock, repositories) =
            (&*self.deps.central, &*self.deps.clock, &*self.deps.project);
        let (name, request, show) = (&name, &request, input.show);
        self.deps
            .runner()
            .run(|mut tx| async move {
                let result = activity_in_tx::<B, C, R, P>(
                    &mut tx,
                    (central, clock, repositories),
                    caller,
                    (name, id),
                    (show, request),
                )
                .await;
                (tx, result)
            })
            .await
    }

    /// Creates a Work Item (data-integrity-and-concurrency.md, Rule enforcement): S on the
    /// target Sprint and Release (`SPR_ASSIGNMENT_FROZEN`, `REL_ASSIGNMENT_FROZEN`), then S on
    /// the parent (`CLS_PARENT_CLOSED`, FR-CLS-002), whose kind gives the `ParentRef` (DM7);
    /// the kind rules of `NewWorkItem::new` (`WI_PARENT_NOT_ALLOWED`, `SPR_KIND_NOT_ALLOWED`,
    /// `REL_KIND_NOT_ALLOWED`); S on each tag given, ascending, a missing one refusing the
    /// whole creation (FR-WI-039); the insert and its tags; its cards (FR-KBN-021); `create`
    /// `workitem`, with no `changes`.
    pub(crate) async fn create(
        &self,
        caller: &Caller,
        project: &str,
        input: &NewWorkItemInput,
    ) -> Result<WorkItemView, BusinessError> {
        let name = project_path(project)?;
        let new = NewItem::parse(input)?;
        let parent = new.parent.map(parent_id).transpose()?;
        let (central, clock, repositories) =
            (&*self.deps.central, &*self.deps.clock, &*self.deps.project);
        let (name, new) = (&name, &new);
        let item = self
            .deps
            .runner()
            .run(|mut tx| async move {
                let result = create_in_tx::<B, C, R, P>(
                    &mut tx,
                    (central, clock, repositories),
                    caller,
                    name,
                    new,
                    parent,
                )
                .await;
                (tx, result)
            })
            .await?;
        let refs = assignee::user_refs::<B, R>(None, central, item.assignee())
            .await
            .map_err(from_op)?;
        Ok(WorkItemView {
            assignee: assignee::lookup(&refs, item.assignee()),
            item,
        })
    }

    /// Closes or reopens a Work Item (closing-rules.md), locks in L3 order: S on every board and
    /// X on every column; close under X on the Work Item; reopen under S on its Sprint and
    /// Release, then X on the Work Item; the clock read after those deciding locks (L9); the
    /// state written, the cards synced, one `modify` `workitem` entry with `closeddt`.
    async fn change_state(
        &self,
        caller: &Caller,
        project: &str,
        id: u32,
        change: StateChange,
    ) -> Result<WorkItemDetail, BusinessError> {
        let name = project_path(project)?;
        let id = work_item_path(id)?;
        let (central, clock, repositories) =
            (&*self.deps.central, &*self.deps.clock, &*self.deps.project);
        let name = &name;
        let (item, permission) = self
            .deps
            .runner()
            .run(|mut tx| async move {
                let result = async {
                    let grant =
                        check_write::<B, R, C>(&mut tx, central, clock, caller, name, Need::Write)
                            .await?;
                    let boards = repositories.cards().lock_boards::<B>(&mut tx, name).await?;
                    let (before, item, now) = match change {
                        StateChange::Close => {
                            let mut item = work_items::get_locked::<B, P::WorkItems>(
                                repositories.work_items(),
                                &mut tx,
                                name,
                                &id,
                                LockMode::Exclusive,
                            )
                            .await?
                            .ok_or_else(work_item_not_found)?;
                            let before = item.clone();
                            let now = close_locked::<B, P, C>(
                                &mut tx,
                                repositories,
                                name,
                                &mut item,
                                clock,
                            )
                            .await?;
                            (before, item, now)
                        }
                        StateChange::Reopen => {
                            let mut assigned =
                                lock_assigned::<B, P>(&mut tx, repositories, name, id, None, None)
                                    .await?;
                            let before = assigned.item.clone();
                            reopen_locked::<B, P>(&mut tx, repositories, name, &mut assigned)
                                .await?;
                            // L9: the instant after the reopen's deciding locks.
                            (before, assigned.item, clock.now())
                        }
                    };
                    write_changes::<B, P>(
                        &mut tx,
                        repositories,
                        caller,
                        (name, &boards),
                        (&before, &item),
                        (&BTreeSet::new(), &BTreeSet::new()),
                        now,
                    )
                    .await?;
                    Ok((item, grant.permission))
                }
                .await;
                (tx, result)
            })
            .await?;
        self.detail(name, item, &permission).await
    }

    /// Closes a Work Item (FR-WI-007, FR-CLS-001, FR-CLS-007).
    pub(crate) async fn close(
        &self,
        caller: &Caller,
        project: &str,
        id: u32,
    ) -> Result<WorkItemDetail, BusinessError> {
        self.change_state(caller, project, id, StateChange::Close)
            .await
    }

    /// Reopens a Work Item (FR-WI-008, FR-CLS-002, FR-CLS-003, FR-CLS-006, FR-CLS-008).
    pub(crate) async fn reopen(
        &self,
        caller: &Caller,
        project: &str,
        id: u32,
    ) -> Result<WorkItemDetail, BusinessError> {
        self.change_state(caller, project, id, StateChange::Reopen)
            .await
    }

    /// Deletes a Work Item (data-integrity-and-concurrency.md, Work Item deletion; FR-WI-020,
    /// FR-WI-021, FR-WI-024, FR-AUD-014).
    pub(crate) async fn delete(
        &self,
        caller: &Caller,
        project: &str,
        id: u32,
    ) -> Result<(), BusinessError> {
        let name = project_path(project)?;
        let id = work_item_path(id)?;
        let (central, clock, repositories) =
            (&*self.deps.central, &*self.deps.clock, &*self.deps.project);
        let name = &name;
        self.deps
            .runner()
            .run(|mut tx| async move {
                let result = delete_in_tx::<B, C, R, P>(
                    &mut tx,
                    (central, clock, repositories),
                    caller,
                    name,
                    id,
                )
                .await;
                (tx, result)
            })
            .await
    }

    /// Adds the link by which the Issue `id` blocks `blocked_id` (FR-WI-009, FR-WI-017,
    /// FR-WI-023, FR-CLS-004; data-integrity-and-concurrency.md, Rule enforcement): S on both
    /// Work Items (ascending id); `WI_BLOCKER_NOT_ISSUE`, `WI_SELF_BLOCK`;
    /// `CLS_LINK_TO_CLOSED_ITEM`; X on `project_settings`, the per-project serialisation point
    /// of link insertion; `WI_BLOCKING_CYCLE` when the Issue is reachable from the blocked Work
    /// Item; the insert (`WI_LINK_EXISTS` from the primary key); `modify` `workitem` for both.
    pub(crate) async fn add_blocking(
        &self,
        caller: &Caller,
        project: &str,
        id: u32,
        blocked_id: u32,
    ) -> Result<(), BusinessError> {
        let name = project_path(project)?;
        let issue = work_item_path(id)?;
        let blocked = work_item_path(blocked_id)?;
        let (central, clock, repositories) =
            (&*self.deps.central, &*self.deps.clock, &*self.deps.project);
        let name = &name;
        self.deps
            .runner()
            .run(|mut tx| async move {
                let result = add_blocking_in_tx::<B, C, R, P>(
                    &mut tx,
                    (central, clock, repositories),
                    caller,
                    name,
                    issue,
                    blocked,
                )
                .await;
                (tx, result)
            })
            .await
    }

    /// Removes the link by which the Issue `id` blocks `blocked_id` (FR-WI-009, FR-WI-017): the
    /// link sets of both ends locked X (L8); `NOT_FOUND` when there is no such link; `modify`
    /// `workitem` for both, with `blocks` and `blocked_by`.
    pub(crate) async fn remove_blocking(
        &self,
        caller: &Caller,
        project: &str,
        id: u32,
        blocked_id: u32,
    ) -> Result<(), BusinessError> {
        let name = project_path(project)?;
        let key = BlockingKey {
            blocker: work_item_path(id)?,
            blocked: work_item_path(blocked_id)?,
        };
        let (central, clock, repositories) =
            (&*self.deps.central, &*self.deps.clock, &*self.deps.project);
        let name = &name;
        self.deps
            .runner()
            .run(|mut tx| async move {
                let result = async {
                    check_write::<B, R, C>(&mut tx, central, clock, caller, name, Need::Write)
                        .await?;
                    // L8: the link sets of both ends, X because the link is deleted (never S
                    // then X, L3), ascending Work Item id.
                    let mut sets = Vec::with_capacity(2);
                    for wiid in BTreeSet::from([key.blocker, key.blocked]) {
                        let links = calls::lock_links_of::<B, P::Blockings>(
                            repositories.blockings(),
                            &mut tx,
                            name,
                            wiid,
                            LockMode::Exclusive,
                        )
                        .await?;
                        sets.push((wiid, links));
                    }
                    let removed = blockings::delete::<B, P::Blockings>(
                        repositories.blockings(),
                        &mut tx,
                        name,
                        &key,
                    )
                    .await?;
                    if !removed {
                        return Err(not_found("The blocking link does not exist.").into());
                    }
                    let mut audit = AuditWriter::for_caller(caller);
                    for (wiid, links) in &sets {
                        audit.project_modify(
                            ProjectAuditEntity::WorkItem,
                            wiid.get(),
                            link_changes(links, *wiid, key, false),
                        );
                    }
                    write_audit::<B, P, C>(&mut tx, repositories, clock, name, audit).await
                }
                .await;
                (tx, result)
            })
            .await
    }

    /// Applies the tag `tag_id` to the Work Item `id` (FR-TAG-005, FR-TAG-006) or removes it:
    /// S on every board and X on every column (L3), X on the Work Item, then S on the tag; the assignment inserted (`TAG_ALREADY_APPLIED`
    /// from the primary key of `work_item_tags`) or deleted (`NOT_FOUND` when absent); the
    /// cards synced on every board (FR-KBN-004…006, FR-KBN-021); `modify` `workitem`
    /// (FR-AUD-014).
    async fn change_tag(
        &self,
        caller: &Caller,
        project: &str,
        id: u32,
        tag_id: u16,
        apply: bool,
    ) -> Result<WorkItemDetail, BusinessError> {
        let name = project_path(project)?;
        let id = work_item_path(id)?;
        let tag = TagId::new(tag_id);
        let (central, clock, repositories) =
            (&*self.deps.central, &*self.deps.clock, &*self.deps.project);
        let name = &name;
        let (item, permission) = self
            .deps
            .runner()
            .run(|mut tx| async move {
                let result = async {
                    let grant =
                        check_write::<B, R, C>(&mut tx, central, clock, caller, name, Need::Write)
                            .await?;
                    let boards = repositories.cards().lock_boards::<B>(&mut tx, name).await?;
                    let item = work_items::get_locked::<B, P::WorkItems>(
                        repositories.work_items(),
                        &mut tx,
                        name,
                        &id,
                        LockMode::Exclusive,
                    )
                    .await?
                    .ok_or_else(work_item_not_found)?;
                    lock_tag::<B, P>(&mut tx, repositories, name, tag).await?;
                    // L8: the Work Item's tag set, X: a removal deletes one of its rows.
                    let before = calls::lock_tag_set::<B, P::WorkItemTags>(
                        repositories.work_item_tags(),
                        &mut tx,
                        name,
                        id,
                        LockMode::Exclusive,
                    )
                    .await?;
                    let assignment = WorkItemTag::new(id, tag);
                    if apply {
                        work_item_tags::create::<B, P::WorkItemTags>(
                            repositories.work_item_tags(),
                            &mut tx,
                            name,
                            &assignment,
                        )
                        .await?;
                    } else {
                        let removed = work_item_tags::delete::<B, P::WorkItemTags>(
                            repositories.work_item_tags(),
                            &mut tx,
                            name,
                            &assignment.key(),
                        )
                        .await?;
                        if !removed {
                            return Err(
                                not_found("The tag is not applied to the Work Item.").into()
                            );
                        }
                    }
                    let mut after = before.clone();
                    if apply {
                        after.insert(tag);
                    } else {
                        after.remove(&tag);
                    }
                    write_changes::<B, P>(
                        &mut tx,
                        repositories,
                        caller,
                        (name, &boards),
                        (&item, &item),
                        (&before, &after),
                        clock.now(),
                    )
                    .await?;
                    Ok((item, grant.permission))
                }
                .await;
                (tx, result)
            })
            .await?;
        self.detail(name, item, &permission).await
    }

    /// Edits a Work Item (FR-WI-022): `WI_KIND_IMMUTABLE` (FR-WI-010); a new parent locked S
    /// with the Work Item (ascending id), `CLS_NEW_PARENT_CLOSED` (FR-CLS-005) and
    /// `WI_PARENT_NOT_ALLOWED` (FR-WI-016); a Sprint or Release change with S on the source and
    /// the target (`SPR_ASSIGNMENT_FROZEN`, `REL_ASSIGNMENT_FROZEN`, `SPR_KIND_NOT_ALLOWED`,
    /// `REL_KIND_NOT_ALLOWED`); `modify` `workitem` when something changed.
    pub(crate) async fn update(
        &self,
        caller: &Caller,
        project: &str,
        id: u32,
        patch: &WorkItemPatch,
    ) -> Result<WorkItemDetail, BusinessError> {
        let name = project_path(project)?;
        let id = work_item_path(id)?;
        let edit = Edit::parse(patch)?;
        let (central, clock, repositories) =
            (&*self.deps.central, &*self.deps.clock, &*self.deps.project);
        let (name, edit) = (&name, &edit);
        let (item, permission) = self
            .deps
            .runner()
            .run(|mut tx| async move {
                let result = update_in_tx::<B, C, R, P>(
                    &mut tx,
                    (central, clock, repositories),
                    caller,
                    name,
                    id,
                    edit,
                )
                .await;
                (tx, result)
            })
            .await?;
        self.detail(name, item, &permission).await
    }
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
/// of its own changed; its cards on `boards` (as `CardMaintenance::lock_boards` returned them)
/// when its state or its tags did (FR-KBN-004…006, FR-KBN-021); and one `modify` `workitem` entry
/// with every change, stamped `now` (L5, FR-AUD-014). Nothing when nothing changed.
pub(crate) async fn write_changes<B, P>(
    tx: &mut B::Tx<'_>,
    repositories: &P,
    caller: &Caller,
    (name, boards): (&ProjectName, &[Board]),
    (before, item): (&WorkItem, &WorkItem),
    (tags_before, tags_after): (&BTreeSet<TagId>, &BTreeSet<TagId>),
    now: UtcDateTimeMs,
) -> Result<(), OpError>
where
    B: IDataBackend,
    P: IProjectRepositories<B>,
{
    let retagged = tags_before != tags_after;
    if item == before && !retagged {
        return Ok(());
    }
    if item != before {
        work_items::update::<B, P::WorkItems>(repositories.work_items(), tx, name, item).await?;
    }
    if retagged || item.closeddt() != before.closeddt() {
        repositories
            .cards()
            .sync_work_item::<B>(tx, name, boards, item)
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
        .write_project::<B, P::AuditLog>(tx, repositories.audit_log(), name)
        .await
}

/// S on the `tags` row of `tag`, applied to or removed from a Work Item already locked (L3);
/// `NOT_FOUND` when there is none.
pub(crate) async fn lock_tag<B, P>(
    tx: &mut B::Tx<'_>,
    repositories: &P,
    name: &ProjectName,
    tag: TagId,
) -> Result<(), OpError>
where
    B: IDataBackend,
    P: IProjectRepositories<B>,
{
    tags::get_locked::<B, P::Tags>(repositories.tags(), tx, name, &tag, LockMode::Shared)
        .await?
        .ok_or_else(|| not_found("The tag does not exist."))?;
    Ok(())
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
        if sprint_closed(assigned.sprint.as_ref()) {
            // A removal or a move out of the closed Sprint names it.
            return Err(sprint_frozen(item.sprint()).into());
        }
        if sprint_closed(assigned.target_sprint.as_ref()) {
            return Err(sprint_frozen(None).into());
        }
        item.set_sprint(sprint).map_err(entity_refusal)?;
    }
    if let Some(release) = edit.release
        && release != item.release()
    {
        if release_released(assigned.release.as_ref()) {
            return Err(release_frozen(item.release()).into());
        }
        if release_released(assigned.target_release.as_ref()) {
            return Err(release_frozen(None).into());
        }
        item.set_release(release).map_err(entity_refusal)?;
    }
    // FR-WI-035: no freeze or state check applies to the assignee.
    if let Some(assignee) = new_assignee {
        item.set_assignee(assignee);
    }
    Ok(())
}

/// Which state change [`WorkItemService::change_state`] makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StateChange {
    /// Close (FR-WI-007).
    Close,
    /// Reopen (FR-WI-008).
    Reopen,
}

/// The parent of a creation, locked S (L3): `REFERENCE_NOT_FOUND` when it does not exist,
/// `CLS_PARENT_CLOSED` when it is closed (FR-CLS-002); its kind gives the `ParentRef` (DM7).
async fn lock_new_parent<B, P>(
    tx: &mut B::Tx<'_>,
    repositories: &P,
    name: &ProjectName,
    parent: WorkItemId,
) -> Result<ParentRef, OpError>
where
    B: IDataBackend,
    P: IProjectRepositories<B>,
{
    let row = work_items::get_locked::<B, P::WorkItems>(
        repositories.work_items(),
        tx,
        name,
        &parent,
        LockMode::Shared,
    )
    .await?
    .ok_or_else(|| reference_not_found("The parent Work Item does not exist."))?;
    if row.closeddt().is_some() {
        return Err(closing::parent_closed(row.id).into());
    }
    Ok(ParentRef {
        id: row.id,
        kind: row.kind(),
    })
}

/// The tags of a creation (FR-WI-039; data-integrity-and-concurrency.md, Rule enforcement): S
/// on each named `tags` row, in the ascending order of `ids` (L3: Work Item rows, then `tags`);
/// a tag id of no tag, beyond the `tags` id range included, refuses the creation with
/// `NOT_FOUND`, requirement FR-WI-039, naming every such id in `missing_tags`, and the runner
/// rolls it back.
async fn lock_tags_to_apply<B, P>(
    tx: &mut B::Tx<'_>,
    repositories: &P,
    name: &ProjectName,
    ids: &[u32],
) -> Result<Vec<TagId>, OpError>
where
    B: IDataBackend,
    P: IProjectRepositories<B>,
{
    let mut applied = Vec::with_capacity(ids.len());
    let mut missing = Vec::new();
    for raw in ids {
        let found = match u16::try_from(*raw) {
            Ok(id) => tags::get_locked::<B, P::Tags>(
                repositories.tags(),
                &mut *tx,
                name,
                &TagId::new(id),
                LockMode::Shared,
            )
            .await?
            .map(|tag| tag.id),
            Err(_) => None,
        };
        match found {
            Some(tag) => applied.push(tag),
            None => missing.push(*raw),
        }
    }
    if missing.is_empty() {
        return Ok(applied);
    }
    let ids = missing
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(", ");
    Err(
        not_found(&format!("No tag of this project has the id {ids}."))
            .with_requirement("FR-WI-039")
            .with_extension(ErrorExtension::MissingTags(missing))
            .into(),
    )
}

/// The transaction of [`WorkItemService::create`].
async fn create_in_tx<B, C, R, P>(
    tx: &mut B::Tx<'_>,
    (central, clock, repositories): (&R, &C, &P),
    caller: &Caller,
    name: &ProjectName,
    new: &NewItem,
    parent: Option<WorkItemId>,
) -> Result<WorkItem, OpError>
where
    B: IDataBackend,
    C: IClock,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    let grant = check_write::<B, R, C>(&mut *tx, central, clock, caller, name, Need::Write).await?;
    // FR-WI-038, FR-WI-030, FR-WI-031: the assignee's eligibility, after the permission check
    // and before any project row.
    let assignee: Option<UserId> = match new.assignee {
        None => None,
        Some(user) => {
            Some(assignee::check_eligible::<B, R>(&mut *tx, central, grant.project.id, user).await?)
        }
    };
    // L3: the boards and columns step (S on the boards, X on the columns), then the Sprint and
    // Release rows, then Work Item rows.
    let boards = repositories
        .cards()
        .lock_boards::<B>(&mut *tx, name)
        .await?;
    if let Some(sprint) = new.sprint {
        let row = sprints::get_locked::<B, P::Sprints>(
            repositories.sprints(),
            &mut *tx,
            name,
            &sprint,
            LockMode::Shared,
        )
        .await?
        .ok_or_else(|| reference_not_found("The Sprint does not exist."))?;
        if sprint_closed(Some(&row)) {
            // A creation leaves no Sprint: `closed_sprint` null.
            return Err(sprint_frozen(None).into());
        }
    }
    if let Some(release) = new.release {
        let row = releases::get_locked::<B, P::Releases>(
            repositories.releases(),
            &mut *tx,
            name,
            &release,
            LockMode::Shared,
        )
        .await?
        .ok_or_else(|| reference_not_found("The Release does not exist."))?;
        if release_released(Some(&row)) {
            return Err(release_frozen(None).into());
        }
    }
    let parent_ref = match parent {
        None => None,
        Some(parent) => Some(lock_new_parent::<B, P>(&mut *tx, repositories, name, parent).await?),
    };
    // FR-WI-039: the tags, after the Work Item rows (L3).
    let applied = lock_tags_to_apply::<B, P>(&mut *tx, repositories, name, &new.tags).await?;
    let entity = NewWorkItem::new(
        new.kind,
        new.title.clone(),
        new.desc.clone(),
        parent_ref,
        new.planstart,
        new.planend,
        new.starteddt,
        new.sprint,
        new.release,
        assignee,
    )
    .map_err(entity_refusal)?;
    let id =
        work_items::create::<B, P::WorkItems>(repositories.work_items(), &mut *tx, name, &entity)
            .await?;
    let item = WorkItem::restore(
        id,
        entity.kind(),
        entity.title().clone(),
        entity.desc().clone(),
        entity.parent(),
        entity.planstart(),
        entity.planend(),
        entity.starteddt(),
        entity.closeddt(),
        entity.sprint(),
        entity.release(),
        entity.assignee(),
    );
    for tag in applied {
        work_item_tags::create::<B, P::WorkItemTags>(
            repositories.work_item_tags(),
            &mut *tx,
            name,
            &WorkItemTag::new(id, tag),
        )
        .await?;
    }
    // The cards of every column whose tag the Work Item has, else `open` (FR-KBN-021).
    repositories
        .cards()
        .sync_work_item::<B>(&mut *tx, name, &boards, &item)
        .await?;
    let mut audit = AuditWriter::for_caller(caller);
    audit.project(AuditAction::Create, ProjectAuditEntity::WorkItem, id.get());
    write_audit::<B, P, C>(&mut *tx, repositories, clock, name, audit).await?;
    Ok(item)
}

/// The transaction of [`WorkItemService::update`].
async fn update_in_tx<B, C, R, P>(
    tx: &mut B::Tx<'_>,
    (central, clock, repositories): (&R, &C, &P),
    caller: &Caller,
    name: &ProjectName,
    id: WorkItemId,
    edit: &Edit,
) -> Result<(WorkItem, EffectivePermission), OpError>
where
    B: IDataBackend,
    C: IClock,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    let grant = check_write::<B, R, C>(&mut *tx, central, clock, caller, name, Need::Write).await?;
    let new_assignee =
        assignee_change::<B, R>(&mut *tx, central, grant.project.id, edit.assignee).await?;
    let mut assigned = lock_assigned::<B, P>(
        &mut *tx,
        repositories,
        name,
        id,
        edit.sprint.flatten(),
        edit.release.flatten(),
    )
    .await?;
    let before = assigned.item.clone();
    edit_locked::<B, P>(
        &mut *tx,
        repositories,
        name,
        &mut assigned,
        edit,
        new_assignee,
    )
    .await?;
    // Neither the state nor the tags change, so no card does.
    write_changes::<B, P>(
        &mut *tx,
        repositories,
        caller,
        (name, &[]),
        (&before, &assigned.item),
        (&BTreeSet::new(), &BTreeSet::new()),
        clock.now(),
    )
    .await?;
    Ok((assigned.item, grant.permission))
}

/// The transaction of [`WorkItemService::delete`], the five steps of
/// data-integrity-and-concurrency.md, Work Item deletion:
///
/// 1. S on every board and column, S on the Sprint and Release, X on the Work Item (L3);
///    `WI_DELETE_FROZEN` when the Sprint is closed or the Release released (FR-WI-024);
/// 2. X on its children (open and closed), its comments and its blocking links in both
///    directions, read for the audit (`list_locked`, R5);
/// 3. the children's parent cleared (the parent foreign key is `ON DELETE RESTRICT`);
/// 4. the Work Item deleted; the foreign keys cascade its comments, links, tag assignments and
///    board cards (no card maintenance needed);
/// 5. `delete` for the Work Item and each comment; `modify` for each child and each Work Item
///    at the other end of a removed link, one entry per Work Item (FR-AUD-014).
#[expect(
    clippy::too_many_lines,
    reason = "the five steps of data-integrity-and-concurrency.md, Work Item deletion, with the \
              L8 reads of the counterparts' link sets"
)]
async fn delete_in_tx<B, C, R, P>(
    tx: &mut B::Tx<'_>,
    (central, clock, repositories): (&R, &C, &P),
    caller: &Caller,
    name: &ProjectName,
    id: WorkItemId,
) -> Result<(), OpError>
where
    B: IDataBackend,
    C: IClock,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    check_write::<B, R, C>(&mut *tx, central, clock, caller, name, Need::Write).await?;
    // L3: the boards and columns step, S on both (the cascade deletes the Work Item's cards).
    calls::lock_boards::<B, P::Boards>(
        repositories.boards(),
        &mut *tx,
        name,
        (LockMode::Shared, LockMode::Shared),
    )
    .await?;
    let assigned = lock_assigned::<B, P>(&mut *tx, repositories, name, id, None, None).await?;
    // FR-WI-024: both read under the S locks of `lock_assigned`, both named.
    let closed_sprint = assigned
        .sprint
        .as_ref()
        .filter(|s| sprint_closed(Some(s)))
        .map(|s| u32::from(s.id.get()));
    let released_release = assigned
        .release
        .as_ref()
        .filter(|r| release_released(Some(r)))
        .map(|r| u32::from(r.id.get()));
    if closed_sprint.is_some() || released_release.is_some() {
        return Err(conflict(
            Code::WiDeleteFrozen,
            "FR-WI-024",
            "The Work Item is in a closed Sprint or a released Release.",
        )
        .with_extension(ErrorExtension::Frozen {
            closed_sprint,
            released_release,
        })
        .into());
    }
    let children = work_items::list_locked::<B, P::WorkItems>(
        repositories.work_items(),
        &mut *tx,
        name,
        &WorkItemFilter {
            parent: Some(id),
            ..WorkItemFilter::default()
        },
        LockMode::Exclusive,
    )
    .await?;
    let item_comments = comments::list_locked::<B, P::Comments>(
        repositories.comments(),
        &mut *tx,
        name,
        &CommentFilter {
            work_item: Some(id),
        },
        LockMode::Exclusive,
    )
    .await?;
    let links = blockings::list_locked::<B, P::Blockings>(
        repositories.blockings(),
        &mut *tx,
        name,
        &BlockingFilter {
            involving: Some(id),
        },
        LockMode::Exclusive,
    )
    .await?;
    if !children.is_empty() {
        calls::clear_parent_of_children::<B, P::WorkItems>(
            repositories.work_items(),
            &mut *tx,
            name,
            id,
        )
        .await?;
    }
    // L8: the link sets of each counterpart (the links to `id` already held X above), read
    // before the deletion removes those links, ascending id.
    let counterparts: BTreeSet<WorkItemId> = links
        .iter()
        .map(|l| {
            if l.blocker() == id {
                l.blocked()
            } else {
                l.blocker()
            }
        })
        .filter(|w| *w != id)
        .collect();
    let mut counterpart_links = BTreeMap::new();
    for other in &counterparts {
        let links = calls::lock_links_of::<B, P::Blockings>(
            repositories.blockings(),
            &mut *tx,
            name,
            *other,
            LockMode::Shared,
        )
        .await?;
        counterpart_links.insert(*other, links);
    }
    work_items::delete::<B, P::WorkItems>(repositories.work_items(), &mut *tx, name, &id).await?;
    // One `modify` entry per affected Work Item (FR-AUD-014): a child's `parent` → `null`, a
    // counterpart's `blocks` or `blocked_by` without `id`.
    let mut modified: BTreeMap<WorkItemId, Vec<planner_domain::entities::AuditChange>> =
        BTreeMap::new();
    for child in children.iter().filter(|c| c.id != id) {
        modified
            .entry(child.id)
            .or_default()
            .extend(changes::parent(Some(id), None));
    }
    for (other, links) in &counterpart_links {
        let (blocked_by, blocks) = link_sets(links, *other);
        let mut blocked_by_after = blocked_by.clone();
        blocked_by_after.remove(&id);
        let mut blocks_after = blocks.clone();
        blocks_after.remove(&id);
        modified.entry(*other).or_default().extend(
            WorkItemChanges::new()
                .blocked_by(&blocked_by, &blocked_by_after)
                .blocks(&blocks, &blocks_after)
                .finish(),
        );
    }
    let mut audit = AuditWriter::for_caller(caller);
    audit.project(AuditAction::Delete, ProjectAuditEntity::WorkItem, id.get());
    for comment in &item_comments {
        audit.project(
            AuditAction::Delete,
            ProjectAuditEntity::Comment,
            comment.id.get(),
        );
    }
    for (other, item_changes) in modified {
        let mut ordered = item_changes;
        ordered.sort_by_key(|c| field_position(c.field()));
        audit.project_modify(ProjectAuditEntity::WorkItem, other.get(), ordered);
    }
    write_audit::<B, P, C>(&mut *tx, repositories, clock, name, audit).await
}

/// The position of a Work Item field in the order of web-api.md Audit entries.
fn field_position(field: &str) -> usize {
    planner_domain::entities::WORK_ITEM_FIELDS
        .iter()
        .position(|f| f.name == field)
        .unwrap_or(usize::MAX)
}

/// The `blocked_by` and `blocks` changes of `wiid`, whose links before the operation are
/// `links`, when the link `key` is added (`added`) or removed.
fn link_changes(
    links: &[Blocking],
    wiid: WorkItemId,
    key: BlockingKey,
    added: bool,
) -> Vec<planner_domain::entities::AuditChange> {
    let (blocked_by, blocks) = link_sets(links, wiid);
    let (mut blocked_by_after, mut blocks_after) = (blocked_by.clone(), blocks.clone());
    if key.blocker == wiid {
        if added {
            blocks_after.insert(key.blocked);
        } else {
            blocks_after.remove(&key.blocked);
        }
    }
    if key.blocked == wiid {
        if added {
            blocked_by_after.insert(key.blocker);
        } else {
            blocked_by_after.remove(&key.blocker);
        }
    }
    WorkItemChanges::new()
        .blocked_by(&blocked_by, &blocked_by_after)
        .blocks(&blocks, &blocks_after)
        .finish()
}

/// The transaction of [`WorkItemService::add_blocking`].
async fn add_blocking_in_tx<B, C, R, P>(
    tx: &mut B::Tx<'_>,
    (central, clock, repositories): (&R, &C, &P),
    caller: &Caller,
    name: &ProjectName,
    issue: WorkItemId,
    blocked: WorkItemId,
) -> Result<(), OpError>
where
    B: IDataBackend,
    C: IClock,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    check_write::<B, R, C>(&mut *tx, central, clock, caller, name, Need::Write).await?;
    let ids: BTreeSet<WorkItemId> = [issue, blocked].into_iter().collect();
    let mut rows = Vec::with_capacity(ids.len());
    for wiid in &ids {
        let row = work_items::get_locked::<B, P::WorkItems>(
            repositories.work_items(),
            &mut *tx,
            name,
            wiid,
            LockMode::Shared,
        )
        .await?
        .ok_or_else(work_item_not_found)?;
        rows.push(row);
    }
    let find = |wiid: WorkItemId| rows.iter().find(|r| r.id == wiid);
    let (Some(issue_row), Some(blocked_row)) = (find(issue), find(blocked)) else {
        return Err(internal("a locked Work Item is missing").into());
    };
    let link =
        Blocking::new((issue_row.id, issue_row.kind()), blocked_row.id).map_err(entity_refusal)?;
    if issue_row.closeddt().is_none() && blocked_row.closeddt().is_some() {
        return Err(conflict(
            Code::ClsLinkToClosedItem,
            "FR-CLS-004",
            "An open Issue cannot block a closed Work Item.",
        )
        .into());
    }
    // L8: the link sets of both ends, S, ascending id, at the `blockings` place of L3 (before
    // `project_settings`); the insert below adds to them.
    let mut sets = Vec::with_capacity(ids.len());
    for wiid in &ids {
        let links = calls::lock_links_of::<B, P::Blockings>(
            repositories.blockings(),
            &mut *tx,
            name,
            *wiid,
            LockMode::Shared,
        )
        .await?;
        sets.push((*wiid, links));
    }
    // FR-WI-023: X on `project_settings` (id 1) serialises the link insertions of the project,
    // so two concurrent inserts (A→B, B→A) cannot both pass the reachability check, which is a
    // locking read: a plain one would read the snapshot opened by the permission check, before
    // the wait for this lock, and miss a link committed meanwhile (L7).
    project_settings::get_locked::<B, P::Settings>(
        repositories.settings(),
        &mut *tx,
        name,
        &(),
        LockMode::Exclusive,
    )
    .await?
    .ok_or_else(|| internal("an active project has no project_settings row"))?;
    let cycle = calls::lock_is_reachable::<B, P::Blockings>(
        repositories.blockings(),
        &mut *tx,
        name,
        (blocked, issue),
        LockMode::Shared,
    )
    .await?;
    if cycle {
        return Err(conflict(
            Code::WiBlockingCycle,
            "FR-WI-023",
            "The link would create a blocking cycle.",
        )
        .into());
    }
    blockings::create::<B, P::Blockings>(repositories.blockings(), &mut *tx, name, &link).await?;
    let key = link.key();
    let mut audit = AuditWriter::for_caller(caller);
    for (wiid, links) in &sets {
        audit.project_modify(
            ProjectAuditEntity::WorkItem,
            wiid.get(),
            link_changes(links, *wiid, key, true),
        );
    }
    write_audit::<B, P, C>(&mut *tx, repositories, clock, name, audit).await
}

impl<B, D, C, R, P> IWorkItemService for WorkItemService<B, D, C, R, P>
where
    B: IDataBackend,
    D: IDataSource<B>,
    C: IClock,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    async fn list_work_items(
        &self,
        caller: &Caller,
        project: &str,
        input: &WorkItemListInput,
    ) -> Result<WorkItemListView, BusinessError> {
        self.list(caller, project, input).await
    }

    async fn get_work_item(
        &self,
        caller: &Caller,
        project: &str,
        id: u32,
    ) -> Result<WorkItemDetail, BusinessError> {
        self.get(caller, project, id).await
    }

    async fn work_item_panel(
        &self,
        caller: &Caller,
        project: &str,
        id: u32,
    ) -> Result<WorkItemPanelView, BusinessError> {
        self.panel(caller, project, id).await
    }

    async fn list_work_item_rows(
        &self,
        caller: &Caller,
        project: &str,
        input: &WorkItemListInput,
    ) -> Result<WorkItemRowsView, BusinessError> {
        self.rows(caller, project, input).await
    }

    async fn work_item_row(
        &self,
        caller: &Caller,
        project: &str,
        id: u32,
    ) -> Result<WorkItemRowView, BusinessError> {
        self.row(caller, project, id).await
    }

    async fn work_item_page(
        &self,
        caller: &Caller,
        project: &str,
        id: u32,
    ) -> Result<WorkItemPageView, BusinessError> {
        self.page(caller, project, id).await
    }

    async fn work_item_activity(
        &self,
        caller: &Caller,
        project: &str,
        id: u32,
        input: &ActivityInput,
    ) -> Result<WorkItemActivityView, BusinessError> {
        self.activity(caller, project, id, input).await
    }

    async fn create_work_item(
        &self,
        caller: &Caller,
        project: &str,
        input: &NewWorkItemInput,
    ) -> Result<WorkItemView, BusinessError> {
        self.create(caller, project, input).await
    }

    async fn update_work_item(
        &self,
        caller: &Caller,
        project: &str,
        id: u32,
        patch: &WorkItemPatch,
    ) -> Result<WorkItemDetail, BusinessError> {
        self.update(caller, project, id, patch).await
    }

    async fn bulk_update_work_items(
        &self,
        caller: &Caller,
        project: &str,
        input: &BulkEditInput,
    ) -> Result<BulkEditResult, BusinessError> {
        bulk_edit::bulk_edit(&self.deps, caller, project, input).await
    }

    async fn delete_work_item(
        &self,
        caller: &Caller,
        project: &str,
        id: u32,
    ) -> Result<(), BusinessError> {
        self.delete(caller, project, id).await
    }

    async fn close_work_item(
        &self,
        caller: &Caller,
        project: &str,
        id: u32,
    ) -> Result<WorkItemDetail, BusinessError> {
        self.close(caller, project, id).await
    }

    async fn reopen_work_item(
        &self,
        caller: &Caller,
        project: &str,
        id: u32,
    ) -> Result<WorkItemDetail, BusinessError> {
        self.reopen(caller, project, id).await
    }

    async fn apply_tag(
        &self,
        caller: &Caller,
        project: &str,
        id: u32,
        tag_id: u16,
    ) -> Result<WorkItemDetail, BusinessError> {
        self.change_tag(caller, project, id, tag_id, true).await
    }

    async fn remove_tag(
        &self,
        caller: &Caller,
        project: &str,
        id: u32,
        tag_id: u16,
    ) -> Result<WorkItemDetail, BusinessError> {
        self.change_tag(caller, project, id, tag_id, false).await
    }

    async fn add_blocking(
        &self,
        caller: &Caller,
        project: &str,
        id: u32,
        blocked_id: u32,
    ) -> Result<(), BusinessError> {
        Self::add_blocking(self, caller, project, id, blocked_id).await
    }

    async fn remove_blocking(
        &self,
        caller: &Caller,
        project: &str,
        id: u32,
        blocked_id: u32,
    ) -> Result<(), BusinessError> {
        Self::remove_blocking(self, caller, project, id, blocked_id).await
    }
}
