//! The `Releases` unit (layered-architecture.md, Business units; releases.md).

use std::sync::Arc;

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{
    BulkAssignmentInput, BulkEditResult, FilterInput, NewReleaseInput, PlanningListInput,
    ReleaseInput, ReleaseListView, ReleasePatch, ReleaseView,
};
use planner_business_contracts::error::{BusinessError, Code, ErrorExtension, FieldCode};
use planner_business_contracts::services::releases::IReleaseService;
use planner_data::backend::IDataBackend;
use planner_data::page::LockMode;
use planner_data::repositories::{AssignedTo, ReleaseFilter};
use planner_data::source::IDataSource;
use planner_domain::entities::{EntityError, NewRelease, Release};
use planner_domain::enums::{AuditAction, ProjectAuditEntity, ReleaseState};
use planner_domain::ids::ReleaseId;
use planner_domain::time::UtcDate;
use planner_domain::values::{LongText, Name200, ProjectName};

use crate::internal::audit_writer::AuditWriter;
use crate::internal::bulk_edit::{self, Direction, Target};
use crate::internal::calls;
use crate::internal::changes;
use crate::internal::clock::IClock;
use crate::internal::filter::PlanningFilter;
use crate::internal::input::{
    Fields, PageAsked, invalid_field, page_request, project_path, trimmed,
};
use crate::internal::permission::Need;
use crate::internal::plumbing::project::releases;
use crate::internal::refusal::{conflict, entity_refusal, from_op, has_items, internal, not_found};
use crate::internal::repositories::{ICentralRepositories, IProjectRepositories};
use crate::internal::tx_runner::OpError;
use crate::internal::unit::{ProjectDeps, check_read_in, check_write, result_page, write_audit};

/// The `Releases` unit (LA2 naming: `IReleaseService` / `ReleaseService`), over the data
/// source `D`, the clock `C`, the central repositories `R` and the project repositories `P`
/// (layered-architecture.md, Business units).
#[derive(Debug)]
pub struct ReleaseService<B, D, C, R, P> {
    deps: ProjectDeps<B, D, C, R, P>,
}

impl<B, D, C, R, P> ReleaseService<B, D, C, R, P> {
    /// The unit over its dependencies, each shared by the container (LA20).
    #[must_use]
    pub const fn new(source: Arc<D>, clock: Arc<C>, central: Arc<R>, project: Arc<P>) -> Self {
        Self {
            deps: ProjectDeps::new(source, clock, central, project),
        }
    }
}

/// `NOT_FOUND` for a Release id that names no Release.
fn release_not_found() -> BusinessError {
    not_found("The Release does not exist.")
}

/// The Release view of `release` with its flags for a caller who may write or not
/// (business-outputs.md, Rights and state flags; LA29).
fn view(release: Release, can_write: bool) -> ReleaseView {
    ReleaseView {
        can_edit: can_write && release.can_edit(),
        can_release: can_write && release.can_release(),
        can_delete: can_write && release.can_delete(),
        release,
    }
}

/// What a `PATCH` asks of `releaseddt`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReleaseDate {
    /// Cleared: `null` or empty (FR-REL-014).
    Clear,
    /// Set to a date (FR-REL-013, FR-REL-019).
    Set(UtcDate),
}

/// A validated `PATCH` (FR-REL-019, FR-REL-021).
#[derive(Debug)]
#[allow(
    clippy::option_option,
    reason = "PATCH: omitted is unchanged, null clears (web-api.md Representation)"
)]
struct ReleaseEdit {
    name: Option<Name200>,
    desc: Option<Option<LongText>>,
    plandt: Option<Option<UtcDate>>,
    releaseddt: Option<ReleaseDate>,
}

impl ReleaseEdit {
    /// Parses `patch`.
    fn parse(patch: &ReleasePatch) -> Result<Self, BusinessError> {
        let mut fields = Fields::new();
        let name = fields
            .not_cleared("name", patch.name.as_ref())
            .and_then(|n| fields.check("name", Name200::new(n), "FR-REL-021"));
        let desc = fields.patch("desc", patch.desc.as_ref(), LongText::new, "FR-REL-021");
        let plandt = fields.patch_date("plandt", patch.plandt.as_ref(), "FR-REL-017");
        let releaseddt = match &patch.releaseddt {
            None => None,
            Some(value) => match trimmed(value.as_deref()) {
                None => Some(ReleaseDate::Clear),
                Some(text) => fields
                    .date("releaseddt", Some(text), "FR-REL-017")
                    .map(ReleaseDate::Set),
            },
        };
        fields.finish()?;
        Ok(Self {
            name,
            desc,
            plandt,
            releaseddt,
        })
    }

