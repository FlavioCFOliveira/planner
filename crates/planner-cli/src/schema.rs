//! Generation of `planner schema` from the clap definition (C3, NFR-USE-001).
//!
//! docs/technical-spec/cli.md, Help and schema: one JSON document describing every command,
//! its arguments (name, type, required, default, allowed values, repeatable), its output shape
//! and the problem `code` values it can return. The arguments are read from the parser's own
//! definition (`Cli::command()`), so they cannot drift from it; each noun module declares the
//! output shape and the codes specific to each verb ([`Meta`]), keyed by the command path.

use std::any::TypeId;
use std::path::PathBuf;

use clap::{Arg, ArgAction, Command, CommandFactory};
use serde_json::{Map, Value, json};

use crate::Cli;
use crate::cmd;
use crate::exit::Exit;
use crate::output::{self, ErrorCode};

/// What a command declares for `planner schema` beyond its clap definition.
#[derive(Debug, Clone, Copy)]
pub struct Meta {
    /// The verb (last element of the command path).
    pub verb: &'static str,
    /// The output shape on success: a name of the schema's `shapes` table, `Page<Shape>` for
    /// `{"items": [Shape], "next": …}`, or `{}`.
    pub output: &'static str,
    /// The problem `code` values specific to this command, beyond the common ones.
    pub codes: &'static [&'static str],
}

/// Whether a command calls the WEB API or works locally: selects its common codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scope {
    Api,
    Local,
}

impl Scope {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Api => "api",
            Self::Local => "local",
        }
    }
}

/// The declarations of every noun, keyed by the first element of the command path.
const NOUNS: &[(&str, Scope, &[Meta])] = &[
    ("auth", Scope::Api, cmd::auth::META),
    ("project", Scope::Api, cmd::project::META),
    ("member", Scope::Api, cmd::member::META),
    ("wi", Scope::Api, cmd::wi::META),
    ("comment", Scope::Api, cmd::comment::META),
    ("tag", Scope::Api, cmd::tag::META),
    ("sprint", Scope::Api, cmd::sprint::META),
    ("release", Scope::Api, cmd::release::META),
    ("board", Scope::Api, cmd::board::META),
    ("gantt", Scope::Api, cmd::gantt::META),
    ("audit", Scope::Api, cmd::audit::META),
    ("user", Scope::Api, cmd::user::META),
    ("device-id", Scope::Local, cmd::device_id::META),
    ("config", Scope::Local, cmd::config::META),
];

/// `planner schema`, a command without verbs.
const SCHEMA: Meta = Meta {
    verb: "schema",
    output: "Schema",
    codes: &[],
};

/// The problem codes the server can return for any `/api/v1` request (web-api.md, Status
/// mapping).
const COMMON_API_CODES: &[&str] = &[
    "INVALID_REQUEST",
    "VALIDATION_FAILED",
    "TOKEN_MISSING",
    "TOKEN_INVALID",
    "TOKEN_EXPIRED",
    "TOKEN_REVOKED",
    "DEVICE_MISMATCH",
    "FORBIDDEN",
    "HTTPS_REQUIRED",
    "NOT_FOUND",
    "REQUEST_TIMEOUT",
    "PAYLOAD_TOO_LARGE",
    "RATE_LIMITED",
    "PROCESSING_TIMEOUT",
    "RETRY_EXHAUSTED",
    "POOL_EXHAUSTED",
    "INTERNAL",
];

/// A refusal of `POST /api/v1/oauth/token` (web-api.md, Token endpoint, W9): an RFC 6749
/// error body, which the CLI prints as a problem with `status` 400 and the exit code of its
/// `error` (cli.md, Token endpoint failures).
struct TokenCode {
    /// The planner `code` member.
    code: &'static str,
    /// The RFC 6749 `error` member.
    error: &'static str,
    /// The requirement the refusal enforces.
    requirement: Option<&'static str>,
    /// One line: when the server returns it.
    meaning: &'static str,
}

/// Shorthand for a [`TokenCode`] row.
const fn token(
    code: &'static str,
    error: &'static str,
    requirement: Option<&'static str>,
    meaning: &'static str,
) -> TokenCode {
    TokenCode {
        code,
        error,
        requirement,
        meaning,
    }
}

/// Every token endpoint refusal (web-api.md, Token endpoint).
const TOKEN_CODES: &[TokenCode] = &[
    token(
        "INVALID_REQUEST",
        "invalid_request",
        None,
        "The token request is malformed (a member missing, repeated or malformed, X-Device-Id missing), or its grant_type is not supported (error unsupported_grant_type)",
    ),
    token(
        "AUTH_CLIENT_INVALID",
        "invalid_client",
        None,
        "The client_id is not planner",
    ),
    token(
        "AUTH_CODE_INVALID",
        "invalid_grant",
        Some("FR-AUTH-052"),
        "The login code is unknown, already used (the token of its first use is then revoked, FR-AUTH-071), or was issued for another redirect_uri, token kind or DEVICE-ID; run the login again",
    ),
    token(
        "AUTH_CODE_EXPIRED",
        "invalid_grant",
        Some("FR-AUTH-052"),
        "The login code was displayed 10 minutes ago or more; run the login again",
    ),
    token(
        "AUTH_PKCE_MISMATCH",
        "invalid_grant",
        Some("FR-AUTH-030"),
        "The PKCE verifier does not match the login's challenge; run the login again",
    ),
    token(
        "IDN_DEACTIVATED",
        "invalid_grant",
        Some("FR-AUTH-036"),
        "The user who authorised the login is deactivated; no token was created",
    ),
    token(
        "REFRESH_INVALID",
        "invalid_grant",
        Some("FR-AUTH-070"),
        "The stored refresh credential is unknown; the stored token was removed; run planner auth login",
    ),
    token(
        "REFRESH_REUSED",
        "invalid_grant",
        Some("FR-AUTH-053"),
        "The stored refresh credential was already used, so the server revoked the whole token; the stored token was removed; run planner auth login",
    ),
    token(
        "REFRESH_EXPIRED",
        "invalid_grant",
        Some("FR-AUTH-026"),
        "The refresh credential expired after 30 days without use; the stored token was removed; run planner auth login",
    ),
    token(
        "TOKEN_REVOKED",
        "invalid_grant",
        Some("FR-AUTH-040"),
        "The login token is revoked; the stored token was removed; run planner auth login",
    ),
    token(
        "DEVICE_MISMATCH",
        "invalid_grant",
        Some("FR-AUTH-010"),
        "The login token belongs to another DEVICE-ID; the stored token was removed; run planner auth login",
    ),
];

/// The token endpoint refusals any `api` command can meet when it refreshes the stored login
/// token (cli.md, Credential storage and refresh).
const REFRESH_CODES: &[&str] = &[
    "REFRESH_INVALID",
    "REFRESH_REUSED",
    "REFRESH_EXPIRED",
    "TOKEN_REVOKED",
    "DEVICE_MISMATCH",
];

