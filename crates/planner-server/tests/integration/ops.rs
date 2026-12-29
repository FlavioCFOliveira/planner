//! Startup, migration, recovery, photo, periodic task and user search tests (testing.md ›
//! Integration tests: Instance guard, Migrations, Recovery, Photos, Periodic tasks, Search;
//! architecture.md › Startup sequence, Periodic tasks, User photo storage; operations.md ›
//! Observability, Migration log).
//!
//! Every test runs against a fresh database set on the development MariaDB (T5). Three
//! ways of running the server are used:
//!
//! * the server binary, for the process-level cases: a second process refused (A1), a refused or failed migration that ends the process with a non-zero exit code and
//!   its JSON log lines on stdout (D22);
//! * [`Instance`]: the production `Container` built in process over a database set the test
//!   keeps, so that one set can be started several times (recovery, resumed migration, periodic
//!   parts at startup), with the migration log captured in process when a test reads it;
//! * `support::TestServer`, for the user search, which needs one fresh server only.
//!
//! A crash is simulated by the state it leaves: rows and databases put by `root` in the state a
//! crashed sequence leaves (recovery), a migrator or a photo store that fails at a given point
//! (truncated `last_error`, photo replacement). Time-dependent cases use backdated rows and file
//! modification times, offsets from the real current time (T10); no clock is controlled.

#![allow(
    clippy::too_many_lines,
    reason = "an operations test walks a start, a crash state and a restart end to end"
)]

use crate::{listener, support};

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::io::{self, BufRead as _, BufReader};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::time::{Duration, Instant, SystemTime};

use base64::Engine as _;
use planner_business::identity::IdentityService;
use planner_business::internal::clock::Clock;
use planner_business::internal::identity_provider::{IdentityProvider, IdentityProviderConfig};
use planner_business::internal::repositories::CentralRepositories;
use planner_business::maintenance::{MaintenanceService, MaintenanceSettings};
use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{NewMemberInput, NewProjectInput, PhotoInput, UserInput};
use planner_business_contracts::error::BusinessError;
use planner_business_contracts::services::access::IAccessService;
use planner_business_contracts::services::authentication::IAuthenticationService;
use planner_business_contracts::services::identity::IIdentityService;
use planner_business_contracts::services::maintenance::IMaintenanceService;
use planner_business_contracts::services::projects::IProjectService;
use planner_business_contracts::services::registry::IServices;
use planner_data::error::DataError;
use planner_data::migrator::{
    CatalogueDescription, CatalogueKind, ISchemaMigrator, MigrationStepError, SchemaState,
    SchemaTarget, StepKind, StepUndone,
};
use planner_data::photo_store::{IPhotoStore, PhotoFile, PhotoFileName};
use planner_data_fs::photo_store::PhotoStore;
use planner_data_mariadb::backend::{DataSource, MariaDb};
use planner_data_mariadb::catalogue::{CENTRAL_SCHEMA_VERSION, PROJECT_SCHEMA_VERSION};
use planner_data_mariadb::config::{DbAccount, MariaDbConfig, SslMode};
use planner_data_mariadb::guard::InstanceGuard;
use planner_data_mariadb::migrator::SchemaMigrator;
use planner_data_mariadb::pool::{LOCK_WAIT_TIMEOUT_S, RuntimePool, lazy_pool};
use planner_data_mariadb::provisioner::ProjectProvisioner;
use planner_data_mariadb::repositories::central;
use planner_domain::time::UtcDateTime;
use planner_domain::values::{IdpSubject, PhotoKey};
use planner_testkit::fixtures::RootSql;
use planner_testkit::tap::Statement;
use planner_testkit::{DbSet, TestMariaDb};
use serde_json::{Value, json};
use support::{
    FIRST_ADMIN_SUB, Fixtures, Method, NewSession, NewToken, NewUser, OIDC_ISSUER, PUBLIC_URL,
    SessionFixture, StatusCode, TestClient, TestServer, form_urlencoded, test_config,
};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tracing::instrument::WithSubscriber as _;

use crate::config::Config;
use crate::container::{AppServices, Container};

// ---------------------------------------------------------------------------------------------
// In-process instances over a database set the test keeps
// ---------------------------------------------------------------------------------------------

/// A directory under the system temporary directory, removed on drop (the photo directory of
/// the servers of one test, shared across their restarts).
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        // Unique per process and per call: a relaxed counter is enough.
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("planner-ops-test-{}-{n}", std::process::id()));
        if path.exists() {
            std::fs::remove_dir_all(&path).expect("remove a leftover directory");
        }
        std::fs::create_dir_all(&path).expect("create the directory");
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        // Best effort: a leftover directory is harmless and replaced by the next run.
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The production `Container` over a database set owned by the test, its router served on an
/// ephemeral loopback port. Unlike `TestServer`, the listener is served before the startup
/// sequence runs (so `/ready` can be read before it) and the database set outlives the
/// instance (so the next instance restarts on it).
///
/// Declare it after the `DbSet` it runs on, so that it drops first: its drop stops the
/// listener task, which releases the services and with them the instance lock (A1).
struct Instance {
    container: Container,
    addr: SocketAddr,
    shutdown: Option<oneshot::Sender<()>>,
    serving: Option<JoinHandle<io::Result<()>>>,
}

impl Instance {
    /// Builds the container over `db` with [`test_config`] changed by `configure`, and serves
    /// its router; the startup sequence is not run.
    async fn serve(db: &DbSet, photo_dir: &Path, configure: impl FnOnce(&mut Config)) -> Self {
        let mut config = test_config(db, photo_dir);
        configure(&mut config);
        let container =
            Container::build(&config).unwrap_or_else(|e| panic!("build the container: {e}"));
        let listener = listener::bind(config.listen_addr)
            .await
            .expect("bind the test listener");
        let addr = listener.local_addr().expect("local address");
        let router =
            planner_web::router::router(Arc::clone(&container.services), container.web_config());
        let (shutdown, stop) = oneshot::channel::<()>();
        let serving = tokio::spawn(listener::serve(listener, router, async {
            // A dropped sender also shuts the listener down.
            let _ = stop.await;
        }));
        Self {
            container,
            addr,
            shutdown: Some(shutdown),
            serving: Some(serving),
        }
    }

    /// Runs the startup sequence (steps 2–7), its log written to `capture` when given.
    async fn startup(&self, capture: Option<&LogCapture>) -> Result<(), BusinessError> {
        let startup = self.container.maintenance().startup();
        match capture {
            Some(capture) => startup.with_subscriber(capture.dispatch()).await,
            None => startup.await,
        }
    }

    /// Serves over `db` with the default test configuration and runs the startup sequence.
    async fn start(db: &DbSet, photo_dir: &Path) -> Self {
        Self::start_with(db, photo_dir, |_| {}, None).await
    }

    /// Serves over `db` with [`test_config`] changed by `configure` and runs the startup
    /// sequence, its log written to `capture` when given.
    ///
    /// # Panics
    ///
    /// Panics when the startup sequence fails.
    async fn start_with(
        db: &DbSet,
        photo_dir: &Path,
        configure: impl FnOnce(&mut Config),
        capture: Option<&LogCapture>,
    ) -> Self {
        let instance = Self::serve(db, photo_dir, configure).await;
        if let Err(error) = instance.startup(capture).await {
            panic!(
                "startup failed: {} {}",
                error.code().as_str(),
                error.detail()
            );
        }
        instance
    }

    fn services(&self) -> &AppServices {
        &self.container.services
    }

    fn client(&self) -> TestClient {
        TestClient::new(format!("http://{}", self.addr))
    }

    /// Stops the listener and closes the runtime pool.
    async fn stop(mut self) {
        if let Some(shutdown) = self.shutdown.take() {
            let _ = shutdown.send(());
        }
        if let Some(serving) = self.serving.take() {
            serving
                .await
                .expect("the listener task")
                .expect("the listener");
        }
        self.container.maintenance().shutdown().await;
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        if let Some(shutdown) = self.shutdown.take() {
            let _ = shutdown.send(());
        }
        if let Some(serving) = self.serving.take() {
            serving.abort();
        }
    }
}

/// The `Caller` of `session`, as the WEBSITE authenticates a state-changing request.
async fn session_caller(services: &AppServices, session: &SessionFixture) -> Caller {
    services
        .authentication()
        .authenticate_session_write(Some(&session.cookie), Some(&session.csrf_token))
        .await
        .unwrap_or_else(|e| panic!("authenticate the session: {}", e.detail()))
        .expect("a valid session")
        .0
}

/// Inserts `user` on `db` and returns its id.
async fn insert_user(db: &DbSet, user: &NewUser) -> u32 {
    let mut fixtures = Fixtures::connect(db).await;
    let id = fixtures.insert_user(user).await;
    fixtures.close().await;
    id
}

/// Inserts `session` on `db`.
async fn insert_session(db: &DbSet, session: &NewSession) -> SessionFixture {
    let mut fixtures = Fixtures::connect(db).await;
    let inserted = fixtures.insert_session(session).await;
    fixtures.close().await;
    inserted
}

