//! The `Views` unit: the Gantt view model, the unpaged `FilterOptions` and `TagOptions`, the
//! blocks of the Overview page, and the Work Items of a Sprint or a Release
//! (layered-architecture.md, Business units; project-views.md; business-outputs.md, Gantt view
//! model, Sprints and Releases, Project overview, Planning items).
//!
//! Every operation is a read that decides nothing, so it runs with plain reads after the plain
//! permission check (layered-architecture.md, Transactions); those of the Overview page share one
//! transaction, so that its blocks agree. The Gantt geometry is computed
//! here, in whole UTC calendar days with integer arithmetic only; the presentation layer only
//! scales day offsets to pixels (business-outputs.md, Gantt view model).

use std::cmp::{Ordering, Reverse};
use std::collections::BTreeMap;
use std::sync::Arc;

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{
    ActiveSprint, AppliedFilter, AssigneeOptions, BulkEditOptions, CreationOptions, FilterField,
    FilterInput, FilterMode, FilterOptions, FilterSuggestions, FilterValue, FilterView, GanttAxis,
    GanttFilterInput, GanttHistory, GanttLabel, GanttRelease, GanttRow, GanttSpan, GanttSprint,
    GanttView, KindCount, KindCounts, MyWork, OpenIssues, OverviewSprint, PlanningItem,
    PlanningItems, PlanningTarget, ProjectOverview, ReleaseOption, SprintOption, SprintTime,
    TagOptions, UnassignedWork, UserRef, Velocity, WorkItemState, WorkItemTotals,
};
use planner_business_contracts::error::{BusinessError, FieldCode};
use planner_business_contracts::services::views::IViewService;
use planner_data::backend::IDataBackend;
use planner_data::page::{Order, PageRequest};
use planner_data::query::{Condition, WorkItemQuery};
use planner_data::repositories::{
    AssignedTo, DatedWorkItem, OpenWorkItem, ProjectRoleFilter, ReleaseFilter, SprintFilter,
    TagFilter, WorkItemCount, WorkItemFilter,
};
use planner_data::source::IDataSource;
use planner_domain::entities::{Release, Sprint, Tag, WorkItem};
use planner_domain::enums::{SprintState, WorkItemKind};
use planner_domain::ids::{ProjectId, ReleaseId, SprintId, UserId, WorkItemId};
use planner_domain::time::{UtcDate, UtcDateTimeMs};
use planner_domain::values::ProjectName;
use time::Date;

use crate::internal::assignee;
use crate::internal::calls;
use crate::internal::clock::IClock;
use crate::internal::filter::{self, LabelSearch};
use crate::internal::input::{Fields, invalid_field, project_path, trimmed, work_item_path};
use crate::internal::outputs::{progress, slice_lengths, user_ref};
use crate::internal::permission::{Need, PermissionGrant};
use crate::internal::plumbing::central::project_roles;
use crate::internal::plumbing::project::{releases, sprints, tags, work_items};
use crate::internal::refusal::{self, from_op};
use crate::internal::repositories::{ICentralRepositories, IProjectRepositories};
use crate::internal::rows::{self, RowContext};
use crate::internal::tx_runner::OpError;
use crate::internal::unit::{ProjectDeps, check_read_in};

/// The `Views` unit (LA2 naming: `IViewService` / `ViewService`), over the data source `D`, the
/// clock `C`, the central repositories `R` and the project repositories `P`
/// (layered-architecture.md, Business units).
#[derive(Debug)]
pub struct ViewService<B, D, C, R, P> {
    deps: ProjectDeps<B, D, C, R, P>,
}

impl<B, D, C, R, P> ViewService<B, D, C, R, P> {
    /// The unit over its dependencies, each shared by the container (LA20).
    #[must_use]
    pub const fn new(source: Arc<D>, clock: Arc<C>, central: Arc<R>, project: Arc<P>) -> Self {
        Self {
            deps: ProjectDeps::new(source, clock, central, project),
        }
    }
}

