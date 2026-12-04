//! The real `planner-server` binary over a fresh `planner-testkit` database set (testing.md,
//! End-to-end CLI tests; T3, T8: Linux only).
//!
//! The binary is built before the tests (`cargo build -p planner-server`) and named by
//! `PLANNER_E2E_SERVER_BIN`; a test fails when the variable is absent. The server listens on
//! a free loopback port and the CLI connects over `http://127.0.0.1`, which both sides accept
//! for loopback. Users and tokens are rows inserted through `planner-testkit` (token issue is
//! WEBSITE-only, FR-AUTH-017); the project is created through the server by an administrator
//! session (`POST /admin/projects`), so the server provisions its database itself (T11).
//!
//! The database set holds the shared container's lock, so the servers of one test binary run
//! one at a time. Dropping the [`TestServer`] kills the process before the lock is released.

use std::fs::File;
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use planner_testkit::fixtures::{
    Fixtures, GrantLevel, NewSession, NewToken, NewUser, RootSql, TokenFixture,
};
use planner_testkit::{DbSet, TestMariaDb};
use tokio::runtime::Runtime;

use super::Scratch;

/// The variable naming the server binary (testing.md, End-to-end CLI tests).
pub const SERVER_BIN: &str = "PLANNER_E2E_SERVER_BIN";

/// `PLANNER_PUBLIC_URL`: the origin the `Origin` check of `/admin/projects` expects.
const PUBLIC_URL: &str = "https://planner.test";

/// `PLANNER_COOKIE_KEY`: standard base64 of 64 bytes 0x5a.
const COOKIE_KEY: &str =
    "WlpaWlpaWlpaWlpaWlpaWlpaWlpaWlpaWlpaWlpaWlpaWlpaWlpaWlpaWlpaWlpaWlpaWlpaWlpaWlpaWlpaWg==";

/// The project every server is started with.
pub const PROJECT: &str = "clie2e";

/// The session cookie of the WEBSITE (security.md, WEBSITE sessions).
const SESSION_COOKIE: &str = "__Host-planner_session";

/// How long the startup sequence may take (migrations on a slow host).
const STARTUP_TIMEOUT: Duration = Duration::from_secs(180);

/// A running server with one project and its owner.
pub struct TestServer {
    child: Child,
    port: u16,
    log: PathBuf,
    /// The project's id (`projects.id`).
    pub project_id: u16,
    /// The owner of [`PROJECT`].
    pub owner_id: u32,
    fixtures: Option<Fixtures>,
    rt: Runtime,
    photo_dir: Scratch,
    db: DbSet,
}

impl TestServer {
    /// Starts the server, creates [`PROJECT`] owned by a new user `owner`.
    ///
    /// # Panics
    ///
    /// Panics when `PLANNER_E2E_SERVER_BIN` is absent, the server does not become ready, or a
    /// fixture fails: test support fails the test loudly.
    #[must_use]
    pub fn start() -> Self {
        let bin = std::env::var_os(SERVER_BIN).unwrap_or_else(|| {
            panic!(
                "{SERVER_BIN} is not set: build the server (`cargo build -p planner-server`) and \
                 set it to the binary's path (testing.md, End-to-end CLI tests)"
            )
        });
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("tokio runtime");
        let db = rt.block_on(TestMariaDb::fresh_set());
        let photo_dir = Scratch::new("photos");
        let log = photo_dir.path().with_extension("log");
        let port = free_port();
        let child = spawn(Path::new(&bin), &db, photo_dir.path(), port, &log);
        let mut server = Self {
            child,
            port,
            log,
            project_id: 0,
            owner_id: 0,
            fixtures: None,
            rt,
            photo_dir,
            db,
        };
        server.wait_ready();
        let fixtures = server.rt.block_on(Fixtures::connect(&server.db));
        server.fixtures = Some(fixtures);
        let admin = server.insert_user("admin", true);
        let owner_id = server.insert_user("owner", false);
        let fixtures = server.fixtures.as_mut().expect("fixtures connected");
        let session = server
            .rt
            .block_on(fixtures.insert_session(&NewSession::new(admin)));
        server.create_project(&session.cookie, &session.csrf_token, owner_id);
        let fixtures = server.fixtures.as_mut().expect("fixtures connected");
        server.project_id = server.rt.block_on(fixtures.project_id(PROJECT));
        server.owner_id = owner_id;
        server
    }

    /// `http://127.0.0.1:<port>`.
    #[must_use]
    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    /// Inserts an active user with subject `subject` (name, e-mail and display name derived
    /// from it); returns its id.
    pub fn insert_user(&mut self, subject: &str, admin: bool) -> u32 {
        let user = if admin {
            NewUser::new(subject).admin()
        } else {
            NewUser::new(subject)
        };
        let fixtures = self.fixtures.as_mut().expect("fixtures connected");
        self.rt.block_on(fixtures.insert_user(&user))
    }

    /// Inserts a valid token of `user` on device `device_id` with `level` on the project.
    pub fn insert_token(&mut self, user: u32, device_id: &str, level: GrantLevel) -> TokenFixture {
        let mut token = NewToken::new(user).grant(self.project_id, level);
        token.device_id = Some(device_id.to_owned());
        let fixtures = self.fixtures.as_mut().expect("fixtures connected");
        self.rt.block_on(fixtures.insert_token(&token))
    }

