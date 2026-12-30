//! The `Sprints` unit (layered-architecture.md, Business units; sprints.md).

use std::sync::Arc;

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{
    BulkAssignmentInput, BulkEditResult, FilterInput, NewSprintInput, PlanningListInput,
    SprintListView, SprintPatch, SprintView,
};
use planner_business_contracts::error::{BusinessError, Code, ErrorExtension, FieldCode};
use planner_business_contracts::services::sprints::ISprintService;
use planner_data::backend::IDataBackend;
use planner_data::page::LockMode;
use planner_data::repositories::{AssignedTo, SprintFilter};
use planner_data::source::IDataSource;
use planner_domain::entities::{NewSprint, Sprint};
use planner_domain::enums::{AuditAction, ProjectAuditEntity, SprintState};
use planner_domain::ids::SprintId;
use planner_domain::time::UtcDate;
use planner_domain::values::{LongText, Name200, ProjectName};

use crate::internal::audit_writer::AuditWriter;
use crate::internal::bulk_edit::{self, Direction, Target};
use crate::internal::calls;
use crate::internal::changes;
use crate::internal::clock::IClock;
use crate::internal::filter::PlanningFilter;
use crate::internal::input::{Fields, PageAsked, page_request, project_path};
use crate::internal::permission::Need;
use crate::internal::plumbing::project::sprints;
use crate::internal::refusal::{conflict, entity_refusal, from_op, has_items, internal, not_found};
use crate::internal::repositories::{ICentralRepositories, IProjectRepositories};
use crate::internal::tx_runner::OpError;
use crate::internal::unit::{ProjectDeps, check_read_in, check_write, result_page, write_audit};

/// The `Sprints` unit (LA2 naming: `ISprintService` / `SprintService`), over the data source
/// `D`, the clock `C`, the central repositories `R` and the project repositories `P`
/// (layered-architecture.md, Business units).
#[derive(Debug)]
pub struct SprintService<B, D, C, R, P> {
    deps: ProjectDeps<B, D, C, R, P>,
}

impl<B, D, C, R, P> SprintService<B, D, C, R, P> {
    /// The unit over its dependencies, each shared by the container (LA20).
    #[must_use]
    pub const fn new(source: Arc<D>, clock: Arc<C>, central: Arc<R>, project: Arc<P>) -> Self {
        Self {
            deps: ProjectDeps::new(source, clock, central, project),
        }
    }
}

/// `NOT_FOUND` for a Sprint id that names no Sprint.
fn sprint_not_found() -> BusinessError {
    not_found("The Sprint does not exist.")
}

/// The Sprint view of `sprint` with its flags for a caller who may write or not
/// (business-outputs.md, Rights and state flags; LA29).
fn view(sprint: Sprint, can_write: bool) -> SprintView {
    SprintView {
        can_edit: can_write && sprint.can_edit(),
        can_activate: can_write && sprint.can_activate(),
        can_close: can_write && sprint.can_close(),
        can_delete: can_write && sprint.can_delete(),
        sprint,
    }
}

/// A date member of a Sprint `PATCH`, required when given (FR-SPR-003, FR-SPR-024).
fn patch_date(
    fields: &mut Fields,
    field: &'static str,
    value: Option<&Option<String>>,
) -> Option<UtcDate> {
    let value = fields.not_cleared(field, value)?;
    if value.trim().is_empty() {
        fields.refuse(field, FieldCode::Required, "FR-PLT-006");
        return None;
    }
    fields.date(field, Some(value), "FR-SPR-024")
}

/// A validated `PATCH` (FR-SPR-022, FR-SPR-024).
#[derive(Debug)]
#[allow(
    clippy::option_option,
    reason = "PATCH: omitted is unchanged, null clears (web-api.md Representation)"
)]
struct SprintEdit {
    name: Option<Name200>,
    goal: Option<Option<LongText>>,
    startdt: Option<UtcDate>,
    enddt: Option<UtcDate>,
}

impl SprintEdit {
    /// Parses `patch`.
    fn parse(patch: &SprintPatch) -> Result<Self, BusinessError> {
        let mut fields = Fields::new();
        let name = fields
            .not_cleared("name", patch.name.as_ref())
            .and_then(|n| fields.check("name", Name200::new(n), "FR-SPR-024"));
        let goal = fields.patch("goal", patch.goal.as_ref(), LongText::new, "FR-SPR-024");
        let startdt = patch_date(&mut fields, "startdt", patch.startdt.as_ref());
        let enddt = patch_date(&mut fields, "enddt", patch.enddt.as_ref());
        fields.finish()?;
        Ok(Self {
            name,
            goal,
            startdt,
            enddt,
        })
    }

