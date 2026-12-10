//! Shared harness of the planner-business tests: the clock binding of LA24, the fake data
//! layer wired into the central and project repositories, the units built over them, seeding
//! helpers, and a capture of `tracing` events.
//!
//! Every test builds one [`World`] (one in-memory instance) and drives the units through their
//! contract interfaces (testing.md › Layer tests: Business).

#![allow(
    dead_code,
    unreachable_pub,
    reason = "each test binary uses a different part of the shared harness"
)]

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use planner_business::access::AccessService;
use planner_business::audit::AuditService;
use planner_business::authentication::AuthenticationService;
use planner_business::boards::BoardService;
use planner_business::comments::CommentService;
use planner_business::identity::IdentityService;
use planner_business::internal::clock::IClock;
use planner_business::internal::identity_provider::{IIdentityProvider, IdpError, IdpIdentity};
use planner_business::internal::repositories::{CentralRepositories, ProjectRepositories};
use planner_business::maintenance::{MaintenanceService, MaintenanceSettings};
use planner_business::projects::ProjectService;
use planner_business::releases::ReleaseService;
use planner_business::sprints::SprintService;
use planner_business::tags::TagService;
use planner_business::views::ViewService;
use planner_business::work_items::WorkItemService;
use planner_business_contracts::caller::Caller;
use planner_business_contracts::error::{BusinessError, Code, ErrorExtension, FieldCode};
use planner_data::capabilities::{
    CentralScope, ICreateRepository, IReadRepository, IUpdateRepository,
};
use planner_data::error::DataError;
use planner_data::migrator::{CatalogueDescription, MigrationChecksum, MigrationDescription};
use planner_data::page::{Order, PageRequest};
use planner_data::photo_store::{IPhotoStore, PhotoFile, PhotoFileName};
use planner_data::provisioner::IProjectProvisioner;
use planner_data::repositories::{CentralAuditLogFilter, ProjectAuditLogFilter};
use planner_domain::entities::{
    AuditEntry, NewProject, NewProjectRole, NewToken, NewUser, Project, Session, User,
};
use planner_domain::enums::{
    AuditAction, PlatformAuditEntity, ProjectAuditEntity, ProjectState, Role, TokenKind,
};
use planner_domain::ids::{ProjectId, TokenId, UserId};
use planner_domain::time::{UtcDateTime, UtcDateTimeMs};
use planner_domain::values::{
    CliDeviceId, CredentialHash, IdpSubject, Name200, PhotoKey, ProjectName, SessionIdHash,
};
use planner_testkit::ControlledClock;
use planner_testkit::fakes::{
    FakeAuthCodeRepository, FakeBackend, FakeBlockingRepository, FakeBoardCardRepository,
    FakeBoardColumnRepository, FakeBoardRepository, FakeCentralAuditLogRepository,
    FakeCommentRepository, FakeData, FakeDataSource, FakeInstanceGuard, FakePhotoStore,
    FakeProjectAuditLogRepository, FakeProjectProvisioner, FakeProjectRepository,
    FakeProjectRoleRepository, FakeProjectSettingsRepository, FakeRefreshCredentialRepository,
    FakeReleaseRepository, FakeSchemaMigrator, FakeSessionRepository, FakeSprintRepository,
    FakeTagRepository, FakeTokenRepository, FakeUserRepository, FakeWorkItemRepository,
    FakeWorkItemTagRepository,
};

// ---------------------------------------------------------------------------------------------
// Clock binding (LA24)
// ---------------------------------------------------------------------------------------------

/// The binding of the testkit's `ControlledClock` to the business clock interface: test code
/// of planner-business (layered-architecture.md LA24; testing.md › Layer tests).
#[derive(Debug, Clone)]
pub struct TestClock(pub ControlledClock);

impl IClock for TestClock {
    fn now(&self) -> UtcDateTimeMs {
        self.0.now_ms()
    }
}

/// `YYYY-MM-DDTHH:MM:SS` as a whole-second instant.
pub fn at(text: &str) -> UtcDateTime {
    planner_business::internal::input::parse_date_time(text)
        .unwrap_or_else(|| panic!("bad date-time {text}"))
}

/// `YYYY-MM-DDTHH:MM:SS` as a millisecond instant (no fraction): the form of the audit
/// `createddt` and the Work Item state dates (DM8).
pub fn at_ms(text: &str) -> UtcDateTimeMs {
    UtcDateTimeMs::from_millis(at(text).get()).expect("a whole-second instant")
}

