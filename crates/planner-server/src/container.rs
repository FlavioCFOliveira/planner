//! `Container`: the dependency-injection container, the only place implementations are built
//! (layered-architecture.md LA20, LA25; Dependency-injection container).
//!
//! It is the only production module of the workspace that names implementation types
//! (`MariaDb`, `MariaDbConfig`, the `<Table>Repository` types, `PhotoStore`,
//! `IdentityProvider`, each `<Unit>Service`, `Services`). Every dependency is a typed
//! constructor parameter, so a missing or mismatched one does not compile; every instance is
//! created once and shared with `Arc`.
//!
//! # Order
//!
//! The graph is built in the order of the startup sequence (architecture.md, Startup
//! sequence): the instance guard, the migrator and the provisioner first, then the runtime pool,
//! the repositories, the photo store, the identity provider, the clock, the 13 units and the
//! `Services` registry. The startup steps themselves are run later by the Maintenance unit
//! (`IMaintenanceService::startup`).
//!
//! The runtime pool is built with `lazy_pool`, which opens no connection: its first connection
//! is opened by the first statement on it, which is the recovery read of step 4. Steps 2 and 3
//! use only the guard connection and the migration connection, so no pool connection exists
//! before the instance guard and the central migration succeed, while the Maintenance unit and
//! every other unit are built once, complete, before `startup` is called.

use std::fmt;
use std::sync::Arc;

use planner_business::access::AccessService;
use planner_business::audit::AuditService;
use planner_business::authentication::AuthenticationService;
use planner_business::boards::BoardService;
use planner_business::comments::CommentService;
use planner_business::identity::IdentityService;
use planner_business::internal::clock::Clock;
use planner_business::internal::identity_provider::{
    ExplicitEndpoints, IdentityProvider, IdentityProviderConfig,
};
use planner_business::internal::repositories::{CentralRepositories, ProjectRepositories};
use planner_business::maintenance::{MaintenanceService, MaintenanceSettings};
use planner_business::projects::ProjectService;
use planner_business::releases::ReleaseService;
use planner_business::services::{Services, Units};
use planner_business::sprints::SprintService;
use planner_business::tags::TagService;
use planner_business::views::ViewService;
use planner_business::work_items::WorkItemService;
use planner_business_contracts::services::registry::IServices;
use planner_data_fs::photo_store::PhotoStore;
use planner_data_mariadb::backend::{DataSource, MariaDb};
use planner_data_mariadb::config::{DbAccount, MariaDbConfig, SslMode};
use planner_data_mariadb::guard::InstanceGuard;
use planner_data_mariadb::migrator::SchemaMigrator;
use planner_data_mariadb::pool::{LOCK_WAIT_TIMEOUT_S, RuntimePool, lazy_pool};
use planner_data_mariadb::provisioner::ProjectProvisioner;
use planner_data_mariadb::repositories::{central, project};
use planner_web::http::p1_client_address::TrustedProxies;
use planner_web::http::p2_rate_limit::RateLimits;
use planner_web::http::p4_origin::PublicOrigin;
use planner_web::http::p8_cookies::CookieKeys;
use planner_web::router::WebConfig;
use planner_web::website::oauth::{CONSENT_PATH, PASTED_CODE_PATH};

use crate::config::{Config, DbAccountConfig, DbSslMode};

/// The backend of every unit.
type B = MariaDb;
/// The data source of every unit.
type D = DataSource;
/// The clock of every unit.
type C = Clock;
/// The central repositories (layered-architecture.md, Repository catalogue).
type Central = CentralRepositories<
    central::UserRepository,
    central::ProjectRepository,
    central::ProjectRoleRepository,
    central::TokenRepository,
    central::RefreshCredentialRepository,
    central::AuthCodeRepository,
    central::SessionRepository,
    central::CentralAuditLogRepository,
