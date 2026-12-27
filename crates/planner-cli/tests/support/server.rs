//! The real `planner-server` binary over a fresh `planner-testkit` database set (testing.md,
//! End-to-end CLI tests; T3, T8).
//!
//! The binary is built before the tests (`cargo build -p planner-server`) and named by
//! `PLANNER_E2E_SERVER_BIN`; a test fails when the variable is absent. The server listens on
//! a free loopback port in plain HTTP behind a [`TlsFront`], a TLS-terminating proxy with a CA
//! generated at run time, as production sits behind Caddy (operations.md). `PLANNER_PUBLIC_URL`
//! and the CLI's server URL are the front's `https://127.0.0.1:<port>`, so the pasted-code
//! redirect URI `<server URL>/oauth/code` is the one the server accepts (security.md,
//! Authorization request). The CLI trusts the CA through `SSL_CERT_FILE`
//! ([`TestServer::sandbox`]), or on macOS, where no variable changes its trust, uses the front's
//! plain-HTTP loopback port as its server URL ([`super::tls`]); the harness's HTTP client trusts
//! the CA through its root certificates. Users, WEBSITE sessions and fixture tokens are rows inserted through
//! `planner-testkit`; a real CLI login is driven by [`TestServer::consent`], which plays the
//! browser with a session row (testing.md, Logging in). Projects are created through the server
//! by an administrator session (`POST /admin/projects`), so the server provisions their
//! databases itself (T11).
//!
//! The database set holds the shared container's lock, so the servers of one test binary run
//! one at a time. Dropping the [`TestServer`] kills the process before the lock is released.

use std::fs::File;
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use planner_testkit::fixtures::{
    Fixtures, NewSession, NewToken, NewUser, RootSql, SessionFixture, TokenFixture, TokenRow,
};
use planner_testkit::{DbSet, TestMariaDb};
use tokio::runtime::Runtime;

use super::tls::TlsFront;
use super::{LoginRun, Outcome, Sandbox, Scratch};