/// The instant every test starts at.
pub const T0: &str = "2026-06-15T10:00:00";

// ---------------------------------------------------------------------------------------------
// Fake identity provider (LA24)
// ---------------------------------------------------------------------------------------------

/// The fake `IIdentityProvider`: returns the URL and the identity the test sets.
#[derive(Debug, Clone, Default)]
pub struct FakeIdp {
    inner: Arc<Mutex<IdpState>>,
}

#[derive(Debug, Default)]
struct IdpState {
    identity: Option<Result<IdpIdentity, IdpError>>,
    completes: u32,
}

impl FakeIdp {
    /// Sets the outcome of the next `complete` calls.
    pub fn set(&self, outcome: Result<IdpIdentity, IdpError>) {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .identity = Some(outcome);
    }

    /// Sets a successful identity.
    pub fn identity(&self, subject: &str, name: Option<&str>, email: Option<&str>) {
        self.set(Ok(IdpIdentity {
            subject: subject.to_owned(),
            name: name.map(str::to_owned),
            email: email.map(str::to_owned),
        }));
    }

    /// How many times `complete` was called.
    pub fn completes(&self) -> u32 {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .completes
    }
}

#[allow(
    clippy::unused_async_trait_impl,
    reason = "the fake completes the async interface synchronously"
)]
impl IIdentityProvider for FakeIdp {
    async fn authorization_url(
        &self,
        state: &str,
        nonce: &str,
        _pkce_verifier: &str,
    ) -> Result<String, IdpError> {
        Ok(format!(
            "https://idp.example/authorize?state={state}&nonce={nonce}"
        ))
    }

    async fn complete(
        &self,
        _code: &str,
        _pkce_verifier: &str,
        _nonce: &str,
    ) -> Result<IdpIdentity, IdpError> {
        let mut state = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        state.completes += 1;
        state
            .identity
            .clone()
            .unwrap_or_else(|| Err(IdpError::Unavailable("no identity set".to_owned())))
    }
}

// ---------------------------------------------------------------------------------------------
// Recording photo store (architecture.md, User photo storage, Replacement order)
// ---------------------------------------------------------------------------------------------

/// One call of the Identity unit to its photo store, with the `photo_key` of every user as
/// committed at the time of the call (to observe the order write → touch → commit).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhotoCall {
    pub op: &'static str,
    pub key: Option<PhotoKey>,
    pub committed_keys: Vec<Option<PhotoKey>>,
}

/// An `IPhotoStore` that records each call and delegates to the testkit's `FakePhotoStore`.
#[derive(Debug, Clone)]
pub struct RecordingPhotoStore {
    inner: FakePhotoStore,
    users: FakeUserRepository,
    calls: Arc<Mutex<Vec<PhotoCall>>>,
}

impl RecordingPhotoStore {
    async fn record(&self, op: &'static str, key: Option<PhotoKey>) {
        let mut committed_keys = Vec::new();
        for id in 1..=16 {
            let id = UserId::new(id).expect("id");
            if let Some(user) = self.users.get(None, &CentralScope, &id).await.expect("get") {
                committed_keys.push(user.photo);
            }
        }
        self.calls
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(PhotoCall {
                op,
                key,
                committed_keys,
            });
    }
}

impl IPhotoStore for RecordingPhotoStore {
    async fn write(&self, key: &PhotoKey, content: &[u8]) -> Result<(), DataError> {
        self.record("write", Some(*key)).await;
        self.inner.write(key, content).await
    }

    async fn read(&self, key: &PhotoKey) -> Result<Option<Vec<u8>>, DataError> {
        self.record("read", Some(*key)).await;
        self.inner.read(key).await
    }

    async fn touch(&self, key: &PhotoKey) -> Result<bool, DataError> {
        self.record("touch", Some(*key)).await;
        self.inner.touch(key).await
    }

    async fn list(&self) -> Result<Vec<PhotoFile>, DataError> {
        self.record("list", None).await;
        self.inner.list().await
    }

    async fn delete(&self, name: &PhotoFileName) -> Result<bool, DataError> {
        self.record("delete", None).await;
        self.inner.delete(name).await
    }
}

// ---------------------------------------------------------------------------------------------
// The wired fakes
// ---------------------------------------------------------------------------------------------

