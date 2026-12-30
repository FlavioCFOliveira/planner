//! Fakes of the repositories of the central database `planner`.

use planner_data::capabilities::{
    CentralScope, ICreateRepository, IDeleteRepository, IRepository, IUpdateRepository,
};
use planner_data::error::DataError;
use planner_data::page::LockMode;
use planner_data::page::{Page, PageRequest};
use planner_data::query::{AuditQuery, AuditSearch, NameSearch};
use planner_data::repositories::{
    ActionCounts, AuditPage, AuthCodeFilter, CentralAuditLogFilter, IAuthCodeRepository,
    ICentralAuditLogRepository, IProjectRepository, IProjectRoleRepository,
    IRefreshCredentialRepository, ISessionRepository, ITokenRepository, IUserRepository,
    MemberCounts, MemberFilter, ProjectFilter, ProjectListFilter, ProjectRoleFilter,
    RefreshCredentialFilter, SessionFilter, TokenFilter, UserCounts, UserFilter, UserFound,
    UserListFilter, UserSearch,
};
use planner_domain::entities::{
    AuditEntry, AuthCode, NewAuditEntry, NewAuthCode, NewProject, NewProjectRole,
    NewRefreshCredential, NewToken, NewUser, Project, ProjectRole, RefreshCredential, Session,
    Token, User,
};
use planner_domain::enums::{
    AuditAction, PlatformAuditEntity, ProjectState, Role, TokenKind, UserState,
};
use planner_domain::ids::{
    AuditEntryId, ProjectId, ProjectRoleId, RefreshCredentialId, TokenId, UserId,
};
use planner_domain::time::UtcDateTime;
use planner_domain::values::{
    CliDeviceId, CredentialHash, IdpSubject, Name200, PhotoKey, ProjectName, SessionIdHash,
};

use super::project::finds;
use super::state::{State, require, small, unique};
use super::view::{View, check_limit, impl_read, page_of};
use super::{FakeBackend, FakeData, Faults, Tx, fake_common};

// --- users -----------------------------------------------------------------------------------

/// Fake of [`IUserRepository`] (`planner`.`users`).
#[derive(Debug, Clone)]
pub struct FakeUserRepository {
    data: FakeData,
    faults: Faults,
}

fake_common!(FakeUserRepository);

impl IRepository for FakeUserRepository {
    type Scope = CentralScope;
    type Id = UserId;
    type Entity = User;
    type Filter = UserFilter;
}

impl View for FakeUserRepository {
    type Key = UserId;
    const TABLE: &'static str = "users";

    fn key(id: &UserId) -> UserId {
        *id
    }

    fn rows(state: &State, _: &CentralScope) -> Result<Vec<(UserId, User)>, DataError> {
        Ok(clone_rows(&state.central.users.rows))
    }

    fn matches(_: &State, _: &CentralScope, _: &User, _: &UserFilter) -> bool {
        true
    }
}

impl_read!(FakeUserRepository);

impl ICreateRepository<FakeBackend> for FakeUserRepository {
    type New = NewUser;

    async fn create(
        &self,
        tx: Option<&mut Tx<'_>>,
        _: &CentralScope,
        new: &NewUser,
    ) -> Result<UserId, DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            let users = &mut state.central.users;
            if users.rows.values().any(|u| u.idp() == new.idp()) {
                return Err(unique("uq_users_idp_subject"));
            }
            let id = users.next_id(UserId::new)?;
            users.rows.insert(
                id,
                User::restore(
                    id,
                    new.idp().clone(),
                    new.name().map(str::to_owned),
                    new.email().map(str::to_owned),
                    new.displayname().cloned(),
                    new.photo(),
                    new.is_admin(),
                    new.is_deactivated(),
                ),
            );
            Ok(id)
        })
    }
}

impl IUpdateRepository<FakeBackend> for FakeUserRepository {
    async fn update(
        &self,
        tx: Option<&mut Tx<'_>>,
        _: &CentralScope,
        entity: &User,
    ) -> Result<bool, DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            let Some(stored) = state.central.users.rows.get_mut(&entity.id) else {
                return Ok(false);
            };
            // Mutable: name, email, displayname, photo_key, is_admin, is_deactivated (R6).
            *stored = User::restore(
                entity.id,
                stored.idp().clone(),
                entity.name().map(str::to_owned),
                entity.email().map(str::to_owned),
                entity.displayname.clone(),
                entity.photo,
                entity.is_admin(),
                entity.is_deactivated(),
            );
            Ok(true)
        })
    }
}

impl IUserRepository<FakeBackend> for FakeUserRepository {
    async fn find_by_idp_subject(
        &self,
        tx: Option<&mut Tx<'_>>,
        subject: &IdpSubject,
    ) -> Result<Option<User>, DataError> {
        self.faults.check()?;
        self.data.read(tx, |state| {
            Ok(state
                .central
                .users
                .rows
                .values()
                .find(|u| u.idp() == subject)
                .cloned())
        })
    }

    async fn lock_admins(&self, tx: &mut Tx<'_>, _: LockMode) -> Result<Vec<User>, DataError> {
        self.faults.check()?;
        self.data.read(Some(tx), |state| {
            Ok(state
                .central
                .users
                .rows
                .values()
                .filter(|u| u.is_admin())
                .cloned()
                .collect())
        })
    }

    async fn search_by_display_name(
        &self,
        tx: Option<&mut Tx<'_>>,
        search: &UserSearch<'_>,
    ) -> Result<Vec<UserFound>, DataError> {
        self.faults.check()?;
        check_limit(Self::TABLE, search.limit)?;
        let term = search.term.to_lowercase();
        self.data.read(tx, |state| {
            let contains =
                |value: Option<&str>| value.is_some_and(|v| v.to_lowercase().contains(&term));
            let mut hits: Vec<(String, UserFound)> = state
                .central
                .users
                .rows
                .values()
                .filter(|u| !search.active_only || !u.is_deactivated())
                .filter(|u| {
                    contains(u.name())
                        || contains(u.displayname.as_ref().map(Name200::as_str))
                        || contains(u.email())
                })
                .map(|u| {
                    let found = UserFound {
                        id: u.id,
                        name: u.name().map(str::to_owned),
                        displayname: u.displayname.as_ref().map(|d| d.as_str().to_owned()),
                    };
                    // A user without a name sorts by the caller's text and the id (web-api.md
                    // User search; FR-ACC-020, FR-IDN-030), lower-cased like the other keys.
                    let order = found
                        .displayname
                        .clone()
                        .or_else(|| found.name.clone())
                        .unwrap_or_else(|| format!("{}{}", search.nameless_prefix, u.id.get()))
                        .to_lowercase();
                    (order, found)
                })
                .collect();
            hits.sort_by(|a, b| (&a.0, a.1.id).cmp(&(&b.0, b.1.id)));
            Ok(hits
                .into_iter()
                .take(usize::from(search.limit))
                .map(|(_, found)| found)
                .collect())
        })
    }

