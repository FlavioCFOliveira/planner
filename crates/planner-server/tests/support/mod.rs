//! In-process test server harness (testing.md › Integration tests, Layer tests › Architecture;
//! T5, T10, T11).
//!
//! [`TestServer`] runs the real server in the test process: a fresh `planner-testkit` database
//! set on the development MariaDB (T5), a temporary photo directory, the production
//! [`Container`] built from a [`Config`], the startup sequence (steps 2–7, through the
//! Maintenance unit) and the production router served on an ephemeral loopback listener
//! (`127.0.0.1:0`). Rule tests reach it in two ways:
//!
//! * over HTTP, with [`TestClient`]: a `reqwest` client that sends a token as
//!   `Authorization: Bearer` with `X-Device-Id`, a session as the `__Host-planner_session`
//!   cookie, and, on state-changing WEBSITE requests, the session's `X-CSRF-Token` and an
//!   `Origin` equal to the public origin (security.md, CSRF);
//! * in process, with [`TestServer::services`]: the built `IServices` registry, for rule tests
//!   that call a unit directly.
//!
//! Users, sessions and tokens are rows written by `planner_testkit::fixtures` (no Identity
//! Provider: the OIDC configuration points to an unreachable issuer, and the identity provider
//! makes no request at construction). Projects are created through the Projects unit by an
//! administrator session ([`TestServer::create_project`]), so the server provisions their
//! databases itself. Time-dependent tests write backdated rows ([`NewSession::at`],
//! [`NewToken`] offsets) instead of controlling the clock (T10).
//!
//! # Use
//!
//! `planner-server` is a binary crate, so a test binary compiles the server modules it needs
//! from their sources. Each test file starts with:
//!
//! ```ignore
//! #[path = "../src/config.rs"]
//! #[allow(dead_code)]
//! mod config;
//! #[path = "../src/container.rs"]
//! #[allow(dead_code)]
//! mod container;
//! #[path = "../src/listener.rs"]
//! #[allow(dead_code)]
//! mod listener;
//! mod support;
//! ```
//!
//! (`container.rs` names `crate::config`, so these modules sit at the root of the test crate.
//! `config.rs` brings its own unit tests along; they run again in each such binary.)
//!
//! Tests run on a multi-threaded runtime, `#[tokio::test(flavor = "multi_thread")]`, and end
//! with [`TestServer::stop`]. Each server has a database set of its own, so servers run at the same
//! time; one dropped without `stop` is stopped by its `Drop` (on a multi-threaded runtime) before its
//! database set is removed.

#![allow(dead_code, reason = "each test binary uses a part of the harness")]

use std::fmt::Write as _;
use std::io;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use cookie::Key;
use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{NewProjectInput, ReadableProject};
use planner_business_contracts::services::authentication::IAuthenticationService;
use planner_business_contracts::services::maintenance::IMaintenanceService;
use planner_business_contracts::services::projects::IProjectService;
use planner_business_contracts::services::registry::IServices;
use planner_data_mariadb::config::MariaDbConfig;
use planner_domain::values::IdpSubject;
pub use planner_testkit::fixtures::{
    Fixtures, NewSession, NewToken, NewUser, RootSql, SessionFixture, TokenFixture,
};
use planner_testkit::{DbSet, SetOptions, TestMariaDb};
use planner_web::api::auth::X_DEVICE_ID;
use planner_web::http::p2_rate_limit::RateLimitConfig;
use planner_web::http::p4_origin::PublicOrigin;
use planner_web::http::p8_cookies::SESSION_COOKIE;
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE, COOKIE, ORIGIN, SET_COOKIE};
pub use reqwest::{Method, RequestBuilder, Response, StatusCode};
use tokio::runtime::{Handle, RuntimeFlavor};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

use crate::config::{Config, DbAccountConfig, DbConfig, DbSslMode, OidcConfig};
use crate::container::{AppServices, Container, mariadb_config};
use crate::listener;

/// `PLANNER_PUBLIC_URL` of the test server: the origin the `Origin` check expects.
pub const PUBLIC_URL: &str = "https://planner.test";