pub type Central = CentralRepositories<
    FakeUserRepository,
    FakeProjectRepository,
    FakeProjectRoleRepository,
    FakeTokenRepository,
    FakeRefreshCredentialRepository,
    FakeAuthCodeRepository,
    FakeSessionRepository,
    FakeCentralAuditLogRepository,
>;

pub type ProjectRepos = ProjectRepositories<
    FakeProjectSettingsRepository,
    FakeSprintRepository,
    FakeReleaseRepository,
    FakeWorkItemRepository,
    FakeBlockingRepository,
    FakeTagRepository,
    FakeWorkItemTagRepository,
    FakeCommentRepository,
    FakeBoardRepository,
    FakeBoardColumnRepository,
    FakeBoardCardRepository,
    FakeProjectAuditLogRepository,
>;

type B = FakeBackend;

pub type Projects = ProjectService<
    B,
    FakeDataSource,
    TestClock,
    Central,
    FakeProjectSettingsRepository,
    FakeProjectAuditLogRepository,
    FakeProjectProvisioner,
>;
pub type Access = AccessService<B, FakeDataSource, TestClock, Central>;
pub type Identity =
    IdentityService<B, FakeDataSource, TestClock, Central, FakeIdp, RecordingPhotoStore>;
pub type Authentication = AuthenticationService<B, FakeDataSource, TestClock, Central>;
pub type WorkItems = WorkItemService<B, FakeDataSource, TestClock, Central, ProjectRepos>;
pub type Comments = CommentService<B, FakeDataSource, TestClock, Central, ProjectRepos>;
pub type Tags = TagService<B, FakeDataSource, TestClock, Central, ProjectRepos>;
pub type Sprints = SprintService<B, FakeDataSource, TestClock, Central, ProjectRepos>;
pub type Releases = ReleaseService<B, FakeDataSource, TestClock, Central, ProjectRepos>;
pub type Boards = BoardService<B, FakeDataSource, TestClock, Central, ProjectRepos>;
pub type Views = ViewService<B, FakeDataSource, TestClock, Central, ProjectRepos>;
pub type Audit = AuditService<B, FakeDataSource, TestClock, Central, ProjectRepos>;
pub type Maintenance = MaintenanceService<
    B,
    FakeDataSource,
    TestClock,
    Central,
    FakeInstanceGuard,
    FakeSchemaMigrator,
    FakeProjectProvisioner,
    FakePhotoStore,
>;

/// The idle and absolute session timeouts of the tests (security.md SE2 defaults: 8 h, 7 d).
pub const IDLE: Duration = Duration::from_hours(8);
pub const ABSOLUTE: Duration = Duration::from_hours(7 * 24);
/// The origin of `PLANNER_PUBLIC_URL` of the tests; the pasted-code redirect URI is
/// `<origin>/oauth/code` (security.md SE9).
pub const PUBLIC_ORIGIN: &str = "https://planner.test";
/// The `sub` of the first administrator (FR-ACC-012).
pub const FIRST_ADMIN_SUB: &str = "first-admin-sub";

/// One in-memory instance: the data, every fake (clones share state and queued faults) and the
/// controlled clock.
pub struct World {
    pub data: FakeData,
    pub clock: ControlledClock,
    pub source: FakeDataSource,
    pub users: FakeUserRepository,
    pub projects: FakeProjectRepository,
    pub roles: FakeProjectRoleRepository,
    pub tokens: FakeTokenRepository,
    pub refresh: FakeRefreshCredentialRepository,
    pub codes: FakeAuthCodeRepository,
    pub sessions: FakeSessionRepository,
    pub central_audit: FakeCentralAuditLogRepository,
    pub settings: FakeProjectSettingsRepository,
    pub sprints: FakeSprintRepository,
    pub releases: FakeReleaseRepository,
    pub work_items: FakeWorkItemRepository,
    pub blockings: FakeBlockingRepository,
    pub tags: FakeTagRepository,
    pub work_item_tags: FakeWorkItemTagRepository,
    pub comments: FakeCommentRepository,
    pub boards: FakeBoardRepository,
    pub columns: FakeBoardColumnRepository,
    pub cards: FakeBoardCardRepository,
    pub project_audit: FakeProjectAuditLogRepository,
    pub provisioner: FakeProjectProvisioner,
    pub photos: FakePhotoStore,
    /// The calls of the Identity unit to its photo store, in order (see [`RecordingPhotoStore`]).
    pub photo_calls: Arc<Mutex<Vec<PhotoCall>>>,
    pub idp: FakeIdp,
    pub guard: FakeInstanceGuard,
    pub migrator: FakeSchemaMigrator,
}

