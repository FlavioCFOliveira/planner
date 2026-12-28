//! JSON output: one value on stdout, one problem object on stderr (C4, C7).
//!
//! docs/technical-spec/cli.md#output: on success exactly one JSON value on stdout; on failure
//! exactly one JSON object on stderr, the failure object (cli.md, Failure object; C16): the
//! server's problem details with `status` and `exit` set, or, for a local failure, `{title,
//! detail, code, exit}` with a CLI `code` and no `status`. Nothing else is ever written: no
//! prompt, colour, pager or progress output (C7).
//!
//! Every byte written goes through [`scrub`], so the token never appears in any output
//! (cli.md, Configuration and credentials, Secrets).

use std::borrow::Cow;
use std::io::{self, Write};
use std::sync::Mutex;

use serde::Serialize;

use crate::cmd::args::tag_not_found_detail;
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
    /// A tag written form that matches no tag of the project (exit 5, FR-CLI-015; cli.md, Tag
    /// arguments). Also a server code; the local one carries no `status` (C16).
    NotFound,
    /// A bulk operation refused at least one Work Item (exit 9, FR-CLI-025).
    WorkItemsRefused,
}

impl ErrorCode {
    /// Every local code, for `planner schema`.
    pub const ALL: [Self; 20] = [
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
        Self::NotFound,
        Self::WorkItemsRefused,
    ];

    /// Whether the code is raised only by `auth login` and `auth setup-token`.
    #[cfg(test)]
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
            Self::NotFound => "NOT_FOUND",
            Self::WorkItemsRefused => "WORK_ITEMS_REFUSED",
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
            // The codes the server also returns take the server's title, the reason phrase of
            // their HTTP status (web-api.md, Errors).
            Self::TokenMissing | Self::TokenInvalid => "Unauthorized",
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
            Self::NotFound => "Not Found",
            Self::WorkItemsRefused => "Work Items refused",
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
            Self::NotFound => Exit::NotFound,
            Self::WorkItemsRefused => Exit::WorkItemsRefused,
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

    /// The same failure of the request of a bulk operation: one without an answer says that its
    /// effect is not known (FR-CLI-025).
    #[must_use]
    pub fn of_bulk(mut self) -> Self {
        if self.code == ErrorCode::Network {
            self.detail = with_unknown_effect(&self.detail);
        }
        self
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

/// The local problem object of a failure no WEB API response caused: `{title, detail, code,
/// exit}`, in this order, with no `status` (cli.md, Failure object; C16, FR-CLI-013).
#[derive(Serialize)]
struct LocalProblem<'a> {
    title: &'a str,
    detail: &'a str,
    code: &'a str,
    exit: u8,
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

/// `detail`, of a bulk operation that got no answer from the server (FR-CLI-025).
fn with_unknown_effect(detail: &str) -> String {
    format!(
        "{}; it is not known whether the changes were applied: read the Work Items before you \
         run it again.",
        detail.trim_end().trim_end_matches('.')
    )
}

/// Prints the result of a bulk operation that was not refused as a whole and returns its exit code
/// (FR-CLI-025): with every Work Item accepted, the body unchanged on stdout; otherwise, on stderr,
/// the failure object `WORK_ITEMS_REFUSED` with every member of the body.
///
/// Errors: a local output failure, or a body that is no result.
pub fn emit_bulk_result(body: &[u8]) -> Result<Exit, CliError> {
    match bulk_failure_body(body)? {
        None => {
            print_body(body)?;
            Ok(Exit::Success)
        }
        Some(failure) => {
            print_problem(&failure);
            Ok(Exit::WorkItemsRefused)
        }
    }
}

/// The failure object of the result `body` of a bulk operation, unwritten; `None` when every Work
/// Item was accepted.
fn bulk_failure_body(body: &[u8]) -> Result<Option<Vec<u8>>, CliError> {
    let result = match serde_json::from_slice::<OrderedJson>(body) {
        Ok(OrderedJson::Object(members)) => members,
        _ => Vec::new(),
    };
    let outcome = result.iter().find_map(|(name, value)| match value {
        OrderedJson::String(outcome) if name == "outcome" => Some(outcome.as_str()),
        _ => None,
    });
    let detail = match outcome {
        Some("all") => return Ok(None),
        Some("some") => {
            "Some Work Items were accepted, those in changed and unchanged, and stay so; those in \
             refused were not changed."
        }
        Some("none") => "Every Work Item was refused; nothing changed.",
        _ => {
            return Err(CliError::new(
                ErrorCode::Network,
                "the server answered a bulk operation with a body that is not its result",
            )
            .of_bulk());
        }
    };
    let code = ErrorCode::WorkItemsRefused;
    let text = |text: &str| OrderedJson::String(text.to_owned());
    let mut members = vec![
        ("title".to_owned(), text(code.title())),
        ("detail".to_owned(), text(detail)),
        ("code".to_owned(), text(code.as_str())),
    ];
    members.extend(result);
    members.push((
        "exit".to_owned(),
        OrderedJson::from(u64::from(code.exit().code())),
    ));
    serde_json::to_vec(&OrderedJson::Object(members))
        .map(Some)
        .map_err(|e| {
            CliError::new(
                ErrorCode::IoError,
                format!("cannot serialise the output: {e}"),
            )
        })
}

/// Prints a server response and returns its exit code (cli.md, Output and Exit codes).
///
/// 2xx: the body unchanged on stdout (`{}` when empty). Any other status: the
/// [failure object](emit_failure_response) on stderr.
pub fn emit_api_response(status: u16, body: &[u8]) -> Result<Exit, CliError> {
    let exit = Exit::from_http(status);
    if exit == Exit::Success {
        print_body(body)?;
        return Ok(exit);
    }
    Ok(emit_failure_response(status, body, None, false))
}

/// A `detail` the CLI writes on a failure response that matches, naming the command that
/// recovers, which the server never names (cli.md, User arguments: the 404 of FR-CLI-019, whose
/// `detail` names `planner member search`; the 409 `ACC_ALREADY_MEMBER` of FR-ACC-025 of
/// `member add`, whose `detail` gains the `planner member set-role` to run; the refusals of
/// `--base` of `board update`, which gain the command that reads the board, FR-KBN-083).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetailRewrite {
    /// The HTTP status the response must have.
    pub status: u16,
    /// The `requirement` that the problem, or one of its `errors`, must carry.
    pub requirement: &'static str,
    /// How the CLI's text combines with the server's `detail`.
    pub detail: DetailText,
}

/// The text of a [`DetailRewrite`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DetailText {
    /// Written in place of the server's `detail`.
    Replace(String),
    /// Written in place of the server's `detail`, naming the tags of its `missing_tags` (FR-CLI-015).
    Tags {
        /// The project of the command.
        project: String,
    },
    /// Appended to the server's `detail`, whose final full stop is dropped (the text starts
    /// with `; `); written alone when the problem has no `detail`.
    Append(String),
}