impl<B, D, C, R, P> IViewService for ViewService<B, D, C, R, P>
where
    B: IDataBackend,
    D: IDataSource<B>,
    C: IClock,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    async fn gantt(
        &self,
        caller: &Caller,
        project: &str,
        filter: &GanttFilterInput,
    ) -> Result<GanttView, BusinessError> {
        let mut fields = Fields::new();
        let sprint = fields.number("sprint", filter.sprint.as_deref(), "FR-VIEW-006");
        let release = fields.number("release", filter.release.as_deref(), "FR-VIEW-006");
        fields.finish()?;
        let (sprint, release) = (sprint.map(SprintId::new), release.map(ReleaseId::new));
        let grant = self.deps.check_read(caller, project, Need::Read).await?;
        let name = grant.project.name();
        let repositories = &*self.deps.project;
        // The filters select Work Items only; every Sprint and Release is drawn whatever the
        // filters (FR-VIEW-006, FR-VIEW-017).
        let filter = WorkItemFilter {
            sprint,
            release,
            ..WorkItemFilter::default()
        };
        let items =
            calls::dated_work_items::<B, P::WorkItems>(repositories.work_items(), name, &filter)
                .await
                .map_err(from_op)?;
        let sprints = self.sprints(name).await?;
        let releases = self.releases(name).await?;
        Ok(GanttView {
            sprint,
            release,
            ..gantt_view(items, sprints, releases, self.deps.clock.today())
        })
    }

    async fn filter_options(
        &self,
        caller: &Caller,
        project: &str,
    ) -> Result<FilterOptions, BusinessError> {
        let grant = self.deps.check_read(caller, project, Need::Read).await?;
        let name = grant.project.name();
        let repositories = &*self.deps.project;
        // FR-VIEW-034: every user assigned to a Work Item of the project, whatever their role
        // or state, former members included.
        let assigned =
            calls::list_assignees::<B, P::WorkItems>(repositories.work_items(), None, name)
                .await
                .map_err(from_op)?;
        let mut assignees: Vec<_> =
            assignee::user_refs::<B, R>(None, &*self.deps.central, assigned)
                .await
                .map_err(from_op)?
                .into_values()
                .collect();
        assignee::sort_by_display(&mut assignees);
        Ok(FilterOptions {
            sprints: self
                .sprints(name)
                .await?
                .iter()
                .map(sprint_option)
                .collect(),
            releases: self
                .releases(name)
                .await?
                .iter()
                .map(release_option)
                .collect(),
            assignees,
        })
    }

    async fn bulk_edit_options(
        &self,
        caller: &Caller,
        project: &str,
    ) -> Result<BulkEditOptions, BusinessError> {
        let grant = self.deps.check_read(caller, project, Need::Read).await?;
        let name = grant.project.name();
        Ok(BulkEditOptions {
            sprints: self
                .sprints(name)
                .await?
                .iter()
                .filter(|s| !s.is_closed())
                .map(sprint_option)
                .collect(),
            releases: self
                .releases(name)
                .await?
                .iter()
                .filter(|r| !r.is_released())
                .map(release_option)
                .collect(),
        })
    }

    async fn assignee_options(
        &self,
        caller: &Caller,
        project: &str,
    ) -> Result<AssigneeOptions, BusinessError> {
        let grant = self.deps.check_read(caller, project, Need::Read).await?;
        let members = self.assignable_members(grant.project.id).await?;
        Ok(AssigneeOptions { members })
    }

    async fn creation_options(
        &self,
        caller: &Caller,
        project: &str,
        parent: Option<&str>,
    ) -> Result<CreationOptions, BusinessError> {
        let mut fields = Fields::new();
        let parent = fields.number("parent", parent, "FR-WI-015");
        fields.finish()?;
        let grant = self.deps.check_read(caller, project, Need::Write).await?;
        let name = grant.project.name();
        let (parent, kinds) = match parent {
            None => (None, WorkItemKind::ALL.to_vec()),
            Some(id) => {
                let id = work_item_path(id)?;
                let repository = self.deps.project.work_items();
                let kinds = work_items::get::<B, P::WorkItems>(repository, None, name, &id)
                    .await
                    .map_err(from_op)?
                    .ok_or_else(refusal::work_item_not_found)?
                    .kind()
                    .allowed_child_kinds();
                if kinds.is_empty() {
                    return Err(refusal::parent_not_allowed(None));
                }
                (Some(id), kinds)
            }
        };
        Ok(CreationOptions {
            project: name.clone(),
            parent,
            kinds,
            sprints: self
                .sprints(name)
                .await?
                .iter()
                .map(sprint_option)
                .collect(),
            releases: self
                .releases(name)
                .await?
                .iter()
                .map(release_option)
                .collect(),
            assignees: self.assignable_members(grant.project.id).await?,
        })
    }

    async fn tag_options(
        &self,
        caller: &Caller,
        project: &str,
    ) -> Result<TagOptions, BusinessError> {
        let grant = self.deps.check_read(caller, project, Need::Read).await?;
        let name = grant.project.name();
        let repository = self.deps.project.tags();
        let filter = TagFilter::default();
        let tags = tags::list_all::<B, P::Tags>(repository, None, name, &filter)
            .await
            .map_err(from_op)?;
        Ok(TagOptions { tags })
    }

    async fn search_tags(
        &self,
        caller: &Caller,
        project: &str,
        q: Option<&str>,
    ) -> Result<TagOptions, BusinessError> {
        let mut options = self.tag_options(caller, project).await?;
        let search = LabelSearch::new(q);
        options.tags.retain(|tag| search.finds(&tag.written()));
        Ok(options)
    }

    async fn resolve_filter(
        &self,
        caller: &Caller,
        project: &str,
        view: FilterView,
        input: &FilterInput,
        mode: FilterMode,
    ) -> Result<AppliedFilter, BusinessError> {
        let grant = self.deps.check_read(caller, project, Need::Read).await?;
        let parsed = filter::parse(input, view, mode, caller)?;
        filter::resolve::<B, R, P>(
            None,
            (&*self.deps.central, &*self.deps.project),
            grant.project.name(),
            caller.user(),
            parsed,
        )
        .await
        .map(|resolved| resolved.applied)
        .map_err(from_op)
    }

    async fn filter_suggestions(
        &self,
        caller: &Caller,
        project: &str,
        view: FilterView,
        field: Option<&str>,
        op: Option<&str>,
        q: Option<&str>,
    ) -> Result<FilterSuggestions, BusinessError> {
        let grant = self.deps.check_read(caller, project, Need::Read).await?;
        let fields = filter::fields_of(view);
        let Some(field_name) = field else {
            return Ok(FilterSuggestions {
                fields,
                ..FilterSuggestions::default()
            });
        };
        let Some(field) = FilterField::from_name(field_name).filter(|f| fields.contains(f)) else {
            let requirement = if field_name == FilterField::State.as_str() {
                "FR-VIEW-042"
            } else {
                "FR-VIEW-036"
            };
            return Err(invalid_field("field", FieldCode::UnknownField, requirement));
        };
        let ops = field.operators().to_vec();
        let Some(op_name) = op else {
            return Ok(FilterSuggestions {
                field: Some(field),
                ops,
                ..FilterSuggestions::default()
            });
        };
        let Some(op) = ops.iter().copied().find(|o| o.as_param() == op_name) else {
            return Err(invalid_field(
                "op",
                FieldCode::OperatorNotAllowed,
                "FR-VIEW-036",
            ));
        };
        let mut values: Vec<FilterValue> = field
            .special_values()
            .iter()
            .copied()
            .filter(|s| filter::special_allows(*s, op))
            .map(FilterValue::Special)
            .collect();
        let entities = self
            .filter_entities(grant.project.name(), grant.project.id, field, trimmed(q))
            .await?;
        // The `parent` candidates already match the text, by id or by title.
        let search = if field == FilterField::Parent {
            LabelSearch::default()
        } else {
            LabelSearch::new(q)
        };
        let mut matching = entities
            .into_iter()
            .filter(|value| search.finds(&filter::label(value)));
        values.extend(matching.by_ref().take(SUGGESTIONS));
        let more = matching.next().is_some();
        Ok(FilterSuggestions {
            field: Some(field),
            op: Some(op),
            values,
            single: field.takes_one(op),
            more,
            ..FilterSuggestions::default()
        })
    }

    async fn project_overview(
        &self,
        caller: &Caller,
        project: &str,
    ) -> Result<ProjectOverview, BusinessError> {
        let name = project_path(project)?;
        let (central, clock, repositories) =
            (&*self.deps.central, &*self.deps.clock, &*self.deps.project);
        let name = &name;
        self.deps
            .runner()
            .run(|mut tx| async move {
                let result = overview_in_tx::<B, C, R, P>(
                    &mut tx,
                    (central, clock, repositories),
                    caller,
                    name,
                )
                .await;
                (tx, result)
            })
            .await
    }

    async fn planning_items(
        &self,
        caller: &Caller,
        project: &str,
        target: PlanningTarget,
    ) -> Result<PlanningItems, BusinessError> {
        let grant = self.deps.check_read(caller, project, Need::Read).await?;
        let name = grant.project.name();
        let repositories = &*self.deps.project;
        let to = match target {
            PlanningTarget::Sprint(id) => AssignedTo::Sprint(id),
            PlanningTarget::Release(id) => AssignedTo::Release(id),
        };
        // One statement, so the groups, their counts and the progress agree (FR-SPR-031,
        // FR-SPR-034).
        let rows = calls::list_assigned::<B, P::WorkItems>(repositories.work_items(), name, to)
            .await
            .map_err(from_op)?;
        // A row proves that its Sprint or Release exists (foreign keys).
        if rows.is_empty() {
            let (exists, missing) = match target {
                PlanningTarget::Sprint(id) => (
                    sprints::exists::<B, P::Sprints>(repositories.sprints(), None, name, &id).await,
                    "The Sprint does not exist.",
                ),
                PlanningTarget::Release(id) => (
                    releases::exists::<B, P::Releases>(repositories.releases(), None, name, &id)
                        .await,
                    "The Release does not exist.",
                ),
            };
            if !exists.map_err(from_op)? {
                return Err(refusal::not_found(missing));
            }
        }
        // Collected first: a closure over `&AssignedWorkItem` held across the await makes the
        // future not provably `Send`.
        let assigned: Vec<UserId> = rows.iter().filter_map(|row| row.assignee).collect();
        let users = assignee::user_refs::<B, R>(None, &*self.deps.central, assigned)
            .await
            .map_err(from_op)?;
        let mut items = PlanningItems::default();
        let (mut closed, mut total) = (0, 0);
        for row in rows {
            closed += u32::from(row.closed);
            let group = match PlanningGroup::of(row.closed, row.assignee.is_some()) {
                PlanningGroup::Completed => &mut items.completed,
                PlanningGroup::Ongoing => &mut items.ongoing,
                PlanningGroup::Unstarted => &mut items.unstarted,
            };
            total += 1;
            group.push(PlanningItem {
                id: row.id,
                kind: row.kind,
                title: row.title,
                assignee: assignee::lookup(&users, row.assignee),
            });
        }
        items.open = total - closed;
        items.progress = progress(closed, total);
        Ok(items)
    }
}

