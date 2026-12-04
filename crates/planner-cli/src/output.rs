//! JSON output: one value on stdout, one problem object on stderr (C4, C7).
//!
//! docs/technical-spec/cli.md#output: on success exactly one JSON value on stdout; on failure
//! exactly one JSON object on stderr, the server's problem details unchanged or, for a local
//! failure, an object of the same shape with a CLI `code`. Nothing else is ever written: no
//! prompt, colour, pager or progress output (C7).
//!
//! Every byte written goes through [`scrub`], so the token never appears in any output
//! (cli.md, Configuration and credentials, Secrets).

use std::borrow::Cow;
use std::io::{self, Write};
use std::sync::Mutex;

use serde::Serialize;

use crate::exit::Exit;

/// The `code` of a local (CLI-raised) problem object (cli.md, Output).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorCode {
    /// Invalid arguments (parse error).
    Usage,
    /// Connection failure or timeout.
    Network,
    /// Configuration file or directory unreadable or invalid, or no home directory.
    ConfigUnreadable,
    /// Configuration file permissions too open, or not settable.
    ConfigPermissions,
    /// Local I/O error outside the configuration file.
    IoError,
    /// Server URL neither `https` nor `http` on a loopback host.
    InsecureUrl,
    /// No usable credential (exit 3): the server's own code for a request without a token
    /// (web-api.md, Status mapping; user decision 2026-12-04).
    TokenMissing,
    /// `PLANNER_TOKEN` is not a setup token (exit 3, FR-AUTH-045).
    TokenInvalid,
    /// `PLANNER_TOKEN` set without `PLANNER_DEVICE_ID` (exit 8).
    DeviceIdMissing,
    /// `PLANNER_DEVICE_ID` does not match `[A-Za-z0-9]{24}` (exit 8, FR-AUTH-013).
    DeviceIdInvalid,
    /// No server URL configured, neither in the file nor in `PLANNER_SERVER_URL` (exit 8;
    /// user decision 2026-12-04).
    ServerUrlMissing,
    /// The user refused on the consent page (exit 3, FR-AUTH-035).
    LoginRefused,
    /// 10 minutes passed without completion (exit 3, FR-AUTH-066).
    LoginTimeout,
    /// Another `auth login` replaced the pending login (exit 3).
    LoginSuperseded,
    /// The server answered the authorization request with an `error` other than
    /// `access_denied` (exit 2).
    LoginRequestInvalid,
    /// A pasted or `--code` value that is not `<code>#<state>` (exit 2).
    LoginCodeMalformed,
    /// The `state` of the value is not the pending login's (exit 2, FR-AUTH-056).
    LoginStateMismatch,
    /// `--code` with no pending login, or one 10 minutes old or more (exit 2, FR-AUTH-055).
    LoginNotPending,
}

impl ErrorCode {
    /// Every local code, for `planner schema`.
    pub const ALL: [Self; 18] = [
        Self::Usage,
        Self::Network,
        Self::ConfigUnreadable,
        Self::ConfigPermissions,
        Self::IoError,
        Self::InsecureUrl,
        Self::TokenMissing,
        Self::TokenInvalid,
        Self::DeviceIdMissing,
        Self::DeviceIdInvalid,
        Self::ServerUrlMissing,
        Self::LoginRefused,
        Self::LoginTimeout,
        Self::LoginSuperseded,
        Self::LoginRequestInvalid,
        Self::LoginCodeMalformed,
        Self::LoginStateMismatch,
        Self::LoginNotPending,
    ];

    /// Whether the code is raised only by `auth login` and `auth setup-token`; every other
    /// local code can be raised by any command.
    #[must_use]
    pub const fn is_login_only(self) -> bool {
        matches!(
            self,
            Self::LoginRefused
                | Self::LoginTimeout
                | Self::LoginSuperseded
                | Self::LoginRequestInvalid
                | Self::LoginCodeMalformed
                | Self::LoginStateMismatch
                | Self::LoginNotPending
        )
    }

