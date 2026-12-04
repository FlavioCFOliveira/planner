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