impl DetailRewrite {
    /// The `detail` this rewrite gives the problem `body` of a `status` response, if it matches.
    fn apply(&self, status: u16, body: &[u8]) -> Option<String> {
        let problem = serde_json::from_slice::<serde_json::Value>(body).ok()?;
        let cited = |entry: &serde_json::Value| entry["requirement"] == self.requirement;
        let in_errors = || {
            problem["errors"]
                .as_array()
                .is_some_and(|errors| errors.iter().any(cited))
        };
        if self.status != status || !(cited(&problem) || in_errors()) {
            return None;
        }
        Some(match &self.detail {
            DetailText::Replace(text) => text.clone(),
            DetailText::Tags { project } => {
                let missing = problem.get("missing_tags")?.as_array()?;
                let missing: Vec<&str> = missing.iter().filter_map(|tag| tag.as_str()).collect();
                tag_not_found_detail(project, &missing)
            }
            DetailText::Append(text) => {
                let server = problem
                    .get("detail")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default();
                let server = server.trim_end().trim_end_matches('.');
                if server.is_empty() {
                    text.trim_start_matches("; ").to_owned()
                } else {
                    format!("{server}{text}")
                }
            }
        })
    }
}

/// Prints the failure object of a non-2xx response and returns its exit code (cli.md, Failure
/// object; C16, FR-CLI-013).
///
/// A body that is a JSON object keeps its members in their order; `detail` is replaced by
/// `detail` when given; `status` is set to the HTTP status; `exit` is appended. Any other
/// body is replaced by a synthesized problem `{title, status, detail, code: NETWORK, exit}`
/// (cli.md, Non-problem failure responses: it comes from something other than planner,
/// typically a proxy). `bulk`: of the request of a bulk operation; a server that did not answer it,
/// or not in time, leaves its effect unknown, and `detail` says so (FR-CLI-025).
fn emit_failure_response(status: u16, body: &[u8], detail: Option<&str>, bulk: bool) -> Exit {
    let (exit, rendered) = failure_body(status, body, detail, bulk);
    if let Some(body) = rendered {
        print_problem(&body);
    }
    exit
}

/// The exit code and the failure object of [`emit_failure_response`], unwritten.
fn failure_body(
    status: u16,
    body: &[u8],
    detail: Option<&str>,
    bulk: bool,
) -> (Exit, Option<Vec<u8>>) {
    let exit = Exit::from_http(status);
    let rendered = if let Ok(OrderedJson::Object(mut members)) =
        serde_json::from_slice::<OrderedJson>(body)
    {
        if let Some(detail) = detail {
            set_member(
                &mut members,
                "detail",
                OrderedJson::String(detail.to_owned()),
            );
        }
        if bulk && string_member(&members, "code") == Some("PROCESSING_TIMEOUT") {
            let detail = with_unknown_effect(string_member(&members, "detail").unwrap_or_default());
            set_member(&mut members, "detail", OrderedJson::String(detail));
        }
        set_member(&mut members, "status", OrderedJson::from(u64::from(status)));
        members.retain(|(name, _)| name != "exit");
        members.push(("exit".to_owned(), OrderedJson::from(u64::from(exit.code()))));
        serde_json::to_vec(&OrderedJson::Object(members)).ok()
    } else {
        let mut detail =
            format!("the server answered {status} with a body that is not a problem object");
        if bulk && exit == Exit::Network {
            detail = with_unknown_effect(&detail);
        }
        serde_json::to_vec(&ServerlessProblem {
            title: reason_phrase(status),
            status,
            detail: &detail,
            code: ErrorCode::Network.as_str(),
            exit: exit.code(),
        })
        .ok()
    };
    (exit, rendered)
}

/// The text of the member `name` of an object.
fn string_member<'a>(members: &'a [(String, OrderedJson)], name: &str) -> Option<&'a str> {
    members.iter().find_map(|(n, value)| match value {
        OrderedJson::String(text) if n == name => Some(text.as_str()),
        _ => None,
    })
}

/// Sets the member `name` of an object: in its place when present, else appended.
fn set_member(members: &mut Vec<(String, OrderedJson)>, name: &str, value: OrderedJson) {
    match members.iter_mut().find(|(n, _)| n == name) {
        Some((_, slot)) => *slot = value,
        None => members.push((name.to_owned(), value)),
    }
}

/// A JSON value whose objects keep their members in document order (`serde_json::Value` sorts
/// them without its `preserve_order` feature), so that a server problem is passed with its
/// members in their order (cli.md, Failure object).
#[derive(Debug, Clone, PartialEq)]
enum OrderedJson {
    Null,
    Bool(bool),
    Number(serde_json::Number),
    String(String),
    Array(Vec<OrderedJson>),
    Object(Vec<(String, OrderedJson)>),
}

