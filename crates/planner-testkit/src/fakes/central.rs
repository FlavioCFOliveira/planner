//! Fakes of the repositories of the central database `planner`.

use planner_data::capabilities::{
    CentralScope, ICreateRepository, IDeleteRepository, IRepository, IUpdateRepository,
};
use planner_data::error::DataError;
use planner_data::page::LockMode;
use planner_data::repositories::{
    CentralAuditLogFilter, ICentralAuditLogRepository, IProjectRepository, IProjectRoleRepository,
    ISessionRepository, ITokenGrantRepository, ITokenRepository, IUserRepository, ProjectFilter,
    ProjectRoleFilter, SessionFilter, TokenFilter, TokenGrantFilter, UserFilter,
};
use planner_domain::entities::{
    AuditEntry, NewAuditEntry, NewProject, NewProjectRole, NewToken, NewTokenGrant, NewUser,
    Project, ProjectRole, Session, Token, TokenGrant, TokenGrantKey, User,
};
use planner_domain::enums::{PlatformAuditEntity, ProjectState, Role};
use planner_domain::ids::{AuditEntryId, ProjectId, ProjectRoleId, TokenId, UserId};
use planner_domain::time::UtcDateTime;
use planner_domain::values::{
    IdpSubject, Name200, PhotoKey, ProjectName, SessionIdHash, TokenSecretHash,
};