>;
/// The repositories of a project database.
type Project = ProjectRepositories<
    project::ProjectSettingsRepository,
    project::SprintRepository,
    project::ReleaseRepository,
    project::WorkItemRepository,
    project::BlockingRepository,
    project::TagRepository,
    project::WorkItemTagRepository,
    project::CommentRepository,
    project::BoardRepository,
    project::BoardColumnRepository,
    project::BoardCardRepository,
    project::ProjectAuditLogRepository,
>;

/// The Maintenance unit as wired: the handle of the startup sequence and of the scheduler.
pub type Maintenance = MaintenanceService<
    B,
    D,
    C,
    Central,
    InstanceGuard,
    SchemaMigrator,
    ProjectProvisioner,
    PhotoStore,
>;

/// The registry of the 13 units as wired, the `S: IServices` of `planner-web` (LA15).
pub type AppServices = Services<
    ProjectService<
        B,
        D,
        C,
        Central,
        project::ProjectSettingsRepository,
        project::ProjectAuditLogRepository,
        ProjectProvisioner,
    >,
    AccessService<B, D, C, Central>,
    IdentityService<B, D, C, Central, IdentityProvider, PhotoStore>,
    AuthenticationService<B, D, C, Central>,
    WorkItemService<B, D, C, Central, Project>,
    CommentService<B, D, C, Central, Project>,
    TagService<B, D, C, Central, Project>,
    SprintService<B, D, C, Central, Project>,
    ReleaseService<B, D, C, Central, Project>,
    BoardService<B, D, C, Central, Project>,
    ViewService<B, D, C, Central, Project>,
    AuditService<B, D, C, Central, Project>,
    Maintenance,
>;

/// A part of the graph that could not be built; the start is refused.
#[derive(Debug)]
pub struct ContainerError {
    /// What was being built.
    pub component: &'static str,
    /// The cause, without secrets.
    pub cause: String,
}

impl fmt::Display for ContainerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.component, self.cause)
    }
}

impl std::error::Error for ContainerError {}

/// The wired application: the registry for `planner-web`, the configuration of its router,
/// and the P2 buckets shared with the scheduler.
pub struct Container {
    /// The registry of the 13 units (layered-architecture.md, Dependency-injection container,
    /// Output).
    pub services: Arc<AppServices>,
    /// The P2 buckets, shared by the router and the scheduler, which calls `retain_recent`
    /// (SE5).
    pub limits: Arc<RateLimits>,
    /// The origin of `PLANNER_PUBLIC_URL`.
    public_origin: PublicOrigin,
    /// The pre-login cookie keys.
    cookie_keys: CookieKeys,
    /// `PLANNER_TRUSTED_PROXIES`.
    trusted_proxies: TrustedProxies,
}

impl fmt::Debug for Container {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Container").finish_non_exhaustive()
    }
}

impl Container {
    /// Builds the graph from `config`. Opens no connection: no migration connection (the
    /// migrator opens it at its first operation, startup step 3, and the Maintenance unit closes
    /// it at step 6), no provisioning connection (the provisioner opens one per operation) and
    /// no pool connection (module documentation, Order).
    ///
    /// # Errors
    ///
    /// [`ContainerError`] naming the component that could not be built.
    pub fn build(config: &Config) -> Result<Self, ContainerError> {
        Self::build_over(config, &mariadb_config(config))
    }

