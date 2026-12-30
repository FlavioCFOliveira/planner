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
use crate::cmd::designators::{
    CardLimit, FilterParent, FilterRelease, FilterSprint, FilterTag, FilterUser, Id16, Id32,
    PageLimit, PageOffset, TagArg, UserArg, WipLimit,
};
use crate::exit::Exit;
use crate::limits;
use crate::output::{self, CliError, ErrorCode};

/// What a command declares for `planner schema` beyond its clap definition.
#[derive(Debug, Clone, Copy)]
pub struct Meta {
    /// The verb (last element of the command path).
    pub verb: &'static str,
    /// The output shape on success: a name of the schema's `shapes` table, `Page<Shape>` for
    /// `{"items": [Shape], "total", "limit", "offset"}` (the shape `Page<T>`), or `{}`.
    pub output: &'static str,
    /// What the command sends, which gives it the traits `api`, `body` and `write` (cli.md,
    /// Command codes).
    pub sends: Sends,
    /// The command's own problem `code` values: the business codes of its operation,
    /// `VALIDATION_FAILED` when it sends fields the server validates, and any other code
    /// specific to it; its traits add the rest ([`command_codes`]).
    pub codes: &'static [&'static str],
    /// The `errors[].code` values its own `VALIDATION_FAILED` can carry.
    pub field_codes: &'static [&'static str],
}

/// What a command sends to the server (cli.md, Command codes): its traits `api`, `body` and
/// `write` follow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sends {
    /// Nothing: a local command.
    Nothing,
    /// Requests whose codes the command declares in full: the `auth` commands, whose
    /// credential handling differs.
    Own,
    /// `/api/v1` requests, every one a `GET` (trait `api`).
    Get,
    /// An `/api/v1` request other than `GET`, without a body (traits `api`, `write`).
    Write,
    /// An `/api/v1` request other than `GET`, with a body (traits `api`, `body`, `write`).
    WriteBody,
}

impl Sends {
    /// Trait `api`: the command sends an `/api/v1` request and is not an `auth` command.
    const fn api(self) -> bool {
        matches!(self, Self::Get | Self::Write | Self::WriteBody)
    }

    /// Trait `body`: it sends a request with a body.
    const fn body(self) -> bool {
        matches!(self, Self::WriteBody)
    }

    /// Trait `write`: it sends a request other than `GET`.
    const fn write(self) -> bool {
        matches!(self, Self::Write | Self::WriteBody)
    }

    /// Whether the command uses a credential: the convention `credentials` applies to it.
    const fn credentials(self) -> bool {
        !matches!(self, Self::Nothing)
    }
}

/// The declarations of every noun, keyed by the first element of the command path.
const NOUNS: &[(&str, &[Meta])] = &[
    ("auth", cmd::auth::META),
    ("project", cmd::project::META),
    ("member", cmd::member::META),
    ("wi", cmd::wi::META),
    ("comment", cmd::comment::META),
    ("tag", cmd::tag::META),
    ("sprint", cmd::sprint::META),
    ("release", cmd::release::META),
    ("board", cmd::board::META),
    ("gantt", cmd::gantt::META),
    ("audit", cmd::audit::META),
    ("user", cmd::user::META),
    ("device-id", cmd::device_id::META),
    ("config", cmd::config::META),
];

/// `planner schema`, a command without verbs.
const SCHEMA: Meta = Meta {
    verb: "schema",
    output: "Schema",
    sends: Sends::Nothing,
    codes: &[],
    field_codes: &[],
};

/// Trait `every command` (cli.md, Command codes).
const EVERY_CODES: &[&str] = &["USAGE"];

/// Trait `config`: every command but `schema` opens the configuration file.
const CONFIG_CODES: &[&str] = &["CONFIG_UNREADABLE", "CONFIG_PERMISSIONS", "IO_ERROR"];

/// Trait `api`: every command that sends an `/api/v1` request, except those of `auth`. Local:
/// the server URL, the transport and the credential of the environment; refresh: the token
/// endpoint refusals of a refresh of the stored login token; server: what any `/api/v1`
/// request can be refused with (web-api.md, Status mapping).
const API_CODES_TRAIT: &[&str] = &[
    "SERVER_URL_MISSING",
    "INSECURE_URL",
    "NETWORK",
    "TOKEN_MISSING",
    "TOKEN_INVALID",
    "DEVICE_ID_MISSING",
    "DEVICE_ID_INVALID",
    "REFRESH_INVALID",
    "REFRESH_REUSED",
    "REFRESH_EXPIRED",
    "INVALID_REQUEST",
    "TOKEN_EXPIRED",
    "TOKEN_REVOKED",
    "DEVICE_MISMATCH",
    "HTTPS_REQUIRED",
    "FORBIDDEN",
    "RATE_LIMITED",
    "PROCESSING_TIMEOUT",
    "POOL_EXHAUSTED",
    "INTERNAL",
];

/// Trait `project`: takes `--project` (a project absent or not active, or an entity absent).
const PROJECT_CODES: &[&str] = &["NOT_FOUND"];

/// Trait `body`: sends a request with a body.
const BODY_CODES: &[&str] = &["PAYLOAD_TOO_LARGE", "REQUEST_TIMEOUT"];

/// Trait `write`: sends a request other than `GET`.
const WRITE_CODES: &[&str] = &["RETRY_EXHAUSTED"];

/// Trait `paged`: takes `--limit`, `--offset` or `--order`, which the server checks (FR-PLT-024).
const PAGED_CODES: &[&str] = &["VALIDATION_FAILED"];

/// The field codes of the trait `paged`.
const PAGED_FIELD_CODES: &[&str] = &["MALFORMED", "OUT_OF_RANGE"];

/// Trait `tag`: has a tag filter option (C24): the local `NOT_FOUND` of an id that is no tag's.
const TAG_CODES: &[&str] = &["NOT_FOUND"];

/// Whether `command` takes a paging option. `board wip-limit --limit` is none.
fn is_paged(command: &Command) -> bool {
    command.get_arguments().any(|arg| {
        let id = arg.get_value_parser().type_id();
        id == TypeId::of::<PageLimit>()
            || id == TypeId::of::<CardLimit>()
            || id == TypeId::of::<PageOffset>()
            || arg.get_long() == Some("order")
    })
}