/// The `errors[].code` values of a `VALIDATION_FAILED` problem, with their meanings
/// (web-api.md, Field-error codes).
const FIELD_CODES: &[(&str, &str)] = &[
    (
        "REQUIRED",
        "A required value is missing, or text is empty after trimming; also --anchor or --place given without the other, or a bulk assignment naming no Work Item (field wiids)",
    ),
    (
        "TOO_LONG",
        "Longer than the type's maximum (characters, or bytes for long text); a photo file over 2 MiB",
    ),
    (
        "TOO_SHORT",
        "A search term shorter than 2 characters after trimming",
    ),
    (
        "MALFORMED",
        "Not of the form the type requires: character set, pattern, colour, e-mail, date or date-time format (a starteddt with more than 3 fractional second digits included), or a wi list kind or state the server does not know (the entry's value member names a refused kind)",
    ),
    (
        "OUT_OF_RANGE",
        "A number or position outside the allowed range",
    ),
    (
        "END_BEFORE_START",
        "An end date earlier than its start date",
    ),
    (
        "REPEATED",
        "An entry given twice in a list; also a failures[].code of SPR_BULK_REFUSED and REL_BULK_REFUSED: the wiid is given more than once",
    ),
    (
        "NOT_A_PERMUTATION",
        "A column order that is not a permutation of the board's tag columns",
    ),
    (
        "NOT_IN_COLUMN",
        "A reorder names a card that is not in the column",
    ),
    ("NOT_SETTABLE", "The field cannot be set by this operation"),
];

/// A problem `code` the server can return, as the schema's `api_codes` catalogue describes it.
struct ApiCode {
    /// The `code` member.
    code: &'static str,
    /// The HTTP status the server returns it with (web-api.md, Status mapping).
    status: u16,
    /// The requirement the refusal enforces, when it enforces one (web-api.md, Business-rule
    /// codes).
    requirement: Option<&'static str>,
    /// One line: when the server returns it.
    meaning: &'static str,
}

/// Shorthand for an [`ApiCode`] row.
const fn api(
    code: &'static str,
    status: u16,
    requirement: Option<&'static str>,
    meaning: &'static str,
) -> ApiCode {
    ApiCode {
        code,
        status,
        requirement,
        meaning,
    }
}