/// The group of a Work Item assigned to a Sprint or a Release (FR-SPR-030, FR-REL-027).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PlanningGroup {
    Unstarted,
    Ongoing,
    Completed,
}

impl PlanningGroup {
    /// The group of a Work Item: its state and the presence of an assignee, nothing else
    /// (FR-SPR-030).
    const fn of(closed: bool, assigned: bool) -> Self {
        match (closed, assigned) {
            (true, _) => Self::Completed,
            (false, true) => Self::Ongoing,
            (false, false) => Self::Unstarted,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Project overview
// ---------------------------------------------------------------------------------------------

/// The most Work Items that "My work" shows (FR-VIEW-109).
const MY_WORK: usize = 10;

/// The most Issues that "Open Issues" shows (FR-VIEW-114).
const OPEN_ISSUES: u16 = 5;

/// The most closed Sprints that the average velocity counts (FR-VIEW-120).
const VELOCITY_SPRINTS: usize = 5;

/// The blocks of the Overview page in `tx`, every statement on its one connection and snapshot,
/// so that they agree with each other: the permission check, the Sprints and the counts of the
/// Work Items once, and each block (FR-VIEW-106). The statement count does not depend on the
/// number of rows.
async fn overview_in_tx<B, C, R, P>(
    tx: &mut B::Tx<'_>,
    (central, clock, repositories): (&R, &C, &P),
    caller: &Caller,
    name: &ProjectName,
) -> Result<ProjectOverview, OpError>
where
    B: IDataBackend,
    C: IClock,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    let grant =
        check_read_in::<B, R, C>(&mut *tx, central, clock, caller, name, Need::Read).await?;
    let today = clock.today();
    let sprints = sprints::list_all::<B, P::Sprints>(
        repositories.sprints(),
        Some(&mut *tx),
        name,
        &SprintFilter::default(),
    )
    .await?;
    let context = RowContext::new(&sprints, today);
    let counts =
        calls::work_item_counts::<B, P::WorkItems>(repositories.work_items(), &mut *tx, name)
            .await?;
    let blocked =
        calls::count_open_blocked::<B, P::Blockings>(repositories.blockings(), &mut *tx, name)
            .await?;
    let totals = work_item_totals(&counts, blocked, &sprints);
    let sprint = overview_sprint(&counts, sprints, today);
    let my_work = my_work::<B, R, P>(
        &mut *tx,
        (central, repositories),
        name,
        &grant,
        (&sprint, &counts, &context),
    )
    .await?;
    let issues = open_issues::<B, R, P>(tx, (central, repositories), name).await?;
    Ok(ProjectOverview {
        totals,
        my_work,
        sprint,
        issues,
    })
}

/// The number of Work Items of `counts` that `select` keeps.
fn counted(counts: &[WorkItemCount], select: impl Fn(&WorkItemCount) -> bool) -> u32 {
    counts.iter().filter(|c| select(c)).map(|c| c.count).sum()
}

/// The Work Items of `counts` that `select` keeps, by kind (FR-VIEW-121).
fn by_kind(counts: &[WorkItemCount], select: impl Fn(&WorkItemCount) -> bool) -> KindCounts {
    let of_kinds: Vec<(WorkItemKind, u32)> = WorkItemKind::ALL
        .into_iter()
        .map(|kind| (kind, counted(counts, |c| c.kind == kind && select(c))))
        .filter(|&(_, count)| count > 0)
        .collect();
    let mut out = KindCounts::default();
    let mut start = 0;
    for (&(kind, count), length) in of_kinds.iter().zip(slice_lengths(&of_kinds)) {
        out.kinds.push(KindCount {
            kind,
            count,
            start,
            length,
        });
        out.total += count;
        start += length;
    }
    out
}

/// The cards at the top of the page, over every Work Item of the project: `counts`, of which
/// `blocked` are open and blocked by an open Issue, and its `sprints` (FR-VIEW-116…120).
fn work_item_totals(counts: &[WorkItemCount], blocked: u32, sprints: &[Sprint]) -> WorkItemTotals {
    let open = by_kind(counts, |c| !c.closed);
    let completed = by_kind(counts, |c| c.closed);
    WorkItemTotals {
        ongoing: counted(counts, |c| {
            PlanningGroup::of(c.closed, c.assigned) == PlanningGroup::Ongoing
        }),
        blocked,
        progress: progress(completed.total, open.total + completed.total),
        backlog: by_kind(counts, |c| {
            !c.closed && c.sprint.is_none() && c.kind.may_join_sprint()
        }),
        backlog_kinds: WorkItemKind::ALL
            .into_iter()
            .filter(|kind| kind.may_join_sprint())
            .collect(),
        velocity: velocity(counts, sprints),
        open,
        completed,
    }
}

/// The average velocity: the mean, over the last closed Sprints of `sprints`, of the closed Work
/// Items per day of each, `None` without a closed Sprint (FR-VIEW-120). The last ones are those of
/// the greatest `enddt`, then of the greatest `id`; the days are those from `startdt` to `enddt`,
/// both included. Exact fractions, rounded once: 5 Sprints over the dates that a field accepts and
/// the ids that a project has stay far below `u128`.
fn velocity(counts: &[WorkItemCount], sprints: &[Sprint]) -> Option<Velocity> {
    let mut closed: Vec<&Sprint> = sprints.iter().filter(|s| s.is_closed()).collect();
    closed.sort_unstable_by_key(|s| Reverse((s.enddt(), s.id)));
    closed.truncate(VELOCITY_SPRINTS);
    // The sum of the ratios as `items / days`.
    let (mut items, mut days, mut used) = (0_u128, 1_u128, 0_u32);
    for sprint in closed {
        let (first, last) = (sprint.startdt().get(), sprint.enddt().get());
        let length = u128::from(last.to_julian_day().abs_diff(first.to_julian_day())) + 1;
        let done = counted(counts, |c| c.closed && c.sprint == Some(sprint.id));
        items = items * length + u128::from(done) * days;
        days *= length;
        used += 1;
    }
    let whole = days * u128::from(used);
    // Half up: ⌊10 × items ÷ whole + ½⌋.
    let tenths = (items * 20 + whole).checked_div(whole * 2)?;
    Some(Velocity {
        tenths: u32::try_from(tenths).unwrap_or(u32::MAX),
        sprints: used,
    })
}

/// The "Current Sprint" block of a project whose Sprints are `sprints`: the `active` one, at most
/// one (BR-SPR-001), with its Work Items among `counts`, or else the next `planned` one
/// (FR-VIEW-111, FR-VIEW-113).
fn overview_sprint(
    counts: &[WorkItemCount],
    mut sprints: Vec<Sprint>,
    today: UtcDate,
) -> OverviewSprint {
    let Some(active) = sprints
        .iter()
        .position(|s| s.state() == SprintState::Active)
        .map(|i| sprints.swap_remove(i))
    else {
        return sprints
            .into_iter()
            .filter(|s| s.state() == SprintState::Planned)
            .min_by_key(|s| (s.startdt(), s.id))
            .map_or(OverviewSprint::None, OverviewSprint::Next);
    };
    let size = |group: PlanningGroup| {
        counted(counts, |c| {
            c.sprint == Some(active.id) && PlanningGroup::of(c.closed, c.assigned) == group
        })
    };
    let (unstarted, ongoing, completed) = (
        size(PlanningGroup::Unstarted),
        size(PlanningGroup::Ongoing),
        size(PlanningGroup::Completed),
    );
    OverviewSprint::Active(ActiveSprint {
        time: sprint_time(active.enddt(), today),
        sprint: active,
        progress: progress(completed, unstarted + ongoing + completed),
        unstarted,
        ongoing,
        completed,
    })
}

/// The time left until `enddt` on `today`, both UTC dates (FR-VIEW-112).
fn sprint_time(enddt: UtcDate, today: UtcDate) -> SprintTime {
    let (end, now) = (enddt.get().to_julian_day(), today.get().to_julian_day());
    let days = end.abs_diff(now);
    match end.cmp(&now) {
        Ordering::Greater => SprintTime::Left(days),
        Ordering::Equal => SprintTime::EndsToday,
        Ordering::Less => SprintTime::EndedAgo(days),
    }
}

/// The groups of "My work", in their order (FR-VIEW-108).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum WorkGroup {
    Overdue,
    CurrentSprint,
    Rest,
}

/// The place of `item` in "My work", the lowest first: its group, `planend`, those without one
/// last, then `id` (FR-VIEW-108). `active` is the `active` Sprint.
fn work_order(
    item: &OpenWorkItem,
    active: Option<SprintId>,
    context: &RowContext,
) -> (WorkGroup, bool, Option<UtcDate>, WorkItemId) {
    let group = if context.overdue(true, item.planend) {
        WorkGroup::Overdue
    } else if item.sprint.is_some() && item.sprint == active {
        WorkGroup::CurrentSprint
    } else {
        WorkGroup::Rest
    };
    (group, item.planend.is_none(), item.planend, item.id)
}

/// The "My work" block of the caller of `grant` (FR-VIEW-107…110). Without a Work Item, it is
/// shown only to a user who may be assigned one: the role in the project decides, not the
/// permission, which an administrator holds without a role (FR-WI-030, BR-ACC-003).
async fn my_work<B, R, P>(
    tx: &mut B::Tx<'_>,
    (central, repositories): (&R, &P),
    name: &ProjectName,
    grant: &PermissionGrant,
    (sprint, counts, context): (&OverviewSprint, &[WorkItemCount], &RowContext),
) -> Result<Option<MyWork>, OpError>
where
    B: IDataBackend,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    let active = match sprint {
        OverviewSprint::Active(active) => Some(active),
        OverviewSprint::Next(_) | OverviewSprint::None => None,
    };
    let mut work = calls::open_of_assignee::<B, P::WorkItems>(
        repositories.work_items(),
        &mut *tx,
        name,
        grant.user.id,
    )
    .await?;
    if work.is_empty() {
        let role = grant.role.as_ref().map(|r| r.role);
        if !assignee::may_be_assigned(&grant.user, role) {
            return Ok(None);
        }
        return Ok(Some(MyWork {
            unassigned: unassigned_work(counts, active),
            ..MyWork::default()
        }));
    }
    let (mut total, mut overdue) = (0_u32, 0_u32);
    for item in &work {
        total += 1;
        overdue += u32::from(context.overdue(true, item.planend));
    }
    let active = active.map(|a| a.sprint.id);
    work.sort_unstable_by_key(|item| work_order(item, active, context));
    work.truncate(MY_WORK);
    let ids: Vec<WorkItemId> = work.iter().map(|item| item.id).collect();
    let mut found: BTreeMap<WorkItemId, _> =
        calls::work_items_by_ids::<B, P::WorkItems>(repositories.work_items(), tx, name, &ids)
            .await?
            .into_iter()
            .map(|item| (item.id, item))
            .collect();
    let items = ids
        .iter()
        .map(|id| found.remove(id))
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| {
            refusal::internal("a Work Item is absent from the snapshot that named it")
        })?;
    let rows = rows::read::<B, R, P>(
        tx,
        (central, repositories),
        (&mut BTreeMap::new(), context),
        name,
        items,
    )
    .await?;
    Ok(Some(MyWork {
        rows,
        total,
        overdue,
        unassigned: None,
    }))
}