/// `PLANNER_FIRST_ADMIN_SUB` of the test server. No login happens, so it only needs to be a
/// valid subject.
pub const FIRST_ADMIN_SUB: &str = "first-admin";

/// `PLANNER_OIDC_ISSUER` of the test server: never contacted (`.invalid`, RFC 2606).
pub const OIDC_ISSUER: &str = "https://idp.invalid/realms/planner";

/// The configuration of a test server over `db`, with every optional value at its
/// operations.md default and the listener on an ephemeral loopback port.
///
/// # Panics
///
/// Panics when a constant above is refused by its type.
#[must_use]
pub fn test_config(db: &DbSet, photo_dir: &Path) -> Config {
    let account = |a: &planner_testkit::Account| DbAccountConfig {
        user: a.user.clone(),
        password: a.password.clone(),
    };
    Config {
        listen_addr: SocketAddr::from(([127, 0, 0, 1], 0)),
        public_origin: PublicOrigin::from_url(PUBLIC_URL).expect("public origin"),
        trusted_proxies: "127.0.0.1/32,::1/128".parse().expect("trusted proxies"),
        db: DbConfig {
            host: db.host.clone(),
            port: db.port,
            runtime: account(&db.runtime),
            runtime_host: db.account_host.clone(),
            provisioning: account(&db.provisioning),
            migration: account(&db.migration),
            pool_max: db.pool_max,
            ssl_mode: DbSslMode::Disabled,
            ssl_ca: None,
        },
        oidc: OidcConfig {
            issuer: OIDC_ISSUER.to_owned(),
            client_id: "planner".to_owned(),
            client_secret: "planner-test-secret".to_owned(),
            endpoints: None,
        },
        cookie_key: Key::from(&[0x5a; 64]),
        cookie_key_previous: None,
        first_admin_sub: IdpSubject::new(FIRST_ADMIN_SUB).expect("subject"),
        photo_dir: photo_dir.to_path_buf(),
        photo_delete_delay: Duration::from_hours(48),
        session_idle_timeout: Duration::from_hours(8),
        session_absolute_timeout: Duration::from_hours(7 * 24),
        rate_limits: RateLimitConfig::default(),
        log: "info".to_owned(),
    }
}

/// A photo directory under the system temporary directory, removed on drop.
#[derive(Debug)]
struct PhotoDir(PathBuf);

impl PhotoDir {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        // Unique per process and per server: a relaxed counter is enough.
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("planner-server-test-{}-{n}", std::process::id()));
        if path.exists() {
            std::fs::remove_dir_all(&path).expect("remove a leftover photo directory");
        }
        std::fs::create_dir_all(&path).expect("create the photo directory");
        Self(path)
    }
}

