//! Building blocks of the CLI login (C11; cli.md, Login; security.md, CLI login).
//!
//! PKCE S256 and `state` values [RFC 7636 §4.1, §4.2], the `<code>#<state>` value of the code
//! page (FR-AUTH-056), the loopback listener that receives the hand-back on
//! `http://127.0.0.1:<port>/callback` [RFC 8252 §7.3], the stdin reader of pasted values, and
//! the browser opener. The flow that combines them is in `cmd::auth`.

use std::ffi::OsString;
use std::io::{self, BufRead, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Command, Stdio};
use std::sync::mpsc::Sender;
use std::thread;
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use rand::TryRngCore;
use rand::rngs::OsRng;
use reqwest::Url;
use sha2::{Digest, Sha256};

use crate::output::{CliError, ErrorCode};

/// The public client identifier (security.md, Authorization request).
pub const CLIENT_ID: &str = "planner";

/// The longest request head the listener reads (cli.md, Hand-back).
const MAX_HEAD: usize = 8 * 1024;

/// The read and write timeout of one listener connection (cli.md, Hand-back).
const CONNECTION_TIMEOUT: Duration = Duration::from_secs(5);

/// How long the browser opener may take before `browser_opened` is `false` (cli.md, Browser
/// opening).
const OPENER_TIMEOUT: Duration = Duration::from_secs(10);

/// 32 bytes from the operating system's CSPRNG, base64url without padding: 43 characters
/// [RFC 7636 §4.1]. Used for the `state` and the PKCE verifier.
///
/// Errors: the OS random source fails (exit 8, `IO_ERROR`).
pub fn random_value() -> Result<String, CliError> {
    let mut bytes = [0_u8; 32];
    OsRng.try_fill_bytes(&mut bytes).map_err(|e| {
        CliError::new(
            ErrorCode::IoError,
            format!("the operating system random source failed: {e}"),
        )
    })?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

/// The S256 challenge of `verifier`: BASE64URL(SHA256(ASCII(verifier))) [RFC 7636 §4.2].
#[must_use]
pub fn challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

/// Which credential a login asks for (FR-AUTH-062): the `token_kind` parameter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenKind {
    /// `planner auth login`.
    Login,
    /// `planner auth setup-token`.
    SetupToken,
}

impl TokenKind {
    /// The `token_kind` value.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Login => "login",
            Self::SetupToken => "setup-token",
        }
    }
}

/// The parameters of one authorization request (security.md, Authorization request).
#[derive(Debug, Clone, Copy)]
pub struct AuthorizeParams<'a> {
    /// The S256 challenge.
    pub challenge: &'a str,
    /// The `state`.
    pub state: &'a str,
    /// The `DEVICE-ID` sent with the login.
    pub device_id: &'a str,
    /// The requested kind.
    pub kind: TokenKind,
}

/// `authorize` (the URL of `<server_url>/oauth/authorize`) with the query of `params` and
/// `redirect_uri`.
#[must_use]
pub fn authorize_url(mut authorize: Url, redirect_uri: &str, params: &AuthorizeParams<'_>) -> Url {
    authorize.set_query(None);
    authorize.query_pairs_mut().extend_pairs([
        ("response_type", "code"),
        ("client_id", CLIENT_ID),
        ("redirect_uri", redirect_uri),
        ("code_challenge", params.challenge),
        ("code_challenge_method", "S256"),
        ("state", params.state),
        ("device_id", params.device_id),
        ("token_kind", params.kind.as_str()),
    ]);
    authorize
}

/// The loopback redirect URI of a listener on `port`: always `127.0.0.1`, never `localhost`
/// [RFC 8252 §8.3].
#[must_use]
pub fn loopback_redirect_uri(port: u16) -> String {
    format!("http://127.0.0.1:{port}/callback")
}

/// Splits a pasted or `--code` value at its only `#` into the login code and checks the
/// `state` (FR-AUTH-056). Surrounding whitespace is ignored.
///
/// Errors: not `<code>#<state>` with both parts non-empty (exit 2, `LOGIN_CODE_MALFORMED`);
/// another `state` (exit 2, `LOGIN_STATE_MISMATCH`).
pub fn parse_code_value<'a>(value: &'a str, expected_state: &str) -> Result<&'a str, CliError> {
    let value = value.trim();
    let malformed = || {
        CliError::new(
            ErrorCode::LoginCodeMalformed,
            "the login code is not of the form <code>#<state>; copy the whole value the code \
             page shows",
        )
    };
    let (code, state) = value.split_once('#').ok_or_else(malformed)?;
    if code.is_empty() || state.is_empty() || state.contains('#') {
        return Err(malformed());
    }
    if state != expected_state {
        return Err(CliError::new(
            ErrorCode::LoginStateMismatch,
            "the login code answers another login; use the code shown for the URL of this \
             login",
        ));
    }
    Ok(code)
}