    /// Applies the edit through the domain methods: `SPR_FROZEN` for a closed Sprint
    /// (FR-SPR-022), `END_BEFORE_START` on `enddt` (FR-SPR-017). An empty edit changes
    /// nothing.
    fn apply(&self, sprint: &mut Sprint) -> Result<(), BusinessError> {
        if let Some(name) = &self.name {
            sprint.rename(name.clone()).map_err(entity_refusal)?;
        }
        if let Some(goal) = &self.goal {
            sprint.set_goal(goal.clone()).map_err(entity_refusal)?;
        }
        if self.startdt.is_some() || self.enddt.is_some() {
            let startdt = self.startdt.unwrap_or_else(|| sprint.startdt());
            let enddt = self.enddt.unwrap_or_else(|| sprint.enddt());
            sprint.set_dates(startdt, enddt).map_err(entity_refusal)?;
        }
        Ok(())
    }
}

/// `SPR_ALREADY_ACTIVE` (FR-SPR-008) naming `active`, the Sprint that is `active` (web-api.md
/// Errors, `active_sprint`).
fn already_active(active: SprintId) -> BusinessError {
    conflict(
        Code::SprAlreadyActive,
        "FR-SPR-008",
        "Another Sprint of this project is already active; close it before activating this one.",
    )
    .with_extension(ErrorExtension::ActiveSprint(u32::from(active.get())))
}

/// A change of an existing Sprint.
#[derive(Debug, Clone, Copy)]
enum Change<'a> {
    /// A field edit (FR-SPR-016, FR-SPR-017, FR-SPR-022).
    Edit(&'a SprintEdit),
    /// `planned → active` (FR-SPR-007, FR-SPR-008).
    Activate,
    /// `active → closed` (FR-SPR-007, FR-SPR-009).
    Close,
    /// The deletion (FR-SPR-021, FR-SPR-023).
    Delete,
}

/// The Sprint list in `tx`, every statement on its one connection and snapshot: the permission
/// check, the filter, the page and the counts by state under the filter without its state. The
/// statement count does not depend on the number of Sprints (FR-SPR-039).
async fn list_in_tx<B, C, R, P>(
    tx: &mut B::Tx<'_>,
    (central, clock, repositories): (&R, &C, &P),
    caller: &Caller,
    name: &ProjectName,
    (input, request): (&FilterInput, &PageAsked),
) -> Result<SprintListView, OpError>
where
    B: IDataBackend,
    C: IClock,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    let grant =
        check_read_in::<B, R, C>(&mut *tx, central, clock, caller, name, Need::Read).await?;
    let can_write = grant.permission.allows(Need::Write);
    let asked = PlanningFilter::<SprintState>::parse(input, "state", "FR-SPR-039")?;
    let filter = SprintFilter {
        state: asked.value,
        search: asked.name_search(|id| Some(SprintId::new(id))),
    };
    let page = sprints::list::<B, P::Sprints>(
        repositories.sprints(),
        Some(&mut *tx),
        name,
        &filter,
        request,
    )
    .await?;
    let any_state = SprintFilter {
        state: None,
        ..filter
    };
    let counts = calls::sprints_by_state::<B, P::Sprints>(
        repositories.sprints(),
        &mut *tx,
        name,
        &any_state,
    )
    .await?;
    let all = counts
        .planned
        .saturating_add(counts.active)
        .saturating_add(counts.closed);
    let empty = page.items.is_empty().then(|| asked.why_empty(all));
    Ok(SprintListView {
        page: result_page(page, request, |item| view(item, can_write)),
        state: asked.value,
        search: asked.search,
        planned: counts.planned,
        active: counts.active,
        closed: counts.closed,
        all,
        empty,
    })
}

