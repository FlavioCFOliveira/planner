//! OIDC login, WEBSITE session, CSRF and pre-login cookie tests against Keycloak 26.8.2
//! (testing.md › Integration tests: OIDC, Sessions, Pre-login cookie; security.md SE1–SE3,
//! OIDC login, Pre-login cookie, First administrator, WEBSITE sessions, CSRF).
//!
//! The real server runs in process (`support`) with its OIDC configuration pointed at the
//! Keycloak test container of `planner-testkit` (the development realm
//! `dev/keycloak/planner-realm.json`), with discovery or with explicit endpoints, and
//! `PLANNER_PUBLIC_URL` = `https://localhost:8443`, the origin of the realm's redirect URI.
//! A browser is played by HTTP clients that follow no redirect: `GET /auth/login` on the
//! server (303 to the authorization endpoint, pre-login cookie set), `GET` of the
//! authorization URL at Keycloak (its login form), `POST` of the credentials (302 to
//! `https://localhost:8443/auth/callback?state=…&code=…`), then `GET /auth/callback` on the
//! server with that query and the pre-login cookie. Each login starts from a browser without
//! Keycloak cookies, so Keycloak always asks for the credentials.
//!
//! Time-dependent cases write backdated rows or seal a pre-login payload whose expiry is an
//! offset from the real UTC time (T10); no clock is injected.

#[path = "../src/config.rs"]
#[allow(dead_code)]
mod config;
#[path = "../src/container.rs"]
#[allow(dead_code)]
mod container;
#[path = "../src/listener.rs"]
#[allow(dead_code)]
mod listener;
mod support;

use std::num::NonZeroU32;
use std::time::{SystemTime, UNIX_EPOCH};

use cookie::{Cookie, CookieJar, Key};
use planner_business_contracts::services::identity::IIdentityService;
use planner_business_contracts::services::registry::IServices;
use planner_domain::values::IdpSubject;
use planner_testkit::fixtures::{CentralEntry, UserRow};
use planner_testkit::keycloak::{self, ADMIN1, ANA, BRUNO, LONG_NAME, RealmUser, TestKeycloak};
use planner_web::http::p4_origin::PublicOrigin;
use planner_web::http::p8_cookies::{LOGIN_COOKIE, SESSION_COOKIE};
use reqwest::Url;
use reqwest::header::{CONTENT_TYPE, COOKIE, LOCATION, ORIGIN, SET_COOKIE, WWW_AUTHENTICATE};
use support::{Method, NewUser, Response, StatusCode, TestServer, set_cookie};

use crate::config::{Config, OidcConfig, OidcEndpoints};

/// The idle timeout (SE2), 8 h, in seconds.
const IDLE_SECS: i64 = 8 * 3600;

/// The absolute timeout (SE2), 7 days, in seconds.
const ABSOLUTE_SECS: i64 = 7 * 86_400;

/// The server's pre-login cookie key in these tests (`PLANNER_COOKIE_KEY`).
fn current_key() -> Key {
    Key::from(&[0x11; 64])
}

/// The key of a previous rotation (`PLANNER_COOKIE_KEY_PREVIOUS`).
fn previous_key() -> Key {
    Key::from(&[0x22; 64])
}

/// A key the server does not hold.
fn unknown_key() -> Key {
    Key::from(&[0x33; 64])
}

/// Which provider metadata the server uses (security.md, OIDC login, step 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Metadata {
    /// `<issuer>/.well-known/openid-configuration`.
    Discovery,
    /// Explicit authorization, token, JWKS and `UserInfo` endpoints.
    ExplicitWithUserInfo,
    /// Explicit authorization, token and JWKS endpoints, no `UserInfo`.
    ExplicitWithoutUserInfo,
}

/// Starts a server that logs in through `kc` with `metadata`; `PLANNER_FIRST_ADMIN_SUB` is
/// `admin1`'s subject, the pre-login key is [`current_key`], and the login and
/// failed-authentication buckets are wide enough for the logins of one test (P2 is not under
/// test here). `configure` changes the result further.
async fn oidc_server(
    kc: &TestKeycloak,
    metadata: Metadata,
    configure: impl FnOnce(&mut Config),
) -> TestServer {
    let issuer = kc.issuer();
    let endpoints = match metadata {
        Metadata::Discovery => None,
        Metadata::ExplicitWithUserInfo | Metadata::ExplicitWithoutUserInfo => Some(OidcEndpoints {
            authorization: kc.authorization_endpoint(),
            token: kc.token_endpoint(),
            jwks: kc.jwks_uri(),
            userinfo: (metadata == Metadata::ExplicitWithUserInfo).then(|| kc.userinfo_endpoint()),
        }),
    };
    TestServer::start_with(move |config| {
        config.public_origin =
            PublicOrigin::from_url(keycloak::PUBLIC_URL).expect("the realm's public origin");
        config.oidc = OidcConfig {
            issuer,
            client_id: keycloak::CLIENT_ID.to_owned(),
            client_secret: keycloak::CLIENT_SECRET.to_owned(),
            endpoints,
        };
        config.first_admin_sub = IdpSubject::new(ADMIN1.subject).expect("subject");
        config.cookie_key = current_key();
        config.cookie_key_previous = None;
        let wide = NonZeroU32::new(10_000).expect("non-zero");
        config.rate_limits.login_per_min = wide;
        config.rate_limits.login_burst = wide;
        config.rate_limits.authfail_per_min = wide;
        config.rate_limits.authfail_burst = wide;
        configure(config);
    })
    .await
}

/// The value of the `Set-Cookie` of `response` for `name`, without attributes.
fn cookie_value(response: &Response, name: &str) -> Option<String> {
    let header = set_cookie(response, name)?;
    let pair = header.split(';').next()?;
    pair.split_once('=').map(|(_, value)| value.to_owned())
}

/// The `Location` of `response`.
fn location(response: &Response) -> String {
    response
        .headers()
        .get(LOCATION)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_else(|| panic!("a Location header in {response:?}"))
        .to_owned()
}

/// Asserts that `response` is a WEBSITE refusal with `status` and problem `code` (the error
/// page shows the code, `<span class="code">`), and returns its `Set-Cookie` headers.
async fn assert_refusal(response: Response, status: StatusCode, code: &str) -> Vec<String> {
    let cookies: Vec<String> = response
        .headers()
        .get_all(SET_COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok().map(str::to_owned))
        .collect();
    let actual = response.status();
    let body = response.text().await.expect("refusal body");
    assert_eq!(actual, status, "{body}");
    assert!(
        body.contains(&format!("<span class=\"code\">{code}</span>")),
        "expected {code}: {body}"
    );
    cookies
}

