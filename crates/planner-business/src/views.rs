//! The `Views` unit: the Gantt view model, the unpaged `FilterOptions` and `TagOptions`, the
//! Work Item tree of the Overview page, and the Work Items of a Sprint or a Release
//! (layered-architecture.md, Business units; project-views.md; business-outputs.md, Gantt view
//! model, Sprints and Releases, Work Item tree, Planning items).
//!
//! Every operation is a read that decides nothing, so it runs with plain reads after the plain
//! permission check (layered-architecture.md, Transactions). The Gantt geometry is computed
//! here, in whole UTC calendar days with integer arithmetic only; the presentation layer only
//! scales day offsets to pixels (business-outputs.md, Gantt view model).

use std::sync::Arc;

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{
    AppliedFilter, AssigneeOptions, BulkEditOptions, CreationOptions, FilterField, FilterInput,
    FilterMode, FilterOptions, FilterSuggestions, FilterValue, FilterView, GanttAxis,
    GanttFilterInput, GanttHistory, GanttLabel, GanttRelease, GanttRow, GanttSpan, GanttSprint,
    GanttView, PlanningItem, PlanningItems, PlanningTarget, ReleaseOption, SprintOption,
    TagOptions, UserRef, WorkItemState, WorkItemTree, WorkItemTreeNode,
};
use planner_business_contracts::error::{BusinessError, Code, FieldCode};
use planner_business_contracts::services::views::IViewService;
use planner_data::backend::IDataBackend;
use planner_data::page::{Order, PageRequest};
use planner_data::query::{Search, WorkItemQuery};
use planner_data::repositories::{
    AssignedTo, OutlineScope, ProjectRoleFilter, ReleaseFilter, SprintFilter, TagFilter,
    WorkItemFilter, WorkItemOutline,
};
use planner_data::source::IDataSource;
use planner_domain::entities::{Release, Sprint, Tag, WorkItem};
use planner_domain::enums::WorkItemKind;
use planner_domain::ids::{ProjectId, ReleaseId, SprintId, UserId, WorkItemId};
use planner_domain::time::{UtcDate, UtcDateTimeMs};
use planner_domain::values::ProjectName;
use time::Date;