impl Drop for PhotoDir {
    fn drop(&mut self) {
        // Best effort: a leftover directory is harmless and replaced by the next run.
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The real server, running in the test process (module documentation).
///
/// Fields drop in declaration order: the container (with its instance guard connection) and
/// the photo directory before the database set, whose drop removes its databases.
pub struct TestServer {
    config: Config,
    container: Container,
    addr: SocketAddr,
    shutdown: Option<oneshot::Sender<()>>,
    serving: Option<JoinHandle<io::Result<()>>>,
    photo_dir: PhotoDir,
    db: DbSet,
}

impl TestServer {
    /// Starts a server with [`test_config`].
    pub async fn start() -> Self {
        Self::start_with(|_| {}).await
    }

    /// Starts a server with [`test_config`] changed by `configure` (for example a shorter
    /// session timeout or lower rate limits). `listen_addr` should stay on port 0.
    ///
    /// # Panics
    ///
    /// Panics when the container cannot be built, the startup sequence fails or the listener
    /// cannot bind: test support fails the test loudly.
    pub async fn start_with(configure: impl FnOnce(&mut Config)) -> Self {
        Self::start_over(SetOptions::default(), configure, |_| {}).await
    }

    /// As [`TestServer::start_with`], over a database set for `options` and with the configuration of
    /// the data layer changed by `data`: a shorter lock wait timeout (DA8), for a test that waits for it.
    ///
    /// # Panics
    ///
    /// As [`TestServer::start_with`].
    pub async fn start_over(
        options: SetOptions,
        configure: impl FnOnce(&mut Config),
        data: impl FnOnce(&mut MariaDbConfig),
    ) -> Self {
        let db = TestMariaDb::set_with(options).await;
        let photo_dir = PhotoDir::new();
        let mut config = test_config(&db, &photo_dir.0);
        configure(&mut config);
        let mut data_config = mariadb_config(&config);
        data(&mut data_config);

        let container = Container::build_over(&config, &data_config)
            .unwrap_or_else(|e| panic!("build the container: {e}"));
        // Steps 2–7 (architecture.md, Startup sequence), as `main` runs them.
        if let Err(error) = container.maintenance().startup().await {
            panic!(
                "startup failed: {} {}",
                error.code().as_str(),
                error.detail()
            );
        }
        // Step 8.
        let listener = listener::bind(config.listen_addr)
            .await
            .expect("bind the test listener");
        let addr = listener.local_addr().expect("local address");
        let router =
            planner_web::router::router(Arc::clone(&container.services), container.web_config());

        let (shutdown, stop) = oneshot::channel::<()>();
        let services = Arc::clone(&container.services);
        let serving = tokio::spawn(async move {
            // As `main`: serve until shutdown, and stop at once when the instance guard is
            // lost (A10).
            tokio::select! {
                served = listener::serve(listener, router, async {
                    // A dropped sender also shuts the server down.
                    let _ = stop.await;
                }) => served,
                lost = services.maintenance().instance_guard_lost() => {
                    let cause = lost.map_or_else(|e| e.detail().to_owned(), |never| match never {});
                    Err(io::Error::other(format!("the instance guard is lost: {cause}")))
                }
            }
        });

        Self {
            config,
            container,
            addr,
            shutdown: Some(shutdown),
            serving: Some(serving),
            photo_dir,
            db,
        }
    }

    /// Stops the server: graceful shutdown of the listener, then the runtime pool is closed.
    ///
    /// # Panics
    ///
    /// Panics when the listener ended with an error (for example a lost instance guard) or
    /// its task panicked.
    pub async fn stop(mut self) {
        if let Err(error) = self.shut_down().await {
            panic!("the test server failed: {error}");
        }
    }

    /// Stops the listener and closes the pool; returns how the listener ended.
    async fn shut_down(&mut self) -> Result<(), String> {
        if let Some(shutdown) = self.shutdown.take() {
            let _ = shutdown.send(());
        }
        let outcome = match self.serving.take() {
            None => Ok(()),
            Some(serving) => match serving.await {
                Ok(Ok(())) => Ok(()),
                Ok(Err(error)) => Err(error.to_string()),
                Err(error) => Err(format!("the listener task failed: {error}")),
            },
        };
        self.container.maintenance().shutdown().await;
        outcome
    }

    /// The built `IServices` registry, for in-process rule tests.
    #[must_use]
    pub fn services(&self) -> &AppServices {
        &self.container.services
    }

    /// The configuration the server runs with.
    #[must_use]
    pub const fn config(&self) -> &Config {
        &self.config
    }

    /// The database set: host, port and the three accounts (for SQL checks in tests).
    #[must_use]
    pub const fn db(&self) -> &DbSet {
        &self.db
    }

    /// The photo directory (`PLANNER_PHOTO_DIR`).
    #[must_use]
    pub fn photo_dir(&self) -> &Path {
        &self.photo_dir.0
    }

    /// The loopback address the server listens on.
    #[must_use]
    pub const fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// `http://127.0.0.1:<port>` followed by `path`.
    #[must_use]
    pub fn url(&self, path: &str) -> String {
        format!("http://{}{path}", self.addr)
    }

    /// An HTTP client of this server.
    #[must_use]
    pub fn client(&self) -> TestClient {
        TestClient::new(self.url(""))
    }

    /// A fixture connection to this server's central database, as the runtime account.
    pub async fn fixtures(&self) -> Fixtures {
        Fixtures::connect(&self.db).await
    }

    /// An administrator's connection to this server's database set, for rows no fixture writes (for
    /// example backdating a login code or a refresh credential, T10).
    pub async fn root(&self) -> RootSql {
        RootSql::connect(&self.db).await
    }

    /// Inserts `user` and returns its id.
    pub async fn insert_user(&self, user: &NewUser) -> u32 {
        let mut fixtures = self.fixtures().await;
        let id = fixtures.insert_user(user).await;
        fixtures.close().await;
        id
    }

    /// Inserts an active user with subject `subject` and returns its id.
    pub async fn user(&self, subject: &str) -> u32 {
        self.insert_user(&NewUser::new(subject)).await
    }

    /// Inserts an active administrator with subject `subject` and returns its id.
    pub async fn admin(&self, subject: &str) -> u32 {
        self.insert_user(&NewUser::new(subject).admin()).await
    }

    /// Inserts `session` and returns its cookie value and CSRF token.
    pub async fn insert_session(&self, session: &NewSession) -> SessionFixture {
        let mut fixtures = self.fixtures().await;
        let inserted = fixtures.insert_session(session).await;
        fixtures.close().await;
        inserted
    }

    /// Inserts a session of `user_id` created and last seen now.
    pub async fn session(&self, user_id: u32) -> SessionFixture {
        self.insert_session(&NewSession::new(user_id)).await
    }

    /// Inserts `token` and returns its secret and device.
    pub async fn insert_token(&self, token: &NewToken) -> TokenFixture {
        let mut fixtures = self.fixtures().await;
        let inserted = fixtures.insert_token(token).await;
        fixtures.close().await;
        inserted
    }

    /// Inserts a valid token of kind `login` of `user_id`; it has the user's roles
    /// (FR-AUTH-008).
    pub async fn token(&self, user_id: u32) -> TokenFixture {
        self.insert_token(&NewToken::new(user_id)).await
    }

    /// The `Caller` of `session`, as the WEBSITE authenticates it (a state-changing request:
    /// the CSRF token is checked too).
    ///
    /// # Panics
    ///
    /// Panics when the session is not valid.
    pub async fn session_caller(&self, session: &SessionFixture) -> Caller {
        let authenticated = self
            .services()
            .authentication()
            .authenticate_session_write(Some(&session.cookie), Some(&session.csrf_token))
            .await
            .unwrap_or_else(|e| panic!("authenticate the session: {}", e.detail()));
        authenticated.expect("a valid session").0
    }

    /// The `Caller` of `token`, as `/api/v1` authenticates it.
    ///
    /// # Panics
    ///
    /// Panics when the token is not valid.
    pub async fn token_caller(&self, token: &TokenFixture) -> Caller {
        self.services()
            .authentication()
            .authenticate_token(Some(&token.secret), Some(&token.device_id))
            .await
            .unwrap_or_else(|e| panic!("authenticate the token: {}", e.detail()))
    }

    /// Creates the project `name` with `owners` through the Projects unit, as the
    /// administrator of `admin_session` (FR-PRJ-002; T11), which provisions its database.
    ///
    /// # Panics
    ///
    /// Panics when the creation is refused.
    pub async fn create_project(
        &self,
        admin_session: &SessionFixture,
        name: &str,
        owners: &[u32],
    ) -> ReadableProject {
        let caller = self.session_caller(admin_session).await;
        let input = NewProjectInput {
            name: Some(name.to_owned()),
            owners: owners.iter().map(ToString::to_string).collect(),
        };
        self.services()
            .projects()
            .create_project(&caller, &input)
            .await
            .unwrap_or_else(|e| {
                panic!(
                    "create project {name}: {} {}",
                    e.code().as_str(),
                    e.detail()
                )
            })
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        if self.serving.is_none() {
            return;
        }
        // Not stopped (a forgotten `stop`, or a panic): stop here, before the database set
        // is removed. Waiting needs a multi-threaded runtime.
        if let Ok(handle) = Handle::try_current()
            && handle.runtime_flavor() == RuntimeFlavor::MultiThread
        {
            tokio::task::block_in_place(|| {
                let _ = handle.block_on(self.shut_down());
            });
        } else {
            if let Some(shutdown) = self.shutdown.take() {
                let _ = shutdown.send(());
            }
            if let Some(serving) = self.serving.take() {
                serving.abort();
            }
        }
    }
}

/// An HTTP client of a [`TestServer`]: no redirect is followed (tests see 303 and
/// `HX-Redirect` as sent), no proxy is used, and credentials are added per request.
#[derive(Debug, Clone)]
pub struct TestClient {
    http: reqwest::Client,
    base: String,
}

impl TestClient {
    /// A client of the server at `base` (`http://127.0.0.1:<port>`).
    ///
    /// # Panics
    ///
    /// Panics when the client cannot be built.
    #[must_use]
    pub fn new(base: String) -> Self {
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .build()
            .expect("build the HTTP client");
        Self { http, base }
    }

    /// A request without credentials.
    pub fn request(&self, method: Method, path: &str) -> RequestBuilder {
        self.http.request(method, format!("{}{path}", self.base))
    }

    /// A `GET` without credentials.
    pub fn get(&self, path: &str) -> RequestBuilder {
        self.request(Method::GET, path)
    }

    /// An `/api/v1` request with `token`: `Authorization: Bearer <secret>` and `X-Device-Id`
    /// (security.md, CLI tokens). `path` is the full path, `/api/v1/...`.
    pub fn api(&self, method: Method, path: &str, token: &TokenFixture) -> RequestBuilder {
        self.request(method, path)
            .header(AUTHORIZATION, format!("Bearer {}", token.secret))
            .header(&X_DEVICE_ID, &token.device_id)
    }

    /// A WEBSITE request with `session`: the session cookie and, for `POST`, `PUT`, `PATCH`
    /// and `DELETE`, the `X-CSRF-Token` header and an `Origin` equal to [`PUBLIC_URL`]
    /// (security.md, CSRF).
    pub fn web(&self, method: Method, path: &str, session: &SessionFixture) -> RequestBuilder {
        let unsafe_method = !matches!(method, Method::GET | Method::HEAD | Method::OPTIONS);
        let request = self
            .request(method, path)
            .header(COOKIE, session_cookie(session));
        if unsafe_method {
            request
                .header("x-csrf-token", &session.csrf_token)
                .header(ORIGIN, PUBLIC_URL)
        } else {
            request
        }
    }

    /// A WEBSITE form submission with `session`: as [`TestClient::web`], with `fields`
    /// URL-encoded as the body and the session's token also in the `csrf_token` field.
    pub fn web_form(
        &self,
        method: Method,
        path: &str,
        session: &SessionFixture,
        fields: &[(&str, &str)],
    ) -> RequestBuilder {
        let mut all = fields.to_vec();
        all.push(("csrf_token", &session.csrf_token));
        self.web(method, path, session)
            .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(form_urlencoded(&all))
    }
}

/// The `Cookie` header value that presents `session`.
#[must_use]
pub fn session_cookie(session: &SessionFixture) -> String {
    format!("{SESSION_COOKIE}={}", session.cookie)
}

/// The `Set-Cookie` header of `response` that sets the cookie `name`, if any.
#[must_use]
pub fn set_cookie<'a>(response: &'a Response, name: &str) -> Option<&'a str> {
    response
        .headers()
        .get_all(SET_COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .find(|value| {
            value
                .split_once('=')
                .is_some_and(|(cookie, _)| cookie.trim() == name)
        })
}

/// `application/x-www-form-urlencoded` serialisation of `fields` (WHATWG URL, the
/// `application/x-www-form-urlencoded` serializer: space as `+`).
#[must_use]
pub fn form_urlencoded(fields: &[(&str, &str)]) -> String {
    fn encode(text: &str, out: &mut String) {
        for byte in text.bytes() {
            match byte {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'*' | b'-' | b'.' | b'_' => {
                    out.push(char::from(byte));
                }
                b' ' => out.push('+'),
                _ => {
                    let _ = write!(out, "%{byte:02X}");
                }
            }
        }
    }
    let mut out = String::new();
    for (i, (name, value)) in fields.iter().enumerate() {
        if i > 0 {
            out.push('&');
        }
        encode(name, &mut out);
        out.push('=');
        encode(value, &mut out);
    }
    out
}