/// Asserts that `cookies` expire the pre-login cookie (it is used once; security.md, OIDC
/// login, step 3).
fn assert_login_cookie_expired(cookies: &[String]) {
    assert!(
        cookies
            .iter()
            .any(|c| c.starts_with(&format!("{LOGIN_COOKIE}=;")) && c.contains("Max-Age=0")),
        "the pre-login cookie is expired: {cookies:?}"
    );
}

/// Asserts that `response` is the unauthenticated answer to a page request: 401 with
/// `WWW-Authenticate: Session realm="planner"` and the login page (security.md, WEBSITE
/// sessions, Unauthenticated request).
async fn assert_login_page(response: Response) {
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        response
            .headers()
            .get(WWW_AUTHENTICATE)
            .and_then(|v| v.to_str().ok()),
        Some("Session realm=\"planner\"")
    );
    let body = response.text().await.expect("login page");
    assert!(body.contains("href=\"/auth/login\""), "{body}");
}

/// The browser's side at Keycloak: its cookies, kept by hand (the workspace's `reqwest` has
/// no cookie store).
struct IdpBrowser {
    http: reqwest::Client,
    cookies: Vec<(String, String)>,
}

impl IdpBrowser {
    fn new() -> Self {
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .build()
            .expect("build the IdP browser");
        Self {
            http,
            cookies: Vec::new(),
        }
    }

    /// Keeps the cookies `response` sets; an empty value removes one.
    fn keep(&mut self, response: &reqwest::Response) {
        for header in response.headers().get_all(SET_COOKIE) {
            let Some(pair) = header.to_str().ok().and_then(|h| h.split(';').next()) else {
                continue;
            };
            let Some((name, value)) = pair.split_once('=') else {
                continue;
            };
            self.cookies.retain(|(n, _)| n != name.trim());
            if !value.is_empty() {
                self.cookies
                    .push((name.trim().to_owned(), value.trim().to_owned()));
            }
        }
    }

    fn cookie_header(&self) -> String {
        self.cookies
            .iter()
            .map(|(n, v)| format!("{n}={v}"))
            .collect::<Vec<_>>()
            .join("; ")
    }

    /// Opens `authorization_url`, submits `user`'s credentials on Keycloak's login form, and
    /// returns where Keycloak redirects the browser.
    async fn sign_in(&mut self, authorization_url: &str, user: RealmUser) -> Url {
        let page = self
            .http
            .get(authorization_url)
            .send()
            .await
            .expect("GET the authorization URL");
        self.keep(&page);
        let status = page.status();
        let html = page.text().await.expect("login form");
        assert_eq!(status, StatusCode::OK, "{html}");
        let action = form_action(&html);

        let mut request = self
            .http
            .post(action)
            .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(support::form_urlencoded(&[
                ("username", user.username),
                ("password", user.password),
                ("credentialId", ""),
            ]));
        if !self.cookies.is_empty() {
            request = request.header(COOKIE, self.cookie_header());
        }
        let submitted = request.send().await.expect("POST the credentials");
        self.keep(&submitted);
        assert_eq!(
            submitted.status(),
            StatusCode::FOUND,
            "Keycloak accepts {}'s credentials",
            user.username
        );
        let to = submitted
            .headers()
            .get(LOCATION)
            .and_then(|v| v.to_str().ok())
            .expect("Keycloak's redirect")
            .to_owned();
        Url::parse(&to).expect("an absolute redirect")
    }
}

/// The `action` of Keycloak's login form (`id="kc-form-login"`), HTML entities decoded.
fn form_action(html: &str) -> String {
    let form = html
        .find("id=\"kc-form-login\"")
        .unwrap_or_else(|| panic!("Keycloak's login form: {html}"));
    let start = form + html[form..].find("action=\"").expect("form action") + "action=\"".len();
    let end = start + html[start..].find('"').expect("end of the form action");
    html[start..end].replace("&amp;", "&")
}

/// A login started at the server: the sealed pre-login cookie and the authorization URL.
struct Started {
    /// The value of the `__Host-planner_login` cookie.
    prelogin: String,
    /// The `Set-Cookie` header that set it.
    set_cookie: String,
    /// The provider's authorization URL.
    authorization_url: Url,
}

impl Started {
    /// The `state` parameter of the authorization URL.
    fn state(&self) -> String {
        query_value(&self.authorization_url, "state").expect("state")
    }
}

/// The value of the query parameter `name` of `url`.
fn query_value(url: &Url, name: &str) -> Option<String> {
    url.query_pairs()
        .find(|(n, _)| n == name)
        .map(|(_, v)| v.into_owned())
}

/// `GET /auth/login`: 303 to the provider, the pre-login cookie set.
async fn start(server: &TestServer) -> Started {
    let response = server
        .client()
        .get("/auth/login")
        .send()
        .await
        .expect("GET /auth/login");
    assert_eq!(response.status(), StatusCode::SEE_OTHER, "{response:?}");
    let to = location(&response);
    let set_cookie = set_cookie(&response, LOGIN_COOKIE)
        .expect("the pre-login cookie")
        .to_owned();
    Started {
        prelogin: cookie_value(&response, LOGIN_COOKIE).expect("a pre-login value"),
        set_cookie,
        authorization_url: Url::parse(&to).expect("an absolute authorization URL"),
    }
}

/// Signs `user` in at Keycloak for `started`; returns the query of the redirect to
/// `https://localhost:8443/auth/callback`, as the browser would present it to the server.
async fn authorize(started: &Started, user: RealmUser) -> String {
    let back = IdpBrowser::new()
        .sign_in(started.authorization_url.as_str(), user)
        .await;
    assert_eq!(
        format!("{}{}", back.origin().ascii_serialization(), back.path()),
        format!("{}/auth/callback", keycloak::PUBLIC_URL),
        "{back}"
    );
    assert_eq!(query_value(&back, "state"), Some(started.state()));
    assert!(query_value(&back, "code").is_some(), "{back}");
    back.query().expect("a query").to_owned()
}

/// `GET /auth/callback?<query>` with the pre-login cookie `prelogin`, if any.
async fn callback(server: &TestServer, prelogin: Option<&str>, query: &str) -> Response {
    let mut request = server.client().get(&format!("/auth/callback?{query}"));
    if let Some(value) = prelogin {
        request = request.header(COOKIE, format!("{LOGIN_COOKIE}={value}"));
    }
    request.send().await.expect("GET /auth/callback")
}

/// A completed login: the session cookie value and the callback response's `Set-Cookie`
/// headers.
struct LoggedIn {
    session: String,
    set_cookies: Vec<String>,
}

/// Asserts that `response` completes a login (303 to `/` with the session cookie) and returns
/// it.
fn logged_in(response: &Response) -> LoggedIn {
    assert_eq!(response.status(), StatusCode::SEE_OTHER, "{response:?}");
    assert_eq!(location(response), "/");
    LoggedIn {
        session: cookie_value(response, SESSION_COOKIE).expect("the session cookie"),
        set_cookies: response
            .headers()
            .get_all(SET_COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok().map(str::to_owned))
            .collect(),
    }
}