/// The traits of `command` (at `path`, declared by `meta`), each with the codes it adds (cli.md,
/// Command codes): `--project`, the paging and the tag filter options are read from the clap
/// definition; `api`, `body` and `write` from `meta`.
fn traits(
    command: &Command,
    path: &[&str],
    meta: &Meta,
) -> Vec<(&'static str, &'static [&'static str])> {
    let has_long = |names: &[&str]| {
        command
            .get_arguments()
            .any(|a| a.get_long().is_some_and(|long| names.contains(&long)))
    };
    let has_tag = command.get_arguments().any(|a| {
        let id = a.get_value_parser().type_id();
        id == TypeId::of::<FilterTag>()
    });
    let mut out: Vec<(&'static str, &'static [&'static str])> =
        vec![("every command", EVERY_CODES)];
    if path != ["schema"] {
        out.push(("config", CONFIG_CODES));
    }
    if meta.sends.api() {
        out.push(("api", API_CODES_TRAIT));
    }
    if has_long(&["project"]) {
        out.push(("project", PROJECT_CODES));
    }
    if meta.sends.body() {
        out.push(("body", BODY_CODES));
    }
    if meta.sends.write() {
        out.push(("write", WRITE_CODES));
    }
    if is_paged(command) {
        out.push(("paged", PAGED_CODES));
    }
    if has_tag {
        out.push(("tag", TAG_CODES));
    }
    out
}

/// A code catalogue of `planner schema`: `api_codes`, `token_codes` or `local_codes`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Catalogue {
    /// `api_codes`: a problem of an `/api/v1` response.
    Api,
    /// `token_codes`: a refusal of the token endpoint.
    Token,
    /// `local_codes`: a failure the CLI detects itself.
    Local,
}

impl Catalogue {
    /// Every catalogue, with the document member that holds it.
    const ALL: [(Self, &'static str); 3] = [
        (Self::Api, "api_codes"),
        (Self::Token, "token_codes"),
        (Self::Local, "local_codes"),
    ];

    /// Whether the catalogue describes `code`.
    fn describes(self, code: &str) -> bool {
        match self {
            Self::Api => API_CODES.iter().any(|c| c.code == code),
            Self::Token => TOKEN_CODES.iter().any(|c| c.code == code),
            Self::Local => ErrorCode::ALL.iter().any(|c| c.as_str() == code),
        }
    }
}

/// The catalogues whose meaning of `code` the trait `name` produces (FR-CLI-011: a code with
/// several meanings is listed only in the catalogues of the failures the command can meet).
/// `every command`, `config` and `tag` are local (the `tag` `NOT_FOUND` is the id of
/// no tag, never the server's); `project`, `body`, `write` and `paged` are server problems;
/// `api` is each code's every meaning except the token endpoint's `INVALID_REQUEST`, which a
/// refresh, built by the CLI, never meets.
fn trait_catalogues(name: &str, code: &str) -> Vec<Catalogue> {
    let candidates: &[Catalogue] = match (name, code) {
        ("every command" | "config" | "tag", _) => &[Catalogue::Local],
        ("project" | "body" | "write" | "paged", _) | ("api", "INVALID_REQUEST") => {
            &[Catalogue::Api]
        }
        _ => &[Catalogue::Api, Catalogue::Token, Catalogue::Local],
    };
    candidates
        .iter()
        .copied()
        .filter(|c| c.describes(code))
        .collect()
}

/// The catalogue of an own code of a command that `sends`: for the `auth` commands, whose
/// requests are to the token endpoint, its refusal first; for every other command, the server
/// problem first (`user show` `NOT_FOUND` is the server's); a code no remote catalogue
/// describes is local (`config set-server` `INSECURE_URL`).
fn own_catalogue(sends: Sends, code: &str) -> Catalogue {
    let order = if sends == Sends::Own {
        [Catalogue::Token, Catalogue::Api]
    } else {
        [Catalogue::Api, Catalogue::Token]
    };
    order
        .into_iter()
        .find(|c| c.describes(code))
        .unwrap_or(Catalogue::Local)
}

/// Every code `command` (at `path`, declared by `meta`) can produce, with the catalogue that
/// describes the meaning it produces: its own codes, then those of its traits; a code with
/// several meanings appears once per meaning.
fn catalogued_codes(
    command: &Command,
    path: &[&str],
    meta: &Meta,
) -> Vec<(Catalogue, &'static str)> {
    let mut out: Vec<(Catalogue, &'static str)> = meta
        .codes
        .iter()
        .map(|code| (own_catalogue(meta.sends, code), *code))
        .collect();
    for (name, codes) in traits(command, path, meta) {
        for code in codes {
            out.extend(trait_catalogues(name, code).into_iter().map(|c| (c, *code)));
        }
    }
    out.sort_unstable_by_key(|(c, code)| (*code, Catalogue::ALL.iter().position(|(a, _)| a == c)));
    out.dedup();
    out
}

/// The `codes` and `field_codes` of `command` (cli.md, Command codes; C21, FR-CLI-010,
/// FR-CLI-011): its own codes and those of each of its traits, each once, in code order.
fn command_codes(
    command: &Command,
    path: &[&str],
    meta: &Meta,
) -> (Vec<&'static str>, Vec<&'static str>) {
    let mut codes: Vec<&'static str> = catalogued_codes(command, path, meta)
        .into_iter()
        .map(|(_, code)| code)
        .collect();
    codes.dedup();
    let mut fields: Vec<&'static str> = meta.field_codes.to_vec();
    if is_paged(command) {
        fields.extend(PAGED_FIELD_CODES);
    }
    fields.sort_unstable();
    fields.dedup();
    (codes, fields)
}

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
        "The login code was displayed {login-minutes} minutes ago or more; run the login again",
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
        "The refresh credential expired after {refresh-days} days without use; the stored token was removed; run planner auth login",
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

/// The `errors[].code` values of a `VALIDATION_FAILED` problem, with their meanings
/// (web-api.md, Field-error codes).
const FIELD_CODES: &[(&str, &str)] = &[
    (
        "REQUIRED",
        "A required value is missing, or text is empty after trimming; an empty --user of member add; no change given to wi bulk-edit (field changes); the starting configuration of board update, --base (field base, FR-KBN-083)",
    ),
    (
        "TOO_LONG",
        "Longer than the type's maximum (characters, or bytes for long text); a photo file over {photo-mib} MiB",
    ),
    (
        "TOO_SHORT",
        "A search term shorter than {search-term-min} characters after trimming",
    ),
    (
        "MALFORMED",
        "Not of the form the type requires: character set, pattern, colour, e-mail, a value outside its list (kind, state, role, order, place), a value that is not a whole number for an id, a WIP limit, limit or offset, date or date-time format (a starteddt with more than 3 fractional second digits included); for a filter option, a value of no form of its field, such as --sprint current (special values are exact), with value: the value given",
    ),
    (
        "OUT_OF_RANGE",
        "A number outside what is allowed: --limit outside 1 to {page-limit-max} or a negative --offset (value: the value given), or a WIP limit outside 1 to {wip-limit-max}; a date or a date-time whose UTC date is not from {date-first} to {date-last}, with accepted: {from, to}, the first and the last date accepted (FR-PLT-037)",
    ),
    (
        "END_BEFORE_START",
        "An end date earlier than its start date",
    ),
    (
        "REPEATED",
        "An entry given twice in a list (a board reorder: field wiid, which is board reorder --wi; duplicates lists the cards named more than once, ascending), or a Work Item given twice to a bulk operation (field wiids, which is --wi; duplicates lists them)",
    ),
    (
        "NOT_IN_COLUMN",
        "A board reorder names a card that is not in the column (field wiid, which is board reorder --wi), or a board move's --from is a column that does not hold the card (field from, FR-KBN-031); work_items lists the Work Item ids, ascending",
    ),
    (
        "NOT_SETTABLE",
        "The field cannot be set by this operation: board wip-limit on the open or the closed column (field wip_limit, FR-KBN-036), board remove-column and board move-column of one of them (field column, FR-KBN-002)",
    ),
    (
        "OPERATOR_NOT_ALLOWED",
        "A filter option takes no such value: a special value with an option that does not take it (--not-tag None), or None or Any not alone (field: the filter key, such as not[tag]; value: the value given)",
    ),
    (
        "SINGLE_VALUE",
        "A filter option that takes one value was given several: --assignee, --sprint, --release, --parent, --state, --type, --role, --action, --from, --to, --not-sprint, --not-release, --not-parent, --search (field: the filter key)",
    ),
    (
        "LIMIT_EXCEEDED",
        "The filter holds more than {filter-tokens-max} tokens (field filter; each --tag value counts as one, every other option given as one, --search as one) or an option more than {filter-values-max} values (field: its key), or a bulk operation names more than {bulk-items-max} Work Items (field wiids); limit: the limit exceeded",
    ),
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
        "The request could not be read: malformed JSON, an unknown member, or an id in the address that does not parse (wi show abc)",
    ),
    api(
        "VALIDATION_FAILED",
        400,
        None,
        "A field rule refused a value; errors[] gives each field with a field_codes code and its requirement, the Work Item ids as work_items (NOT_IN_COLUMN) or duplicates (REPEATED of a board reorder or of a bulk operation), the refused filter value as value (MALFORMED, OPERATOR_NOT_ALLOWED of a filter option; MALFORMED, OUT_OF_RANGE of a paging option) and the limit exceeded as limit (LIMIT_EXCEEDED: {filter-tokens-max} tokens, {filter-values-max} values, {bulk-items-max} Work Items), and the dates accepted as accepted, {from, to} (OUT_OF_RANGE of a date or a date-time)",
    ),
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
        "The caller's project role does not permit the operation, or the caller holds no role in the project (requirement FR-ACC-024, with caller_role: viewer, member, owner or null for no role, and required_role: the least role that permits it); without that requirement and those members: the acting user is deactivated, or the operation is not open to a token",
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
        "The project does not exist or is not active, or the entity does not exist (a project where the caller holds no role is FORBIDDEN, not NOT_FOUND); for member add, set-role and remove: requirement FR-ACC-023 with user_id, no user has that user id; requirement FR-CLI-019, --user given as an e-mail address that no active user has (run planner member search); without requirement, the user is not a member of the project. For wi assign --user and --assignee of wi create and wi bulk-edit: requirement FR-WI-031 with user_id, no user has that user id; for a filter option of wi list, board show and board cards: requirement FR-VIEW-045 with filter_value {field, value}, no user, Sprint, Release, Work Item or tag has that value; requirement FR-CLI-019 for an assignee given as an e-mail address that no active user has (run planner member list to list the members with their user ids). For a tag: with missing_tags, the values given that name no tag, requirement FR-WI-039 for wi create --tag (nothing is created) and FR-TAG-021 elsewhere (run planner tag list). In refused of a bulk operation: that Work Item does not exist, or a tag was deleted or renamed meanwhile",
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
        "The server is busy (database conflicts persisted after its retries); nothing was changed, except as bulk_progress says when a bulk operation had begun; retry after Retry-After",
    ),
    api(
        "POOL_EXHAUSTED",
        503,
        None,
        "The server is busy (no database connection within 2 s); nothing was changed, except as bulk_progress says when a bulk operation had begun; retry after Retry-After",
    ),
    api(
        "INTERNAL",
        500,
        None,
        "A server defect; retry, and report the problem's request_id if it happens again; with bulk_progress, a bulk operation had begun: see the convention bulk",
    ),
    // Declared by commands.
    api(
        "REFERENCE_NOT_FOUND",
        422,
        None,
        "An entity the request refers to by id (a parent, Sprint or Release, or a board's tag deleted at the same moment) does not exist; for wi bulk-edit: requirement FR-VIEW-102 with missing_reference {field, value}, the field and the id given; nothing changed",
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
        Some("BR-CLS-001"),
        "The Work Item has open children; open_children lists their ids, ascending; close them first",
    ),
    api(
        "CLS_BLOCKED_BY_OPEN_ISSUE",
        409,
        Some("BR-CLS-002"),
        "The Work Item is blocked by open Issues; blocking_issues lists their ids, ascending; close them or remove the blocking links (wi unblock) first",
    ),
    api(
        "CLS_PARENT_CLOSED",
        409,
        Some("FR-CLS-002"),
        "The parent is closed: a Work Item cannot be created under, or reopened under, a closed parent (wi create, wi reopen, a board move out of closed); parent is the closed parent's id",
    ),
    api(
        "CLS_BLOCKS_CLOSED_ITEM",
        409,
        Some("FR-CLS-003"),
        "An Issue that blocks a closed Work Item cannot be created or reopened; on a reopen closed_items lists the ids of the closed Work Items it blocks, ascending; remove those blocking links (wi unblock) first",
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
        "The parent of an open Work Item cannot be set to a closed Work Item (wi update --parent); parent is the closed Work Item's id",
    ),
    api(
        "CLS_REOPEN_FROZEN",
        409,
        Some("FR-CLS-006"),
        "The Work Item is assigned to a closed Sprint or a released Release, so it cannot be reopened; closed_sprint is the closed Sprint's id and released_release the released Release's id, each null when it does not apply",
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
        "A Work Item of this kind cannot have a parent of that kind; child_kind names the child's kind and allowed_parent_kinds the kinds allowed as its parent ([] when it never has one). Allowed parent > child: epic > feature > userstory > task; defect, refactoring, spike > task; epic, issue, defect, refactoring and spike never have a parent",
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
        "WI_ASSIGNEE_INELIGIBLE",
        409,
        Some("FR-WI-030"),
        "Only a user who holds the owner or member role in the project can be assigned; user_id is the user given, who is a viewer, not a member, deactivated or an administrator without a role; nothing changed; choose another user (planner member list shows the roles), or leave the Work Item unassigned",
    ),
    api(
        "WI_DELETE_FROZEN",
        409,
        Some("FR-WI-024"),
        "The Work Item is assigned to a closed Sprint or a released Release, so it cannot be deleted; closed_sprint is the closed Sprint's id and released_release the released Release's id, each null when it does not apply",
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
        "Another Sprint of the project is already active; active_sprint is its id; close it first",
    ),
    api(
        "SPR_OPEN_ITEMS",
        409,
        Some("FR-SPR-009"),
        "The Sprint has open Work Items; open_items lists their ids, ascending; close them, or move them to another Sprint (planner sprint assign <other-id> --project <p> --wi <id> ...) or out of this one (planner sprint unassign <this-id> --project <p> --wi <id> ...) first",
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
        "The Sprint is closed, so Work Items cannot be assigned to it, removed from it or moved out of it; a planned or active Sprint accepts open and closed Work Items (FR-SPR-019). closed_sprint is the id of the Work Item's current Sprint when that Sprint is closed (a removal, or a move out of it), null for an assignment to a closed Sprint",
    ),
    api(
        "SPR_HAS_ITEMS",
        409,
        Some("FR-SPR-021"),
        "The Sprint has Work Items assigned, so it cannot be deleted; assigned_items lists the ids of every Work Item assigned to it, open and closed, ascending; unassign them first (planner sprint unassign <id> --project <p> --wi <id> ...)",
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
        "SPR_NOT_ASSIGNED",
        409,
        Some("FR-SPR-026"),
        "sprint unassign, in refused only: the Work Item is assigned to another Sprint, which detail names; one with no Sprint is accepted unchanged",
    ),
    api(
        "REL_OPEN_ITEMS",
        409,
        Some("FR-REL-005"),
        "The Release has open Work Items, so it cannot be released; open_items lists their ids, ascending; close them, or move them to another Release (planner release assign <other-id> --project <p> --wi <id> ...) or out of this one (planner release unassign <this-id> --project <p> --wi <id> ...) first",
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
        "The Release is released, so Work Items cannot be assigned to it, removed from it or moved out of it; released_release is the id of the Work Item's current Release when that Release is released (a removal, or a move out of it), null for an assignment to a released Release",
    ),
    api(
        "REL_HAS_ITEMS",
        409,
        Some("FR-REL-016"),
        "The Release has Work Items assigned, so it cannot be deleted; assigned_items lists the ids of every Work Item assigned to it, open and closed, ascending; unassign them first (planner release unassign <id> --project <p> --wi <id> ...)",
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
        "REL_NOT_ASSIGNED",
        409,
        Some("FR-REL-023"),
        "release unassign, in refused only: the Work Item is assigned to another Release, which detail names; one with no Release is accepted unchanged",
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
        "TAG_NAME_CONFLICT",
        409,
        None,
        "A Work Item has at most one tag of each name, simple or scoped, whatever the value. wi create: requirement FR-TAG-017, two tags to apply have the same name; conflicting_tags lists the written form of each; nothing is created. wi bulk-edit: the same for two tags to add, and nothing changes. tag update: requirement FR-TAG-018, with the new name a Work Item would have two tags of that name; conflicting_items lists the ids of every such Work Item, open and closed, ascending; nothing changes: remove one of the two tags from each first",
    ),
    api(
        "KBN_BOARD_CHANGED",
        409,
        Some("FR-KBN-068"),
        "board update: the board's name, its tag columns or their order are no longer those of --base, because someone changed them meanwhile; nothing changed; run planner board show, decide again from what it shows, then retry with its base (the same columns with the new base undo that change)",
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
        "A board can have at most {board-tag-columns-max} tag columns",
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
        "ACC_ALREADY_MEMBER",
        409,
        Some("FR-ACC-025"),
        "The user already holds a role in the project, whatever the role requested; current_role is that role (owner, member or viewer); nothing changed; to change it, run planner member set-role",
    ),
    api(
        "ACC_LAST_OWNER",
        409,
        Some("FR-ACC-014"),
        "A project must keep at least one owner; make another member an owner first",
    ),
    api(
        "ACC_USER_DEACTIVATED",
        409,
        Some("FR-ACC-022"),
        "The user is deactivated and cannot be given a role",
    ),
    api(
        "ACC_USER_AMBIGUOUS",
        409,
        Some("FR-CLI-020"),
        "--user or --assignee is an e-mail address that more than one active user has (letter case ignored); matching_users lists their user ids, ascending; nothing changed; retry with one of the ids",
    ),
    api(
        "IDN_NO_PHOTO",
        404,
        Some("FR-IDN-032"),
        "The user exists but has no photo; no file is written. A user who does not exist is NOT_FOUND",
    ),
];

/// The `refused[].code` values of the bulk operations: the refusals of one Work Item that the
/// command can give (FR-VIEW-105, FR-CLI-011), each described in `api_codes`. Those that name what
/// changed while the operation ran are here too: a tag or a Sprint deleted, a role lost.
const REFUSED_CODES: &[(&[&str], &[&str])] = &[
    (
        &["wi", "bulk-edit"],
        &[
            "CLS_BLOCKED_BY_OPEN_ISSUE",
            "CLS_BLOCKS_CLOSED_ITEM",
            "CLS_NEW_PARENT_CLOSED",
            "CLS_OPEN_CHILDREN",
            "CLS_PARENT_CLOSED",
            "CLS_REOPEN_FROZEN",
            "FORBIDDEN",
            "KBN_POSITION_EXHAUSTED",
            "NOT_FOUND",
            "REFERENCE_NOT_FOUND",
            "REL_ASSIGNMENT_FROZEN",
            "REL_KIND_NOT_ALLOWED",
            "SPR_ASSIGNMENT_FROZEN",
            "SPR_KIND_NOT_ALLOWED",
            "TAG_NAME_CONFLICT",
            "WI_ASSIGNEE_INELIGIBLE",
            "WI_PARENT_NOT_ALLOWED",
        ],
    ),
    (
        &["sprint", "assign"],
        &[
            "FORBIDDEN",
            "NOT_FOUND",
            "REFERENCE_NOT_FOUND",
            "SPR_ASSIGNMENT_FROZEN",
            "SPR_KIND_NOT_ALLOWED",
        ],
    ),
    (
        &["sprint", "unassign"],
        &[
            "FORBIDDEN",
            "NOT_FOUND",
            "SPR_ASSIGNMENT_FROZEN",
            "SPR_NOT_ASSIGNED",
        ],
    ),
    (
        &["release", "assign"],
        &[
            "FORBIDDEN",
            "NOT_FOUND",
            "REFERENCE_NOT_FOUND",
            "REL_ASSIGNMENT_FROZEN",
            "REL_KIND_NOT_ALLOWED",
        ],
    ),
    (
        &["release", "unassign"],
        &[
            "FORBIDDEN",
            "NOT_FOUND",
            "REL_ASSIGNMENT_FROZEN",
            "REL_NOT_ASSIGNED",
        ],
    ),
];

/// The `refused[].code` values of the command at `path`; none for a command that is no bulk
/// operation.
fn refused_codes(path: &[&str]) -> &'static [&'static str] {
    REFUSED_CODES
        .iter()
        .find(|(command, _)| *command == path)
        .map_or(&[], |(_, codes)| codes)
}

/// The `Meta` of the command at `path`.
fn meta(path: &[&str]) -> Option<&'static Meta> {
    match path {
        ["schema"] => Some(&SCHEMA),
        [noun, verb] => NOUNS
            .iter()
            .find(|(n, _)| n == noun)
            .and_then(|(_, metas)| metas.iter().find(|m| m.verb == *verb)),
        _ => None,
    }
}

/// The commands that send an `/api/v1` request, `<noun> <verb>`.
#[cfg(test)]
pub fn api_commands() -> Vec<String> {
    NOUNS
        .iter()
        .flat_map(|(noun, metas)| metas.iter().map(move |meta| (noun, meta)))
        .filter(|(_, meta)| meta.sends.api())
        .map(|(noun, meta)| format!("{noun} {}", meta.verb))
        .collect()
}

/// The whole `planner schema` document.
#[must_use]
pub fn document() -> Value {
    let mut root = Cli::command();
    root.build();
    let mut commands = Vec::new();
    collect(&root, &mut Vec::new(), &mut commands);
    let mut document = json!({
        "name": "planner",
        "version": env!("CARGO_PKG_VERSION"),
        "conventions": conventions(),
        "exit_codes": exit_codes(),
        "api_codes": api_codes(),
        "token_codes": token_codes(),
        "local_codes": local_codes(),
        "field_codes": field_codes(),
        "shapes": shapes(),
        "commands": commands,
    });
    limits::fill_json(&mut document);
    document
}

/// The document for `planner schema [<group> [<subcommand>]]` (cli.md, Help and schema;
/// FR-CLI-009…012): whole without a group; otherwise only the selected commands, with only
/// the codes, shapes and conventions that apply to them.
///
/// Errors: a group that does not exist, or a subcommand that does not exist in the group (a
/// group without subcommands included): `USAGE`, exit 2, whose `detail` lists the valid
/// command groups or the valid subcommands of the group (cli.md, Usage failures).
pub fn select(group: Option<&str>, subcommand: Option<&str>) -> Result<Value, CliError> {
    let Some(group) = group else {
        return Ok(document());
    };
    let mut root = Cli::command();
    root.build();
    let mut args = vec!["schema".to_owned(), group.to_owned()];
    args.extend(subcommand.map(str::to_owned));
    let usage = |sentence: String| {
        CliError::new(
            ErrorCode::Usage,
            output::usage_failure_detail(&sentence, &root, &args),
        )
    };
    let Some(found) = output::visible_subcommands(&root).find(|g| g.get_name() == group) else {
        return Err(usage(format!(
            "command group '{group}' does not exist; valid command groups: {}",
            output::subcommand_names(&root).join(", ")
        )));
    };
    let names = output::subcommand_names(found);
    let selected: Vec<Vec<&str>> = match subcommand {
        // A group without subcommands (`schema`) is itself the command (`planner schema schema`).
        None if names.is_empty() => vec![vec![group]],
        Some(sub) if names.is_empty() && sub == group => vec![vec![group]],
        None => names.iter().map(|sub| vec![group, *sub]).collect(),
        Some(sub) if names.contains(&sub) => vec![vec![group, sub]],
        Some(sub) => {
            let valid = if names.is_empty() {
                "none".to_owned()
            } else {
                names.join(", ")
            };
            return Err(usage(format!(
                "subcommand '{sub}' does not exist in command group {group}; valid subcommands \
                 of {group}: {valid}"
            )));
        }
    };
    Ok(reduce(document(), &selected))
}