impl From<u64> for OrderedJson {
    fn from(n: u64) -> Self {
        Self::Number(n.into())
    }
}

impl Serialize for OrderedJson {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::{SerializeMap, SerializeSeq};
        match self {
            Self::Null => serializer.serialize_unit(),
            Self::Bool(b) => serializer.serialize_bool(*b),
            Self::Number(n) => n.serialize(serializer),
            Self::String(text) => serializer.serialize_str(text),
            Self::Array(items) => {
                let mut seq = serializer.serialize_seq(Some(items.len()))?;
                for item in items {
                    seq.serialize_element(item)?;
                }
                seq.end()
            }
            Self::Object(members) => {
                let mut map = serializer.serialize_map(Some(members.len()))?;
                for (name, value) in members {
                    map.serialize_entry(name, value)?;
                }
                map.end()
            }
        }
    }
}

impl<'de> serde::Deserialize<'de> for OrderedJson {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(OrderedVisitor)
    }
}

/// The visitor of [`OrderedJson`].
struct OrderedVisitor;

impl<'de> serde::de::Visitor<'de> for OrderedVisitor {
    type Value = OrderedJson;

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a JSON value")
    }

    fn visit_unit<E>(self) -> Result<OrderedJson, E> {
        Ok(OrderedJson::Null)
    }

    fn visit_none<E>(self) -> Result<OrderedJson, E> {
        Ok(OrderedJson::Null)
    }

    fn visit_bool<E>(self, v: bool) -> Result<OrderedJson, E> {
        Ok(OrderedJson::Bool(v))
    }

    fn visit_i64<E>(self, v: i64) -> Result<OrderedJson, E> {
        Ok(OrderedJson::Number(v.into()))
    }

    fn visit_u64<E>(self, v: u64) -> Result<OrderedJson, E> {
        Ok(OrderedJson::Number(v.into()))
    }

    fn visit_f64<E: serde::de::Error>(self, v: f64) -> Result<OrderedJson, E> {
        serde_json::Number::from_f64(v)
            .map(OrderedJson::Number)
            .ok_or_else(|| E::custom("a non-finite number"))
    }

    fn visit_str<E>(self, v: &str) -> Result<OrderedJson, E> {
        Ok(OrderedJson::String(v.to_owned()))
    }

    fn visit_string<E>(self, v: String) -> Result<OrderedJson, E> {
        Ok(OrderedJson::String(v))
    }

    fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<OrderedJson, A::Error> {
        let mut items = Vec::new();
        while let Some(item) = seq.next_element()? {
            items.push(item);
        }
        Ok(OrderedJson::Array(items))
    }

    fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<OrderedJson, A::Error> {
        let mut members = Vec::new();
        while let Some((name, value)) = map.next_entry::<String, OrderedJson>()? {
            members.push((name, value));
        }
        Ok(OrderedJson::Object(members))
    }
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
                "The CLI's login token cannot be used; run planner auth login to log in again."
            }
            Self::SetupToken => {
                "The setup token in PLANNER_TOKEN cannot be used; run planner auth setup-token \
                 for a new one, then set PLANNER_TOKEN and PLANNER_DEVICE_ID to its token and \
                 device_id."
            }
        }
    }
}

/// How to correct the `DEVICE-ID` of a setup token, as a literal for `concat!`: the remedy of
/// FR-AUTH-064, the `fix` of `auth status` word for word (cli.md, `auth status`), the commands
/// written plain as in every failure detail.
macro_rules! device_id_fix_hint {
    () => {
        "Set PLANNER_DEVICE_ID to the device_id that planner auth setup-token printed with this \
         token, or run planner auth setup-token for a new token."
    };
}

/// The remedy that ends the `detail` of a missing or malformed `PLANNER_DEVICE_ID`
/// (`DEVICE_ID_MISSING`, `DEVICE_ID_INVALID`) and is the `fix` of `auth status`: the agent can correct the environment variable itself, without the browser flow of `auth
/// setup-token`.
pub const DEVICE_ID_FIX_HINT: &str = device_id_fix_hint!();

/// The `detail` of a setup token refused with 401 `DEVICE_MISMATCH` (FR-AUTH-011): the
/// `DEVICE-ID` in `PLANNER_DEVICE_ID` is not the token's.
pub const SETUP_DEVICE_MISMATCH: &str = concat!(
    "The setup token in PLANNER_TOKEN is bound to another DEVICE-ID than the one in \
     PLANNER_DEVICE_ID. ",
    device_id_fix_hint!()
);

/// The `detail` of `TOKEN_MISSING`: no stored login token and no `PLANNER_TOKEN` (FR-AUTH-063).
pub const NOT_LOGGED_IN: &str = "The CLI is not logged in; run planner auth login (or set PLANNER_TOKEN and \
     PLANNER_DEVICE_ID to a setup token).";

/// Prints a failed response of a request sent with a `kind` credential: as
/// [`emit_api_response`], except that the `detail` of a 401 problem is replaced by the hint of
/// `kind` (C14), a setup token's `DEVICE_MISMATCH` by [`SETUP_DEVICE_MISMATCH`], and that of a
/// problem matching one of `rewrites` as the first such rewrite states (cli.md, User
/// arguments); every other member is unchanged. `bulk` as in [`emit_failure_response`].
pub fn emit_api_failure(
    status: u16,
    body: &[u8],
    kind: CredentialKind,
    rewrites: &[DetailRewrite],
    bulk: bool,
) -> Result<Exit, CliError> {
    if Exit::from_http(status) == Exit::Success {
        return emit_api_response(status, body);
    }
    let detail = if status == 401 {
        Some(auth_hint(body, kind).to_owned())
    } else {
        rewrites.iter().find_map(|r| r.apply(status, body))
    };
    Ok(emit_failure_response(status, body, detail.as_deref(), bulk))
}