/// Every problem code a command of the CLI can receive from the server: the common codes of
/// the `api` scope and every code a command declares. Status: web-api.md, Status mapping;
/// requirement: web-api.md, Business-rule codes; meaning: the code's requirement and the
/// message of architecture.md, Messages.
const API_CODES: &[ApiCode] = &[
    // Common to every `/api/v1` request.
    api(
        "INVALID_REQUEST",
        400,
        None,
        "The request could not be read: malformed JSON, an unknown member, or a parameter that does not parse",
    ),
    api(
        "VALIDATION_FAILED",
        400,
        None,
        "A field rule refused a value (including --limit above 200); errors[] gives each field with a field_codes code and its requirement, and the refused value as value where the requirement names it",
    ),
    api("TOKEN_MISSING", 401, None, "The request carried no token"),
    api(
        "TOKEN_INVALID",
        401,
        None,
        "The token is unknown or the Authorization header is malformed",
    ),
    api(
        "TOKEN_EXPIRED",
        401,
        Some("FR-AUTH-011"),
        "The token has expired",
    ),
    api(
        "TOKEN_REVOKED",
        401,
        Some("FR-AUTH-011"),
        "The token is revoked; a deactivated user's tokens are revoked (FR-AUTH-029)",
    ),
    api(
        "DEVICE_MISMATCH",
        401,
        Some("FR-AUTH-011"),
        "The token was issued for another device: the request's DEVICE-ID differs from the token's (FR-AUTH-010)",
    ),
    api(
        "FORBIDDEN",
        403,
        None,
        "The caller's project role or platform level does not allow the operation, or the acting user is deactivated",
    ),
    api(
        "HTTPS_REQUIRED",
        403,
        None,
        "A token request was not received over HTTPS",
    ),
    api(
        "NOT_FOUND",
        404,
        None,
        "The entity does not exist, or the project is not visible to the caller (the two are indistinguishable)",
    ),
    api(
        "REQUEST_TIMEOUT",
        408,
        None,
        "The request body did not arrive within 30 s; retry",
    ),
    api(
        "PAYLOAD_TOO_LARGE",
        413,
        None,
        "The request body is over the route's size limit",
    ),
    api(
        "RATE_LIMITED",
        429,
        None,
        "Too many requests in a short time; wait the Retry-After seconds, then retry",
    ),
    api(
        "PROCESSING_TIMEOUT",
        503,
        None,
        "The server did not finish within 30 s; the change may have been made, so read it back before retrying",
    ),
    api(
        "RETRY_EXHAUSTED",
        503,
        None,
        "The server is busy (database conflicts persisted after its retries); nothing was changed; retry after Retry-After",
    ),
    api(
        "POOL_EXHAUSTED",
        503,
        None,
        "The server is busy (no database connection within 2 s); nothing was changed; retry after Retry-After",
    ),
    api(
        "INTERNAL",
        500,
        None,
        "A server defect; retry, and report the problem's request_id if it happens again",
    ),
    // Declared by commands.
    api(
        "REFERENCE_NOT_FOUND",
        422,
        None,
        "An entity the request refers to by id (for example a parent, Sprint, Release or tag) does not exist",
    ),
    api(
        "ID_SPACE_EXHAUSTED",
        500,
        None,
        "No more entities of this kind can be created: their id space is exhausted",
    ),
    api(
        "CLS_OPEN_CHILDREN",
        409,
        Some("FR-CLS-001"),
        "The Work Item has open children; close them first",
    ),
    api(
        "CLS_BLOCKED_BY_OPEN_ISSUE",
        409,
        Some("FR-CLS-001"),
        "The Work Item is blocked by an open Issue; close the Issue or remove the blocking link first",
    ),
    api(
        "CLS_PARENT_CLOSED",
        409,
        Some("FR-CLS-002"),
        "The parent is closed: a Work Item cannot be created under, or reopened under, a closed parent",
    ),
    api(
        "CLS_BLOCKS_CLOSED_ITEM",
        409,
        Some("FR-CLS-003"),
        "An Issue that blocks a closed Work Item cannot be created or reopened; remove that blocking link first",
    ),
    api(
        "CLS_LINK_TO_CLOSED_ITEM",
        409,
        Some("FR-CLS-004"),
        "An open Issue cannot be made to block a closed Work Item",
    ),
    api(
        "CLS_NEW_PARENT_CLOSED",
        409,
        Some("FR-CLS-005"),
        "The parent of an open Work Item cannot be set to a closed Work Item",
    ),
    api(
        "CLS_REOPEN_FROZEN",
        409,
        Some("FR-CLS-006"),
        "The Work Item is assigned to a closed Sprint or a released Release, so it cannot be reopened",
    ),
    api(
        "CLS_ALREADY_CLOSED",
        409,
        Some("FR-CLS-007"),
        "The Work Item is already closed; its closeddt is unchanged",
    ),
    api(
        "CLS_NOT_CLOSED",
        409,
        Some("FR-CLS-008"),
        "The Work Item is already open",
    ),
    api(
        "WI_PARENT_NOT_ALLOWED",
        409,
        Some("FR-WI-016"),
        "A Work Item of this kind cannot have a parent of that kind (allowed parent > child: epic > feature > userstory > task; defect, refactoring, spike > task; epic, issue, defect, refactoring and spike have no parent)",
    ),
    api(
        "WI_BLOCKER_NOT_ISSUE",
        409,
        Some("FR-WI-009"),
        "Only an Issue can block another Work Item",
    ),
    api(
        "WI_SELF_BLOCK",
        409,
        Some("FR-WI-009"),
        "A Work Item cannot block itself",
    ),
    api(
        "WI_LINK_EXISTS",
        409,
        Some("FR-WI-017"),
        "This blocking link already exists",
    ),
    api(
        "WI_BLOCKING_CYCLE",
        409,
        Some("FR-WI-023"),
        "The blocking link would create a cycle of blocking links",
    ),
    api(
        "WI_DELETE_FROZEN",
        409,
        Some("FR-WI-024"),
        "The Work Item is assigned to a closed Sprint or a released Release, so it cannot be deleted",
    ),
    api(
        "SPR_INVALID_TRANSITION",
        409,
        Some("FR-SPR-007"),
        "A Sprint can only go from planned to active, and from active to closed",
    ),
    api(
        "SPR_ALREADY_ACTIVE",
        409,
        Some("FR-SPR-008"),
        "Another Sprint of the project is already active; close it first",
    ),
    api(
        "SPR_OPEN_ITEMS",
        409,
        Some("FR-SPR-009"),
        "The Sprint has open Work Items; close them or move them to another Sprint first",
    ),
    api(
        "SPR_KIND_NOT_ALLOWED",
        409,
        Some("FR-SPR-011"),
        "Epics and Features cannot be assigned to a Sprint",
    ),
    api(
        "SPR_NAME_TAKEN",
        409,
        Some("FR-SPR-016"),
        "Another Sprint of the project has this name (letter case and accents ignored)",
    ),
    api(
        "SPR_ASSIGNMENT_FROZEN",
        409,
        Some("FR-SPR-020"),
        "The Sprint is closed, so Work Items cannot be assigned to it, removed from it or moved out of it; a planned or active Sprint accepts open and closed Work Items (FR-SPR-019)",
    ),
    api(
        "SPR_HAS_ITEMS",
        409,
        Some("FR-SPR-021"),
        "The Sprint has Work Items assigned, so it cannot be deleted; move them out first",
    ),
    api(
        "SPR_FROZEN",
        409,
        Some("FR-SPR-022"),
        "The Sprint is closed and can no longer be edited",
    ),
    api(
        "SPR_DELETE_CLOSED",
        409,
        Some("FR-SPR-023"),
        "A closed Sprint cannot be deleted",
    ),
    api(
        "SPR_BULK_REFUSED",
        409,
        Some("FR-SPR-027"),
        "A sprint assign or unassign was refused as a whole, so no Work Item changed; failures lists every failing Work Item once, in request order, as {wiid, code, requirement}, code one of this entry's failure_codes",
    ),
    api(
        "SPR_NOT_ASSIGNED",
        409,
        Some("FR-SPR-026"),
        "Only as a failures[].code of SPR_BULK_REFUSED (sprint unassign): the Work Item is not assigned to this Sprint",
    ),
    api(
        "REL_OPEN_ITEMS",
        409,
        Some("FR-REL-005"),
        "The Release has open Work Items, so it cannot be released; close them or move them to another Release first",
    ),
    api(
        "REL_KIND_NOT_ALLOWED",
        409,
        Some("FR-REL-007"),
        "Issues cannot be assigned to a Release",
    ),
    api(
        "REL_NAME_TAKEN",
        409,
        Some("FR-REL-012"),
        "Another Release of the project has this name (letter case and accents ignored)",
    ),
    api(
        "REL_ASSIGNMENT_FROZEN",
        409,
        Some("FR-REL-015"),
        "The Release is released, so Work Items cannot be assigned to it, removed from it or moved out of it",
    ),
    api(
        "REL_HAS_ITEMS",
        409,
        Some("FR-REL-016"),
        "The Release has Work Items assigned, so it cannot be deleted; move them out first",
    ),
    api(
        "REL_DATE_IN_FUTURE",
        409,
        Some("FR-REL-018"),
        "The release date cannot be later than today (UTC)",
    ),
    api(
        "REL_FROZEN",
        409,
        Some("FR-REL-019"),
        "The Release is released and can no longer be edited, its release date included",
    ),
    api(
        "REL_DELETE_RELEASED",
        409,
        Some("FR-REL-020"),
        "A released Release cannot be deleted",
    ),
    api(
        "REL_BULK_REFUSED",
        409,
        Some("FR-REL-024"),
        "A release assign or unassign was refused as a whole, so no Work Item changed; failures lists every failing Work Item once, in request order, as {wiid, code, requirement}, code one of this entry's failure_codes",
    ),
    api(
        "REL_NOT_ASSIGNED",
        409,
        Some("FR-REL-023"),
        "Only as a failures[].code of REL_BULK_REFUSED (release unassign): the Work Item is not assigned to this Release",
    ),
    api(
        "TAG_ALREADY_APPLIED",
        409,
        Some("FR-TAG-006"),
        "The Work Item already has this tag",
    ),
    api(
        "TAG_DUPLICATE",
        409,
        Some("FR-TAG-007"),
        "Another tag of the project has this name and value",
    ),
    api(
        "KBN_DUPLICATE_COLUMN",
        409,
        Some("FR-KBN-020"),
        "A tag can define only one column of a board",
    ),
    api(
        "KBN_NAME_TAKEN",
        409,
        Some("FR-KBN-022"),
        "Another board of the project has this name (letter case and accents ignored)",
    ),
    api(
        "KBN_TOO_MANY_COLUMNS",
        409,
        Some("FR-KBN-024"),
        "A board can have at most 50 tag columns",
    ),
    api(
        "KBN_POSITION_EXHAUSTED",
        409,
        Some("FR-KBN-021"),
        "A board column the card would enter has no room for another card; reorder that column (board reorder), then retry",
    ),
    api(
        "KBN_SOURCE_AMBIGUOUS",
        409,
        Some("FR-KBN-030"),
        "board move without --from: the card is in two or more columns of the board, listed in board order in the problem's columns member as {id, kind, tag}; nothing changed; retry with one of them as --from",
    ),
    api(
        "KBN_CARD_NOT_ON_BOARD",
        409,
        Some("FR-KBN-030"),
        "board move without --from: the card is in no column of the board; nothing changed",
    ),
    api(
        "BOARD_CURSOR_STALE",
        409,
        Some("FR-KBN-015"),
        "The card given as --after is no longer in the column; restart from the first page",
    ),
    api(
        "ACC_ALREADY_MEMBER",
        409,
        Some("FR-ACC-002"),
        "The user is already a member of the project",
    ),
    api(
        "ACC_LAST_OWNER",
        409,
        Some("FR-ACC-014"),
        "A project must keep at least one owner; make another member an owner first",
    ),
    api(
        "ACC_NO_PROFILE",
        409,
        Some("FR-ACC-018"),
        "The user has never signed in, so they cannot be given a role yet",
    ),
    api(
        "ACC_USER_DEACTIVATED",
        409,
        Some("FR-ACC-022"),
        "The user is deactivated and cannot be given a role",
    ),
];

