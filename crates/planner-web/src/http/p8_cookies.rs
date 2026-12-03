//! P8 cookie attributes and pre-login cookie sealing (security.md, WEBSITE sessions, Pre-login
//! cookie; layered-architecture.md P8).
//!
//! * `__Host-planner_session`: the opaque session id the Identity unit returned at login,
//!   `HttpOnly; Secure; SameSite=Lax; Path=/`, no `Domain`, `Max-Age` = the remaining absolute
//!   lifetime. It is read as is and handed to the Authentication unit.
//! * `__Host-planner_login`: the pre-login payload the Identity unit produced, encrypted with
//!   `PLANNER_COOKIE_KEY` by `axum-extra`'s `PrivateCookieJar` (authenticated encryption),
//!   `HttpOnly; Secure; SameSite=Lax; Path=/; Max-Age=600`. A cookie the current key cannot
//!   decrypt is tried with `PLANNER_COOKIE_KEY_PREVIOUS`; one neither key decrypts is absent.
//!   Its content (verifier, `state`, `nonce`, expiry) is produced and checked by the business
//!   layer; P8 only seals and unseals it.
//! * `__Host-planner_project`: the remembered project (security.md SE8, Remembered-project
//!   cookie), the project name as is, neither encrypted nor signed,
//!   `HttpOnly; Secure; SameSite=Lax; Path=/; Max-Age=31536000`. Written on every 200 full
//!   project page ([`remember_project`]); read raw on `/` and on the pages outside any project
//!   and handed to `IProjectService::project_switcher`, which validates it. Independent of the
//!   session: nothing expires it.
//!
//! An expired cookie keeps the attributes of the cookie it replaces, since browsers refuse a
//! `__Host-` cookie without `Secure` and `Path=/` (S43).

use axum::http::HeaderMap;
use axum_extra::extract::cookie::{Cookie, CookieJar, Key, PrivateCookieJar, SameSite};

/// The session cookie's name (security.md, WEBSITE sessions).
pub const SESSION_COOKIE: &str = "__Host-planner_session";

/// The pre-login cookie's name (security.md, Pre-login cookie).
pub const LOGIN_COOKIE: &str = "__Host-planner_login";

/// The pre-login cookie's `Max-Age`, 10 minutes (security.md, Pre-login cookie).
pub const LOGIN_MAX_AGE_SECS: i64 = 600;

/// The remembered-project cookie's name (security.md, Remembered-project cookie).
pub const PROJECT_COOKIE: &str = "__Host-planner_project";

/// The remembered-project cookie's `Max-Age`, 365 days, below the 400-day limit of user agents
/// (security.md, Remembered-project cookie; S43 §5.5).
pub const PROJECT_MAX_AGE_SECS: i64 = 31_536_000;

/// The keys of the pre-login cookie: `PLANNER_COOKIE_KEY` and, during a rotation,
/// `PLANNER_COOKIE_KEY_PREVIOUS`, used for decryption only.
#[derive(Clone)]
pub struct CookieKeys {
    current: Key,
    previous: Option<Key>,
}

impl std::fmt::Debug for CookieKeys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CookieKeys([REDACTED])")
    }
}

impl CookieKeys {
    /// The keys; the server builds each with `Key::try_from` and refuses to start on error.
    #[must_use]
    pub const fn new(current: Key, previous: Option<Key>) -> Self {
        Self { current, previous }
    }
}

