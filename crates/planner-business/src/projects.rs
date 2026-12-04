//! The Projects unit: the project list, the project context, the project settings, and the
//! creation and deletion of projects (layered-architecture.md, Business units;
//! multi-project.md; business-outputs.md, Caller and projects).

use std::collections::{BTreeMap, BTreeSet};
use std::marker::PhantomData;
use std::sync::Arc;

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{
    NewProjectInput, PageInput, ProjectContext, ProjectSettingsPatch, ProjectSwitcher,
    ReadableProject, ResultPage,
};
use planner_business_contracts::error::{BusinessError, Code, FieldCode};
use planner_business_contracts::services::projects::IProjectService;
use planner_data::backend::IDataBackend;
use planner_data::page::{LockMode, Order, PageRequest};
use planner_data::provisioner::IProjectProvisioner;
use planner_data::repositories::{
    IProjectAuditLogRepository, IProjectRoleRepository, IProjectSettingsRepository,
    ProjectRoleFilter,
};
use planner_data::source::IDataSource;
use planner_domain::entities::{NewProject, NewProjectRole, Project, ProjectSettings, User};
use planner_domain::enums::{
    AuditAction, PlatformAuditEntity, ProjectAuditEntity, ProjectState, Role,
};
use planner_domain::ids::{ProjectId, UserId};
use planner_domain::values::{LongText, ProjectName, optional_text};

use crate::internal::actor;
use crate::internal::audit_writer::AuditWriter;
use crate::internal::calls;
use crate::internal::clock::IClock;
use crate::internal::input::{Fields, MAX_LIMIT, name_page_request, project_path};
use crate::internal::permission::{
    CallerKind, LockModes, Need, PermissionGrant, effective_permission,
};
use crate::internal::plumbing::central::{project_roles, projects, users};
use crate::internal::plumbing::project::project_settings;
use crate::internal::refusal::{
    conflict, from_check, from_op, internal, project_not_found, require_session,
};
use crate::internal::repositories::ICentralRepositories;
use crate::internal::tx_runner::{TxRunner, map_data_error};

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
                        .finish(clock)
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
    /// `projects` row, state `deleting`, and the central entries `delete` `project`, `delete`
    /// `role` per role and `modify` `token` per token with a grant on the project (FR-AUD-013,
    /// FR-AUD-014). Returns the project id.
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
                    // Grants are fixed at issue and removed only by this deletion, which holds
                    // X on the `projects` row (data-integrity-and-concurrency.md). Read with a
                    // locking read: the snapshot opened by the name lookup predates the wait
                    // for that lock, during which a token issue may commit a grant (L7).
                    let tokens = calls::lock_tokens_on_project::<B, R::TokenGrants>(
                        central.token_grants(),
                        &mut tx,
                        project.id,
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
                    for token in &tokens {
                        audit.central(AuditAction::Modify, PlatformAuditEntity::Token, token.get());
                    }
                    audit
                        .finish(clock)
                        .write_central::<B, R::AuditLog>(&mut tx, central.audit_log())
                        .await?;
                    Ok(project.id)
                }
                .await;
                (tx, result)
            })
            .await
    }

    /// Step 3 of the deletion: deletes the `projects` row; the foreign keys cascade its roles
    /// and token grants (FR-AUTH-020).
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

/// Every role of `user`, by project (a user holds at most one role per project,
/// `uq_project_roles`).
pub(crate) async fn roles_of_user<B, P>(
    repository: &P,
    user: UserId,
) -> Result<BTreeMap<ProjectId, Role>, BusinessError>
where
    B: IDataBackend,
    P: IProjectRoleRepository<B> + Sync,
{
    let filter = ProjectRoleFilter {
        project: None,
        user: Some(user),
    };
    let mut roles = BTreeMap::new();
    let mut after = None;
    loop {
        let page = project_roles::list::<B, P>(
            repository,
            None,
            &filter,
            &PageRequest {
                after,
                limit: MAX_LIMIT,
                order: Order::Asc,
            },
        )
        .await
        .map_err(from_op)?;
        roles.extend(page.items.iter().map(|r| (r.project(), r.role)));
        match page.next {
            Some(next) => after = Some(next),
            None => break,
        }
    }
    Ok(roles)
}

