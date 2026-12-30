//! The Projects unit: the project list, the project context, the project settings, and the
//! creation and deletion of projects (layered-architecture.md, Business units;
//! multi-project.md; business-outputs.md, Caller and projects).

use std::collections::{BTreeMap, BTreeSet};
use std::marker::PhantomData;
use std::sync::Arc;

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{
    AdministeredProject, AdministeredProjectListView, NewProjectInput, PlanningListInput,
    ProjectAdministration, ProjectContext, ProjectListView, ProjectSettingsPatch,
    ProjectSettingsView, ProjectSwitcher, ReadableProject, UserRef,
};
use planner_business_contracts::error::{BusinessError, Code, FieldCode};
use planner_business_contracts::services::projects::IProjectService;
use planner_data::backend::IDataBackend;
use planner_data::page::{LockMode, Page};
use planner_data::provisioner::IProjectProvisioner;
use planner_data::repositories::{
    IProjectAuditLogRepository, IProjectSettingsRepository, ProjectListFilter, ProjectRoleFilter,
};
use planner_data::source::IDataSource;
use planner_domain::entities::{NewProject, NewProjectRole, Project, ProjectSettings, User};
use planner_domain::enums::{
    AuditAction, PlatformAuditEntity, ProjectAuditEntity, ProjectState, Role,
};
use planner_domain::ids::{ProjectId, UserId};
use planner_domain::values::{LongText, ProjectName, optional_text};

use crate::internal::actor;
use crate::internal::assignee::sort_by_display;
use crate::internal::audit_writer::AuditWriter;
use crate::internal::calls;
use crate::internal::changes;
use crate::internal::clock::IClock;
use crate::internal::filter::{LabelSearch, PlanningFilter};
use crate::internal::input::{Fields, PageAsked, page_request, project_path};
use crate::internal::outputs::user_ref;
use crate::internal::permission::{
    CallerKind, LockModes, Need, PermissionGrant, effective_permission,
};
use crate::internal::plumbing::central::{project_roles, projects, users};
use crate::internal::plumbing::project::project_settings;
use crate::internal::refusal::{
    conflict, from_check, from_op, internal, project_not_found, require_session, user_deactivated,
};
use crate::internal::repositories::ICentralRepositories;
use crate::internal::tx_runner::{OpError, TxRunner, map_data_error};
use crate::internal::unit::{listing_page, result_page};

/// The output of `settings`, those of the project `name` (FR-PRJ-010).
fn settings_view(name: &ProjectName, settings: ProjectSettings) -> ProjectSettingsView {
    ProjectSettingsView {
        name: name.clone(),
        desc: settings.desc,
    }
}

/// The Projects unit (LA2 naming: `IProjectService` / `ProjectService`), over the data source
/// `D`, the clock `C`, the central repositories `R`, the project settings `S`, the project
/// audit log `A` and the provisioner `V` (layered-architecture.md, Business units).
#[derive(Debug)]
pub struct ProjectService<B, D, C, R, S, A, V> {
    source: Arc<D>,
    clock: Arc<C>,
    central: Arc<R>,
    settings: Arc<S>,
    audit: Arc<A>,
    provisioner: Arc<V>,
    backend: PhantomData<fn() -> B>,
}

impl<B, D, C, R, S, A, V> ProjectService<B, D, C, R, S, A, V> {
    /// The unit over its dependencies, each shared by the container (LA20).
    #[must_use]
    pub const fn new(
        source: Arc<D>,
        clock: Arc<C>,
        central: Arc<R>,
        settings: Arc<S>,
        audit: Arc<A>,
        provisioner: Arc<V>,
    ) -> Self {
        Self {
            source,
            clock,
            central,
            settings,
            audit,
            provisioner,
            backend: PhantomData,
        }
    }
}