/// The variable naming the server binary (testing.md, End-to-end CLI tests).
pub const SERVER_BIN: &str = "PLANNER_E2E_SERVER_BIN";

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
    front: TlsFront,
    http: reqwest::blocking::Client,
    log: PathBuf,
    /// The project's id (`projects.id`).
    pub project_id: u16,
    /// The owner of [`PROJECT`].
    pub owner_id: u32,
    /// The administrator who creates the projects.
    pub admin_id: u32,
    admin_session: Option<SessionFixture>,
    fixtures: Option<Fixtures>,
    rt: Runtime,
    photo_dir: Scratch,
    _tls_dir: Scratch,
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
        let tls_dir = Scratch::new("tls");
        let front = TlsFront::start(&rt, tls_dir.path(), port);
        let public_url = format!("https://127.0.0.1:{}", front.port());
        let http = client(Some(front.ca_pem()));
        let child = spawn(
            Path::new(&bin),
            &db,
            photo_dir.path(),
            port,
            &log,
            &public_url,
        );
        let mut server = Self {
            child,
            port,
            front,
            http,
            log,
            project_id: 0,
            owner_id: 0,
            admin_id: 0,
            admin_session: None,
            fixtures: None,
            rt,
            photo_dir,
            _tls_dir: tls_dir,
            db,
        };
        server.wait_ready();
        let fixtures = server.rt.block_on(Fixtures::connect(&server.db));
        server.fixtures = Some(fixtures);
        let admin = server.insert_user("admin", true);
        let owner_id = server.insert_user("owner", false);
        server.admin_id = admin;
        server.admin_session = Some(server.session(admin));
        server.project_id = server.create_project(PROJECT, owner_id);
        server.owner_id = owner_id;
        server
    }

    /// The CLI's server URL: the public origin ([`TestServer::public_url`]).
    #[cfg(not(target_os = "macos"))]
    #[must_use]
    pub fn url(&self) -> String {
        self.public_url()
    }

    /// The CLI's server URL: the plain-HTTP loopback port of the front ([`super::tls`]).
    #[cfg(target_os = "macos")]
    #[must_use]
    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.front.plain_port())
    }

    /// `https://127.0.0.1:<port>` of the TLS front: `PLANNER_PUBLIC_URL`, the origin the browser
    /// played by the test uses.
    #[must_use]
    pub fn public_url(&self) -> String {
        format!("https://127.0.0.1:{}", self.front.port())
    }

    /// `authorize_url`, printed or opened by the CLI, as an address of the public origin: its
    /// own origin and that of a pasted-code redirect URI replaced where they are the CLI's
    /// server URL. The same URL where the two are one ([`TestServer::url`]).
    fn on_public_origin(&self, authorize_url: &str) -> reqwest::Url {
        let (cli, public) = (self.url(), self.public_url());
        if cli == public {
            return reqwest::Url::parse(authorize_url).expect("authorize URL");
        }
        let path = authorize_url
            .strip_prefix(&cli)
            .unwrap_or_else(|| panic!("{authorize_url} is an address of {cli}"));
        let mut url = reqwest::Url::parse(&format!("{public}{path}")).expect("authorize URL");
        let paste = format!("{cli}/oauth/code");
        let pairs: Vec<(String, String)> = url
            .query_pairs()
            .map(|(name, value)| {
                if name == "redirect_uri" && value == paste.as_str() {
                    (name.into_owned(), format!("{public}/oauth/code"))
                } else {
                    (name.into_owned(), value.into_owned())
                }
            })
            .collect();
        url.query_pairs_mut().clear().extend_pairs(pairs);
        url
    }

    /// The CA certificate file of the TLS front (PEM).
    #[must_use]
    pub fn ca_file(&self) -> &Path {
        self.front.ca_file()
    }

    /// A new sandbox whose CLI trusts this server's CA ([`Sandbox::trusting`]).
    #[must_use]
    pub fn sandbox(&self) -> Sandbox {
        Sandbox::new().expect("sandbox").trusting(self.ca_file())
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

    /// Inserts a valid `login` token of `user` bound to `device_id` (its user's roles are its
    /// permissions, FR-AUTH-008): what a login one minute ago leaves.
    pub fn insert_login_token(&mut self, user: u32, device_id: &str) -> TokenFixture {
        let token = NewToken::new(user).on_device(device_id);
        let rt = &self.rt;
        rt.block_on(
            self.fixtures
                .as_mut()
                .expect("fixtures")
                .insert_token(&token),
        )
    }

    /// Inserts a valid setup token of `user` bound to `device_id` (FR-AUTH-058, FR-AUTH-059).
    pub fn insert_setup_token(&mut self, user: u32, device_id: &str) -> TokenFixture {
        let token = NewToken::setup(user).on_device(device_id);
        let rt = &self.rt;
        rt.block_on(
            self.fixtures
                .as_mut()
                .expect("fixtures")
                .insert_token(&token),
        )
    }

    /// The `tokens` row `id`.
    pub fn token_row(&mut self, id: u32) -> TokenRow {
        let rt = &self.rt;
        rt.block_on(self.fixtures.as_mut().expect("fixtures").token_row(id))
            .unwrap_or_else(|| panic!("token {id} exists"))
    }

    /// Moves the lifetimes of token `id` (testkit `backdate_token`, T10).
    pub fn backdate_token(&mut self, id: u32, issued: i64, access_expires: i64, expires: i64) {
        let rt = &self.rt;
        rt.block_on(self.fixtures.as_mut().expect("fixtures").backdate_token(
            id,
            issued,
            access_expires,
            expires,
        ));
    }

    /// The ids of the tokens of `user`, oldest first, as `(id, kind, deviceid, revoked)`.
    pub fn tokens_of(&mut self, user: u32) -> Vec<(u32, String, String, bool)> {
        let sql = format!(
            "SELECT CAST(id AS CHAR), CAST(kind AS CHAR), CAST(deviceid AS CHAR), \
             CAST(revoked AS CHAR) FROM planner.tokens WHERE user_id = {user} ORDER BY id"
        );
        self.rt.block_on(async {
            let mut root = RootSql::connect(&self.db).await;
            let rows = root.rows(&sql).await;
            root.close().await;
            rows.into_iter()
                .map(|row| {
                    let text = |i: usize| row[i].clone().expect("not NULL");
                    (
                        text(0).parse().expect("id"),
                        text(1),
                        text(2),
                        text(3) == "1",
                    )
                })
                .collect()
        })
    }

    /// The one active `login` token of `user` on `device_id`: neither revoked nor expired
    /// (FR-AUTH-041).
    #[track_caller]
    pub fn active_login(&mut self, user: u32, device_id: &str) -> u32 {
        let candidates: Vec<u32> = self
            .tokens_of(user)
            .into_iter()
            .filter(|(_, kind, device, revoked)| kind == "login" && device == device_id && !revoked)
            .map(|(id, ..)| id)
            .collect();
        let active: Vec<u32> = candidates
            .into_iter()
            .filter(|id| self.token_row(*id).expires_offset_secs > 0)
            .collect();
        assert_eq!(
            active.len(),
            1,
            "one active login token of {user} on {device_id}"
        );
        active[0]
    }

    /// Runs `sql` as root on the server's database set; returns the affected rows.
    pub fn root_execute(&self, sql: &str) -> u64 {
        self.rt.block_on(async {
            let mut root = RootSql::connect(&self.db).await;
            let n = root.execute(sql).await;
            root.close().await;
            n
        })
    }

    /// A new WEBSITE session of `user` (security.md, WEBSITE sessions).
    pub fn session(&mut self, user: u32) -> SessionFixture {
        let rt = &self.rt;
        rt.block_on(
            self.fixtures
                .as_mut()
                .expect("fixtures")
                .insert_session(&NewSession::new(user)),
        )
    }

    /// Creates project `name` owned by `owner` through `POST /admin/projects` as the
    /// administrator (T11); returns its id.
    pub fn create_project(&mut self, name: &str, owner: u32) -> u16 {
        let body = form(&[("name", name), ("owner", &owner.to_string())]);
        let session = self.admin_session.clone().expect("admin session");
        let response = self.website_post(&session, "/admin/projects", body);
        let status = response.status();
        assert_eq!(
            status,
            reqwest::StatusCode::OK,
            "POST /admin/projects: {}",
            response.text().unwrap_or_default()
        );
        let rt = &self.rt;
        rt.block_on(self.fixtures.as_mut().expect("fixtures").project_id(name))
    }

    /// Deactivates `user` as the administrator (`POST /admin/users/{id}/deactivate`,
    /// FR-IDN-010), which revokes the user's tokens (BR-AUTH-004).
    pub fn deactivate(&mut self, user: u32) {
        let session = self.admin_session.clone().expect("admin session");
        let response = self.website_post(
            &session,
            &format!("/admin/users/{user}/deactivate"),
            String::new(),
        );
        assert!(
            response.status().is_success(),
            "deactivate {user}: {}",
            response.text().unwrap_or_default()
        );
    }

    /// Revokes token `id` on the WEBSITE as its owner's `session` (`POST /tokens/{id}/revoke`,
    /// FR-AUTH-004).
    pub fn revoke_on_website(&self, session: &SessionFixture, id: u32) {
        let response = self.website_post(session, &format!("/tokens/{id}/revoke"), String::new());
        assert!(
            response.status().is_success(),
            "revoke token {id}: {}",
            response.text().unwrap_or_default()
        );
    }

    /// The WEBSITE token list page of `session` (`GET /tokens`, FR-AUTH-044).
    pub fn tokens_page(&self, session: &SessionFixture) -> String {
        let response = self
            .http
            .get(format!("{}/tokens", self.public_url()))
            .header("Cookie", format!("{SESSION_COOKIE}={}", session.cookie))
            .send()
            .expect("GET /tokens");
        assert_eq!(response.status(), reqwest::StatusCode::OK);
        response.text().expect("token page")
    }

    /// Plays the browser on the consent page (testing.md, Logging in): `GET` of
    /// `authorize_url` with `session`, which must answer the consent page naming `device_id`,
    /// then the consent form `POST`ed back with every request parameter, the CSRF token, an
    /// `Origin` equal to the public origin and `decision` (`approve` or `deny`). Returns the
    /// answer: the hand-back page (loopback) or the code page (pasted code).
    pub fn consent(&self, session: &SessionFixture, authorize_url: &str, decision: &str) -> String {
        let url = self.on_public_origin(authorize_url);
        let device = url
            .query_pairs()
            .find(|(k, _)| k == "device_id")
            .map(|(_, v)| v.into_owned())
            .expect("device_id parameter");
        let page = self
            .http
            .get(url.clone())
            .header("Cookie", format!("{SESSION_COOKIE}={}", session.cookie))
            .send()
            .expect("GET /oauth/authorize");
        assert_eq!(page.status(), reqwest::StatusCode::OK, "consent page");
        let text = page.text().expect("consent page");
        assert!(
            text.contains(&device),
            "the consent page shows the DEVICE-ID (FR-AUTH-032)"
        );
        let mut fields: Vec<(String, String)> = url.query_pairs().into_owned().collect();
        fields.push(("csrf_token".to_owned(), session.csrf_token.clone()));
        fields.push(("decision".to_owned(), decision.to_owned()));
        let pairs: Vec<(&str, &str)> = fields
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        let response = self.website_post(session, "/oauth/authorize", form(&pairs));
        assert_eq!(response.status(), reqwest::StatusCode::OK, "consent POST");
        response.text().expect("consent answer")
    }

    /// A complete loopback login of `sandbox` as the user of `session` (testing.md, Loopback):
    /// `planner <args>` (`auth login` or `auth setup-token`) with the fake browser, the consent
    /// answered with `decision`, the hand-back page's target followed to the CLI's listener.
    /// Returns the run's outcome, the hand-back target (it holds the login code and `state`)
    /// and the `Location` the listener answered.
    pub fn browser_login(
        &self,
        sandbox: &Sandbox,
        session: &SessionFixture,
        args: &[&str],
        decision: &str,
    ) -> (Outcome, String, String) {
        let run = LoginRun::start(sandbox, args, &[], true, false);
        let opened = run.browser_url(sandbox);
        let page = self.consent(session, &opened, decision);
        let target = hand_back_target(&page);
        let (status, location) = follow(&target);
        assert_eq!(status, 302, "the listener redirects the browser: {target}");
        let location = location.expect("a Location");
        (run.finish(), target, location)
    }

    /// [`TestServer::browser_login`] of `auth login`, approved: asserts success and the
    /// result page `outcome=authorized` (FR-AUTH-057); returns the result and the hand-back
    /// target.
    #[track_caller]
    pub fn login(
        &self,
        sandbox: &Sandbox,
        session: &SessionFixture,
    ) -> (serde_json::Value, String) {
        let (outcome, target, location) =
            self.browser_login(sandbox, session, &["auth", "login"], "approve");
        let result = outcome.success();
        let device = result["device_id"].as_str().expect("device_id");
        assert_eq!(
            location,
            format!(
                "{}/oauth/result?outcome=authorized&device_id={device}",
                self.url()
            ),
        );
        (result, target)
    }

    /// A WEBSITE `POST` of a form `body` as `session` (security.md, CSRF).
    fn website_post(
        &self,
        session: &SessionFixture,
        path: &str,
        body: String,
    ) -> reqwest::blocking::Response {
        self.http
            .post(format!("{}{path}", self.public_url()))
            .header("Cookie", format!("{SESSION_COOKIE}={}", session.cookie))
            .header("X-CSRF-Token", &session.csrf_token)
            .header("Origin", self.public_url())
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body(body)
            .send()
            .unwrap_or_else(|e| panic!("POST {path}: {e}"))
    }

    /// `POST /api/v1/oauth/token` with `fields` and `X-Device-Id: device_id`; returns the
    /// status and the JSON body (web-api.md, Token endpoint).
    pub fn token_endpoint(
        &self,
        device_id: &str,
        fields: &[(&str, &str)],
    ) -> (u16, serde_json::Value) {
        let response = self
            .http
            .post(format!("{}/api/v1/oauth/token", self.public_url()))
            .header("X-Device-Id", device_id)
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body(form(fields))
            .send()
            .expect("POST /api/v1/oauth/token");
        let status = response.status().as_u16();
        (status, response.json().expect("a JSON body"))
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

/// An HTTP client that follows no redirect (the test checks each hop) and, given `ca` (PEM),
/// trusts that CA only.
fn client(ca: Option<&str>) -> reqwest::blocking::Client {
    let mut builder =
        reqwest::blocking::Client::builder().redirect(reqwest::redirect::Policy::none());
    if let Some(pem) = ca {
        let ca = reqwest::Certificate::from_pem(pem.as_bytes()).expect("the test CA");
        builder = builder.tls_certs_only([ca]);
    }
    builder.build().expect("HTTP client")
}

/// `application/x-www-form-urlencoded` text of `pairs`.
pub fn form(pairs: &[(&str, &str)]) -> String {
    let mut url = reqwest::Url::parse("form:").expect("form URL");
    url.query_pairs_mut().extend_pairs(pairs);
    url.query().unwrap_or_default().to_owned()
}

/// The target of the hand-back page's `<meta http-equiv="refresh">` (security.md SE12),
/// HTML entities of the attribute decoded.
#[must_use]
pub fn hand_back_target(page: &str) -> String {
    let start = page.find("content=\"0; url=").expect("a meta refresh") + "content=\"0; url=".len();
    let end = start + page[start..].find('"').expect("end of the attribute");
    decode_entities(&page[start..end])
}

/// The value `<code>#<state>` the code page shows (FR-AUTH-056; `oauth_code.html`), HTML
/// entities decoded.
#[must_use]
pub fn code_page_value(page: &str) -> String {
    let marker = "<code id=\"login-code\">";
    let start = page.find(marker).expect("the code page's value") + marker.len();
    let end = start + page[start..].find("</code>").expect("end of the value");
    decode_entities(&page[start..end])
}

/// `text` with its HTML character references decoded: decimal (`&#38;`), hexadecimal
/// (`&#x26;`) and the named `&amp;`, `&quot;`, `&lt;`, `&gt;`.
fn decode_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        let tail = &rest[at..];
        let Some(end) = tail.find(';') else {
            out.push_str(tail);
            return out;
        };
        let name = &tail[1..end];
        let decoded = match name {
            "amp" => Some('&'),
            "quot" => Some('"'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            _ => name
                .strip_prefix("#x")
                .or_else(|| name.strip_prefix("#X"))
                .map_or_else(
                    || name.strip_prefix('#').and_then(|d| d.parse::<u32>().ok()),
                    |h| u32::from_str_radix(h, 16).ok(),
                )
                .and_then(char::from_u32),
        };
        if let Some(c) = decoded {
            out.push(c);
            rest = &tail[end + 1..];
        } else {
            out.push('&');
            rest = &tail[1..];
        }
    }
    out.push_str(rest);
    out
}

/// Follows a hand-back target (the CLI's plain-HTTP loopback listener, as the browser does after the meta
/// refresh); returns the status and the `Location` of its answer.
#[must_use]
pub fn follow(url: &str) -> (u16, Option<String>) {
    let response = client(None)
        .get(url)
        .send()
        .unwrap_or_else(|e| panic!("GET {url}: {e}"));
    let location = response
        .headers()
        .get("location")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    (response.status().as_u16(), location)
}

/// A loopback port free at the time of the call.
fn free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    listener.local_addr().expect("local address").port()
}

/// Spawns the server with a clean environment: only the variables below (operations.md O5).
fn spawn(
    bin: &Path,
    db: &DbSet,
    photo_dir: &Path,
    port: u16,
    log: &Path,
    public_url: &str,
) -> Child {
    let log = File::create(log).expect("create the server log");
    let err = log.try_clone().expect("clone the log handle");
    Command::new(bin)
        .env_clear()
        .env("PLANNER_LISTEN_ADDR", format!("127.0.0.1:{port}"))
        .env("PLANNER_PUBLIC_URL", public_url)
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
        // Logins play `/oauth/authorize` and the token endpoint many times from 127.0.0.1.
        .env("PLANNER_RATE_LOGIN_PER_MIN", "1000")
        .env("PLANNER_RATE_LOGIN_BURST", "1000")
        .env("PLANNER_RATE_OAUTH_PER_MIN", "1000")
        .env("PLANNER_RATE_OAUTH_BURST", "1000")
        .env("PLANNER_LOG", "info")
        .stdin(Stdio::null())
        .stdout(log)
        .stderr(err)
        .spawn()
        .unwrap_or_else(|e| panic!("spawn {}: {e}", bin.display()))
}