/// The `failures[].code` values a problem carrying `failures` can list (web-api.md, Bulk
/// assignment): each is described in `api_codes` or, for `REPEATED`, in `field_codes`.
const FAILURE_CODES: &[(&str, &[&str])] = &[
    (
        "SPR_BULK_REFUSED",
        &[
            "REPEATED",
            "NOT_FOUND",
            "SPR_KIND_NOT_ALLOWED",
            "SPR_ASSIGNMENT_FROZEN",
            "SPR_NOT_ASSIGNED",
        ],
    ),
    (
        "REL_BULK_REFUSED",
        &[
            "REPEATED",
            "NOT_FOUND",
            "REL_KIND_NOT_ALLOWED",
            "REL_ASSIGNMENT_FROZEN",
            "REL_NOT_ASSIGNED",
        ],
    ),
];

/// The `failures[].code` values of the problem `code`, if it carries `failures`.
fn failure_codes(code: &str) -> Option<&'static [&'static str]> {
    FAILURE_CODES
        .iter()
        .find(|(c, _)| *c == code)
        .map(|(_, codes)| *codes)
}

/// The `Meta` of the command at `path`, with the scope of its noun.
fn meta(path: &[&str]) -> Option<(Scope, &'static Meta)> {
    match path {
        ["schema"] => Some((Scope::Local, &SCHEMA)),
        [noun, verb] => NOUNS
            .iter()
            .find(|(n, _, _)| n == noun)
            .and_then(|(_, scope, metas)| {
                metas.iter().find(|m| m.verb == *verb).map(|m| (*scope, m))
            }),
        _ => None,
    }
}

/// The whole `planner schema` document.
#[must_use]
pub fn document() -> Value {
    let mut root = Cli::command();
    root.build();
    let mut commands = Vec::new();
    collect(&root, &mut Vec::new(), &mut commands);
    json!({
        "name": "planner",
        "version": env!("CARGO_PKG_VERSION"),
        "conventions": conventions(),
        "exit_codes": exit_codes(),
        "api_codes": api_codes(),
        "token_codes": token_codes(),
        "local_codes": local_codes(),
        "common_codes": {
            "api": COMMON_API_CODES,
            "refresh": REFRESH_CODES,
            "local": local_code_names(),
        },
        "field_codes": field_codes(),
        "shapes": shapes(),
        "commands": commands,
    })
}

/// Appends the description of every leaf command under `command` (whose path is `path`).
fn collect<'a>(command: &'a Command, path: &mut Vec<&'a str>, out: &mut Vec<Value>) {
    for sub in visible_subcommands(command) {
        path.push(sub.get_name());
        if sub.has_subcommands() {
            collect(sub, path, out);
        } else {
            out.push(describe(sub, path));
        }
        path.pop();
    }
}

/// The subcommands of `command` other than clap's generated `help`.
fn visible_subcommands(command: &Command) -> impl Iterator<Item = &Command> {
    command
        .get_subcommands()
        .filter(|sub| sub.get_name() != "help" && !sub.is_hide_set())
}

/// The arguments of `command` other than clap's generated `--help` and `--version`.
fn visible_arguments(command: &Command) -> impl Iterator<Item = &Arg> {
    command.get_arguments().filter(|arg| {
        let id = arg.get_id().as_str();
        id != "help" && id != "version" && !arg.is_hide_set()
    })
}

/// One leaf command.
fn describe(command: &Command, path: &[&str]) -> Value {
    let found = meta(path);
    debug_assert!(found.is_some(), "no schema Meta for {path:?}");
    let (scope, meta) = found.map_or((Scope::Api, None), |(s, m)| (s, Some(m)));
    let arguments: Vec<Value> = visible_arguments(command)
        .map(|arg| argument(command, arg))
        .collect();
    json!({
        "path": path,
        "purpose": command.get_about().map(ToString::to_string),
        "arguments": arguments,
        "groups": groups(command),
        "output": meta.map(|m| m.output),
        "codes": meta.map_or(&[][..], |m| m.codes),
        "common_codes": scope.as_str(),
    })
}

/// The command-line name of an argument: `--long` for an option, the id for a positional.
fn arg_name(arg: &Arg) -> String {
    arg.get_long().map_or_else(
        || arg.get_id().as_str().to_owned(),
        |long| format!("--{long}"),
    )
}

/// One argument.
fn argument(command: &Command, arg: &Arg) -> Value {
    let mut out = Map::new();
    out.insert("name".into(), json!(arg_name(arg)));
    out.insert("positional".into(), json!(arg.is_positional()));
    let (kind, range) = value_type(arg);
    out.insert("type".into(), json!(kind));
    if let Some((min, max)) = range {
        out.insert("minimum".into(), json!(min));
        out.insert("maximum".into(), json!(max));
    }
    if let Some(name) = arg.get_value_names().and_then(<[_]>::first)
        && kind != "flag"
    {
        out.insert("value_name".into(), json!(name.as_str()));
        if let Some(format) = format_of(name.as_str()) {
            out.insert("format".into(), json!(format));
        }
    }
    out.insert("required".into(), json!(arg.is_required_set()));
    if let Some(members) = required_group_of(command, arg) {
        out.insert("required_one_of".into(), json!(members));
    }
    out.insert("default".into(), default_of(arg, kind));
    out.insert(
        "repeatable".into(),
        json!(matches!(arg.get_action(), ArgAction::Append)),
    );
    if kind == "enum" {
        let values: Vec<Value> = arg
            .get_possible_values()
            .iter()
            .filter(|v| !v.is_hide_set())
            .map(|v| {
                json!({
                    "value": v.get_name(),
                    "description": v.get_help().map(ToString::to_string),
                })
            })
            .collect();
        out.insert("values".into(), json!(values));
    }
    out.insert(
        "description".into(),
        json!(arg.get_help().map(ToString::to_string)),
    );
    let conflicts: Vec<String> = command
        .get_arg_conflicts_with(arg)
        .into_iter()
        .map(arg_name)
        .collect();
    if !conflicts.is_empty() {
        out.insert("conflicts_with".into(), json!(conflicts));
    }
    Value::Object(out)
}

/// The text format a value name stands for, by the convention of the noun modules.
fn format_of(value_name: &str) -> Option<&'static str> {
    match value_name {
        "DATE" => Some("YYYY-MM-DD"),
        "DATETIME" => Some("YYYY-MM-DDTHH:MM:SSZ"),
        "DATETIME_MS" => Some("YYYY-MM-DDTHH:MM:SS[.sss]Z"),
        "COLOR" => Some("#RRGGBB"),
        _ => None,
    }
}

/// The default value: a number for an integer, `null` for a flag (absent means off) or when
/// there is none.
fn default_of(arg: &Arg, kind: &str) -> Value {
    if kind == "flag" {
        return Value::Null;
    }
    let Some(default) = arg.get_default_values().first() else {
        return Value::Null;
    };
    let text = default.to_string_lossy();
    if kind == "integer" {
        text.parse::<u64>()
            .map_or_else(|_| json!(text), |n| json!(n))
    } else {
        json!(text)
    }
}

/// The schema type of an argument's value, and the range of an integer.
fn value_type(arg: &Arg) -> (&'static str, Option<(u64, u64)>) {
    if matches!(arg.get_action(), ArgAction::SetTrue) {
        return ("flag", None);
    }
    if !arg.get_possible_values().is_empty() {
        return ("enum", None);
    }
    let id = arg.get_value_parser().type_id();
    if id == TypeId::of::<u16>() {
        ("integer", Some((0, u64::from(u16::MAX))))
    } else if id == TypeId::of::<u32>() {
        ("integer", Some((0, u64::from(u32::MAX))))
    } else if id == TypeId::of::<String>() {
        ("string", None)
    } else if id == TypeId::of::<PathBuf>() {
        ("path", None)
    } else {
        debug_assert!(false, "unknown value type of {}", arg.get_id());
        ("string", None)
    }
}