impl<B, D, C, R, S, A, V> ProjectService<B, D, C, R, S, A, V>
where
    B: IDataBackend,
    D: IDataSource<B>,
    C: IClock,
    R: ICentralRepositories<B>,
    S: IProjectSettingsRepository<B> + Send + Sync,
    A: IProjectAuditLogRepository<B> + Send + Sync,
    V: IProjectProvisioner<B>,
{
    /// Every project `caller` can read, with the caller's role, ordered by name: the one
    /// function `list_projects` and `project_switcher` take the readable projects from
    /// (FR-PRJ-011; business-outputs.md, Caller and projects).
    async fn readable_by_name(
        &self,
        caller: &Caller,
    ) -> Result<Vec<ReadableProject>, BusinessError> {
        let central = &*self.central;
        let user = actor::active_user::<B, R::Users>(central.users(), caller).await?;
        let mut projects: Vec<ReadableProject> = readable_projects::<B, R>(central, caller, &user)
            .await?
            .into_iter()
            .map(|(project, role)| ReadableProject {
                name: project.name().clone(),
                role,
            })
            .collect();
        sort_by_name(&mut projects);
        Ok(projects)
    }

    /// The plain permission check of a read of `project` needing `need` (L1 applies to writes
    /// only).
    async fn check_read(
        &self,
        caller: &Caller,
        project: &str,
        need: Need,
    ) -> Result<PermissionGrant, BusinessError> {
        let name = project_path(project)?;
        self.central
            .permission(&*self.clock)
            .check_read::<B>(caller, &name, need)
            .await
            .map_err(from_check)
    }

    /// The name and the settings of `project`, which the caller may read (FR-PRJ-010).
    async fn settings_of(&self, project: &Project) -> Result<ProjectSettingsView, BusinessError> {
        let name = project.name();
        let settings = project_settings::get::<B, S>(&*self.settings, None, name, &())
            .await
            .map_err(from_op)?
            .ok_or_else(|| internal("an active project has no project_settings row"))?;
        Ok(settings_view(name, settings))
    }

    /// The [`ProjectContext`] of `project`, refused unless the caller's permission satisfies
    /// `need`.
    async fn context(
        &self,
        caller: &Caller,
        project: &str,
        need: Need,
    ) -> Result<ProjectContext, BusinessError> {
        let grant = self.check_read(caller, project, need).await?;
        Ok(ProjectContext {
            name: grant.project.name().clone(),
            role: grant.permission.role(),
            can_write: grant.permission.allows(Need::Write),
            can_manage_settings: grant.permission.allows(Need::OwnerWrite),
        })
    }

    /// Step 1 of the creation (data-integrity-and-concurrency.md, Project provisioning): under
    /// the acting administrator's lock, refuses early an owner without a profile (FR-ACC-018)
    /// or deactivated (FR-ACC-022) and inserts the project in state `provisioning`, which
    /// reserves its name (FR-PRJ-006).
    async fn reserve(
        &self,
        caller: &Caller,
        name: &ProjectName,
        owners: &[UserId],
    ) -> Result<ProjectId, BusinessError> {
        let central = &*self.central;
        TxRunner::<B, D>::new(&*self.source)
            .run(|mut tx| async move {
                let result = async {
                    actor::lock_admin_session::<B, R::Users>(
                        &mut tx,
                        central.users(),
                        caller,
                        LockMode::Shared,
                    )
                    .await?;
                    // Users are never deleted (FR-IDN-011): a plain read refuses early an owner
                    // without a profile or deactivated, and keeps the L3 order of the `users`
                    // rows; step 3 decides under the locks (FR-ACC-022).
                    for owner in owners {
                        let found =
                            users::get::<B, R::Users>(central.users(), Some(&mut tx), owner)
                                .await?;
                        owner_refusal(found.as_ref())?;
                    }
                    projects::create::<B, R::Projects>(
                        central.projects(),
                        &mut tx,
                        &NewProject::new(name.clone()),
                    )
                    .await
                }
                .await;
                (tx, result)
            })
            .await
    }

    /// Step 3 of the creation: under S on each owner's `users` row, the project becomes
    /// `active`, its owners get their roles (FR-ACC-018, FR-ACC-022), and the central entries
    /// `create` `project` and `create` `role` per owner are written. A refusal here leaves the
    /// project in `provisioning`, which the startup recovery rolls back.
    async fn activate(
        &self,
        caller: &Caller,
        id: ProjectId,
        owners: &[UserId],
    ) -> Result<Project, BusinessError> {
        let central = &*self.central;
        let clock = &*self.clock;
        TxRunner::<B, D>::new(&*self.source)
            .run(|mut tx| async move {
                let result = async {
                    let Some(mut project) = projects::get_locked::<B, R::Projects>(
                        central.projects(),
                        &mut tx,
                        &id,
                        LockMode::Exclusive,
                    )
                    .await?
                    else {
                        return Err(internal("a provisioned project row disappeared").into());
                    };
                    project
                        .activate()
                        .map_err(|e| internal(&format!("project activation refused: {e}")))?;
                    // FR-ACC-018, FR-ACC-022: S on each owner's `users` row, ascending id,
                    // before the `project_roles` inserts (L3), so a concurrent deactivation
                    // serialises with the grant (data-integrity-and-concurrency.md, Rule
                    // enforcement).
                    for owner in owners {
                        let found = users::get_locked::<B, R::Users>(
                            central.users(),
                            &mut tx,
                            owner,
                            LockMode::Shared,
                        )
                        .await?;
                        owner_refusal(found.as_ref())?;
                    }
                    projects::update::<B, R::Projects>(central.projects(), &mut tx, &project)
                        .await?;
                    let mut audit = AuditWriter::for_caller(caller);
                    audit.central(
                        AuditAction::Create,
                        PlatformAuditEntity::Project,
                        u32::from(id.get()),
                    );
                    for owner in owners {
                        let role = project_roles::create::<B, R::ProjectRoles>(
                            central.project_roles(),
                            &mut tx,
                            &NewProjectRole::new(id, *owner, Role::Owner),
                        )
                        .await?;
                        audit.central(AuditAction::Create, PlatformAuditEntity::Role, role.get());
                    }
                    audit
                        .finish(clock)?
                        .write_central::<B, R::AuditLog>(&mut tx, central.audit_log())
                        .await?;
                    Ok(project)
                }
                .await;
                (tx, result)
            })
            .await
    }

    /// Step 1 of the deletion (data-integrity-and-concurrency.md, Project deletion): X on the
    /// `projects` row, state `deleting`, and the central entries `delete` `project` and `delete`
    /// `role` per role (FR-AUD-013, FR-AUD-014); tokens are unaffected. Returns the project id.
    async fn start_deletion(
        &self,
        caller: &Caller,
        name: &ProjectName,
    ) -> Result<ProjectId, BusinessError> {
        let central = &*self.central;
        let clock = &*self.clock;
        TxRunner::<B, D>::new(&*self.source)
            .run(|mut tx| async move {
                let result = async {
                    let Some(found) =
                        calls::project_by_name::<B, R::Projects>(central.projects(), &mut tx, name)
                            .await?
                    else {
                        return Err(project_not_found().into());
                    };
                    let locked = projects::get_locked::<B, R::Projects>(
                        central.projects(),
                        &mut tx,
                        &found.id,
                        LockMode::Exclusive,
                    )
                    .await?;
                    let mut project = match locked {
                        Some(p) if p.name() == name && p.state() == ProjectState::Active => p,
                        _ => return Err(project_not_found().into()),
                    };
                    // L3: `projects` → `users` → `project_roles`.
                    actor::lock_admin_session::<B, R::Users>(
                        &mut tx,
                        central.users(),
                        caller,
                        LockMode::Shared,
                    )
                    .await?;
                    project.start_deletion().map_err(|e| {
                        internal(&format!("project deletion transition refused: {e}"))
                    })?;
                    projects::update::<B, R::Projects>(central.projects(), &mut tx, &project)
                        .await?;
                    let roles = project_roles::list_locked::<B, R::ProjectRoles>(
                        central.project_roles(),
                        &mut tx,
                        &ProjectRoleFilter {
                            project: Some(project.id),
                            user: None,
                        },
                        LockMode::Shared,
                    )
                    .await?;
                    let mut audit = AuditWriter::for_caller(caller);
                    audit.central(
                        AuditAction::Delete,
                        PlatformAuditEntity::Project,
                        u32::from(project.id.get()),
                    );
                    for role in &roles {
                        audit.central(
                            AuditAction::Delete,
                            PlatformAuditEntity::Role,
                            role.id.get(),
                        );
                    }
                    audit
                        .finish(clock)?
                        .write_central::<B, R::AuditLog>(&mut tx, central.audit_log())
                        .await?;
                    Ok(project.id)
                }
                .await;
                (tx, result)
            })
            .await
    }

    /// Step 3 of the deletion: deletes the `projects` row; the foreign key cascades its roles.
    /// Tokens are unaffected: they carry no grant (FR-AUTH-008).
    async fn finish_deletion(&self, id: ProjectId) -> Result<(), BusinessError> {
        let central = &*self.central;
        TxRunner::<B, D>::new(&*self.source)
            .run(|mut tx| async move {
                let result = async {
                    projects::get_locked::<B, R::Projects>(
                        central.projects(),
                        &mut tx,
                        &id,
                        LockMode::Exclusive,
                    )
                    .await?;
                    projects::delete::<B, R::Projects>(central.projects(), &mut tx, &id).await?;
                    Ok(())
                }
                .await;
                (tx, result)
            })
            .await
    }
}