    /// The `code` member.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Usage => "USAGE",
            Self::Network => "NETWORK",
            Self::ConfigUnreadable => "CONFIG_UNREADABLE",
            Self::ConfigPermissions => "CONFIG_PERMISSIONS",
            Self::IoError => "IO_ERROR",
            Self::InsecureUrl => "INSECURE_URL",
            Self::TokenMissing => "TOKEN_MISSING",
            Self::TokenInvalid => "TOKEN_INVALID",
            Self::DeviceIdMissing => "DEVICE_ID_MISSING",
            Self::DeviceIdInvalid => "DEVICE_ID_INVALID",
            Self::ServerUrlMissing => "SERVER_URL_MISSING",
            Self::LoginRefused => "LOGIN_REFUSED",
            Self::LoginTimeout => "LOGIN_TIMEOUT",
            Self::LoginSuperseded => "LOGIN_SUPERSEDED",
            Self::LoginRequestInvalid => "LOGIN_REQUEST_INVALID",
            Self::LoginCodeMalformed => "LOGIN_CODE_MALFORMED",
            Self::LoginStateMismatch => "LOGIN_STATE_MISMATCH",
            Self::LoginNotPending => "LOGIN_NOT_PENDING",
        }
    }

    /// The `title` member: a short fixed summary of the class of failure.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Usage => "Usage error",
            Self::Network => "Network error",
            Self::ConfigUnreadable => "Configuration unreadable",
            Self::ConfigPermissions => "Configuration permissions",
            Self::IoError => "Local I/O error",
            Self::InsecureUrl => "Insecure server URL",
            Self::TokenMissing => "Authentication required",
            Self::TokenInvalid => "Invalid setup token",
            Self::DeviceIdMissing => "DEVICE-ID missing",
            Self::DeviceIdInvalid => "Invalid DEVICE-ID",
            Self::ServerUrlMissing => "Server URL missing",
            Self::LoginRefused => "Login refused",
            Self::LoginTimeout => "Login timed out",
            Self::LoginSuperseded => "Login superseded",
            Self::LoginRequestInvalid => "Login request invalid",
            Self::LoginCodeMalformed => "Login code malformed",
            Self::LoginStateMismatch => "Login state mismatch",
            Self::LoginNotPending => "No pending login",
        }
    }

    /// The exit code of a failure with this code (cli.md, Exit codes).
    #[must_use]
    pub const fn exit(self) -> Exit {
        match self {
            Self::Usage
            | Self::InsecureUrl
            | Self::LoginRequestInvalid
            | Self::LoginCodeMalformed
            | Self::LoginStateMismatch
            | Self::LoginNotPending => Exit::Usage,
            Self::Network => Exit::Network,
            Self::TokenMissing
            | Self::TokenInvalid
            | Self::LoginRefused
            | Self::LoginTimeout
            | Self::LoginSuperseded => Exit::Auth,
            Self::ConfigUnreadable
            | Self::ConfigPermissions
            | Self::IoError
            | Self::DeviceIdMissing
            | Self::DeviceIdInvalid
            | Self::ServerUrlMissing => Exit::Local,
        }
    }
}

/// A local failure: rendered by [`emit_error`] as a problem object on stderr.
#[derive(Debug)]
pub struct CliError {
    code: ErrorCode,
    detail: String,
}

impl CliError {
    /// A failure with `code` and one human sentence of `detail`.
    #[must_use]
    pub fn new(code: ErrorCode, detail: impl Into<String>) -> Self {
        Self {
            code,
            detail: detail.into(),
        }
    }

    /// The exit code of this failure.
    #[must_use]
    pub const fn exit(&self) -> Exit {
        self.code.exit()
    }

    /// The problem `code` of this failure.
    #[cfg(test)]
    pub(crate) const fn code(&self) -> ErrorCode {
        self.code
    }

    /// The `detail` sentence of this failure, before scrubbing.
    #[cfg(test)]
    pub(crate) fn detail(&self) -> &str {
        &self.detail
    }
}

/// The local problem object: the members of a server problem that apply to a local failure
/// (`{title, status, detail, code}`).
///
/// `status` carries the exit code: a local failure has no HTTP status.
#[derive(Serialize)]
struct LocalProblem<'a> {
    title: &'a str,
    status: u8,
    detail: &'a str,
    code: &'a str,
}

/// Writes `value` as one JSON value and a newline to stdout.
pub fn print_json<T: Serialize>(value: &T) -> Result<Exit, CliError> {
    let body = serde_json::to_vec(value).map_err(|e| {
        CliError::new(
            ErrorCode::IoError,
            format!("cannot serialise the output: {e}"),
        )
    })?;
    print_body(&body)?;
    Ok(Exit::Success)
}