    /// As [`Container::build`], over the data layer that `db` describes: a test gives one with a shorter
    /// lock wait timeout (DA8), which is no setting of the server.
    ///
    /// # Errors
    ///
    /// As [`Container::build`].
    #[expect(
        clippy::too_many_lines,
        reason = "one constructor call per unit, in one place, is the container (LA20)"
    )]
    pub fn build_over(config: &Config, db: &MariaDbConfig) -> Result<Self, ContainerError> {
        // Steps 2–3 dependencies: guard, migrator, provisioner.
        let guard = Arc::new(InstanceGuard::new(db.clone()));
        // The migrator opens its connection at its first operation, startup step 3, after the
        // instance guard of step 2 (architecture.md, Startup sequence): none here.
        let migrator = Arc::new(SchemaMigrator::new(db));
        // The provisioner opens a short-lived connection per operation (DA1): none here.
        let provisioner = Arc::new(ProjectProvisioner::new(db));

        // Step 4 onwards: the pool (lazy) and everything over it.
        let pool = lazy_pool(db);
        let source = Arc::new(DataSource::new(pool.clone()));
        let central = Arc::new(central_repositories(&pool));
        let project = Arc::new(project_repositories(&pool));
        // The Projects unit takes these two repositories on their own (ProjectService::new).
        let settings = Arc::new(project::ProjectSettingsRepository::new(pool.clone()));
        let project_audit = Arc::new(project::ProjectAuditLogRepository::new(pool.clone()));

        let photos = Arc::new(PhotoStore::new(config.photo_dir.clone()));
        let idp = Arc::new(
            IdentityProvider::new(identity_provider_config(config)).map_err(|e| {
                ContainerError {
                    component: "identity provider",
                    cause: e.to_string(),
                }
            })?,
        );
        let clock = Arc::new(Clock::new());

        let units = Units {
            projects: ProjectService::new(
                Arc::clone(&source),
                Arc::clone(&clock),
                Arc::clone(&central),
                settings,
                project_audit,
                Arc::clone(&provisioner),
            ),
            access: AccessService::new(
                Arc::clone(&source),
                Arc::clone(&clock),
                Arc::clone(&central),
            ),
            identity: IdentityService::new(
                Arc::clone(&source),
                Arc::clone(&clock),
                Arc::clone(&central),
                idp,
                Arc::clone(&photos),
                config.first_admin_sub.clone(),
                config.session_absolute_timeout,
                CONSENT_PATH.to_owned(),
            ),
            authentication: AuthenticationService::new(
                Arc::clone(&source),
                Arc::clone(&clock),
                Arc::clone(&central),
                config.session_idle_timeout,
                config.session_absolute_timeout,
                &format!("{}{PASTED_CODE_PATH}", config.public_origin.as_str()),
            ),
            work_items: WorkItemService::new(
                Arc::clone(&source),
                Arc::clone(&clock),
                Arc::clone(&central),
                Arc::clone(&project),
            ),
            comments: CommentService::new(
                Arc::clone(&source),
                Arc::clone(&clock),
                Arc::clone(&central),
                Arc::clone(&project),
            ),
            tags: TagService::new(
                Arc::clone(&source),
                Arc::clone(&clock),
                Arc::clone(&central),
                Arc::clone(&project),
            ),
            sprints: SprintService::new(
                Arc::clone(&source),
                Arc::clone(&clock),
                Arc::clone(&central),
                Arc::clone(&project),
            ),
            releases: ReleaseService::new(
                Arc::clone(&source),
                Arc::clone(&clock),
                Arc::clone(&central),
                Arc::clone(&project),
            ),
            boards: BoardService::new(
                Arc::clone(&source),
                Arc::clone(&clock),
                Arc::clone(&central),
                Arc::clone(&project),
            ),
            views: ViewService::new(
                Arc::clone(&source),
                Arc::clone(&clock),
                Arc::clone(&central),
                Arc::clone(&project),
            ),
            audit: AuditService::new(
                Arc::clone(&source),
                Arc::clone(&clock),
                Arc::clone(&central),
                project,
            ),
            maintenance: MaintenanceService::new(
                source,
                clock,
                central,
                guard,
                migrator,
                provisioner,
                photos,
                MaintenanceSettings {
                    session_idle_timeout: config.session_idle_timeout,
                    session_absolute_timeout: config.session_absolute_timeout,
                    photo_delete_delay: config.photo_delete_delay,
                },
            ),
        };
        let services = Arc::new(Services::new(units));

        Ok(Self {
            services,
            limits: Arc::new(RateLimits::new(&config.rate_limits)),
            public_origin: config.public_origin.clone(),
            cookie_keys: CookieKeys::new(
                config.cookie_key.clone(),
                config.cookie_key_previous.clone(),
            ),
            trusted_proxies: config.trusted_proxies.clone(),
        })
    }

    /// The presentation configuration for `planner_web::router::router`, sharing the P2
    /// buckets of [`Container::limits`].
    #[must_use]
    pub fn web_config(&self) -> WebConfig {
        WebConfig {
            public_origin: self.public_origin.clone(),
            cookie_keys: self.cookie_keys.clone(),
            trusted_proxies: self.trusted_proxies.clone(),
            limits: Arc::clone(&self.limits),
        }
    }

    /// The Maintenance unit: the startup sequence, the periodic parts, the guard loss and the
    /// shutdown.
    #[must_use]
    pub fn maintenance(&self) -> &Maintenance {
        self.services.maintenance()
    }
}