/// The arguments of the `exactly_one` group `arg` belongs to, if any: one of them must be
/// given although each is `required: false` on its own.
fn required_group_of(command: &Command, arg: &Arg) -> Option<Vec<String>> {
    command.get_groups().find_map(|group| {
        let mut group = group.clone();
        if group.is_multiple() || !group.is_required_set() {
            return None;
        }
        group.get_args().any(|id| id == arg.get_id()).then(|| {
            group
                .get_args()
                .filter_map(|id| command.get_arguments().find(|a| a.get_id() == id))
                .map(arg_name)
                .collect()
        })
    })
}

/// The argument groups that constrain the command: exactly one of (`required`) or at most one
/// of their arguments. The groups clap derives for every flattened struct constrain nothing
/// and are left out.
fn groups(command: &Command) -> Vec<Value> {
    command
        .get_groups()
        .filter_map(|group| {
            let mut group = group.clone();
            if group.is_multiple() {
                return None;
            }
            let args: Vec<String> = group
                .get_args()
                .filter_map(|id| command.get_arguments().find(|a| a.get_id() == id))
                .map(arg_name)
                .collect();
            let rule = if group.is_required_set() {
                "exactly_one"
            } else {
                "at_most_one"
            };
            Some(json!({ "rule": rule, "arguments": args }))
        })
        .collect()
}

/// How to read the document and the CLI's output.
fn conventions() -> Value {
    json!({
        "invocation": "planner <noun> <verb> [arguments]; planner schema; planner --version",
        "stdout": "on success, exactly one JSON value: the API response body unchanged ({} for an empty body)",
        "stderr": "on failure, exactly one JSON problem object {title, status, detail, code, ...}, with its extension members (errors, failures, columns) when the server gives them; a server problem is passed unchanged except that the detail of an authentication failure names the command to run, a local one has a code of local_codes and status = the exit code; one exception: auth login and auth setup-token first write one line {event: login_url, url, browser_opened}, then a failure adds its problem as a second line",
        "codes": "a command can return its own codes plus the common_codes of its scope (api: the server codes, the refresh codes when it uses the stored login token, and the local codes; local: the local codes); api_codes, token_codes and local_codes give each code's meaning, status and exit code",
        "groups": "a command's groups constrain its arguments: exactly_one means exactly one argument of the group must be given, at_most_one that at most one may be; each argument of an exactly_one group also carries required_one_of, the arguments of its group",
        "pagination": "a Page<T> is {items: [T], next}; pass next as --after for the following page; next is null on the last page",
        "patch": "on update commands an omitted option leaves the field unchanged; --clear-<field> sets it to null",
        "text_files": "--<field>-file <PATH> reads the text from a file; - reads stdin",
        "dates": "dates YYYY-MM-DD and date-times YYYY-MM-DDTHH:MM:SSZ, UTC; the Work Item starteddt and closeddt and the audit createddt are printed with milliseconds, YYYY-MM-DDTHH:MM:SS.sssZ (always 3 digits), and a DATETIME_MS argument takes 0 to 3 fractional digits",
        "users": "users are designated by their numeric user id",
        "credentials": "log in once with planner auth login; the CLI refreshes its token by itself and never logs in on its own; PLANNER_TOKEN with PLANNER_DEVICE_ID supplies a setup token (planner auth setup-token), which takes precedence over the stored token; PLANNER_SERVER_URL overrides the configured server URL",
    })
}

/// The exit codes (cli.md, Exit codes).
fn exit_codes() -> Value {
    json!([
        { "code": 0, "meaning": "success (2xx)" },
        { "code": 2, "meaning": "usage: invalid arguments or server URL, or the server refused the input (400, 413, 422, other 4xx)" },
        { "code": 3, "meaning": "authentication: 401, no usable credential, a token endpoint invalid_grant or invalid_client, or a login refused, timed out or superseded" },
        { "code": 4, "meaning": "permission: 403" },
        { "code": 5, "meaning": "not found: 404" },
        { "code": 6, "meaning": "business rule or conflict: 409" },
        { "code": 7, "meaning": "network or server: connection failure, timeout, 408, 429, 5xx, 1xx, 3xx" },
        { "code": 8, "meaning": "local failure: configuration unreadable, invalid or too open, no server URL, local I/O error" },
    ])
}

/// The problem codes the server can return, with their status, exit code and meaning.
/// A code that carries `failures` also lists the codes of its `failures` entries.
fn api_codes() -> Vec<Value> {
    API_CODES
        .iter()
        .map(|c| {
            let mut entry = json!({
                "code": c.code,
                "status": c.status,
                "exit": Exit::from_http(c.status).code(),
                "requirement": c.requirement,
                "meaning": c.meaning,
            });
            if let (Some(codes), Value::Object(members)) = (failure_codes(c.code), &mut entry) {
                members.insert("failure_codes".into(), json!(codes));
            }
            entry
        })
        .collect()
}

/// The token endpoint refusals, with their `error`, status, exit code and meaning.
fn token_codes() -> Vec<Value> {
    TOKEN_CODES
        .iter()
        .map(|c| {
            json!({
                "code": c.code,
                "error": c.error,
                "status": 400,
                "exit": output::token_refusal_exit(400, c.error).code(),
                "requirement": c.requirement,
                "meaning": c.meaning,
            })
        })
        .collect()
}

/// The field-error codes of a `VALIDATION_FAILED` problem, with their meanings.
fn field_codes() -> Vec<Value> {
    FIELD_CODES
        .iter()
        .map(|(code, meaning)| json!({ "code": code, "meaning": meaning }))
        .collect()
}

/// When the CLI raises a local problem with this code (cli.md, Output and Configuration and
/// credentials).
const fn local_meaning(code: ErrorCode) -> &'static str {
    match code {
        ErrorCode::Usage => "Invalid arguments, or a server URL that is not a URL",
        ErrorCode::InsecureUrl => {
            "The server URL is not https and its host is not 127.0.0.1, ::1 or localhost"
        }
        ErrorCode::TokenMissing => {
            "The CLI is not logged in (no stored login token) and PLANNER_TOKEN is not set; run planner auth login"
        }
        ErrorCode::TokenInvalid => {
            "PLANNER_TOKEN is not a setup token (plnr_st_...); run planner auth setup-token"
        }
        ErrorCode::DeviceIdMissing => "PLANNER_TOKEN is set without PLANNER_DEVICE_ID",
        ErrorCode::DeviceIdInvalid => "PLANNER_DEVICE_ID does not match [A-Za-z0-9]{24}",
        ErrorCode::LoginRefused => "The user refused on the consent page; no token was created",
        ErrorCode::LoginTimeout => {
            "Nothing completed the login within 10 minutes; the pending login ended; run the command again"
        }
        ErrorCode::LoginSuperseded => {
            "Another planner auth login replaced this pending login while it waited"
        }
        ErrorCode::LoginRequestInvalid => {
            "The server answered the authorization request with an error other than access_denied"
        }
        ErrorCode::LoginCodeMalformed => {
            "A pasted or --code value is not <code>#<state>; copy the whole value of the code page"
        }
        ErrorCode::LoginStateMismatch => {
            "The value's state is not the pending login's: it answers another login; no token was created"
        }
        ErrorCode::LoginNotPending => {
            "auth login --code found no pending login on this device, or one 10 minutes old or more"
        }
        ErrorCode::Network => {
            "Connection failure or timeout, or a failure response whose body is not a problem object"
        }
        ErrorCode::ConfigUnreadable => "The configuration file cannot be read or is invalid",
        ErrorCode::ConfigPermissions => {
            "The configuration file is accessible by anyone but its owner, or its directory cannot be made owner-only"
        }
        ErrorCode::IoError => {
            "A local file or stdin cannot be read or written, or the HTTP client cannot be initialised"
        }
        ErrorCode::ServerUrlMissing => {
            "No server URL in the configuration file and no PLANNER_SERVER_URL"
        }
    }
}