/// Every active project `caller` can read, with the caller's role, in ascending id
/// (security.md, Authorisation): for an administrator every project, otherwise those where
/// the caller holds a role; for a token, those where its user holds a role, administrators
/// included (FR-PRJ-001, FR-PRJ-011, FR-ACC-006, FR-ACC-007, FR-AUTH-008, FR-AUTH-046). `user` is the caller's `users` row.
pub(crate) async fn readable_projects<B, R>(
    central: &R,
    caller: &Caller,
    user: &User,
) -> Result<Vec<(Project, Option<Role>)>, BusinessError>
where
    B: IDataBackend,
    R: ICentralRepositories<B>,
{
    // A user holds at most one role per project (`uq_project_roles`).
    let roles: BTreeMap<ProjectId, Role> = project_roles::list_all::<B, R::ProjectRoles>(
        central.project_roles(),
        None,
        &ProjectRoleFilter {
            project: None,
            user: Some(user.id),
        },
    )
    .await
    .map_err(from_op)?
    .iter()
    .map(|r| (r.project(), r.role))
    .collect();
    let active =
        calls::projects_in_state::<B, R::Projects>(central.projects(), ProjectState::Active)
            .await
            .map_err(from_op)?;
    Ok(active
        .into_iter()
        .filter_map(|project| {
            let role = roles.get(&project.id).copied();
            let kind = if caller.is_session() {
                CallerKind::Session
            } else {
                CallerKind::Token
            };
            effective_permission(kind, user.is_admin(), role)
                .can_read()
                .then_some((project, role))
        })
        .collect())
}