    /// Applies the edit (web-api.md Resource map, Releases): on an unreleased Release a
    /// `releaseddt` is `NOT_SETTABLE` (FR-REL-013) and a cleared one changes nothing; on a
    /// released one clearing it is `REL_UNRELEASE` (FR-REL-014), another date `REL_FROZEN`
    /// (FR-REL-019), the same date nothing; every other field of a released Release is
    /// `REL_FROZEN` (FR-REL-019) through the domain methods.
    fn apply(&self, release: &mut Release) -> Result<(), BusinessError> {
        match (self.releaseddt, release.releaseddt()) {
            (Some(ReleaseDate::Set(_)), None) => {
                return Err(invalid_field(
                    "releaseddt",
                    FieldCode::NotSettable,
                    "FR-REL-013",
                ));
            }
            (Some(ReleaseDate::Clear), Some(_)) => {
                return Err(conflict(
                    Code::RelUnrelease,
                    "FR-REL-014",
                    "A released Release cannot be un-released.",
                ));
            }
            (Some(ReleaseDate::Set(date)), Some(current)) if date != current => {
                return Err(entity_refusal(EntityError::ReleaseAlreadyReleased));
            }
            // Omitted, a cleared date while unreleased, or the same date: no change.
            _ => {}
        }
        if let Some(name) = &self.name {
            release.rename(name.clone()).map_err(entity_refusal)?;
        }
        if let Some(desc) = &self.desc {
            release.set_desc(desc.clone()).map_err(entity_refusal)?;
        }
        if let Some(plandt) = self.plandt {
            release.set_plandt(plandt).map_err(entity_refusal)?;
        }
        Ok(())
    }
}

/// A change of an existing Release.
#[derive(Debug, Clone, Copy)]
enum Change<'a> {
    /// A field edit.
    Edit(&'a ReleaseEdit),
    /// The release on a date (FR-REL-004, FR-REL-005, FR-REL-013, FR-REL-018).
    Release(UtcDate),
    /// The deletion (FR-REL-016, FR-REL-020).
    Delete,
}

/// The Release list in `tx`, every statement on its one connection and snapshot: the permission
/// check, the filter, the page and the counts by state under the filter without its state. The
/// statement count does not depend on the number of Releases (FR-REL-031).
async fn list_in_tx<B, C, R, P>(
    tx: &mut B::Tx<'_>,
    (central, clock, repositories): (&R, &C, &P),
    caller: &Caller,
    name: &ProjectName,
    (input, request): (&FilterInput, &PageAsked),
) -> Result<ReleaseListView, OpError>
where
    B: IDataBackend,
    C: IClock,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    let grant =
        check_read_in::<B, R, C>(&mut *tx, central, clock, caller, name, Need::Read).await?;
    let can_write = grant.permission.allows(Need::Write);
    let asked = PlanningFilter::<ReleaseState>::parse(input, "state", "FR-REL-031")?;
    let filter = ReleaseFilter {
        state: asked.value,
        search: asked.name_search(|id| Some(ReleaseId::new(id))),
    };
    let page = releases::list::<B, P::Releases>(
        repositories.releases(),
        Some(&mut *tx),
        name,
        &filter,
        request,
    )
    .await?;
    let any_state = ReleaseFilter {
        state: None,
        ..filter
    };
    let counts = calls::releases_by_state::<B, P::Releases>(
        repositories.releases(),
        &mut *tx,
        name,
        &any_state,
    )
    .await?;
    let all = counts.unreleased.saturating_add(counts.released);
    let empty = page.items.is_empty().then(|| asked.why_empty(all));
    Ok(ReleaseListView {
        page: result_page(page, request, |item| view(item, can_write)),
        state: asked.value,
        search: asked.search,
        unreleased: counts.unreleased,
        released: counts.released,
        all,
        empty,
    })
}