/// `document` reduced to the commands at `selected` paths (cli.md, Help and schema, the table
/// of kept members).
fn reduce(mut document: Value, selected: &[Vec<&str>]) -> Value {
    let commands: Vec<Value> = document["commands"].as_array().map_or_default(|all| {
        all.iter()
            .filter(|c| selected.iter().any(|path| c["path"] == json!(path)))
            .cloned()
            .collect()
    });
    let credentials = commands.iter().any(|c| {
        let path: Vec<&str> = c["path"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        meta(&path).is_some_and(|m| m.sends.credentials())
    });

    // Codes: in each catalogue, the meanings the selected commands produce (FR-CLI-011: the
    // local `NOT_FOUND` of a tag argument only for a command with one, the token endpoint's
    // `INVALID_REQUEST` only for `auth login` and `auth setup-token`), plus, in `api_codes`,
    // the codes of the Work Items that they can refuse; the field codes: their `field_codes`
    // (cli.md, Help and schema).
    let mut root = Cli::command();
    root.build();
    let mut kept: Vec<(Catalogue, &'static str)> = Vec::new();
    let mut kept_fields: Vec<String> = Vec::new();
    for command in &commands {
        let path: Vec<&str> = command["path"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        if let (Some(clap_command), Some(meta)) = (command_at(&root, &path), meta(&path)) {
            kept.extend(catalogued_codes(clap_command, &path, meta));
        }
        kept.extend(
            refused_codes(&path)
                .iter()
                .map(|code| (Catalogue::Api, *code)),
        );
        kept_fields.extend(
            command["field_codes"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_owned),
        );
    }
    for (catalogue, list) in Catalogue::ALL {
        if let Some(entries) = document[list].as_array_mut() {
            entries.retain(|e| {
                e["code"]
                    .as_str()
                    .is_some_and(|code| kept.iter().any(|(c, k)| *c == catalogue && *k == code))
            });
        }
    }
    if let Some(entries) = document["field_codes"].as_array_mut() {
        entries.retain(|e| {
            e["code"]
                .as_str()
                .is_some_and(|code| kept_fields.iter().any(|k| k == code))
        });
    }

    // Shapes: the outputs and every shape they name, transitively.
    let all_shapes = document["shapes"].as_object().cloned().unwrap_or_default();
    let mut kept: Vec<String> = Vec::new();
    let mut pending: Vec<String> = Vec::new();
    for command in &commands {
        if let Some(output) = command["output"].as_str() {
            pending.extend(shape_names_in(output, &all_shapes));
        }
    }
    while let Some(name) = pending.pop() {
        if kept.contains(&name) {
            continue;
        }
        if let Some(shape) = all_shapes.get(&name) {
            pending.extend(shape_names_in(&shape.to_string(), &all_shapes));
        }
        kept.push(name);
    }
    let shapes: Map<String, Value> = all_shapes
        .iter()
        .filter(|(name, _)| kept.contains(name))
        .map(|(name, shape)| (name.clone(), shape.clone()))
        .collect();

    let conventions = kept_conventions(&document["conventions"], &commands, &shapes, credentials);
    if let Value::Object(members) = &mut document {
        members.insert("commands".into(), Value::Array(commands));
        members.insert("shapes".into(), Value::Object(shapes));
        members.insert("conventions".into(), conventions);
        if members["field_codes"].as_array().is_none_or(Vec::is_empty) {
            members.remove("field_codes");
        }
    }
    document
}

/// The subcommand of `root` at `path`.
fn command_at<'a>(root: &'a Command, path: &[&str]) -> Option<&'a Command> {
    path.iter()
        .try_fold(root, |command, name| command.find_subcommand(name))
}

/// The key of the one shape of every paged list, in the `shapes` table (FR-CLI-022).
const PAGE_SHAPE: &str = "Page<T>";

/// The shape names `text` mentions: every word that is a key, and `Page<T>` for a page of any
/// shape (`Page<Card>`).
fn shape_names_in(text: &str, shapes: &Map<String, Value>) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    if text.contains("Page<") && shapes.contains_key(PAGE_SHAPE) {
        names.push(PAGE_SHAPE.to_owned());
    }
    for word in text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')) {
        if !word.is_empty() && shapes.contains_key(word) && !names.iter().any(|n| n == word) {
            names.push(word.to_owned());
        }
    }
    names
}

/// The conventions that apply to `commands` and the kept `shapes` (cli.md, Help and schema).
fn kept_conventions(
    all: &Value,
    commands: &[Value],
    shapes: &Map<String, Value>,
    credentials: bool,
) -> Value {
    let arguments = || {
        commands
            .iter()
            .flat_map(|c| c["arguments"].as_array().into_iter().flatten())
    };
    let shape_words: Vec<String> = shapes
        .values()
        .flat_map(|shape| {
            shape
                .as_object()
                .into_iter()
                .flat_map(|members| members.values())
                .filter_map(Value::as_str)
                .flat_map(|text| {
                    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                        .map(str::to_owned)
                        .collect::<Vec<_>>()
                })
                .collect::<Vec<_>>()
        })
        .collect();
    let keep = |name: &str| -> bool {
        match name {
            "invocation" | "stdout" | "stderr" | "codes" => true,
            "groups" => commands
                .iter()
                .any(|c| c["groups"].as_array().is_some_and(|g| !g.is_empty())),
            "pagination" => {
                commands
                    .iter()
                    .any(|c| c["output"].as_str().is_some_and(|o| o.starts_with("Page<")))
                    || arguments().any(|a| a["name"] == "--offset")
            }
            "patch" => commands.iter().any(|c| {
                let verb = c["path"].as_array().and_then(|p| p.last());
                verb == Some(&json!("update")) || verb == Some(&json!("bulk-edit"))
            }),
            "bulk" => shapes.contains_key("BulkResult"),
            "text_files" => {
                arguments().any(|a| a["name"].as_str().is_some_and(|n| n.ends_with("-file")))
            }
            "dates" => {
                arguments().any(|a| {
                    matches!(
                        a["value_name"].as_str(),
                        Some("DATE" | "DATETIME" | "DATETIME_MS")
                    )
                }) || shape_words
                    .iter()
                    .any(|w| matches!(w.as_str(), "date" | "datetime" | "datetime_ms"))
            }
            "users" => {
                arguments().any(|a| {
                    matches!(
                        a["name"].as_str(),
                        Some("--user" | "--assignee" | "--not-assignee" | "--or-assignee")
                    )
                }) || shapes.contains_key("User")
            }
            "tags" => arguments().any(|a| a["type"] == "TAG"),
            "filter" => {
                arguments().any(|a| a.get("special_values").is_some() || a["name"] == "--search")
            }
            "credentials" => credentials,
            _ => false,
        }
    };
    let kept: Map<String, Value> = all
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(name, _)| keep(name))
        .map(|(name, text)| (name.clone(), text.clone()))
        .collect();
    Value::Object(kept)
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