    async fn list_by_display_name(
        &self,
        tx: Option<&mut Tx<'_>>,
        filter: &UserListFilter,
        nameless_prefix: &str,
        page: &PageRequest,
    ) -> Result<Page<User>, DataError> {
        self.faults.check()?;
        check_limit(Self::TABLE, page.limit)?;
        self.data.read(tx, |state| {
            let mut found: Vec<User> = listed_users(state, filter).cloned().collect();
            found.sort_by_cached_key(|user| (display_order(user, nameless_prefix), user.id));
            Ok(page_of(found, page))
        })
    }

    async fn count_by_state(
        &self,
        tx: Option<&mut Tx<'_>>,
        filter: &UserListFilter,
    ) -> Result<UserCounts, DataError> {
        self.faults.check()?;
        self.data.read(tx, |state| {
            let mut counts = UserCounts::default();
            for user in listed_users(state, filter) {
                match user.state() {
                    UserState::Active => counts.active += 1,
                    UserState::Deactivated => counts.deactivated += 1,
                }
            }
            Ok(counts)
        })
    }

    async fn ids_by_display_name(
        &self,
        tx: Option<&mut Tx<'_>>,
        text: &str,
    ) -> Result<Vec<UserId>, DataError> {
        self.faults.check()?;
        let text = folded(text);
        self.data.read(tx, |state| {
            Ok(state
                .central
                .users
                .rows
                .values()
                .filter(|user| display(user).is_some_and(|name| folded(name).contains(&text)))
                .map(|user| user.id)
                .collect())
        })
    }

    async fn list_active_emails(
        &self,
        tx: Option<&mut Tx<'_>>,
    ) -> Result<Vec<(UserId, String)>, DataError> {
        self.faults.check()?;
        // The rows are keyed by id, so the values come in ascending id.
        self.data.read(tx, |state| {
            Ok(state
                .central
                .users
                .rows
                .values()
                .filter(|u| !u.is_deactivated())
                .filter_map(|u| u.email().map(|email| (u.id, email.to_owned())))
                .collect())
        })
    }

    async fn list_by_ids(
        &self,
        tx: Option<&mut Tx<'_>>,
        ids: &[UserId],
    ) -> Result<Vec<User>, DataError> {
        self.faults.check()?;
        self.data.read(tx, |state| {
            Ok(state
                .central
                .users
                .rows
                .values()
                .filter(|u| ids.contains(&u.id))
                .cloned()
                .collect())
        })
    }

    async fn list_photo_keys(&self, tx: Option<&mut Tx<'_>>) -> Result<Vec<PhotoKey>, DataError> {
        self.faults.check()?;
        self.data.read(tx, |state| {
            Ok(state
                .central
                .users
                .rows
                .values()
                .filter_map(|u| u.photo)
                .collect())
        })
    }
}

// --- projects --------------------------------------------------------------------------------

/// Fake of [`IProjectRepository`] (`planner`.`projects`). Deleting a project deletes its roles
/// (`ON DELETE CASCADE`); its project database is the provisioner's.
#[derive(Debug, Clone)]
pub struct FakeProjectRepository {
    data: FakeData,
    faults: Faults,
}

fake_common!(FakeProjectRepository);

impl IRepository for FakeProjectRepository {
    type Scope = CentralScope;
    type Id = ProjectId;
    type Entity = Project;
    type Filter = ProjectFilter;
}

impl View for FakeProjectRepository {
    type Key = ProjectId;
    const TABLE: &'static str = "projects";

    fn key(id: &ProjectId) -> ProjectId {
        *id
    }

    fn rows(state: &State, _: &CentralScope) -> Result<Vec<(ProjectId, Project)>, DataError> {
        Ok(clone_rows(&state.central.projects.rows))
    }

    fn matches(_: &State, _: &CentralScope, project: &Project, filter: &ProjectFilter) -> bool {
        filter.state.is_none_or(|s| project.state() == s)
    }
}

impl_read!(FakeProjectRepository);

impl ICreateRepository<FakeBackend> for FakeProjectRepository {
    type New = NewProject;

    async fn create(
        &self,
        tx: Option<&mut Tx<'_>>,
        _: &CentralScope,
        new: &NewProject,
    ) -> Result<ProjectId, DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            let projects = &mut state.central.projects;
            if projects.rows.values().any(|p| p.name() == new.name()) {
                return Err(unique("uq_projects_name"));
            }
            let id = projects.next_id(|n| small(n).map(ProjectId::new))?;
            projects
                .rows
                .insert(id, Project::restore(id, new.name().clone(), new.state()));
            Ok(id)
        })
    }
}

impl IUpdateRepository<FakeBackend> for FakeProjectRepository {
    async fn update(
        &self,
        tx: Option<&mut Tx<'_>>,
        _: &CentralScope,
        entity: &Project,
    ) -> Result<bool, DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            let Some(stored) = state.central.projects.rows.get_mut(&entity.id) else {
                return Ok(false);
            };
            // Mutable: state (R6).
            *stored = Project::restore(entity.id, stored.name().clone(), entity.state());
            Ok(true)
        })
    }
}