/// The open Work Items without an assignee that an empty "My work" offers: those of the `active`
/// Sprint when it has any, else those of the project when it has any (FR-VIEW-110).
fn unassigned_work(
    counts: &[WorkItemCount],
    active: Option<&ActiveSprint>,
) -> Option<UnassignedWork> {
    // "Unstarted" is open without an assignee (FR-SPR-030).
    if active.is_some_and(|a| a.unstarted > 0) {
        return Some(UnassignedWork::CurrentSprint);
    }
    counts
        .iter()
        .any(|c| PlanningGroup::of(c.closed, c.assigned) == PlanningGroup::Unstarted)
        .then_some(UnassignedWork::Project)
}

/// The "Open Issues" block (FR-VIEW-114).
async fn open_issues<B, R, P>(
    tx: &mut B::Tx<'_>,
    (central, repositories): (&R, &P),
    name: &ProjectName,
) -> Result<OpenIssues, OpError>
where
    B: IDataBackend,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    let query = WorkItemQuery {
        conditions: vec![
            Condition::Open,
            Condition::KindIn(vec![WorkItemKind::Issue]),
        ],
        search: None,
    };
    let request = PageRequest {
        offset: 0,
        limit: OPEN_ISSUES,
        order: Order::Asc,
    };
    let page = calls::list_view::<B, P::WorkItems>(
        repositories.work_items(),
        Some(&mut *tx),
        name,
        &query,
        &request,
    )
    .await?;
    let assigned: Vec<UserId> = page.items.iter().filter_map(WorkItem::assignee).collect();
    let users = assignee::user_refs::<B, R>(Some(tx), central, assigned).await?;
    Ok(OpenIssues {
        total: page.total,
        items: page
            .items
            .into_iter()
            .map(|item| PlanningItem {
                id: item.id,
                kind: item.kind(),
                assignee: assignee::lookup(&users, item.assignee()),
                title: item.title,
            })
            .collect(),
    })
}