/// The `detail` of a 401 problem `body` of a request sent with a `kind` credential: the hint
/// of `kind`, except for a setup token refused with `DEVICE_MISMATCH`, whose remedy is first to
/// correct `PLANNER_DEVICE_ID` (FR-AUTH-064 remedy).
fn auth_hint(body: &[u8], kind: CredentialKind) -> &'static str {
    let code = serde_json::from_slice::<serde_json::Value>(body)
        .ok()
        .and_then(|v| v.get("code")?.as_str().map(str::to_owned));
    if kind == CredentialKind::SetupToken && code.as_deref() == Some("DEVICE_MISMATCH") {
        SETUP_DEVICE_MISMATCH
    } else {
        kind.hint()
    }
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
    exit: u8,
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
        exit: exit.code(),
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
/// status, `exit` the exit code (cli.md, Non-problem failure responses).
#[derive(Serialize)]
struct ServerlessProblem<'a> {
    title: &'a str,
    status: u16,
    detail: &'a str,
    code: &'a str,
    exit: u8,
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
        detail: &err.detail,
        code: err.code.as_str(),
        exit: err.exit().code(),
    };
    serde_json::to_vec(&problem).ok()
}

/// Handles a clap parse outcome that is not a parsed command line; `args` are the arguments
/// after the program name and `root` the command they were parsed with.
///
/// `--help` prints clap's text to stdout and exits 0 (cli.md, Help and schema: `--help` is
/// text). `--version` prints `{"version": "<semver>"}` on stdout and exits 0 (user decision
/// 2026-12-04). Every other parse error becomes a `USAGE` problem object on stderr, exit 2,
/// whose `detail` names the most specific help and, for a command group or subcommand that
/// does not exist, the valid names (cli.md, Usage failures; NFR-USE-003).
pub fn emit_clap_error(err: &clap::Error, args: &[String], root: &clap::Command) -> Exit {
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
            usage_failure_detail("a subcommand is required", root, args),
        )),
        _ => emit_error(&CliError::new(
            ErrorCode::Usage,
            usage_failure_detail(&usage_sentence(err, args, root), root, args),
        )),
    }
}

/// The first part of a usage failure's `detail` (cli.md, Usage failures, items 1 and 3): for a
/// positional argument given as an option, the correct form to run; otherwise clap's sentence.
fn usage_sentence(err: &clap::Error, args: &[String], root: &clap::Command) -> String {
    if let Some(sentence) = positional_given_as_option(err, args, root) {
        return sentence;
    }
    if let Some(sentence) = work_items_not_repeated(err, args, root) {
        return sentence;
    }
    usage_detail(&err.render().to_string())
}

/// The sentence of a repeatable `--wi` given several Work Item ids in one occurrence: `repeat
/// --wi for each Work Item: --wi 39 --wi 31`. `values` are the ids as given.
fn repeat_wi_sentence<S: AsRef<str>>(values: &[S]) -> String {
    let repeated: Vec<String> = values
        .iter()
        .map(|value| format!("--wi {}", value.as_ref()))
        .collect();
    format!("repeat --wi for each Work Item: {}", repeated.join(" "))
}

/// `--wi 39 31` on a command whose `--wi` is repeatable (NFR-USE-003): clap takes one value per
/// `--wi` and refuses `31` as an unexpected argument; the failure names the form to write
/// instead ([`repeat_wi_sentence`]). The values are the one of the `--wi` and the bare
/// arguments after it, up to the next option, which hold the refused one.
fn work_items_not_repeated(
    err: &clap::Error,
    args: &[String],
    root: &clap::Command,
) -> Option<String> {
    use clap::error::{ContextKind, ErrorKind};
    if err.kind() != ErrorKind::UnknownArgument {
        return None;
    }
    let refused = context_string(err, ContextKind::InvalidArg)?;
    let (command, path_len) = named_command(root, args)?;
    let repeatable = command.get_arguments().any(|arg| {
        arg.get_long() == Some("wi") && matches!(arg.get_action(), clap::ArgAction::Append)
    });
    if !repeatable {
        return None;
    }
    (path_len..args.len()).find_map(|at| {
        // The value of this `--wi` and the index of the first argument after it.
        let (value, next) = match args[at].strip_prefix("--wi=") {
            Some(value) => (value, at + 1),
            None if args[at] == "--wi" => (args.get(at + 1)?.as_str(), at + 2),
            None => return None,
        };
        let mut values = vec![value];
        values.extend(
            args.get(next..)
                .unwrap_or_default()
                .iter()
                .take_while(|a| !a.starts_with('-'))
                .map(String::as_str),
        );
        (values.len() > 1 && values[1..].contains(&refused.as_str()))
            .then(|| repeat_wi_sentence(&values))
    })
}

/// The command the leading non-option arguments of `args` name, and how many arguments name
/// it: `planner <group> <subcommand>`, or a group without subcommands (`schema`).
fn named_command<'a>(
    root: &'a clap::Command,
    args: &[String],
) -> Option<(&'a clap::Command, usize)> {
    let mut leading = args.iter().take_while(|a| !a.starts_with('-'));
    let name = leading.next()?;
    let group = visible_subcommands(root).find(|g| g.get_name() == name)?;
    if !group.has_subcommands() {
        return Some((group, 1));
    }
    let sub = leading.next()?;
    visible_subcommands(group)
        .find(|c| c.get_name() == sub)
        .map(|c| (c, 2))
}