impl IDeleteRepository<FakeBackend> for FakeProjectRepository {
    async fn delete(
        &self,
        tx: Option<&mut Tx<'_>>,
        _: &CentralScope,
        id: &ProjectId,
    ) -> Result<bool, DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            let central = &mut state.central;
            if central.projects.rows.remove(id).is_none() {
                return Ok(false);
            }
            central.project_roles.rows.retain(|_, r| r.project() != *id);
            Ok(true)
        })
    }
}

impl IProjectRepository<FakeBackend> for FakeProjectRepository {
    async fn find_by_name(
        &self,
        tx: Option<&mut Tx<'_>>,
        name: &ProjectName,
    ) -> Result<Option<Project>, DataError> {
        self.faults.check()?;
        self.data.read(tx, |state| {
            Ok(state
                .central
                .projects
                .rows
                .values()
                .find(|p| p.name() == name)
                .cloned())
        })
    }

    async fn lock_if_free(&self, tx: &mut Tx<'_>, id: ProjectId) -> Result<bool, DataError> {
        // The fakes do not model locks: the row is always free.
        self.faults.check()?;
        self.data.read(Some(tx), |state| {
            Ok(state.central.projects.rows.contains_key(&id))
        })
    }

    async fn list_by_name(
        &self,
        tx: Option<&mut Tx<'_>>,
        filter: &ProjectListFilter,
        page: &PageRequest,
    ) -> Result<Page<Project>, DataError> {
        self.faults.check()?;
        check_limit(Self::TABLE, page.limit)?;
        self.data.read(tx, |state| {
            let mut found: Vec<Project> = state
                .central
                .projects
                .rows
                .values()
                .filter(|p| filter.state.is_none_or(|wanted| p.state() == wanted))
                .filter(|p| finds(filter.search.as_ref(), &p.id, p.name().as_str()))
                .cloned()
                .collect();
            found.sort_by(|a, b| a.name().as_str().cmp(b.name().as_str()));
            Ok(page_of(found, page))
        })
    }

    async fn list_by_state(
        &self,
        tx: Option<&mut Tx<'_>>,
        project_state: ProjectState,
    ) -> Result<Vec<Project>, DataError> {
        self.faults.check()?;
        self.data.read(tx, |state| {
            Ok(state
                .central
                .projects
                .rows
                .values()
                .filter(|p| p.state() == project_state)
                .cloned()
                .collect())
        })
    }
}

// --- project_roles ---------------------------------------------------------------------------

/// Fake of [`IProjectRoleRepository`] (`planner`.`project_roles`).
#[derive(Debug, Clone)]
pub struct FakeProjectRoleRepository {
    data: FakeData,
    faults: Faults,
}

fake_common!(FakeProjectRoleRepository);

impl IRepository for FakeProjectRoleRepository {
    type Scope = CentralScope;
    type Id = ProjectRoleId;
    type Entity = ProjectRole;
    type Filter = ProjectRoleFilter;
}

impl View for FakeProjectRoleRepository {
    type Key = ProjectRoleId;
    const TABLE: &'static str = "project_roles";

    fn key(id: &ProjectRoleId) -> ProjectRoleId {
        *id
    }

    fn rows(
        state: &State,
        _: &CentralScope,
    ) -> Result<Vec<(ProjectRoleId, ProjectRole)>, DataError> {
        Ok(clone_rows(&state.central.project_roles.rows))
    }

    fn matches(
        _: &State,
        _: &CentralScope,
        role: &ProjectRole,
        filter: &ProjectRoleFilter,
    ) -> bool {
        filter.project.is_none_or(|p| role.project() == p)
            && filter.user.is_none_or(|u| role.user() == u)
    }
}

impl_read!(FakeProjectRoleRepository);

/// The role of `user` in `project`.
fn role_of(state: &State, project: ProjectId, user: UserId) -> Option<ProjectRole> {
    state
        .central
        .project_roles
        .rows
        .values()
        .find(|r| r.project() == project && r.user() == user)
        .copied()
}

impl ICreateRepository<FakeBackend> for FakeProjectRoleRepository {
    type New = NewProjectRole;

    async fn create(
        &self,
        tx: Option<&mut Tx<'_>>,
        _: &CentralScope,
        new: &NewProjectRole,
    ) -> Result<ProjectRoleId, DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            if role_of(state, new.project(), new.user()).is_some() {
                return Err(unique("uq_project_roles"));
            }
            let central = &mut state.central;
            require(
                central.projects.rows.contains_key(&new.project()),
                "fk_project_roles_project",
            )?;
            require(
                central.users.rows.contains_key(&new.user()),
                "fk_project_roles_user",
            )?;
            let id = central.project_roles.next_id(ProjectRoleId::new)?;
            central.project_roles.rows.insert(
                id,
                ProjectRole::restore(id, new.project(), new.user(), new.role()),
            );
            Ok(id)
        })
    }
}

impl IUpdateRepository<FakeBackend> for FakeProjectRoleRepository {
    async fn update(
        &self,
        tx: Option<&mut Tx<'_>>,
        _: &CentralScope,
        entity: &ProjectRole,
    ) -> Result<bool, DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            let Some(stored) = state.central.project_roles.rows.get_mut(&entity.id) else {
                return Ok(false);
            };
            // Mutable: role (R6).
            stored.role = entity.role;
            Ok(true)
        })
    }
}

impl IDeleteRepository<FakeBackend> for FakeProjectRoleRepository {
    async fn delete(
        &self,
        tx: Option<&mut Tx<'_>>,
        _: &CentralScope,
        id: &ProjectRoleId,
    ) -> Result<bool, DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            Ok(state.central.project_roles.rows.remove(id).is_some())
        })
    }
}

/// `text` in lower case and without the accents of Portuguese, for the search and the order of the
/// members (BR-ACC-004, FR-ACC-028).
/// The MariaDB collation `utf8mb4_uca1400_ai_ci` ignores every other diacritic too; the fake covers
/// the examples.
fn folded(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' => 'a',
            'é' | 'ê' => 'e',
            'í' => 'i',
            'ó' | 'ô' | 'õ' => 'o',
            'ú' => 'u',
            'ç' => 'c',
            other => other,
        })
        .collect()
}

/// The name to display of `user`, `None` without one.
fn display(user: &User) -> Option<&str> {
    let displayname = user.displayname.as_ref().map(Name200::as_str);
    displayname.or(user.name())
}