/// The whole login of `user`: start, Keycloak, callback.
async fn login(server: &TestServer, user: RealmUser) -> LoggedIn {
    let started = start(server).await;
    let query = authorize(&started, user).await;
    let response = callback(server, Some(&started.prelogin), &query).await;
    logged_in(&response)
}

/// `GET` of `path` with the session cookie `session`.
async fn page(server: &TestServer, session: &str, path: &str) -> Response {
    server
        .client()
        .get(path)
        .header(COOKIE, format!("{SESSION_COOKIE}={session}"))
        .send()
        .await
        .unwrap_or_else(|e| panic!("GET {path}: {e}"))
}

/// The session's synchronizer token, read where the browser reads it: the layout's
/// `<meta name="csrf-token">` (security.md, CSRF).
async fn csrf_token(server: &TestServer, session: &str) -> String {
    let response = page(server, session, "/").await;
    assert_eq!(response.status(), StatusCode::OK);
    let html = response.text().await.expect("home page");
    let marker = "<meta name=\"csrf-token\" content=\"";
    let start = html.find(marker).expect("the csrf-token meta") + marker.len();
    let end = start + html[start..].find('"').expect("end of the meta");
    html[start..end].to_owned()
}

/// `POST /auth/logout` with the session cookie, an empty urlencoded form, and the given
/// `Origin` and `X-CSRF-Token` headers.
async fn logout(
    server: &TestServer,
    session: &str,
    origin: Option<&str>,
    token: Option<&str>,
) -> Response {
    let mut request = server
        .client()
        .request(Method::POST, "/auth/logout")
        .header(COOKIE, format!("{SESSION_COOKIE}={session}"))
        .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body("");
    if let Some(origin) = origin {
        request = request.header(ORIGIN, origin);
    }
    if let Some(token) = token {
        request = request.header("x-csrf-token", token);
    }
    request.send().await.expect("POST /auth/logout")
}

/// The `users` row of `subject`.
async fn user_row(server: &TestServer, subject: &str) -> Option<UserRow> {
    let mut fixtures = server.fixtures().await;
    let row = fixtures.user_by_subject(subject).await;
    fixtures.close().await;
    row
}

/// The central audit entries about user `id`.
async fn user_entries(server: &TestServer, id: u32) -> Vec<CentralEntry> {
    let mut fixtures = server.fixtures().await;
    let entries = fixtures.central_audit("user", id).await;
    fixtures.close().await;
    entries
}

/// The number of sessions of user `id`.
async fn session_count(server: &TestServer, id: u32) -> u64 {
    let mut fixtures = server.fixtures().await;
    let count = fixtures.session_count(id).await;
    fixtures.close().await;
    count
}

/// The actions of `entries`, each checked to be by `user` from the WEBSITE (`GUI`).
fn actions_by(entries: &[CentralEntry], user: u32) -> Vec<&str> {
    for entry in entries {
        assert_eq!(entry.user_id, user, "{entry:?}");
        assert_eq!(entry.device_id, "GUI", "{entry:?}");
    }
    entries.iter().map(|e| e.action.as_str()).collect()
}

/// The decrypted pre-login payload of `value` (the cookie value as sent, percent-encoded as
/// `axum-extra` writes it), sealed with `key`.
fn unseal(key: &Key, value: &str) -> Option<String> {
    let mut jar = CookieJar::new();
    jar.add_original(Cookie::parse_encoded(format!("{LOGIN_COOKIE}={value}")).ok()?);
    jar.private(key)
        .get(LOGIN_COOKIE)
        .map(|c| c.value().to_owned())
}

/// `payload` sealed with `key` and percent-encoded, as the server's `PrivateCookieJar` writes
/// it in `Set-Cookie`.
fn seal(key: &Key, payload: &str) -> String {
    let mut jar = CookieJar::new();
    jar.private_mut(key)
        .add(Cookie::new(LOGIN_COOKIE, payload.to_owned()));
    let encoded = jar
        .get(LOGIN_COOKIE)
        .expect("the sealed cookie")
        .encoded()
        .to_string();
    encoded
        .split_once('=')
        .map(|(_, value)| value.to_owned())
        .expect("name=value")
}

/// Seconds since the Unix epoch, now (real UTC; T10).
fn unix_now() -> i64 {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("after the epoch")
        .as_secs();
    i64::try_from(secs).expect("seconds fit i64")
}

// ---------------------------------------------------------------------------------------------
// OIDC login (FR-IDN-001, FR-IDN-002, FR-IDN-004, FR-IDN-005, FR-IDN-017, FR-IDN-023,
// FR-IDN-024; security.md SE1, OIDC login steps 1–6)
// ---------------------------------------------------------------------------------------------

/// FR-IDN-001, FR-IDN-002, FR-IDN-024, SE1 step 2: `GET /auth/login` sends the browser to the
/// discovered authorization endpoint with the code flow, PKCE S256, `state` and `nonce`;
/// planner offers no credential form of its own.
#[tokio::test(flavor = "multi_thread")]
async fn fr_idn_001_002_024_login_redirects_to_the_provider_with_pkce() {
    let kc = TestKeycloak::shared().await;
    let server = oidc_server(kc, Metadata::Discovery, |_| {}).await;

    let first = start(&server).await;
    let url = &first.authorization_url;
    assert_eq!(
        format!("{}{}", url.origin().ascii_serialization(), url.path()),
        kc.authorization_endpoint()
    );
    let param = |name: &str| query_value(url, name).unwrap_or_else(|| panic!("{name} in {url}"));
    assert_eq!(param("response_type"), "code");
    let scopes: Vec<String> = param("scope").split(' ').map(str::to_owned).collect();
    for scope in ["openid", "profile", "email"] {
        assert!(scopes.iter().any(|s| s == scope), "{scopes:?}");
    }
    assert_eq!(param("client_id"), keycloak::CLIENT_ID);
    assert_eq!(
        param("redirect_uri"),
        format!("{}/auth/callback", keycloak::PUBLIC_URL)
    );
    assert_eq!(param("code_challenge_method"), "S256");
    for name in ["state", "nonce", "code_challenge"] {
        let value = param(name);
        // 32 bytes in base64url without padding; a SHA-256 for the challenge.
        assert_eq!(value.len(), 43, "{name} = {value}");
        assert!(
            value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'),
            "{name} = {value}"
        );
    }
    // The pre-login cookie carries them encrypted, never in clear.
    assert!(!first.prelogin.contains(&first.state()));

    // Fresh values at every start.
    let second = start(&server).await;
    assert_ne!(first.state(), second.state());
    assert_ne!(
        query_value(&first.authorization_url, "nonce"),
        query_value(&second.authorization_url, "nonce")
    );
    assert_ne!(
        query_value(&first.authorization_url, "code_challenge"),
        query_value(&second.authorization_url, "code_challenge")
    );

    // FR-IDN-002: no credentials are taken by planner itself.
    let post = server
        .client()
        .request(Method::POST, "/auth/login")
        .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body("username=ana&password=ana-pass")
        .send()
        .await
        .expect("POST /auth/login");
    assert!(post.status().is_client_error(), "{post:?}");
    assert!(set_cookie(&post, SESSION_COOKIE).is_none());

    server.stop().await;
}