use super::state::{State, require, small, unique};
use super::view::{View, check_limit, impl_read};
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

    fn id(key: &UserId) -> UserId {
        *key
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
        term: &str,
        limit: u16,
    ) -> Result<Vec<(UserId, Option<String>)>, DataError> {
        self.faults.check()?;
        check_limit(Self::TABLE, limit)?;
        let term = term.to_lowercase();
        self.data.read(tx, |state| {
            let contains =
                |value: Option<&str>| value.is_some_and(|v| v.to_lowercase().contains(&term));
            let mut hits: Vec<(String, UserId, Option<String>)> = state
                .central
                .users
                .rows
                .values()
                .filter(|u| !u.is_deactivated())
                .filter(|u| {
                    contains(u.name())
                        || contains(u.displayname.as_ref().map(Name200::as_str))
                        || contains(u.email())
                })
                .map(|u| {
                    let display = u
                        .displayname
                        .as_ref()
                        .map(|d| d.as_str().to_owned())
                        .or_else(|| u.name().map(str::to_owned));
                    // A user without a name sorts as `User #<id>` (web-api.md User search;
                    // FR-ACC-020, FR-IDN-030), lower-cased like the other keys.
                    let order = display
                        .clone()
                        .unwrap_or_else(|| format!("User #{}", u.id.get()))
                        .to_lowercase();
                    (order, u.id, display)
                })
                .collect();
            hits.sort_by(|a, b| (&a.0, a.1).cmp(&(&b.0, b.1)));
            Ok(hits
                .into_iter()
                .take(usize::from(limit))
                .map(|(_, id, display)| (id, display))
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
/// and token grants (`ON DELETE CASCADE`); its project database is the provisioner's.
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

    fn id(key: &ProjectId) -> ProjectId {
        *key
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
            central
                .token_grants
                .rows
                .retain(|&(_, project), _| project != *id);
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

    fn id(key: &ProjectRoleId) -> ProjectRoleId {
        *key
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

/// Fake of [`ITokenRepository`] (`planner`.`tokens`). Tokens are read with their grants, in
/// ascending project id; `create` and `update` write only the token row.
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

/// `stored` (a row without grants) with its grants from `token_grants`.
fn with_grants(state: &State, stored: &Token) -> Token {
    let grants: Vec<TokenGrant> = state
        .central
        .token_grants
        .rows
        .range((stored.id, ProjectId::new(0))..=(stored.id, ProjectId::new(u16::MAX)))
        .map(|(_, grant)| *grant)
        .collect();
    Token::restore(
        stored.id,
        stored.user(),
        *stored.secret_hash(),
        stored.deviceid().clone(),
        stored.issueddt(),
        stored.expiresdt(),
        stored.revoked(),
        grants,
    )
}

impl View for FakeTokenRepository {
    type Key = TokenId;
    const TABLE: &'static str = "tokens";

    fn key(id: &TokenId) -> TokenId {
        *id
    }

    fn id(key: &TokenId) -> TokenId {
        *key
    }

    fn rows(state: &State, _: &CentralScope) -> Result<Vec<(TokenId, Token)>, DataError> {
        Ok(state
            .central
            .tokens
            .rows
            .iter()
            .map(|(id, token)| (*id, with_grants(state, token)))
            .collect())
    }

    fn matches(_: &State, _: &CentralScope, token: &Token, filter: &TokenFilter) -> bool {
        filter.user.is_none_or(|u| token.user() == u)
    }
}

impl_read!(FakeTokenRepository);

/// `token` (without grants) with `revoked`.
fn token_revoked(token: &Token, revoked: bool) -> Token {
    Token::restore(
        token.id,
        token.user(),
        *token.secret_hash(),
        token.deviceid().clone(),
        token.issueddt(),
        token.expiresdt(),
        revoked,
        Vec::new(),
    )
}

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
                .any(|t| t.secret_hash() == new.secret_hash())
            {
                return Err(unique("uq_tokens_secret_hash"));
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
                    *new.secret_hash(),
                    new.deviceid().clone(),
                    new.issueddt(),
                    new.expiresdt(),
                    new.revoked(),
                    Vec::new(),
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
            let Some(stored) = state.central.tokens.rows.get_mut(&entity.id) else {
                return Ok(false);
            };
            // Mutable: revoked (R6). The grants are not written.
            *stored = token_revoked(stored, entity.revoked());
            Ok(true)
        })
    }
}

impl ITokenRepository<FakeBackend> for FakeTokenRepository {
    async fn find_by_secret_hash(
        &self,
        tx: Option<&mut Tx<'_>>,
        secret_hash: &TokenSecretHash,
    ) -> Result<Option<Token>, DataError> {
        self.faults.check()?;
        self.data.read(tx, |state| {
            Ok(state
                .central
                .tokens
                .rows
                .values()
                .find(|t| t.secret_hash() == secret_hash)
                .map(|t| with_grants(state, t)))
        })
    }

    async fn revoke_all_of_user(
        &self,
        tx: &mut Tx<'_>,
        user: UserId,
    ) -> Result<Vec<TokenId>, DataError> {
        self.faults.check()?;
        self.data.write(Some(tx), |state| {
            let mut revoked = Vec::new();
            for token in state.central.tokens.rows.values_mut() {
                if token.user() == user && !token.revoked() {
                    *token = token_revoked(token, true);
                    revoked.push(token.id);
                }
            }
            Ok(revoked)
        })
    }
}

// --- token_grants ----------------------------------------------------------------------------

/// Fake of [`ITokenGrantRepository`] (`planner`.`token_grants`).
#[derive(Debug, Clone)]
pub struct FakeTokenGrantRepository {
    data: FakeData,
    faults: Faults,
}

fake_common!(FakeTokenGrantRepository);

impl IRepository for FakeTokenGrantRepository {
    type Scope = CentralScope;
    type Id = TokenGrantKey;
    type Entity = TokenGrant;
    type Filter = TokenGrantFilter;
}

impl View for FakeTokenGrantRepository {
    type Key = (TokenId, ProjectId);
    const TABLE: &'static str = "token_grants";

    fn key(id: &TokenGrantKey) -> (TokenId, ProjectId) {
        (id.token, id.project)
    }

    fn id(key: &(TokenId, ProjectId)) -> TokenGrantKey {
        TokenGrantKey {
            token: key.0,
            project: key.1,
        }
    }

    fn rows(
        state: &State,
        _: &CentralScope,
    ) -> Result<Vec<((TokenId, ProjectId), TokenGrant)>, DataError> {
        Ok(clone_rows(&state.central.token_grants.rows))
    }

    fn matches(_: &State, _: &CentralScope, _: &TokenGrant, _: &TokenGrantFilter) -> bool {
        // The token condition is on the key, which the entity does not carry: `list` and
        // `list_locked` select the grants of the filter's token by key.
        true
    }
}

impl planner_data::capabilities::IReadRepository<FakeBackend> for FakeTokenGrantRepository {
    async fn get(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &CentralScope,
        id: &TokenGrantKey,
    ) -> Result<Option<TokenGrant>, DataError> {
        self.faults.check()?;
        self.data
            .read(tx, |state| super::view::get::<Self>(state, scope, id))
    }

    async fn exists(
        &self,
        tx: Option<&mut Tx<'_>>,
        scope: &CentralScope,
        id: &TokenGrantKey,
    ) -> Result<bool, DataError> {
        self.faults.check()?;
        self.data.read(tx, |state| {
            Ok(super::view::get::<Self>(state, scope, id)?.is_some())
        })
    }

    async fn list(
        &self,
        tx: Option<&mut Tx<'_>>,
        _: &CentralScope,
        filter: &TokenGrantFilter,
        page: &planner_data::page::PageRequest<TokenGrantKey>,
    ) -> Result<planner_data::page::Page<TokenGrant, TokenGrantKey>, DataError> {
        self.faults.check()?;
        self.data.read(tx, |state| {
            // The filter's token is part of the key: list the grants of that token only.
            let scoped = TokenGrantsOf(filter.token);
            super::view::list::<TokenGrantsOf>(state, &scoped, &(), page)
        })
    }

    async fn get_locked(
        &self,
        tx: &mut Tx<'_>,
        scope: &CentralScope,
        id: &TokenGrantKey,
        _: LockMode,
    ) -> Result<Option<TokenGrant>, DataError> {
        self.faults.check()?;
        self.data
            .read(Some(tx), |state| super::view::get::<Self>(state, scope, id))
    }

    async fn list_locked(
        &self,
        tx: &mut Tx<'_>,
        _: &CentralScope,
        filter: &TokenGrantFilter,
        _: LockMode,
    ) -> Result<Vec<TokenGrant>, DataError> {
        self.faults.check()?;
        self.data
            .read(Some(tx), |state| Ok(grants_of_token(state, filter.token)))
    }
}

/// The grants of `token`, in ascending project id.
fn grants_of_token(state: &State, token: TokenId) -> Vec<TokenGrant> {
    state
        .central
        .token_grants
        .rows
        .range((token, ProjectId::new(0))..=(token, ProjectId::new(u16::MAX)))
        .map(|(_, grant)| *grant)
        .collect()
}

/// The view of the grants of one token, for the keyset `list` of token grants.
struct TokenGrantsOf(TokenId);

impl IRepository for TokenGrantsOf {
    type Scope = TokenGrantsOf;
    type Id = TokenGrantKey;
    type Entity = TokenGrant;
    type Filter = ();
}

impl View for TokenGrantsOf {
    type Key = (TokenId, ProjectId);
    const TABLE: &'static str = "token_grants";

    fn key(id: &TokenGrantKey) -> (TokenId, ProjectId) {
        (id.token, id.project)
    }

    fn id(key: &(TokenId, ProjectId)) -> TokenGrantKey {
        TokenGrantKey {
            token: key.0,
            project: key.1,
        }
    }

    fn rows(
        state: &State,
        scope: &TokenGrantsOf,
    ) -> Result<Vec<((TokenId, ProjectId), TokenGrant)>, DataError> {
        Ok(grants_of_token(state, scope.0)
            .into_iter()
            .map(|grant| ((scope.0, grant.project), grant))
            .collect())
    }

    fn matches(_: &State, _: &TokenGrantsOf, _: &TokenGrant, (): &()) -> bool {
        true
    }
}

impl ICreateRepository<FakeBackend> for FakeTokenGrantRepository {
    type New = NewTokenGrant;

    async fn create(
        &self,
        tx: Option<&mut Tx<'_>>,
        _: &CentralScope,
        new: &NewTokenGrant,
    ) -> Result<TokenGrantKey, DataError> {
        self.faults.check()?;
        self.data.write(tx, |state| {
            let central = &mut state.central;
            let key = (new.token(), new.project());
            central.token_grants.check_primary(&key)?;
            require(
                central.tokens.rows.contains_key(&new.token()),
                "fk_token_grants_token",
            )?;
            require(
                central.projects.rows.contains_key(&new.project()),
                "fk_token_grants_project",
            )?;
            central.token_grants.rows.insert(
                key,
                TokenGrant {
                    project: new.project(),
                    level: new.level(),
                },
            );
            Ok(Self::id(&key))
        })
    }
}

impl ITokenGrantRepository<FakeBackend> for FakeTokenGrantRepository {
    async fn list_by_token(
        &self,
        tx: Option<&mut Tx<'_>>,
        token: TokenId,
    ) -> Result<Vec<TokenGrant>, DataError> {
        self.faults.check()?;
        self.data
            .read(tx, |state| Ok(grants_of_token(state, token)))
    }

    async fn list_tokens_on_project(
        &self,
        tx: Option<&mut Tx<'_>>,
        project: ProjectId,
    ) -> Result<Vec<TokenId>, DataError> {
        self.faults.check()?;
        self.data.read(tx, |state| {
            Ok(state
                .central
                .token_grants
                .rows
                .keys()
                .filter(|&&(_, p)| p == project)
                .map(|&(token, _)| token)
                .collect())
        })
    }

    async fn lock_tokens_on_project(
        &self,
        tx: &mut Tx<'_>,
        project: ProjectId,
        _: LockMode,
    ) -> Result<Vec<TokenId>, DataError> {
        // The fakes do not model locks: a locking read is a plain read (module documentation).
        self.list_tokens_on_project(Some(tx), project).await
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

    fn id(key: &[u8; 32]) -> SessionIdHash {
        SessionIdHash::new(*key)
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

    fn id(key: &AuditEntryId) -> AuditEntryId {
        *key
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