/// The text that orders `user` in a list by name to display: `nameless_prefix` and the id without a
/// name, folded.
fn display_order(user: &User, nameless_prefix: &str) -> String {
    display(user).map_or_else(
        || folded(&format!("{nameless_prefix}{}", user.id.get())),
        folded,
    )
}

/// Whether `search` finds `user`: by id, by name to display or by email (BR-ACC-004).
fn finds_user(search: Option<&NameSearch<UserId>>, user: &User) -> bool {
    match search {
        None => true,
        Some(NameSearch::Id(id)) => *id == user.id,
        Some(NameSearch::Nothing) => false,
        Some(NameSearch::Name(text)) => {
            let text = folded(text);
            [display(user), user.email()]
                .into_iter()
                .flatten()
                .any(|own| folded(own).contains(&text))
        }
    }
}

/// The users matching `filter`, in ascending id.
fn listed_users<'a>(
    state: &'a State,
    filter: &'a UserListFilter,
) -> impl Iterator<Item = &'a User> {
    state
        .central
        .users
        .rows
        .values()
        .filter(|user| filter.state.is_none_or(|wanted| user.state() == wanted))
        .filter(|user| finds_user(filter.search.as_ref(), user))
}

/// The roles of the members matching `filter`, in ascending id.
fn members(state: &State, filter: &MemberFilter) -> Vec<ProjectRole> {
    let users = &state.central.users.rows;
    let finds = |user: UserId| match users.get(&user) {
        Some(user) => finds_user(filter.search.as_ref(), user),
        None => filter.search.is_none(),
    };
    let roles = state.central.project_roles.rows.values();
    roles
        .filter(|role| role.project() == filter.project)
        .filter(|role| filter.role.is_none_or(|wanted| role.role == wanted))
        .filter(|role| finds(role.user()))
        .copied()
        .collect()
}

impl IProjectRoleRepository<FakeBackend> for FakeProjectRoleRepository {
    async fn find_by_project_user(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: ProjectId,
        user: UserId,
    ) -> Result<Option<ProjectRole>, DataError> {
        self.faults.check()?;
        self.data
            .read(tx, |state| Ok(role_of(state, project, user)))
    }

    async fn lock_by_project_user(
        &self,
        tx: &mut Tx<'_>,
        project: ProjectId,
        user: UserId,
        _: LockMode,
    ) -> Result<Option<ProjectRole>, DataError> {
        self.faults.check()?;
        self.data
            .read(Some(tx), |state| Ok(role_of(state, project, user)))
    }

    async fn list_owners(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: ProjectId,
    ) -> Result<Vec<UserId>, DataError> {
        self.faults.check()?;
        self.data.read(tx, |state| {
            let mut owners: Vec<UserId> = state
                .central
                .project_roles
                .rows
                .values()
                .filter(|r| r.project() == project && r.role == Role::Owner)
                .map(ProjectRole::user)
                .collect();
            owners.sort_unstable();
            Ok(owners)
        })
    }

    async fn list_members(
        &self,
        tx: Option<&mut Tx<'_>>,
        filter: &MemberFilter,
        nameless_prefix: &str,
        page: &PageRequest,
    ) -> Result<Page<ProjectRole>, DataError> {
        self.faults.check()?;
        check_limit(Self::TABLE, page.limit)?;
        self.data.read(tx, |state| {
            let mut found: Vec<(String, ProjectRole)> = members(state, filter)
                .into_iter()
                .map(|role| {
                    let user = state.central.users.rows.get(&role.user());
                    let order = user.map_or_else(
                        || folded(&format!("{nameless_prefix}{}", role.user().get())),
                        |user| display_order(user, nameless_prefix),
                    );
                    (order, role)
                })
                .collect();
            found.sort_by(|a, b| (&a.0, a.1.user()).cmp(&(&b.0, b.1.user())));
            let roles = found.into_iter().map(|(_, role)| role).collect();
            Ok(page_of(roles, page))
        })
    }

    async fn count_members(
        &self,
        tx: Option<&mut Tx<'_>>,
        filter: &MemberFilter,
    ) -> Result<MemberCounts, DataError> {
        self.faults.check()?;
        self.data.read(tx, |state| {
            let mut counts = MemberCounts::default();
            for role in members(state, filter) {
                match role.role {
                    Role::Owner => counts.owner += 1,
                    Role::Member => counts.member += 1,
                    Role::Viewer => counts.viewer += 1,
                }
            }
            Ok(counts)
        })
    }

    async fn count_members_of(
        &self,
        tx: Option<&mut Tx<'_>>,
        projects: &[ProjectId],
    ) -> Result<Vec<(ProjectId, u32)>, DataError> {
        self.faults.check()?;
        self.data.read(tx, |state| {
            let mut counts = std::collections::BTreeMap::new();
            for role in state.central.project_roles.rows.values() {
                if projects.contains(&role.project()) {
                    *counts.entry(role.project()).or_insert(0) += 1;
                }
            }
            Ok(counts.into_iter().collect())
        })
    }

    async fn list_owners_of(
        &self,
        tx: Option<&mut Tx<'_>>,
        projects: &[ProjectId],
    ) -> Result<Vec<(ProjectId, UserId)>, DataError> {
        self.faults.check()?;
        self.data.read(tx, |state| {
            let mut owners: Vec<(ProjectId, UserId)> = state
                .central
                .project_roles
                .rows
                .values()
                .filter(|r| r.role == Role::Owner && projects.contains(&r.project()))
                .map(|r| (r.project(), r.user()))
                .collect();
            owners.sort_unstable();
            Ok(owners)
        })
    }

    async fn list_owned_projects(
        &self,
        tx: Option<&mut Tx<'_>>,
        user: UserId,
    ) -> Result<Vec<ProjectId>, DataError> {
        self.faults.check()?;
        self.data.read(tx, |state| {
            let mut projects: Vec<ProjectId> = state
                .central
                .project_roles
                .rows
                .values()
                .filter(|r| r.user() == user && r.role == Role::Owner)
                .map(ProjectRole::project)
                .collect();
            projects.sort_unstable();
            Ok(projects)
        })
    }