/// FR-IDN-017, FR-IDN-004, SE1 steps 5–6 (discovery): the first login creates the profile with
/// the provider's `name` and `email`, audited as `create` `user` by the new user from `GUI`,
/// and opens a session with the P8 cookie; a later login reuses the profile and issues a new
/// session id. A user other than the configured first administrator does not become an
/// administrator, even when no administrator exists (FR-ACC-012).
#[tokio::test(flavor = "multi_thread")]
async fn fr_idn_017_004_first_login_creates_the_profile() {
    let kc = TestKeycloak::shared().await;
    let server = oidc_server(kc, Metadata::Discovery, |_| {}).await;
    assert!(user_row(&server, ANA.subject).await.is_none());

    let first = login(&server, ANA).await;
    let row = user_row(&server, ANA.subject)
        .await
        .expect("the profile is created");
    assert_eq!(row.name.as_deref(), ANA.name);
    assert_eq!(row.email.as_deref(), ANA.email);
    assert_eq!(row.displayname, None);
    assert!(!row.is_admin);
    assert!(!row.is_deactivated);
    assert_eq!(
        actions_by(&user_entries(&server, row.id).await, row.id),
        ["create"]
    );

    // The session cookie (security.md, WEBSITE sessions): opaque 32-byte id, P8 attributes,
    // Max-Age = the absolute lifetime.
    assert_eq!(first.session.len(), 43);
    let cookie = first
        .set_cookies
        .iter()
        .find(|c| c.starts_with(&format!("{SESSION_COOKIE}=")))
        .expect("the session cookie");
    for attribute in [
        "HttpOnly",
        "Secure",
        "SameSite=Lax",
        "Path=/",
        "Max-Age=604800",
    ] {
        assert!(cookie.contains(attribute), "{cookie}");
    }
    assert!(!cookie.contains("Domain"), "{cookie}");
    assert_login_cookie_expired(&first.set_cookies);

    let mut fixtures = server.fixtures().await;
    let session = fixtures
        .session_row(&first.session)
        .await
        .expect("the session row");
    fixtures.close().await;
    assert_eq!(session.user_id, row.id);
    assert!(session.created_secs_ago.abs() <= 60, "{session:?}");
    assert_eq!(
        page(&server, &first.session, "/").await.status(),
        StatusCode::OK
    );

    // A second login: the same profile, a new session id, no new entry.
    let second = login(&server, ANA).await;
    assert_ne!(first.session, second.session);
    let mut fixtures = server.fixtures().await;
    assert_eq!(fixtures.user_count().await, 1);
    fixtures.close().await;
    assert_eq!(session_count(&server, row.id).await, 2);
    assert_eq!(user_entries(&server, row.id).await.len(), 1);

    server.stop().await;
}

/// FR-IDN-023, FR-IDN-004: a 70-code-point `name` is truncated to its first 64 code points;
/// the absent `email` stays NULL; neither blocks the login.
#[tokio::test(flavor = "multi_thread")]
async fn fr_idn_023_long_name_truncated_to_64_and_absent_email_null() {
    let kc = TestKeycloak::shared().await;
    let server = oidc_server(kc, Metadata::Discovery, |_| {}).await;

    let session = login(&server, LONG_NAME).await;
    let row = user_row(&server, LONG_NAME.subject)
        .await
        .expect("the profile");
    let long = LONG_NAME.name.expect("a long name");
    assert_eq!(long.chars().count(), 70);
    let expected: String = long.chars().take(64).collect();
    assert_eq!(row.name.as_deref(), Some(expected.as_str()));
    assert_eq!(row.name.as_deref().map(|n| n.chars().count()), Some(64));
    assert_eq!(row.email, None);
    assert_eq!(
        page(&server, &session.session, "/").await.status(),
        StatusCode::OK
    );

    server.stop().await;
}

/// FR-IDN-005: once the profile exists, a login does not read the provider's profile data
/// again: a name changed in planner and a cleared e-mail survive the next login.
#[tokio::test(flavor = "multi_thread")]
async fn fr_idn_005_profile_not_read_again_after_creation() {
    let kc = TestKeycloak::shared().await;
    let server = oidc_server(kc, Metadata::Discovery, |_| {}).await;

    login(&server, BRUNO).await;
    let created = user_row(&server, BRUNO.subject).await.expect("the profile");
    assert_eq!(created.name.as_deref(), BRUNO.name);
    let mut fixtures = server.fixtures().await;
    fixtures.set_user_name(created.id, Some("Bruno C.")).await;
    fixtures.close().await;

    login(&server, BRUNO).await;
    let after = user_row(&server, BRUNO.subject).await.expect("the profile");
    assert_eq!(after.id, created.id);
    assert_eq!(after.name.as_deref(), Some("Bruno C."));
    assert_eq!(after.email.as_deref(), BRUNO.email);
    assert_eq!(
        actions_by(&user_entries(&server, created.id).await, created.id),
        ["create"]
    );

    server.stop().await;
}

/// FR-IDN-024, SE1 step 1: with explicit endpoints (authorization, token, JWKS, `UserInfo`)
/// and no discovery, the login completes and the profile takes the `UserInfo` claims.
#[tokio::test(flavor = "multi_thread")]
async fn fr_idn_024_explicit_endpoints_with_userinfo() {
    let kc = TestKeycloak::shared().await;
    let server = oidc_server(kc, Metadata::ExplicitWithUserInfo, |_| {}).await;

    let started = start(&server).await;
    assert_eq!(
        format!(
            "{}{}",
            started.authorization_url.origin().ascii_serialization(),
            started.authorization_url.path()
        ),
        kc.authorization_endpoint()
    );
    let query = authorize(&started, BRUNO).await;
    let session = logged_in(&callback(&server, Some(&started.prelogin), &query).await);
    let row = user_row(&server, BRUNO.subject).await.expect("the profile");
    assert_eq!(row.name.as_deref(), BRUNO.name);
    assert_eq!(row.email.as_deref(), BRUNO.email);
    assert_eq!(
        page(&server, &session.session, "/").await.status(),
        StatusCode::OK
    );

    server.stop().await;
}