// ---------------------------------------------------------------------------------------------
// Filter suggestions
// ---------------------------------------------------------------------------------------------

/// `sprint` as an option (FR-SPR-024).
fn sprint_option(sprint: &Sprint) -> SprintOption {
    SprintOption {
        id: sprint.id,
        name: sprint.name().clone(),
    }
}

/// `release` as an option (FR-REL-021).
fn release_option(release: &Release) -> ReleaseOption {
    ReleaseOption {
        id: release.id,
        name: release.name().clone(),
    }
}

/// The most entities a suggestion list holds (business-outputs.md Work Item filter).
const SUGGESTIONS: usize = 20;

impl<B, D, C, R, P> ViewService<B, D, C, R, P>
where
    B: IDataBackend,
    D: IDataSource<B>,
    C: IClock,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    /// Every Sprint of the project, with a plain read.
    async fn sprints(&self, name: &ProjectName) -> Result<Vec<Sprint>, BusinessError> {
        sprints::list_all::<B, P::Sprints>(
            self.deps.project.sprints(),
            None,
            name,
            &SprintFilter::default(),
        )
        .await
        .map_err(from_op)
    }

    /// Every Release of the project, with a plain read.
    async fn releases(&self, name: &ProjectName) -> Result<Vec<Release>, BusinessError> {
        releases::list_all::<B, P::Releases>(
            self.deps.project.releases(),
            None,
            name,
            &ReleaseFilter::default(),
        )
        .await
        .map_err(from_op)
    }

    /// The users who may be assigned in `project` (FR-WI-030), by name to display, with plain
    /// reads.
    async fn assignable_members(&self, project: ProjectId) -> Result<Vec<UserRef>, BusinessError> {
        let central = &*self.deps.central;
        let filter = ProjectRoleFilter {
            project: Some(project),
            user: None,
        };
        let roles =
            project_roles::list_all::<B, R::ProjectRoles>(central.project_roles(), None, &filter)
                .await
                .map_err(from_op)?;
        let ids: Vec<UserId> = roles
            .iter()
            .map(planner_domain::entities::ProjectRole::user)
            .collect();
        let named = calls::users_by_ids::<B, R::Users>(central.users(), None, &ids)
            .await
            .map_err(from_op)?;
        let mut members = Vec::new();
        for role in &roles {
            let user = named.get(&role.user()).ok_or_else(|| {
                refusal::internal("a project role names a user without a users row")
            })?;
            if assignee::may_be_assigned(user, Some(role.role)) {
                members.push(user_ref(user));
            }
        }
        assignee::sort_by_display(&mut members);
        Ok(members)
    }

    /// The users of the project's roles, every role, with plain reads (FR-ACC-001).
    async fn role_users(&self, project: ProjectId) -> Result<Vec<UserId>, BusinessError> {
        let central = &*self.deps.central;
        let filter = ProjectRoleFilter {
            project: Some(project),
            user: None,
        };
        let roles =
            project_roles::list_all::<B, R::ProjectRoles>(central.project_roles(), None, &filter)
                .await
                .map_err(from_op)?;
        Ok(roles
            .iter()
            .map(planner_domain::entities::ProjectRole::user)
            .collect())
    }

    /// The entities of the suggestions of `field` (business-outputs.md Work Item filter,
    /// `filter_suggestions`): users, the members and every assignee, by name to display; tags
    /// by written form; Sprints and Releases; kinds in FR-WI-001 order; states; Work Items only
    /// for a text `q`, by `#<id>` or by title.
    async fn filter_entities(
        &self,
        name: &ProjectName,
        project: ProjectId,
        field: FilterField,
        q: Option<&str>,
    ) -> Result<Vec<FilterValue>, BusinessError> {
        let central = &*self.deps.central;
        let repositories = &*self.deps.project;
        Ok(match field {
            FilterField::Assignee => {
                let mut ids = self.role_users(project).await?;
                ids.extend(
                    calls::list_assignees::<B, P::WorkItems>(repositories.work_items(), None, name)
                        .await
                        .map_err(from_op)?,
                );
                let mut users: Vec<UserRef> = assignee::user_refs::<B, R>(None, central, ids)
                    .await
                    .map_err(from_op)?
                    .into_values()
                    .collect();
                assignee::sort_by_display(&mut users);
                users.into_iter().map(FilterValue::User).collect()
            }
            FilterField::Tag => {
                let filter = TagFilter::default();
                let mut tags =
                    tags::list_all::<B, P::Tags>(repositories.tags(), None, name, &filter)
                        .await
                        .map_err(from_op)?;
                tags.sort_by_cached_key(Tag::written);
                tags.into_iter().map(FilterValue::Tag).collect()
            }
            FilterField::Sprint => self
                .sprints(name)
                .await?
                .iter()
                .map(|s| FilterValue::Sprint(sprint_option(s)))
                .collect(),
            FilterField::Release => self
                .releases(name)
                .await?
                .iter()
                .map(|r| FilterValue::Release(release_option(r)))
                .collect(),
            FilterField::Kind => WorkItemKind::ALL
                .into_iter()
                .map(FilterValue::Kind)
                .collect(),
            FilterField::State => vec![
                FilterValue::State(WorkItemState::Open),
                FilterValue::State(WorkItemState::Closed),
            ],
            FilterField::Parent => match q {
                None => Vec::new(),
                Some(text) => self.parent_candidates(name, text).await?,
            },
        })
    }

    /// The Work Items a `parent` suggestion offers for `text`: up to 21 of those that the same
    /// text selects as the free text of the filter (FR-VIEW-041).
    async fn parent_candidates(
        &self,
        name: &ProjectName,
        text: &str,
    ) -> Result<Vec<FilterValue>, BusinessError> {
        let mut query = WorkItemQuery {
            conditions: Vec::new(),
            search: None,
        };
        query.search = Some(filter::search(text, &mut query));
        let request = PageRequest {
            offset: 0,
            limit: u16::try_from(SUGGESTIONS + 1).unwrap_or(u16::MAX),
            order: Order::Asc,
        };
        Ok(calls::list_view::<B, P::WorkItems>(
            self.deps.project.work_items(),
            None,
            name,
            &query,
            &request,
        )
        .await
        .map_err(from_op)?
        .items
        .iter()
        .map(|item| FilterValue::WorkItem(item.id))
        .collect())
    }
}