/// The codes of local problems, with their exit codes and meanings.
fn local_codes() -> Vec<Value> {
    ErrorCode::ALL
        .iter()
        .map(|code| {
            json!({
                "code": code.as_str(),
                "title": code.title(),
                "exit": code.exit().code(),
                "meaning": local_meaning(*code),
            })
        })
        .collect()
}

/// The local codes any command can raise: every code but those of the login.
fn local_code_names() -> Vec<&'static str> {
    ErrorCode::ALL
        .iter()
        .filter(|code| !code.is_login_only())
        .map(|code| code.as_str())
        .collect()
}

/// The output shapes: field name → type. `T|null` is nullable; `[T]` is an array; a
/// capitalised type is another shape.
fn shapes() -> Value {
    let mut shapes = json!({
        "User": { "id": "integer", "display": "string|null" },
        "ProjectItem": { "name": "string", "role": "owner|member|viewer|null" },
        "Project": { "name": "string", "desc": "string|null" },
        "Member": { "user": "User", "role": "owner|member|viewer" },
        "UserSearchResult": { "items": "[User]", "more": "boolean" },
        "WorkItem": {
            "id": "integer",
            "kind": "epic|feature|userstory|task|defect|refactoring|spike|issue",
            "title": "string",
            "desc": "string",
            "parent": "integer|null",
            "planstart": "date|null",
            "planend": "date|null",
            "starteddt": "datetime_ms|null (YYYY-MM-DDTHH:MM:SS.sssZ)",
            "closeddt": "datetime_ms|null (YYYY-MM-DDTHH:MM:SS.sssZ; null while open)",
            "sprint": "integer|null",
            "release": "integer|null",
        },
        "WorkItemDetail": {
            "(WorkItem)": "every member of WorkItem",
            "tags": "[Tag]",
            "blocked_by": "[integer] (ids of the Issues blocking it)",
            "blocks": "[integer] (ids it blocks; empty unless an Issue)",
        },
        "Comment": {
            "id": "integer",
            "wiid": "integer",
            "kind": "comment type (see comment add --kind)",
            "text": "string",
            "author": "User",
            "createddt": "datetime",
            "editeddt": "datetime|null",
        },
        "Tag": {
            "id": "integer",
            "name": "string",
            "value": "string|null",
            "color": "#RRGGBB|null",
            "desc": "string|null",
        },
        "Sprint": {
            "id": "integer",
            "name": "string",
            "goal": "string|null",
            "startdt": "date",
            "enddt": "date",
            "state": "planned|active|closed",
        },
        "Release": {
            "id": "integer",
            "name": "string",
            "desc": "string|null",
            "plandt": "date|null",
            "releaseddt": "date|null (null while unreleased)",
        },
        "BoardColumn": {
            "id": "integer",
            "kind": "open|tag|closed",
            "tag": "Tag|null (null for open and closed)",
        },
        "Board": { "id": "integer", "name": "string", "columns": "[BoardColumn]" },
        "Card": { "(WorkItem)": "every member of WorkItem", "tags": "[Tag]" },
        "BoardViewColumn": {
            "id": "integer",
            "kind": "open|tag|closed",
            "tag": "Tag|null",
            "cards": "Page<Card> (next: the Work Item id to pass to board cards --after)",
        },
        "BoardView": { "id": "integer", "name": "string", "columns": "[BoardViewColumn]" },
        "Gantt": {
            "axis": "{start: date, days: integer, month_labels: [{day: integer, date: date}]}|null",
            "rows": "[{wiid, title, plan: Span|null, plan_marker: integer|null, history: {span: Span, open: boolean}|null, close_marker: integer|null}]",
            "sprints": "[{id, name, span: Span}]",
            "releases": "[{id, name, planned: integer|null, released: integer|null}]",
            "(Span)": "{from: integer, to: integer, inverted: boolean}; integers are day offsets from axis.start",
        },
        "PhotoPath": { "path": "string" },
        "DeviceId": { "device_id": "string" },
        "ServerUrl": { "server_url": "string" },
        "Schema": { "(this document)": "object" },
        "Page<ProjectItem>": { "items": "[ProjectItem]", "next": "string|null (a project name)" },
    });
    if let Value::Object(all) = &mut shapes {
        for more in [change_shapes(), auth_shapes()] {
            if let Value::Object(more) = more {
                all.extend(more);
            }
        }
    }
    shapes
}

/// The output shapes of the audit log and of a bulk assignment.
fn change_shapes() -> Value {
    json!({
        "AuditEntry": {
            "id": "integer",
            "createddt": "datetime_ms (YYYY-MM-DDTHH:MM:SS.sssZ)",
            "user": "User",
            "deviceid": "string (GUI for the WEBSITE)",
            "action": "create|modify|delete",
            "entity": "string",
            "entityid": "integer",
            "changes": "[AuditChange]|null (modify: one per changed field, in a fixed field order per entity; null for create and delete, and for a modify entry recorded before changes were kept)",
        },
        "AuditChange": {
            "field": "string (the changed field; board_column: a card's column, card_order: a column's card order)",
            "before": "value|null (the field's API form: ids as numbers, dates, date-times, colours, id sets ascending; absent for a long text and for card_order; board_column: the source column id)",
            "after": "value|null (as before; board_column: the target column id)",
            "board": "integer (board_column only: the board id)",
            "column": "integer (card_order only: the reordered column id)",
        },
        "BulkAssignment": {
            "changed": "[integer] (ids of the Work Items whose sprint or release changed, in request order)",
            "unchanged": "[integer] (ids already in the target of an assign, in request order)",
        },
    })
}

