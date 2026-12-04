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
    /// No token configured (exit 3): the server's own code for a request without a token
    /// (web-api.md, Status mapping; user decision 2026-12-04).
    TokenMissing,
    /// No server URL configured, neither in the file nor in `PLANNER_SERVER_URL` (exit 8;
    /// user decision 2026-12-04).
    ServerUrlMissing,
}

impl ErrorCode {
    /// Every local code, for `planner schema`.
    pub const ALL: [Self; 8] = [
        Self::Usage,
        Self::Network,
        Self::ConfigUnreadable,
        Self::ConfigPermissions,
        Self::IoError,
        Self::InsecureUrl,
        Self::TokenMissing,
        Self::ServerUrlMissing,
    ];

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
            Self::ServerUrlMissing => "SERVER_URL_MISSING",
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
            Self::ServerUrlMissing => "Server URL missing",
        }
    }

    /// The exit code of a failure with this code (cli.md, Exit codes).
    #[must_use]
    pub const fn exit(self) -> Exit {
        match self {
            Self::Usage | Self::InsecureUrl => Exit::Usage,
            Self::Network => Exit::Network,
            Self::TokenMissing => Exit::Auth,
            Self::ConfigUnreadable
            | Self::ConfigPermissions
            | Self::IoError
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
pub fn print_body(body: &[u8]) -> Result<(), CliError> {
    let body = if body.is_empty() { b"{}" } else { body };
    write_line(&mut io::stdout().lock(), body)
        .map_err(|e| CliError::new(ErrorCode::IoError, format!("cannot write to stdout: {e}")))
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
        let title = reqwest::StatusCode::from_u16(status)
            .ok()
            .and_then(|s| s.canonical_reason())
            .unwrap_or("Unknown status");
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
    let problem = LocalProblem {
        title: err.code.title(),
        status: err.exit().code(),
        detail: &err.detail,
        code: err.code.as_str(),
    };
    // Serialising four string/integer members cannot fail.
    if let Ok(body) = serde_json::to_vec(&problem) {
        print_problem(&body);
    }
    err.exit()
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
        ErrorKind::DisplayHelp => match err.print() {
            Ok(()) => Exit::Success,
            Err(e) => emit_error(&CliError::new(
                ErrorCode::IoError,
                format!("cannot write to stdout: {e}"),
            )),
        },
        // A command group invoked without its verb: clap renders the whole help as the
        // "error", which is not one human sentence.
        ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand => emit_error(&CliError::new(
            ErrorCode::Usage,
            "a subcommand is required; see `planner --help` or `planner schema`",
        )),
        _ => {
            // Colour is disabled on the command, so `Display` is plain text. The first line
            // is the sentence; the rest is usage and a tip meant for humans.
            let rendered = err.render().to_string();
            let first = rendered.lines().next().unwrap_or_default();
            let detail = first.strip_prefix("error: ").unwrap_or(first).trim();
            emit_error(&CliError::new(ErrorCode::Usage, detail))
        }
    }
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

/// `input` with every `plnr_` followed by one or more base64url characters replaced by
/// [`REDACTED`], or `None` when there is none.
fn redact_token_runs(input: &[u8]) -> Option<Vec<u8>> {
    let is_b64url = |b: u8| b.is_ascii_alphanumeric() || b == b'-' || b == b'_';
    let token_len_at = |i: usize| -> Option<usize> {
        let rest = input[i..].strip_prefix(TOKEN_PREFIX)?;
        let run = rest.iter().take_while(|&&b| is_b64url(b)).count();
        (run > 0).then_some(TOKEN_PREFIX.len() + run)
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