    async fn delete_all_of_user(
        &self,
        tx: Option<&mut Tx<'_>>,
        user: UserId,
    ) -> Result<u64, DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            let roles = &mut state.central.project_roles.rows;
            let before = roles.len();
            roles.retain(|_, r| r.user() != user);
            Ok(count(before - roles.len()))
        })
    }
}

// --- tokens ----------------------------------------------------------------------------------

/// Fake of [`ITokenRepository`] (`planner`.`tokens`). A token carries no grant (D29).
#[derive(Debug, Clone)]
pub struct FakeTokenRepository {
    data: FakeData,
    faults: Faults,
}

fake_common!(FakeTokenRepository);

impl IRepository for FakeTokenRepository {
    type Scope = CentralScope;
    type Id = TokenId;
    type Entity = Token;
    type Filter = TokenFilter;
}

impl View for FakeTokenRepository {
    type Key = TokenId;
    const TABLE: &'static str = "tokens";

    fn key(id: &TokenId) -> TokenId {
        *id
    }

    fn rows(state: &State, _: &CentralScope) -> Result<Vec<(TokenId, Token)>, DataError> {
        Ok(clone_rows(&state.central.tokens.rows))
    }

    fn matches(_: &State, _: &CentralScope, token: &Token, filter: &TokenFilter) -> bool {
        filter.user.is_none_or(|u| token.user() == u)
    }
}

impl_read!(FakeTokenRepository);

impl ICreateRepository<FakeBackend> for FakeTokenRepository {
    type New = NewToken;

    async fn create(
        &self,
        tx: Option<&mut Tx<'_>>,
        _: &CentralScope,
        new: &NewToken,
    ) -> Result<TokenId, DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            let central = &mut state.central;
            if central
                .tokens
                .rows
                .values()
                .any(|t| t.access_hash() == new.access_hash())
            {
                return Err(unique("uq_tokens_access_hash"));
            }
            require(
                central.users.rows.contains_key(&new.user()),
                "fk_tokens_user",
            )?;
            let id = central.tokens.next_id(TokenId::new)?;
            central.tokens.rows.insert(
                id,
                Token::restore(
                    id,
                    new.user(),
                    new.kind(),
                    new.deviceid().clone(),
                    *new.access_hash(),
                    new.access_expiresdt(),
                    new.issueddt(),
                    new.refresheddt(),
                    new.expiresdt(),
                    new.revoked(),
                ),
            );
            Ok(id)
        })
    }
}

impl IUpdateRepository<FakeBackend> for FakeTokenRepository {
    async fn update(
        &self,
        tx: Option<&mut Tx<'_>>,
        _: &CentralScope,
        entity: &Token,
    ) -> Result<bool, DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            let central = &mut state.central;
            if central
                .tokens
                .rows
                .values()
                .any(|t| t.id != entity.id && t.access_hash() == entity.access_hash())
            {
                return Err(unique("uq_tokens_access_hash"));
            }
            let Some(stored) = central.tokens.rows.get_mut(&entity.id) else {
                return Ok(false);
            };
            // Mutable: access_hash, access_expiresdt, refresheddt, expiresdt, revoked (R6).
            *stored = Token::restore(
                stored.id,
                stored.user(),
                stored.kind(),
                stored.deviceid().clone(),
                *entity.access_hash(),
                entity.access_expiresdt(),
                stored.issueddt(),
                entity.refresheddt(),
                entity.expiresdt(),
                entity.revoked(),
            );
            Ok(true)
        })
    }
}

/// `token` revoked.
fn token_revoked(token: &Token) -> Token {
    let mut revoked = token.clone();
    // A revoked token is left as it is; the callers filter on `revoked()` first.
    let _ = revoked.revoke();
    revoked
}

/// The view of the active tokens of one user at one instant, for the token list.
struct ActiveTokensOf {
    user: UserId,
    now: UtcDateTime,
}

impl IRepository for ActiveTokensOf {
    type Scope = ActiveTokensOf;
    type Id = TokenId;
    type Entity = Token;
    type Filter = ();
}

impl View for ActiveTokensOf {
    type Key = TokenId;
    const TABLE: &'static str = "tokens";

    fn key(id: &TokenId) -> TokenId {
        *id
    }

    fn rows(state: &State, scope: &ActiveTokensOf) -> Result<Vec<(TokenId, Token)>, DataError> {
        Ok(state
            .central
            .tokens
            .rows
            .iter()
            .filter(|(_, t)| t.user() == scope.user && t.is_active(scope.now))
            .map(|(id, t)| (*id, t.clone()))
            .collect())
    }

    fn matches(_: &State, _: &ActiveTokensOf, _: &Token, (): &()) -> bool {
        true
    }
}

impl ITokenRepository<FakeBackend> for FakeTokenRepository {
    async fn find_by_access_hash(
        &self,
        tx: Option<&mut Tx<'_>>,
        access_hash: &CredentialHash,
    ) -> Result<Option<Token>, DataError> {
        self.faults.check()?;
        self.data.read(tx, |state| {
            Ok(state
                .central
                .tokens
                .rows
                .values()
                .find(|t| t.access_hash() == access_hash)
                .cloned())
        })
    }

    async fn list_active_of_user(
        &self,
        tx: Option<&mut Tx<'_>>,
        user: UserId,
        now: UtcDateTime,
        page: &PageRequest,
    ) -> Result<Page<Token>, DataError> {
        self.faults.check()?;
        self.data.read(tx, |state| {
            super::view::list::<ActiveTokensOf>(state, &ActiveTokensOf { user, now }, &(), page)
        })
    }

    async fn lock_active_logins_on_device(
        &self,
        tx: &mut Tx<'_>,
        user: UserId,
        deviceid: &CliDeviceId,
        now: UtcDateTime,
    ) -> Result<Vec<Token>, DataError> {
        // The fakes do not model locks: a locking read is a plain read (module documentation).
        self.faults.check()?;
        self.data.read(Some(tx), |state| {
            Ok(state
                .central
                .tokens
                .rows
                .values()
                .filter(|t| {
                    t.user() == user
                        && t.kind() == TokenKind::Login
                        && t.deviceid() == deviceid
                        && t.is_active(now)
                })
                .cloned()
                .collect())
        })
    }