/// Writes a response body unchanged (but scrubbed) and a newline to stdout; an empty body is
/// written as `{}` (cli.md, Output: 204 with no body).
///
/// A reader that closed the pipe (`planner … | head -1`) is not a failure: the rest of the
/// output is dropped quietly, with no problem on stderr.
pub fn print_body(body: &[u8]) -> Result<(), CliError> {
    let body = if body.is_empty() { b"{}" } else { body };
    stdout_result(write_line(&mut io::stdout().lock(), body))
}

/// Writes `value` as one JSON line to stdout **without** scrubbing: only for the result of
/// `auth setup-token`, which shows the setup token once (cli.md, Secrets; FR-AUTH-060).
pub fn print_json_unscrubbed<T: Serialize>(value: &T) -> Result<Exit, CliError> {
    let mut body = serde_json::to_vec(value).map_err(|e| {
        CliError::new(
            ErrorCode::IoError,
            format!("cannot serialise the output: {e}"),
        )
    })?;
    body.push(b'\n');
    let mut out = io::stdout().lock();
    stdout_result(out.write_all(&body).and_then(|()| out.flush()))?;
    Ok(Exit::Success)
}

/// Writes one JSON event line to stderr and flushes it: the `login_url` line of `auth login`
/// and `auth setup-token` (cli.md, Output). A failure to write is ignored, as for problems.
pub fn print_event<T: Serialize>(value: &T) {
    if let Ok(body) = serde_json::to_vec(value) {
        print_problem(&body);
    }
}

/// Maps a stdout write outcome: a closed pipe is a quiet success, any other error `IO_ERROR`.
fn stdout_result(result: io::Result<()>) -> Result<(), CliError> {
    match result {
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        Err(e) => Err(CliError::new(
            ErrorCode::IoError,
            format!("cannot write to stdout: {e}"),
        )),
        Ok(()) => Ok(()),
    }
}

/// Writes a JSON object unchanged (but scrubbed) and a newline to stderr.
///
/// A failure to write to stderr cannot be reported anywhere, so it is ignored; the exit code
/// still tells the class of failure.
pub fn print_problem(body: &[u8]) {
    let _ = write_line(&mut io::stderr().lock(), body);
}

/// Prints a server response and returns its exit code (cli.md, Output and Exit codes).
///
/// 2xx: the body unchanged on stdout (`{}` when empty). Any other status: the body unchanged
/// on stderr when it is a JSON object (the server's problem details); otherwise a problem
/// object of the same shape with the HTTP status, its reason phrase and the code `NETWORK`
/// (a body that is not a problem comes from something other than planner, typically a
/// proxy).
pub fn emit_api_response(status: u16, body: &[u8]) -> Result<Exit, CliError> {
    let exit = Exit::from_http(status);
    if exit == Exit::Success {
        print_body(body)?;
        return Ok(exit);
    }
    let is_object = serde_json::from_slice::<serde_json::Value>(body).is_ok_and(|v| v.is_object());
    if is_object {
        print_problem(body);
    } else {
        let title = reason_phrase(status);
        let detail =
            format!("the server answered {status} with a body that is not a problem object");
        let problem = ServerlessProblem {
            title,
            status,
            detail: &detail,
            code: ErrorCode::Network.as_str(),
        };
        if let Ok(body) = serde_json::to_vec(&problem) {
            print_problem(&body);
        }
    }
    Ok(exit)
}

/// The credential a request was sent with, which selects the command an authentication
/// failure names (C14, cli.md Authentication hints).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CredentialKind {
    /// The stored `login` token.
    Login,
    /// A setup token from `PLANNER_TOKEN`.
    SetupToken,
}

impl CredentialKind {
    /// The token `kind` (FR-AUTH-062).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Login => "login",
            Self::SetupToken => "setup-token",
        }
    }

    /// The command that gives a new credential of this kind.
    #[must_use]
    pub const fn command(self) -> &'static str {
        match self {
            Self::Login => "planner auth login",
            Self::SetupToken => "planner auth setup-token",
        }
    }

    /// The one-sentence `detail` of an authentication failure with this credential
    /// (FR-AUTH-063, FR-AUTH-068, FR-AUTH-069).
    #[must_use]
    pub const fn hint(self) -> &'static str {
        match self {
            Self::Login => {
                "The CLI's login token cannot be used; run `planner auth login` to log in again."
            }
            Self::SetupToken => {
                "The setup token in PLANNER_TOKEN cannot be used; run `planner auth setup-token` \
                 for a new one, then set PLANNER_TOKEN and PLANNER_DEVICE_ID to its token and \
                 device_id."
            }
        }
    }
}