/// A one-migration catalogue (`expected_version` 1, one step).
pub fn catalogue() -> CatalogueDescription {
    CatalogueDescription {
        expected_version: 1,
        migrations: vec![MigrationDescription {
            number: 1,
            name: "baseline",
            app_version: "0.1.0",
            steps: 1,
            checksum: MigrationChecksum([7; 32]),
        }],
    }
}

impl Default for World {
    fn default() -> Self {
        Self::new()
    }
}

impl World {
    pub fn new() -> Self {
        Self::with_catalogues(catalogue(), catalogue())
    }

    pub fn with_catalogues(central: CatalogueDescription, project: CatalogueDescription) -> Self {
        let data = FakeData::new();
        Self {
            clock: ControlledClock::new(at(T0)),
            source: FakeDataSource::new(&data),
            users: FakeUserRepository::new(&data),
            projects: FakeProjectRepository::new(&data),
            roles: FakeProjectRoleRepository::new(&data),
            tokens: FakeTokenRepository::new(&data),
            refresh: FakeRefreshCredentialRepository::new(&data),
            codes: FakeAuthCodeRepository::new(&data),
            sessions: FakeSessionRepository::new(&data),
            central_audit: FakeCentralAuditLogRepository::new(&data),
            settings: FakeProjectSettingsRepository::new(&data),
            sprints: FakeSprintRepository::new(&data),
            releases: FakeReleaseRepository::new(&data),
            work_items: FakeWorkItemRepository::new(&data),
            blockings: FakeBlockingRepository::new(&data),
            tags: FakeTagRepository::new(&data),
            work_item_tags: FakeWorkItemTagRepository::new(&data),
            comments: FakeCommentRepository::new(&data),
            boards: FakeBoardRepository::new(&data),
            columns: FakeBoardColumnRepository::new(&data),
            cards: FakeBoardCardRepository::new(&data),
            project_audit: FakeProjectAuditLogRepository::new(&data),
            provisioner: FakeProjectProvisioner::new(&data, project.clone()),
            photos: FakePhotoStore::new(),
            photo_calls: Arc::default(),
            idp: FakeIdp::default(),
            guard: FakeInstanceGuard::new(),
            migrator: FakeSchemaMigrator::new(&data, central, project),
            data,
        }
    }

    pub fn clock(&self) -> Arc<TestClock> {
        Arc::new(TestClock(self.clock.clone()))
    }

    pub fn central(&self) -> Arc<Central> {
        Arc::new(CentralRepositories::new(
            self.users.clone(),
            self.projects.clone(),
            self.roles.clone(),
            self.tokens.clone(),
            self.refresh.clone(),
            self.codes.clone(),
            self.sessions.clone(),
            self.central_audit.clone(),
        ))
    }

    pub fn project_repos(&self) -> Arc<ProjectRepos> {
        Arc::new(ProjectRepositories::new(
            self.settings.clone(),
            self.sprints.clone(),
            self.releases.clone(),
            self.work_items.clone(),
            self.blockings.clone(),
            self.tags.clone(),
            self.work_item_tags.clone(),
            self.comments.clone(),
            self.boards.clone(),
            self.columns.clone(),
            self.cards.clone(),
            self.project_audit.clone(),
        ))
    }

    fn src(&self) -> Arc<FakeDataSource> {
        Arc::new(self.source.clone())
    }

    // --- units -------------------------------------------------------------------------------

    pub fn projects_unit(&self) -> Projects {
        ProjectService::new(
            self.src(),
            self.clock(),
            self.central(),
            Arc::new(self.settings.clone()),
            Arc::new(self.project_audit.clone()),
            Arc::new(self.provisioner.clone()),
        )
    }

    pub fn access(&self) -> Access {
        AccessService::new(self.src(), self.clock(), self.central())
    }

    pub fn identity(&self) -> Identity {
        IdentityService::new(
            self.src(),
            self.clock(),
            self.central(),
            Arc::new(self.idp.clone()),
            Arc::new(RecordingPhotoStore {
                inner: self.photos.clone(),
                users: self.users.clone(),
                calls: Arc::clone(&self.photo_calls),
            }),
            IdpSubject::new(FIRST_ADMIN_SUB).expect("valid sub"),
            ABSOLUTE,
        )
    }