    /// Gives `user` a photo: a file in the photo directory and its key in `users.photo_key`
    /// (architecture.md, User photo storage). Returns the file's bytes.
    pub fn set_photo(&mut self, user: u32) -> Vec<u8> {
        let key = "0123456789abcdef0123456789abcdef";
        // A minimal RIFF/WebP header; the server serves the stored bytes unchanged.
        let bytes = b"RIFF\x1a\x00\x00\x00WEBPVP8L\x0d\x00\x00\x00\x2f\x00\x00\x00\x10\x07\x10\x11\x11\x88\x88\xfe\x07\x00".to_vec();
        std::fs::write(self.photo_dir.path().join(key), &bytes).expect("write the photo");
        let sql = format!("UPDATE planner.users SET photo_key = UNHEX('{key}') WHERE id = {user}");
        self.rt.block_on(async {
            let mut root = RootSql::connect(&self.db).await;
            assert_eq!(root.execute(&sql).await, 1, "photo key of user {user}");
            root.close().await;
        });
        bytes
    }

    /// Waits until the port accepts connections; fails when the process exits first.
    fn wait_ready(&mut self) {
        let deadline = Instant::now() + STARTUP_TIMEOUT;
        loop {
            if let Some(status) = self.child.try_wait().expect("poll the server") {
                panic!(
                    "planner-server exited during startup with {status}: {}",
                    self.log_text()
                );
            }
            if TcpStream::connect(("127.0.0.1", self.port)).is_ok() {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "planner-server not ready after {STARTUP_TIMEOUT:?}: {}",
                self.log_text()
            );
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    /// The path of the server's log (JSON lines); removed when the server is dropped.
    #[must_use]
    pub fn log_path(&self) -> &Path {
        &self.log
    }

    /// The process id of the server.
    #[must_use]
    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    /// The server's log (JSON lines), for failure messages.
    #[must_use]
    pub fn log_text(&self) -> String {
        std::fs::read_to_string(&self.log).unwrap_or_default()
    }

    /// `POST /admin/projects` as the administrator's session (security.md, CSRF).
    fn create_project(&self, cookie: &str, csrf: &str, owner: u32) {
        let response = reqwest::blocking::Client::new()
            .post(format!("{}/admin/projects", self.url()))
            .header("Cookie", format!("{SESSION_COOKIE}={cookie}"))
            .header("X-CSRF-Token", csrf)
            .header("Origin", PUBLIC_URL)
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body(format!("name={PROJECT}&owner={owner}"))
            .send()
            .expect("POST /admin/projects");
        let status = response.status();
        assert_eq!(
            status,
            reqwest::StatusCode::OK,
            "POST /admin/projects: {}",
            response.text().unwrap_or_default()
        );
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(fixtures) = self.fixtures.take() {
            self.rt.block_on(fixtures.close());
        }
        let _ = std::fs::remove_file(&self.log);
    }
}

/// A loopback port free at the time of the call.
fn free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    listener.local_addr().expect("local address").port()
}

/// Spawns the server with a clean environment: only the variables below (operations.md O5).
fn spawn(bin: &Path, db: &DbSet, photo_dir: &Path, port: u16, log: &Path) -> Child {
    let log = File::create(log).expect("create the server log");
    let err = log.try_clone().expect("clone the log handle");
    Command::new(bin)
        .env_clear()
        .env("PLANNER_LISTEN_ADDR", format!("127.0.0.1:{port}"))
        .env("PLANNER_PUBLIC_URL", PUBLIC_URL)
        .env("PLANNER_TRUSTED_PROXIES", "127.0.0.1/32,::1/128")
        .env("PLANNER_DB_HOST", &db.host)
        .env("PLANNER_DB_PORT", db.port.to_string())
        .env("PLANNER_DB_RUNTIME_USER", &db.runtime.user)
        .env("PLANNER_DB_RUNTIME_PASSWORD", &db.runtime.password)
        .env("PLANNER_DB_RUNTIME_HOST", &db.account_host)
        .env("PLANNER_DB_PROVISIONING_USER", &db.provisioning.user)
        .env(
            "PLANNER_DB_PROVISIONING_PASSWORD",
            &db.provisioning.password,
        )
        .env("PLANNER_DB_MIGRATION_USER", &db.migration.user)
        .env("PLANNER_DB_MIGRATION_PASSWORD", &db.migration.password)
        .env("PLANNER_DB_SSL_MODE", "disabled")
        .env("PLANNER_OIDC_ISSUER", "https://idp.invalid/realms/planner")
        .env("PLANNER_OIDC_CLIENT_ID", "planner")
        .env("PLANNER_OIDC_CLIENT_SECRET", "planner-test-secret")
        .env("PLANNER_COOKIE_KEY", COOKIE_KEY)
        .env("PLANNER_FIRST_ADMIN_SUB", "first-admin")
        .env("PLANNER_PHOTO_DIR", photo_dir)
        // Every request of a suite comes from 127.0.0.1 with one or two tokens.
        .env("PLANNER_RATE_IP_RPS", "1000")
        .env("PLANNER_RATE_IP_BURST", "1000")
        .env("PLANNER_RATE_TOKEN_RPS", "1000")
        .env("PLANNER_RATE_TOKEN_BURST", "1000")
        .env("PLANNER_RATE_AUTHFAIL_PER_MIN", "1000")
        .env("PLANNER_RATE_AUTHFAIL_BURST", "1000")
        .env("PLANNER_LOG", "info")
        .stdin(Stdio::null())
        .stdout(log)
        .stderr(err)
        .spawn()
        .unwrap_or_else(|e| panic!("spawn {}: {e}", bin.display()))
}