/// FR-IDN-024, FR-IDN-023, SE1 step 5: with explicit endpoints and no `UserInfo` endpoint,
/// `name` and `email` come from the ID Token claims.
#[tokio::test(flavor = "multi_thread")]
async fn fr_idn_023_024_explicit_endpoints_without_userinfo_use_id_token_claims() {
    let kc = TestKeycloak::shared().await;
    let server = oidc_server(kc, Metadata::ExplicitWithoutUserInfo, |_| {}).await;

    login(&server, ANA).await;
    let row = user_row(&server, ANA.subject).await.expect("the profile");
    assert_eq!(row.name.as_deref(), ANA.name);
    assert_eq!(row.email.as_deref(), ANA.email);

    server.stop().await;
}

/// FR-IDN-014, SE1 step 5: the login of a deactivated user is refused with 403
/// `IDN_DEACTIVATED`; no session is created and the pre-login cookie is expired.
#[tokio::test(flavor = "multi_thread")]
async fn fr_idn_014_deactivated_user_refused_at_login() {
    let kc = TestKeycloak::shared().await;
    let server = oidc_server(kc, Metadata::Discovery, |_| {}).await;
    let id = server
        .insert_user(&NewUser::new(ANA.subject).deactivated())
        .await;

    let started = start(&server).await;
    let query = authorize(&started, ANA).await;
    let response = callback(&server, Some(&started.prelogin), &query).await;
    assert!(set_cookie(&response, SESSION_COOKIE).is_none());
    let cookies = assert_refusal(response, StatusCode::FORBIDDEN, "IDN_DEACTIVATED").await;
    assert_login_cookie_expired(&cookies);
    assert_eq!(session_count(&server, id).await, 0);
    let row = user_row(&server, ANA.subject).await.expect("the profile");
    assert!(row.is_deactivated);
    assert_eq!(user_entries(&server, id).await, []);

    server.stop().await;
}

// ---------------------------------------------------------------------------------------------
// First administrator (FR-ACC-012, FR-ACC-017; security.md, First administrator)
// ---------------------------------------------------------------------------------------------

/// FR-ACC-012 at first login: with no administrator, the first login of the configured `sub`
/// creates the profile as administrator, audited as `create` and `modify` `user` by that user
/// from `GUI` with one `createddt`.
#[tokio::test(flavor = "multi_thread")]
async fn fr_acc_012_first_administrator_at_first_login() {
    let kc = TestKeycloak::shared().await;
    let server = oidc_server(kc, Metadata::Discovery, |_| {}).await;

    let session = login(&server, ADMIN1).await;
    let row = user_row(&server, ADMIN1.subject)
        .await
        .expect("the profile");
    assert!(row.is_admin);
    let entries = user_entries(&server, row.id).await;
    assert_eq!(actions_by(&entries, row.id), ["create", "modify"]);
    assert_eq!(entries[0].createddt, entries[1].createddt);
    // The session acts as an administrator: the administrator user list opens.
    assert_eq!(
        page(&server, &session.session, "/admin/users")
            .await
            .status(),
        StatusCode::OK
    );

    server.stop().await;
}

/// FR-ACC-012 at a later login: an existing non-administrator profile of the configured
/// `sub`, with no administrator in the platform, becomes administrator at its next login,
/// audited as one `modify` `user` by that user from `GUI`.
#[tokio::test(flavor = "multi_thread")]
async fn fr_acc_012_first_administrator_at_a_later_login() {
    let kc = TestKeycloak::shared().await;
    let server = oidc_server(kc, Metadata::Discovery, |_| {}).await;
    let id = server.user(ADMIN1.subject).await;
    assert!(
        !user_row(&server, ADMIN1.subject)
            .await
            .expect("row")
            .is_admin
    );

    login(&server, ADMIN1).await;
    let row = user_row(&server, ADMIN1.subject)
        .await
        .expect("the profile");
    assert_eq!(row.id, id);
    assert!(row.is_admin);
    assert_eq!(actions_by(&user_entries(&server, id).await, id), ["modify"]);

    // The rule does not fire again for an administrator: no further entry.
    login(&server, ADMIN1).await;
    assert_eq!(user_entries(&server, id).await.len(), 1);

    server.stop().await;
}

/// FR-ACC-017: once any administrator exists, the configured `sub` receives no special
/// treatment: its first login creates a plain profile, and a later login leaves it so.
#[tokio::test(flavor = "multi_thread")]
async fn fr_acc_017_configured_user_has_no_special_treatment_once_an_admin_exists() {
    let kc = TestKeycloak::shared().await;
    let server = oidc_server(kc, Metadata::Discovery, |_| {}).await;
    server.admin("another-admin").await;

    login(&server, ADMIN1).await;
    let row = user_row(&server, ADMIN1.subject)
        .await
        .expect("the profile");
    assert!(!row.is_admin);
    assert_eq!(
        actions_by(&user_entries(&server, row.id).await, row.id),
        ["create"]
    );

    login(&server, ADMIN1).await;
    let row = user_row(&server, ADMIN1.subject)
        .await
        .expect("the profile");
    assert!(!row.is_admin);
    assert_eq!(user_entries(&server, row.id).await.len(), 1);

    server.stop().await;
}

/// FR-ACC-012, FR-IDN-014: a deactivated profile of the configured `sub` is refused before the
/// rule, so it does not become administrator even with no administrator in the platform.
#[tokio::test(flavor = "multi_thread")]
async fn fr_acc_012_idn_014_deactivated_first_administrator_refused_before_the_rule() {
    let kc = TestKeycloak::shared().await;
    let server = oidc_server(kc, Metadata::Discovery, |_| {}).await;
    let id = server
        .insert_user(&NewUser::new(ADMIN1.subject).deactivated())
        .await;

    let started = start(&server).await;
    let query = authorize(&started, ADMIN1).await;
    let response = callback(&server, Some(&started.prelogin), &query).await;
    assert_refusal(response, StatusCode::FORBIDDEN, "IDN_DEACTIVATED").await;
    let row = user_row(&server, ADMIN1.subject)
        .await
        .expect("the profile");
    assert!(!row.is_admin);
    assert_eq!(user_entries(&server, id).await, []);
    assert_eq!(session_count(&server, id).await, 0);

    server.stop().await;
}