    pub fn authentication(&self) -> Authentication {
        AuthenticationService::new(
            self.src(),
            self.clock(),
            self.central(),
            IDLE,
            ABSOLUTE,
            PUBLIC_ORIGIN,
        )
    }

    pub fn work_items_unit(&self) -> WorkItems {
        WorkItemService::new(
            self.src(),
            self.clock(),
            self.central(),
            self.project_repos(),
        )
    }

    pub fn comments_unit(&self) -> Comments {
        CommentService::new(
            self.src(),
            self.clock(),
            self.central(),
            self.project_repos(),
        )
    }

    pub fn tags_unit(&self) -> Tags {
        TagService::new(
            self.src(),
            self.clock(),
            self.central(),
            self.project_repos(),
        )
    }

    pub fn sprints_unit(&self) -> Sprints {
        SprintService::new(
            self.src(),
            self.clock(),
            self.central(),
            self.project_repos(),
        )
    }

    pub fn releases_unit(&self) -> Releases {
        ReleaseService::new(
            self.src(),
            self.clock(),
            self.central(),
            self.project_repos(),
        )
    }

    pub fn boards_unit(&self) -> Boards {
        BoardService::new(
            self.src(),
            self.clock(),
            self.central(),
            self.project_repos(),
        )
    }

    pub fn views(&self) -> Views {
        ViewService::new(
            self.src(),
            self.clock(),
            self.central(),
            self.project_repos(),
        )
    }

    pub fn audit(&self) -> Audit {
        AuditService::new(
            self.src(),
            self.clock(),
            self.central(),
            self.project_repos(),
        )
    }

    pub fn maintenance(&self, photo_delete_delay: Duration) -> Maintenance {
        MaintenanceService::new(
            self.src(),
            self.clock(),
            self.central(),
            Arc::new(self.guard.clone()),
            Arc::new(self.migrator.clone()),
            Arc::new(self.provisioner.clone()),
            Arc::new(self.photos.clone()),
            MaintenanceSettings {
                session_idle_timeout: IDLE,
                session_absolute_timeout: ABSOLUTE,
                photo_delete_delay,
            },
        )
    }

    // --- seeding (autocommit through the fakes) ----------------------------------------------

    /// A user profile with `display` as display name.
    pub async fn user(&self, display: &str, admin: bool) -> UserId {
        let sub = format!("sub-{display}");
        let new = NewUser::from_idp(
            IdpSubject::new(&sub).expect("valid sub"),
            Some(display),
            None,
            admin,
        );
        let id = self
            .users
            .create(None, &CentralScope, &new)
            .await
            .expect("create user");
        let mut user = self.get_user(id).await;
        user.displayname = Some(Name200::new(display).expect("valid name"));
        self.users
            .update(None, &CentralScope, &user)
            .await
            .expect("update user");
        id
    }

    pub async fn get_user(&self, id: UserId) -> User {
        self.users
            .get(None, &CentralScope, &id)
            .await
            .expect("get user")
            .expect("user exists")
    }

    pub async fn deactivate(&self, id: UserId) {
        let mut user = self.get_user(id).await;
        user.deactivate().expect("deactivate");
        self.users
            .update(None, &CentralScope, &user)
            .await
            .expect("update user");
    }

    /// An active project `name` with its database (provisioned by the fake provisioner).
    pub async fn project(&self, name: &str) -> ProjectId {
        let pname = ProjectName::new(name).expect("valid project name");
        let id = self
            .projects
            .create(None, &CentralScope, &NewProject::new(pname.clone()))
            .await
            .expect("create project");
        self.provisioner
            .create(&pname, self.clock.now())
            .await
            .expect("provision");
        let mut project = self.get_project(id).await;
        project.activate().expect("activate");
        self.projects
            .update(None, &CentralScope, &project)
            .await
            .expect("update project");
        id
    }

    pub async fn get_project(&self, id: ProjectId) -> Project {
        self.projects
            .get(None, &CentralScope, &id)
            .await
            .expect("get project")
            .expect("project exists")
    }

    pub async fn project_state(&self, id: ProjectId) -> Option<ProjectState> {
        self.projects
            .get(None, &CentralScope, &id)
            .await
            .expect("get project")
            .map(|p| p.state())
    }