/// The `detail` of `TOKEN_MISSING`: no stored login token and no `PLANNER_TOKEN` (FR-AUTH-063).
pub const NOT_LOGGED_IN: &str = "The CLI is not logged in; run `planner auth login` (or set PLANNER_TOKEN and \
     PLANNER_DEVICE_ID to a setup token).";

/// Prints a failed response of a request sent with a `kind` credential: as
/// [`emit_api_response`], except that the `detail` of a 401 problem is replaced by the hint of
/// `kind` (C14); every other member is unchanged.
pub fn emit_api_failure(status: u16, body: &[u8], kind: CredentialKind) -> Result<Exit, CliError> {
    if status == 401
        && let Ok(serde_json::Value::Object(mut problem)) = serde_json::from_slice(body)
    {
        problem.insert("detail".into(), kind.hint().into());
        if let Ok(body) = serde_json::to_vec(&problem) {
            print_problem(&body);
            return Ok(Exit::Auth);
        }
    }
    emit_api_response(status, body)
}

/// The problem written for a refusal of `POST /api/v1/oauth/token` (cli.md, Token endpoint
/// failures): `status` the HTTP status, `title` its reason phrase, `code` and `requirement`
/// from the body, `detail` the hint of `kind` for `invalid_grant`, else
/// `error_description`.
#[derive(Serialize)]
struct TokenProblem<'a> {
    title: &'a str,
    status: u16,
    detail: &'a str,
    code: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    requirement: Option<&'a str>,
}

/// Prints the problem of a token endpoint refusal and returns its exit code: 3 for
/// `invalid_grant` and `invalid_client`, 2 for `invalid_request` and
/// `unsupported_grant_type`, else the exit code of the HTTP status.
pub fn emit_token_refusal(
    status: u16,
    refusal: &crate::client::TokenError,
    kind: CredentialKind,
) -> Exit {
    let exit = token_refusal_exit(status, &refusal.error);
    let detail = if refusal.error == "invalid_grant" {
        kind.hint()
    } else {
        refusal
            .error_description
            .as_deref()
            .unwrap_or("The token endpoint refused the request.")
    };
    let problem = TokenProblem {
        title: reason_phrase(status),
        status,
        detail,
        code: refusal.code.as_deref().unwrap_or(&refusal.error),
        requirement: refusal.requirement.as_deref(),
    };
    if let Ok(body) = serde_json::to_vec(&problem) {
        print_problem(&body);
    }
    exit
}

/// The exit code of a token endpoint refusal with the RFC 6749 `error` (cli.md, Token endpoint
/// failures).
#[must_use]
pub fn token_refusal_exit(status: u16, error: &str) -> Exit {
    match error {
        "invalid_grant" | "invalid_client" => Exit::Auth,
        "invalid_request" | "unsupported_grant_type" => Exit::Usage,
        _ => Exit::from_http(status),
    }
}

/// The reason phrase of an HTTP status.
fn reason_phrase(status: u16) -> &'static str {
    reqwest::StatusCode::from_u16(status)
        .ok()
        .and_then(|s| s.canonical_reason())
        .unwrap_or("Unknown status")
}

/// A problem object for a non-2xx response whose body is not one: `status` is the HTTP
/// status.
#[derive(Serialize)]
struct ServerlessProblem<'a> {
    title: &'a str,
    status: u16,
    detail: &'a str,
    code: &'a str,
}

/// Writes `err` as a local problem object to stderr and returns its exit code.
pub fn emit_error(err: &CliError) -> Exit {
    // Serialising four string/integer members cannot fail.
    if let Some(body) = problem_json(err) {
        print_problem(&body);
    }
    err.exit()
}

/// The local problem object of `err`, unscrubbed (scrubbing happens on write).
fn problem_json(err: &CliError) -> Option<Vec<u8>> {
    let problem = LocalProblem {
        title: err.code.title(),
        status: err.exit().code(),
        detail: &err.detail,
        code: err.code.as_str(),
    };
    serde_json::to_vec(&problem).ok()
}