/// A cookie with the attributes of P8: `HttpOnly; Secure; SameSite=Lax; Path=/`, no `Domain`.
fn base(name: &'static str, value: String) -> Cookie<'static> {
    Cookie::build((name, value))
        .http_only(true)
        .secure(true)
        .same_site(SameSite::Lax)
        .path("/")
        .build()
}

/// The same cookie, expired: empty value, `Max-Age=0` and a past `Expires`.
fn expired(name: &'static str) -> Cookie<'static> {
    let mut cookie = base(name, String::new());
    cookie.make_removal();
    cookie
}

/// The session cookie carrying `session_id` for `max_age` seconds.
pub fn session_cookie(session_id: String, max_age: u32) -> CookieJar {
    let mut cookie = base(SESSION_COOKIE, session_id);
    cookie.set_max_age(time::Duration::seconds(i64::from(max_age)));
    CookieJar::new().add(cookie)
}

/// The response cookies that expire the session cookie (logout).
pub fn expire_session_cookie() -> CookieJar {
    CookieJar::new().add(expired(SESSION_COOKIE))
}

/// The value of the session cookie of a request, as sent.
#[must_use]
pub fn session_id(headers: &HeaderMap) -> Option<String> {
    CookieJar::from_headers(headers)
        .get(SESSION_COOKIE)
        .map(|cookie| cookie.value().to_owned())
}

/// The remembered-project cookie naming `project`, a valid project name (FR-PRJ-005), whose
/// characters are all `cookie-octet`s (S43 §4.1.1), so it is written without quoting.
#[must_use]
pub fn remember_project(project: &str) -> Cookie<'static> {
    let mut cookie = base(PROJECT_COOKIE, project.to_owned());
    cookie.set_max_age(time::Duration::seconds(PROJECT_MAX_AGE_SECS));
    cookie
}

/// The raw value of the remembered-project cookie, when the request carries one; the business
/// layer validates it (security.md, Remembered-project cookie, Read).
#[must_use]
pub fn remembered_project(headers: &HeaderMap) -> Option<String> {
    CookieJar::from_headers(headers)
        .get(PROJECT_COOKIE)
        .map(|cookie| cookie.value().to_owned())
}

/// The response cookies that set the pre-login cookie: `payload`, encrypted with the current
/// key, for 10 minutes.
pub fn seal_login(keys: &CookieKeys, payload: String) -> PrivateCookieJar {
    let mut cookie = base(LOGIN_COOKIE, payload);
    cookie.set_max_age(time::Duration::seconds(LOGIN_MAX_AGE_SECS));
    PrivateCookieJar::new(keys.current.clone()).add(cookie)
}

/// The response cookies that expire the pre-login cookie, so it is used once.
pub fn expire_login() -> CookieJar {
    CookieJar::new().add(expired(LOGIN_COOKIE))
}

/// The decrypted pre-login payload of a request: decrypted with the current key, else with the
/// previous key; `None` when the cookie is absent or neither key decrypts it.
#[must_use]
pub fn unseal_login(keys: &CookieKeys, headers: &HeaderMap) -> Option<String> {
    let open = |key: &Key| {
        PrivateCookieJar::from_headers(headers, key.clone())
            .get(LOGIN_COOKIE)
            .map(|cookie| cookie.value().to_owned())
    };
    open(&keys.current).or_else(|| keys.previous.as_ref().and_then(open))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::{HeaderValue, header};
    use axum::response::IntoResponse;

    fn key(byte: u8) -> Key {
        Key::try_from(&[byte; 64][..]).unwrap()
    }

    /// The `Set-Cookie` values of `parts`.
    fn set_cookies(response: &axum::response::Response) -> Vec<String> {
        response
            .headers()
            .get_all(header::SET_COOKIE)
            .iter()
            .map(|v| v.to_str().unwrap().to_owned())
            .collect()
    }

    /// A request carrying the cookie of `set_cookie` (name=value only).
    fn request_with(set_cookie: &str) -> HeaderMap {
        let pair = set_cookie.split(';').next().unwrap();
        let mut headers = HeaderMap::new();
        headers.insert(header::COOKIE, HeaderValue::from_str(pair).unwrap());
        headers
    }

    fn has_attributes(value: &str) {
        for attribute in ["HttpOnly", "Secure", "SameSite=Lax", "Path=/"] {
            assert!(value.contains(attribute), "{value}");
        }
        assert!(!value.contains("Domain"), "{value}");
    }

    #[test]
    fn session_cookie_attributes() {
        let response = session_cookie("abc".to_owned(), 604_800).into_response();
        let cookies = set_cookies(&response);
        assert_eq!(cookies.len(), 1);
        assert!(cookies[0].starts_with("__Host-planner_session=abc"));
        assert!(cookies[0].contains("Max-Age=604800"));
        has_attributes(&cookies[0]);
        assert_eq!(
            session_id(&request_with(&cookies[0])).as_deref(),
            Some("abc")
        );
        let expired = set_cookies(&expire_session_cookie().into_response());
        assert!(expired[0].starts_with("__Host-planner_session=;"));
        assert!(expired[0].contains("Max-Age=0"));
        has_attributes(&expired[0]);
    }

    #[test]
    fn remembered_project_cookie_attributes() {
        let cookie = remember_project("alpha").to_string();
        assert!(
            cookie.starts_with("__Host-planner_project=alpha;"),
            "{cookie}"
        );
        assert!(cookie.contains("Max-Age=31536000"), "{cookie}");
        assert!(!cookie.contains("Expires"), "{cookie}");
        has_attributes(&cookie);
        assert_eq!(
            remembered_project(&request_with(&cookie)).as_deref(),
            Some("alpha")
        );
        assert_eq!(remembered_project(&HeaderMap::new()), None);
    }

    #[test]
    fn login_cookie_is_sealed_and_unsealed_with_either_key() {
        let old = CookieKeys::new(key(1), None);
        let response = seal_login(&old, "payload".to_owned()).into_response();
        let cookies = set_cookies(&response);
        assert_eq!(cookies.len(), 1);
        assert!(cookies[0].starts_with("__Host-planner_login="));
        assert!(!cookies[0].contains("payload"));
        assert!(cookies[0].contains("Max-Age=600"));
        has_attributes(&cookies[0]);
        let request = request_with(&cookies[0]);
        assert_eq!(unseal_login(&old, &request).as_deref(), Some("payload"));

        let rotated = CookieKeys::new(key(2), Some(key(1)));
        assert_eq!(unseal_login(&rotated, &request).as_deref(), Some("payload"));
        let other = CookieKeys::new(key(3), Some(key(2)));
        assert_eq!(unseal_login(&other, &request), None);
        assert_eq!(unseal_login(&old, &HeaderMap::new()), None);

        let expired = set_cookies(&expire_login().into_response());
        assert!(expired[0].starts_with("__Host-planner_login=;"));
        has_attributes(&expired[0]);
    }
}