// ---------------------------------------------------------------------------------------------
// Gantt geometry
// ---------------------------------------------------------------------------------------------

/// A bar between the date of the field that starts it and the date of the field that ends it,
/// before the axis is known.
#[derive(Debug, Clone, Copy)]
struct Bar {
    start: Date,
    end: Date,
}

impl Bar {
    const fn new(start: Date, end: Date) -> Self {
        Self { start, end }
    }

    /// The earlier and the later of the two dates.
    fn bounds(self) -> (Date, Date) {
        if self.start <= self.end {
            (self.start, self.end)
        } else {
            (self.end, self.start)
        }
    }
}

/// The marks of one Gantt row in dates, before the axis is known (business-outputs.md, Gantt
/// view model). Plain dates only: it is computed twice per Work Item (extent, then output)
/// rather than kept in an intermediate collection.
#[derive(Debug, Clone, Copy)]
struct RowDates {
    plan: Option<Bar>,
    plan_marker: Option<Date>,
    /// The history bar and whether the Work Item is open.
    history: Option<(Bar, bool)>,
    close_marker: Option<Date>,
}

impl RowDates {
    /// The marks of `item`, `today` being the current UTC date (FR-VIEW-004, FR-VIEW-005,
    /// FR-VIEW-011…014).
    fn of(item: &DatedWorkItem, today: Date) -> Self {
        let (plan, plan_marker) = match (item.planstart, item.planend) {
            (Some(start), Some(end)) => (Some(Bar::new(start.get(), end.get())), None),
            (Some(one), None) | (None, Some(one)) => (None, Some(one.get())),
            (None, None) => (None, None),
        };
        let closed = item.closeddt.map(date_of);
        let (history, close_marker) = match (item.starteddt.map(date_of), closed) {
            (Some(started), Some(closed)) => (Some((Bar::new(started, closed), false)), None),
            (Some(started), None) => (Some((Bar::new(started, today), true)), None),
            (None, Some(closed)) => (None, Some(closed)),
            (None, None) => (None, None),
        };
        Self {
            plan,
            plan_marker,
            history,
            close_marker,
        }
    }