/// What the listener makes of one request (cli.md, Hand-back).
#[derive(Debug, PartialEq, Eq)]
pub enum Callback {
    /// `GET /callback` with this `state` and a `code`.
    Code(String),
    /// With this `state` and `error=access_denied` (FR-AUTH-035).
    Refused,
    /// With this `state` and another `error`.
    Failed(String),
    /// Answered 400 and ignored: no or another `state`, or an unreadable request.
    BadRequest,
    /// Answered 404 and ignored: another path.
    NotFound,
}

/// Classifies the request head `head` against the login's `state`.
#[must_use]
pub fn parse_callback(head: &[u8], state: &str) -> Callback {
    let Ok(text) = std::str::from_utf8(head) else {
        return Callback::BadRequest;
    };
    let mut parts = text.lines().next().unwrap_or_default().split(' ');
    let (Some(method), Some(target), Some(version)) = (parts.next(), parts.next(), parts.next())
    else {
        return Callback::BadRequest;
    };
    if parts.next().is_some() || !version.starts_with("HTTP/1.") || !target.starts_with('/') {
        return Callback::BadRequest;
    }
    let Ok(url) = Url::parse(&format!("http://127.0.0.1{target}")) else {
        return Callback::BadRequest;
    };
    if url.path() != "/callback" {
        return Callback::NotFound;
    }
    if method != "GET" {
        return Callback::BadRequest;
    }
    let (mut got_state, mut code, mut error) = (None, None, None);
    for (name, value) in url.query_pairs() {
        let slot = match &*name {
            "state" => &mut got_state,
            "code" => &mut code,
            "error" => &mut error,
            _ => continue,
        };
        if slot.replace(value.into_owned()).is_some() {
            // A repeated parameter is ambiguous [RFC 6749 §3.1].
            return Callback::BadRequest;
        }
    }
    if got_state.as_deref() != Some(state) {
        return Callback::BadRequest;
    }
    match (code, error) {
        (_, Some(error)) if error == "access_denied" => Callback::Refused,
        (_, Some(error)) => Callback::Failed(error),
        (Some(code), None) if !code.is_empty() => Callback::Code(code),
        _ => Callback::BadRequest,
    }
}

/// The `outcome` of the WEBSITE success page (security.md, Consent, Success page).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The login completed.
    Authorized,
    /// The user refused.
    Refused,
    /// The exchange or the request failed.
    Failed,
}

impl Outcome {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Authorized => "authorized",
            Self::Refused => "refused",
            Self::Failed => "failed",
        }
    }
}

/// `result` (the URL of `<server_url>/oauth/result`) with `outcome` and `device_id`
/// (FR-AUTH-057).
#[must_use]
pub fn result_url(mut result: Url, outcome: Outcome, device_id: &str) -> Url {
    result.set_query(None);
    result
        .query_pairs_mut()
        .extend_pairs([("outcome", outcome.as_str()), ("device_id", device_id)]);
    result
}

/// An event of the wait (cli.md, Wait).
#[derive(Debug)]
pub enum Event {
    /// A line read on stdin.
    Line(String),
    /// Stdin ended or failed: the reader stopped.
    StdinClosed,
    /// A hand-back matching the login's `state`, with the connection to answer.
    Callback(Callback, TcpStream),
}

/// Starts the stdin reader: every line read is sent as [`Event::Line`]; end of input or a
/// read error sends [`Event::StdinClosed`] and stops. No prompt is written (C7).
pub fn spawn_stdin_reader(tx: Sender<Event>) {
    thread::spawn(move || {
        for line in io::stdin().lock().lines() {
            match line {
                Ok(line) => {
                    if tx.send(Event::Line(line)).is_err() {
                        return;
                    }
                }
                Err(_) => break,
            }
        }
        let _ = tx.send(Event::StdinClosed);
    });
}