/// The transaction of a Sprint change: X on the Sprint (data-integrity-and-concurrency.md, Rule
/// enforcement), the change, `modify` or `delete` `sprint` (FR-SPR-014). Returns the Sprint
/// after the change, `None` after a deletion.
async fn change_in_tx<B, C, R, P>(
    tx: &mut B::Tx<'_>,
    (central, clock, repositories): (&R, &C, &P),
    caller: &Caller,
    name: &ProjectName,
    id: SprintId,
    change: Change<'_>,
) -> Result<(Option<Sprint>, bool), OpError>
where
    B: IDataBackend,
    C: IClock,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    let grant = check_write::<B, R, C>(&mut *tx, central, clock, caller, name, Need::Write).await?;
    let can_write = grant.permission.allows(Need::Write);
    // FR-SPR-008: an S locking read through `uq_sprints_one_active` before the X on the Sprint
    // to activate (data-integrity-and-concurrency.md, Rule enforcement). With no active Sprint
    // the gap lock makes a concurrent activation wait; two such activations deadlock and L4
    // retries one, which then finds the other active.
    let active = match change {
        Change::Activate => {
            calls::lock_active_sprint::<B, P::Sprints>(
                repositories.sprints(),
                &mut *tx,
                name,
                LockMode::Shared,
            )
            .await?
        }
        Change::Edit(_) | Change::Close | Change::Delete => None,
    };
    let mut sprint = sprints::get_locked::<B, P::Sprints>(
        repositories.sprints(),
        &mut *tx,
        name,
        &id,
        LockMode::Exclusive,
    )
    .await?
    .ok_or_else(sprint_not_found)?;
    let before = sprint.clone();
    let mut audit = AuditWriter::for_caller(caller);
    match change {
        Change::Edit(edit) => edit.apply(&mut sprint)?,
        Change::Activate => {
            sprint.activate().map_err(entity_refusal)?;
            if let Some(active) = active.filter(|active| *active != id) {
                return Err(already_active(active).into());
            }
        }
        Change::Close => {
            sprint.close().map_err(entity_refusal)?;
            // FR-SPR-009, BR-SPR-002: S on the open Work Items assigned to it.
            let open = calls::lock_open_of_sprint::<B, P::WorkItems>(
                repositories.work_items(),
                &mut *tx,
                name,
                id,
                LockMode::Shared,
            )
            .await?;
            if !open.is_empty() {
                // The ids are read in ascending id (R5): `open_items` (FR-SPR-009).
                return Err(conflict(
                    Code::SprOpenItems,
                    "FR-SPR-009",
                    "The Sprint has open Work Items.",
                )
                .with_extension(ErrorExtension::OpenItems(
                    open.iter().map(|id| id.get()).collect(),
                ))
                .into());
            }
        }
        Change::Delete => {
            if !sprint.can_delete() {
                return Err(conflict(
                    Code::SprDeleteClosed,
                    "FR-SPR-023",
                    "A closed Sprint cannot be deleted.",
                )
                .into());
            }
            // FR-SPR-021: under the X on the Sprint, an S locking read of every Work Item
            // assigned to it, open and closed (data-integrity-and-concurrency.md, Rule
            // enforcement); `fk_work_items_sprint` stays as safety net.
            let assigned = calls::lock_ids_assigned::<B, P::WorkItems>(
                repositories.work_items(),
                &mut *tx,
                name,
                AssignedTo::Sprint(id),
                LockMode::Shared,
            )
            .await?;
            if !assigned.is_empty() {
                return Err(has_items(Code::SprHasItems, "FR-SPR-021", &assigned).into());
            }
            sprints::delete::<B, P::Sprints>(repositories.sprints(), &mut *tx, name, &id).await?;
            audit.project(
                AuditAction::Delete,
                ProjectAuditEntity::Sprint,
                u32::from(id.get()),
            );
            write_audit::<B, P, C>(&mut *tx, repositories, clock, name, audit).await?;
            return Ok((None, can_write));
        }
    }
    if sprint != before {
        // `uq_sprints_name` (SPR_NAME_TAKEN) refuses through the constraint mapping;
        // `uq_sprints_one_active` (SPR_ALREADY_ACTIVE) stays as safety net behind the locking
        // read (web-api.md Constraint refusal details).
        sprints::update::<B, P::Sprints>(repositories.sprints(), &mut *tx, name, &sprint).await?;
        audit.project_modify(
            ProjectAuditEntity::Sprint,
            u32::from(id.get()),
            changes::sprint(&before, &sprint),
        );
        write_audit::<B, P, C>(&mut *tx, repositories, clock, name, audit).await?;
    }
    Ok((Some(sprint), can_write))
}

impl<B, D, C, R, P> SprintService<B, D, C, R, P>
where
    B: IDataBackend,
    D: IDataSource<B>,
    C: IClock,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    /// Runs a change of the Sprint `id` in its transaction.
    async fn change(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
        change: Change<'_>,
    ) -> Result<Option<SprintView>, BusinessError> {
        let name = project_path(project)?;
        let id = SprintId::new(id);
        let (central, clock, repositories) =
            (&*self.deps.central, &*self.deps.clock, &*self.deps.project);
        let name = &name;
        let (sprint, can_write) = self
            .deps
            .runner()
            .run(|mut tx| async move {
                let result = change_in_tx::<B, C, R, P>(
                    &mut tx,
                    (central, clock, repositories),
                    caller,
                    name,
                    id,
                    change,
                )
                .await;
                (tx, result)
            })
            .await?;
        Ok(sprint.map(|s| view(s, can_write)))
    }

    /// The view of a Sprint change that keeps the Sprint.
    async fn changed(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
        change: Change<'_>,
    ) -> Result<SprintView, BusinessError> {
        self.change(caller, project, id, change)
            .await?
            .ok_or_else(|| internal("a Sprint change returned no Sprint"))
    }
}

