//! The central repositories a unit uses, as one dependency (layered-architecture.md, Business
//! units; LA3, LA20).
//!
//! Every unit that serves a project-scoped operation uses `projects`, `users`, `project_roles`
//! and `tokens` for the permission check, and the central units also use `token_grants`,
//! `sessions` and the central audit log (layered-architecture.md, Business units). Rather than
//! one type parameter per central repository on every `<Unit>Service`, a unit is generic over
//! one [`ICentralRepositories`], whose associated types name the repositories; dispatch stays
//! static (LA3). [`CentralRepositories`] is its implementation, built once by the
//! dependency-injection container and shared (LA20).

use planner_data::backend::IDataBackend;
use planner_data::repositories::{
    ICentralAuditLogRepository, IProjectRepository, IProjectRoleRepository, ISessionRepository,
    ITokenGrantRepository, ITokenRepository, IUserRepository,
};

use crate::internal::clock::IClock;
use crate::internal::permission::PermissionCheck;

/// The repositories of the central database `planner` (layered-architecture.md, Repository
/// catalogue), one associated type each.
pub trait ICentralRepositories<B: IDataBackend>: Send + Sync {
    /// `planner`.`users`.
    type Users: IUserRepository<B> + Send + Sync;
    /// `planner`.`projects`.
    type Projects: IProjectRepository<B> + Send + Sync;
    /// `planner`.`project_roles`.
    type ProjectRoles: IProjectRoleRepository<B> + Send + Sync;
    /// `planner`.`tokens`.
    type Tokens: ITokenRepository<B> + Send + Sync;
    /// `planner`.`token_grants`.
    type TokenGrants: ITokenGrantRepository<B> + Send + Sync;
    /// `planner`.`sessions`.
    type Sessions: ISessionRepository<B> + Send + Sync;
    /// `planner`.`audit_log`.
    type AuditLog: ICentralAuditLogRepository<B> + Send + Sync;

    /// `planner`.`users`.
    fn users(&self) -> &Self::Users;
    /// `planner`.`projects`.
    fn projects(&self) -> &Self::Projects;
    /// `planner`.`project_roles`.
    fn project_roles(&self) -> &Self::ProjectRoles;
    /// `planner`.`tokens`.
    fn tokens(&self) -> &Self::Tokens;
    /// `planner`.`token_grants`.
    fn token_grants(&self) -> &Self::TokenGrants;
    /// `planner`.`sessions`.
    fn sessions(&self) -> &Self::Sessions;
    /// `planner`.`audit_log`.
    fn audit_log(&self) -> &Self::AuditLog;

    /// The permission check over these repositories, with `clock` for the token expiry
    /// (data-integrity-and-concurrency.md, Permission check in writes).
    fn permission<'a, C: IClock>(
        &'a self,
        clock: &'a C,
    ) -> PermissionCheck<'a, Self::Projects, Self::Users, Self::ProjectRoles, Self::Tokens, C> {
        PermissionCheck::new(
            self.projects(),
            self.users(),
            self.project_roles(),
            self.tokens(),
            clock,
        )
    }
}

/// The central repositories, one value each (LA2 naming: `ICentralRepositories` /
/// `CentralRepositories`).
#[derive(Debug)]
pub struct CentralRepositories<U, P, R, T, G, S, A> {
    users: U,
    projects: P,
    project_roles: R,
    tokens: T,
    token_grants: G,
    sessions: S,
    audit_log: A,
}

impl<U, P, R, T, G, S, A> CentralRepositories<U, P, R, T, G, S, A> {
    /// The central repositories.
    #[must_use]
    pub const fn new(
        users: U,
        projects: P,
        project_roles: R,
        tokens: T,
        token_grants: G,
        sessions: S,
        audit_log: A,
    ) -> Self {
        Self {
            users,
            projects,
            project_roles,
            tokens,
            token_grants,
            sessions,
            audit_log,
        }
    }
}

impl<B, U, P, R, T, G, S, A> ICentralRepositories<B> for CentralRepositories<U, P, R, T, G, S, A>
where
    B: IDataBackend,
    U: IUserRepository<B> + Send + Sync,
    P: IProjectRepository<B> + Send + Sync,
    R: IProjectRoleRepository<B> + Send + Sync,
    T: ITokenRepository<B> + Send + Sync,
    G: ITokenGrantRepository<B> + Send + Sync,
    S: ISessionRepository<B> + Send + Sync,
    A: ICentralAuditLogRepository<B> + Send + Sync,
{
    type Users = U;
    type Projects = P;
    type ProjectRoles = R;
    type Tokens = T;
    type TokenGrants = G;
    type Sessions = S;
    type AuditLog = A;

    fn users(&self) -> &U {
        &self.users
    }

    fn projects(&self) -> &P {
        &self.projects
    }

    fn project_roles(&self) -> &R {
        &self.project_roles
    }

    fn tokens(&self) -> &T {
        &self.tokens
    }

    fn token_grants(&self) -> &G {
        &self.token_grants
    }

    fn sessions(&self) -> &S {
        &self.sessions
    }

    fn audit_log(&self) -> &A {
        &self.audit_log
    }
}