/// Every active project `caller` can read, with the caller's role, in ascending id
/// (security.md, Authorisation): for an administrator every project, otherwise those where
/// the caller holds a role; for a token, further limited to its grants (FR-PRJ-001,
/// FR-ACC-006, FR-ACC-007, FR-AUTH-008, FR-AUTH-022). `user` is the caller's `users` row.
pub(crate) async fn readable_projects<B, R>(
    central: &R,
    caller: &Caller,
    user: &User,
) -> Result<Vec<(Project, Option<Role>)>, BusinessError>
where
    B: IDataBackend,
    R: ICentralRepositories<B>,
{
    let roles = roles_of_user::<B, R::ProjectRoles>(central.project_roles(), user.id).await?;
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
                CallerKind::Token {
                    grant: caller
                        .grants()
                        .iter()
                        .find(|g| g.project == project.id)
                        .map(|g| g.level),
                }
            };
            effective_permission(kind, user.is_admin(), role)
                .can_read()
                .then_some((project, role))
        })
        .collect())
}

/// Sorts `projects` by project name, ascending, by code point: `str` orders by byte values,
/// which for the ASCII names of FR-PRJ-005 is code point order; names are unique (FR-PRJ-006),
/// so there is no tie (FR-PRJ-011; business-outputs.md, Caller and projects).
pub(crate) fn sort_by_name(projects: &mut [ReadableProject]) {
    projects.sort_unstable_by(|a, b| a.name.as_str().cmp(b.name.as_str()));
}

/// One page of `projects`, which are sorted by name, after the name cursor of `request`
/// (web-api.md Project listing): the names after `after` (before it with `desc`, in
/// descending order), at most `limit`; `next` is the last name of a full page.
pub(crate) fn name_page(
    projects: Vec<ReadableProject>,
    request: &PageRequest<ProjectName>,
) -> ResultPage<ReadableProject, ProjectName> {
    let limit = usize::from(request.limit);
    let after = request.after.as_ref().map(ProjectName::as_str);
    let items: Vec<ReadableProject> = match request.order {
        Order::Asc => projects
            .into_iter()
            .filter(|p| after.is_none_or(|after| p.name.as_str() > after))
            .take(limit)
            .collect(),
        Order::Desc => projects
            .into_iter()
            .rev()
            .filter(|p| after.is_none_or(|after| p.name.as_str() < after))
            .take(limit)
            .collect(),
    };
    let next = (items.len() == limit)
        .then(|| items.last().map(|p| p.name.clone()))
        .flatten();
    ResultPage { items, next }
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
        Some(user) if user.is_deactivated() => Err(crate::access::user_deactivated()),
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
    for id in &input.owners {
        match UserId::new(*id) {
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
        page: &PageInput<String>,
    ) -> Result<ResultPage<ReadableProject, ProjectName>, BusinessError> {
        let request = name_page_request(page)?;
        let readable = self.readable_by_name(caller).await?;
        Ok(name_page(readable, &request))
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

    async fn get_settings(
        &self,
        caller: &Caller,
        project: &str,
    ) -> Result<ProjectSettings, BusinessError> {
        let grant = self.check_read(caller, project, Need::Read).await?;
        project_settings::get::<B, S>(&*self.settings, None, grant.project.name(), &())
            .await
            .map_err(from_op)?
            .ok_or_else(|| internal("an active project has no project_settings row"))
    }

    async fn update_settings(
        &self,
        caller: &Caller,
        project: &str,
        patch: &ProjectSettingsPatch,
    ) -> Result<ProjectSettings, BusinessError> {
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
                        current.desc.clone_from(desc);
                        project_settings::update::<B, S>(settings, &mut tx, name, &current).await?;
                        // FR-AUD-015: project log only, `entityid` the central project id.
                        let mut audit = AuditWriter::for_caller(caller);
                        audit.project(
                            AuditAction::Modify,
                            ProjectAuditEntity::Project,
                            u32::from(grant.project.id.get()),
                        );
                        audit
                            .finish(clock)
                            .write_project::<B, A>(&mut tx, audit_log, name)
                            .await?;
                    }
                    Ok(current)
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
            .create(&name, self.clock.now())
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