/// The output shapes of the `auth` commands.
fn auth_shapes() -> Value {
    json!({
        "LoginResult": {
            "logged_in": "true",
            "kind": "login",
            "device_id": "string",
            "access_expires": "datetime",
            "refresh_expires": "datetime",
        },
        "SetupTokenResult": {
            "kind": "setup-token",
            "token": "string (plnr_st_..., shown once: set it as PLANNER_TOKEN)",
            "device_id": "string (set it as PLANNER_DEVICE_ID)",
            "expires": "datetime",
        },
        "LogoutResult": { "revoked": "boolean (whether the server revoked the token; the stored token is removed either way)" },
        "AuthStatus": {
            "logged_in": "boolean",
            "server_url": "string|null",
            "device_id": "string (the DEVICE-ID sent: PLANNER_DEVICE_ID with a setup token)",
            "user": "{id: integer, name: string|null, displayname: string|null, display: string, email: string|null} (logged_in true only)",
            "kind": "login|setup-token (absent when there is no credential)",
            "access_expires": "datetime (logged_in true only)",
            "refresh_expires": "datetime|null (logged_in true only; null for a setup token)",
            "reason": "string (logged_in false with a credential: the server's code, e.g. REFRESH_EXPIRED, TOKEN_REVOKED)",
            "run": "planner auth login|planner auth setup-token (with reason)",
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leaves() -> Vec<Vec<String>> {
        let mut root = Cli::command();
        root.build();
        let mut out = Vec::new();
        let mut path = Vec::new();
        collect(&root, &mut path, &mut out);
        out.iter()
            .map(|c| {
                c["path"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|s| s.as_str().unwrap().to_owned())
                    .collect()
            })
            .collect()
    }

    #[test]
    fn every_leaf_command_has_meta() {
        for path in leaves() {
            let path: Vec<&str> = path.iter().map(String::as_str).collect();
            assert!(meta(&path).is_some(), "no Meta for {path:?}");
        }
    }

    #[test]
    fn every_meta_names_a_leaf_command() {
        let leaves = leaves();
        let mut declared: Vec<Vec<String>> = NOUNS
            .iter()
            .flat_map(|(noun, _, metas)| {
                metas
                    .iter()
                    .map(|m| vec![(*noun).to_owned(), m.verb.to_owned()])
            })
            .collect();
        declared.push(vec!["schema".to_owned()]);
        for path in &declared {
            assert!(leaves.contains(path), "Meta without a command: {path:?}");
        }
        assert_eq!(declared.len(), leaves.len());
    }

    #[test]
    fn every_output_names_a_shape() {
        let shapes = shapes();
        for (_, _, metas) in NOUNS {
            for m in *metas {
                let name = m
                    .output
                    .strip_prefix("Page<")
                    .and_then(|s| s.strip_suffix('>'))
                    .unwrap_or(m.output);
                assert!(
                    m.output == "{}"
                        || shapes.get(m.output).is_some()
                        || shapes.get(name).is_some(),
                    "unknown output shape {}",
                    m.output
                );
            }
        }
    }

    /// Every code a command can return, by declaration or as a common `api` code, and the
    /// `failures[].code` values of those codes.
    fn referenced_api_codes() -> Vec<&'static str> {
        let mut codes: Vec<&str> = NOUNS
            .iter()
            .flat_map(|(_, _, metas)| metas.iter())
            .flat_map(|m| m.codes.iter().copied())
            .chain(COMMON_API_CODES.iter().copied())
            .collect();
        let failures: Vec<&str> = codes
            .iter()
            .filter_map(|code| failure_codes(code))
            .flatten()
            .copied()
            .collect();
        codes.extend(failures);
        codes.sort_unstable();
        codes.dedup();
        codes
    }

    #[test]
    fn every_referenced_code_has_a_meaning() {
        for code in referenced_api_codes() {
            if let Some(entry) = API_CODES.iter().find(|c| c.code == code) {
                assert!(!entry.meaning.trim().is_empty(), "{code}: empty meaning");
                assert!((400..600).contains(&entry.status), "{code}: status");
            } else if let Some(entry) = TOKEN_CODES.iter().find(|c| c.code == code) {
                assert!(!entry.meaning.trim().is_empty(), "{code}: empty meaning");
            } else if let Some((_, meaning)) = FIELD_CODES.iter().find(|(c, _)| *c == code) {
                // A `failures[].code` that is also a field code (`REPEATED`).
                assert!(!meaning.trim().is_empty(), "{code}: empty meaning");
            } else {
                let local = ErrorCode::ALL.iter().find(|c| c.as_str() == code);
                assert!(local.is_some(), "{code} has no api, token or local entry");
                assert!(!local_meaning(*local.unwrap()).trim().is_empty(), "{code}");
            }
        }
    }

    /// Every token endpoint refusal is returned by a login command or by a refresh, and its
    /// exit code follows its RFC 6749 `error` (cli.md, Token endpoint failures).
    #[test]
    fn every_token_code_is_referenced_and_maps_its_exit() {
        let referenced = referenced_api_codes();
        for entry in TOKEN_CODES {
            assert!(
                referenced.contains(&entry.code) || REFRESH_CODES.contains(&entry.code),
                "{} is catalogued but no command returns it",
                entry.code
            );
        }
        for code in REFRESH_CODES {
            let entry = TOKEN_CODES.iter().find(|c| c.code == *code);
            assert_eq!(entry.map(|c| c.error), Some("invalid_grant"), "{code}");
        }
        for entry in token_codes() {
            let expected = match entry["error"].as_str().unwrap() {
                "invalid_grant" | "invalid_client" => 3,
                _ => 2,
            };
            assert_eq!(entry["exit"], expected, "{entry}");
        }
        for code in cmd::auth::exchange_codes() {
            assert!(TOKEN_CODES.iter().any(|c| c.code == *code), "{code}");
        }
    }

    /// The login-only local codes are declared by the login commands, not common.
    #[test]
    fn login_local_codes_are_declared_not_common() {
        let common = local_code_names();
        for code in ErrorCode::ALL {
            let declared = cmd::auth::META
                .iter()
                .any(|m| m.codes.contains(&code.as_str()));
            assert_eq!(code.is_login_only(), declared, "{}", code.as_str());
            assert_eq!(!code.is_login_only(), common.contains(&code.as_str()));
        }
    }

    /// rmp #203 AC: the four `auth` commands and no `config set-token`.
    #[test]
    fn auth_commands_present_and_set_token_absent() {
        let leaves = leaves();
        for verb in ["login", "setup-token", "logout", "status"] {
            assert!(
                leaves.contains(&vec!["auth".to_owned(), verb.to_owned()]),
                "auth {verb}"
            );
        }
        assert!(!leaves.contains(&vec!["config".to_owned(), "set-token".to_owned()]));
        let doc = document();
        let login = doc["commands"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["path"] == json!(["auth", "login"]))
            .unwrap();
        let code = &login["arguments"][0];
        assert_eq!(code["name"], "--code");
        assert_eq!(code["required"], false);
        assert_eq!(code["value_name"], "CODE#STATE");
    }

    #[test]
    fn every_catalogued_code_is_referenced_once() {
        let referenced = referenced_api_codes();
        let mut seen = Vec::new();
        for entry in API_CODES {
            assert!(
                referenced.contains(&entry.code),
                "{} is catalogued but no command returns it",
                entry.code
            );
            assert!(!seen.contains(&entry.code), "{} twice", entry.code);
            seen.push(entry.code);
        }
    }

    #[test]
    fn document_gives_every_code_a_meaning() {
        let doc = document();
        for list in ["api_codes", "token_codes", "local_codes", "field_codes"] {
            let entries = doc[list].as_array().unwrap();
            assert!(!entries.is_empty(), "{list}");
            for entry in entries {
                assert!(entry["code"].is_string(), "{list}: {entry}");
                let meaning = entry["meaning"].as_str().unwrap_or_default();
                assert!(!meaning.trim().is_empty(), "{list}: {entry}");
            }
        }
        for entry in doc["api_codes"].as_array().unwrap() {
            let status = u16::try_from(entry["status"].as_u64().unwrap()).unwrap();
            assert_eq!(
                entry["exit"].as_u64(),
                Some(u64::from(Exit::from_http(status).code())),
                "{entry}"
            );
        }
        assert_eq!(
            doc["local_codes"].as_array().unwrap().len(),
            ErrorCode::ALL.len()
        );
    }

    #[test]
    fn exactly_one_group_members_carry_required_one_of() {
        let doc = document();
        let mut checked = 0;
        for command in doc["commands"].as_array().unwrap() {
            let arguments = command["arguments"].as_array().unwrap();
            let mut in_required_group: Vec<&Value> = Vec::new();
            for group in command["groups"].as_array().unwrap() {
                if group["rule"] != "exactly_one" {
                    continue;
                }
                for name in group["arguments"].as_array().unwrap() {
                    let arg = arguments.iter().find(|a| a["name"] == *name).unwrap();
                    assert_eq!(arg["required_one_of"], group["arguments"], "{arg}");
                    in_required_group.push(name);
                    checked += 1;
                }
            }
            for arg in arguments {
                if !in_required_group.contains(&&arg["name"]) {
                    assert!(arg.get("required_one_of").is_none(), "{arg}");
                }
            }
        }
        // wi create (--desc, --desc-file), comment add and edit (--text, --text-file),
        // project update (--desc, --clear-desc).
        assert!(checked >= 8, "{checked}");
    }

    /// Every `failures[].code` is described in `api_codes` or `field_codes`, and every code
    /// carrying `failures` is declared by a command and lists them in the document.
    #[test]
    fn every_failure_code_has_a_meaning() {
        let doc = document();
        let declared: Vec<&str> = NOUNS
            .iter()
            .flat_map(|(_, _, metas)| metas.iter())
            .flat_map(|m| m.codes.iter().copied())
            .collect();
        for (code, failures) in FAILURE_CODES {
            assert!(declared.contains(code), "{code} is declared by no command");
            let entry = doc["api_codes"]
                .as_array()
                .unwrap()
                .iter()
                .find(|e| e["code"] == *code)
                .unwrap_or_else(|| panic!("{code} not in api_codes"));
            assert_eq!(entry["failure_codes"], json!(failures), "{code}");
            for failure in *failures {
                assert!(
                    API_CODES.iter().any(|c| c.code == *failure)
                        || FIELD_CODES.iter().any(|(c, _)| c == failure),
                    "{failure} of {code} has no meaning"
                );
            }
        }
        let with_failures = doc["api_codes"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e.get("failure_codes").is_some())
            .count();
        assert_eq!(with_failures, FAILURE_CODES.len());
    }

    fn command_doc<'a>(doc: &'a Value, path: &[&str]) -> &'a Value {
        doc["commands"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["path"] == json!(path))
            .unwrap_or_else(|| panic!("no command {path:?}"))
    }

    fn argument_doc<'a>(command: &'a Value, name: &str) -> &'a Value {
        command["arguments"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["name"] == name)
            .unwrap_or_else(|| panic!("no argument {name} in {}", command["path"]))
    }

    /// rmp #208 AC: the schema lists the new commands and flags with their outputs and codes.
    #[test]
    fn f1_f8_commands_and_flags_are_listed() {
        let doc = document();

        let list = command_doc(&doc, &["wi", "list"]);
        let kind = argument_doc(list, "--kind");
        assert_eq!(
            (&kind["type"], &kind["repeatable"], &kind["required"]),
            (&json!("enum"), &json!(true), &json!(false))
        );
        let kinds: Vec<&str> = kind["values"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v["value"].as_str().unwrap())
            .collect();
        assert_eq!(
            kinds,
            [
                "epic",
                "feature",
                "userstory",
                "task",
                "defect",
                "refactoring",
                "spike",
                "issue"
            ]
        );
        assert!(
            kind["values"][2]["description"]
                .as_str()
                .unwrap()
                .contains("BR-WI-003"),
            "{kind}"
        );
        assert_eq!(argument_doc(list, "--title")["type"], "string");
        let state = argument_doc(list, "--state");
        assert_eq!(state["type"], "enum");
        assert_eq!(state["values"][0]["value"], "open");
        assert_eq!(state["values"][1]["value"], "closed");

        for (noun, code) in [
            ("sprint", "SPR_BULK_REFUSED"),
            ("release", "REL_BULK_REFUSED"),
        ] {
            for verb in ["assign", "unassign"] {
                let command = command_doc(&doc, &[noun, verb]);
                assert_eq!(command["output"], "BulkAssignment", "{noun} {verb}");
                assert_eq!(command["codes"], json!([code]), "{noun} {verb}");
                let wi = argument_doc(command, "--wi");
                assert_eq!(
                    (&wi["required"], &wi["repeatable"], &wi["type"]),
                    (&json!(true), &json!(true), &json!("integer")),
                    "{noun} {verb}"
                );
                let purpose = command["purpose"].as_str().unwrap();
                assert!(purpose.contains("all-or-nothing"), "{purpose}");
                assert!(purpose.contains("every failing item"), "{purpose}");
                assert_eq!(argument_doc(command, "id")["positional"], true);
            }
        }

        let moved = command_doc(&doc, &["board", "move"]);
        assert_eq!(moved["output"], "WorkItemDetail");
        assert_eq!(argument_doc(moved, "--from")["required"], false);
        assert_eq!(argument_doc(moved, "--to")["required"], true);
        for code in ["KBN_SOURCE_AMBIGUOUS", "KBN_CARD_NOT_ON_BOARD"] {
            assert!(
                moved["codes"].as_array().unwrap().contains(&json!(code)),
                "{code}"
            );
        }
        assert!(!moved["purpose"].as_str().unwrap().contains("Prints {}"));
        let list = command_doc(&doc, &["board", "list"]);
        assert!(
            !list["purpose"]
                .as_str()
                .unwrap()
                .contains("only its tag id")
        );
        assert_eq!(
            doc["shapes"]["BoardColumn"]["tag"],
            "Tag|null (null for open and closed)"
        );

        assert!(doc["shapes"]["AuditEntry"]["changes"].is_string());
        assert!(doc["shapes"]["AuditChange"].is_object());
        assert!(doc["shapes"]["BulkAssignment"]["changed"].is_string());

        for path in [["wi", "create"], ["wi", "update"]] {
            let starteddt = argument_doc(command_doc(&doc, &path), "--starteddt");
            assert_eq!(starteddt["value_name"], "DATETIME_MS", "{path:?}");
            assert_eq!(
                starteddt["format"], "YYYY-MM-DDTHH:MM:SS[.sss]Z",
                "{path:?}"
            );
        }
    }

    #[test]
    fn document_lists_every_leaf_with_known_types() {
        let doc = document();
        let commands = doc["commands"].as_array().unwrap();
        assert_eq!(commands.len(), leaves().len());
        for command in commands {
            for arg in command["arguments"].as_array().unwrap() {
                assert!(arg["type"].is_string(), "{arg}");
            }
            assert!(command["purpose"].is_string(), "{command}");
        }
    }
}