/// The transaction of a Release change: X on the Release (data-integrity-and-concurrency.md,
/// Rule enforcement), the change, `modify` or `delete` `release` (FR-REL-009). Returns the
/// Release after the change, `None` after a deletion, and whether the caller may write.
async fn change_in_tx<B, C, R, P>(
    tx: &mut B::Tx<'_>,
    (central, clock, repositories): (&R, &C, &P),
    caller: &Caller,
    name: &ProjectName,
    id: ReleaseId,
    change: Change<'_>,
) -> Result<(Option<Release>, bool), OpError>
where
    B: IDataBackend,
    C: IClock,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    let grant = check_write::<B, R, C>(&mut *tx, central, clock, caller, name, Need::Write).await?;
    let can_write = grant.permission.allows(Need::Write);
    let mut release = releases::get_locked::<B, P::Releases>(
        repositories.releases(),
        &mut *tx,
        name,
        &id,
        LockMode::Exclusive,
    )
    .await?
    .ok_or_else(release_not_found)?;
    let before = release.clone();
    let mut audit = AuditWriter::for_caller(caller);
    match change {
        Change::Edit(edit) => edit.apply(&mut release)?,
        Change::Release(date) => {
            // FR-REL-019: a released Release is refused (`REL_FROZEN`).
            release.release(date).map_err(entity_refusal)?;
            if date > clock.today() {
                return Err(conflict(
                    Code::RelDateInFuture,
                    "FR-REL-018",
                    "The release date is later than the current UTC date.",
                )
                .into());
            }
            // FR-REL-005, BR-REL-001: S on the open Work Items assigned to it.
            let open = calls::lock_open_of_release::<B, P::WorkItems>(
                repositories.work_items(),
                &mut *tx,
                name,
                id,
                LockMode::Shared,
            )
            .await?;
            if !open.is_empty() {
                // The ids are read in ascending id (R5): `open_items` (FR-REL-005).
                return Err(conflict(
                    Code::RelOpenItems,
                    "FR-REL-005",
                    "The Release has open Work Items.",
                )
                .with_extension(ErrorExtension::OpenItems(
                    open.iter().map(|id| id.get()).collect(),
                ))
                .into());
            }
        }
        Change::Delete => {
            if !release.can_delete() {
                return Err(conflict(
                    Code::RelDeleteReleased,
                    "FR-REL-020",
                    "A released Release cannot be deleted.",
                )
                .into());
            }
            // FR-REL-016: under the X on the Release, an S locking read of every Work Item
            // assigned to it, open and closed (data-integrity-and-concurrency.md, Rule
            // enforcement); `fk_work_items_release` stays as safety net.
            let assigned = calls::lock_ids_assigned::<B, P::WorkItems>(
                repositories.work_items(),
                &mut *tx,
                name,
                AssignedTo::Release(id),
                LockMode::Shared,
            )
            .await?;
            if !assigned.is_empty() {
                return Err(has_items(Code::RelHasItems, "FR-REL-016", &assigned).into());
            }
            releases::delete::<B, P::Releases>(repositories.releases(), &mut *tx, name, &id)
                .await?;
            audit.project(
                AuditAction::Delete,
                ProjectAuditEntity::Release,
                u32::from(id.get()),
            );
            write_audit::<B, P, C>(&mut *tx, repositories, clock, name, audit).await?;
            return Ok((None, can_write));
        }
    }
    if release != before {
        // `uq_releases_name` refuses a taken name through the constraint mapping
        // (`REL_NAME_TAKEN`, FR-REL-012).
        releases::update::<B, P::Releases>(repositories.releases(), &mut *tx, name, &release)
            .await?;
        audit.project_modify(
            ProjectAuditEntity::Release,
            u32::from(id.get()),
            changes::release(&before, &release),
        );
        write_audit::<B, P, C>(&mut *tx, repositories, clock, name, audit).await?;
    }
    Ok((Some(release), can_write))
}

impl<B, D, C, R, P> ReleaseService<B, D, C, R, P>
where
    B: IDataBackend,
    D: IDataSource<B>,
    C: IClock,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    /// Runs a change of the Release `id` in its transaction.
    async fn change(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
        change: Change<'_>,
    ) -> Result<Option<ReleaseView>, BusinessError> {
        let name = project_path(project)?;
        let id = ReleaseId::new(id);
        let (central, clock, repositories) =
            (&*self.deps.central, &*self.deps.clock, &*self.deps.project);
        let name = &name;
        let (release, can_write) = self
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
        Ok(release.map(|r| view(r, can_write)))
    }

    /// The view of a Release change that keeps the Release.
    async fn changed(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
        change: Change<'_>,
    ) -> Result<ReleaseView, BusinessError> {
        self.change(caller, project, id, change)
            .await?
            .ok_or_else(|| internal("a Release change returned no Release"))
    }
}