/// The string of a context of a clap error.
fn context_string(err: &clap::Error, kind: clap::error::ContextKind) -> Option<String> {
    match err.get(kind)? {
        clap::error::ContextValue::String(text) => Some(text.clone()),
        _ => None,
    }
}

/// cli.md, Usage failures, item 3 (NFR-USE-003): an unknown option whose name, without its
/// leading `--` and any `=value`, names a positional argument of the command named
/// ([`positional_aliases`]): `<NAME> is a positional argument, not an option; run: <correct
/// form>`, clap's tip to pass the option after `--` dropped. The correct form is the command,
/// the misplaced value (the token after the option, or the text after `=`; `<NAME>` when there
/// is none) in the place of the positional argument, then the other arguments as given.
fn positional_given_as_option(
    err: &clap::Error,
    args: &[String],
    root: &clap::Command,
) -> Option<String> {
    use clap::error::{ContextKind, ErrorKind};
    if err.kind() != ErrorKind::UnknownArgument {
        return None;
    }
    let given = context_string(err, ContextKind::InvalidArg)?;
    let name = given.strip_prefix("--")?.split('=').next()?;
    let (command, path_len) = named_command(root, args)?;
    let group = (path_len == 2).then(|| args[0].as_str());
    let positional = command
        .get_arguments()
        .filter(|arg| arg.is_positional())
        .enumerate()
        .find(|(index, arg)| {
            positional_aliases(arg, (*index == 0).then_some(group).flatten())
                .iter()
                .any(|alias| alias == name)
        })
        .map(|(_, arg)| arg)?;
    let label = format!(
        "<{}>",
        positional
            .get_value_names()
            .and_then(<[_]>::first)
            .map_or_else(
                || positional.get_id().as_str().to_uppercase(),
                |v| v.as_str().to_owned()
            )
    );
    let option = format!("--{name}");
    let at = args
        .iter()
        .position(|a| *a == option || a.starts_with(&format!("{option}=")))?;
    let inline = args[at].split_once('=').map(|(_, value)| value);
    let (value, used) = match inline {
        Some(value) => (value.to_owned(), 1),
        None => match args.get(at + 1) {
            Some(next) if !next.starts_with("--") => (next.clone(), 2),
            _ => (label.clone(), 1),
        },
    };
    let mut form: Vec<String> = vec!["planner".to_owned()];
    form.extend(args[..path_len].iter().cloned());
    form.push(value);
    form.extend(
        args.iter()
            .enumerate()
            .skip(path_len)
            .filter(|(i, _)| *i < at || *i >= at + used)
            .map(|(_, a)| a.clone()),
    );
    Some(format!(
        "{label} is a positional argument, not an option; run: {}",
        form.join(" ")
    ))
}

/// The option names an agent may write for the positional argument `arg` (cli.md, Usage
/// failures, item 3), lower case with `-` for `_`: its id and its value name (`issue-id` for
/// `issue_id`, `user` for `USER`), each also without a trailing `-id` (`issue`); for the first
/// positional argument of a command of `group`, which designates the group's entity, also the
/// group name and the group name with `-id` (`--sprint 9` and `--sprint-id 9` for `planner
/// sprint close <ID>`, `--wi 5` for `planner wi show <ID>`). Only an option the command does
/// not have reaches this test, so an alias never hides a real option.
fn positional_aliases(arg: &clap::Arg, group: Option<&str>) -> Vec<String> {
    let normal = |text: &str| text.to_lowercase().replace('_', "-");
    let mut names: Vec<String> = vec![normal(arg.get_id().as_str())];
    names.extend(
        arg.get_value_names()
            .into_iter()
            .flatten()
            .map(|v| normal(v.as_str())),
    );
    let stems: Vec<String> = names
        .iter()
        .filter_map(|n| n.strip_suffix("-id").map(str::to_owned))
        .collect();
    names.extend(stems);
    if let Some(group) = group {
        names.push(group.to_owned());
        names.push(format!("{group}-id"));
    }
    names.sort_unstable();
    names.dedup();
    names
}

/// The `detail` of a usage failure (cli.md, Usage failures; NFR-USE-003): `sentence`, then,
/// for a command group or a subcommand that does not exist, `; valid command groups: …` or
/// `; valid subcommands of <group>: …`, then `; see <help>`, the most specific help the leading
/// non-option arguments of `args` name.
#[must_use]
pub fn usage_failure_detail(sentence: &str, root: &clap::Command, args: &[String]) -> String {
    let (listing, help) = usage_pointer(root, args);
    let mut detail = sentence.to_owned();
    if let Some(listing) = listing {
        detail.push_str("; ");
        detail.push_str(&listing);
    }
    detail.push_str("; see ");
    detail.push_str(&help);
    detail
}

/// The listing of valid names, when the leading non-option arguments of `args` name a command
/// group or a subcommand that does not exist, and the most specific help they name: `planner
/// <group> <subcommand> --help` for a valid command (a group without subcommands, such as
/// `schema`, is itself a command), `planner <group> --help` for a valid group with no valid
/// subcommand, `planner --help` otherwise.
#[must_use]
pub fn usage_pointer(root: &clap::Command, args: &[String]) -> (Option<String>, String) {
    let mut leading = args.iter().take_while(|a| !a.starts_with('-'));
    let Some(name) = leading.next() else {
        return (None, "planner --help".to_owned());
    };
    let Some(group) = visible_subcommands(root).find(|g| g.get_name() == name) else {
        let listing = format!(
            "valid command groups: {}",
            subcommand_names(root).join(", ")
        );
        return (Some(listing), "planner --help".to_owned());
    };
    let group_help = format!("planner {name} --help");
    if !group.has_subcommands() {
        return (None, group_help);
    }
    match leading.next() {
        None => (None, group_help),
        Some(sub) if visible_subcommands(group).any(|c| c.get_name() == sub) => {
            (None, format!("planner {name} {sub} --help"))
        }
        Some(_) => {
            let listing = format!(
                "valid subcommands of {name}: {}",
                subcommand_names(group).join(", ")
            );
            (Some(listing), group_help)
        }
    }
}