/// Handles a clap parse outcome that is not a parsed command line.
///
/// `--help` prints clap's text to stdout and exits 0 (cli.md, Help and schema: `--help` is
/// text). `--version` prints `{"version": "<semver>"}` on stdout and exits 0 (user decision
/// 2026-12-04). Every other parse error becomes a `USAGE` problem object on stderr, exit 2.
pub fn emit_clap_error(err: &clap::Error) -> Exit {
    use clap::error::ErrorKind;
    match err.kind() {
        ErrorKind::DisplayVersion => {
            print_json(&serde_json::json!({ "version": env!("CARGO_PKG_VERSION") }))
                .unwrap_or_else(|e| emit_error(&e))
        }
        // A closed stdout pipe (`planner --help | head -1`) exits quietly.
        ErrorKind::DisplayHelp => match stdout_result(err.print()) {
            Ok(()) => Exit::Success,
            Err(e) => emit_error(&e),
        },
        // A command group invoked without its verb: clap renders the whole help as the
        // "error", which is not one human sentence.
        ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand => emit_error(&CliError::new(
            ErrorCode::Usage,
            "a subcommand is required; see `planner --help` or `planner schema`",
        )),
        _ => emit_error(&CliError::new(
            ErrorCode::Usage,
            usage_detail(&err.render().to_string()),
        )),
    }
}

/// The `detail` of a `USAGE` problem from clap's rendered error, on one line.
///
/// Colour is disabled on the command, so the rendering is plain text; any ANSI escape is
/// removed anyway. Kept: the sentence, the items listed under it (the names of missing
/// arguments, joined with `, `) and the hints that follow (possible values, a similar
/// command), joined with `; `. Dropped: the `error: ` prefix, the `Usage:` line and the
/// `For more information` line, which only repeat what `--help` and `planner schema` give.
fn usage_detail(rendered: &str) -> String {
    let plain = strip_ansi(rendered);
    let mut paragraphs: Vec<String> = Vec::new();
    let mut current = String::new();
    // Whether the indented lines being read are items of the list the sentence announces.
    let mut listing = false;
    for line in plain.lines() {
        let item = line.trim();
        if item.starts_with("Usage:") || item.starts_with("For more information") {
            break;
        }
        if item.is_empty() {
            listing = false;
            if !current.is_empty() {
                paragraphs.push(std::mem::take(&mut current));
            }
            continue;
        }
        let item = item.strip_prefix("error: ").unwrap_or(item);
        let indented = line.starts_with(char::is_whitespace);
        if current.is_empty() {
            current.push_str(item);
            listing = paragraphs.is_empty() && item.ends_with(':');
        } else if listing && indented && current.ends_with(':') {
            current.push(' ');
            current.push_str(item);
        } else if listing && indented {
            current.push_str(", ");
            current.push_str(item);
        } else {
            listing = false;
            current.push_str("; ");
            current.push_str(item);
        }
    }
    if !current.is_empty() {
        paragraphs.push(current);
    }
    paragraphs.join("; ")
}

/// `text` without ANSI CSI escape sequences (`ESC [ … final byte`).
fn strip_ansi(text: &str) -> Cow<'_, str> {
    if !text.contains('\u{1b}') {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\u{1b}' {
            out.push(c);
            continue;
        }
        if chars.next() == Some('[') {
            // Parameters and intermediates up to the final byte `@`..=`~`.
            for c in chars.by_ref() {
                if ('@'..='~').contains(&c) {
                    break;
                }
            }
        }
    }
    Cow::Owned(out)
}

fn write_line(out: &mut impl Write, body: &[u8]) -> io::Result<()> {
    let body = scrub(body);
    out.write_all(&body)?;
    if !body.ends_with(b"\n") {
        out.write_all(b"\n")?;
    }
    out.flush()
}

/// Secrets registered at run time (the token in use), redacted from every output.
static SECRETS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The prefix of every token secret (security.md SE4: `plnr_` + base64url).
const TOKEN_PREFIX: &[u8] = b"plnr_";

/// The replacement of a redacted secret. Contains no JSON-special character, so a JSON
/// document stays valid after scrubbing.
const REDACTED: &[u8] = b"[REDACTED]";

/// The shortest registered secret: a shorter value would redact ordinary text.
const MIN_SECRET_LEN: usize = 8;

/// Registers `secret` for redaction from every later output.
pub fn register_secret(secret: &str) {
    if secret.len() < MIN_SECRET_LEN {
        return;
    }
    let mut secrets = SECRETS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if !secrets.iter().any(|s| s == secret) {
        secrets.push(secret.to_owned());
    }
}