/// Starts the loopback listener: connections one at a time; a request that does not match
/// `state` is answered 400 or 404 and the listener goes on; the first matching hand-back is
/// sent as [`Event::Callback`] and ends the listener (the login then ends).
pub fn spawn_listener(listener: TcpListener, state: String, tx: Sender<Event>) {
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let head = read_head(&mut stream);
            match parse_callback(&head, &state) {
                Callback::BadRequest => respond_text(&mut stream, "400 Bad Request"),
                Callback::NotFound => respond_text(&mut stream, "404 Not Found"),
                hit => {
                    let _ = tx.send(Event::Callback(hit, stream));
                    return;
                }
            }
        }
    });
}

/// Reads at most 8 KiB of request head, up to the blank line, within the 5 s timeout.
fn read_head(stream: &mut TcpStream) -> Vec<u8> {
    let _ = stream.set_read_timeout(Some(CONNECTION_TIMEOUT));
    let _ = stream.set_write_timeout(Some(CONNECTION_TIMEOUT));
    let deadline = Instant::now() + CONNECTION_TIMEOUT;
    let mut head = Vec::with_capacity(1024);
    let mut buf = [0_u8; 1024];
    while head.len() < MAX_HEAD && Instant::now() < deadline {
        match stream.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                head.extend_from_slice(&buf[..n]);
                if head.windows(4).any(|w| w == b"\r\n\r\n") {
                    break;
                }
            }
        }
    }
    head.truncate(MAX_HEAD);
    head
}

/// The headers every listener response carries (cli.md, Hand-back).
const COMMON_HEADERS: &str =
    "Connection: close\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\n";