    pub async fn role(&self, project: ProjectId, user: UserId, role: Role) {
        self.roles
            .create(
                None,
                &CentralScope,
                &NewProjectRole::new(project, user, role),
            )
            .await
            .expect("create role");
    }

    /// A token of kind `login` of `user` on device `dev`, created now: its access credential
    /// valid 8 h and the token 30 days (FR-AUTH-002, FR-AUTH-026). It carries no grant.
    pub async fn token(&self, user: UserId, dev: &str) -> TokenId {
        let new = NewToken::login(
            user,
            device(dev),
            CredentialHash::new(secret_hash(user)),
            self.clock.now(),
        )
        .expect("token");
        self.tokens
            .create(None, &CentralScope, &new)
            .await
            .expect("create token")
    }

    pub async fn session_row(&self, user: UserId, hash: [u8; 32]) -> SessionIdHash {
        let id = SessionIdHash::new(hash);
        self.sessions
            .create(
                None,
                &CentralScope,
                &Session::new(id, user, [9; 32], self.clock.now()),
            )
            .await
            .expect("create session");
        id
    }

    // --- reading the logs --------------------------------------------------------------------

    pub async fn project_log(&self, name: &str) -> Vec<AuditEntry<ProjectAuditEntity>> {
        let pname = ProjectName::new(name).expect("valid project name");
        let mut all = Vec::new();
        let mut after = None;
        loop {
            let page = self
                .project_audit
                .list(
                    None,
                    &pname,
                    &ProjectAuditLogFilter::default(),
                    &PageRequest {
                        after,
                        limit: 200,
                        order: Order::Asc,
                    },
                )
                .await
                .expect("list project log");
            all.extend(page.items);
            match page.next {
                Some(n) => after = Some(n),
                None => return all,
            }
        }
    }