    async fn revoke_all_of_user(
        &self,
        tx: &mut Tx<'_>,
        user: UserId,
    ) -> Result<Vec<(TokenId, CliDeviceId)>, DataError> {
        self.faults.check()?;
        self.data.write(Some(tx), |state| {
            let mut revoked = Vec::new();
            for token in state.central.tokens.rows.values_mut() {
                if token.user() == user && !token.revoked() {
                    *token = token_revoked(token);
                    revoked.push((token.id, token.deviceid().clone()));
                }
            }
            Ok(revoked)
        })
    }
}

// --- refresh_credentials ---------------------------------------------------------------------

/// Fake of [`IRefreshCredentialRepository`] (`planner`.`refresh_credentials`).
#[derive(Debug, Clone)]
pub struct FakeRefreshCredentialRepository {
    data: FakeData,
    faults: Faults,
}

fake_common!(FakeRefreshCredentialRepository);

impl IRepository for FakeRefreshCredentialRepository {
    type Scope = CentralScope;
    type Id = RefreshCredentialId;
    type Entity = RefreshCredential;
    type Filter = RefreshCredentialFilter;
}

impl View for FakeRefreshCredentialRepository {
    type Key = RefreshCredentialId;
    const TABLE: &'static str = "refresh_credentials";

    fn key(id: &RefreshCredentialId) -> RefreshCredentialId {
        *id
    }

    fn rows(
        state: &State,
        _: &CentralScope,
    ) -> Result<Vec<(RefreshCredentialId, RefreshCredential)>, DataError> {
        Ok(clone_rows(&state.central.refresh_credentials.rows))
    }

    fn matches(
        _: &State,
        _: &CentralScope,
        credential: &RefreshCredential,
        filter: &RefreshCredentialFilter,
    ) -> bool {
        filter.token.is_none_or(|t| credential.token() == t)
    }
}

impl_read!(FakeRefreshCredentialRepository);

impl ICreateRepository<FakeBackend> for FakeRefreshCredentialRepository {
    type New = NewRefreshCredential;

    async fn create(
        &self,
        tx: Option<&mut Tx<'_>>,
        _: &CentralScope,
        new: &NewRefreshCredential,
    ) -> Result<RefreshCredentialId, DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            let central = &mut state.central;
            if central
                .refresh_credentials
                .rows
                .values()
                .any(|c| c.secret_hash() == new.secret_hash())
            {
                return Err(unique("uq_refresh_credentials_hash"));
            }
            require(
                central.tokens.rows.contains_key(&new.token()),
                "fk_refresh_credentials_token",
            )?;
            let id = central
                .refresh_credentials
                .next_id(|n| Ok::<_, std::convert::Infallible>(RefreshCredentialId::new(n)))?;
            central.refresh_credentials.rows.insert(
                id,
                RefreshCredential::restore(
                    id,
                    new.token(),
                    *new.secret_hash(),
                    new.issueddt(),
                    new.replaced(),
                ),
            );
            Ok(id)
        })
    }
}

impl IUpdateRepository<FakeBackend> for FakeRefreshCredentialRepository {
    async fn update(
        &self,
        tx: Option<&mut Tx<'_>>,
        _: &CentralScope,
        entity: &RefreshCredential,
    ) -> Result<bool, DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            let Some(stored) = state.central.refresh_credentials.rows.get_mut(&entity.id) else {
                return Ok(false);
            };
            // Mutable: replaced (R6).
            *stored = RefreshCredential::restore(
                stored.id,
                stored.token(),
                *stored.secret_hash(),
                stored.issueddt(),
                entity.replaced(),
            );
            Ok(true)
        })
    }
}

impl IDeleteRepository<FakeBackend> for FakeRefreshCredentialRepository {
    async fn delete(
        &self,
        tx: Option<&mut Tx<'_>>,
        _: &CentralScope,
        id: &RefreshCredentialId,
    ) -> Result<bool, DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            Ok(state.central.refresh_credentials.rows.remove(id).is_some())
        })
    }
}

impl IRefreshCredentialRepository<FakeBackend> for FakeRefreshCredentialRepository {
    async fn find_by_secret_hash(
        &self,
        tx: Option<&mut Tx<'_>>,
        secret_hash: &CredentialHash,
    ) -> Result<Option<RefreshCredential>, DataError> {
        self.faults.check()?;
        self.data.read(tx, |state| {
            Ok(state
                .central
                .refresh_credentials
                .rows
                .values()
                .find(|c| c.secret_hash() == secret_hash)
                .cloned())
        })
    }

    async fn delete_replaced_until(
        &self,
        tx: Option<&mut Tx<'_>>,
        issued_until: UtcDateTime,
    ) -> Result<u64, DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            let rows = &mut state.central.refresh_credentials.rows;
            let before = rows.len();
            rows.retain(|_, c| !(c.replaced() && c.issueddt() <= issued_until));
            Ok(count(before - rows.len()))
        })
    }
}

// --- auth_codes ------------------------------------------------------------------------------

/// Fake of [`IAuthCodeRepository`] (`planner`.`auth_codes`).
#[derive(Debug, Clone)]
pub struct FakeAuthCodeRepository {
    data: FakeData,
    faults: Faults,
}

fake_common!(FakeAuthCodeRepository);

impl IRepository for FakeAuthCodeRepository {
    type Scope = CentralScope;
    type Id = CredentialHash;
    type Entity = AuthCode;
    type Filter = AuthCodeFilter;
}

impl View for FakeAuthCodeRepository {
    type Key = [u8; 32];
    const TABLE: &'static str = "auth_codes";

    fn key(id: &CredentialHash) -> [u8; 32] {
        *id.as_bytes()
    }

    fn rows(state: &State, _: &CentralScope) -> Result<Vec<([u8; 32], AuthCode)>, DataError> {
        Ok(clone_rows(&state.central.auth_codes.rows))
    }

    fn matches(_: &State, _: &CentralScope, code: &AuthCode, filter: &AuthCodeFilter) -> bool {
        filter.user.is_none_or(|u| code.user() == u)
    }
}