/// The transaction of the administration list of projects, with plain reads: the page, the roles of
/// `caller`, the members and the owners of its projects, and the profiles of the owners see one
/// snapshot, in a number of statements that does not depend on the page (FR-PRJ-024).
async fn administered_in_tx<B, R>(
    tx: &mut B::Tx<'_>,
    central: &R,
    caller: &Caller,
    filter: &ProjectListFilter,
    request: &PageAsked,
) -> Result<Page<AdministeredProject>, OpError>
where
    B: IDataBackend,
    R: ICentralRepositories<B>,
{
    let roles = central.project_roles();
    let page =
        calls::projects_by_name::<B, R::Projects>(central.projects(), &mut *tx, filter, request)
            .await?;
    let ids: Vec<ProjectId> = page.items.iter().map(|project| project.id).collect();
    let own: BTreeMap<ProjectId, Role> = project_roles::list_all::<B, R::ProjectRoles>(
        roles,
        Some(&mut *tx),
        &ProjectRoleFilter {
            project: None,
            user: Some(caller.user()),
        },
    )
    .await?
    .iter()
    .map(|held| (held.project(), held.role))
    .collect();
    let members = calls::member_counts::<B, R::ProjectRoles>(roles, &mut *tx, &ids).await?;
    let owners = calls::owners_of::<B, R::ProjectRoles>(roles, &mut *tx, &ids).await?;
    let named: BTreeSet<UserId> = owners.iter().map(|(_, user)| *user).collect();
    let named: Vec<UserId> = named.into_iter().collect();
    let users = calls::users_by_ids::<B, R::Users>(central.users(), Some(&mut *tx), &named).await?;
    let mut by_project: BTreeMap<ProjectId, Vec<UserRef>> = BTreeMap::new();
    for (project, owner) in owners {
        let owner = users
            .get(&owner)
            .map(user_ref)
            .ok_or_else(|| internal("a project role names a user without a users row"))?;
        by_project.entry(project).or_default().push(owner);
    }
    let items = page
        .items
        .into_iter()
        .map(|project| {
            let mut owners = by_project.remove(&project.id).unwrap_or_default();
            sort_by_display(&mut owners);
            AdministeredProject {
                id: project.id,
                name: project.name().clone(),
                role: own.get(&project.id).copied(),
                members: members.get(&project.id).copied().unwrap_or_default(),
                owners,
            }
        })
        .collect();
    Ok(Page {
        items,
        total: page.total,
    })
}