    pub async fn central_log(&self) -> Vec<AuditEntry<PlatformAuditEntity>> {
        let mut all = Vec::new();
        let mut after = None;
        loop {
            let page = self
                .central_audit
                .list(
                    None,
                    &CentralScope,
                    &CentralAuditLogFilter::default(),
                    &PageRequest {
                        after,
                        limit: 200,
                        order: Order::Asc,
                    },
                )
                .await
                .expect("list central log");
            all.extend(page.items);
            match page.next {
                Some(n) => after = Some(n),
                None => return all,
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Callers
// ---------------------------------------------------------------------------------------------

/// The CLI device id of the short name `dev`, padded with `0` to 24 alphanumerics
/// (FR-AUTH-013).
pub fn device(dev: &str) -> CliDeviceId {
    let short: String = dev.chars().filter(char::is_ascii_alphanumeric).collect();
    CliDeviceId::new(&format!("{short:0<24}")).expect("valid device")
}

/// A distinct access credential hash per seeded token.
fn secret_hash(user: UserId) -> [u8; 32] {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut hash = [0_u8; 32];
    hash[..4].copy_from_slice(&user.get().to_be_bytes());
    hash[4..8].copy_from_slice(&n.to_be_bytes());
    hash[31] = 0xA5;
    hash
}

/// A session caller of `user`.
pub fn session(user: UserId) -> Caller {
    Caller::session(
        user,
        SessionIdHash::new(
            user.get()
                .to_be_bytes()
                .repeat(8)
                .try_into()
                .expect("32 bytes"),
        ),
    )
}

/// A token caller of `user` with the `login` token `token` on device `dev`.
pub fn token_caller(user: UserId, token: TokenId, dev: &str) -> Caller {
    Caller::token(user, token, TokenKind::Login, device(dev))
}

// ---------------------------------------------------------------------------------------------
// Assertions
// ---------------------------------------------------------------------------------------------

/// Asserts `items` is empty, showing them otherwise.
#[track_caller]
pub fn assert_empty<T: std::fmt::Debug>(items: &[T]) {
    assert!(items.is_empty(), "expected nothing, got {items:?}");
}

/// Asserts `result` is an error with `code`.
#[track_caller]
pub fn assert_code<T: std::fmt::Debug>(
    result: Result<T, BusinessError>,
    code: Code,
) -> BusinessError {
    match result {
        Ok(value) => panic!("expected {code}, got Ok({value:?})"),
        Err(error) => {
            assert_eq!(error.code(), code, "unexpected error: {error}");
            error
        }
    }
}

/// Asserts `result` is an error with `code` citing `requirement`.
#[track_caller]
pub fn assert_rule<T: std::fmt::Debug>(
    result: Result<T, BusinessError>,
    code: Code,
    requirement: &str,
) {
    let error = assert_code(result, code);
    assert_eq!(error.requirement(), Some(requirement), "{error}");
}

/// Asserts `result` is the role refusal of FR-ACC-024 (W18, web-api.md Role refusals):
/// `FORBIDDEN`, requirement FR-ACC-024, `caller_role` `caller` (`None`: no role) and
/// `required_role` `required`.
#[track_caller]
pub fn assert_role_refusal<T: std::fmt::Debug>(
    result: Result<T, BusinessError>,
    caller: Option<planner_domain::enums::Role>,
    required: planner_domain::enums::Role,
) -> BusinessError {
    let error = assert_code(result, Code::Forbidden);
    assert_eq!(error.requirement(), Some("FR-ACC-024"), "{error}");
    assert_eq!(
        error.extension(),
        Some(&ErrorExtension::RoleRefusal {
            caller_role: caller,
            required_role: required,
        }),
        "{error}"
    );
    error
}

/// Asserts `result` is `VALIDATION_FAILED` with an error on `field` with `code`.
#[track_caller]
pub fn assert_field<T: std::fmt::Debug>(
    result: Result<T, BusinessError>,
    field: &str,
    code: FieldCode,
) -> BusinessError {
    let error = assert_code(result, Code::ValidationFailed);
    assert!(
        error
            .errors()
            .iter()
            .any(|e| e.field == field && e.code == code),
        "no {field} {code} in {:?}",
        error.errors()
    );
    error
}

/// Asserts the entry has `action`, `entity`, `entityid`, `user`.
#[track_caller]
pub fn assert_entry<E: Copy + PartialEq + std::fmt::Debug>(
    entry: &AuditEntry<E>,
    action: AuditAction,
    entity: E,
    entityid: u32,
    user: UserId,
) {
    assert_eq!(
        (
            entry.action(),
            entry.entity(),
            entry.entityid(),
            entry.user()
        ),
        (action, entity, entityid, user),
        "entry {entry:?}"
    );
}

// ---------------------------------------------------------------------------------------------
// tracing capture
// ---------------------------------------------------------------------------------------------

/// One captured event: level and the `field=value` text of its fields and message.
#[derive(Debug, Clone)]
pub struct Event {
    pub level: tracing::Level,
    pub text: String,
}

#[derive(Clone, Default)]
pub struct Capture(Arc<Mutex<Vec<Event>>>);

impl Capture {
    pub fn events(&self) -> Vec<Event> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub fn errors(&self) -> Vec<Event> {
        self.events()
            .into_iter()
            .filter(|e| e.level == tracing::Level::ERROR)
            .collect()
    }
}

struct Visitor<'a>(&'a mut String);

impl tracing::field::Visit for Visitor<'_> {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        use std::fmt::Write as _;
        let _ = write!(self.0, "{}={:?} ", field.name(), value);
    }

    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        use std::fmt::Write as _;
        let _ = write!(self.0, "{}={} ", field.name(), value);
    }
}

impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for Capture {
    fn on_event(
        &self,
        event: &tracing::Event<'_>,
        _ctx: tracing_subscriber::layer::Context<'_, S>,
    ) {
        let mut text = String::new();
        event.record(&mut Visitor(&mut text));
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(Event {
                level: *event.metadata().level(),
                text,
            });
    }
}

/// Installs a capturing subscriber for the current thread; keep the guard alive while the code
/// under test runs (the tests use a current-thread runtime).
pub fn capture() -> (Capture, tracing::subscriber::DefaultGuard) {
    use tracing_subscriber::layer::SubscriberExt as _;
    let capture = Capture::default();
    let subscriber = tracing_subscriber::registry().with(capture.clone());
    let guard = tracing::subscriber::set_default(subscriber);
    (capture, guard)
}

// ---------------------------------------------------------------------------------------------
// A project fixture with one user per role
// ---------------------------------------------------------------------------------------------

/// The project `alpha` with an owner, a member, a viewer, an administrator without role and
/// an outsider (no role, not administrator), each a session caller.
pub struct Proj {
    pub w: World,
    pub name: &'static str,
    pub id: ProjectId,
    pub owner: UserId,
    pub member: UserId,
    pub viewer: UserId,
    pub admin: UserId,
    pub outsider: UserId,
}