impl_read!(FakeAuthCodeRepository);

impl ICreateRepository<FakeBackend> for FakeAuthCodeRepository {
    type New = NewAuthCode;

    async fn create(
        &self,
        tx: Option<&mut Tx<'_>>,
        _: &CentralScope,
        new: &NewAuthCode,
    ) -> Result<CredentialHash, DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            let central = &mut state.central;
            let key = *new.code_hash().as_bytes();
            central.auth_codes.check_primary(&key)?;
            require(
                central.users.rows.contains_key(&new.user()),
                "fk_auth_codes_user",
            )?;
            central.auth_codes.rows.insert(
                key,
                AuthCode::restore(
                    *new.code_hash(),
                    new.user(),
                    new.kind(),
                    new.deviceid().clone(),
                    new.challenge().clone(),
                    new.redirect(),
                    new.createddt(),
                    new.expiresdt(),
                    false,
                    None,
                ),
            );
            Ok(*new.code_hash())
        })
    }
}

impl IUpdateRepository<FakeBackend> for FakeAuthCodeRepository {
    async fn update(
        &self,
        tx: Option<&mut Tx<'_>>,
        _: &CentralScope,
        entity: &AuthCode,
    ) -> Result<bool, DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            let central = &mut state.central;
            if let Some(token) = entity.token() {
                require(
                    central.tokens.rows.contains_key(&token),
                    "fk_auth_codes_token",
                )?;
            }
            let Some(stored) = central
                .auth_codes
                .rows
                .get_mut(entity.code_hash().as_bytes())
            else {
                return Ok(false);
            };
            // Mutable: used, token_id (R6).
            *stored = AuthCode::restore(
                *stored.code_hash(),
                stored.user(),
                stored.kind(),
                stored.deviceid().clone(),
                stored.challenge().clone(),
                stored.redirect(),
                stored.createddt(),
                stored.expiresdt(),
                entity.used(),
                entity.token(),
            );
            Ok(true)
        })
    }
}

impl IDeleteRepository<FakeBackend> for FakeAuthCodeRepository {
    async fn delete(
        &self,
        tx: Option<&mut Tx<'_>>,
        _: &CentralScope,
        id: &CredentialHash,
    ) -> Result<bool, DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            Ok(state
                .central
                .auth_codes
                .rows
                .remove(id.as_bytes())
                .is_some())
        })
    }
}

impl IAuthCodeRepository<FakeBackend> for FakeAuthCodeRepository {
    async fn delete_expired(
        &self,
        tx: Option<&mut Tx<'_>>,
        now: UtcDateTime,
    ) -> Result<u64, DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            let rows = &mut state.central.auth_codes.rows;
            let before = rows.len();
            rows.retain(|_, c| c.expiresdt() > now);
            Ok(count(before - rows.len()))
        })
    }
}

// --- sessions --------------------------------------------------------------------------------

/// Fake of [`ISessionRepository`] (`planner`.`sessions`).
#[derive(Debug, Clone)]
pub struct FakeSessionRepository {
    data: FakeData,
    faults: Faults,
}

fake_common!(FakeSessionRepository);

impl IRepository for FakeSessionRepository {
    type Scope = CentralScope;
    type Id = SessionIdHash;
    type Entity = Session;
    type Filter = SessionFilter;
}

impl View for FakeSessionRepository {
    type Key = [u8; 32];
    const TABLE: &'static str = "sessions";

    fn key(id: &SessionIdHash) -> [u8; 32] {
        *id.as_bytes()
    }

    fn rows(state: &State, _: &CentralScope) -> Result<Vec<([u8; 32], Session)>, DataError> {
        Ok(clone_rows(&state.central.sessions.rows))
    }

    fn matches(_: &State, _: &CentralScope, session: &Session, filter: &SessionFilter) -> bool {
        filter.user.is_none_or(|u| session.user() == u)
    }
}

impl_read!(FakeSessionRepository);

/// `session` with `lastseendt`.
fn session_seen(session: &Session, lastseendt: UtcDateTime) -> Session {
    Session::restore(
        *session.id_hash(),
        session.user(),
        *session.csrf_token(),
        session.createddt(),
        lastseendt,
    )
}

impl ICreateRepository<FakeBackend> for FakeSessionRepository {
    type New = Session;

    async fn create(
        &self,
        tx: Option<&mut Tx<'_>>,
        _: &CentralScope,
        new: &Session,
    ) -> Result<SessionIdHash, DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            let central = &mut state.central;
            let key = Self::key(new.id_hash());
            central.sessions.check_primary(&key)?;
            require(
                central.users.rows.contains_key(&new.user()),
                "fk_sessions_user",
            )?;
            central.sessions.rows.insert(key, new.clone());
            Ok(*new.id_hash())
        })
    }
}

impl IUpdateRepository<FakeBackend> for FakeSessionRepository {
    async fn update(
        &self,
        tx: Option<&mut Tx<'_>>,
        _: &CentralScope,
        entity: &Session,
    ) -> Result<bool, DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            let Some(stored) = state
                .central
                .sessions
                .rows
                .get_mut(entity.id_hash().as_bytes())
            else {
                return Ok(false);
            };
            // Mutable: lastseendt (R6).
            *stored = session_seen(stored, entity.lastseendt());
            Ok(true)
        })
    }
}

impl IDeleteRepository<FakeBackend> for FakeSessionRepository {
    async fn delete(
        &self,
        tx: Option<&mut Tx<'_>>,
        _: &CentralScope,
        id: &SessionIdHash,
    ) -> Result<bool, DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            Ok(state.central.sessions.rows.remove(id.as_bytes()).is_some())
        })
    }
}