/// The subcommands of `command` other than clap's generated `help` and hidden ones, in
/// definition order.
pub fn visible_subcommands(command: &clap::Command) -> impl Iterator<Item = &clap::Command> {
    command
        .get_subcommands()
        .filter(|sub| sub.get_name() != "help" && !sub.is_hide_set())
}

/// The names of [`visible_subcommands`] of `command`, in definition order.
#[must_use]
pub fn subcommand_names(command: &clap::Command) -> Vec<&str> {
    visible_subcommands(command)
        .map(clap::Command::get_name)
        .collect()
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
        // clap's tip to pass an unknown option after `--` [S161] never helps an agent: every
        // value of the CLI is an argument's (cli.md, Usage failures, item 3).
        if is_double_dash_tip(item) {
            continue;
        }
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

/// Whether `item` is clap's tip "to pass '…' as a value, use '-- …'".
fn is_double_dash_tip(item: &str) -> bool {
    item.starts_with("tip: to pass '") && item.contains("as a value, use '-- ")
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
            (ErrorCode::NotFound, "NOT_FOUND", 5),
            (ErrorCode::WorkItemsRefused, "WORK_ITEMS_REFUSED", 9),
        ];
        assert_eq!(table.len(), ErrorCode::ALL.len());
        for (code, name, exit) in table {
            assert!(ErrorCode::ALL.contains(&code));
            assert_eq!(code.as_str(), name);
            assert_eq!(code.exit().code(), exit, "{name}");
        }
    }

    /// FR-CLI-013, C16: a local problem is `{title, detail, code, exit}`, in this order, with
    /// `exit` the exit code and no `status`.
    #[test]
    fn fr_cli_013_local_problem_shape() {
        for code in ErrorCode::ALL {
            let err = CliError::new(code, "something failed");
            let body = problem_json(&err).expect("serialisable");
            let ordered: OrderedJson = serde_json::from_slice(&body).expect("JSON");
            let OrderedJson::Object(members) = ordered else {
                panic!("not an object");
            };
            let keys: Vec<&str> = members.iter().map(|(k, _)| k.as_str()).collect();
            assert_eq!(keys, ["title", "detail", "code", "exit"]);
            let value: serde_json::Value = serde_json::from_slice(&body).expect("JSON");
            assert_eq!(value["exit"], u64::from(code.exit().code()));
            assert_eq!(value["code"], code.as_str());
            assert_eq!(value["title"], code.title());
            assert_eq!(value["detail"], "something failed");
        }
    }

    /// The members of `body`, in order.
    fn member_names(body: &[u8]) -> Vec<String> {
        match serde_json::from_slice::<OrderedJson>(body).expect("JSON") {
            OrderedJson::Object(members) => members.into_iter().map(|(k, _)| k).collect(),
            other => panic!("not an object: {other:?}"),
        }
    }

    /// The failure object of a response, unwritten.
    fn failure_of(status: u16, body: &[u8], detail: Option<&str>) -> Vec<u8> {
        failure_body(status, body, detail, false)
            .1
            .expect("rendered")
    }

    /// FR-CLI-025: every Work Item accepted is the success, whose body is passed on; any refused is
    /// a failure object that says so, holds the whole result in its order and states exit 9; a body
    /// that is no result is never taken for a success.
    #[test]
    fn fr_cli_025_a_refused_work_item_is_a_failure_of_its_own() {
        let all =
            br#"{"outcome":"all","changed":[4],"unchanged":[],"replaced_tags":[],"refused":[]}"#;
        assert_eq!(bulk_failure_body(all).expect("a result"), None);
        for (outcome, detail) in [
            ("some", "Some Work Items were accepted"),
            ("none", "Every Work Item was refused; nothing changed."),
        ] {
            let body = format!(
                r#"{{"outcome":"{outcome}","changed":[],"unchanged":[],"replaced_tags":[],"refused":[{{"id":7,"code":"NOT_FOUND","detail":"x"}}]}}"#
            );
            let out = bulk_failure_body(body.as_bytes())
                .expect("a result")
                .expect("a failure");
            assert_eq!(
                member_names(&out),
                [
                    "title",
                    "detail",
                    "code",
                    "outcome",
                    "changed",
                    "unchanged",
                    "replaced_tags",
                    "refused",
                    "exit"
                ]
            );
            let value: serde_json::Value = serde_json::from_slice(&out).expect("JSON");
            assert_eq!(value["code"], "WORK_ITEMS_REFUSED");
            assert_eq!(value["exit"], 9);
            assert_eq!(value["refused"][0]["id"], 7);
            let text = value["detail"].as_str().expect("detail");
            assert!(text.starts_with(detail), "{text}");
        }
        for body in [&b"{}"[..], b"[]", b"", br#"{"changed":[],"unchanged":[]}"#] {
            let error = bulk_failure_body(body).expect_err("no result");
            assert_eq!(error.exit(), Exit::Network);
            assert!(error.detail().contains("it is not known whether"));
        }
    }

    /// FR-CLI-025: a bulk operation without the server's answer says that its effect is not known;
    /// a refusal, and any other command, do not.
    #[test]
    fn fr_cli_025_no_answer_leaves_the_effect_unknown() {
        let detail = |status, body: &[u8], bulk| {
            let out = failure_body(status, body, None, bulk).1.expect("rendered");
            let value: serde_json::Value = serde_json::from_slice(&out).expect("JSON");
            value["detail"].as_str().expect("detail").to_owned()
        };
        let unknown = "it is not known whether the changes were applied";
        let timeout = br#"{"detail":"Not in time.","code":"PROCESSING_TIMEOUT"}"#;
        for (status, body) in [(503, &timeout[..]), (504, b"<html>"), (502, b"")] {
            assert!(detail(status, body, true).contains(unknown), "{status}");
            assert!(!detail(status, body, false).contains(unknown), "{status}");
        }
        for (status, body) in [
            (404, &br#"{"detail":"x","code":"NOT_FOUND"}"#[..]),
            (500, br#"{"detail":"x","code":"INTERNAL"}"#),
        ] {
            assert_eq!(detail(status, body, true), "x");
        }
        let lost = CliError::new(ErrorCode::Network, "no answer").of_bulk();
        assert!(lost.detail().contains(unknown));
        let usage = CliError::new(ErrorCode::Usage, "x").of_bulk();
        assert_eq!(usage.detail(), "x");
    }

    /// FR-CLI-013, cli.md Failure object: a server problem keeps its members in their order,
    /// nested objects included, `status` is the HTTP status and `exit` is appended.
    #[test]
    fn fr_cli_013_server_problem_keeps_its_order_and_gains_exit() {
        let body = br#"{"title":"Conflict","status":409,"detail":"d","code":"CLS_OPEN_CHILDREN","requirement":"BR-CLS-001","request_id":"r","open_children":[4,5],"columns":[{"id":5,"kind":"tag","tag":{"name":"b","id":3}}]}"#;
        let out = failure_of(409, body, None);
        assert_eq!(
            member_names(&out),
            [
                "title",
                "status",
                "detail",
                "code",
                "requirement",
                "request_id",
                "open_children",
                "columns",
                "exit"
            ]
        );
        let text = String::from_utf8(out).expect("UTF-8");
        assert!(text.contains(r#""tag":{"name":"b","id":3}"#), "{text}");
        assert!(text.ends_with(r#""exit":6}"#), "{text}");
        // A detail rewrite keeps the member's place; a body without status gains one.
        let out = failure_of(404, br#"{"detail":"x","code":"NOT_FOUND"}"#, Some("y"));
        assert_eq!(member_names(&out), ["detail", "code", "status", "exit"]);
        let value: serde_json::Value = serde_json::from_slice(&out).expect("JSON");
        assert_eq!(
            (&value["detail"], &value["status"], &value["exit"]),
            (
                &serde_json::json!("y"),
                &serde_json::json!(404),
                &serde_json::json!(5)
            )
        );
        // A non-problem body: the synthesized problem with exit.
        let out = failure_of(502, b"<html>", None);
        assert_eq!(
            member_names(&out),
            ["title", "status", "detail", "code", "exit"]
        );
    }

    /// FR-CLI-019: the rewrite applies only to its status and requirement.
    #[test]
    fn fr_cli_019_rewrite_matches_status_and_requirement() {
        let rewrite = DetailRewrite {
            status: 404,
            requirement: "FR-CLI-019",
            detail: DetailText::Replace("y".to_owned()),
        };
        assert_eq!(
            rewrite
                .apply(
                    404,
                    br#"{"detail":"x","code":"NOT_FOUND","requirement":"FR-CLI-019"}"#
                )
                .as_deref(),
            Some("y")
        );
        assert_eq!(rewrite.apply(404, br#"{"code":"NOT_FOUND"}"#), None);
        assert_eq!(
            rewrite.apply(409, br#"{"code":"NOT_FOUND","requirement":"FR-CLI-019"}"#),
            None
        );
        assert_eq!(rewrite.apply(404, b"<html>"), None);
    }

    /// FR-CLI-015: the 404 of a tag names the tags of the refusal and `planner tag list`; another
    /// refusal keeps the server's text.
    #[test]
    fn fr_cli_015_rewrite_names_the_missing_tags() {
        let rewrite = crate::cmd::args::tag_not_found_rewrite("p1", "FR-TAG-021");
        assert_eq!(
            rewrite
                .apply(
                    404,
                    br#"{"detail":"x","requirement":"FR-TAG-021","missing_tags":["bug","900"]}"#
                )
                .as_deref(),
            Some(
                "No tag of project p1 is written bug, 900; run planner tag list --project p1 for \
                 the valid tags."
            )
        );
        for (status, body) in [
            (403, &br#"{"detail":"x","requirement":"FR-ACC-024"}"#[..]),
            (404, br#"{"detail":"The project does not exist."}"#),
        ] {
            assert_eq!(rewrite.apply(status, body), None);
        }
    }

    /// FR-ACC-025: an appended text follows the server's `detail`, its full stop dropped, and
    /// stands alone when the problem has no `detail`.
    #[test]
    fn fr_acc_025_rewrite_appends_to_the_server_detail() {
        let rewrite = DetailRewrite {
            status: 409,
            requirement: "FR-ACC-025",
            detail: DetailText::Append("; to change it, run x".to_owned()),
        };
        let body = br#"{"detail":"The user already holds a role in this project (viewer).","code":"ACC_ALREADY_MEMBER","requirement":"FR-ACC-025"}"#;
        assert_eq!(
            rewrite.apply(409, body).as_deref(),
            Some("The user already holds a role in this project (viewer); to change it, run x")
        );
        assert_eq!(
            rewrite
                .apply(
                    409,
                    br#"{"code":"ACC_ALREADY_MEMBER","requirement":"FR-ACC-025"}"#
                )
                .as_deref(),
            Some("to change it, run x")
        );
    }

    /// FR-KBN-083: a refusal of fields matches by the requirement of one of its `errors`.
    #[test]
    fn fr_kbn_083_rewrite_matches_the_requirement_of_a_field() {
        let rewrite = DetailRewrite {
            status: 400,
            requirement: "FR-KBN-083",
            detail: DetailText::Append("; run x".to_owned()),
        };
        let body = br#"{"detail":"One or more fields are invalid.","errors":[{"field":"name","requirement":"FR-PLT-006"},{"field":"base","requirement":"FR-KBN-083"}]}"#;
        assert_eq!(
            rewrite.apply(400, body).as_deref(),
            Some("One or more fields are invalid; run x")
        );
        let other = br#"{"detail":"x","errors":[{"field":"name","requirement":"FR-PLT-006"}]}"#;
        assert_eq!(rewrite.apply(400, other), None);
    }

    /// NFR-USE-003: the most specific help, and the valid names of an unknown group or
    /// subcommand.
    #[test]
    fn nfr_use_003_usage_pointer_names_the_most_specific_help() {
        let root = command();
        let args = |a: &[&str]| a.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert_eq!(
            usage_pointer(&root, &args(&["create", "--kind", "x"])),
            (None, "planner create --help".to_owned())
        );
        assert_eq!(
            usage_pointer(&root, &args(&["nosuch"])),
            (
                Some("valid command groups: create, list".to_owned()),
                "planner --help".to_owned()
            )
        );
        assert_eq!(
            usage_pointer(&root, &args(&[])),
            (None, "planner --help".to_owned())
        );
        let nested = Command::new("planner").subcommand(
            Command::new("wi")
                .subcommand(Command::new("show"))
                .subcommand(Command::new("list")),
        );
        assert_eq!(
            usage_pointer(&nested, &args(&["wi", "show", "abc"])),
            (None, "planner wi show --help".to_owned())
        );
        assert_eq!(
            usage_pointer(&nested, &args(&["wi"])),
            (None, "planner wi --help".to_owned())
        );
        assert_eq!(
            usage_pointer(&nested, &args(&["wi", "nosuch", "--x"])),
            (
                Some("valid subcommands of wi: show, list".to_owned()),
                "planner wi --help".to_owned()
            )
        );
        assert_eq!(
            usage_failure_detail("bad", &nested, &args(&["wi", "nosuch"])),
            "bad; valid subcommands of wi: show, list; see planner wi --help"
        );
    }

    /// NFR-USE-003 item 3 on the real parser: the misplaced positional without a value is shown
    /// as its value name; an unknown option that is no positional keeps clap's sentence.
    #[test]
    fn nfr_use_003_positional_given_as_option_on_the_real_parser() {
        let root = crate::command();
        let sentence = |args: &[&str]| {
            let err = crate::command()
                .try_get_matches_from(std::iter::once("planner").chain(args.iter().copied()))
                .expect_err("invalid");
            let args: Vec<String> = args.iter().map(|a| (*a).to_owned()).collect();
            usage_sentence(&err, &args, &root)
        };
        assert_eq!(
            sentence(&["user", "show", "--user"]),
            "<USER> is a positional argument, not an option; run: planner user show <USER>"
        );
        assert_eq!(
            sentence(&["tag", "delete", "--project", "p1", "--tag", "bug"]),
            "<TAG> is a positional argument, not an option; run: planner tag delete bug \
             --project p1"
        );
        let other = sentence(&["user", "show", "--nosuch", "1"]);
        assert!(
            other.starts_with("unexpected argument '--nosuch'"),
            "{other}"
        );
    }

    /// The local codes the server also returns take the server's title (web-api.md, Errors).
    #[test]
    fn shared_codes_take_the_server_titles() {
        assert_eq!(ErrorCode::NotFound.title(), "Not Found");
        assert_eq!(ErrorCode::TokenMissing.title(), "Unauthorized");
        assert_eq!(ErrorCode::TokenInvalid.title(), "Unauthorized");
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
        // Command names are written plain in every failure detail (cli.md quotes them so).
        assert!(
            CredentialKind::Login
                .hint()
                .contains("run planner auth login ")
        );
        assert!(
            CredentialKind::SetupToken
                .hint()
                .contains("run planner auth setup-token ")
        );
        assert!(NOT_LOGGED_IN.contains("run planner auth login "));
        for text in [
            CredentialKind::Login.hint(),
            CredentialKind::SetupToken.hint(),
            NOT_LOGGED_IN,
            SETUP_DEVICE_MISMATCH,
            DEVICE_ID_FIX_HINT,
        ] {
            assert!(!text.contains('`'), "{text}");
        }
    }

    /// A setup token refused with 401 `DEVICE_MISMATCH` gets the remedy of correcting
    /// `PLANNER_DEVICE_ID` (FR-AUTH-064 remedy); any other 401, and a login token's mismatch, the
    /// hint of the credential.
    #[test]
    fn setup_token_device_mismatch_names_the_device_id_fix() {
        let mismatch = br#"{"title":"Unauthorized","status":401,"code":"DEVICE_MISMATCH"}"#;
        let detail = auth_hint(mismatch, CredentialKind::SetupToken);
        assert_eq!(
            detail,
            "The setup token in PLANNER_TOKEN is bound to another DEVICE-ID than the one in \
             PLANNER_DEVICE_ID. Set PLANNER_DEVICE_ID to the device_id that planner auth \
             setup-token printed with this token, or run planner auth setup-token for a new \
             token."
        );
        assert!(detail.ends_with(DEVICE_ID_FIX_HINT));
        assert_eq!(
            auth_hint(mismatch, CredentialKind::Login),
            CredentialKind::Login.hint()
        );
        let revoked = br#"{"status":401,"code":"TOKEN_REVOKED"}"#;
        assert_eq!(
            auth_hint(revoked, CredentialKind::SetupToken),
            CredentialKind::SetupToken.hint()
        );
        let body = failure_of(401, mismatch, Some(detail));
        assert!(String::from_utf8_lossy(&body).contains("bound to another DEVICE-ID"));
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