/// FR-ACC-012 race at first login: two callbacks of the configured `sub`, with no profile and
/// no administrator, complete at the same time. Both logins succeed, and the outcome is the
/// one a serial order gives: one profile, administrator, one `create` and one `modify` entry,
/// two sessions (data-integrity-and-concurrency.md, Rule enforcement: `uq_users_idp_subject`
/// and the locking read of the administrators).
#[tokio::test(flavor = "multi_thread")]
async fn fr_acc_012_concurrent_first_logins_of_the_first_administrator() {
    let kc = TestKeycloak::shared().await;
    let server = oidc_server(kc, Metadata::Discovery, |_| {}).await;

    let a = start(&server).await;
    let b = start(&server).await;
    let query_a = authorize(&a, ADMIN1).await;
    let query_b = authorize(&b, ADMIN1).await;
    let (ra, rb) = tokio::join!(
        callback(&server, Some(&a.prelogin), &query_a),
        callback(&server, Some(&b.prelogin), &query_b)
    );
    let (la, lb) = (logged_in(&ra), logged_in(&rb));
    assert_ne!(la.session, lb.session);

    let mut fixtures = server.fixtures().await;
    assert_eq!(fixtures.user_count().await, 1);
    fixtures.close().await;
    let row = user_row(&server, ADMIN1.subject)
        .await
        .expect("the profile");
    assert!(row.is_admin);
    assert_eq!(
        actions_by(&user_entries(&server, row.id).await, row.id),
        ["create", "modify"]
    );
    assert_eq!(session_count(&server, row.id).await, 2);

    server.stop().await;
}

/// FR-ACC-012 race at a later login: two callbacks of the existing, non-administrator profile
/// of the configured `sub` complete at the same time: it becomes administrator once, with one
/// `modify` entry, and both logins succeed.
#[tokio::test(flavor = "multi_thread")]
async fn fr_acc_012_concurrent_later_logins_of_the_first_administrator() {
    let kc = TestKeycloak::shared().await;
    let server = oidc_server(kc, Metadata::Discovery, |_| {}).await;
    let id = server.user(ADMIN1.subject).await;

    let a = start(&server).await;
    let b = start(&server).await;
    let query_a = authorize(&a, ADMIN1).await;
    let query_b = authorize(&b, ADMIN1).await;
    let (ra, rb) = tokio::join!(
        callback(&server, Some(&a.prelogin), &query_a),
        callback(&server, Some(&b.prelogin), &query_b)
    );
    logged_in(&ra);
    logged_in(&rb);

    let row = user_row(&server, ADMIN1.subject)
        .await
        .expect("the profile");
    assert!(row.is_admin);
    assert_eq!(actions_by(&user_entries(&server, id).await, id), ["modify"]);
    assert_eq!(session_count(&server, id).await, 2);

    server.stop().await;
}

// ---------------------------------------------------------------------------------------------
// WEBSITE sessions (SE2; security.md, WEBSITE sessions)
// ---------------------------------------------------------------------------------------------

/// SE2 idle timeout with backdated rows (T10): a session of a real login last seen 7 h 59 min
/// ago is accepted and its `lastseendt` moves to now; last seen 8 h 1 min ago, a page answers
/// 401 with the login page and the row is deleted.
#[tokio::test(flavor = "multi_thread")]
async fn sessions_idle_timeout_with_backdated_rows() {
    let kc = TestKeycloak::shared().await;
    let server = oidc_server(kc, Metadata::Discovery, |_| {}).await;
    let session = login(&server, ANA).await.session;

    let mut fixtures = server.fixtures().await;
    fixtures
        .backdate_session(&session, -IDLE_SECS, -IDLE_SECS + 60)
        .await;
    fixtures.close().await;
    assert_eq!(page(&server, &session, "/").await.status(), StatusCode::OK);
    let mut fixtures = server.fixtures().await;
    let row = fixtures.session_row(&session).await.expect("still valid");
    assert!(
        row.last_seen_secs_ago <= 60,
        "lastseendt refreshed: {row:?}"
    );
    assert!(row.created_secs_ago >= IDLE_SECS, "createddt kept: {row:?}");

    fixtures
        .backdate_session(&session, -IDLE_SECS - 120, -IDLE_SECS - 60)
        .await;
    fixtures.close().await;
    assert_login_page(page(&server, &session, "/").await).await;
    let mut fixtures = server.fixtures().await;
    assert!(
        fixtures.session_row(&session).await.is_none(),
        "row deleted"
    );
    fixtures.close().await;
    // Gone for good: the next request is unauthenticated too.
    assert_login_page(page(&server, &session, "/").await).await;

    server.stop().await;
}

/// SE2 absolute timeout with backdated rows (T10): a session of a real login created 7 days
/// less one minute ago and last seen a minute ago is accepted; created 7 days and one minute
/// ago, a page answers 401 with the login page and the row is deleted.
#[tokio::test(flavor = "multi_thread")]
async fn sessions_absolute_timeout_with_backdated_rows() {
    let kc = TestKeycloak::shared().await;
    let server = oidc_server(kc, Metadata::Discovery, |_| {}).await;
    let session = login(&server, ANA).await.session;

    let mut fixtures = server.fixtures().await;
    fixtures
        .backdate_session(&session, -ABSOLUTE_SECS + 60, -60)
        .await;
    fixtures.close().await;
    assert_eq!(page(&server, &session, "/").await.status(), StatusCode::OK);

    let mut fixtures = server.fixtures().await;
    fixtures
        .backdate_session(&session, -ABSOLUTE_SECS - 60, -60)
        .await;
    fixtures.close().await;
    assert_login_page(page(&server, &session, "/").await).await;
    let mut fixtures = server.fixtures().await;
    assert!(
        fixtures.session_row(&session).await.is_none(),
        "row deleted"
    );
    fixtures.close().await;

    server.stop().await;
}

/// SE2 logout: `POST /auth/logout` of a real login, with the synchronizer token from the page
/// and the public `Origin`, answers 303 to `/`, expires the cookie and deletes the row; the
/// old cookie then gets the login page.
#[tokio::test(flavor = "multi_thread")]
async fn sessions_logout_303_and_row_gone() {
    let kc = TestKeycloak::shared().await;
    let server = oidc_server(kc, Metadata::Discovery, |_| {}).await;
    let session = login(&server, ANA).await.session;
    let token = csrf_token(&server, &session).await;

    let response = logout(&server, &session, Some(keycloak::PUBLIC_URL), Some(&token)).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(location(&response), "/");
    let expired = set_cookie(&response, SESSION_COOKIE).expect("the cookie is expired");
    assert!(expired.contains("Max-Age=0"), "{expired}");
    for attribute in ["HttpOnly", "Secure", "SameSite=Lax", "Path=/"] {
        assert!(expired.contains(attribute), "{expired}");
    }

    let mut fixtures = server.fixtures().await;
    assert!(
        fixtures.session_row(&session).await.is_none(),
        "row deleted"
    );
    fixtures.close().await;
    assert_login_page(page(&server, &session, "/").await).await;

    server.stop().await;
}