impl Proj {
    pub async fn new() -> Self {
        let w = World::new();
        let owner = w.user("owner", false).await;
        let member = w.user("member", false).await;
        let viewer = w.user("viewer", false).await;
        let admin = w.user("admin", true).await;
        let outsider = w.user("outsider", false).await;
        let id = w.project("alpha").await;
        w.role(id, owner, Role::Owner).await;
        w.role(id, member, Role::Member).await;
        w.role(id, viewer, Role::Viewer).await;
        Self {
            w,
            name: "alpha",
            id,
            owner,
            member,
            viewer,
            admin,
            outsider,
        }
    }

    pub fn owner_c(&self) -> Caller {
        session(self.owner)
    }
    pub fn member_c(&self) -> Caller {
        session(self.member)
    }
    pub fn viewer_c(&self) -> Caller {
        session(self.viewer)
    }
    pub fn admin_c(&self) -> Caller {
        session(self.admin)
    }
    pub fn outsider_c(&self) -> Caller {
        session(self.outsider)
    }

    /// A token caller of `user` (token row stored): it has the user's role in this project
    /// (FR-AUTH-008).
    pub async fn token_c(&self, user: UserId) -> Caller {
        let id = self.w.token(user, "dev-1").await;
        token_caller(user, id, "dev-1")
    }

    pub async fn log(&self) -> Vec<AuditEntry<ProjectAuditEntity>> {
        self.w.project_log(self.name).await
    }

    // --- creation through the units ----------------------------------------------------------

    pub async fn wi(&self, kind: &str, title: &str) -> u32 {
        self.wi_with(kind, title, |_| {}).await
    }

    pub async fn wi_with(
        &self,
        kind: &str,
        title: &str,
        f: impl FnOnce(&mut planner_business_contracts::dto::NewWorkItemInput),
    ) -> u32 {
        use planner_business_contracts::services::work_items::IWorkItemService as _;
        let mut input = planner_business_contracts::dto::NewWorkItemInput {
            kind: Some(kind.to_owned()),
            title: Some(title.to_owned()),
            desc: Some(format!("About {title}")),
            ..Default::default()
        };
        f(&mut input);
        self.w
            .work_items_unit()
            .create_work_item(&self.member_c(), self.name, &input)
            .await
            .expect("create work item")
            .item
            .id
            .get()
    }

    pub async fn close(&self, id: u32) {
        use planner_business_contracts::services::work_items::IWorkItemService as _;
        self.w
            .work_items_unit()
            .close_work_item(&self.member_c(), self.name, id)
            .await
            .expect("close work item");
    }

    pub async fn block(&self, issue: u32, blocked: u32) {
        use planner_business_contracts::services::work_items::IWorkItemService as _;
        self.w
            .work_items_unit()
            .add_blocking(&self.member_c(), self.name, issue, blocked)
            .await
            .expect("add blocking");
    }

    pub async fn sprint(&self, name: &str, start: &str, end: &str) -> u16 {
        use planner_business_contracts::services::sprints::ISprintService as _;
        self.w
            .sprints_unit()
            .create_sprint(
                &self.member_c(),
                self.name,
                &planner_business_contracts::dto::NewSprintInput {
                    name: Some(name.to_owned()),
                    goal: None,
                    startdt: Some(start.to_owned()),
                    enddt: Some(end.to_owned()),
                },
            )
            .await
            .expect("create sprint")
            .sprint
            .id
            .get()
    }

    pub async fn release(&self, name: &str, plandt: Option<&str>) -> u16 {
        use planner_business_contracts::services::releases::IReleaseService as _;
        self.w
            .releases_unit()
            .create_release(
                &self.member_c(),
                self.name,
                &planner_business_contracts::dto::NewReleaseInput {
                    name: Some(name.to_owned()),
                    desc: None,
                    plandt: plandt.map(str::to_owned),
                    releaseddt: None,
                },
            )
            .await
            .expect("create release")
            .release
            .id
            .get()
    }

    pub async fn tag(&self, name: &str, value: Option<&str>) -> u16 {
        use planner_business_contracts::services::tags::ITagService as _;
        self.w
            .tags_unit()
            .create_tag(
                &self.member_c(),
                self.name,
                &planner_business_contracts::dto::NewTagInput {
                    name: Some(name.to_owned()),
                    desc: None,
                    color: None,
                    value: value.map(str::to_owned),
                },
            )
            .await
            .expect("create tag")
            .id
            .get()
    }
}