use crate::internal::assignee;
use crate::internal::assignment::{release_released, sprint_closed};
use crate::internal::calls;
use crate::internal::clock::IClock;
use crate::internal::filter::{self, LabelSearch};
use crate::internal::input::{Fields, invalid_field, work_item_path};
use crate::internal::outputs::{progress, user_ref};
use crate::internal::permission::Need;
use crate::internal::plumbing::central::{project_roles, users};
use crate::internal::plumbing::project::{releases, sprints, tags, work_items};
use crate::internal::refusal::{self, from_op};
use crate::internal::repositories::{ICentralRepositories, IProjectRepositories};
use crate::internal::unit::ProjectDeps;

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
            work_items::list_all::<B, P::WorkItems>(repositories.work_items(), None, name, &filter)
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
                .filter(|s| !sprint_closed(Some(s)))
                .map(sprint_option)
                .collect(),
            releases: self
                .releases(name)
                .await?
                .iter()
                .filter(|r| !release_released(Some(r)))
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
                    return Err(refusal::conflict(
                        Code::WiParentNotAllowed,
                        "FR-WI-016",
                        "A Work Item of this kind admits no child.",
                    ));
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
        let filter = TagFilter {};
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
            .filter_entities(
                grant.project.name(),
                grant.project.id,
                field,
                filter::search_text(q),
            )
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
            values,
            single: field.takes_one(op),
            more,
            ..FilterSuggestions::default()
        })
    }

    async fn work_item_tree(
        &self,
        caller: &Caller,
        project: &str,
    ) -> Result<WorkItemTree, BusinessError> {
        let grant = self.deps.check_read(caller, project, Need::Read).await?;
        let rows = calls::work_item_outline::<B, P::WorkItems>(
            self.deps.project.work_items(),
            grant.project.name(),
            TREE,
        )
        .await
        .map_err(from_op)?;
        work_item_tree(&rows).map_err(refusal::internal)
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
            // FR-SPR-030: the state and the presence of an assignee, nothing else.
            let group = match (row.closed, row.assignee) {
                (true, _) => &mut items.completed,
                (false, Some(_)) => &mut items.ongoing,
                (false, None) => &mut items.unstarted,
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
            &SprintFilter {},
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
            &ReleaseFilter {},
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
        let mut members = Vec::new();
        for role in &roles {
            let user = users::get::<B, R::Users>(central.users(), None, &role.user())
                .await
                .map_err(from_op)?
                .ok_or_else(|| {
                    refusal::internal("a project role names a user without a users row")
                })?;
            if assignee::may_be_assigned(&user, Some(role.role)) {
                members.push(user_ref(&user));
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
                let filter = TagFilter {};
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

    /// The Work Items a `parent` suggestion offers for `text`: the Work Item `#<id>` when it
    /// exists, otherwise up to 21 Work Items whose title contains `text`, as the free text
    /// matches (FR-VIEW-041).
    async fn parent_candidates(
        &self,
        name: &ProjectName,
        text: &str,
    ) -> Result<Vec<FilterValue>, BusinessError> {
        let repositories = &*self.deps.project;
        if let Some(digits) = text.strip_prefix('#') {
            let id = digits
                .parse::<u32>()
                .ok()
                .and_then(|n| WorkItemId::new(n).ok());
            return Ok(match id {
                Some(id)
                    if work_items::exists::<B, P::WorkItems>(
                        repositories.work_items(),
                        None,
                        name,
                        &id,
                    )
                    .await
                    .map_err(from_op)? =>
                {
                    vec![FilterValue::WorkItem(id)]
                }
                _ => Vec::new(),
            });
        }
        let query = WorkItemQuery {
            conditions: Vec::new(),
            search: Some(Search::Title(text.to_owned())),
        };
        let request = PageRequest {
            offset: 0,
            limit: u16::try_from(SUGGESTIONS + 1).unwrap_or(u16::MAX),
            order: Order::Asc,
        };
        Ok(calls::list_view::<B, P::WorkItems>(
            repositories.work_items(),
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
    fn of(item: &WorkItem, today: Date) -> Self {
        let (plan, plan_marker) = match (item.planstart, item.planend) {
            (Some(start), Some(end)) => (Some(Bar::new(start.get(), end.get())), None),
            (Some(one), None) | (None, Some(one)) => (None, Some(one.get())),
            (None, None) => (None, None),
        };
        let closed = item.closeddt().map(date_of);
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
    items: Vec<WorkItem>,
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

// ---------------------------------------------------------------------------------------------
// Work Item tree
// ---------------------------------------------------------------------------------------------

/// What the tree reads: no Issue, which is never in it, and no title of a closed Work Item, which
/// is never shown (FR-VIEW-021).
const TREE: OutlineScope<'static> = OutlineScope {
    without: &[WorkItemKind::Issue],
    closed_titles: false,
};

/// The longest parent chain BR-WI-014 allows: Task → User Story → Feature → Epic.
const MAX_LINKS: u8 = {
    let mut longest = 0;
    let mut i = 0;
    while i < WorkItemKind::ALL.len() {
        let links = WorkItemKind::ALL[i].longest_parent_chain();
        if links > longest {
            longest = links;
        }
        i += 1;
    }
    longest
};

/// The Work Item tree of the outline `rows`, every Work Item of [`TREE`], open and closed, in
/// ascending `id` (business-outputs.md, Work Item tree; FR-VIEW-021…025, BR-VIEW-001,
/// BR-VIEW-002).
///
/// Parents are found by binary search in the rows; each Task adds itself to the counts of its
/// at most 3 ancestors, closed ones included; children are kept in ascending `id` in one flat
/// adjacency array; each list is emitted in pre-order with an explicit stack. Linear in the rows
/// but for the binary searches.
///
/// # Errors
///
/// The defect found, when the rows break a guarantee of the outline read: ids not strictly
/// ascending, a parent absent from the rows, a root kind with a parent, an open child of a
/// closed parent (BR-VIEW-001), a parent chain longer than 3 links, or an open row without a
/// title.
fn work_item_tree(rows: &[WorkItemOutline]) -> Result<WorkItemTree, &'static str> {
    let outline = Outline::new(rows)?;
    // FR-VIEW-022: the Epics, then the other kinds that never have a parent (BR-WI-016).
    let roots = outline.preorder(
        outline
            .top(|k| k == WorkItemKind::Epic)
            .chain(outline.top(|k| k != WorkItemKind::Epic && !k.may_have_parent())),
    )?;
    let no_parent = outline.preorder(outline.top(WorkItemKind::may_have_parent))?;
    Ok(WorkItemTree { roots, no_parent })
}

/// The outline rows with, for each row by index, its parent's index, its Task counts and its
/// open children.
struct Outline<'a> {
    rows: &'a [WorkItemOutline],
    parents: Vec<Option<usize>>,
    /// The closed and all descendant Tasks.
    tasks: Vec<(u32, u32)>,
    /// `starts[i]..starts[i + 1]` is the range of row `i`'s open children in `children`.
    starts: Vec<usize>,
    children: Vec<usize>,
}

impl<'a> Outline<'a> {
    fn new(rows: &'a [WorkItemOutline]) -> Result<Self, &'static str> {
        if !rows.is_sorted_by(|a, b| a.id < b.id) {
            return Err("work item outline not in strictly ascending id");
        }
        let parents = rows
            .iter()
            .map(|row| {
                row.parent
                    .map(|parent| {
                        rows.binary_search_by_key(&parent, |r| r.id)
                            .map_err(|_| "work item outline parent absent")
                    })
                    .transpose()
            })
            .collect::<Result<Vec<Option<usize>>, _>>()?;
        let tasks = task_counts(rows, &parents)?;
        let (starts, children) = open_children(rows, &parents)?;
        Ok(Self {
            rows,
            parents,
            tasks,
            starts,
            children,
        })
    }

    /// The indices of the open parentless rows whose kind `kinds` selects, in ascending id.
    fn top(&self, kinds: fn(WorkItemKind) -> bool) -> impl Iterator<Item = usize> + '_ {
        self.rows
            .iter()
            .zip(&self.parents)
            .enumerate()
            .filter(move |(_, (row, parent))| !row.closed && parent.is_none() && kinds(row.kind))
            .map(|(i, _)| i)
    }

    /// The nodes of the rows `top`, each followed by its subtree in pre-order (FR-VIEW-023).
    fn preorder(
        &self,
        top: impl Iterator<Item = usize>,
    ) -> Result<Vec<WorkItemTreeNode>, &'static str> {
        let mut nodes = Vec::new();
        let mut stack: Vec<(usize, u8)> = Vec::new();
        for first in top {
            stack.push((first, 0));
            while let Some((i, depth)) = stack.pop() {
                let row = &self.rows[i];
                let (closed, total) = self.tasks[i];
                nodes.push(WorkItemTreeNode {
                    id: row.id,
                    kind: row.kind,
                    title: row
                        .title
                        .clone()
                        .ok_or("work item outline open row without a title")?,
                    depth,
                    progress: progress(closed, total),
                });
                // Reversed, so that the lowest id is popped first.
                for &child in self.children[self.starts[i]..self.starts[i + 1]]
                    .iter()
                    .rev()
                {
                    stack.push((child, depth.saturating_add(1)));
                }
            }
        }
        Ok(nodes)
    }
}

/// The closed and all Tasks under every row: each Task, open or closed, counts for each of its ancestors
/// (FR-VIEW-025, BR-VIEW-002).
fn task_counts(
    rows: &[WorkItemOutline],
    parents: &[Option<usize>],
) -> Result<Vec<(u32, u32)>, &'static str> {
    let mut counts = vec![(0_u32, 0_u32); rows.len()];
    for (row, parent) in rows.iter().zip(parents) {
        if row.kind != WorkItemKind::Task {
            continue;
        }
        let mut at = *parent;
        let mut links = 0_u8;
        while let Some(ancestor) = at {
            links += 1;
            if links > MAX_LINKS {
                return Err("work item outline parent chain longer than 3 links");
            }
            let (closed, total) = &mut counts[ancestor];
            *total = total.saturating_add(1);
            *closed = closed.saturating_add(u32::from(row.closed));
            at = parents[ancestor];
        }
    }
    Ok(counts)
}

/// The open children of every row, in ascending id (FR-VIEW-023), as a flat adjacency array:
/// `(starts, children)`, row `i`'s children being `children[starts[i]..starts[i + 1]]`.
fn open_children(
    rows: &[WorkItemOutline],
    parents: &[Option<usize>],
) -> Result<(Vec<usize>, Vec<usize>), &'static str> {
    let mut starts = vec![0_usize; rows.len() + 1];
    for (row, parent) in rows.iter().zip(parents) {
        let Some(parent) = *parent else { continue };
        if !row.kind.may_have_parent() {
            return Err("work item outline root kind with a parent");
        }
        if row.closed {
            continue;
        }
        if rows[parent].closed {
            return Err("work item outline open child of a closed parent");
        }
        starts[parent + 1] += 1;
    }
    for i in 1..starts.len() {
        starts[i] += starts[i - 1];
    }
    let mut filled = starts.clone();
    let mut children = vec![0_usize; starts[rows.len()]];
    for (i, (row, parent)) in rows.iter().zip(parents).enumerate() {
        if let (Some(parent), false) = (*parent, row.closed) {
            children[filled[parent]] = i;
            filled[parent] += 1;
        }
    }
    Ok((starts, children))
}

#[cfg(test)]
mod tests {
    //! The defect paths of the Work Item tree build: rows that break a guarantee of the outline
    //! read, which the fakes and the database cannot produce.

    use planner_data::repositories::WorkItemOutline;
    use planner_domain::enums::WorkItemKind;
    use planner_domain::ids::WorkItemId;
    use planner_domain::values::Title;

    use super::work_item_tree;

    fn row(id: u32, kind: WorkItemKind, parent: Option<u32>, closed: bool) -> WorkItemOutline {
        WorkItemOutline {
            id: WorkItemId::new(id).expect("id"),
            kind,
            parent: parent.map(|p| WorkItemId::new(p).expect("id")),
            closed,
            title: (!closed).then(|| Title::new("t").expect("title")),
        }
    }

    #[test]
    fn rows_breaking_the_outline_guarantees_are_defects() {
        use WorkItemKind::{Defect, Epic, Feature, Task, UserStory};
        let cases: [(&str, Vec<WorkItemOutline>); 6] = [
            (
                "not in strictly ascending id",
                vec![row(2, Epic, None, false), row(1, Epic, None, false)],
            ),
            ("parent absent", vec![row(2, Feature, Some(1), false)]),
            (
                "root kind with a parent",
                vec![row(1, Epic, None, false), row(2, Defect, Some(1), false)],
            ),
            (
                "open child of a closed parent",
                vec![row(1, Epic, None, true), row(2, Feature, Some(1), false)],
            ),
            (
                "parent chain longer than 3 links",
                vec![
                    row(1, Feature, Some(4), false),
                    row(2, UserStory, Some(1), false),
                    row(3, Task, Some(2), false),
                    row(4, Feature, Some(1), false),
                ],
            ),
            (
                "open row without a title",
                vec![WorkItemOutline {
                    title: None,
                    ..row(1, Epic, None, false)
                }],
            ),
        ];
        for (what, rows) in cases {
            let error = work_item_tree(&rows).expect_err(what);
            assert!(error.ends_with(what), "{what}: {error}");
        }
    }

    #[test]
    fn empty_outline_is_an_empty_tree() {
        let tree = work_item_tree(&[]).expect("tree");
        assert_eq!((tree.roots.len(), tree.no_parent.len()), (0, 0));
    }
}