/// Sorts `projects` by project name, ascending, by code point: `str` orders by byte values,
/// which for the ASCII names of FR-PRJ-005 is code point order; names are unique (FR-PRJ-006),
/// so there is no tie (FR-PRJ-011; business-outputs.md, Caller and projects).
pub(crate) fn sort_by_name(projects: &mut [ReadableProject]) {
    projects.sort_unstable_by(|a, b| a.name.as_str().cmp(b.name.as_str()));
}

/// The current project of FR-PRJ-016: `remembered` when it parses as a project name and names
/// an item of `projects`, otherwise the first item's name; `None` when `projects` is empty.
pub(crate) fn current_project(
    projects: &[ReadableProject],
    remembered: Option<&str>,
) -> Option<ProjectName> {
    let remembered = remembered.and_then(|r| ProjectName::new(r).ok());
    remembered
        .and_then(|r| projects.iter().find(|p| p.name == r))
        .or_else(|| projects.first())
        .map(|p| p.name.clone())
}

/// Refuses a named owner without a profile (`ACC_NO_PROFILE`, FR-ACC-018) or deactivated
/// (`ACC_USER_DEACTIVATED`, FR-ACC-022).
fn owner_refusal(user: Option<&User>) -> Result<(), BusinessError> {
    match user {
        None => Err(conflict(
            Code::AccNoProfile,
            "FR-ACC-018",
            "A named owner has no profile.",
        )),
        Some(user) if user.is_deactivated() => Err(user_deactivated()),
        Some(_) => Ok(()),
    }
}

/// The validated input of a project creation: its name and its owners in ascending id
/// (FR-PRJ-005, FR-ACC-015).
fn new_project(input: &NewProjectInput) -> Result<(ProjectName, Vec<UserId>), BusinessError> {
    let mut fields = Fields::new();
    let name = fields
        .required("name", input.name.as_deref(), "FR-PRJ-005")
        .and_then(|n| fields.check("name", ProjectName::new(n), "FR-PRJ-005"));
    let mut owners = BTreeSet::new();
    let mut repeated = false;
    let mut out_of_range = false;
    for id in fields.numbers("owners", &input.owners, "FR-ACC-015") {
        match UserId::new(id) {
            Ok(id) => repeated |= !owners.insert(id),
            // An id beyond the `users` id range names no profile (FR-ACC-018).
            Err(_) => out_of_range = true,
        }
    }
    if input.owners.is_empty() {
        fields.refuse("owners", FieldCode::Required, "FR-ACC-015");
    }
    if repeated {
        fields.refuse("owners", FieldCode::Repeated, "FR-ACC-015");
    }
    fields.finish()?;
    if out_of_range {
        return Err(conflict(
            Code::AccNoProfile,
            "FR-ACC-018",
            "A named owner has no profile.",
        ));
    }
    match name {
        Some(name) => Ok((name, owners.into_iter().collect())),
        None => Err(internal("project name accepted without a value")),
    }
}

/// The new description of a settings patch: `None` leaves it unchanged, `Some(None)` clears
/// it (FR-PLT-006, FR-PRJ-010; web-api.md Representation, Update).
#[allow(
    clippy::option_option,
    reason = "PATCH: omitted is unchanged, null clears (web-api.md Representation)"
)]
fn new_desc(patch: &ProjectSettingsPatch) -> Result<Option<Option<LongText>>, BusinessError> {
    let Some(desc) = &patch.desc else {
        return Ok(None);
    };
    let mut fields = Fields::new();
    let desc = match desc {
        None => Some(None),
        Some(text) => fields.check("desc", optional_text(text, LongText::new), "FR-PRJ-010"),
    };
    fields.finish()?;
    Ok(desc)
}