impl<B, D, C, R, P> ISprintService for SprintService<B, D, C, R, P>
where
    B: IDataBackend,
    D: IDataSource<B>,
    C: IClock,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    async fn list_sprints(
        &self,
        caller: &Caller,
        project: &str,
        input: &PlanningListInput,
    ) -> Result<SprintListView, BusinessError> {
        let request = page_request(&input.page)?;
        let name = project_path(project)?;
        let (central, clock, repositories) =
            (&*self.deps.central, &*self.deps.clock, &*self.deps.project);
        let (name, request) = (&name, &request);
        self.deps
            .runner()
            .run(|mut tx| async move {
                let result = list_in_tx::<B, C, R, P>(
                    &mut tx,
                    (central, clock, repositories),
                    caller,
                    name,
                    (&input.filter, request),
                )
                .await;
                (tx, result)
            })
            .await
    }

    async fn create_sprint(
        &self,
        caller: &Caller,
        project: &str,
        input: &NewSprintInput,
    ) -> Result<SprintView, BusinessError> {
        let name = project_path(project)?;
        let mut fields = Fields::new();
        let sprint_name = fields.text(
            "name",
            input.name.as_deref(),
            Name200::new,
            "FR-SPR-003",
            "FR-SPR-024",
        );
        let goal = fields.optional("goal", input.goal.as_deref(), LongText::new, "FR-SPR-024");
        let startdt = fields.required_date(
            "startdt",
            input.startdt.as_deref(),
            "FR-SPR-003",
            "FR-SPR-024",
        );
        let enddt =
            fields.required_date("enddt", input.enddt.as_deref(), "FR-SPR-003", "FR-SPR-024");
        fields.finish()?;
        let (Some(sprint_name), Some(startdt), Some(enddt)) = (sprint_name, startdt, enddt) else {
            return Err(internal("Sprint input accepted without a value"));
        };
        let new = NewSprint::new(sprint_name, goal, startdt, enddt).map_err(entity_refusal)?;
        let (central, clock, repositories) =
            (&*self.deps.central, &*self.deps.clock, &*self.deps.project);
        let (name, new) = (&name, &new);
        self.deps
            .runner()
            .run(|mut tx| async move {
                let result = async {
                    let grant =
                        check_write::<B, R, C>(&mut tx, central, clock, caller, name, Need::Write)
                            .await?;
                    // FR-SPR-016: `uq_sprints_name` refuses a taken name, `SPR_NAME_TAKEN`.
                    let id = sprints::create::<B, P::Sprints>(
                        repositories.sprints(),
                        &mut tx,
                        name,
                        new,
                    )
                    .await?;
                    let mut audit = AuditWriter::for_caller(caller);
                    audit.project(
                        AuditAction::Create,
                        ProjectAuditEntity::Sprint,
                        u32::from(id.get()),
                    );
                    write_audit::<B, P, C>(&mut tx, repositories, clock, name, audit).await?;
                    let sprint = Sprint::restore(
                        id,
                        new.name().clone(),
                        new.goal().cloned(),
                        new.startdt(),
                        new.enddt(),
                        new.state(),
                    );
                    Ok(view(sprint, grant.permission.allows(Need::Write)))
                }
                .await;
                (tx, result)
            })
            .await
    }

    async fn get_sprint(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
    ) -> Result<SprintView, BusinessError> {
        let grant = self.deps.check_read(caller, project, Need::Read).await?;
        let sprint = sprints::get::<B, P::Sprints>(
            self.deps.project.sprints(),
            None,
            grant.project.name(),
            &SprintId::new(id),
        )
        .await
        .map_err(from_op)?
        .ok_or_else(sprint_not_found)?;
        Ok(view(sprint, grant.permission.allows(Need::Write)))
    }

    async fn update_sprint(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
        patch: &SprintPatch,
    ) -> Result<SprintView, BusinessError> {
        let edit = SprintEdit::parse(patch)?;
        self.changed(caller, project, id, Change::Edit(&edit)).await
    }

    async fn delete_sprint(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
    ) -> Result<(), BusinessError> {
        self.change(caller, project, id, Change::Delete)
            .await
            .map(|_| ())
    }

    async fn activate_sprint(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
    ) -> Result<SprintView, BusinessError> {
        self.changed(caller, project, id, Change::Activate).await
    }

    async fn close_sprint(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
    ) -> Result<SprintView, BusinessError> {
        self.changed(caller, project, id, Change::Close).await
    }

    async fn assign(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
        input: &BulkAssignmentInput,
    ) -> Result<BulkEditResult, BusinessError> {
        let place = (Target::Sprint(id), Direction::Assign);
        bulk_edit::bulk_assignment(&self.deps, caller, project, place, input).await
    }

    async fn unassign(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
        input: &BulkAssignmentInput,
    ) -> Result<BulkEditResult, BusinessError> {
        let place = (Target::Sprint(id), Direction::Unassign);
        bulk_edit::bulk_assignment(&self.deps, caller, project, place, input).await
    }
}