impl ISessionRepository<FakeBackend> for FakeSessionRepository {
    async fn touch(
        &self,
        tx: Option<&mut Tx<'_>>,
        id: &SessionIdHash,
        lastseendt: UtcDateTime,
    ) -> Result<bool, DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            // As the MariaDB statement: a session created after `lastseendt` is not matched.
            let Some(stored) = state
                .central
                .sessions
                .rows
                .get_mut(id.as_bytes())
                .filter(|stored| stored.createddt() <= lastseendt)
            else {
                return Ok(false);
            };
            *stored = session_seen(stored, lastseendt);
            Ok(true)
        })
    }

    async fn delete_all_of_user(
        &self,
        tx: Option<&mut Tx<'_>>,
        user: UserId,
    ) -> Result<u64, DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            let sessions = &mut state.central.sessions.rows;
            let before = sessions.len();
            sessions.retain(|_, s| s.user() != user);
            Ok(count(before - sessions.len()))
        })
    }

    async fn delete_expired(
        &self,
        tx: Option<&mut Tx<'_>>,
        idle_before: UtcDateTime,
        created_before: UtcDateTime,
    ) -> Result<u64, DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            let sessions = &mut state.central.sessions.rows;
            let before = sessions.len();
            sessions
                .retain(|_, s| s.lastseendt() >= idle_before && s.createddt() >= created_before);
            Ok(count(before - sessions.len()))
        })
    }
}

// --- audit_log (central) ---------------------------------------------------------------------

/// Fake of [`ICentralAuditLogRepository`] (`planner`.`audit_log`).
#[derive(Debug, Clone)]
pub struct FakeCentralAuditLogRepository {
    data: FakeData,
    faults: Faults,
}

fake_common!(FakeCentralAuditLogRepository);

impl IRepository for FakeCentralAuditLogRepository {
    type Scope = CentralScope;
    type Id = AuditEntryId;
    type Entity = AuditEntry<PlatformAuditEntity>;
    type Filter = CentralAuditLogFilter;
}

impl View for FakeCentralAuditLogRepository {
    type Key = AuditEntryId;
    const TABLE: &'static str = "audit_log";

    fn key(id: &AuditEntryId) -> AuditEntryId {
        *id
    }

    fn rows(
        state: &State,
        _: &CentralScope,
    ) -> Result<Vec<(AuditEntryId, AuditEntry<PlatformAuditEntity>)>, DataError> {
        Ok(clone_rows(&state.central.audit_log.rows))
    }

    fn matches(
        _: &State,
        _: &CentralScope,
        _: &AuditEntry<PlatformAuditEntity>,
        _: &CentralAuditLogFilter,
    ) -> bool {
        true
    }
}

impl_read!(FakeCentralAuditLogRepository);

/// The page of the entries `rows` that `query` wants, with the counts by action, as a log without
/// stored counts reads it.
pub(crate) fn audit_page<E: Copy>(
    rows: &std::collections::BTreeMap<AuditEntryId, AuditEntry<E>>,
    query: &AuditQuery,
    page: &PageRequest,
) -> AuditPage<E> {
    let mut counts = ActionCounts::default();
    let mut wanted = Vec::new();
    for entry in rows.values() {
        let found = match &query.search {
            None => true,
            Some(AuditSearch::Object(id)) => entry.entityid() == *id,
            Some(AuditSearch::Users(users)) => users.contains(&entry.user()),
            Some(AuditSearch::Nothing) => false,
        };
        let day = entry.createddt().date();
        let dated =
            query.from.is_none_or(|from| from <= day) && query.to.is_none_or(|to| day <= to);
        if !found || !dated {
            continue;
        }
        match entry.action() {
            AuditAction::Create => counts.create += 1,
            AuditAction::Modify => counts.modify += 1,
            AuditAction::Delete => counts.delete += 1,
        }
        if query.action.is_none_or(|action| action == entry.action()) {
            wanted.push(entry.clone());
        }
    }
    AuditPage {
        page: page_of(wanted, page),
        counts,
        counted: 0,
    }
}

/// Inserts `new` into `table` and returns its id.
pub(crate) fn insert_audit<E: Copy>(
    table: &mut super::state::Table<AuditEntryId, AuditEntry<E>>,
    new: &NewAuditEntry<E>,
) -> Result<AuditEntryId, DataError> {
    let id = table.next_id(|n| Ok::<_, std::convert::Infallible>(AuditEntryId::new(n)))?;
    table.rows.insert(
        id,
        AuditEntry::restore(
            id,
            new.createddt(),
            new.user(),
            new.deviceid().clone(),
            new.action(),
            new.entity(),
            new.entityid(),
            new.changes().map(<[_]>::to_vec),
        ),
    );
    Ok(id)
}

impl ICreateRepository<FakeBackend> for FakeCentralAuditLogRepository {
    type New = NewAuditEntry<PlatformAuditEntity>;

    async fn create(
        &self,
        tx: Option<&mut Tx<'_>>,
        _: &CentralScope,
        new: &NewAuditEntry<PlatformAuditEntity>,
    ) -> Result<AuditEntryId, DataError> {
        self.faults.check()?;
        self.data
            .write(tx, |state| insert_audit(&mut state.central.audit_log, new))
    }
}

impl ICentralAuditLogRepository<FakeBackend> for FakeCentralAuditLogRepository {
    async fn create_many(
        &self,
        tx: Option<&mut Tx<'_>>,
        entries: &[NewAuditEntry<PlatformAuditEntity>],
    ) -> Result<(), DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            for new in entries {
                insert_audit(&mut state.central.audit_log, new)?;
            }
            Ok(())
        })
    }

    async fn page(
        &self,
        tx: Option<&mut Tx<'_>>,
        query: &AuditQuery,
        page: &PageRequest,
    ) -> Result<AuditPage<PlatformAuditEntity>, DataError> {
        self.faults.check()?;
        check_limit(Self::TABLE, page.limit)?;
        self.data.read(tx, |state| {
            Ok(audit_page(&state.central.audit_log.rows, query, page))
        })
    }
}

// --- helpers ---------------------------------------------------------------------------------

/// The rows of a table as `(key, entity)` pairs in ascending key.
pub(crate) fn clone_rows<K: Clone, V: Clone>(
    rows: &std::collections::BTreeMap<K, V>,
) -> Vec<(K, V)> {
    rows.iter().map(|(k, v)| (k.clone(), v.clone())).collect()
}

/// A number of rows as the `u64` the interfaces return.
pub(crate) fn count(rows: usize) -> u64 {
    u64::try_from(rows).unwrap_or(u64::MAX)
}