impl<B, D, C, R, P> IReleaseService for ReleaseService<B, D, C, R, P>
where
    B: IDataBackend,
    D: IDataSource<B>,
    C: IClock,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    async fn list_releases(
        &self,
        caller: &Caller,
        project: &str,
        input: &PlanningListInput,
    ) -> Result<ReleaseListView, BusinessError> {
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

    async fn create_release(
        &self,
        caller: &Caller,
        project: &str,
        input: &NewReleaseInput,
    ) -> Result<ReleaseView, BusinessError> {
        let name = project_path(project)?;
        let mut fields = Fields::new();
        let release_name = fields.text(
            "name",
            input.name.as_deref(),
            Name200::new,
            "FR-REL-011",
            "FR-REL-021",
        );
        let desc = fields.optional("desc", input.desc.as_deref(), LongText::new, "FR-REL-021");
        let plandt = fields.date("plandt", input.plandt.as_deref(), "FR-REL-017");
        if trimmed(input.releaseddt.as_deref()).is_some() {
            // DM6: a Release is always created unreleased (web-api.md Resource map, Releases).
            fields.refuse("releaseddt", FieldCode::NotSettable, "DM6");
        }
        fields.finish()?;
        let release_name =
            release_name.ok_or_else(|| internal("Release input accepted without a name"))?;
        let new = NewRelease::new(release_name, desc, plandt);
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
                    // FR-REL-012: `uq_releases_name` refuses a taken name, `REL_NAME_TAKEN`.
                    let id = releases::create::<B, P::Releases>(
                        repositories.releases(),
                        &mut tx,
                        name,
                        new,
                    )
                    .await?;
                    let mut audit = AuditWriter::for_caller(caller);
                    audit.project(
                        AuditAction::Create,
                        ProjectAuditEntity::Release,
                        u32::from(id.get()),
                    );
                    write_audit::<B, P, C>(&mut tx, repositories, clock, name, audit).await?;
                    let release = Release::restore(
                        id,
                        new.name().clone(),
                        new.desc().cloned(),
                        new.plandt(),
                        new.releaseddt(),
                    );
                    Ok(view(release, grant.permission.allows(Need::Write)))
                }
                .await;
                (tx, result)
            })
            .await
    }

    async fn get_release(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
    ) -> Result<ReleaseView, BusinessError> {
        let grant = self.deps.check_read(caller, project, Need::Read).await?;
        let release = releases::get::<B, P::Releases>(
            self.deps.project.releases(),
            None,
            grant.project.name(),
            &ReleaseId::new(id),
        )
        .await
        .map_err(from_op)?
        .ok_or_else(release_not_found)?;
        Ok(view(release, grant.permission.allows(Need::Write)))
    }

    async fn update_release(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
        patch: &ReleasePatch,
    ) -> Result<ReleaseView, BusinessError> {
        let edit = ReleaseEdit::parse(patch)?;
        self.changed(caller, project, id, Change::Edit(&edit)).await
    }

    async fn delete_release(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
    ) -> Result<(), BusinessError> {
        self.change(caller, project, id, Change::Delete)
            .await
            .map(|_| ())
    }

    async fn release_release(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
        input: &ReleaseInput,
    ) -> Result<ReleaseView, BusinessError> {
        let mut fields = Fields::new();
        let date = fields.required_date(
            "releaseddt",
            input.releaseddt.as_deref(),
            "FR-REL-013",
            "FR-REL-017",
        );
        fields.finish()?;
        let date = date.ok_or_else(|| internal("release date accepted without a value"))?;
        self.changed(caller, project, id, Change::Release(date))
            .await
    }

    async fn assign(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
        input: &BulkAssignmentInput,
    ) -> Result<BulkEditResult, BusinessError> {
        let place = (Target::Release(id), Direction::Assign);
        bulk_edit::bulk_assignment(&self.deps, caller, project, place, input).await
    }

    async fn unassign(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
        input: &BulkAssignmentInput,
    ) -> Result<BulkEditResult, BusinessError> {
        let place = (Target::Release(id), Direction::Unassign);
        bulk_edit::bulk_assignment(&self.deps, caller, project, place, input).await
    }
}