/// The subcommands of `command` other than clap's generated `help` and hidden ones.
fn visible_subcommands(command: &Command) -> impl Iterator<Item = &Command> {
    output::visible_subcommands(command)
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
    let meta = meta(path);
    debug_assert!(meta.is_some(), "no schema Meta for {path:?}");
    let arguments: Vec<Value> = visible_arguments(command)
        .map(|arg| argument(command, arg))
        .collect();
    let (codes, field_codes) =
        meta.map_or_else(Default::default, |m| command_codes(command, path, m));
    let mut out = json!({
        "path": path,
        "purpose": command
            .get_long_about()
            .or_else(|| command.get_about())
            .map(ToString::to_string),
        "arguments": arguments,
        "groups": groups(command),
        "output": meta.map(|m| m.output),
        "codes": codes,
        "field_codes": field_codes,
    });
    let refused = refused_codes(path);
    if let (false, Value::Object(members)) = (refused.is_empty(), &mut out) {
        members.insert("refused_codes".into(), json!(refused));
    }
    out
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
        if let Some(max) = max {
            out.insert("maximum".into(), json!(max));
        }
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
    if let Some((filter_type, specials)) = filter_option(arg) {
        if kind == "enum" {
            let allowed: Vec<String> = arg
                .get_possible_values()
                .iter()
                .filter(|v| !v.is_hide_set())
                .map(|v| v.get_name().to_owned())
                .collect();
            out.insert("allowed_values".into(), json!(allowed));
        }
        out.insert("type".into(), json!(filter_type));
        out.insert("special_values".into(), json!(specials));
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

/// The filter options (C24; cli.md, Filter options): by long name, the schema type.
const FILTER_OPTIONS: &[(&str, &str)] = &[
    ("assignee", "USER"),
    ("not-assignee", "USER"),
    ("or-assignee", "USER"),
    ("tag", "TAG"),
    ("not-tag", "TAG"),
    ("or-tag", "TAG"),
    ("sprint", "SPRINT"),
    ("not-sprint", "SPRINT"),
    ("release", "RELEASE"),
    ("not-release", "RELEASE"),
    ("kind", "KIND"),
    ("not-kind", "KIND"),
    ("or-kind", "KIND"),
    ("parent", "PARENT"),
    ("not-parent", "PARENT"),
    ("state", "STATE"),
    ("type", "TYPE"),
    ("role", "ROLE"),
    ("action", "ACTION"),
    ("from", "DATE"),
    ("to", "DATE"),
    ("search", "TEXT"),
];

/// The special values that the filter option `long` takes, exact (LA36).
fn special_values(long: &str) -> &'static [&'static str] {
    let (op, field) = ["not", "or"]
        .into_iter()
        .find_map(|op| Some((op, long.strip_prefix(op)?.strip_prefix('-')?)))
        .unwrap_or(("eq", long));
    planner_api_types::limits::filter_special_values(field, op)
}

/// The schema type and special values of `arg` when it is a filter option: the options of
/// [`FILTER_OPTIONS`] whose value is a filter value (repeatable), never the `--assignee` of
/// `wi create`, the `--tag` of `wi tag` or `wi create`, the `--sprint` of `gantt show` or the
/// `--role` of `member add`.
fn filter_option(arg: &Arg) -> Option<(&'static str, &'static [&'static str])> {
    let long = arg.get_long()?;
    let id = arg.get_value_parser().type_id();
    let filter_value = id == TypeId::of::<FilterUser>()
        || id == TypeId::of::<FilterTag>()
        || id == TypeId::of::<FilterSprint>()
        || id == TypeId::of::<FilterRelease>()
        || id == TypeId::of::<FilterParent>();
    let repeatable_enum_or_text = matches!(arg.get_action(), ArgAction::Append)
        && matches!(
            long,
            "kind"
                | "not-kind"
                | "or-kind"
                | "state"
                | "type"
                | "role"
                | "action"
                | "from"
                | "to"
                | "search"
        );
    if !(filter_value || repeatable_enum_or_text) {
        return None;
    }
    FILTER_OPTIONS
        .iter()
        .find(|(name, _)| *name == long)
        .map(|(_, kind)| (*kind, special_values(long)))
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
/// there is none. The paging options have the server's defaults, since the CLI sends only those
/// given (cli.md, Command map).
fn default_of(arg: &Arg, kind: &str) -> Value {
    if kind == "flag" {
        return Value::Null;
    }
    let id = arg.get_value_parser().type_id();
    if id == TypeId::of::<PageLimit>() {
        return json!(planner_api_types::limits::PAGE_LIMIT_DEFAULT);
    }
    if id == TypeId::of::<CardLimit>() {
        return json!(planner_api_types::limits::CARD_LIMIT_DEFAULT);
    }
    if id == TypeId::of::<PageOffset>() {
        return json!(0);
    }
    if arg.get_long() == Some("order") {
        return json!(planner_api_types::limits::ORDERS[0]);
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

/// The schema type of an argument's value, and the range of an integer: its minimum and, when it
/// has one, its maximum.
fn value_type(arg: &Arg) -> (&'static str, Option<(u64, Option<u64>)>) {
    if matches!(arg.get_action(), ArgAction::SetTrue) {
        return ("flag", None);
    }
    if !arg.get_possible_values().is_empty() {
        return ("enum", None);
    }
    let id = arg.get_value_parser().type_id();
    if id == TypeId::of::<WipLimit>() {
        (
            "integer",
            Some((1, Some(u64::from(planner_api_types::limits::WIP_LIMIT_MAX)))),
        )
    } else if id == TypeId::of::<Id16>() {
        ("integer", Some((0, Some(u64::from(u16::MAX)))))
    } else if id == TypeId::of::<Id32>() {
        ("integer", Some((0, Some(u64::from(u32::MAX)))))
    } else if id == TypeId::of::<String>() {
        ("string", None)
    } else if id == TypeId::of::<PathBuf>() {
        ("path", None)
    } else if id == TypeId::of::<PageLimit>() || id == TypeId::of::<CardLimit>() {
        (
            "integer",
            Some((
                1,
                Some(u64::from(planner_api_types::limits::PAGE_LIMIT_MAX)),
            )),
        )
    } else if id == TypeId::of::<PageOffset>() {
        // web-api.md W3: `--offset` has no upper limit.
        ("integer", Some((0, None)))
    } else if id == TypeId::of::<TagArg>() {
        // cli.md, Help and schema: a tag id or its written form (C17).
        ("TAG", None)
    } else if id == TypeId::of::<UserArg>() {
        // A user id or an e-mail address (C18).
        ("string", None)
    } else if id == TypeId::of::<FilterUser>() {
        // C24: a user id, an e-mail address or a special value.
        ("USER", None)
    } else if id == TypeId::of::<FilterTag>() {
        // C24: a tag id or written form, or a special value.
        ("TAG", None)
    } else if id == TypeId::of::<FilterSprint>() {
        ("SPRINT", None)
    } else if id == TypeId::of::<FilterRelease>() {
        ("RELEASE", None)
    } else if id == TypeId::of::<FilterParent>() {
        ("PARENT", None)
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

/// The extension members of a server problem, in the order the server sends them
/// (web-api.md Errors, W16; `planner_api_types::problem::Problem`): `errors` and the members
/// that each sit on their own problem only.
const PROBLEM_EXTENSIONS: &[&str] = &[
    "errors",
    "columns",
    "child_kind",
    "allowed_parent_kinds",
    "open_children",
    "blocking_issues",
    "matching_users",
    "open_items",
    "active_sprint",
    "parent",
    "closed_items",
    "closed_sprint",
    "released_release",
    "assigned_items",
    "current_role",
    "caller_role",
    "required_role",
    "user_id",
    "filter_value",
    "missing_reference",
    "missing_tags",
    "conflicting_tags",
    "conflicting_items",
    "bulk_progress",
];

/// The members an `errors[]` entry can carry besides `field`, `code` and `requirement`
/// (web-api.md Errors; `planner_api_types::problem::ProblemFieldError`): `value` on the
/// filter's `MALFORMED` and `OPERATOR_NOT_ALLOWED` entries, `limit` on `LIMIT_EXCEEDED`, `accepted`
/// on `OUT_OF_RANGE` of a date
/// (cli.md, Local validation; rmp #223).
const FIELD_ERROR_EXTENSIONS: &[&str] = &["work_items", "duplicates", "value", "limit", "accepted"];

/// The convention `stderr`: the failure object, naming every extension member of a server
/// problem from [`PROBLEM_EXTENSIONS`] and [`FIELD_ERROR_EXTENSIONS`].
fn stderr_convention() -> String {
    let entries = match FIELD_ERROR_EXTENSIONS {
        [rest @ .., last] if !rest.is_empty() => format!("{} or {last}", rest.join(", ")),
        members => members.join(", "),
    };
    let others = PROBLEM_EXTENSIONS
        .iter()
        .filter(|m| **m != "errors")
        .copied()
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "on failure, exactly one JSON object, the failure object: exit (the process exit code) \
         always; status (an HTTP status) only when a WEB API response caused the failure. A \
         server problem keeps its members in their order ({{title, status, detail, code, \
         requirement, request_id, ...}}) with its extension members (errors, whose entries can \
         carry {entries}; {others}; each named in the meaning of its code in \
         api_codes) and exit appended; its detail is replaced only for an authentication \
         failure (it names the command to run), for a user e-mail address that matches no active \
         user (it names planner member search or planner member list), for a tag that does not \
         exist (it names planner tag list) and for a board update without --base or over a board \
         that changed (it names planner board show). A local failure is {{title, \
         detail, code, exit}} with a code of local_codes and no status; a usage failure's \
         detail names the most specific --help and, for a command group or subcommand that \
         does not exist, the valid names, and, for a positional argument given as an option, \
         the correct form to run; a server certificate the CLI cannot verify is the local \
         NETWORK whose detail names Private CA in planner --help. A bulk operation that refused a \
         Work Item is the local WORK_ITEMS_REFUSED (exit 9), {{title, detail, code, exit}} with \
         every member of its result, a BulkResult. One exception: auth login \
         and auth setup-token first write one line {{event: login_url, url, browser_opened}}, \
         then a failure adds its problem as a second line"
    )
}

/// How to read the document and the CLI's output.
fn conventions() -> Value {
    json!({
        "invocation": "planner <group> <subcommand> [arguments]; planner schema [<group> [<subcommand>]] (the whole document, one command group, or one command); planner --version; planner <group> [<subcommand>] --help",
        "stdout": "on success, exactly one JSON value: the API response body unchanged ({} for an empty body)",
        "stderr": stderr_convention(),
        "codes": "a command's codes lists every problem code it can produce, and its field_codes every errors[].code its VALIDATION_FAILED can carry; api_codes, token_codes and local_codes give each code's meaning, status and exit code (a code with several meanings, such as NOT_FOUND, TOKEN_INVALID, TOKEN_REVOKED, DEVICE_MISMATCH or INVALID_REQUEST, is in each catalogue that has one of them; planner schema <group> [<subcommand>] keeps in each catalogue only the meanings its commands can produce), and field_codes each field code's meaning",
        "groups": "a command's groups constrain its arguments: exactly_one means exactly one argument of the group must be given, at_most_one that at most one may be; each argument of an exactly_one group also carries required_one_of, the arguments of its group",
        "pagination": "a Page<T> is {items: [T], total, limit, offset}; total counts every element of the list under its filter, whatever the page; limit and offset are the values applied; the number of pages is total / limit rounded up; for the next page pass --offset = offset + limit while that is below total; an --offset at or beyond total gives no items and is not an error; --limit is 1 to {page-limit-max} (default {page-limit-default}), --offset at least 0 (default 0); an element created or deleted between two calls can appear twice or not at all; for board cards the default --limit is {card-limit-default}; board show prints the first {card-limit-default} cards of each column, board cards --column <ID> --offset {card-limit-default} the following ones",
        "bulk": "wi bulk-edit, and its short forms sprint assign, sprint unassign, release assign and release unassign, change up to {bulk-items-max} Work Items one by one: one that is refused does not stop the others, and a change that sets what is already so is accepted. Exit 0, the BulkResult on stdout: every Work Item was accepted. Exit 9, the failure object WORK_ITEMS_REFUSED on stderr with the members of BulkResult: at least one was refused; outcome some: those in changed stay changed; outcome none: nothing changed. The code of each entry of refused is one of the command's refused_codes, described in api_codes, whose status and exit are those of the command on one Work Item. Any refusal of the whole operation has its own code and exit, and nothing changed. A failure of the server in the middle (exit 7) carries bulk_progress: changed, unchanged, replaced_tags and refused so far, failed (the Work Item at which it failed: read it, since its change may have been made) and not_reached (unchanged). When the server gives no answer (exit 7), detail says that it is not known whether the changes were applied. Running it again with the same Work Items is safe: what is already so is accepted",
        "patch": "on update commands and on wi bulk-edit an omitted option leaves the field unchanged; --clear-<field> sets it to null",
        "text_files": "--<field>-file <PATH> reads the text from a file; - reads stdin",
        "dates": "dates YYYY-MM-DD and date-times YYYY-MM-DDTHH:MM:SSZ, UTC; the Work Item starteddt and closeddt and the audit createddt are printed with milliseconds, YYYY-MM-DDTHH:MM:SS.sssZ (always 3 digits), and a DATETIME_MS argument takes 0 to 3 fractional digits (YYYY-MM-DDTHH:MM:SS[.sss]Z); its seconds and its Z may be left out; every date is from {date-first} to {date-last}, in UTC",
        "users": "users are designated by their numeric user id, in output and in every argument, except --user of member add, member set-role, member remove and wi assign, --assignee of wi create and wi bulk-edit, and the assignee filter options (--assignee, --not-assignee, --or-assignee) of wi list, board show and board cards, which take a user id (digits only) or the user's e-mail address, compared ignoring letter case among active users (the filter options also take None, Any and Me, exact): no match is NOT_FOUND (for a membership verb run planner member search to find the id; for an assignee run planner member list), several are ACC_USER_AMBIGUOUS with matching_users",
        "filter": "wi list, board show and board cards take the filter options: --<field> is \"is\", --not-<field> \"is not one of\", --or-<field> \"is one of\", for the fields assignee, tag, sprint, release, kind, parent (and --state on wi list), plus --search, the free text matched in the title ignoring letter case (#<id> selects that Work Item); each option is repeatable and sends one value per occurrence; options of different keys and the free text combine with AND; a repeated --tag means every tag given; at most {filter-tokens-max} tokens (each --tag value one token) and {filter-values-max} values per option; special_values ({filter-special-values}) are exact, case included, and None and Any go only with the plain option and alone; a value that names nothing is NOT_FOUND with filter_value; the board filter applies to every column, open and closed included, and to each column's count; sprint list and release list take only --state and --search, one value each, combined with AND, --search being matched in the name by the same rules (#<id> selects that Sprint or Release); in the same way, tag list takes only --type and --search, the latter matched in the written form, name or name::value (#<id> selects that tag), and member list only --role and --search, the latter matched in the name to display and in the email, ignoring accents too (#<id> selects the member with that user id); audit list takes only --action, --from and --to, two UTC dates both included, and --search, the latter matched in the name to display of the user who performed the operation, ignoring accents too (#<id> selects the entries of the objects with that id, whatever their type); project list and board list take only --search, matched in the name ignoring letter case (on board list, #<id> selects that board)",
        "tags": "a tag argument (type TAG) takes the tag id (digits only) or its written form, name for a simple tag or name::value for a scoped tag, matched exactly; it is sent as given and the server resolves it; one that names no tag is NOT_FOUND (exit 5) with missing_tags, the values given that name none, and its detail names planner tag list; in a filter option an id is replaced by its written form, which the CLI reads from the tag list, and an id of no tag is the local NOT_FOUND (exit 5)",
        "credentials": "log in once with planner auth login; the CLI refreshes its token by itself and never logs in on its own; PLANNER_TOKEN with PLANNER_DEVICE_ID supplies a setup token (planner auth setup-token), which takes precedence over the stored token; PLANNER_SERVER_URL overrides the configured server URL",
    })
}

/// The exit codes (cli.md, Exit codes).
fn exit_codes() -> Value {
    json!([
        { "code": 0, "meaning": "success (2xx)" },
        { "code": 2, "meaning": "usage: invalid arguments or server URL, or the server refused the input (400, 413, 422, other 4xx)" },
        { "code": 3, "meaning": "authentication: 401, no usable credential, a token endpoint invalid_grant or invalid_client, or a login refused, timed out or superseded" },
        { "code": 4, "meaning": "permission: 403, a project role that does not permit the operation or no role in the project included (FORBIDDEN with caller_role and required_role)" },
        { "code": 5, "meaning": "not found: 404 (a project that does not exist or is not active, an entity that does not exist, IDN_NO_PHOTO), or a tag id of a filter option that matches no tag (local NOT_FOUND)" },
        { "code": 6, "meaning": "business rule or conflict: 409" },
        { "code": 7, "meaning": "network or server: connection failure, timeout, 408, 429, 5xx, 1xx, 3xx" },
        { "code": 8, "meaning": "local failure: configuration unreadable, invalid or too open, no server URL, local I/O error" },
        { "code": 9, "meaning": "Work Items refused: a bulk operation that was not refused as a whole refused at least one Work Item (WORK_ITEMS_REFUSED); outcome says whether some were accepted, and stay so, or none" },
    ])
}

/// The problem codes the server can return, with their status, exit code and meaning.
fn api_codes() -> Vec<Value> {
    API_CODES
        .iter()
        .map(|c| {
            json!({
                "code": c.code,
                "status": c.status,
                "exit": Exit::from_http(c.status).code(),
                "requirement": c.requirement,
                "meaning": c.meaning,
            })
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
        ErrorCode::Usage => {
            "Invalid arguments, or a server URL that is not a URL; the detail names the most specific --help"
        }
        ErrorCode::InsecureUrl => {
            "The server URL is not https and its host is not 127.0.0.1, ::1 or localhost"
        }
        ErrorCode::TokenMissing => {
            "The CLI is not logged in (no stored login token) and PLANNER_TOKEN is not set; run planner auth login"
        }
        ErrorCode::TokenInvalid => {
            "PLANNER_TOKEN is not a well-formed setup token (expected plnr_st_…); run planner auth setup-token"
        }
        ErrorCode::DeviceIdMissing => "PLANNER_TOKEN is set without PLANNER_DEVICE_ID",
        ErrorCode::DeviceIdInvalid => {
            "PLANNER_DEVICE_ID does not match [A-Za-z0-9]{24} (auth status reports it instead, with reason DEVICE_ID_INVALID)"
        }
        ErrorCode::LoginRefused => "The user refused on the consent page; no token was created",
        ErrorCode::LoginTimeout => {
            "Nothing completed the login within {login-minutes} minutes; the pending login ended; run the command again"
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
            "auth login --code found no pending login on this device, or one {login-minutes} minutes old or more"
        }
        ErrorCode::Network => {
            "Connection failure or timeout, a server certificate that cannot be verified (detail: see Private CA in planner --help; FR-CLI-021), or a failure response whose body is not a problem object"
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
        ErrorCode::NotFound => {
            "A tag id of a filter option is no tag's of the project; the command's request was not sent; run planner tag list (FR-CLI-015, FR-VIEW-040)"
        }
        ErrorCode::WorkItemsRefused => {
            "A bulk operation, not refused as a whole, refused at least one Work Item; the object has every member of BulkResult: outcome, changed, unchanged, replaced_tags, refused (FR-CLI-025)"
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

/// The output shapes: field name → type. `T|null` is nullable; `[T]` is an array; a
/// capitalised type is another shape.
#[expect(clippy::too_many_lines, reason = "one row per output shape")]
fn shapes() -> Value {
    let mut shapes = json!({
        "User": { "id": "integer", "display": "string|null" },
        "ProjectItem": { "name": "string", "role": "{roles}|null" },
        "Project": { "name": "string", "desc": "string|null" },
        "Member": { "user": "User", "email": "string|null", "role": "{roles}" },
        "UserSearchResult": { "items": "[User]", "more": "boolean" },
        "WorkItem": {
            "id": "integer",
            "kind": "{work-item-kinds}",
            "title": "string",
            "desc": "string",
            "parent": "integer|null",
            "planstart": "date|null",
            "planend": "date|null",
            "starteddt": "datetime_ms|null (YYYY-MM-DDTHH:MM:SS.sssZ)",
            "closeddt": "datetime_ms|null (YYYY-MM-DDTHH:MM:SS.sssZ; null while open)",
            "sprint": "integer|null",
            "release": "integer|null",
            "assignee": "User|null (null: no assignee; the user is shown whatever their current role or state)",
        },
        "WorkItemDetail": {
            "(WorkItem)": "every member of WorkItem",
            "tags": "[Tag]",
            "blocked_by": "[integer] (ids of the Issues blocking it)",
            "blocks": "[integer] (ids it blocks; empty unless an Issue)",
        },
        "TagApplication": {
            "(WorkItemDetail)": "every member of WorkItemDetail, its tags as they stand after the operation",
            "replaced_tags": "[Tag] (the tags removed because they have the name of the tag applied; empty without one)",
        },
        "Comment": {
            "id": "integer",
            "wiid": "integer",
            "kind": "{comment-kinds} (upper case; see comment add --kind)",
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
            "wip_limit": "integer|null (the tag column's WIP limit, 1 to {wip-limit-max}; null without one and for open and closed)",
            "wip_exceeded": "boolean (the column's unfiltered card count exceeds wip_limit; false without one)",
        },
        "Board": {
            "id": "integer",
            "name": "string",
            "columns": "[BoardColumn]",
            "base": "BoardBase (pass it unchanged as board update --base)",
        },
        "BoardBase": {
            "name": "string",
            "tags": "[integer] (the tag ids of the tag columns, in order)",
        },
        "Card": { "(WorkItem)": "every member of WorkItem", "tags": "[Tag]" },
        "BoardViewColumn": {
            "id": "integer",
            "kind": "open|tag|closed",
            "tag": "Tag|null",
            "count": "integer (the column's cards under the filter, every page counted; equal to cards.total)",
            "wip_limit": "integer|null (null without one and for open and closed)",
            "wip_exceeded": "boolean (count > wip_limit; false without one)",
            "cards": "Page<Card> (the first {card-limit-default} cards; board cards --column <ID> --offset {card-limit-default} prints the following ones)",
        },
        "BoardView": {
            "id": "integer",
            "name": "string",
            "columns": "[BoardViewColumn]",
            "base": "BoardBase (pass it unchanged as board update --base)",
        },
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
        "Page<T>": { "items": "[T]", "total": "integer", "limit": "integer", "offset": "integer" },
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

/// The output shapes of the audit log and of a bulk operation.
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
            "field": "string (the changed field; board_column: a card's column, card_order: a column's card order, wip_limit: a tag column's WIP limit)",
            "before": "value|null (the field's API form: ids as numbers, dates, date-times, colours, id sets ascending; absent for a long text and for card_order; board_column: the source column id; wip_limit: the previous limit, null for none)",
            "after": "value|null (as before; board_column: the target column id; wip_limit: the new limit, null for none)",
            "board": "integer (board_column only: the board id)",
            "column": "integer (card_order only: the reordered column id)",
            "tag": "integer (wip_limit only: the tag id of the column)",
        },
        "BulkResult": {
            "outcome": "all|some|none (how many of the Work Items were accepted: exit 0 for all, 9 for the others)",
            "changed": "[integer] (ids of the Work Items changed)",
            "unchanged": "[integer] (ids accepted and left unchanged: everything asked was already so)",
            "replaced_tags": "[ReplacedTags] (those of changed that lost a tag because it has the name of one added; empty without --add-tag)",
            "refused": "[BulkRefusal] (the Work Items refused, which are unchanged)",
        },
        "ReplacedTags": { "id": "integer (the Work Item)", "tags": "[Tag] (the tags removed)" },
        "BulkRefusal": {
            "id": "integer (the Work Item, as given)",
            "code": "string (one of the refused_codes of the command)",
            "requirement": "string (absent when none applies)",
            "detail": "string",
            "(data)": "the extension members of the same refusal on one Work Item, each named in the meaning of its code in api_codes: open_children, closed_sprint, ...",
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
            "reason": "string (logged_in false with a credential: the server's code, e.g. REFRESH_EXPIRED, TOKEN_REVOKED; TOKEN_INVALID for a PLANNER_TOKEN that is not a setup token; DEVICE_ID_INVALID for a PLANNER_DEVICE_ID that does not match [A-Za-z0-9]{24}, device_id then being the value given and nothing sent; DEVICE_MISMATCH for a PLANNER_DEVICE_ID that is not the setup token's)",
            "run": "planner auth login|planner auth setup-token (with reason)",
            "fix": "string (with reason TOKEN_INVALID, DEVICE_ID_INVALID or DEVICE_MISMATCH of a setup token only: how to correct PLANNER_TOKEN or PLANNER_DEVICE_ID)",
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::ArgGroup;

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
            .flat_map(|(noun, metas)| {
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
        for (_, metas) in NOUNS {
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

    /// Every code a command can return, and those of the Work Items that it can refuse.
    fn referenced_api_codes() -> Vec<String> {
        let doc = document();
        let mut codes: Vec<String> = doc["commands"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|c| c["codes"].as_array().unwrap().iter())
            .map(|c| c.as_str().unwrap().to_owned())
            .collect();
        codes.extend(
            REFUSED_CODES
                .iter()
                .flat_map(|(_, codes)| codes.iter())
                .map(|code| (*code).to_owned()),
        );
        codes.sort_unstable();
        codes.dedup();
        codes
    }

    #[test]
    fn every_referenced_code_has_a_meaning() {
        for code in referenced_api_codes() {
            let code = code.as_str();
            if let Some(entry) = API_CODES.iter().find(|c| c.code == code) {
                assert!(!entry.meaning.trim().is_empty(), "{code}: empty meaning");
                assert!((400..600).contains(&entry.status), "{code}: status");
            } else if let Some(entry) = TOKEN_CODES.iter().find(|c| c.code == code) {
                assert!(!entry.meaning.trim().is_empty(), "{code}: empty meaning");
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
                referenced.iter().any(|c| c == entry.code),
                "{} is catalogued but no command returns it",
                entry.code
            );
        }
        for code in ["REFRESH_INVALID", "REFRESH_REUSED", "REFRESH_EXPIRED"] {
            assert!(API_CODES_TRAIT.contains(&code), "{code}");
            let entry = TOKEN_CODES.iter().find(|c| c.code == code);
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

    /// The login-only local codes are produced by the login commands only; every command with
    /// a tag argument lists `NOT_FOUND` (trait `tag`).
    #[test]
    fn login_local_codes_belong_to_the_login_commands() {
        let doc = document();
        for command in doc["commands"].as_array().unwrap() {
            let login = command["path"] == json!(["auth", "login"])
                || command["path"] == json!(["auth", "setup-token"]);
            let codes = command["codes"].as_array().unwrap();
            for code in ErrorCode::ALL.iter().filter(|c| c.is_login_only()) {
                if !login {
                    assert!(
                        !codes.contains(&json!(code.as_str())),
                        "{} {}",
                        command["path"],
                        code.as_str()
                    );
                }
            }
            let has_tag = command["arguments"]
                .as_array()
                .unwrap()
                .iter()
                .any(|a| a["type"] == "TAG");
            if has_tag {
                assert!(codes.contains(&json!("NOT_FOUND")), "{}", command["path"]);
            }
        }
        for code in ErrorCode::ALL.iter().filter(|c| c.is_login_only()) {
            assert!(
                cmd::auth::META[0].codes.contains(&code.as_str()),
                "auth login lacks {}",
                code.as_str()
            );
        }
    }

    /// cli.md, Help and schema (C17, C18, 2026-12-08): the tag arguments have the type TAG;
    /// `--user` of the membership verbs takes an id or an e-mail address; the new codes are
    /// declared and catalogued; the closing-rule codes carry BR-CLS-001 and BR-CLS-002.
    #[test]
    fn tag_user_and_new_codes_are_described() {
        let doc = document();
        for (path, name) in [
            (&["wi", "tag"][..], "--tag"),
            (&["wi", "untag"], "--tag"),
            (&["tag", "show"], "tag"),
            (&["tag", "update"], "tag"),
            (&["tag", "delete"], "tag"),
            (&["board", "create"], "--column-tag"),
            (&["board", "update"], "--column-tag"),
            (&["board", "add-column"], "--column-tag"),
        ] {
            let arg = argument_doc(command_doc(&doc, path), name);
            assert_eq!(arg["type"], "TAG", "{path:?} {name}");
            assert_eq!(arg["value_name"], "TAG", "{path:?} {name}");
        }
        for verb in ["add", "set-role", "remove"] {
            let command = command_doc(&doc, &["member", verb]);
            let user = argument_doc(command, "--user");
            assert_eq!(user["value_name"], "USER");
            assert!(user["description"].as_str().unwrap().contains("e-mail"));
            assert!(
                command["codes"]
                    .as_array()
                    .unwrap()
                    .contains(&json!("ACC_USER_AMBIGUOUS"))
            );
        }
        let photo = command_doc(&doc, &["user", "photo"]);
        let photo_codes = photo["codes"].as_array().unwrap();
        assert!(photo_codes.contains(&json!("IDN_NO_PHOTO")));
        assert!(photo_codes.contains(&json!("NOT_FOUND")));
        let code = |name: &str| {
            doc["api_codes"]
                .as_array()
                .unwrap()
                .iter()
                .find(|c| c["code"] == name)
                .cloned()
                .unwrap_or_else(|| panic!("{name}"))
        };
        assert_eq!(code("CLS_OPEN_CHILDREN")["requirement"], "BR-CLS-001");
        assert_eq!(
            code("CLS_BLOCKED_BY_OPEN_ISSUE")["requirement"],
            "BR-CLS-002"
        );
        assert_eq!(
            (
                code("IDN_NO_PHOTO")["status"].clone(),
                code("IDN_NO_PHOTO")["exit"].clone()
            ),
            (json!(404), json!(5))
        );
        assert_eq!(code("ACC_USER_AMBIGUOUS")["exit"], 6);
        let local = doc["local_codes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["code"] == "NOT_FOUND")
            .expect("local NOT_FOUND");
        assert_eq!(local["exit"], 5);
        let conventions = &doc["conventions"];
        assert!(
            conventions["tags"]
                .as_str()
                .unwrap()
                .contains("name::value")
        );
        assert!(conventions["users"].as_str().unwrap().contains("e-mail"));
        assert!(
            conventions["pagination"]
                .as_str()
                .unwrap()
                .contains("pass --offset = offset + limit while that is below total")
        );
        let stderr = conventions["stderr"].as_str().unwrap();
        assert!(
            stderr.contains("exit (the process exit code) always"),
            "{stderr}"
        );
    }

    /// FR-CLI-010: a command group selects every command of the group, and only the codes,
    /// shapes and conventions that apply to them.
    #[test]
    fn fr_cli_010_schema_of_a_group() {
        let doc = select(Some("wi"), None).expect("wi");
        let paths: Vec<&Value> = doc["commands"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| &c["path"])
            .collect();
        assert_eq!(paths.len(), cmd::wi::META.len());
        assert!(paths.iter().all(|p| p[0] == "wi"), "{paths:?}");
        let api: Vec<&str> = doc["api_codes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["code"].as_str().unwrap())
            .collect();
        assert!(api.contains(&"WI_PARENT_NOT_ALLOWED") && api.contains(&"FORBIDDEN"));
        assert!(!api.contains(&"SPR_NOT_ASSIGNED") && !api.contains(&"ACC_LAST_OWNER"));
        assert!(doc["shapes"]["WorkItemDetail"].is_object());
        assert!(doc["shapes"]["Tag"].is_object(), "named by WorkItemDetail");
        assert!(doc["shapes"]["Board"].is_null());
        assert!(doc["field_codes"].is_array());
        assert!(
            doc.get("common_codes").is_none(),
            "no class-wide code lists (C21)"
        );
        assert!(!api.contains(&"SPR_OPEN_ITEMS") && !api.contains(&"KBN_SOURCE_AMBIGUOUS"));
        // Exactly the union of the codes of the group's commands (FR-CLI-010).
        let mut union: Vec<&str> = doc["commands"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|c| {
                let refused = c["refused_codes"].as_array().into_iter().flatten();
                c["codes"].as_array().unwrap().iter().chain(refused)
            })
            .map(|c| c.as_str().unwrap())
            .collect();
        union.sort_unstable();
        union.dedup();
        for list in ["api_codes", "token_codes", "local_codes"] {
            for entry in doc[list].as_array().unwrap() {
                let code = entry["code"].as_str().unwrap();
                assert!(union.contains(&code), "{list}: {code} is no wi command's");
            }
        }
        assert!(doc["conventions"]["tags"].is_string(), "wi tag takes a TAG");
        assert!(doc["conventions"]["patch"].is_string(), "wi update");
        assert!(doc["conventions"]["text_files"].is_string(), "--desc-file");
        // `wi assign --user`, `--assignee` and the `assignee` of `WorkItem` (C23).
        assert!(
            doc["conventions"]["users"].is_string(),
            "wi assign --user, --assignee, WorkItem.assignee"
        );
        for whole in ["name", "version", "exit_codes"] {
            assert_eq!(doc[whole], document()[whole], "{whole}");
        }
    }

    /// FR-CLI-011: a group and a subcommand select that command only.
    #[test]
    fn fr_cli_011_schema_of_a_command() {
        let doc = select(Some("wi"), Some("create")).expect("wi create");
        let commands = doc["commands"].as_array().unwrap();
        assert_eq!(commands.len(), 1);
        assert_eq!(commands[0]["path"], json!(["wi", "create"]));
        assert!(doc["shapes"]["WorkItem"].is_object());
        assert!(doc["shapes"]["WorkItemDetail"].is_null());
        assert!(doc["conventions"]["dates"].is_string());
        assert!(doc["conventions"]["pagination"].is_null());
        assert!(doc["conventions"]["patch"].is_null());
        // `wi create --tag` takes a tag argument since rmp #223 (C25; cli.md Help and schema).
        assert!(doc["conventions"]["tags"].is_string());
        assert!(doc["conventions"]["filter"].is_null());
        let doc = select(Some("member"), Some("add")).expect("member add");
        assert!(doc["conventions"]["users"].is_string());
        let api: Vec<&str> = doc["api_codes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["code"].as_str().unwrap())
            .collect();
        assert!(api.contains(&"ACC_USER_AMBIGUOUS"));
        assert!(!api.contains(&"WI_PARENT_NOT_ALLOWED"));
        // A local command: no server codes, no field codes, no credentials.
        let doc = select(Some("config"), Some("set-server")).expect("config");
        assert!(doc["field_codes"].is_null());
        assert_eq!(doc["api_codes"], json!([]));
        assert_eq!(
            doc["commands"][0]["codes"],
            json!([
                "CONFIG_PERMISSIONS",
                "CONFIG_UNREADABLE",
                "INSECURE_URL",
                "IO_ERROR",
                "USAGE"
            ])
        );
        let local: Vec<&str> = doc["local_codes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["code"].as_str().unwrap())
            .collect();
        assert_eq!(
            local,
            [
                "USAGE",
                "CONFIG_UNREADABLE",
                "CONFIG_PERMISSIONS",
                "IO_ERROR",
                "INSECURE_URL"
            ]
        );
        assert!(doc["conventions"]["credentials"].is_null());
        // `schema` is a group without subcommands: itself the command.
        for sub in [None, Some("schema")] {
            let doc = select(Some("schema"), sub).expect("schema");
            assert_eq!(doc["commands"][0]["path"], json!(["schema"]));
        }
        // The codes of the Work Items that a bulk operation can refuse are kept.
        let doc = select(Some("sprint"), Some("assign")).expect("sprint assign");
        let api: Vec<&str> = doc["api_codes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["code"].as_str().unwrap())
            .collect();
        assert!(api.contains(&"SPR_KIND_NOT_ALLOWED") && api.contains(&"SPR_ASSIGNMENT_FROZEN"));
        assert!(!api.contains(&"SPR_NOT_ASSIGNED"), "sprint unassign's");
        assert!(doc["conventions"]["bulk"].is_string());
        for shape in ["BulkResult", "BulkRefusal", "ReplacedTags", "Tag"] {
            assert!(doc["shapes"][shape].is_object(), "{shape}");
        }
    }

    /// FR-CLI-012: an unknown group or subcommand is a usage failure listing the valid names.
    #[test]
    fn fr_cli_012_unknown_group_or_subcommand_lists_the_valid_names() {
        let err = select(Some("nosuchgroup"), None).expect_err("unknown group");
        assert_eq!(err.code(), ErrorCode::Usage);
        assert!(
            err.detail().contains(
                "valid command groups: auth, project, member, wi, comment, tag, sprint, release, \
                 board, gantt, audit, user, device-id, config, schema"
            ),
            "{}",
            err.detail()
        );
        assert!(err.detail().ends_with("; see planner schema --help"));
        let err = select(Some("wi"), Some("nosuchverb")).expect_err("unknown subcommand");
        assert!(
            err.detail().contains(
                "valid subcommands of wi: list, show, create, update, bulk-edit, assign, \
                 unassign, delete, close, reopen, tag, untag, block, unblock"
            ),
            "{}",
            err.detail()
        );
        let err = select(Some("schema"), Some("x")).expect_err("schema has no subcommand");
        assert!(err.detail().contains("valid subcommands of schema: none"));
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
                referenced.iter().any(|c| c == entry.code),
                "{} is catalogued but no command returns it",
                entry.code
            );
            assert!(!seen.contains(&entry.code), "{} twice", entry.code);
            seen.push(entry.code);
        }
    }

    /// Whether `text` names `member` as a whole word (`parent` is not named by
    /// `allowed_parent_kinds`).
    fn names_member(text: &str, member: &str) -> bool {
        let is_ident = |c: char| c.is_ascii_lowercase() || c == '_';
        text.match_indices(member).any(|(at, _)| {
            let before = text[..at].chars().next_back();
            let after = text[at + member.len()..].chars().next();
            !before.is_some_and(is_ident) && !after.is_some_and(is_ident)
        })
    }

    /// A server problem with every member set, built from the server's own type
    /// (`planner_api_types::problem`): a member added to `Problem` or `ProblemFieldError` fails
    /// to compile here until the schema names it.
    fn full_problem() -> planner_api_types::problem::Problem {
        use planner_api_types::dto::BoardColumn;
        use planner_api_types::problem::{
            Problem, ProblemData, ProblemDateRange, ProblemFieldError,
        };

        let entry = ProblemFieldError {
            field: "wiid".into(),
            code: "NOT_IN_COLUMN".into(),
            requirement: "FR-KBN-025".into(),
            value: Some("x".into()),
            work_items: Some(vec![1]),
            duplicates: Some(vec![1]),
            limit: Some(20),
            accepted: Some(ProblemDateRange {
                from: "1000-01-01".into(),
                to: "9999-12-31".into(),
            }),
        };
        Problem {
            title: "Conflict".into(),
            status: 409,
            detail: "x".into(),
            code: "X".into(),
            requirement: Some("FR-X".into()),
            request_id: "r".into(),
            bulk_progress: Some(Box::default()),
            data: ProblemData {
                errors: vec![entry],
                columns: Some(vec![BoardColumn {
                    id: 1,
                    kind: "open".into(),
                    tag: None,
                    wip_limit: None,
                    wip_exceeded: false,
                }]),
                child_kind: Some("task".into()),
                allowed_parent_kinds: Some(Vec::new()),
                open_children: Some(Vec::new()),
                blocking_issues: Some(Vec::new()),
                matching_users: Some(Vec::new()),
                open_items: Some(Vec::new()),
                active_sprint: Some(1),
                parent: Some(1),
                closed_items: Some(Vec::new()),
                closed_sprint: Some(None),
                released_release: Some(None),
                assigned_items: Some(Vec::new()),
                current_role: Some("viewer".into()),
                caller_role: Some(None),
                required_role: Some("owner".into()),
                user_id: Some(1),
                filter_value: Some(planner_api_types::problem::ProblemFilterValue {
                    field: "sprint".into(),
                    value: "99".into(),
                }),
                missing_reference: Some(planner_api_types::problem::ProblemFilterValue {
                    field: "sprint".into(),
                    value: "99".into(),
                }),
                missing_tags: Some(vec!["7".to_owned()]),
                conflicting_tags: Some(vec!["a".into()]),
                conflicting_items: Some(vec![7]),
            },
        }
    }

    /// Each extension member with a code that carries it (web-api.md Errors).
    const CARRIERS: &[(&str, &str)] = &[
        ("errors", "VALIDATION_FAILED"),
        ("columns", "KBN_SOURCE_AMBIGUOUS"),
        ("child_kind", "WI_PARENT_NOT_ALLOWED"),
        ("allowed_parent_kinds", "WI_PARENT_NOT_ALLOWED"),
        ("open_children", "CLS_OPEN_CHILDREN"),
        ("blocking_issues", "CLS_BLOCKED_BY_OPEN_ISSUE"),
        ("matching_users", "ACC_USER_AMBIGUOUS"),
        ("open_items", "SPR_OPEN_ITEMS"),
        ("open_items", "REL_OPEN_ITEMS"),
        ("active_sprint", "SPR_ALREADY_ACTIVE"),
        ("parent", "CLS_PARENT_CLOSED"),
        ("parent", "CLS_NEW_PARENT_CLOSED"),
        ("closed_items", "CLS_BLOCKS_CLOSED_ITEM"),
        ("closed_sprint", "CLS_REOPEN_FROZEN"),
        ("released_release", "CLS_REOPEN_FROZEN"),
        ("closed_sprint", "WI_DELETE_FROZEN"),
        ("released_release", "WI_DELETE_FROZEN"),
        ("closed_sprint", "SPR_ASSIGNMENT_FROZEN"),
        ("released_release", "REL_ASSIGNMENT_FROZEN"),
        ("assigned_items", "SPR_HAS_ITEMS"),
        ("assigned_items", "REL_HAS_ITEMS"),
        ("current_role", "ACC_ALREADY_MEMBER"),
        ("caller_role", "FORBIDDEN"),
        ("required_role", "FORBIDDEN"),
        ("user_id", "NOT_FOUND"),
        ("user_id", "WI_ASSIGNEE_INELIGIBLE"),
        // rmp #223: a filter value of no entity (FR-VIEW-045), tag ids of no tag (FR-WI-039).
        ("filter_value", "NOT_FOUND"),
        ("missing_reference", "REFERENCE_NOT_FOUND"),
        ("bulk_progress", "INTERNAL"),
        ("bulk_progress", "RETRY_EXHAUSTED"),
        ("bulk_progress", "POOL_EXHAUSTED"),
        ("missing_tags", "NOT_FOUND"),
        ("conflicting_tags", "TAG_NAME_CONFLICT"),
        ("conflicting_items", "TAG_NAME_CONFLICT"),
    ];

    /// web-api.md Errors, W16: the extension members the schema names are exactly those the
    /// server serialises, by the server's own type (`planner_api_types::problem`). The problem
    /// is [`full_problem`].
    #[test]
    fn extension_members_match_the_server_problem() {
        let json = serde_json::to_value(full_problem()).unwrap();
        let members = |value: &Value, base: &[&str]| {
            let mut names: Vec<String> = value
                .as_object()
                .unwrap()
                .keys()
                .filter(|k| !base.contains(&k.as_str()))
                .cloned()
                .collect();
            names.sort_unstable();
            names
        };
        let sorted = |list: &[&str]| {
            let mut names: Vec<String> = list.iter().map(|m| (*m).to_owned()).collect();
            names.sort_unstable();
            names
        };
        assert_eq!(
            members(
                &json,
                &[
                    "title",
                    "status",
                    "detail",
                    "code",
                    "requirement",
                    "request_id"
                ]
            ),
            sorted(PROBLEM_EXTENSIONS)
        );
        // `value` is documented again since rmp #223: the filter's `MALFORMED` and
        // `OPERATOR_NOT_ALLOWED` entries carry it (cli.md, Local validation).
        assert_eq!(
            members(&json["errors"][0], &["field", "code", "requirement"]),
            sorted(FIELD_ERROR_EXTENSIONS)
        );
        assert!(json["errors"][0].get("value").is_some());
        let doc = document();
        let stderr = doc["conventions"]["stderr"].as_str().unwrap();
        for member in PROBLEM_EXTENSIONS.iter().chain(FIELD_ERROR_EXTENSIONS) {
            assert!(names_member(stderr, member), "stderr omits {member}");
        }
        // Each member is named in the meaning of the code that carries it.
        let meaning = |code: &str| {
            API_CODES
                .iter()
                .find(|c| c.code == code)
                .unwrap_or_else(|| panic!("{code}"))
                .meaning
        };
        for member in FIELD_ERROR_EXTENSIONS {
            assert!(
                names_member(meaning("VALIDATION_FAILED"), member),
                "VALIDATION_FAILED omits {member}"
            );
        }
        for (member, code) in CARRIERS {
            assert!(
                PROBLEM_EXTENSIONS.contains(member),
                "{member} is no extension"
            );
            assert!(names_member(meaning(code), member), "{code} omits {member}");
        }
        for member in PROBLEM_EXTENSIONS {
            assert!(
                CARRIERS.iter().any(|(m, _)| m == member),
                "{member}: no code carries it"
            );
        }
    }

    /// FR-CLI-025, FR-VIEW-105: the shape of the result names exactly the members that the server
    /// serialises, and the members of a Work Item refused besides the data it names.
    #[test]
    fn fr_cli_025_the_result_of_a_bulk_operation_is_that_of_the_server() {
        use planner_api_types::dto::{BulkItems, BulkRefusal, BulkResult};
        use planner_api_types::problem::ProblemData;
        let result = BulkResult {
            outcome: "none".into(),
            items: BulkItems {
                refused: vec![BulkRefusal {
                    id: 1,
                    code: "NOT_FOUND".into(),
                    requirement: Some("FR-X".into()),
                    detail: "x".into(),
                    data: ProblemData::default(),
                }],
                ..BulkItems::default()
            },
        };
        let json = serde_json::to_value(result).unwrap();
        let names = |value: &Value| -> Vec<String> {
            let mut names: Vec<String> = value.as_object().unwrap().keys().cloned().collect();
            names.retain(|name| name != "(data)");
            names.sort_unstable();
            names
        };
        let shapes = shapes();
        assert_eq!(names(&shapes["BulkResult"]), names(&json));
        assert_eq!(names(&shapes["BulkRefusal"]), names(&json["refused"][0]));
    }

    /// FR-CLI-025, FR-CLI-026: the exit code of a bulk operation that refused a Work Item is its own,
    /// in the exit codes, in the local codes, in the convention and in the purpose of each command,
    /// which also states the limit and lists the refusals of a Work Item.
    #[test]
    fn fr_cli_026_the_bulk_commands_state_their_outcome() {
        let doc = document();
        let nine: Vec<&Value> = doc["exit_codes"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["code"] == 9)
            .collect();
        assert_eq!(nine.len(), 1);
        let local = doc["local_codes"].as_array().unwrap();
        for entry in local {
            assert_eq!(entry["exit"] == 9, entry["code"] == "WORK_ITEMS_REFUSED");
        }
        let bulk = doc["conventions"]["bulk"].as_str().unwrap();
        for text in ["Exit 9", "up to 100", "one by one", "bulk_progress"] {
            assert!(bulk.contains(text), "{text}");
        }
        for command in doc["commands"].as_array().unwrap() {
            let path: Vec<&str> = command["path"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| p.as_str().unwrap())
                .collect();
            let is_bulk = command["output"] == "BulkResult";
            assert_eq!(command.get("refused_codes").is_some(), is_bulk, "{path:?}");
            let codes = command["codes"].as_array().unwrap();
            let declares = codes.contains(&json!("WORK_ITEMS_REFUSED"));
            assert_eq!(declares, is_bulk, "{path:?}");
            if !is_bulk {
                continue;
            }
            let purpose = command["purpose"].as_str().unwrap();
            for text in [
                "one by one, at most 100",
                "exit 9",
                "`WORK_ITEMS_REFUSED`",
                "Refused as a whole",
                "accepted and stays unchanged",
                "it is not known whether the changes were applied",
            ] {
                assert!(purpose.contains(text), "{path:?}: {text}: {purpose}");
            }
            assert!(!purpose.contains("all-or-nothing"), "{path:?}");
        }
        assert_eq!(
            doc["commands"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|c| c["output"] == "BulkResult")
                .count(),
            REFUSED_CODES.len()
        );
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

    /// Every `refused[].code` is described in `api_codes`, once each in code order.
    #[test]
    fn every_refused_code_has_a_meaning() {
        for (path, codes) in REFUSED_CODES {
            assert!(meta(path).is_some(), "{path:?}");
            assert!(codes.is_sorted_by(|a, b| a < b), "{path:?}");
            for code in *codes {
                assert!(
                    API_CODES.iter().any(|c| c.code == *code),
                    "{code} of {path:?} has no meaning"
                );
            }
        }
    }

    /// A sample command line for `command` at `path`: every required argument, and the first
    /// argument of every `exactly_one` group, with a value of its type.
    fn sample_args(command: &Command, path: &[&str]) -> Vec<String> {
        let mut args: Vec<String> = path.iter().map(|p| (*p).to_owned()).collect();
        let group_firsts: Vec<String> = command
            .get_groups()
            .filter(|g| g.is_required_set() && !ArgGroup::clone(g).is_multiple())
            .filter_map(|g| g.get_args().next().map(|id| id.as_str().to_owned()))
            .collect();
        for arg in visible_arguments(command) {
            let id = arg.get_id().as_str();
            if !arg.is_required_set() && !group_firsts.iter().any(|g| g == id) {
                continue;
            }
            let (kind, _) = value_type(arg);
            if let Some(long) = arg.get_long() {
                args.push(format!("--{long}"));
            }
            if kind == "flag" {
                continue;
            }
            let value_name = arg
                .get_value_names()
                .and_then(<[_]>::first)
                .map(|n| n.as_str().to_owned());
            let value = match (kind, value_name.as_deref()) {
                ("enum", _) => arg.get_possible_values()[0].get_name().to_owned(),
                (_, Some("DATE")) => "2026-01-01".to_owned(),
                (_, Some("DATETIME" | "DATETIME_MS")) => "2026-01-01T00:00:00Z".to_owned(),
                ("integer" | "TAG", _) => "1".to_owned(),
                ("path", _) => "/nonexistent/planner-sample".to_owned(),
                _ => "x".to_owned(),
            };
            args.push(value);
        }
        args
    }

    /// cli.md, Command codes: every command's traits `api`, `body` and `write` match the
    /// requests it sends.
    #[test]
    fn every_command_sends_what_its_traits_say() {
        let mut root = Cli::command();
        root.build();
        let mut checked = 0;
        for path in leaves() {
            let path: Vec<&str> = path.iter().map(String::as_str).collect();
            let mut command = &root;
            for name in &path {
                command = command.find_subcommand(name).expect("subcommand");
            }
            let meta = meta(&path).expect("meta");
            let args = sample_args(command, &path);
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            let parsed =
                cmd::testing::parse(&args).unwrap_or_else(|e| panic!("{args:?}: {}", e.render()));
            let requests = cmd::testing::requests_of(parsed);
            let get = |r: &crate::client::ApiRequest| r.method() == reqwest::Method::GET;
            match meta.sends {
                Sends::Nothing | Sends::Own => assert!(requests.is_empty(), "{path:?}"),
                Sends::Get => {
                    assert!(!requests.is_empty() && requests.iter().all(get), "{path:?}");
                }
                Sends::Write => assert!(
                    requests.iter().any(|r| !get(r)) && requests.iter().all(|r| r.body().is_none()),
                    "{path:?}"
                ),
                Sends::WriteBody => assert!(
                    requests.iter().any(|r| !get(r) && r.body().is_some()),
                    "{path:?}"
                ),
            }
            checked += 1;
        }
        assert_eq!(checked, leaves().len());
    }

    /// The `codes` of a command, from the whole document.
    fn codes_of(doc: &Value, path: &[&str]) -> Vec<String> {
        command_doc(doc, path)["codes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c.as_str().unwrap().to_owned())
            .collect()
    }

    /// C21, FR-CLI-011: a command's codes are exactly its own and its traits', in code order,
    /// each once; a field code list goes with `VALIDATION_FAILED`; no code of another command.
    #[test]
    fn fr_cli_011_command_codes_are_exact() {
        let doc = document();
        for command in doc["commands"].as_array().unwrap() {
            let codes: Vec<&str> = command["codes"]
                .as_array()
                .unwrap()
                .iter()
                .map(|c| c.as_str().unwrap())
                .collect();
            let mut sorted = codes.clone();
            sorted.sort_unstable();
            sorted.dedup();
            assert_eq!(codes, sorted, "{}", command["path"]);
            let fields = command["field_codes"].as_array().unwrap();
            assert_eq!(
                !fields.is_empty(),
                codes.contains(&"VALIDATION_FAILED"),
                "{}",
                command["path"]
            );
            assert!(codes.contains(&"USAGE"), "{}", command["path"]);
            assert!(command.get("common_codes").is_none());
        }
        // The acceptance criterion of FR-CLI-011: no code that only another command produces.
        let create = codes_of(&doc, &["wi", "create"]);
        for other in [
            "SPR_OPEN_ITEMS",
            "REL_OPEN_ITEMS",
            "KBN_SOURCE_AMBIGUOUS",
            "ACC_LAST_OWNER",
        ] {
            assert!(!create.iter().any(|c| c == other), "{other}");
        }
        assert_eq!(codes_of(&doc, &["schema"]), ["USAGE"]);
        assert_eq!(
            codes_of(&doc, &["device-id", "show"]),
            [
                "CONFIG_PERMISSIONS",
                "CONFIG_UNREADABLE",
                "IO_ERROR",
                "USAGE"
            ]
        );
        // A GET without --project or paging: no NOT_FOUND unless its own, no body or write codes.
        let user = codes_of(&doc, &["user", "show"]);
        assert!(user.iter().any(|c| c == "NOT_FOUND"));
        for absent in [
            "PAYLOAD_TOO_LARGE",
            "REQUEST_TIMEOUT",
            "RETRY_EXHAUSTED",
            "VALIDATION_FAILED",
        ] {
            assert!(!user.iter().any(|c| c == absent), "{absent}");
        }
        assert!(
            !codes_of(&doc, &["project", "list"])
                .iter()
                .any(|c| c == "NOT_FOUND")
        );
    }

    /// The `code` members of the catalogue `list` of `doc`, in catalogue order.
    fn catalogue(doc: &Value, list: &str) -> Vec<String> {
        doc[list]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["code"].as_str().unwrap().to_owned())
            .collect()
    }

    /// FR-CLI-011: each catalogue of a command's document keeps only the meanings the command
    /// can produce: the local `NOT_FOUND` (a tag id) only with a tag filter option, the
    /// token endpoint's `INVALID_REQUEST` only for the code exchanges of `auth`.
    #[test]
    fn fr_cli_011_catalogues_keep_only_the_meanings_of_the_command() {
        let refresh = [
            "REFRESH_INVALID",
            "REFRESH_REUSED",
            "REFRESH_EXPIRED",
            "TOKEN_REVOKED",
            "DEVICE_MISMATCH",
        ];
        for (group, sub) in [
            ("member", "add"),
            ("wi", "close"),
            ("wi", "tag"),
            ("tag", "show"),
            ("board", "create"),
        ] {
            let doc = select(Some(group), Some(sub)).expect("command");
            let local = catalogue(&doc, "local_codes");
            assert!(
                !local.iter().any(|c| c == "NOT_FOUND"),
                "{group} {sub}: {local:?}"
            );
            assert!(local.iter().any(|c| c == "TOKEN_INVALID"), "{group} {sub}");
            let api = catalogue(&doc, "api_codes");
            for code in [
                "NOT_FOUND",
                "TOKEN_INVALID",
                "INVALID_REQUEST",
                "DEVICE_MISMATCH",
            ] {
                assert!(api.iter().any(|c| c == code), "{group} {sub}: {code}");
            }
            assert_eq!(catalogue(&doc, "token_codes"), refresh, "{group} {sub}");
        }
        // A tag filter option: the local NOT_FOUND too.
        for (group, sub) in [("wi", "list"), ("board", "show"), ("board", "cards")] {
            let doc = select(Some(group), Some(sub)).expect("command");
            assert!(
                catalogue(&doc, "local_codes")
                    .iter()
                    .any(|c| c == "NOT_FOUND"),
                "{group} {sub}"
            );
        }
        let doc = select(Some("wi"), None).expect("wi");
        assert!(
            catalogue(&doc, "local_codes")
                .iter()
                .any(|c| c == "NOT_FOUND")
        );
        // The code exchanges: the token endpoint's INVALID_REQUEST, no refresh refusal.
        let doc = select(Some("auth"), Some("login")).expect("auth login");
        let token = catalogue(&doc, "token_codes");
        assert!(token.iter().any(|c| c == "INVALID_REQUEST"), "{token:?}");
        assert!(
            !token.iter().any(|c| c.starts_with("REFRESH_")),
            "{token:?}"
        );
        assert!(
            !catalogue(&doc, "api_codes")
                .iter()
                .any(|c| c == "INVALID_REQUEST")
        );
        // Local commands: no remote catalogue entry.
        let doc = select(Some("device-id"), Some("show")).expect("device-id show");
        assert_eq!(doc["api_codes"], json!([]));
        assert_eq!(doc["token_codes"], json!([]));
        // `user show` has no tag argument: NOT_FOUND is the server's only.
        let doc = select(Some("user"), Some("show")).expect("user show");
        assert!(
            !catalogue(&doc, "local_codes")
                .iter()
                .any(|c| c == "NOT_FOUND")
        );
        assert!(
            catalogue(&doc, "api_codes")
                .iter()
                .any(|c| c == "NOT_FOUND")
        );
    }

    /// FR-CLI-011: every code of a command is described by at least one catalogue entry of its
    /// own document, and every entry there is a code of the command, or of a Work Item that it can refuse.
    #[test]
    fn fr_cli_011_every_command_document_describes_exactly_its_codes() {
        for path in leaves() {
            let (group, sub) = match path.as_slice() {
                [g] => (g.as_str(), None),
                [g, s] => (g.as_str(), Some(s.as_str())),
                other => panic!("{other:?}"),
            };
            let doc = select(Some(group), sub).expect("command");
            let codes: Vec<String> = doc["commands"][0]["codes"]
                .as_array()
                .unwrap()
                .iter()
                .map(|c| c.as_str().unwrap().to_owned())
                .collect();
            let mut described: Vec<String> = ["api_codes", "token_codes", "local_codes"]
                .into_iter()
                .flat_map(|list| catalogue(&doc, list))
                .collect();
            for code in &codes {
                assert!(described.contains(code), "{path:?}: {code} not described");
            }
            let path: Vec<&str> = path.iter().map(String::as_str).collect();
            described.retain(|c| !refused_codes(&path).contains(&c.as_str()));
            for code in &described {
                assert!(
                    codes.contains(code),
                    "{path:?}: {code} is not the command's"
                );
            }
        }
    }

    /// FR-CLI-011: `--limit`, `--offset` and `--order`, which the server checks, add its field codes
    /// (trait `paged`); the filter options add theirs (rmp #223). FR-CLI-022: this is every command
    /// that returns a page.
    #[test]
    fn fr_cli_011_the_paging_arguments_add_their_codes() {
        let doc = document();
        let mut paged: Vec<(String, Value, Value)> = Vec::new();
        for command in doc["commands"].as_array().unwrap() {
            if command["arguments"]
                .as_array()
                .unwrap()
                .iter()
                .any(|a| a["name"] == "--offset")
            {
                let path: Vec<&str> = command["path"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|p| p.as_str().unwrap())
                    .collect();
                let validation = command["codes"]
                    .as_array()
                    .unwrap()
                    .contains(&json!("VALIDATION_FAILED"));
                paged.push((
                    path.join(" "),
                    json!(validation),
                    command["field_codes"].clone(),
                ));
            }
        }
        let expected = [
            // FR-PRJ-032: the filter.
            (
                "project list",
                true,
                json!(["MALFORMED", "OUT_OF_RANGE", "SINGLE_VALUE"]),
            ),
            // FR-ACC-028: the filter.
            (
                "member list",
                true,
                json!(["MALFORMED", "OUT_OF_RANGE", "SINGLE_VALUE"]),
            ),
            // rmp #223 (cli.md Command codes): the filter's field codes, no UNKNOWN_FIELD.
            (
                "wi list",
                true,
                json!([
                    "LIMIT_EXCEEDED",
                    "MALFORMED",
                    "OPERATOR_NOT_ALLOWED",
                    "OUT_OF_RANGE",
                    "SINGLE_VALUE"
                ]),
            ),
            ("comment list", true, json!(["MALFORMED", "OUT_OF_RANGE"])),
            // FR-TAG-022: the filter.
            (
                "tag list",
                true,
                json!(["MALFORMED", "OUT_OF_RANGE", "SINGLE_VALUE"]),
            ),
            // FR-SPR-039, FR-REL-031: the filter.
            (
                "sprint list",
                true,
                json!(["MALFORMED", "OUT_OF_RANGE", "SINGLE_VALUE"]),
            ),
            (
                "release list",
                true,
                json!(["MALFORMED", "OUT_OF_RANGE", "SINGLE_VALUE"]),
            ),
            // FR-KBN-085: the filter.
            (
                "board list",
                true,
                json!(["MALFORMED", "OUT_OF_RANGE", "SINGLE_VALUE"]),
            ),
            (
                "board cards",
                true,
                json!([
                    "LIMIT_EXCEEDED",
                    "MALFORMED",
                    "OPERATOR_NOT_ALLOWED",
                    "OUT_OF_RANGE",
                    "SINGLE_VALUE"
                ]),
            ),
            // FR-AUD-024: the filter.
            (
                "audit list",
                true,
                json!([
                    "END_BEFORE_START",
                    "MALFORMED",
                    "OUT_OF_RANGE",
                    "SINGLE_VALUE"
                ]),
            ),
        ];
        let expected: Vec<(String, Value, Value)> = expected
            .into_iter()
            .map(|(p, v, f)| (p.to_owned(), json!(v), f))
            .collect();
        assert_eq!(paged, expected);
    }

    /// FR-PLT-037: every command that sends a date declares the refusal of one outside those
    /// accepted, and the document states them.
    #[test]
    fn the_commands_that_take_a_date_declare_its_range() {
        let doc = document();
        for path in [
            ["wi", "create"],
            ["wi", "update"],
            ["sprint", "create"],
            ["sprint", "update"],
            ["release", "create"],
            ["release", "update"],
            ["release", "release"],
        ] {
            let command = command_doc(&doc, &path);
            assert!(
                command["field_codes"]
                    .as_array()
                    .unwrap()
                    .contains(&json!("OUT_OF_RANGE")),
                "{path:?}"
            );
        }
        for text in [&doc["conventions"]["dates"], &doc["field_codes"]] {
            let text = text.to_string();
            for date in [
                planner_api_types::limits::DATE_FIRST,
                planner_api_types::limits::DATE_LAST,
            ] {
                assert!(text.contains(date), "{text}");
            }
        }
    }

    /// No command can produce `NOT_A_PERMUTATION` (the server's board update refuses a repeated
    /// tag as `KBN_DUPLICATE_COLUMN` first): the catalogue does not describe it.
    #[test]
    fn not_a_permutation_is_not_catalogued() {
        assert!(
            !catalogue(&document(), "field_codes")
                .iter()
                .any(|c| c == "NOT_A_PERMUTATION")
        );
    }

    /// cli.md, Local validation and Command codes: the whole document describes no meaning
    /// that no command can produce: `NOT_SETTABLE` only for `board wip-limit` on `open` or
    /// `closed` (rmp #223, cli.md Command codes), never `releaseddt` (no command sends it on a
    /// Release create or update); no `REQUIRED` on `wiids` (`--wi` requires a value).
    #[test]
    fn local_validation_leaves_out_unreachable_meanings() {
        let doc = document();
        let not_settable = doc["field_codes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["code"] == "NOT_SETTABLE")
            .expect("NOT_SETTABLE: board wip-limit")["meaning"]
            .as_str()
            .unwrap();
        assert!(names_member(not_settable, "wip_limit"), "{not_settable}");
        assert!(!names_member(not_settable, "releaseddt"), "{not_settable}");
        assert_eq!(
            command_doc(&doc, &["board", "wip-limit"])["field_codes"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|c| *c == "NOT_SETTABLE")
                .count(),
            1
        );
        let required = doc["field_codes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["code"] == "REQUIRED")
            .unwrap()["meaning"]
            .as_str()
            .unwrap();
        assert!(!names_member(required, "wiids"), "{required}");
        assert!(!required.contains("--anchor"), "{required}");
        assert!(
            !catalogue(&doc, "api_codes")
                .iter()
                .any(|c| c == "TOKEN_MISSING")
        );
        assert!(
            catalogue(&doc, "local_codes")
                .iter()
                .any(|c| c == "TOKEN_MISSING")
        );
        // A command of the trait `api` still lists TOKEN_MISSING, described locally only.
        let project = select(Some("project"), Some("list")).expect("project list");
        assert!(
            project["commands"][0]["codes"]
                .as_array()
                .unwrap()
                .contains(&json!("TOKEN_MISSING"))
        );
        assert!(
            !catalogue(&project, "api_codes")
                .iter()
                .any(|c| c == "TOKEN_MISSING")
        );
        assert!(
            catalogue(&project, "local_codes")
                .iter()
                .any(|c| c == "TOKEN_MISSING")
        );
    }

    /// cli.md, Command codes: the whole document's `api_codes` and `field_codes` hold every
    /// code that at least one command can produce, for itself or for a Work Item that it refuses,
    /// and no other.
    #[test]
    fn whole_document_describes_only_producible_codes() {
        let mut root = Cli::command();
        root.build();
        let mut api: Vec<&str> = Vec::new();
        let mut fields: Vec<&str> = Vec::new();
        for path in leaves() {
            let path: Vec<&str> = path.iter().map(String::as_str).collect();
            let (Some(command), Some(meta)) = (command_at(&root, &path), meta(&path)) else {
                panic!("{path:?}");
            };
            for (catalogue, code) in catalogued_codes(command, &path, meta) {
                if catalogue == Catalogue::Api {
                    api.push(code);
                }
            }
            api.extend(refused_codes(&path));
            fields.extend(meta.field_codes);
        }
        let doc = document();
        for code in catalogue(&doc, "api_codes") {
            assert!(
                api.contains(&code.as_str()),
                "api_codes: {code} unreachable"
            );
        }
        for code in catalogue(&doc, "field_codes") {
            assert!(
                fields.contains(&code.as_str()),
                "field_codes: {code} unreachable"
            );
        }
    }

    /// The `codes` and `field_codes` of the commands of
    /// [`codes_of_the_commands_of_the_2026_12_09_refusals`], for the cross-check with the
    /// server.
    const EXPECTED_CODES: [(&[&str], &[&str], &[&str]); 6] = [
        (
            &["sprint", "close"],
            &[
                "CONFIG_PERMISSIONS",
                "CONFIG_UNREADABLE",
                "DEVICE_ID_INVALID",
                "DEVICE_ID_MISSING",
                "DEVICE_MISMATCH",
                "FORBIDDEN",
                "HTTPS_REQUIRED",
                "INSECURE_URL",
                "INTERNAL",
                "INVALID_REQUEST",
                "IO_ERROR",
                "NETWORK",
                "NOT_FOUND",
                "POOL_EXHAUSTED",
                "PROCESSING_TIMEOUT",
                "RATE_LIMITED",
                "REFRESH_EXPIRED",
                "REFRESH_INVALID",
                "REFRESH_REUSED",
                "RETRY_EXHAUSTED",
                "SERVER_URL_MISSING",
                "SPR_INVALID_TRANSITION",
                "SPR_OPEN_ITEMS",
                "TOKEN_EXPIRED",
                "TOKEN_INVALID",
                "TOKEN_MISSING",
                "TOKEN_REVOKED",
                "USAGE",
            ],
            &[],
        ),
        (
            &["release", "release"],
            &[
                "CONFIG_PERMISSIONS",
                "CONFIG_UNREADABLE",
                "DEVICE_ID_INVALID",
                "DEVICE_ID_MISSING",
                "DEVICE_MISMATCH",
                "FORBIDDEN",
                "HTTPS_REQUIRED",
                "INSECURE_URL",
                "INTERNAL",
                "INVALID_REQUEST",
                "IO_ERROR",
                "NETWORK",
                "NOT_FOUND",
                "PAYLOAD_TOO_LARGE",
                "POOL_EXHAUSTED",
                "PROCESSING_TIMEOUT",
                "RATE_LIMITED",
                "REFRESH_EXPIRED",
                "REFRESH_INVALID",
                "REFRESH_REUSED",
                "REL_DATE_IN_FUTURE",
                "REL_FROZEN",
                "REL_OPEN_ITEMS",
                "REQUEST_TIMEOUT",
                "RETRY_EXHAUSTED",
                "SERVER_URL_MISSING",
                "TOKEN_EXPIRED",
                "TOKEN_INVALID",
                "TOKEN_MISSING",
                "TOKEN_REVOKED",
                "USAGE",
                "VALIDATION_FAILED",
            ],
            &["MALFORMED", "OUT_OF_RANGE", "REQUIRED"],
        ),
        (
            &["wi", "reopen"],
            &[
                "CLS_BLOCKS_CLOSED_ITEM",
                "CLS_NOT_CLOSED",
                "CLS_PARENT_CLOSED",
                "CLS_REOPEN_FROZEN",
                "CONFIG_PERMISSIONS",
                "CONFIG_UNREADABLE",
                "DEVICE_ID_INVALID",
                "DEVICE_ID_MISSING",
                "DEVICE_MISMATCH",
                "FORBIDDEN",
                "HTTPS_REQUIRED",
                "INSECURE_URL",
                "INTERNAL",
                "INVALID_REQUEST",
                "IO_ERROR",
                "KBN_POSITION_EXHAUSTED",
                "NETWORK",
                "NOT_FOUND",
                "POOL_EXHAUSTED",
                "PROCESSING_TIMEOUT",
                "RATE_LIMITED",
                "REFRESH_EXPIRED",
                "REFRESH_INVALID",
                "REFRESH_REUSED",
                "RETRY_EXHAUSTED",
                "SERVER_URL_MISSING",
                "TOKEN_EXPIRED",
                "TOKEN_INVALID",
                "TOKEN_MISSING",
                "TOKEN_REVOKED",
                "USAGE",
            ],
            &[],
        ),
        (
            &["board", "move"],
            &[
                "CLS_BLOCKED_BY_OPEN_ISSUE",
                "CLS_BLOCKS_CLOSED_ITEM",
                "CLS_OPEN_CHILDREN",
                "CLS_PARENT_CLOSED",
                "CLS_REOPEN_FROZEN",
                "CONFIG_PERMISSIONS",
                "CONFIG_UNREADABLE",
                "DEVICE_ID_INVALID",
                "DEVICE_ID_MISSING",
                "DEVICE_MISMATCH",
                "FORBIDDEN",
                "HTTPS_REQUIRED",
                "INSECURE_URL",
                "INTERNAL",
                "INVALID_REQUEST",
                "IO_ERROR",
                "KBN_CARD_NOT_ON_BOARD",
                "KBN_POSITION_EXHAUSTED",
                "KBN_SOURCE_AMBIGUOUS",
                "NETWORK",
                "NOT_FOUND",
                "PAYLOAD_TOO_LARGE",
                "POOL_EXHAUSTED",
                "PROCESSING_TIMEOUT",
                "RATE_LIMITED",
                "REFRESH_EXPIRED",
                "REFRESH_INVALID",
                "REFRESH_REUSED",
                "REQUEST_TIMEOUT",
                "RETRY_EXHAUSTED",
                "SERVER_URL_MISSING",
                "TOKEN_EXPIRED",
                "TOKEN_INVALID",
                "TOKEN_MISSING",
                "TOKEN_REVOKED",
                "USAGE",
                "VALIDATION_FAILED",
            ],
            &["MALFORMED", "NOT_IN_COLUMN", "REQUIRED"],
        ),
        (
            &["member", "add"],
            &[
                "ACC_ALREADY_MEMBER",
                "ACC_USER_AMBIGUOUS",
                "ACC_USER_DEACTIVATED",
                "CONFIG_PERMISSIONS",
                "CONFIG_UNREADABLE",
                "DEVICE_ID_INVALID",
                "DEVICE_ID_MISSING",
                "DEVICE_MISMATCH",
                "FORBIDDEN",
                "HTTPS_REQUIRED",
                "INSECURE_URL",
                "INTERNAL",
                "INVALID_REQUEST",
                "IO_ERROR",
                "NETWORK",
                "NOT_FOUND",
                "PAYLOAD_TOO_LARGE",
                "POOL_EXHAUSTED",
                "PROCESSING_TIMEOUT",
                "RATE_LIMITED",
                "REFRESH_EXPIRED",
                "REFRESH_INVALID",
                "REFRESH_REUSED",
                "REQUEST_TIMEOUT",
                "RETRY_EXHAUSTED",
                "SERVER_URL_MISSING",
                "TOKEN_EXPIRED",
                "TOKEN_INVALID",
                "TOKEN_MISSING",
                "TOKEN_REVOKED",
                "USAGE",
                "VALIDATION_FAILED",
            ],
            &["MALFORMED", "REQUIRED"],
        ),
        (
            &["auth", "status"],
            &[
                "CONFIG_PERMISSIONS",
                "CONFIG_UNREADABLE",
                "DEVICE_ID_MISSING",
                "HTTPS_REQUIRED",
                "INSECURE_URL",
                "INTERNAL",
                "IO_ERROR",
                "NETWORK",
                "PAYLOAD_TOO_LARGE",
                "POOL_EXHAUSTED",
                "PROCESSING_TIMEOUT",
                "RATE_LIMITED",
                "REQUEST_TIMEOUT",
                "RETRY_EXHAUSTED",
                "SERVER_URL_MISSING",
                "USAGE",
            ],
            &[],
        ),
    ];

    /// The exact lists of the commands the server changes of 2026-12-09 touch (W18, W19,
    /// FR-SPR-009, FR-REL-005, FR-CLS-002/003/006, FR-KBN-031, FR-ACC-023, FR-AUTH-064).
    #[test]
    fn codes_of_the_commands_of_the_2026_12_09_refusals() {
        let doc = document();
        for (path, codes, fields) in EXPECTED_CODES {
            let command = command_doc(&doc, path);
            assert_eq!(command["codes"], json!(codes), "{path:?}");
            assert_eq!(command["field_codes"], json!(fields), "{path:?}");
        }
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
    #[allow(
        clippy::too_many_lines,
        reason = "one check per command and flag of the acceptance criteria"
    )]
    fn f1_f8_commands_and_flags_are_listed() {
        let doc = document();

        let list = command_doc(&doc, &["wi", "list"]);
        let kind = argument_doc(list, "--kind");
        assert_eq!(
            (&kind["type"], &kind["repeatable"], &kind["required"]),
            // cli.md Filter options: each filter option carries its type, `KIND` here.
            (&json!("KIND"), &json!(true), &json!(false))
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
        // `--title` is a hidden alias of `--search` since rmp #223 (cli.md Filter options).
        assert_eq!(argument_doc(list, "--search")["type"], "TEXT");
        assert!(
            !list["arguments"]
                .as_array()
                .unwrap()
                .iter()
                .any(|a| a["name"] == "--title")
        );
        let state = argument_doc(list, "--state");
        assert_eq!(state["type"], "STATE");
        assert_eq!(state["values"][0]["value"], "open");
        assert_eq!(state["values"][1]["value"], "closed");

        // FR-CLI-027: the filter of the Sprint and Release lists, with the states of each.
        for (noun, states) in [
            ("sprint", json!(["planned", "active", "closed"])),
            ("release", json!(["unreleased", "released"])),
        ] {
            let list = command_doc(&doc, &[noun, "list"]);
            assert_eq!(
                list["output"],
                if noun == "sprint" {
                    "Page<Sprint>"
                } else {
                    "Page<Release>"
                }
            );
            let state = argument_doc(list, "--state");
            assert_eq!(state["allowed_values"], states, "{noun}");
            assert_eq!(state["required"], false, "{noun}");
            assert_eq!(state["type"], "STATE", "{noun}");
            let search = argument_doc(list, "--search");
            assert_eq!(search["type"], "TEXT", "{noun}");
            assert_eq!(search["required"], false, "{noun}");
            for text in ["name", "letter case but not accents", "`#<id>`"] {
                let help = search["description"].as_str().unwrap();
                assert!(help.contains(text), "{noun}: {text}: {help}");
            }
            let part = select(Some(noun), Some("list")).expect("list");
            let filter = part["conventions"]["filter"].as_str().expect("filter");
            assert!(filter.contains("sprint list and release list"), "{filter}");
        }

        // FR-CLI-028: the filter of the lists of tags and members, with the values of each, what
        // `--search` looks in and the order.
        for (noun, output, option, kind, values, searched, order) in [
            (
                "tag",
                "Page<Tag>",
                "--type",
                "TYPE",
                json!(["simple", "scoped"]),
                ["`name::value`", "ignoring letter case", "`#<id>`"],
                "Order by name, then by value",
            ),
            (
                "member",
                "Page<Member>",
                "--role",
                "ROLE",
                json!(["owner", "member", "viewer"]),
                ["`email`", "letter case and accents", "`#<id>`"],
                "Order by name to display",
            ),
        ] {
            let list = command_doc(&doc, &[noun, "list"]);
            assert_eq!(list["output"], output);
            let field = argument_doc(list, option);
            assert_eq!(field["allowed_values"], values, "{noun}");
            assert_eq!(field["required"], false, "{noun}");
            assert_eq!(field["type"], kind, "{noun}");
            let search = argument_doc(list, "--search");
            assert_eq!(search["type"], "TEXT", "{noun}");
            assert_eq!(search["required"], false, "{noun}");
            for text in searched {
                // The lines of the description are joined, whatever separates them.
                let help = search["description"].as_str().unwrap();
                let words = help.split_whitespace().collect::<Vec<_>>().join(" ");
                assert!(words.contains(text), "{noun}: {text}: {help}");
            }
            let help = argument_doc(list, "--order")["description"]
                .as_str()
                .unwrap();
            assert!(help.contains(order), "{noun}: {help}");
            let part = select(Some(noun), Some("list")).expect("list");
            let filter = part["conventions"]["filter"].as_str().expect("filter");
            assert!(filter.contains(&format!("{noun} list")), "{filter}");
        }
        // FR-CLI-029: the filter of the audit log.
        let list = command_doc(&doc, &["audit", "list"]);
        assert_eq!(list["output"], "Page<AuditEntry>");
        let action = argument_doc(list, "--action");
        assert_eq!(
            action["allowed_values"],
            json!(["create", "modify", "delete"])
        );
        for (option, kind, parts) in [
            ("--action", "ACTION", &["create, modify or delete"][..]),
            ("--from", "DATE", &["UTC date YYYY-MM-DD", "included"]),
            ("--to", "DATE", &["UTC date YYYY-MM-DD", "included in full"]),
            (
                "--search",
                "TEXT",
                &[
                    "name to display",
                    "letter case and accents",
                    "`#<id>`",
                    "whatever their type",
                ],
            ),
            (
                "--order",
                "enum",
                &["Order by entry id", "the oldest first", "default asc"],
            ),
        ] {
            let argument = argument_doc(list, option);
            assert_eq!(argument["type"], kind, "{option}");
            assert_eq!(argument["required"], false, "{option}");
            let help = argument["description"].as_str().unwrap();
            let words = help.split_whitespace().collect::<Vec<_>>().join(" ");
            for part in parts {
                assert!(words.contains(part), "{option}: {part}: {help}");
            }
        }
        let part = select(Some("audit"), Some("list")).expect("list");
        let filter = part["conventions"]["filter"].as_str().expect("filter");
        assert!(filter.contains("audit list takes only"), "{filter}");
        // FR-PRJ-032, FR-KBN-085: the free text of the lists of projects and of boards, and the order.
        for (noun, order) in [
            ("project", "Order by project name"),
            ("board", "Order by name, ignoring letter case"),
        ] {
            let list = command_doc(&doc, &[noun, "list"]);
            let search = argument_doc(list, "--search");
            assert_eq!(search["type"], "TEXT", "{noun}");
            assert_eq!(search["required"], false, "{noun}");
            for (option, text) in [("--search", "ignoring letter case"), ("--order", order)] {
                let help = argument_doc(list, option)["description"].as_str().unwrap();
                let words = help.split_whitespace().collect::<Vec<_>>().join(" ");
                assert!(words.contains(text), "{noun}: {text}: {help}");
            }
            let part = select(Some(noun), Some("list")).expect("list");
            let filter = part["conventions"]["filter"].as_str().expect("filter");
            assert!(filter.contains("project list and board list"), "{filter}");
        }
        // `--role` is a filter option on the list only.
        let role = argument_doc(command_doc(&doc, &["member", "add"]), "--role");
        assert_eq!(
            (&role["type"], &role["repeatable"]),
            (&json!("enum"), &json!(false))
        );

        for noun in ["sprint", "release"] {
            for verb in ["assign", "unassign"] {
                let command = command_doc(&doc, &[noun, verb]);
                assert_eq!(command["output"], "BulkResult", "{noun} {verb}");
                // A `--wi` that is no id (FR-PLT-036), given twice, and too many (FR-VIEW-102).
                assert_eq!(
                    command["field_codes"],
                    json!(["LIMIT_EXCEEDED", "MALFORMED", "REPEATED"]),
                    "{noun} {verb}"
                );
                let wi = argument_doc(command, "--wi");
                assert_eq!(
                    (&wi["required"], &wi["repeatable"], &wi["type"]),
                    (&json!(true), &json!(true), &json!("integer")),
                    "{noun} {verb}"
                );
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
        assert!(doc["shapes"]["BulkResult"]["changed"].is_string());

        for path in [["wi", "create"], ["wi", "update"]] {
            let starteddt = argument_doc(command_doc(&doc, &path), "--starteddt");
            assert_eq!(starteddt["value_name"], "DATETIME_MS", "{path:?}");
            assert_eq!(
                starteddt["format"], "YYYY-MM-DDTHH:MM:SS[.sss]Z",
                "{path:?}"
            );
        }
    }

    /// web-api.md W3: every page `--limit` is an integer from 1 to 1000, default 100, or 50 for
    /// the cards of a column (FR-CLI-022); `board
    /// wip-limit --limit` is a WIP limit from 1 to 65,535 without default (C25).
    #[test]
    fn every_limit_is_1_to_1000() {
        let doc = document();
        let mut seen = 0;
        for command in doc["commands"].as_array().unwrap() {
            for arg in command["arguments"].as_array().unwrap() {
                if arg["name"] == "--limit" && command["path"] == json!(["board", "wip-limit"]) {
                    // C25: a WIP limit, not a page size (FR-KBN-036, D33).
                    assert_eq!(
                        (
                            &arg["type"],
                            &arg["minimum"],
                            &arg["maximum"],
                            &arg["default"]
                        ),
                        (&json!("integer"), &json!(1), &json!(65_535), &Value::Null)
                    );
                } else if arg["name"] == "--limit" {
                    let cards = command["path"] == json!(["board", "cards"]);
                    assert_eq!(
                        (
                            &arg["type"],
                            &arg["minimum"],
                            &arg["maximum"],
                            &arg["default"]
                        ),
                        (
                            &json!("integer"),
                            &json!(1),
                            &json!(1_000),
                            &json!(if cards { 50 } else { 100 })
                        ),
                        "{}",
                        command["path"]
                    );
                    seen += 1;
                }
            }
        }
        assert!(seen >= 10, "{seen}");
    }

    /// FR-CLI-022 (testing.md, Pagination tests, CLI): every command that returns a page takes
    /// `--limit` and `--offset`, all but `board cards` `--order`; one shape `Page<T>` describes
    /// every page; the document names no cursor.
    #[test]
    fn fr_cli_022_every_page_is_read_by_limit_and_offset() {
        let doc = document();
        let mut pages = 0;
        for command in doc["commands"].as_array().unwrap() {
            let has = |name: &str| {
                command["arguments"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|a| a["name"] == name)
            };
            assert!(!has("--after"), "{}", command["path"]);
            let page = command["output"].as_str().unwrap().starts_with("Page<");
            assert_eq!(has("--offset"), page, "{}", command["path"]);
            assert_eq!(
                has("--order"),
                page && command["path"] != json!(["board", "cards"]),
                "{}",
                command["path"]
            );
            if !page {
                continue;
            }
            pages += 1;
            let path = command["path"].as_array().unwrap();
            let (group, verb) = (path[0].as_str().unwrap(), path[1].as_str().unwrap());
            assert!(has("--limit"), "{group} {verb}");
            let offset = argument_doc(command, "--offset");
            assert_eq!(
                (&offset["type"], &offset["minimum"], &offset["default"]),
                (&json!("integer"), &json!(0), &json!(0)),
                "{group} {verb}"
            );
            assert!(offset.get("maximum").is_none(), "{group} {verb}");
            if has("--order") {
                assert_eq!(argument_doc(command, "--order")["default"], "asc");
            }
            let part = select(Some(group), Some(verb)).expect("selected");
            assert!(part["conventions"]["pagination"].is_string());
            assert_eq!(
                part["shapes"]["Page<T>"],
                json!({"items": "[T]", "total": "integer", "limit": "integer", "offset": "integer"}),
                "{group} {verb}"
            );
        }
        assert_eq!(pages, 10);
        let board_show = select(Some("board"), Some("show")).expect("board show");
        assert!(
            board_show["shapes"]["Page<T>"].is_object(),
            "columns[].cards"
        );
        let text = doc.to_string();
        for gone in ["--after", "\"next\"", "cursor", "BOARD_CURSOR_STALE"] {
            assert!(!text.contains(gone), "{gone}");
        }
    }

    /// LA36: the special values of each filter option are those of `planner-api-types`, and its help
    /// names them all; an operator that takes none has none.
    #[test]
    fn the_special_values_of_the_filter_options_are_named_in_the_help() {
        assert_eq!(special_values("sprint"), ["None", "Any", "Current"]);
        assert_eq!(special_values("not-release"), ["Unreleased", "Released"]);
        assert_eq!(special_values("or-assignee"), ["Me"]);
        assert!(special_values("or-tag").is_empty() && special_values("order").is_empty());
        let doc = document();
        let mut seen = 0;
        for command in doc["commands"].as_array().unwrap() {
            for arg in command["arguments"].as_array().unwrap() {
                let Some(specials) = arg["special_values"].as_array() else {
                    continue;
                };
                let help = arg["description"].as_str().unwrap();
                for special in specials {
                    seen += 1;
                    assert!(help.contains(special.as_str().unwrap()), "{arg}");
                }
            }
        }
        assert!(seen >= 20, "{seen}");
        let texts = doc.to_string();
        for text in [
            "over 2 MiB",
            "after 30 days",
            "(None, Any, Me, Current, Unreleased, Released)",
        ] {
            assert!(texts.contains(text), "{text}");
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