/// Creates the project `name` owned by `owner` through the Projects unit of `instance`, as a
/// new administrator (FR-PRJ-002; T11), which provisions its database. Returns its id.
async fn create_project(instance: &Instance, db: &DbSet, name: &str, owner: u32) -> u16 {
    let admin = insert_user(db, &NewUser::new(&format!("admin-of-{name}")).admin()).await;
    let session = insert_session(db, &NewSession::new(admin)).await;
    let caller = session_caller(instance.services(), &session).await;
    let input = NewProjectInput {
        name: Some(name.to_owned()),
        owners: vec![owner.to_string()],
    };
    instance
        .services()
        .projects()
        .create_project(&caller, &input)
        .await
        .unwrap_or_else(|e| panic!("create {name}: {} {}", e.code().as_str(), e.detail()));
    let mut fixtures = Fixtures::connect(db).await;
    let id = fixtures.project_id(name).await;
    fixtures.close().await;
    id
}

/// The `MariaDbConfig` of `db`, as the container derives it from the test configuration.
fn mariadb_config(db: &DbSet) -> MariaDbConfig {
    let account = |a: &planner_testkit::Account| DbAccount {
        user: a.user.clone(),
        password: a.password.clone(),
    };
    MariaDbConfig {
        host: db.host.clone(),
        port: db.port,
        runtime: account(&db.runtime),
        runtime_host: db.account_host.clone(),
        provisioning: account(&db.provisioning),
        migration: account(&db.migration),
        pool_max: db.pool_max,
        ssl_mode: SslMode::Disabled,
        ssl_ca: None,
        lock_wait_timeout_s: LOCK_WAIT_TIMEOUT_S,
    }
}

/// The central repositories, as the container wires them.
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

// ---------------------------------------------------------------------------------------------
// Log capture (in process) and the server binary (process level)
// ---------------------------------------------------------------------------------------------

/// The JSON log lines written while a future runs with [`LogCapture::dispatch`]: the same
/// format as the binary's (O2), one object per line.
#[derive(Clone, Default)]
struct LogCapture(Arc<Mutex<Vec<u8>>>);

impl io::Write for LogCapture {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0
            .lock()
            .map_err(|_| io::Error::other("poisoned"))?
            .extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl LogCapture {
    /// A JSON subscriber at DEBUG writing into this capture.
    ///
    /// While the process has a single subscriber, `tracing` asks only that of the thread that first
    /// reaches an event whether anyone wants it, and keeps the answer for every thread: a test without a
    /// subscriber would silence the event here. Two more, which want nothing, make it ask them all.
    fn dispatch(&self) -> tracing::Dispatch {
        static OTHERS: OnceLock<[tracing::Dispatch; 2]> = OnceLock::new();
        OTHERS.get_or_init(|| {
            [(); 2].map(|()| tracing::Dispatch::new(tracing::subscriber::NoSubscriber::default()))
        });
        let writer = self.clone();
        tracing_subscriber::fmt()
            .json()
            .with_max_level(tracing::Level::DEBUG)
            .with_writer(move || writer.clone())
            .finish()
            .into()
    }

    /// The lines captured so far.
    fn lines(&self) -> Vec<Value> {
        let bytes = self.0.lock().expect("the capture").clone();
        let text = String::from_utf8(bytes).expect("UTF-8 log");
        parse_lines(&text)
    }
}

/// An event that another thread, without a subscriber, reaches first is captured.
#[test]
fn an_event_first_reached_by_another_thread_is_captured() {
    let event = || tracing::info!("reached by two threads");
    let capture = LogCapture::default();
    tracing::dispatcher::with_default(&capture.dispatch(), || {
        std::thread::spawn(event).join().expect("the other thread");
        event();
    });
    assert_eq!(events(&capture.lines(), "reached by two threads").len(), 1);
}

/// Each line of `text` as JSON (a line that is not JSON is kept as a JSON string).
fn parse_lines(text: &str) -> Vec<Value> {
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str(line).unwrap_or_else(|_| Value::String(line.to_owned())))
        .collect()
}

/// The message (event name) of a log line.
fn message(line: &Value) -> &str {
    line["fields"]["message"].as_str().unwrap_or_default()
}

/// The lines of the migration log (`target = "planner::migration"`).
fn migration_log(lines: &[Value]) -> Vec<&Value> {
    lines
        .iter()
        .filter(|line| line["target"] == "planner::migration")
        .collect()
}

/// The lines whose message is `event`.
fn events<'a>(lines: &'a [Value], event: &str) -> Vec<&'a Value> {
    lines.iter().filter(|line| message(line) == event).collect()
}

/// The environment of the server process over `db` (operations.md, Configuration):
/// the values of [`test_config`], listening on an ephemeral loopback port.
fn server_env(db: &DbSet, photo_dir: &Path) -> Vec<(&'static str, String)> {
    let key = base64::engine::general_purpose::STANDARD.encode([0x5a_u8; 64]);
    vec![
        ("PLANNER_LISTEN_ADDR", "127.0.0.1:0".to_owned()),
        ("PLANNER_PUBLIC_URL", PUBLIC_URL.to_owned()),
        ("PLANNER_DB_HOST", db.host.clone()),
        ("PLANNER_DB_PORT", db.port.to_string()),
        ("PLANNER_DB_RUNTIME_USER", db.runtime.user.clone()),
        ("PLANNER_DB_RUNTIME_PASSWORD", db.runtime.password.clone()),
        ("PLANNER_DB_RUNTIME_HOST", db.account_host.clone()),
        ("PLANNER_DB_PROVISIONING_USER", db.provisioning.user.clone()),
        (
            "PLANNER_DB_PROVISIONING_PASSWORD",
            db.provisioning.password.clone(),
        ),
        ("PLANNER_DB_MIGRATION_USER", db.migration.user.clone()),
        (
            "PLANNER_DB_MIGRATION_PASSWORD",
            db.migration.password.clone(),
        ),
        ("PLANNER_OIDC_ISSUER", OIDC_ISSUER.to_owned()),
        ("PLANNER_OIDC_CLIENT_ID", "planner".to_owned()),
        (
            "PLANNER_OIDC_CLIENT_SECRET",
            "planner-test-secret".to_owned(),
        ),
        ("PLANNER_COOKIE_KEY", key),
        ("PLANNER_FIRST_ADMIN_SUB", FIRST_ADMIN_SUB.to_owned()),
        ("PLANNER_PHOTO_DIR", photo_dir.display().to_string()),
        ("PLANNER_LOG", "info".to_owned()),
        ("PLANNER_DB_POOL_MAX", db.pool_max.to_string()),
    ]
}

/// How long a binary run may take before the test gives up.
const BINARY_TIMEOUT: Duration = Duration::from_secs(120);

/// A running server process and its stdout lines.
struct Binary {
    child: Child,
    lines: mpsc::Receiver<String>,
    seen: Vec<Value>,
}

impl Binary {
    /// Starts the binary over `db` (blocking).
    fn spawn(db: &DbSet, photo_dir: &Path) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_planner-server"))
            .env_clear()
            .envs(server_env(db, photo_dir))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("start planner-server");
        let stdout = child.stdout.take().expect("piped stdout");
        let (sender, lines) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if sender.send(line).is_err() {
                    break;
                }
            }
        });
        Self {
            child,
            lines,
            seen: Vec::new(),
        }
    }

    /// Keeps `line`.
    fn keep(&mut self, line: &str) {
        self.seen.extend(parse_lines(line));
    }

    /// Takes the lines printed so far, waiting at most `wait` for the next one.
    fn drain(&mut self, wait: Duration) {
        if let Ok(line) = self.lines.recv_timeout(wait) {
            self.keep(&line);
            while let Ok(line) = self.lines.try_recv() {
                self.keep(&line);
            }
        }
    }

    /// Waits until a line with message `event` is printed (blocking).
    ///
    /// # Panics
    ///
    /// Panics when the process exits first or [`BINARY_TIMEOUT`] passes.
    fn wait_for(&mut self, event: &str) {
        let deadline = Instant::now() + BINARY_TIMEOUT;
        while !self.seen.iter().any(|line| message(line) == event) {
            assert!(
                Instant::now() < deadline,
                "no {event:?} line: {:#?}",
                self.seen
            );
            if let Some(status) = self.child.try_wait().expect("poll the process") {
                self.drain(Duration::from_millis(500));
                assert!(
                    self.seen.iter().any(|line| message(line) == event),
                    "exited with {status} before {event:?}: {:#?}",
                    self.seen
                );
                return;
            }
            self.drain(Duration::from_millis(200));
        }
    }

    /// Waits for the process to exit (blocking); returns its status and every stdout line.
    ///
    /// # Panics
    ///
    /// Panics when [`BINARY_TIMEOUT`] passes (the process is then killed).
    fn wait_exit(mut self) -> (ExitStatus, Vec<Value>) {
        let deadline = Instant::now() + BINARY_TIMEOUT;
        let status = loop {
            if let Some(status) = self.child.try_wait().expect("poll the process") {
                break status;
            }
            if Instant::now() >= deadline {
                let _ = self.child.kill();
                panic!("planner-server did not exit: {:#?}", self.seen);
            }
            self.drain(Duration::from_millis(200));
        };
        // The reader thread ends at EOF: take every remaining line.
        while let Ok(line) = self.lines.recv_timeout(Duration::from_secs(2)) {
            self.keep(&line);
        }
        (status, self.seen)
    }

    /// Sends SIGTERM and waits for the exit (blocking).
    fn terminate(self) -> (ExitStatus, Vec<Value>) {
        let status = Command::new("kill")
            .args(["-TERM", &self.child.id().to_string()])
            .status()
            .expect("run kill");
        assert!(status.success(), "kill -TERM");
        self.wait_exit()
    }
}