    /// True when the row draws at least one bar or marker (FR-VIEW-015).
    const fn is_drawn(&self) -> bool {
        self.plan.is_some()
            || self.plan_marker.is_some()
            || self.history.is_some()
            || self.close_marker.is_some()
    }

    /// Every date the row draws.
    fn dates(self) -> impl Iterator<Item = Date> {
        let bar = |b: Bar| [b.start, b.end];
        self.plan
            .map(bar)
            .into_iter()
            .flatten()
            .chain(self.history.map(|(b, _)| bar(b)).into_iter().flatten())
            .chain(self.plan_marker)
            .chain(self.close_marker)
    }
}

/// The UTC date of a date-time (business-outputs.md: a date-time contributes its UTC date).
const fn date_of(value: UtcDateTimeMs) -> Date {
    value.get().date()
}

/// The earliest and the latest drawn date (FR-VIEW-016).
#[derive(Debug, Default)]
struct Extent(Option<(Date, Date)>);

impl Extent {
    fn include(&mut self, date: Date) {
        self.0 = Some(match self.0 {
            None => (date, date),
            Some((first, last)) => (first.min(date), last.max(date)),
        });
    }
}

/// The months since the start of year 0 up to the month of `date`, a count that grows by one
/// from each month to the next.
fn month_number(date: Date) -> i32 {
    date.year() * 12 + i32::from(u8::from(date.month()))
}