/// Answers with `status` and a plain-text body naming it, then closes.
fn respond_text(stream: &mut TcpStream, status: &str) {
    let body = format!("{status}\n");
    let response = format!(
        "HTTP/1.1 {status}\r\n{COMMON_HEADERS}Content-Type: text/plain; charset=utf-8\r\n\
         Content-Length: {}\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}

/// Answers a hand-back with a 302 to `location` (the WEBSITE result page), then closes.
pub fn respond_redirect(mut stream: TcpStream, location: &Url) {
    let response = format!(
        "HTTP/1.1 302 Found\r\nLocation: {location}\r\n{COMMON_HEADERS}Content-Length: 0\r\n\r\n"
    );
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}

/// Whether a browser can be opened on this machine, from the environment `get` (cli.md,
/// Browser opening). Linux: `DISPLAY` or `WAYLAND_DISPLAY` set and non-empty, and neither
/// `SSH_CONNECTION` nor `SSH_TTY` set. Other platforms: never (not implemented yet on
/// macOS; Windows is future scope, FR-CLI-007).
pub fn browser_usable(get: impl Fn(&str) -> Option<OsString>) -> bool {
    cfg!(target_os = "linux") && display_usable(get)
}

/// The Linux rule of [`browser_usable`]: a display, and no SSH session.
fn display_usable(get: impl Fn(&str) -> Option<OsString>) -> bool {
    let non_empty = |name: &str| get(name).is_some_and(|v| !v.is_empty());
    let display = non_empty("DISPLAY") || non_empty("WAYLAND_DISPLAY");
    let remote = get("SSH_CONNECTION").is_some() || get("SSH_TTY").is_some();
    display && !remote
}

/// Opens `url` in the user's browser: `xdg-open <url>` with stdin, stdout and stderr on the
/// null device; `true` when it exits 0 within 10 s. A child still running after 10 s is left
/// running. `$BROWSER` is not read.
#[must_use]
pub fn open_browser(url: &Url) -> bool {
    if !cfg!(target_os = "linux") {
        return false;
    }
    let child = Command::new("xdg-open")
        .arg(url.as_str())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let Ok(mut child) = child else {
        return false;
    };
    let deadline = Instant::now() + OPENER_TIMEOUT;
    while Instant::now() < deadline {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) => thread::sleep(Duration::from_millis(50)),
            Err(_) => return false,
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::net::Shutdown;
    use std::sync::mpsc;

    use super::*;

    const STATE: &str = "c3RhdGUtb2YtdGhpcy1sb2dpbi1vbmx5LTQzLWNoYXI";

    /// RFC 7636 appendix B: verifier `dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk` gives the
    /// challenge `E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM`.
    #[test]
    fn s256_challenge_matches_rfc_7636_appendix_b() {
        assert_eq!(
            challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    /// `state` and verifier: 43 characters of `[A-Za-z0-9_-]`, all distinct.
    #[test]
    fn random_values_are_43_base64url_characters() {
        let mut seen = std::collections::HashSet::new();
        for _ in 0..1_000 {
            let value = random_value().expect("OS random source");
            assert_eq!(value.len(), 43, "{value}");
            assert!(
                value
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'),
                "{value}"
            );
            assert!(seen.insert(value));
        }
        let challenge = challenge(&random_value().expect("random"));
        assert_eq!(challenge.len(), 43);
    }

    #[test]
    fn authorize_urls_carry_every_parameter() {
        let params = AuthorizeParams {
            challenge: "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM",
            state: STATE,
            device_id: "AbCdEfGhIjKlMnOpQrStUv12",
            kind: TokenKind::SetupToken,
        };
        let base = Url::parse("https://p.example.org/oauth/authorize").expect("url");
        let url = authorize_url(base, &loopback_redirect_uri(4711), &params);
        let query: HashMap<String, String> = url.query_pairs().into_owned().collect();
        assert_eq!(url.path(), "/oauth/authorize");
        assert_eq!(query.len(), 8);
        assert_eq!(query["response_type"], "code");
        assert_eq!(query["client_id"], "planner");
        assert_eq!(query["redirect_uri"], "http://127.0.0.1:4711/callback");
        assert_eq!(
            query["code_challenge"],
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        assert_eq!(query["code_challenge_method"], "S256");
        assert_eq!(query["state"], STATE);
        assert_eq!(query["device_id"], "AbCdEfGhIjKlMnOpQrStUv12");
        assert_eq!(query["token_kind"], "setup-token");
    }

    #[test]
    fn code_values_are_split_at_the_only_hash() {
        let value = format!("plnr_ac_abc#{STATE}");
        assert_eq!(
            parse_code_value(&value, STATE).expect("valid"),
            "plnr_ac_abc"
        );
        assert_eq!(
            parse_code_value(&format!("  {value}\r\n"), STATE).expect("trimmed"),
            "plnr_ac_abc"
        );
        for bad in [
            String::new(),
            "plnr_ac_abc".to_owned(),
            format!("#{STATE}"),
            "plnr_ac_abc#".to_owned(),
            format!("plnr_ac_abc#{STATE}#x"),
            format!("a#b#{STATE}"),
        ] {
            let err = parse_code_value(&bad, STATE).expect_err(&bad);
            assert_eq!(err.code(), ErrorCode::LoginCodeMalformed, "{bad}");
            assert_eq!(err.exit().code(), 2);
        }
        let err = parse_code_value("plnr_ac_abc#another-state", STATE).expect_err("mismatch");
        assert_eq!(err.code(), ErrorCode::LoginStateMismatch);
        assert_eq!(err.exit().code(), 2);
    }

    fn head(request_line: &str) -> Vec<u8> {
        format!("{request_line}\r\nHost: 127.0.0.1:4711\r\n\r\n").into_bytes()
    }

    #[test]
    fn callback_requests_are_classified() {
        let ok = format!("GET /callback?code=plnr_ac_x&state={STATE} HTTP/1.1");
        assert_eq!(
            parse_callback(&head(&ok), STATE),
            Callback::Code("plnr_ac_x".to_owned())
        );
        let denied = format!("GET /callback?error=access_denied&state={STATE} HTTP/1.1");
        assert_eq!(parse_callback(&head(&denied), STATE), Callback::Refused);
        let invalid = format!("GET /callback?error=invalid_request&state={STATE} HTTP/1.1");
        assert_eq!(
            parse_callback(&head(&invalid), STATE),
            Callback::Failed("invalid_request".to_owned())
        );
        let encoded = format!("GET /callback?state={STATE}&code=a%2Bb%20c HTTP/1.1");
        assert_eq!(
            parse_callback(&head(&encoded), STATE),
            Callback::Code("a+b c".to_owned())
        );
        for bad in [
            "GET /callback?code=plnr_ac_x&state=other HTTP/1.1".to_owned(),
            "GET /callback?code=plnr_ac_x HTTP/1.1".to_owned(),
            format!("GET /callback?state={STATE} HTTP/1.1"),
            format!("GET /callback?code=&state={STATE} HTTP/1.1"),
            format!("GET /callback?code=a&code=b&state={STATE} HTTP/1.1"),
            format!("POST /callback?code=a&state={STATE} HTTP/1.1"),
            format!("GET /callback?code=a&state={STATE}"),
            format!("GET http://evil/callback?code=a&state={STATE} HTTP/1.1"),
            String::new(),
        ] {
            assert_eq!(
                parse_callback(&head(&bad), STATE),
                Callback::BadRequest,
                "{bad}"
            );
        }
        for other in [
            format!("GET /?code=a&state={STATE} HTTP/1.1"),
            format!("GET /callback/x?code=a&state={STATE} HTTP/1.1"),
            "GET /favicon.ico HTTP/1.1".to_owned(),
        ] {
            assert_eq!(
                parse_callback(&head(&other), STATE),
                Callback::NotFound,
                "{other}"
            );
        }
        assert_eq!(parse_callback(&[0xff, 0xfe], STATE), Callback::BadRequest);
    }

    #[test]
    fn result_url_names_outcome_and_device() {
        let base = Url::parse("https://p.example.org/oauth/result").expect("url");
        assert_eq!(
            result_url(base, Outcome::Authorized, "AbCdEfGhIjKlMnOpQrStUv12").as_str(),
            "https://p.example.org/oauth/result?outcome=authorized&device_id=AbCdEfGhIjKlMnOpQrStUv12"
        );
    }

    fn env(vars: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> {
        let vars: HashMap<String, OsString> = vars
            .iter()
            .map(|(k, v)| ((*k).to_owned(), OsString::from(v)))
            .collect();
        move |name| vars.get(name).cloned()
    }

    /// cli.md, Browser opening: the Linux rule, and no other platform opens a browser.
    #[test]
    fn browser_detection_from_the_environment() {
        assert!(display_usable(env(&[("DISPLAY", ":0")])));
        assert!(display_usable(env(&[("WAYLAND_DISPLAY", "wayland-0")])));
        assert!(display_usable(env(&[
            ("DISPLAY", ""),
            ("WAYLAND_DISPLAY", "w")
        ])));
        assert!(!display_usable(env(&[])));
        assert!(!display_usable(env(&[("DISPLAY", "")])));
        assert!(!display_usable(env(&[
            ("DISPLAY", ":0"),
            ("SSH_CONNECTION", "10.0.0.1 5 10.0.0.2 22")
        ])));
        assert!(!display_usable(env(&[("DISPLAY", ":0"), ("SSH_TTY", "")])));
        assert!(!display_usable(env(&[
            ("WAYLAND_DISPLAY", "w"),
            ("SSH_TTY", "/dev/pts/0")
        ])));
        assert_eq!(
            browser_usable(env(&[("DISPLAY", ":0")])),
            cfg!(target_os = "linux")
        );
        assert!(!browser_usable(env(&[])));
    }

    /// The listener answers 404 and 400 to requests that do not match and goes on; the
    /// matching hand-back reaches the wait with its connection, which gets the redirect.
    #[test]
    fn listener_ignores_strangers_and_hands_back_the_match() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let (tx, rx) = mpsc::channel();
        spawn_listener(listener, STATE.to_owned(), tx);
        let exchange = |request: &str| -> String {
            let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
            stream
                .write_all(format!("{request}\r\nHost: x\r\n\r\n").as_bytes())
                .expect("write");
            let mut response = String::new();
            stream.read_to_string(&mut response).expect("read");
            response
        };
        let not_found = exchange("GET /favicon.ico HTTP/1.1");
        assert!(
            not_found.starts_with("HTTP/1.1 404 Not Found\r\n"),
            "{not_found}"
        );
        assert!(not_found.contains("Cache-Control: no-store\r\n"));
        assert!(not_found.contains("Referrer-Policy: no-referrer\r\n"));
        assert!(not_found.contains("Connection: close\r\n"));
        let bad = exchange("GET /callback?code=x&state=forged HTTP/1.1");
        assert!(bad.starts_with("HTTP/1.1 400 Bad Request\r\n"), "{bad}");
        assert!(rx.try_recv().is_err(), "nothing reaches the wait");

        let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
        stream
            .write_all(
                format!("GET /callback?code=plnr_ac_ok&state={STATE} HTTP/1.1\r\n\r\n").as_bytes(),
            )
            .expect("write");
        let Event::Callback(hit, conn) =
            rx.recv_timeout(Duration::from_secs(5)).expect("hand-back")
        else {
            panic!("not a callback");
        };
        assert_eq!(hit, Callback::Code("plnr_ac_ok".to_owned()));
        let location =
            Url::parse("https://p.example.org/oauth/result?outcome=authorized").expect("url");
        respond_redirect(conn, &location);
        let mut response = String::new();
        stream.read_to_string(&mut response).expect("read");
        assert!(response.starts_with("HTTP/1.1 302 Found\r\n"), "{response}");
        assert!(
            response
                .contains("Location: https://p.example.org/oauth/result?outcome=authorized\r\n")
        );
        assert!(response.contains("Cache-Control: no-store\r\n"));
        let _ = stream.shutdown(Shutdown::Both);
    }
}
