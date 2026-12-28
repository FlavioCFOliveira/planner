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
//! * `__Secure-planner_board`: the remembered board of one project (security.md SE13,
//!   Remembered-board cookie), `Secure; HttpOnly; SameSite=Lax; Path=/projects/<p>/boards;
//!   Max-Age=31536000`, value `v1.<board>.<Q>[.r=<id>-<id>-<id>]`, at most 2,048 bytes
//!   ([`remember_board`]); read leniently by [`remembered_board`], the business layer
//!   validating its content (`IBoardService::remembered_board`).
//!
//! An expired cookie keeps the attributes of the cookie it replaces, since browsers refuse a
//! `__Host-` cookie without `Secure` and `Path=/` (S43).

use axum::http::HeaderMap;
use axum_extra::extract::cookie::{Cookie, CookieJar, Key, PrivateCookieJar, SameSite};
use planner_business_contracts::dto::RECENT_BOARDS;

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

/// The remembered-board cookie's name (security.md, Remembered-board cookie).
pub const BOARD_COOKIE: &str = "__Secure-planner_board";

/// The remembered-board cookie's `Max-Age`, 365 days (security.md, Remembered-board cookie).
pub const BOARD_MAX_AGE_SECS: i64 = 31_536_000;

/// The largest value of the remembered-board cookie, in bytes (FR-KBN-064).
pub const BOARD_MAX_VALUE: usize = 2048;

/// The number of boards the `r` part of the remembered-board cookie keeps (security.md,
/// Remembered-board cookie, Value): with the board shown, those that the switcher lists.
pub const BOARD_RECENT: usize = RECENT_BOARDS - 1;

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

/// The remembered-board cookie as a request carries it, its envelope parsed (security.md,
/// Remembered-board cookie, Read): untrusted, the business layer checks the board and the
/// filter (BR-KBN-007).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BoardCookie {
    /// The board last shown.
    pub board: u16,
    /// The canonical filter query of that board, decoded once (`<Q>`); empty for no filter.
    pub query: String,
    /// The boards shown before it, most recent first (`r`); empty when absent or malformed.
    pub recent: Vec<u16>,
}

impl BoardCookie {
    /// The `Recent` section of the switcher: the board then the `r` ids (FR-KBN-058).
    #[must_use]
    pub fn recent_section(&self) -> Vec<u16> {
        let mut ids = Vec::with_capacity(self.recent.len() + 1);
        ids.push(self.board);
        ids.extend(self.recent.iter().copied().filter(|id| *id != self.board));
        ids
    }

    /// The `r` list of the next cookie, written when `shown` is shown: this board then its `r`
    /// ids, `shown` removed, the first 3 kept (security.md, Remembered-board cookie, Written).
    #[must_use]
    pub fn next_recent(&self, shown: u16) -> Vec<u16> {
        let mut ids: Vec<u16> = Vec::with_capacity(BOARD_RECENT);
        for id in std::iter::once(self.board).chain(self.recent.iter().copied()) {
            if id != shown && !ids.contains(&id) && ids.len() < BOARD_RECENT {
                ids.push(id);
            }
        }
        ids
    }
}

/// Whether `byte` is kept as is in the `<Q>` of the remembered-board cookie: `A–Z a–z 0–9 - _
/// ~`, so the value holds no `.` (security.md, Remembered-board cookie, Value).
const fn cookie_unreserved(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'~')
}

/// `query` percent-encoded again for the cookie: every byte outside [`cookie_unreserved`] as
/// `%HH`, upper-case hex.
fn encode_cookie_query(query: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(query.len());
    for byte in query.bytes() {
        if cookie_unreserved(byte) {
            out.push(char::from(byte));
        } else {
            out.push('%');
            out.push(char::from(HEX[usize::from(byte >> 4)]));
            out.push(char::from(HEX[usize::from(byte & 0x0F)]));
        }
    }
    out
}

/// The `<Q>` of a cookie decoded: `None` when a `%` is not followed by two hex digits, a byte
/// is not a cookie octet of the encoding, or the result is not UTF-8.
fn decode_cookie_query(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while let Some(&byte) = bytes.get(i) {
        if byte == b'%' {
            let hex = |b: u8| char::from(b).to_digit(16);
            let high = bytes.get(i + 1).copied().and_then(hex)?;
            let low = bytes.get(i + 2).copied().and_then(hex)?;
            out.push(u8::try_from(high * 16 + low).ok()?);
            i += 3;
        } else if cookie_unreserved(byte) {
            out.push(byte);
            i += 1;
        } else {
            return None;
        }
    }
    String::from_utf8(out).ok()
}