/// Runs the binary over `db` until it exits; returns its status and stdout lines.
async fn run_binary_to_exit(db: &DbSet, photo_dir: &Path) -> (ExitStatus, Vec<Value>) {
    let binary = Binary::spawn(db, photo_dir);
    tokio::task::spawn_blocking(move || binary.wait_exit())
        .await
        .expect("the binary run")
}

/// Waits until no session holds the instance lock (A1), at most 10 s: a dropped guard
/// connection is released when the server notices that it closed.
async fn wait_instance_lock_free(db: &DbSet) {
    let mut root = RootSql::connect(db).await;
    let deadline = Instant::now() + Duration::from_secs(10);
    while root.count("SELECT IS_FREE_LOCK('planner.instance')").await != 1 {
        assert!(Instant::now() < deadline, "the instance lock is still held");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    root.close().await;
}

/// The single text value of `sql`, read as root.
async fn root_text(db: &DbSet, sql: &str) -> Option<String> {
    let mut root = RootSql::connect(db).await;
    let rows = root.rows(sql).await;
    root.close().await;
    assert_eq!(rows.len(), 1, "{sql}: {rows:?}");
    rows.into_iter()
        .next()
        .and_then(|row| row.into_iter().next().flatten())
}

/// Runs each statement of `sql` as root.
async fn root_execute(db: &DbSet, sql: &[&str]) {
    let mut root = RootSql::connect(db).await;
    for statement in sql {
        root.execute(statement).await;
    }
    root.close().await;
}

/// The single integer of `sql`, read as root.
async fn root_count(db: &DbSet, sql: &str) -> i64 {
    let mut root = RootSql::connect(db).await;
    let count = root.count(sql).await;
    root.close().await;
    count
}

// ---------------------------------------------------------------------------------------------
// Instance guard and readiness
// ---------------------------------------------------------------------------------------------

/// A1 (testing.md › Instance guard; architecture.md › Startup sequence step 2): while a server
/// holds the instance lock, a second `planner-server` process against the same database
/// instance refuses to start: it exits non-zero, logs that a second instance runs and a
/// `startup failed` line of step `startup`, and runs no migration (step 3 is never reached);
/// the first server keeps serving. Once the first server stops, the same process starts, logs
/// `ready`, and exits 0 on SIGTERM.
#[tokio::test(flavor = "multi_thread")]
async fn a1_second_server_process_refused() {
    let db = TestMariaDb::fresh_set().await;
    let photos = TempDir::new();
    let first = Instance::start(&db, photos.path()).await;

    let (status, lines) = run_binary_to_exit(&db, photos.path()).await;
    assert!(!status.success(), "{status}: {lines:#?}");
    assert!(
        lines.iter().any(|line| line["level"] == "ERROR"
            && message(line).contains("held by another planner server")),
        "{lines:#?}"
    );
    let failed = events(&lines, "startup failed");
    assert_eq!(failed.len(), 1, "{lines:#?}");
    assert_eq!(failed[0]["fields"]["step"], "startup", "{lines:#?}");
    assert_eq!(migration_log(&lines), Vec::<&Value>::new(), "no step 3");

    let ready = first
        .client()
        .get("/ready")
        .send()
        .await
        .expect("GET /ready");
    assert_eq!(ready.status(), StatusCode::OK, "the first server serves on");

    first.stop().await;
    wait_instance_lock_free(&db).await;
    let mut second = Binary::spawn(&db, photos.path());
    let (status, lines) = tokio::task::spawn_blocking(move || {
        second.wait_for("ready");
        second.terminate()
    })
    .await
    .expect("the binary run");
    assert!(status.success(), "{status}: {lines:#?}");
    assert_eq!(events(&lines, "startup failed"), Vec::<&Value>::new());
}

/// O3, P9 (operations.md › Observability): `/ready` answers 503 before the startup sequence
/// has completed and 200 after it; 503 again when `IDataSource::ping` fails (pool closed);
/// 503 when the startup sequence was refused (a database newer than the binary). `/health`
/// answers 200 throughout.
#[tokio::test(flavor = "multi_thread")]
async fn o3_ready_503_until_ready() {
    let db = TestMariaDb::fresh_set().await;
    let photos = TempDir::new();

    let instance = Instance::serve(&db, photos.path(), |_| {}).await;
    let client = instance.client();
    let status = |path: &'static str| {
        let client = client.clone();
        async move { client.get(path).send().await.expect(path).status() }
    };
    assert_eq!(status("/health").await, StatusCode::OK);
    assert_eq!(status("/ready").await, StatusCode::SERVICE_UNAVAILABLE);
    instance.startup(None).await.expect("startup");
    assert_eq!(status("/ready").await, StatusCode::OK);
    // The runtime pool closed: the ping fails.
    instance.container.maintenance().shutdown().await;
    assert_eq!(status("/ready").await, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(status("/health").await, StatusCode::OK);
    instance.stop().await;
    wait_instance_lock_free(&db).await;

    // A refused startup leaves the server not ready.
    root_execute(
        &db,
        &["UPDATE planner.schema_version SET version = version + 1"],
    )
    .await;
    let instance = Instance::serve(&db, photos.path(), |_| {}).await;
    assert!(instance.startup(None).await.is_err(), "a newer database");
    let ready = instance
        .client()
        .get("/ready")
        .send()
        .await
        .expect("GET /ready");
    assert_eq!(ready.status(), StatusCode::SERVICE_UNAVAILABLE);
    instance.stop().await;
}

// ---------------------------------------------------------------------------------------------
// Migrations through the Maintenance unit
// ---------------------------------------------------------------------------------------------

/// D22 (database-schema.md › Detection; operations.md › Migration log): a central database at
/// a version above the binary's is refused by the `planner-server` process with
/// `migration_refused` (`database` `planner`, `reason` `database_newer`, found and expected
/// versions, remediation, no migration or checksum) and a non-zero exit, before any migration
/// starts; the same for a project database newer than the binary.
#[tokio::test(flavor = "multi_thread")]
async fn d22_newer_schema_refused_with_migration_refused() {
    let db = TestMariaDb::fresh_set().await;
    let photos = TempDir::new();
    let instance = Instance::start(&db, photos.path()).await;
    let owner = insert_user(&db, &NewUser::new("owner")).await;
    create_project(&instance, &db, "alpha", owner).await;
    instance.stop().await;
    wait_instance_lock_free(&db).await;

    // Each catalogue expects its last migration's number (D23).
    for (database, newer, restore, expected) in [
        (
            "planner",
            "UPDATE planner.schema_version SET version = version + 1",
            "UPDATE planner.schema_version SET version = version - 1",
            CENTRAL_SCHEMA_VERSION,
        ),
        (
            "planner_alpha",
            "UPDATE planner_alpha.schema_version SET version = version + 1",
            "UPDATE planner_alpha.schema_version SET version = version - 1",
            PROJECT_SCHEMA_VERSION,
        ),
    ] {
        root_execute(&db, &[newer]).await;
        let (status, lines) = run_binary_to_exit(&db, photos.path()).await;
        assert!(!status.success(), "{database}: {status}");
        let refused = events(&lines, "migration_refused");
        assert_eq!(refused.len(), 1, "{database}: {lines:#?}");
        let fields = &refused[0]["fields"];
        assert_eq!(refused[0]["level"], "ERROR");
        assert_eq!(refused[0]["target"], "planner::migration");
        assert_eq!(fields["database"], database);
        assert_eq!(fields["reason"], "database_newer");
        assert_eq!(fields["found_version"], expected + 1, "{fields}");
        assert_eq!(fields["expected_version"], expected, "{fields}");
        assert!(
            fields["remediation"]
                .as_str()
                .is_some_and(|text| text.contains("newer planner release")),
            "{fields}"
        );
        for absent in ["migration", "catalogue_checksum", "recorded_checksum"] {
            assert!(fields.get(absent).is_none(), "{absent}: {fields}");
        }
        assert_eq!(events(&lines, "migration_started"), Vec::<&Value>::new());
        assert_eq!(events(&lines, "ready"), Vec::<&Value>::new());
        root_execute(&db, &[restore]).await;
    }
}

/// D25, D26 (database-schema.md › Detection; operations.md › Migration log): the first start
/// on an empty `planner` logs `migration_plan` (version 0, step 0, expected version, the
/// pending migrations), then exactly one `migration_backup_assumed` (the first database to
/// migrate, its pending migrations) before the first `migration_started`, then
/// `migration_applied` and `schema_check_complete`. A later start with nothing pending logs a
/// `migration_plan` per database with no pending migration, no `migration_backup_assumed` and
/// no `migration_started`.
#[tokio::test(flavor = "multi_thread")]
async fn d25_backup_assumed_before_first_migration_and_absent_when_nothing_pending() {
    let db = TestMariaDb::fresh_set().await;
    let photos = TempDir::new();

    let first_run = LogCapture::default();
    let instance = Instance::start_with(&db, photos.path(), |_| {}, Some(&first_run)).await;
    let owner = insert_user(&db, &NewUser::new("owner")).await;
    create_project(&instance, &db, "alpha", owner).await;
    instance.stop().await;
    wait_instance_lock_free(&db).await;

    let lines = first_run.lines();
    let log = migration_log(&lines);
    let position = |event: &str| log.iter().position(|line| message(line) == event);
    let plan = position("migration_plan").expect("migration_plan");
    let backup = position("migration_backup_assumed").expect("migration_backup_assumed");
    let started = position("migration_started").expect("migration_started");
    let applied = position("migration_applied").expect("migration_applied");
    let complete = position("schema_check_complete").expect("schema_check_complete");
    assert!(
        plan < backup && backup < started && started < applied && applied < complete,
        "{log:#?}"
    );
    assert_eq!(events(&lines, "migration_backup_assumed").len(), 1);
    let plan = &log[plan]["fields"];
    assert_eq!(plan["database"], "planner");
    assert_eq!(plan["version"], 0);
    assert_eq!(plan["step"], 0);
    assert_eq!(plan["expected_version"], CENTRAL_SCHEMA_VERSION);
    let pending = plan["pending"].as_str().expect("pending").to_owned();
    assert!(pending.starts_with("1 "), "{plan}");
    let backup = &log[backup];
    assert_eq!(backup["level"], "WARN");
    assert_eq!(backup["fields"]["database"], "planner");
    assert_eq!(backup["fields"]["migrations"], pending.as_str());
    assert!(
        backup["fields"]["detail"]
            .as_str()
            .is_some_and(|text| text.contains("backup")),
        "{backup}"
    );

    let second_run = LogCapture::default();
    let instance = Instance::start_with(&db, photos.path(), |_| {}, Some(&second_run)).await;
    instance.stop().await;
    let lines = second_run.lines();
    let plans = events(&lines, "migration_plan");
    let databases: Vec<&str> = plans
        .iter()
        .map(|line| line["fields"]["database"].as_str().unwrap_or_default())
        .collect();
    assert_eq!(databases, ["planner", "planner_alpha"], "{lines:#?}");
    // Each database is at its catalogue's expected version (D23).
    for (plan, version) in plans
        .iter()
        .zip([CENTRAL_SCHEMA_VERSION, PROJECT_SCHEMA_VERSION])
    {
        assert_eq!(plan["fields"]["pending"], "", "{plan}");
        assert_eq!(plan["fields"]["version"], version, "{plan}");
    }
    assert_eq!(
        events(&lines, "migration_backup_assumed"),
        Vec::<&Value>::new()
    );
    assert_eq!(events(&lines, "migration_started"), Vec::<&Value>::new());
    assert_eq!(events(&lines, "schema_check_complete").len(), 1);
}

/// The `remediation` of `migration_failed` (operations.md › Migration log).
const FAILED_REMEDIATION: &str = "the step is pending and the next start retries it; fix the \
    cause reported in db_message (privileges, data rejected by the step, server settings), then \
    restart";

/// D20, D21, D22 (operations.md › Migration log; database-schema.md › History, Failure): a
/// migration step that fails (a runtime GRANT of the initial central migration, refused
/// because the migration account lost its GRANT OPTION on `planner`) makes the
/// `planner-server` process write `migration_failed` with every field of operations.md, as
/// the last line of the migration log, record `status = 'failed'` and the summary in
/// `schema_migrations.last_error`, leave `schema_version` at the last completed step, and exit
/// non-zero without serving. Once the privilege is back, the next start resumes at the failed
/// step and completes the migration (attempt 2).
#[tokio::test(flavor = "multi_thread")]
async fn d22_migration_failed_logged_with_every_field_and_non_zero_exit() {
    let db = TestMariaDb::fresh_set().await;
    let photos = TempDir::new();
    let migration_account = format!("'{}'@'{}'", db.migration.user, db.account_host);
    root_execute(
        &db,
        &[&format!(
            "REVOKE GRANT OPTION ON `planner`.* FROM {migration_account}"
        )],
    )
    .await;

    let (status, lines) = run_binary_to_exit(&db, photos.path()).await;
    assert!(!status.success(), "{status}: {lines:#?}");
    assert_eq!(events(&lines, "ready"), Vec::<&Value>::new());
    let log = migration_log(&lines);
    let last = log.last().expect("a migration log");
    assert_eq!(message(last), "migration_failed", "the last line: {log:#?}");
    assert_eq!(last["level"], "ERROR");
    let f = &last["fields"];
    let step = f["step"].as_u64().expect("step");
    let code = f["db_error_code"].as_u64().expect("db_error_code");
    let sqlstate = f["sqlstate"].as_str().expect("sqlstate");
    let db_message = f["db_message"].as_str().expect("db_message");
    assert_eq!(f["database"], "planner");
    assert_eq!(f["app_version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(f["from_version"], 0);
    assert_eq!(f["target_version"], CENTRAL_SCHEMA_VERSION);
    assert_eq!(f["migration"], 1);
    assert!(
        f["migration_name"].as_str().is_some_and(|s| !s.is_empty()),
        "{f}"
    );
    assert!(
        f["migration_app_version"]
            .as_str()
            .is_some_and(|s| !s.is_empty()),
        "{f}"
    );
    assert!(
        f["steps_total"].as_u64().expect("steps_total") > step,
        "{f}"
    );
    assert_eq!(f["step_kind"], "grant");
    assert!(
        f["statement"]
            .as_str()
            .is_some_and(|s| s.starts_with("GRANT ")),
        "{f}"
    );
    assert_eq!(sqlstate.len(), 5, "{f}");
    assert!(!db_message.is_empty(), "{f}");
    assert_eq!(f["transaction"], "not_transactional");
    assert_eq!(f["state_left"], format!("version 0, step {step}"));
    assert_eq!(f["remediation"], FAILED_REMEDIATION);
    let summary = format!("step {step}; code {code}; SQLSTATE {sqlstate}; {db_message}");
    assert_eq!(f["summary"], summary.as_str());
    // Only the `startup failed` line of `main` may follow (operations.md says the
    // `migration_failed` line is the last of the run; see the report of #124).
    let after: Vec<&str> = lines
        .iter()
        .skip_while(|line| message(line) != "migration_failed")
        .skip(1)
        .map(message)
        .collect();
    assert!(
        after.iter().all(|event| *event == "startup failed"),
        "{after:?}"
    );

    let mut root = RootSql::connect(&db).await;
    let version = root
        .rows("SELECT CAST(version AS CHAR), CAST(step AS CHAR) FROM planner.schema_version")
        .await;
    assert_eq!(
        version,
        [vec![Some("0".to_owned()), Some(step.to_string())]],
        "D20: the last completed step"
    );
    let history = root
        .rows(
            "SELECT CAST(status AS CHAR), CAST(attempts AS CHAR), last_error \
             FROM planner.schema_migrations WHERE version = 1",
        )
        .await;
    assert_eq!(
        history,
        [vec![
            Some("failed".to_owned()),
            Some("1".to_owned()),
            Some(summary.clone())
        ]]
    );
    root.execute(&format!(
        "GRANT CREATE, ALTER, DROP, SELECT, INSERT, UPDATE, DELETE ON `planner`.* \
         TO {migration_account} WITH GRANT OPTION"
    ))
    .await;
    root.close().await;

    let resumed = LogCapture::default();
    let instance = Instance::start_with(&db, photos.path(), |_| {}, Some(&resumed)).await;
    instance.stop().await;
    let lines = resumed.lines();
    // Migration 1 resumes (attempt 2), then every later migration runs (attempt 1).
    let started = events(&lines, "migration_started");
    assert_eq!(
        started.len(),
        usize::from(CENTRAL_SCHEMA_VERSION),
        "{lines:#?}"
    );
    assert_eq!(started[0]["fields"]["attempt"], 2);
    assert!(
        started[1..]
            .iter()
            .all(|line| line["fields"]["attempt"] == 1),
        "{lines:#?}"
    );
    let mut root = RootSql::connect(&db).await;
    let history = root
        .rows(
            "SELECT CAST(status AS CHAR), CAST(attempts AS CHAR) \
             FROM planner.schema_migrations WHERE version = 1",
        )
        .await;
    assert_eq!(
        history,
        [vec![Some("applied".to_owned()), Some("2".to_owned())]]
    );
    let version = root
        .rows("SELECT CAST(version AS CHAR), CAST(step AS CHAR) FROM planner.schema_version")
        .await;
    assert_eq!(
        version,
        [vec![
            Some(CENTRAL_SCHEMA_VERSION.to_string()),
            Some("0".to_owned())
        ]]
    );
    root.close().await;
}

/// The real migrator, except that step `fail_step` of migration 1 of the central catalogue
/// fails with `message` before running (database-schema.md › History: the migrator cuts the
/// summary to the column).
struct FailingMigrator {
    inner: SchemaMigrator,
    fail_step: u16,
    message: String,
}

impl ISchemaMigrator<MariaDb> for FailingMigrator {
    async fn inspect(&self, target: &SchemaTarget) -> Result<SchemaState, DataError> {
        self.inner.inspect(target).await
    }

    async fn bootstrap(&self, at: UtcDateTime) -> Result<(), DataError> {
        self.inner.bootstrap(at).await
    }

    fn database_name(&self, target: &SchemaTarget) -> String {
        self.inner.database_name(target)
    }

    fn catalogue(&self, kind: CatalogueKind) -> &CatalogueDescription {
        self.inner.catalogue(kind)
    }

    async fn start_migration(
        &self,
        target: &SchemaTarget,
        migration: u16,
        at: UtcDateTime,
    ) -> Result<(), DataError> {
        self.inner.start_migration(target, migration, at).await
    }

    async fn run_step(
        &self,
        target: &SchemaTarget,
        migration: u16,
        step: u16,
        at: UtcDateTime,
    ) -> Result<(), MigrationStepError> {
        if *target == SchemaTarget::Central && migration == 1 && step == self.fail_step {
            return Err(MigrationStepError {
                database: SchemaTarget::Central,
                migration,
                step,
                step_kind: Some(StepKind::Dml),
                undone: Some(StepUndone::RolledBack),
                statement: "SIGNAL SQLSTATE '45000'".to_owned(),
                db_error_code: Some(1644),
                sqlstate: Some("45000".to_owned()),
                message: self.message.clone(),
            });
        }
        self.inner.run_step(target, migration, step, at).await
    }

    async fn complete_migration(
        &self,
        target: &SchemaTarget,
        migration: u16,
        at: UtcDateTime,
    ) -> Result<(), DataError> {
        self.inner.complete_migration(target, migration, at).await
    }

    async fn record_failure(
        &self,
        target: &SchemaTarget,
        migration: u16,
        summary: &str,
    ) -> Result<(), DataError> {
        self.inner.record_failure(target, migration, summary).await
    }

    async fn close(&self) -> Result<(), DataError> {
        self.inner.close().await
    }
}

/// D21 (database-schema.md › History; operations.md › Migration log): a failure whose summary
/// exceeds 65,535 bytes is recorded in `schema_migrations.last_error` truncated on a UTF-8
/// character boundary to at most 65,535 bytes (here the boundary falls inside a 3-byte
/// character, so 65,534 bytes are kept), while the `migration_failed` line keeps the full
/// summary; the startup fails. The Maintenance unit runs over the real data layer; only the
/// failing step is injected.
#[tokio::test(flavor = "multi_thread")]
async fn d21_last_error_truncated_to_65535_bytes() {
    const LAST_ERROR_MAX: usize = 65_535;
    let db = TestMariaDb::fresh_set().await;
    let photos = TempDir::new();
    let config = mariadb_config(&db);
    let inner = SchemaMigrator::new(&config);
    let steps = inner.catalogue(CatalogueKind::Central).migrations[0].steps;
    let fail_step = steps - 1;

    // A summary longer than the column, whose 65,535th byte is inside a `€` (3 bytes).
    let prefix = format!("step {fail_step}; code 1644; SQLSTATE 45000; ");
    let pad = (0..3)
        .find(|pad| (LAST_ERROR_MAX - prefix.len() - pad) % 3 == 1)
        .expect("a padding");
    let message = format!("{}{}", "a".repeat(pad), "€".repeat(22_000));
    let summary = format!("{prefix}{message}");
    assert!(summary.len() > LAST_ERROR_MAX);
    let kept = summary.floor_char_boundary(LAST_ERROR_MAX);
    assert_eq!(
        kept,
        LAST_ERROR_MAX - 1,
        "the boundary is inside a character"
    );

    let pool = lazy_pool(&config);
    let maintenance = MaintenanceService::<MariaDb, _, _, _, _, _, _, _>::new(
        Arc::new(DataSource::new(pool.clone())),
        Arc::new(Clock::new()),
        Arc::new(central_repositories(&pool)),
        Arc::new(InstanceGuard::new(config.clone())),
        Arc::new(FailingMigrator {
            inner,
            fail_step,
            message,
        }),
        Arc::new(ProjectProvisioner::new(&config)),
        Arc::new(PhotoStore::new(photos.path())),
        MaintenanceSettings {
            session_idle_timeout: Duration::from_hours(8),
            session_absolute_timeout: Duration::from_hours(7 * 24),
            photo_delete_delay: Duration::from_hours(48),
        },
    );
    let capture = LogCapture::default();
    let outcome = maintenance
        .startup()
        .with_subscriber(capture.dispatch())
        .await;
    assert!(outcome.is_err(), "the startup fails");
    drop(maintenance);
    pool.close().await;

    let lines = capture.lines();
    let failed = events(&lines, "migration_failed");
    assert_eq!(failed.len(), 1, "{}", lines.len());
    assert_eq!(
        failed[0]["fields"]["summary"].as_str().map(str::len),
        Some(summary.len()),
        "the log keeps the full summary"
    );
    assert_eq!(failed[0]["fields"]["summary"], summary.as_str());

    let mut root = RootSql::connect(&db).await;
    let stored = root
        .rows(
            "SELECT CAST(status AS CHAR), CAST(LENGTH(last_error) AS CHAR), last_error \
             FROM planner.schema_migrations WHERE version = 1",
        )
        .await;
    root.close().await;
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0][0].as_deref(), Some("failed"));
    assert_eq!(stored[0][1].as_deref(), Some("65534"));
    assert!(
        stored[0][2].as_deref() == Some(&summary[..kept]),
        "last_error is the summary truncated on a character boundary"
    );
}

/// D24 (database-schema.md; testing.md › Migrations): after the startup sequence, no schema
/// query and no migration statement is issued. With the statements of the set recorded, `/health`,
/// `/ready`, a token request, a WEBSITE page and both periodic parts issue no statement on the
/// migration account and no statement naming `schema_version`, `schema_migrations` or
/// `information_schema`; the migration connection is closed (no session of the migration
/// account remains).
#[tokio::test(flavor = "multi_thread")]
async fn d24_no_schema_query_after_startup() {
    let db = TestMariaDb::fresh_set().await;
    let photos = TempDir::new();
    let instance = Instance::start(&db, photos.path()).await;
    let owner = insert_user(&db, &NewUser::new("owner")).await;
    create_project(&instance, &db, "alpha", owner).await;
    let session = insert_session(&db, &NewSession::new(owner)).await;
    let mut fixtures = Fixtures::connect(&db).await;
    let token = fixtures.insert_token(&NewToken::new(owner)).await;
    fixtures.close().await;

    let mut root = RootSql::connect(&db).await;
    let deadline = Instant::now() + Duration::from_secs(5);
    let migration_sessions = format!(
        "SELECT COUNT(*) FROM information_schema.PROCESSLIST WHERE USER = '{}'",
        db.migration.user
    );
    while root.count(&migration_sessions).await != 0 {
        assert!(
            Instant::now() < deadline,
            "the migration connection is still open"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    db.tap().record();

    let client = instance.client();
    for (path, expected) in [("/health", StatusCode::OK), ("/ready", StatusCode::OK)] {
        let response = client.get(path).send().await.expect(path);
        assert_eq!(response.status(), expected, "{path}");
    }
    let response = client
        .api(Method::GET, "/api/v1/projects/alpha/workitems", &token)
        .send()
        .await
        .expect("GET workitems");
    assert_eq!(response.status(), StatusCode::OK);
    let response = client
        .web(Method::GET, "/", &session)
        .send()
        .await
        .expect("GET /");
    // The home of a user with a current project is a 303 to its Overview (web-api.md WEBSITE
    // routes, `/`; FR-PRJ-016, FR-PRJ-017).
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(
        response
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|v| v.to_str().ok()),
        Some("/projects/alpha")
    );
    let response = client
        .web(Method::GET, "/projects/alpha", &session)
        .send()
        .await
        .expect("GET /projects/alpha");
    assert_eq!(response.status(), StatusCode::OK);
    let maintenance = instance.services().maintenance();
    maintenance.purge_sessions().await.expect("session purge");
    maintenance.sweep_photos().await.expect("photo sweep");

    let logged = db.tap().recorded();
    let still_open = root.count(&migration_sessions).await;
    root.close().await;
    instance.stop().await;

    assert!(
        logged.iter().any(|s| s.account == db.runtime.user),
        "the statements of the runtime pool are recorded"
    );
    let offending: Vec<&Statement> = logged
        .iter()
        .filter(|statement| {
            let sql = statement.sql.to_lowercase();
            statement.account != db.admin.user
                && (statement.account == db.migration.user
                    || sql.contains("schema_version")
                    || sql.contains("schema_migrations")
                    || sql.contains("information_schema"))
        })
        .collect();
    assert_eq!(offending, Vec::<&Statement>::new());
    assert_eq!(still_open, 0, "no migration session");
}

// ---------------------------------------------------------------------------------------------
// Recovery
// ---------------------------------------------------------------------------------------------

/// The table-level grants of the runtime account on `planner_<project>`.
fn grants_sql(project: &str) -> String {
    format!("SELECT COUNT(*) FROM mysql.tables_priv WHERE Db = 'planner_{project}'")
}

/// The statements that revoke the table-level grants on `planner_<project>`, those of the tables whose
/// names come before `before` only, unless it is empty.
async fn revocations(db: &DbSet, project: &str, before: &str) -> Vec<String> {
    let mut root = RootSql::connect(db).await;
    let sql = format!(
        "SELECT DISTINCT Table_name, User, Host FROM mysql.tables_priv \
         WHERE Db = 'planner_{project}' AND ('{before}' = '' OR Table_name < '{before}')"
    );
    let rows = root.rows(&sql).await;
    root.close().await;
    assert!(!rows.is_empty(), "{project} has grants");
    rows.into_iter()
        .map(|row| {
            let [table, user, host] = [0, 1, 2].map(|i| row[i].clone().expect("not NULL"));
            format!("REVOKE ALL PRIVILEGES ON `planner_{project}`.`{table}` FROM '{user}'@'{host}'")
        })
        .collect()
}

/// Whether `planner_<project>` exists.
fn database_sql(project: &str) -> String {
    format!(
        "SELECT COUNT(*) FROM information_schema.SCHEMATA WHERE SCHEMA_NAME = 'planner_{project}'"
    )
}

/// data-integrity-and-concurrency.md › Project provisioning and deletion (Recovery);
/// architecture.md › Startup sequence step 4: at startup, every project left by a crashed
/// sequence is recovered, at each step it can be left in.
///
/// * `provisioning`, crashed after creation step 1 (row only, no database, no grant);
/// * `provisioning`, crashed inside step 2 (database created, no table, no grant);
/// * `provisioning`, crashed after step 2 (database, tables and grants complete);
/// * `deleting`, crashed after deletion step 1 (database and grants intact, the roles still
///   there);
/// * `deleting`, crashed inside step 2 (part of the grants revoked, database present);
/// * `deleting`, crashed after step 2 (grants revoked, database dropped, row left).
///
/// Each is rolled back or completed: its grants revoked, its database dropped, its row deleted
/// with its roles and token grants (FR-AUTH-020), with no audit entry; one `recovering` and one
/// `project recovered` line each. An `active` project is untouched. A second start finds
/// nothing to recover.
#[tokio::test(flavor = "multi_thread")]
async fn recovery_of_projects_left_in_provisioning_and_deleting_at_each_step() {
    const RECOVERED: [(&str, &str); 6] = [
        ("prov1", "provisioning"),
        ("prov2", "provisioning"),
        ("prov3", "provisioning"),
        ("del1", "deleting"),
        ("del2", "deleting"),
        ("del3", "deleting"),
    ];
    let db = TestMariaDb::fresh_set().await;
    let photos = TempDir::new();
    let instance = Instance::start(&db, photos.path()).await;
    let owner = insert_user(&db, &NewUser::new("owner")).await;
    let control = create_project(&instance, &db, "control", owner).await;
    let mut ids = Vec::new();
    for (name, _) in RECOVERED {
        ids.push(create_project(&instance, &db, name, owner).await);
    }
    let mut fixtures = Fixtures::connect(&db).await;
    fixtures.insert_token(&NewToken::new(owner)).await;
    fixtures.close().await;
    instance.stop().await;
    wait_instance_lock_free(&db).await;

    let control_grants = root_count(&db, &grants_sql("control")).await;
    assert!(
        control_grants > 0,
        "provisioning grants the runtime account"
    );
    let mut crash = Vec::new();
    for (name, state) in RECOVERED {
        crash.push(format!(
            "UPDATE planner.projects SET state = '{state}' WHERE name = '{name}'"
        ));
        if state == "provisioning" {
            // The owner roles are inserted by creation step 3, which never ran.
            crash.push(format!(
                "DELETE FROM planner.project_roles WHERE project_id = \
                 (SELECT id FROM planner.projects WHERE name = '{name}')"
            ));
        }
    }
    // prov1, prov2 and del3: no grant; del2: part of the grants revoked.
    for (name, before) in [("prov1", ""), ("prov2", ""), ("del2", "m"), ("del3", "")] {
        crash.extend(revocations(&db, name, before).await);
    }
    for statement in [
        // prov1: no database.
        "DROP DATABASE planner_prov1",
        // prov2: the database just created, no table.
        "DROP DATABASE planner_prov2",
        "CREATE DATABASE planner_prov2",
        // del3: the database dropped.
        "DROP DATABASE planner_del3",
    ] {
        crash.push(statement.to_owned());
    }
    let crash: Vec<&str> = crash.iter().map(String::as_str).collect();
    root_execute(&db, &crash).await;
    let del2_grants = root_count(&db, &grants_sql("del2")).await;
    assert!(
        del2_grants > 0 && del2_grants < control_grants,
        "del2 keeps part of its grants: {del2_grants}"
    );
    let audit_before = root_count(&db, "SELECT COUNT(*) FROM planner.audit_log").await;

    let capture = LogCapture::default();
    let instance = Instance::start_with(&db, photos.path(), |_| {}, Some(&capture)).await;
    let lines = capture.lines();
    let mut fixtures = Fixtures::connect(&db).await;
    for ((name, state), id) in RECOVERED.iter().zip(&ids) {
        assert_eq!(
            root_count(
                &db,
                &format!("SELECT COUNT(*) FROM planner.projects WHERE name = '{name}'")
            )
            .await,
            0,
            "{name}: row deleted"
        );
        assert_eq!(
            root_count(&db, &database_sql(name)).await,
            0,
            "{name}: dropped"
        );
        assert_eq!(
            root_count(&db, &grants_sql(name)).await,
            0,
            "{name}: revoked"
        );
        assert_eq!(fixtures.role_count(*id).await, 0, "{name}");
        for event in [
            "recovering a project left by an interrupted sequence",
            "project recovered",
        ] {
            let found = events(&lines, event)
                .into_iter()
                .filter(|line| line["fields"]["project"] == *name)
                .collect::<Vec<_>>();
            assert_eq!(found.len(), 1, "{name}: {event}");
            assert_eq!(found[0]["fields"]["state"], *state, "{name}: {event}");
        }
    }
    assert_eq!(
        root_text(
            &db,
            "SELECT CAST(state AS CHAR) FROM planner.projects WHERE name = 'control'"
        )
        .await
        .as_deref(),
        Some("active")
    );
    assert_eq!(root_count(&db, &database_sql("control")).await, 1);
    assert_eq!(
        root_count(&db, &grants_sql("control")).await,
        control_grants
    );
    assert_eq!(fixtures.role_count(control).await, 1);
    fixtures.close().await;
    assert_eq!(
        root_count(&db, "SELECT COUNT(*) FROM planner.audit_log").await,
        audit_before,
        "recovery writes no audit entry"
    );
    instance.stop().await;
    wait_instance_lock_free(&db).await;

    let capture = LogCapture::default();
    let instance = Instance::start_with(&db, photos.path(), |_| {}, Some(&capture)).await;
    instance.stop().await;
    assert_eq!(
        events(&capture.lines(), "project recovered"),
        Vec::<&Value>::new(),
        "nothing left to recover"
    );
}

// ---------------------------------------------------------------------------------------------
// Photos
// ---------------------------------------------------------------------------------------------

/// A 4 × 2 RGB PNG.
const PNG: [u8; 73] = [
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x04, 0x00, 0x00, 0x00, 0x02, 0x08, 0x02, 0x00, 0x00, 0x00, 0xf0, 0xca, 0xea,
    0x34, 0x00, 0x00, 0x00, 0x10, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x38, 0x21, 0x27, 0x07,
    0x47, 0x0c, 0xc8, 0x1c, 0x00, 0x6f, 0x0a, 0x08, 0x21, 0x06, 0xa5, 0xd2, 0x76, 0x00, 0x00, 0x00,
    0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

/// The lowercase hex of `key`: the photo file name (architecture.md › User photo storage).
fn key_hex(key: &PhotoKey) -> String {
    let mut hex = String::with_capacity(32);
    for byte in key.as_bytes() {
        // Writing to a `String` cannot fail.
        let _ = write!(hex, "{byte:02x}");
    }
    hex
}

/// Where a simulated crash interrupts a photo replacement (architecture.md › User photo
/// storage, Replacement order).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Crash {
    /// Inside step 1: `<key>.tmp` written, not yet renamed.
    BeforeRename,
    /// After step 1: `<key>` written; the old file not touched.
    AfterWrite,
    /// After step 2: the old file touched; step 3 never commits.
    AfterTouch,
}

/// The real photo store, interrupted at `crash`.
struct CrashingStore {
    inner: PhotoStore,
    dir: PathBuf,
    crash: Crash,
}

fn crashed() -> DataError {
    DataError::Other(Box::new(io::Error::other("simulated crash")))
}

impl IPhotoStore for CrashingStore {
    async fn write(&self, key: &PhotoKey, content: &[u8]) -> Result<(), DataError> {
        if self.crash == Crash::BeforeRename {
            std::fs::write(self.dir.join(format!("{}.tmp", key_hex(key))), content)
                .expect("write the temporary file");
            return Err(crashed());
        }
        self.inner.write(key, content).await?;
        if self.crash == Crash::AfterWrite {
            return Err(crashed());
        }
        Ok(())
    }

    async fn read(&self, key: &PhotoKey) -> Result<Option<Vec<u8>>, DataError> {
        self.inner.read(key).await
    }

    async fn touch(&self, key: &PhotoKey, at: UtcDateTime) -> Result<bool, DataError> {
        let touched = self.inner.touch(key, at).await?;
        if self.crash == Crash::AfterTouch {
            return Err(crashed());
        }
        Ok(touched)
    }

    async fn list(&self) -> Result<Vec<PhotoFile>, DataError> {
        self.inner.list().await
    }

    async fn delete(&self, name: &PhotoFileName) -> Result<bool, DataError> {
        self.inner.delete(name).await
    }
}

/// The names of the files in `dir`.
fn files_in(dir: &Path) -> BTreeSet<String> {
    std::fs::read_dir(dir)
        .expect("read the photo directory")
        .map(|entry| {
            entry
                .expect("a directory entry")
                .file_name()
                .into_string()
                .expect("a UTF-8 name")
        })
        .collect()
}

/// Sets the modification time of `dir/name` to `age` ago (T10: offsets from the real time).
fn backdate(dir: &Path, name: &str, age: Duration) {
    std::fs::File::options()
        .write(true)
        .open(dir.join(name))
        .and_then(|file| file.set_modified(SystemTime::now() - age))
        .unwrap_or_else(|e| panic!("backdate {name}: {e}"));
}

/// The modification time of `dir/name`, as an age.
fn age_of(dir: &Path, name: &str) -> Duration {
    let modified = std::fs::metadata(dir.join(name))
        .and_then(|m| m.modified())
        .expect("a modification time");
    SystemTime::now()
        .duration_since(modified)
        .unwrap_or(Duration::ZERO)
}

/// The hex of `users.photo_key` of user `id`.
async fn photo_key_of(db: &DbSet, id: u32) -> Option<String> {
    root_text(
        db,
        &format!("SELECT LOWER(HEX(photo_key)) FROM planner.users WHERE id = {id}"),
    )
    .await
}

/// FR-IDN-006 (architecture.md › User photo storage, Replacement order; testing.md › Photos):
/// a replacement interrupted inside step 1, after step 1 or after step 2 fails, leaves
/// `photo_key` on the old key, the old file in place and served, and every other file in the
/// directory unreferenced; a completed replacement keeps the old file (touched at step 2) for
/// the delay. The sweep then deletes exactly the unreferenced files older than the delay.
#[tokio::test(flavor = "multi_thread")]
async fn photo_replacement_crash_between_steps_leaves_only_unreferenced_files() {
    const DAY2: Duration = Duration::from_hours(49);
    let db = TestMariaDb::fresh_set().await;
    let photos = TempDir::new();
    let dir = photos.path();
    let instance = Instance::start(&db, dir).await;
    let user = insert_user(&db, &NewUser::new("pictured")).await;
    let session = insert_session(&db, &NewSession::new(user)).await;
    let caller = session_caller(instance.services(), &session).await;
    let input = PhotoInput {
        content: PNG.to_vec(),
    };
    instance
        .services()
        .identity()
        .set_own_photo(&caller, &input)
        .await
        .expect("the first photo");
    let old = photo_key_of(&db, user).await.expect("a photo key");
    assert_eq!(files_in(dir), BTreeSet::from([old.clone()]));

    let config = mariadb_config(&db);
    let pool = lazy_pool(&config);
    for crash in [Crash::BeforeRename, Crash::AfterWrite, Crash::AfterTouch] {
        backdate(dir, &old, DAY2);
        let identity = IdentityService::<MariaDb, _, _, _, _, _>::new(
            Arc::new(DataSource::new(pool.clone())),
            Arc::new(Clock::new()),
            Arc::new(central_repositories(&pool)),
            Arc::new(
                IdentityProvider::new(IdentityProviderConfig {
                    issuer: OIDC_ISSUER.to_owned(),
                    client_id: "planner".to_owned(),
                    client_secret: "planner-test-secret".to_owned(),
                    redirect_url: format!("{PUBLIC_URL}/auth/callback"),
                    endpoints: None,
                })
                .expect("identity provider"),
            ),
            Arc::new(CrashingStore {
                inner: PhotoStore::new(dir),
                dir: dir.to_path_buf(),
                crash,
            }),
            IdpSubject::new(FIRST_ADMIN_SUB).expect("subject"),
            Duration::from_hours(7 * 24),
            planner_web::website::oauth::CONSENT_PATH.to_owned(),
        );
        assert!(
            identity.set_own_photo(&caller, &input).await.is_err(),
            "{crash:?}: the replacement fails"
        );
        assert_eq!(
            photo_key_of(&db, user).await.as_deref(),
            Some(old.as_str()),
            "{crash:?}"
        );
        let served = instance
            .services()
            .identity()
            .user_photo(&caller, user)
            .await
            .expect("read the photo: the old photo is served");
        assert!(!served.is_empty(), "{crash:?}: the old photo is served");
        let files = files_in(dir);
        assert!(files.contains(&old), "{crash:?}: {files:?}");
        let extra = files.len() - 1;
        assert_eq!(
            extra, 1,
            "{crash:?}: one new unreferenced file each: {files:?}"
        );
        let expect_touched = crash == Crash::AfterTouch;
        assert_eq!(
            age_of(dir, &old) < Duration::from_hours(1),
            expect_touched,
            "{crash:?}: step 2 touches the old file"
        );
        // The sweep: the new file is unreferenced; the old one is referenced.
        let new = files
            .iter()
            .find(|name| **name != old)
            .expect("new")
            .clone();
        match crash {
            Crash::BeforeRename => assert_eq!(new.len(), 36, "{new}: <key>.tmp"),
            Crash::AfterWrite | Crash::AfterTouch => assert_eq!(new.len(), 32, "{new}"),
        }
        backdate(dir, &new, DAY2);
        backdate(dir, &old, DAY2);
        instance
            .services()
            .maintenance()
            .sweep_photos()
            .await
            .expect("photo sweep");
        assert_eq!(files_in(dir), BTreeSet::from([old.clone()]), "{crash:?}");
    }
    pool.close().await;

    // A completed replacement: the old file stays until it is older than the delay.
    backdate(dir, &old, DAY2);
    instance
        .services()
        .identity()
        .set_own_photo(&caller, &input)
        .await
        .expect("a replacement");
    let new = photo_key_of(&db, user).await.expect("a photo key");
    assert_ne!(new, old);
    let maintenance = instance.services().maintenance();
    maintenance.sweep_photos().await.expect("photo sweep");
    assert_eq!(files_in(dir), BTreeSet::from([old.clone(), new.clone()]));
    backdate(dir, &old, DAY2);
    maintenance.sweep_photos().await.expect("photo sweep");
    assert_eq!(files_in(dir), BTreeSet::from([new]));
    instance.stop().await;
}

/// Architecture.md › Periodic tasks (photo sweep), User photo storage: the sweep deletes every
/// `<key>` or `<key>.tmp` file whose key is not a current `photo_key` and whose modification
/// time is older than `PLANNER_PHOTO_DELETE_DELAY` (48 h); a referenced file and its `.tmp`
/// are kept however old, an unreferenced file younger than the delay is kept, and a file with
/// any other name is never touched. The sweep runs in the periodic task and once at startup
/// (step 7).
#[tokio::test(flavor = "multi_thread")]
async fn photo_sweep_deletes_only_unreferenced_files_older_than_the_delay() {
    let db = TestMariaDb::fresh_set().await;
    let photos = TempDir::new();
    let dir = photos.path();
    let instance = Instance::start(&db, dir).await;
    let user = insert_user(&db, &NewUser::new("pictured")).await;
    let session = insert_session(&db, &NewSession::new(user)).await;
    let caller = session_caller(instance.services(), &session).await;
    instance
        .services()
        .identity()
        .set_own_photo(
            &caller,
            &PhotoInput {
                content: PNG.to_vec(),
            },
        )
        .await
        .expect("a photo");
    let referenced = photo_key_of(&db, user).await.expect("a photo key");

    let unreferenced = |n: u8| format!("{n:02x}").repeat(16);
    let files = [
        (referenced.clone(), 72, true),
        (format!("{referenced}.tmp"), 72, true),
        (unreferenced(1), 49, false),
        (format!("{}.tmp", unreferenced(2)), 49, false),
        (unreferenced(3), 47, true),
        (format!("{}.tmp", unreferenced(4)), 47, true),
        ("README".to_owned(), 72, true),
        ("ab".repeat(16).to_uppercase(), 72, true),
        (format!("{}.bak", unreferenced(6)), 72, true),
    ];
    for (name, hours, _) in &files {
        if !dir.join(name).exists() {
            std::fs::write(dir.join(name), b"x").expect("write a file");
        }
        backdate(dir, name, Duration::from_hours(*hours));
    }
    instance
        .services()
        .maintenance()
        .sweep_photos()
        .await
        .expect("photo sweep");
    let kept: BTreeSet<String> = files
        .iter()
        .filter(|(_, _, kept)| *kept)
        .map(|(name, _, _)| name.clone())
        .collect();
    assert_eq!(files_in(dir), kept);
    instance.stop().await;
    wait_instance_lock_free(&db).await;

    // Step 7: the sweep at startup.
    let late = unreferenced(7);
    std::fs::write(dir.join(&late), b"x").expect("write a file");
    backdate(dir, &late, Duration::from_hours(49));
    let instance = Instance::start(&db, dir).await;
    assert_eq!(files_in(dir), kept, "swept at startup");
    instance.stop().await;
}

// ---------------------------------------------------------------------------------------------
// Session purge
// ---------------------------------------------------------------------------------------------

/// SE2 (architecture.md › Periodic tasks; security.md › Website sessions): the session purge
/// deletes the sessions whose `lastseendt` is older than the idle timeout and those whose
/// `createddt` is older than the absolute timeout, and keeps the others; it runs in the
/// periodic task and once at startup (step 7). Timeouts here: idle 1 h, absolute 4 h; rows
/// are 10 minutes past or short of each limit (T10).
#[tokio::test(flavor = "multi_thread")]
async fn se2_session_purge_by_each_timeout() {
    const IDLE: i64 = 3_600;
    const ABSOLUTE: i64 = 4 * 3_600;
    const MARGIN: i64 = 600;
    let db = TestMariaDb::fresh_set().await;
    let photos = TempDir::new();
    let configure = |config: &mut Config| {
        config.session_idle_timeout = Duration::from_hours(1);
        config.session_absolute_timeout = Duration::from_hours(4);
    };
    let instance = Instance::start_with(&db, photos.path(), configure, None).await;
    let user = insert_user(&db, &NewUser::new("visitor")).await;
    // (created, last seen) offsets in seconds, and whether the purge keeps the session.
    let cases = [
        ("fresh", -MARGIN, -MARGIN, true),
        ("idle_over", -2 * IDLE, -IDLE - MARGIN, false),
        ("idle_under", -2 * IDLE, -IDLE + MARGIN, true),
        ("absolute_over", -ABSOLUTE - MARGIN, -60, false),
        ("absolute_under", -ABSOLUTE + MARGIN, -60, true),
    ];
    let insert_cases = async || {
        let mut fixtures = Fixtures::connect(&db).await;
        let mut inserted = Vec::new();
        for (name, created, seen, kept) in cases {
            let session = fixtures
                .insert_session(&NewSession::new(user).at(created, seen))
                .await;
            inserted.push((name, session, kept));
        }
        fixtures.close().await;
        inserted
    };
    let check = async |inserted: &[(&str, SessionFixture, bool)], when: &str| {
        let mut fixtures = Fixtures::connect(&db).await;
        for (name, session, kept) in inserted {
            assert_eq!(
                fixtures.session_row(&session.cookie).await.is_some(),
                *kept,
                "{when}: {name}"
            );
        }
        fixtures.close().await;
    };

    // The periodic part.
    let sessions = insert_cases().await;
    instance
        .services()
        .maintenance()
        .purge_sessions()
        .await
        .expect("session purge");
    check(&sessions, "periodic").await;
    instance.stop().await;
    wait_instance_lock_free(&db).await;

    // Step 7: the purge at startup.
    let sessions = insert_cases().await;
    let instance = Instance::start_with(&db, photos.path(), configure, None).await;
    check(&sessions, "at startup").await;
    instance.stop().await;
}

// ---------------------------------------------------------------------------------------------
// User search
// ---------------------------------------------------------------------------------------------

/// A user row with the given name, display name and e-mail.
fn person(
    subject: &str,
    name: Option<&str>,
    displayname: Option<&str>,
    email: Option<&str>,
) -> NewUser {
    NewUser {
        idp_subject: subject.to_owned(),
        name: name.map(str::to_owned),
        email: email.map(str::to_owned),
        displayname: displayname.map(str::to_owned),
        is_admin: false,
        is_deactivated: false,
    }
}

/// FR-ACC-019, FR-ACC-020 (testing.md › Search), end to end over the WEB API as the CLI uses
/// it, by a project `owner`:
///
/// * case and accent insensitivity, the [S58] cases: `versao` and `VERSÃO` find `Versão`,
///   `ana s` finds `ANA SILVA`, `jose` finds `José Ribeiro` and `Ｊｏｓé`, `ribe` finds
///   `José Ribeiro`, `ße` finds `Straße` while `strasse` does not;
/// * a match on the name, the display name or the e-mail;
/// * escaping: `a_b` finds `a_b` and not `axb`; `0%` finds `100%` and not `100 x`; `w!x`
///   finds `wow!x` and not `wowx`;
/// * minimum length: ` a ` and `é` (1 code point after trimming) refused with 400
///   `VALIDATION_FAILED`, `TOO_SHORT`, FR-ACC-020;
/// * order by the name to display ignoring case and accents, ties by id, a nameless user
///   ordered as `User #<id>` with `display` null; a deactivated user absent;
/// * the 20-result cap: 21 matches give 20 and `more`, 20 matches give 20 and no `more`;
/// * a `member` and a `viewer` are refused with 403 `FORBIDDEN`.
#[tokio::test(flavor = "multi_thread")]
async fn fr_acc_019_020_user_search_end_to_end() {
    let server = TestServer::start().await;
    let admin = server.admin("zz-admin").await;
    let owner = server.user("zz-owner").await;
    let member = server.user("zz-member").await;
    let viewer = server.user("zz-viewer").await;
    let admin_session = server.session(admin).await;
    server
        .create_project(&admin_session, "srch", &[owner])
        .await;
    let admin_caller = server.session_caller(&admin_session).await;
    for (user, role) in [(member, "member"), (viewer, "viewer")] {
        server
            .services()
            .access()
            .add_member(
                &admin_caller,
                "srch",
                &NewMemberInput {
                    user: Some(UserInput::from(user)),
                    role: Some(role.to_owned()),
                },
            )
            .await
            .unwrap_or_else(|e| panic!("add {role}: {}", e.detail()));
    }

    let add = async |subject: &str, name: Option<&str>, display: Option<&str>, email: &str| {
        server
            .insert_user(&person(subject, name, display, Some(email)))
            .await
    };
    let versao = add("u-versao", None, Some("Versão Final"), "v1@corp.test").await;
    let ana = add("u-ana", Some("ANA SILVA"), None, "as@corp.test").await;
    let under = add("u-under", None, Some("Under a_b"), "u1@corp.test").await;
    add("u-underx", None, Some("Under axb"), "u2@corp.test").await;
    let percent = add("u-pct", None, Some("Load 100% done"), "p1@corp.test").await;
    add("u-pctx", None, Some("Load 100 x done"), "p2@corp.test").await;
    let bang = add("u-bang", None, Some("wow!x"), "b1@corp.test").await;
    add("u-bangx", None, Some("wowx"), "b2@corp.test").await;
    let jose = add("u-jose", Some("José Ribeiro"), None, "j1@corp.test").await;
    let fullwidth = add("u-full", None, Some("Ｊｏｓé"), "j2@corp.test").await;
    let strasse = add("u-strasse", None, Some("Straße"), "s1@corp.test").await;
    let mail = add("u-mail", None, Some("Quiet"), "mailonly@corp.test").await;

    let alpha = add("o-1", None, Some("alpha"), "o1.orderx@corp.test").await;
    let victor = add("o-2", None, Some("Victor"), "o2.orderx@corp.test").await;
    let delta1 = add("o-3", None, Some("Delta"), "o3.orderx@corp.test").await;
    let bravo = add("o-4", None, Some("bravo"), "o4.orderx@corp.test").await;
    let nameless = server
        .insert_user(&person("o-5", None, None, Some("o5.orderx@corp.test")))
        .await;
    let alvaro = add("o-6", None, Some("Álvaro"), "o6.orderx@corp.test").await;
    let delta2 = add("o-7", None, Some("Delta"), "o7.orderx@corp.test").await;
    let charlie = add("o-8", Some("charlie"), None, "o8.orderx@corp.test").await;
    let mut ghost = person("o-9", None, Some("Ghost"), Some("o9.orderx@corp.test"));
    ghost.is_deactivated = true;
    server.insert_user(&ghost).await;

    let mut cap21 = Vec::new();
    for i in 0..21 {
        cap21.push(
            add(
                &format!("c21-{i}"),
                None,
                Some(&format!("Bulk A {i:02}")),
                &format!("a{i}@cap21.test"),
            )
            .await,
        );
    }
    let mut cap20 = Vec::new();
    for i in 0..20 {
        cap20.push(
            add(
                &format!("c20-{i}"),
                None,
                Some(&format!("Bulk B {i:02}")),
                &format!("b{i}@cap20.test"),
            )
            .await,
        );
    }

    let client = server.client();
    let owner_token = server.token(owner).await;
    let search = async |term: &str, token: &support::TokenFixture| {
        let path = format!(
            "/api/v1/projects/srch/user-search?{}",
            form_urlencoded(&[("q", term)])
        );
        let response = client
            .api(Method::GET, &path, token)
            .send()
            .await
            .expect("GET user-search");
        let status = response.status();
        let body: Value = response.json().await.expect("a JSON body");
        (status, body)
    };
    let found = async |term: &str| {
        let (status, body) = search(term, &owner_token).await;
        assert_eq!(status, StatusCode::OK, "{term}: {body}");
        let ids: Vec<u32> = body["items"]
            .as_array()
            .expect("items")
            .iter()
            .map(|item| u32::try_from(item["id"].as_u64().expect("id")).expect("u32"))
            .collect();
        (ids, body)
    };

    // [S58] cases and the three fields.
    for (term, expected) in [
        ("versao", vec![versao]),
        ("VERSÃO", vec![versao]),
        ("ana s", vec![ana]),
        ("ribe", vec![jose]),
        ("strasse", vec![]),
        ("ße", vec![strasse]),
        ("MAILONLY", vec![mail]),
        ("a_b", vec![under]),
        ("0%", vec![percent]),
        ("w!x", vec![bang]),
    ] {
        assert_eq!(found(term).await.0, expected, "{term}");
    }
    let (jose_ids, _) = found("jose").await;
    assert_eq!(
        jose_ids.iter().copied().collect::<BTreeSet<u32>>(),
        BTreeSet::from([jose, fullwidth]),
        "jose"
    );

    // Minimum length after trimming.
    for term in [" a ", "é"] {
        let (status, body) = search(term, &owner_token).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{term}: {body}");
        assert_eq!(body["code"], "VALIDATION_FAILED", "{term}: {body}");
        assert_eq!(body["errors"][0]["code"], "TOO_SHORT", "{term}: {body}");
        assert_eq!(
            body["errors"][0]["requirement"], "FR-ACC-020",
            "{term}: {body}"
        );
    }

    // Order, ties, a nameless user, a deactivated user.
    let (ids, body) = found("orderx").await;
    assert_eq!(
        ids,
        [
            alpha, alvaro, bravo, charlie, delta1, delta2, nameless, victor
        ],
        "{body}"
    );
    assert_eq!(body["items"][6], json!({"id": nameless, "display": null}));
    assert_eq!(body["items"][1], json!({"id": alvaro, "display": "Álvaro"}));
    assert_eq!(body["more"], false);

    // The cap.
    let (ids, body) = found("cap21").await;
    assert_eq!(ids, cap21[..20], "{body}");
    assert_eq!(body["more"], true);
    let (ids, body) = found("cap20").await;
    assert_eq!(ids, cap20, "{body}");
    assert_eq!(body["more"], false);

    // `member` and `viewer` refused.
    for user in [member, viewer] {
        let token = server.token(user).await;
        let (status, body) = search("orderx", &token).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
        assert_eq!(body["code"], "FORBIDDEN", "{body}");
    }

    server.stop().await;
}