/// The central repositories over `pool`.
fn central_repositories(pool: &RuntimePool) -> Central {
    CentralRepositories::new(
        central::UserRepository::new(pool.clone()),
        central::ProjectRepository::new(pool.clone()),
        central::ProjectRoleRepository::new(pool.clone()),
        central::TokenRepository::new(pool.clone()),
        central::RefreshCredentialRepository::new(pool.clone()),
        central::AuthCodeRepository::new(pool.clone()),
        central::SessionRepository::new(pool.clone()),
        central::CentralAuditLogRepository::new(pool.clone()),
    )
}

/// The project repositories over `pool`.
fn project_repositories(pool: &RuntimePool) -> Project {
    ProjectRepositories::new(
        project::ProjectSettingsRepository::new(pool.clone()),
        project::SprintRepository::new(pool.clone()),
        project::ReleaseRepository::new(pool.clone()),
        project::WorkItemRepository::new(pool.clone()),
        project::BlockingRepository::new(pool.clone()),
        project::TagRepository::new(pool.clone()),
        project::WorkItemTagRepository::new(pool.clone()),
        project::CommentRepository::new(pool.clone()),
        project::BoardRepository::new(pool.clone()),
        project::BoardColumnRepository::new(pool.clone()),
        project::BoardCardRepository::new(pool.clone()),
        project::ProjectAuditLogRepository::new(pool.clone()),
    )
}

/// `MariaDbConfig` from the `PLANNER_DB_*` values (LA25), with the lock wait timeout of DA8.
pub fn mariadb_config(config: &Config) -> MariaDbConfig {
    let account = |a: &DbAccountConfig| DbAccount {
        user: a.user.clone(),
        password: a.password.clone(),
    };
    let db = &config.db;
    MariaDbConfig {
        host: db.host.clone(),
        port: db.port,
        runtime: account(&db.runtime),
        runtime_host: db.runtime_host.clone(),
        provisioning: account(&db.provisioning),
        migration: account(&db.migration),
        pool_max: db.pool_max,
        ssl_mode: match db.ssl_mode {
            DbSslMode::Disabled => SslMode::Disabled,
            DbSslMode::Preferred => SslMode::Preferred,
            DbSslMode::Required => SslMode::Required,
            DbSslMode::VerifyCa => SslMode::VerifyCa,
            DbSslMode::VerifyIdentity => SslMode::VerifyIdentity,
        },
        ssl_ca: db.ssl_ca.clone(),
        lock_wait_timeout_s: LOCK_WAIT_TIMEOUT_S,
    }
}

/// `IdentityProviderConfig` from the `PLANNER_OIDC_*` values and the public URL (SE1).
fn identity_provider_config(config: &Config) -> IdentityProviderConfig {
    let oidc = &config.oidc;
    IdentityProviderConfig {
        issuer: oidc.issuer.clone(),
        client_id: oidc.client_id.clone(),
        client_secret: oidc.client_secret.clone(),
        redirect_url: config.redirect_url(),
        endpoints: oidc.endpoints.as_ref().map(|e| ExplicitEndpoints {
            authorization: e.authorization.clone(),
            token: e.token.clone(),
            jwks: e.jwks.clone(),
            userinfo: e.userinfo.clone(),
        }),
    }
}