/// The value `v1.<board>.<Q>[.r=<ids>]` of the remembered-board cookie; `<Q>` empty when the
/// value would exceed 2,048 bytes, never a shortened `<Q>` (FR-KBN-064).
#[must_use]
pub fn board_cookie_value(board: u16, query: &str, recent: &[u16]) -> String {
    let tail = if recent.is_empty() {
        String::new()
    } else {
        let ids: Vec<String> = recent.iter().map(u16::to_string).collect();
        format!(".r={}", ids.join("-"))
    };
    let full = format!("v1.{board}.{}{tail}", encode_cookie_query(query));
    if full.len() <= BOARD_MAX_VALUE {
        full
    } else {
        format!("v1.{board}.{tail}")
    }
}

/// Parses the value of the remembered-board cookie (security.md, Remembered-board cookie,
/// Read): `None` when it is not `v1`, the board is not a `u16` or `<Q>` does not decode to
/// UTF-8; an `r` part that does not parse gives no recent boards.
#[must_use]
pub fn parse_board_cookie(value: &str) -> Option<BoardCookie> {
    let mut parts = value.split('.');
    if parts.next()? != "v1" {
        return None;
    }
    let board_text = parts.next()?;
    if board_text.is_empty() || !board_text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let board = board_text.parse().ok()?;
    let query = decode_cookie_query(parts.next()?)?;
    let recent = match (parts.next(), parts.next()) {
        (None, _) => Vec::new(),
        (Some(r), None) => r
            .strip_prefix("r=")
            .and_then(|ids| {
                ids.split('-')
                    .map(|id| {
                        (!id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
                            .then(|| id.parse::<u16>().ok())
                            .flatten()
                    })
                    .collect::<Option<Vec<u16>>>()
            })
            .unwrap_or_default(),
        (Some(_), Some(_)) => return None,
    };
    Some(BoardCookie {
        board,
        query,
        recent,
    })
}

/// The remembered-board cookie of a request, parsed; `None` when absent or malformed. The
/// browser sends only the cookie of the request's project (`Path=/projects/<p>/boards`).
///
/// The value is read raw, as [`remember_board`] writes it: `CookieJar` percent-decodes values
/// (`Cookie::parse_encoded`), which would decode the `%HH` of `<Q>` once more and break the
/// envelope of every filtered board.
#[must_use]
pub fn remembered_board(headers: &HeaderMap) -> Option<BoardCookie> {
    headers
        .get_all(axum::http::header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(Cookie::split_parse)
        .filter_map(Result::ok)
        .find(|cookie| cookie.name() == BOARD_COOKIE)
        .and_then(|cookie| parse_board_cookie(cookie.value()))
}

/// The remembered-board cookie of `project`: `board` with the canonical filter query `query`
/// and the boards shown before it, `Secure; HttpOnly; SameSite=Lax;
/// Path=/projects/<p>/boards; Max-Age=31536000` (security.md, Remembered-board cookie).
#[must_use]
pub fn remember_board(project: &str, board: u16, query: &str, recent: &[u16]) -> Cookie<'static> {
    Cookie::build((BOARD_COOKIE, board_cookie_value(board, query, recent)))
        .http_only(true)
        .secure(true)
        .same_site(SameSite::Lax)
        .path(format!("/projects/{project}/boards"))
        .max_age(time::Duration::seconds(BOARD_MAX_AGE_SECS))
        .build()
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
    fn remembered_board_cookie_round_trips() {
        let cookie = remember_board("alpha", 7, "tag=a%20b&search=x.y", &[3, 5]).to_string();
        assert!(
            cookie.starts_with("__Secure-planner_board=v1.7."),
            "{cookie}"
        );
        for attribute in [
            "HttpOnly",
            "Secure",
            "SameSite=Lax",
            "Path=/projects/alpha/boards",
            "Max-Age=31536000",
        ] {
            assert!(cookie.contains(attribute), "{cookie}");
        }
        let parsed = remembered_board(&request_with(&cookie)).unwrap();
        assert_eq!(parsed.board, 7);
        assert_eq!(parsed.query, "tag=a%20b&search=x.y");
        assert_eq!(parsed.recent, [3, 5]);
        assert_eq!(parsed.recent_section(), [7, 3, 5]);
        assert_eq!(parsed.next_recent(3), [7, 5]);
        assert_eq!(parse_board_cookie("v2.7."), None);
        assert_eq!(parse_board_cookie("v1.70000."), None);
        assert_eq!(parse_board_cookie("v1.7.%FF").map(|c| c.board), None);
        assert_eq!(
            parse_board_cookie("v1.7..r=x").unwrap().recent,
            Vec::<u16>::new()
        );
        let long = "a".repeat(3000);
        assert_eq!(board_cookie_value(1, &long, &[2]), "v1.1..r=2");
    }

    /// RFC 6265 §5.1.4 path-match of `request` against the cookie path `cookie`.
    fn path_matches(request: &str, cookie: &str) -> bool {
        request == cookie
            || (request.starts_with(cookie)
                && (cookie.ends_with('/') || request[cookie.len()..].starts_with('/')))
    }

    /// security.md SE13, Name and scope: each project's cookie reaches only that project's
    /// board routes, so the cookies of `web` and `web2` do not cross.
    #[test]
    fn remembered_board_cookies_of_web_and_web2_do_not_cross() {
        let web = remember_board("web", 1, "", &[]);
        let web2 = remember_board("web2", 2, "", &[]);
        let (web, web2) = (web.path().unwrap(), web2.path().unwrap());
        assert_eq!(web, "/projects/web/boards");
        for request in ["/projects/web/boards", "/projects/web/boards/1"] {
            assert!(path_matches(request, web), "{request}");
            assert!(!path_matches(request, web2), "{request}");
        }
        for request in ["/projects/web2/boards", "/projects/web2/boards/2"] {
            assert!(path_matches(request, web2), "{request}");
            assert!(!path_matches(request, web), "{request}");
        }
        assert!(!path_matches("/projects/web/workitems", web));
    }

    /// security.md SE13, Value and Read: `<Q>` holding `.`, `,`, `;`, a space and non-ASCII
    /// text is written in cookie-octets only (no `.`) and read back as is from a request's
    /// single `Cookie` header; a value of 2,049 bytes is written with `<Q>` empty; malformed
    /// envelopes give no remembered board.
    #[test]
    fn remembered_board_cookie_envelope() {
        let query = "search=v1.2%3B%20a%2Cb%20%C3%A9&tag=a::b";
        let value = board_cookie_value(4, query, &[]);
        assert!(
            value
                .bytes()
                .skip("v1.4.".len())
                .all(|b| b.is_ascii_alphanumeric() || b"-_~%".contains(&b)),
            "{value}"
        );
        let mut headers = HeaderMap::new();
        headers.insert(
            header::COOKIE,
            HeaderValue::from_str(&format!(
                "__Host-planner_session=s; {BOARD_COOKIE}={value}; other=x"
            ))
            .unwrap(),
        );
        let read = remembered_board(&headers).unwrap();
        assert_eq!((read.board, read.query.as_str()), (4, query));
        assert_eq!(read.recent, Vec::<u16>::new());
        // 2,048 bytes kept, 2,049 written with `<Q>` empty.
        let fits = "a".repeat(BOARD_MAX_VALUE - "v1.1.".len());
        assert_eq!(board_cookie_value(1, &fits, &[]).len(), BOARD_MAX_VALUE);
        let over = "a".repeat(BOARD_MAX_VALUE - "v1.1.".len() + 1);
        assert_eq!(board_cookie_value(1, &over, &[]), "v1.1.");
        for bad in [
            "v2.1.",
            "v1..",
            "v1.x.",
            "v1.65536.",
            "v1.1.%G0",
            "v1.1.a=b",
            "v1.1.%FF",
        ] {
            assert_eq!(parse_board_cookie(bad), None, "{bad}");
        }
        // An `r` part that does not parse gives no recent boards, the rest kept.
        assert_eq!(
            parse_board_cookie("v1.1..r=2-x").map(|c| (c.board, c.recent)),
            Some((1, Vec::new()))
        );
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