/// Redacts every registered secret and every `plnr_…` token-shaped run from `input`.
///
/// The token-shaped rule also covers secrets never registered, for example a token echoed in
/// a clap error or in an invalid configuration file.
#[must_use]
pub fn scrub(input: &[u8]) -> Cow<'_, [u8]> {
    let mut out = Cow::Borrowed(input);
    let secrets = SECRETS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    for secret in secrets.iter() {
        if let Some(replaced) = replace_all(&out, secret.as_bytes()) {
            out = Cow::Owned(replaced);
        }
    }
    drop(secrets);
    if let Some(replaced) = redact_token_runs(&out) {
        out = Cow::Owned(replaced);
    }
    out
}

/// `haystack` with every occurrence of `needle` replaced by [`REDACTED`], or `None` when
/// there is none.
fn replace_all(haystack: &[u8], needle: &[u8]) -> Option<Vec<u8>> {
    if needle.is_empty() || !haystack.windows(needle.len()).any(|w| w == needle) {
        return None;
    }
    let mut out = Vec::with_capacity(haystack.len());
    let mut i = 0;
    while i < haystack.len() {
        if haystack[i..].starts_with(needle) {
            out.extend_from_slice(REDACTED);
            i += needle.len();
        } else {
            out.push(haystack[i]);
            i += 1;
        }
    }
    Some(out)
}

/// The shortest base64url run after `plnr_` that is redacted as token-shaped. A credential
/// carries 43 characters after its type (security.md, Credentials); a shorter run, such as the
/// bare type prefix `plnr_st_` that the CLI's own guidance names, is no secret and is kept.
const MIN_TOKEN_RUN: usize = 8;