/// FR-IDN-014, SE2 deactivation: deactivating a user deletes all the user's sessions in the
/// deactivation transaction: both sessions of real logins are gone at once and get the login
/// page, and a new login is refused with 403 `IDN_DEACTIVATED`.
#[tokio::test(flavor = "multi_thread")]
async fn fr_idn_014_deactivation_deletes_sessions() {
    let kc = TestKeycloak::shared().await;
    let server = oidc_server(kc, Metadata::Discovery, |_| {}).await;
    let first = login(&server, ANA).await.session;
    let second = login(&server, ANA).await.session;
    let ana = user_row(&server, ANA.subject).await.expect("the profile");
    assert_eq!(session_count(&server, ana.id).await, 2);

    let admin = server.admin("platform-admin").await;
    let admin_session = server.session(admin).await;
    let caller = server.session_caller(&admin_session).await;
    server
        .services()
        .identity()
        .deactivate_user(&caller, ana.id)
        .await
        .unwrap_or_else(|e| panic!("deactivate: {} {}", e.code().as_str(), e.detail()));

    assert_eq!(session_count(&server, ana.id).await, 0);
    assert_login_page(page(&server, &first, "/").await).await;
    assert_login_page(page(&server, &second, "/").await).await;

    let started = start(&server).await;
    let query = authorize(&started, ANA).await;
    let response = callback(&server, Some(&started.prelogin), &query).await;
    assert_refusal(response, StatusCode::FORBIDDEN, "IDN_DEACTIVATED").await;
    assert_eq!(session_count(&server, ana.id).await, 0);

    server.stop().await;
}

// ---------------------------------------------------------------------------------------------
// CSRF (SE3; security.md, CSRF)
// ---------------------------------------------------------------------------------------------

/// SE3 end to end, on the session of a real login: a state-changing request without the
/// synchronizer token, with a wrong token, with the token of another session, without
/// `Origin`, or with a foreign `Origin` is refused with 403 `CSRF_REJECTED`, and the session
/// survives each refusal; with both, it passes.
#[tokio::test(flavor = "multi_thread")]
async fn csrf_missing_or_wrong_token_and_missing_or_foreign_origin_rejected() {
    let kc = TestKeycloak::shared().await;
    let server = oidc_server(kc, Metadata::Discovery, |_| {}).await;
    let session = login(&server, ANA).await.session;
    let token = csrf_token(&server, &session).await;
    let other_session = login(&server, BRUNO).await.session;
    let other_token = csrf_token(&server, &other_session).await;
    assert_ne!(token, other_token);
    let wrong = "A".repeat(43);
    let public = Some(keycloak::PUBLIC_URL);

    let cases: [(&str, Option<&str>, Option<&str>); 6] = [
        ("missing token", public, None),
        ("wrong token", public, Some(wrong.as_str())),
        (
            "another session's token",
            public,
            Some(other_token.as_str()),
        ),
        ("missing Origin", None, Some(token.as_str())),
        (
            "foreign Origin",
            Some("https://evil.test"),
            Some(token.as_str()),
        ),
        (
            "Origin with another scheme",
            Some("http://localhost:8443"),
            Some(token.as_str()),
        ),
    ];
    for (case, origin, csrf) in cases {
        let response = logout(&server, &session, origin, csrf).await;
        assert!(
            set_cookie(&response, SESSION_COOKIE).is_none(),
            "{case}: the cookie is kept"
        );
        assert_refusal(response, StatusCode::FORBIDDEN, "CSRF_REJECTED").await;
        let mut fixtures = server.fixtures().await;
        assert!(
            fixtures.session_row(&session).await.is_some(),
            "{case}: the session survives"
        );
        fixtures.close().await;
    }

    // The token in the form field instead of the header passes too (security.md, CSRF 2).
    let response = server
        .client()
        .request(Method::POST, "/auth/logout")
        .header(COOKIE, format!("{SESSION_COOKIE}={session}"))
        .header(ORIGIN, keycloak::PUBLIC_URL)
        .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(support::form_urlencoded(&[("csrf_token", &token)]))
        .send()
        .await
        .expect("POST /auth/logout with the field");
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    let mut fixtures = server.fixtures().await;
    assert!(fixtures.session_row(&session).await.is_none());
    assert!(fixtures.session_row(&other_session).await.is_some());
    fixtures.close().await;

    server.stop().await;
}

// ---------------------------------------------------------------------------------------------
// Pre-login cookie (security.md, Pre-login cookie; OIDC login step 3)
// ---------------------------------------------------------------------------------------------

/// Pre-login cookie attributes, and refusals with 400 `AUTH_LOGIN_INVALID` before any code
/// exchange: a tampered cookie, an absent cookie, a `state` that differs from the cookie's,
/// and an authorization response with `error`. Each refusal expires the cookie and creates no
/// profile; the untouched cookie then completes the same login, so each refusal came from the
/// change alone.
#[tokio::test(flavor = "multi_thread")]
async fn prelogin_cookie_tampered_absent_or_mismatched_refused() {
    let kc = TestKeycloak::shared().await;
    let server = oidc_server(kc, Metadata::Discovery, |_| {}).await;

    let started = start(&server).await;
    for attribute in [
        "HttpOnly",
        "Secure",
        "SameSite=Lax",
        "Path=/",
        "Max-Age=600",
    ] {
        assert!(
            started.set_cookie.contains(attribute),
            "{}",
            started.set_cookie
        );
    }
    assert!(
        !started.set_cookie.contains("Domain"),
        "{}",
        started.set_cookie
    );
    let query = authorize(&started, ANA).await;

    // Tampered: one character of the sealed value changed.
    let mut tampered: Vec<char> = started.prelogin.chars().collect();
    let middle = tampered.len() / 2;
    tampered[middle] = if tampered[middle] == 'A' { 'B' } else { 'A' };
    let tampered: String = tampered.into_iter().collect();
    let cookies = assert_refusal(
        callback(&server, Some(&tampered), &query).await,
        StatusCode::BAD_REQUEST,
        "AUTH_LOGIN_INVALID",
    )
    .await;
    assert_login_cookie_expired(&cookies);

    // Absent.
    let cookies = assert_refusal(
        callback(&server, None, &query).await,
        StatusCode::BAD_REQUEST,
        "AUTH_LOGIN_INVALID",
    )
    .await;
    assert_login_cookie_expired(&cookies);

    // `state` differs from the cookie's.
    let other_state = query.replace(
        &format!("state={}", started.state()),
        &format!("state={}", "B".repeat(43)),
    );
    assert_ne!(other_state, query);
    assert_refusal(
        callback(&server, Some(&started.prelogin), &other_state).await,
        StatusCode::BAD_REQUEST,
        "AUTH_LOGIN_INVALID",
    )
    .await;

    // The provider answered with an error (for example the user cancelled).
    let error = format!("state={}&error=access_denied", started.state());
    assert_refusal(
        callback(&server, Some(&started.prelogin), &error).await,
        StatusCode::BAD_REQUEST,
        "AUTH_LOGIN_INVALID",
    )
    .await;

    let mut fixtures = server.fixtures().await;
    assert_eq!(
        fixtures.user_count().await,
        0,
        "no refusal created a profile"
    );
    fixtures.close().await;

    // The untouched cookie completes the login with the same code.
    logged_in(&callback(&server, Some(&started.prelogin), &query).await);

    server.stop().await;
}