/// The axis over `first ..= last`: its start, its length in days and the first day of every
/// month within it (FR-VIEW-016). The labels are allocated once, at their exact count.
fn axis(first: Date, last: Date) -> GanttAxis {
    let start = first.to_julian_day();
    let end = last.to_julian_day();
    // The first month that starts on or after `first`, through the month of `last`.
    let first_month = month_number(first) + i32::from(first.day() != 1);
    let count = usize::try_from(month_number(last) - first_month + 1).unwrap_or(0);
    // The first day of the month that starts on or after `first`.
    let mut month = if first.day() == 1 {
        start
    } else {
        start - i32::from(first.day() - 1) + i32::from(first.month().length(first.year()))
    };
    let mut month_labels = Vec::with_capacity(count);
    while month <= end {
        let Ok(date) = Date::from_julian_day(month) else {
            break;
        };
        month_labels.push(GanttLabel {
            day: month.abs_diff(start),
            date: UtcDate::new(date),
        });
        month += i32::from(date.month().length(date.year()));
    }
    debug_assert_eq!(month_labels.len(), count, "one label per month start");
    GanttAxis {
        start: UtcDate::new(first),
        days: end.abs_diff(start) + 1,
        month_labels,
    }
}

/// The dates a Release draws: `plandt`, then `releaseddt` (FR-VIEW-008, FR-VIEW-009).
fn release_dates(release: &Release) -> impl Iterator<Item = Date> {
    release
        .plandt()
        .into_iter()
        .chain(release.releaseddt())
        .map(UtcDate::get)
}

/// The Gantt view model of the Work Items selected by the filters, every Sprint and every
/// Release, `today` being the current UTC date from the business clock (business-outputs.md,
/// Gantt view model; FR-VIEW-003…018). Every position is a whole number of days from the axis
/// start, computed with integer arithmetic on Julian day numbers; no floating point.
///
/// The inputs are taken by value so that each label (`title`, `name`) moves into the output
/// instead of being copied. A first pass over the inputs finds the axis and counts the drawn
/// rows and Releases without allocating; each output collection (rows, Sprint bands, Release
/// markers, month labels) is then allocated once, at its exact length: at most four
/// allocations whatever the number of Work Items.
#[must_use]
pub fn gantt_view(
    items: Vec<DatedWorkItem>,
    sprints: Vec<Sprint>,
    releases: Vec<Release>,
    today: UtcDate,
) -> GanttView {
    let today = today.get();
    let mut extent = Extent::default();
    let mut drawn_rows = 0_usize;
    for item in &items {
        let dates = RowDates::of(item, today);
        if dates.is_drawn() {
            drawn_rows += 1;
            dates.dates().for_each(|date| extent.include(date));
        }
    }
    for sprint in &sprints {
        extent.include(sprint.startdt().get());
        extent.include(sprint.enddt().get());
    }
    let mut drawn_releases = 0_usize;
    for release in &releases {
        let mut dates = release_dates(release).peekable();
        if dates.peek().is_some() {
            drawn_releases += 1;
            dates.for_each(|date| extent.include(date));
        }
    }
    // Nothing drawn: no row, no Sprint and no Release (FR-VIEW-018).
    let Extent(Some((first, last))) = extent else {
        return GanttView {
            sprint: None,
            release: None,
            axis: None,
            rows: Vec::new(),
            sprints: Vec::new(),
            releases: Vec::new(),
        };
    };

    let origin = first.to_julian_day();
    let offset = |date: Date| date.to_julian_day().abs_diff(origin);
    let span = |bar: Bar| {
        let (from, to) = bar.bounds();
        GanttSpan {
            from: offset(from),
            to: offset(to),
            inverted: bar.start > bar.end,
        }
    };

    let mut rows = Vec::with_capacity(drawn_rows);
    for item in items {
        let dates = RowDates::of(&item, today);
        if dates.is_drawn() {
            rows.push(GanttRow {
                wiid: item.id,
                plan: dates.plan.map(span),
                plan_marker: dates.plan_marker.map(offset),
                history: dates.history.map(|(bar, open)| GanttHistory {
                    span: span(bar),
                    open,
                }),
                close_marker: dates.close_marker.map(offset),
                title: item.title,
            });
        }
    }
    // By ascending id (business-outputs.md); in place, the ids being unique.
    rows.sort_unstable_by_key(|row| row.wiid);

    let mut bands = Vec::with_capacity(sprints.len());
    for sprint in sprints {
        bands.push(GanttSprint {
            id: sprint.id,
            span: span(Bar::new(sprint.startdt().get(), sprint.enddt().get())),
            name: sprint.into_name(),
        });
    }

    let mut markers = Vec::with_capacity(drawn_releases);
    for release in releases {
        if release.plandt().is_some() || release.releaseddt().is_some() {
            markers.push(GanttRelease {
                id: release.id,
                planned: release.plandt().map(|d| offset(d.get())),
                released: release.releaseddt().map(|d| offset(d.get())),
                name: release.into_name(),
            });
        }
    }

    GanttView {
        sprint: None,
        release: None,
        axis: Some(axis(first, last)),
        rows,
        sprints: bands,
        releases: markers,
    }
}