/// `input` with every `plnr_` followed by at least [`MIN_TOKEN_RUN`] base64url characters
/// replaced by [`REDACTED`], or `None` when there is none.
fn redact_token_runs(input: &[u8]) -> Option<Vec<u8>> {
    let is_b64url = |b: u8| b.is_ascii_alphanumeric() || b == b'-' || b == b'_';
    let token_len_at = |i: usize| -> Option<usize> {
        let rest = input[i..].strip_prefix(TOKEN_PREFIX)?;
        let run = rest.iter().take_while(|&&b| is_b64url(b)).count();
        (run >= MIN_TOKEN_RUN).then_some(TOKEN_PREFIX.len() + run)
    };
    let first = (0..input.len()).find_map(|i| token_len_at(i).map(|len| (i, len)))?;
    let mut out = Vec::with_capacity(input.len());
    out.extend_from_slice(&input[..first.0]);
    out.extend_from_slice(REDACTED);
    let mut i = first.0 + first.1;
    while i < input.len() {
        if let Some(len) = token_len_at(i) {
            out.extend_from_slice(REDACTED);
            i += len;
        } else {
            out.push(input[i]);
            i += 1;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use clap::{Arg, ArgAction, ColorChoice, Command};

    use super::*;

    /// cli.md, Output: the local codes and their exit codes.
    #[test]
    fn local_codes_map_to_the_exit_codes_of_the_table() {
        let table = [
            (ErrorCode::Usage, "USAGE", 2),
            (ErrorCode::InsecureUrl, "INSECURE_URL", 2),
            (ErrorCode::TokenMissing, "TOKEN_MISSING", 3),
            (ErrorCode::Network, "NETWORK", 7),
            (ErrorCode::ConfigUnreadable, "CONFIG_UNREADABLE", 8),
            (ErrorCode::ConfigPermissions, "CONFIG_PERMISSIONS", 8),
            (ErrorCode::IoError, "IO_ERROR", 8),
            (ErrorCode::ServerUrlMissing, "SERVER_URL_MISSING", 8),
            (ErrorCode::TokenInvalid, "TOKEN_INVALID", 3),
            (ErrorCode::DeviceIdMissing, "DEVICE_ID_MISSING", 8),
            (ErrorCode::DeviceIdInvalid, "DEVICE_ID_INVALID", 8),
            (ErrorCode::LoginRefused, "LOGIN_REFUSED", 3),
            (ErrorCode::LoginTimeout, "LOGIN_TIMEOUT", 3),
            (ErrorCode::LoginSuperseded, "LOGIN_SUPERSEDED", 3),
            (ErrorCode::LoginRequestInvalid, "LOGIN_REQUEST_INVALID", 2),
            (ErrorCode::LoginCodeMalformed, "LOGIN_CODE_MALFORMED", 2),
            (ErrorCode::LoginStateMismatch, "LOGIN_STATE_MISMATCH", 2),
            (ErrorCode::LoginNotPending, "LOGIN_NOT_PENDING", 2),
        ];
        assert_eq!(table.len(), ErrorCode::ALL.len());
        for (code, name, exit) in table {
            assert!(ErrorCode::ALL.contains(&code));
            assert_eq!(code.as_str(), name);
            assert_eq!(code.exit().code(), exit, "{name}");
        }
    }

    /// A local problem is `{title, status, detail, code}` with `status` = the exit code.
    #[test]
    fn local_problem_shape() {
        for code in ErrorCode::ALL {
            let err = CliError::new(code, "something failed");
            let body = problem_json(&err).expect("serialisable");
            let value: serde_json::Value = serde_json::from_slice(&body).expect("JSON");
            let object = value.as_object().expect("an object");
            let mut keys: Vec<&str> = object.keys().map(String::as_str).collect();
            keys.sort_unstable();
            assert_eq!(keys, ["code", "detail", "status", "title"]);
            assert_eq!(value["status"], u64::from(code.exit().code()));
            assert_eq!(value["code"], code.as_str());
            assert_eq!(value["title"], code.title());
            assert_eq!(value["detail"], "something failed");
        }
    }

    /// A registered secret is redacted from every local problem, whatever its code, and the
    /// output stays one JSON object.
    #[test]
    fn registered_secret_is_absent_from_every_error_rendering() {
        let secret = "unit-scrub-secret-0c8f2a";
        register_secret(secret);
        for code in ErrorCode::ALL {
            let err = CliError::new(code, format!("failed near {secret} and again {secret}."));
            let body = problem_json(&err).expect("serialisable");
            let scrubbed = scrub(&body);
            let text = std::str::from_utf8(&scrubbed).expect("UTF-8");
            assert!(!text.contains(secret), "{text}");
            assert!(text.contains("[REDACTED]"), "{text}");
            let value: serde_json::Value = serde_json::from_str(text).expect("still JSON");
            assert!(value.is_object());
        }
    }

    /// A token-shaped run is redacted even when it was never registered (a token echoed in a
    /// clap error or in an invalid configuration file).
    #[test]
    fn unregistered_token_shaped_runs_are_redacted() {
        let token = "plnr_Zm9vYmFyYmF6cXV4LXRva2VuX3VucmVnaXN0ZXJlZA";
        let input = format!("{{\"detail\":\"unexpected argument '{token}' and {token}x\"}}");
        let scrubbed = scrub(input.as_bytes());
        let text = std::str::from_utf8(&scrubbed).expect("UTF-8");
        assert!(!text.contains("plnr_Z"), "{text}");
        assert_eq!(
            text,
            "{\"detail\":\"unexpected argument '[REDACTED]' and [REDACTED]\"}"
        );
        serde_json::from_str::<serde_json::Value>(text).expect("still JSON");
    }

    /// cli.md, Token endpoint failures: exit 3 for `invalid_grant` and `invalid_client`, 2 for
    /// `invalid_request` and `unsupported_grant_type`.
    #[test]
    fn token_refusal_exit_codes() {
        assert_eq!(token_refusal_exit(400, "invalid_grant"), Exit::Auth);
        assert_eq!(token_refusal_exit(401, "invalid_client"), Exit::Auth);
        assert_eq!(token_refusal_exit(400, "invalid_request"), Exit::Usage);
        assert_eq!(
            token_refusal_exit(400, "unsupported_grant_type"),
            Exit::Usage
        );
        assert_eq!(token_refusal_exit(400, "something_else"), Exit::Usage);
    }

    /// Hints name the command of the credential sent (C14).
    #[test]
    fn hints_name_the_command_of_the_credential() {
        assert!(
            CredentialKind::Login
                .hint()
                .contains("`planner auth login`")
        );
        assert!(
            CredentialKind::SetupToken
                .hint()
                .contains("`planner auth setup-token`")
        );
        assert!(NOT_LOGGED_IN.contains("`planner auth login`"));
    }

    #[test]
    fn broken_pipe_on_stdout_is_quiet() {
        let broken = io::Error::from(io::ErrorKind::BrokenPipe);
        assert!(stdout_result(Err(broken)).is_ok());
        let other = io::Error::from(io::ErrorKind::PermissionDenied);
        let err = stdout_result(Err(other)).expect_err("other errors fail");
        assert_eq!(err.code(), ErrorCode::IoError);
    }

    #[test]
    fn scrub_leaves_clean_text_borrowed() {
        let input = b"{\"detail\":\"plnr_ alone is not a token\"}";
        assert!(matches!(scrub(input), Cow::Borrowed(_)));
    }

    /// The bare type prefix in the CLI's own guidance is kept; a token-shaped run is not
    /// (rmp #204: the `TOKEN_INVALID` detail read "not a setup token ([REDACTED]...)").
    #[test]
    fn a_type_prefix_alone_is_kept_and_a_token_run_redacted() {
        let input = b"{\"detail\":\"not a setup token (plnr_st_...)\"}";
        assert!(matches!(scrub(input), Cow::Borrowed(_)));
        let scrubbed = scrub(b"x plnr_st_abcdefgh y plnr_abcdefgh z");
        assert_eq!(&*scrubbed, b"x [REDACTED] y [REDACTED] z");
        assert_eq!(&*scrub(b"plnr_st_abcd"), b"plnr_st_abcd");
    }

    #[test]
    fn short_secrets_are_not_registered() {
        register_secret("short");
        let scrubbed = scrub(b"a short word");
        assert_eq!(&*scrubbed, b"a short word");
    }

    /// The token in a clap error (for example passed by mistake as an argument) is redacted
    /// from the `USAGE` problem.
    #[test]
    fn token_in_a_clap_error_is_redacted() {
        let token = "plnr_dG9rZW4tcGFzc2VkLWFzLWFuLWFyZ3VtZW50";
        let err = command()
            .try_get_matches_from(["planner", "create", token])
            .expect_err("unexpected argument");
        let problem = CliError::new(ErrorCode::Usage, usage_detail(&err.render().to_string()));
        let body = problem_json(&problem).expect("serialisable");
        let scrubbed = scrub(&body);
        let text = std::str::from_utf8(&scrubbed).expect("UTF-8");
        assert!(!text.contains(token), "{text}");
        assert!(text.contains("[REDACTED]"), "{text}");
    }

    fn command() -> Command {
        Command::new("planner")
            .color(ColorChoice::Never)
            .subcommand_required(true)
            .subcommand(
                Command::new("create")
                    .arg(
                        Arg::new("kind")
                            .long("kind")
                            .required(true)
                            .value_parser(["epic", "task"]),
                    )
                    .arg(Arg::new("title").long("title").required(true))
                    .arg(
                        Arg::new("verbose")
                            .long("verbose")
                            .action(ArgAction::SetTrue),
                    ),
            )
            .subcommand(Command::new("list"))
    }

    fn detail(args: &[&str]) -> String {
        let err = command()
            .try_get_matches_from(args)
            .expect_err("the command line is invalid");
        usage_detail(&err.render().to_string())
    }

    #[test]
    fn missing_arguments_are_named() {
        let detail = detail(&["planner", "create"]);
        assert_eq!(
            detail,
            "the following required arguments were not provided: --kind <kind>, --title <title>"
        );
    }

    #[test]
    fn possible_values_are_kept_and_usage_dropped() {
        let detail = detail(&["planner", "create", "--kind", "x", "--title", "t"]);
        assert!(
            detail.starts_with("invalid value 'x' for '--kind <kind>'"),
            "{detail}"
        );
        assert!(
            detail.contains("'--kind <kind>'; [possible values: epic, task]"),
            "{detail}"
        );
        assert!(!detail.contains("Usage:"), "{detail}");
        assert!(!detail.contains("--help"), "{detail}");
        assert!(!detail.contains('\n'), "{detail}");
    }

    #[test]
    fn similar_subcommand_tip_is_kept() {
        let detail = detail(&["planner", "lst"]);
        assert!(
            detail.starts_with("unrecognized subcommand 'lst'"),
            "{detail}"
        );
        assert!(detail.contains("'list'"), "{detail}");
    }

    #[test]
    fn ansi_escapes_are_removed() {
        let rendered = "\u{1b}[1m\u{1b}[31merror:\u{1b}[0m the following required arguments \
                        were not provided:\n  \u{1b}[32m--kind <KIND>\u{1b}[0m\n\n\u{1b}[1mUsage:\u{1b}[0m x\n";
        assert_eq!(
            usage_detail(rendered),
            "the following required arguments were not provided: --kind <KIND>"
        );
    }
}