impl<B, D, C, R, S, A, V> IProjectService for ProjectService<B, D, C, R, S, A, V>
where
    B: IDataBackend,
    D: IDataSource<B>,
    C: IClock,
    R: ICentralRepositories<B>,
    S: IProjectSettingsRepository<B> + Send + Sync,
    A: IProjectAuditLogRepository<B> + Send + Sync,
    V: IProjectProvisioner<B>,
{
    async fn list_projects(
        &self,
        caller: &Caller,
        input: &PlanningListInput,
    ) -> Result<ProjectListView, BusinessError> {
        let request = page_request(&input.page)?;
        let mut readable = self.readable_by_name(caller).await?;
        let asked = PlanningFilter::parse_search(&input.filter, "FR-PRJ-032")?;
        let search = LabelSearch::new(asked.search.as_deref());
        readable.retain(|project| search.finds(project.name.as_str()));
        let page = listing_page(readable, &request);
        // The filter has no field, so the total is that of the free text.
        let empty = page.items.is_empty().then(|| asked.why_empty(page.total));
        Ok(ProjectListView {
            page,
            search: asked.search,
            empty,
        })
    }

    async fn administered_projects(
        &self,
        caller: &Caller,
        input: &PlanningListInput,
    ) -> Result<AdministeredProjectListView, BusinessError> {
        let central = &*self.central;
        actor::admin_session::<B, R::Users>(central.users(), caller).await?;
        let request = page_request(&input.page)?;
        let asked = PlanningFilter::parse_search(&input.filter, "FR-PRJ-025")?;
        // Only active projects exist for the users: the other states are steps of a creation or of
        // a deletion (data-integrity-and-concurrency.md, Project provisioning and deletion).
        let filter = ProjectListFilter {
            state: Some(ProjectState::Active),
            search: asked.name_search(|id| Some(ProjectId::new(id))),
        };
        let (filter, asked_page) = (&filter, &request);
        let page = TxRunner::<B, D>::new(&*self.source)
            .run(|mut tx| async move {
                let result =
                    administered_in_tx::<B, R>(&mut tx, central, caller, filter, asked_page).await;
                (tx, result)
            })
            .await?;
        // The filter has no field, so the total is that of the free text.
        let empty = page.items.is_empty().then(|| asked.why_empty(page.total));
        Ok(AdministeredProjectListView {
            page: result_page(page, &request, |project| project),
            search: asked.search,
            empty,
        })
    }

    async fn administered_project(
        &self,
        caller: &Caller,
        project: &str,
    ) -> Result<ProjectAdministration, BusinessError> {
        // First: the refusal of any other caller does not depend on the project (FR-PRJ-036).
        actor::admin_session::<B, R::Users>(self.central.users(), caller).await?;
        let grant = self.check_read(caller, project, Need::Read).await?;
        Ok(ProjectAdministration {
            id: grant.project.id,
            settings: self.settings_of(&grant.project).await?,
        })
    }

    async fn project_switcher(
        &self,
        caller: &Caller,
        remembered: Option<&str>,
    ) -> Result<ProjectSwitcher, BusinessError> {
        require_session(caller)?;
        let projects = self.readable_by_name(caller).await?;
        let current = current_project(&projects, remembered);
        Ok(ProjectSwitcher { projects, current })
    }

    async fn project_context(
        &self,
        caller: &Caller,
        project: &str,
    ) -> Result<ProjectContext, BusinessError> {
        self.context(caller, project, Need::Read).await
    }

    async fn write_context(
        &self,
        caller: &Caller,
        project: &str,
    ) -> Result<ProjectContext, BusinessError> {
        self.context(caller, project, Need::Write).await
    }

    async fn settings_context(
        &self,
        caller: &Caller,
        project: &str,
    ) -> Result<ProjectContext, BusinessError> {
        self.context(caller, project, Need::OwnerWrite).await
    }

    fn project_name(&self, project: &str) -> Result<ProjectName, BusinessError> {
        project_path(project)
    }

    async fn get_settings(
        &self,
        caller: &Caller,
        project: &str,
    ) -> Result<ProjectSettingsView, BusinessError> {
        let grant = self.check_read(caller, project, Need::Read).await?;
        self.settings_of(&grant.project).await
    }

    async fn update_settings(
        &self,
        caller: &Caller,
        project: &str,
        patch: &ProjectSettingsPatch,
    ) -> Result<ProjectSettingsView, BusinessError> {
        let name = project_path(project)?;
        let desc = new_desc(patch)?;
        let central = &*self.central;
        let clock = &*self.clock;
        let settings = &*self.settings;
        let audit_log = &*self.audit;
        let (name, desc) = (&name, &desc);
        TxRunner::<B, D>::new(&*self.source)
            .run(|mut tx| async move {
                let result = async {
                    let grant = central
                        .permission(clock)
                        .check_write::<B>(
                            &mut tx,
                            caller,
                            name,
                            Need::OwnerWrite,
                            LockModes::SHARED,
                        )
                        .await?;
                    let Some(mut current) = project_settings::get_locked::<B, S>(
                        settings,
                        &mut tx,
                        name,
                        &(),
                        LockMode::Exclusive,
                    )
                    .await?
                    else {
                        return Err(
                            internal("an active project has no project_settings row").into()
                        );
                    };
                    if let Some(desc) = desc {
                        let before = current.clone();
                        current.desc.clone_from(desc);
                        project_settings::update::<B, S>(settings, &mut tx, name, &current).await?;
                        // FR-AUD-015: project log only, `entityid` the central project id.
                        let mut audit = AuditWriter::for_caller(caller);
                        audit.project_modify(
                            ProjectAuditEntity::Project,
                            u32::from(grant.project.id.get()),
                            changes::project_settings(&before, &current),
                        );
                        audit
                            .finish(clock)?
                            .write_project::<B, A>(&mut tx, audit_log, name)
                            .await?;
                    }
                    Ok(settings_view(name, current))
                }
                .await;
                (tx, result)
            })
            .await
    }

    async fn new_project_form(&self, caller: &Caller) -> Result<(), BusinessError> {
        actor::admin_session::<B, R::Users>(self.central.users(), caller).await?;
        Ok(())
    }

    async fn create_project(
        &self,
        caller: &Caller,
        input: &NewProjectInput,
    ) -> Result<ReadableProject, BusinessError> {
        actor::admin_session::<B, R::Users>(self.central.users(), caller).await?;
        let (name, owners) = new_project(input)?;
        // The three steps of data-integrity-and-concurrency.md, Project provisioning. A failure
        // after step 1 leaves the project in `provisioning`, which the startup recovery rolls
        // back.
        let id = self.reserve(caller, &name, &owners).await?;
        self.provisioner
            .create(&name, self.clock.now().to_whole_seconds())
            .await
            .map_err(|e| {
                tracing::error!(project = name.as_str(), error = %e, "project provisioning failed");
                map_data_error(e, None)
            })?;
        let project = self.activate(caller, id, &owners).await?;
        Ok(ReadableProject {
            name: project.name().clone(),
            role: owners.contains(&caller.user()).then_some(Role::Owner),
        })
    }

    async fn delete_project(&self, caller: &Caller, project: &str) -> Result<(), BusinessError> {
        actor::admin_session::<B, R::Users>(self.central.users(), caller).await?;
        let name = project_path(project)?;
        // The three steps of data-integrity-and-concurrency.md, Project deletion. A failure
        // after step 1 leaves the project in `deleting`, which the startup recovery completes.
        let id = self.start_deletion(caller, &name).await?;
        let provisioner = &*self.provisioner;
        let dropped = async {
            provisioner.revoke_grants(&name).await?;
            provisioner.drop_database(&name).await
        }
        .await;
        dropped.map_err(|e| {
            tracing::error!(project = name.as_str(), error = %e, "project database drop failed");
            map_data_error(e, None)
        })?;
        self.finish_deletion(id).await
    }
}