/// Pre-login cookie expiry (T10: an offset from the real UTC time): the real payload resealed
/// with an expiry one second in the past is refused with 400 `AUTH_LOGIN_INVALID`; the same
/// payload with an expiry a minute ahead completes the login.
#[tokio::test(flavor = "multi_thread")]
async fn prelogin_cookie_expired_refused() {
    let kc = TestKeycloak::shared().await;
    let server = oidc_server(kc, Metadata::Discovery, |_| {}).await;

    let started = start(&server).await;
    let payload = unseal(&current_key(), &started.prelogin).expect("the server's key opens it");
    let (head, expires) = payload
        .rsplit_once('.')
        .expect("state.nonce.verifier.expiry");
    let expires: i64 = expires.parse().expect("an expiry in seconds");
    // Lifetime: 10 minutes (security.md, Pre-login cookie).
    assert!((expires - unix_now() - 600).abs() <= 60, "{expires}");
    let query = authorize(&started, ANA).await;

    let past = seal(&current_key(), &format!("{head}.{}", unix_now() - 1));
    let cookies = assert_refusal(
        callback(&server, Some(&past), &query).await,
        StatusCode::BAD_REQUEST,
        "AUTH_LOGIN_INVALID",
    )
    .await;
    assert_login_cookie_expired(&cookies);
    assert!(user_row(&server, ANA.subject).await.is_none());

    let ahead = seal(&current_key(), &format!("{head}.{}", unix_now() + 60));
    logged_in(&callback(&server, Some(&ahead), &query).await);

    server.stop().await;
}

/// Pre-login cookie reuse: the callback that completes a login expires the cookie in its
/// response (security.md, OIDC login step 3: "used once"); presenting the same cookie again
/// with the same callback is refused and opens no session (the code is spent at the
/// provider: 503 `AUTH_IDP_UNAVAILABLE`, an invalid token response).
#[tokio::test(flavor = "multi_thread")]
async fn prelogin_cookie_reused_refused() {
    let kc = TestKeycloak::shared().await;
    let server = oidc_server(kc, Metadata::Discovery, |_| {}).await;

    let started = start(&server).await;
    let query = authorize(&started, ANA).await;
    let first = logged_in(&callback(&server, Some(&started.prelogin), &query).await);
    assert_login_cookie_expired(&first.set_cookies);
    let ana = user_row(&server, ANA.subject).await.expect("the profile");

    let replay = callback(&server, Some(&started.prelogin), &query).await;
    assert!(set_cookie(&replay, SESSION_COOKIE).is_none());
    let cookies = assert_refusal(
        replay,
        StatusCode::SERVICE_UNAVAILABLE,
        "AUTH_IDP_UNAVAILABLE",
    )
    .await;
    assert_login_cookie_expired(&cookies);
    assert_eq!(session_count(&server, ana.id).await, 1);

    server.stop().await;
}

/// Pre-login cookie reuse with a fresh code: the cookie of a completed login, presented again
/// with a new authorization code that the provider issued for the same authorization request
/// (same `state`, `nonce` and PKCE challenge), should be refused (testing.md › Integration
/// tests, Pre-login cookie: "reused cookies refused").
#[tokio::test(flavor = "multi_thread")]
#[ignore = "FINDING on task #123: a pre-login cookie is single-use only through its expiry in the browser; the server accepts it again with a fresh code"]
async fn prelogin_cookie_reused_with_a_fresh_code_refused() {
    let kc = TestKeycloak::shared().await;
    let server = oidc_server(kc, Metadata::Discovery, |_| {}).await;

    let started = start(&server).await;
    let query = authorize(&started, ANA).await;
    logged_in(&callback(&server, Some(&started.prelogin), &query).await);
    let ana = user_row(&server, ANA.subject).await.expect("the profile");

    // The same authorization URL signed in again: a new code for the same `state`.
    let again = authorize(&started, ANA).await;
    assert_ne!(again, query);
    let replay = callback(&server, Some(&started.prelogin), &again).await;
    assert_ne!(
        replay.status(),
        StatusCode::SEE_OTHER,
        "the reused cookie is refused"
    );
    assert!(set_cookie(&replay, SESSION_COOKIE).is_none());
    assert_eq!(session_count(&server, ana.id).await, 1);

    server.stop().await;
}

/// Pre-login key rotation: with `PLANNER_COOKIE_KEY_PREVIOUS` set, a cookie sealed with the
/// previous key is accepted and completes the login; one sealed with a key the server does
/// not hold is refused with 400 `AUTH_LOGIN_INVALID`.
#[tokio::test(flavor = "multi_thread")]
async fn prelogin_cookie_previous_key_accepted_during_rotation() {
    let kc = TestKeycloak::shared().await;
    let server = oidc_server(kc, Metadata::Discovery, |config| {
        config.cookie_key_previous = Some(previous_key());
    })
    .await;

    let started = start(&server).await;
    let payload = unseal(&current_key(), &started.prelogin).expect("sealed with the current key");
    assert!(unseal(&previous_key(), &started.prelogin).is_none());
    let query = authorize(&started, ANA).await;

    let unknown = seal(&unknown_key(), &payload);
    assert_refusal(
        callback(&server, Some(&unknown), &query).await,
        StatusCode::BAD_REQUEST,
        "AUTH_LOGIN_INVALID",
    )
    .await;

    let previous = seal(&previous_key(), &payload);
    assert_ne!(previous, started.prelogin);
    let session = logged_in(&callback(&server, Some(&previous), &query).await);
    assert_eq!(
        page(&server, &session.session, "/").await.status(),
        StatusCode::OK
    );

    server.stop().await;
}

/// SE1 step 2, Login refusals: with the provider unreachable, `GET /auth/login` is refused with
/// 503 `AUTH_IDP_UNAVAILABLE` and sets no pre-login cookie (the harness's issuer is
/// `https://idp.invalid/...`, RFC 2606).
#[tokio::test(flavor = "multi_thread")]
async fn fr_idn_001_unreachable_provider_refused_at_login() {
    let server = TestServer::start().await;
    let response = server
        .client()
        .get("/auth/login")
        .send()
        .await
        .expect("GET /auth/login");
    assert!(set_cookie(&response, LOGIN_COOKIE).is_none());
    assert_refusal(
        response,
        StatusCode::SERVICE_UNAVAILABLE,
        "AUTH_IDP_UNAVAILABLE",
    )
    .await;
    server.stop().await;
}
