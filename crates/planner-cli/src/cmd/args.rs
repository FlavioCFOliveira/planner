//! Arguments and helpers shared by the noun modules (cli.md, Command map).
//!
//! Every project-scoped command takes `--project <name>`; every list command takes `--after`,
//! `--limit` and `--order` and prints the API's `{"items", "next"}` unchanged (web-api.md
//! Pagination).

use std::fs;
use std::io::{self, Read};
use std::path::Path;

use clap::{Args, ValueEnum};
use serde::Serialize;

use crate::client::ApiRequest;
use crate::cmd::designators::{self, PageLimit, UserArg};
use crate::output::{CliError, DetailRewrite, DetailText, ErrorCode};

/// `--project <name>`: the project the command acts in (web-api.md W6).
#[derive(Debug, Args)]
pub struct ProjectArg {
    /// Project name.
    #[arg(long, value_name = "NAME")]
    pub project: String,
}

/// The help of every `--limit` (web-api.md W3, Pagination).
pub const LIMIT_HELP: &str = "Page size: a whole number from 1 to 200 (default 50); any other \
                              value is refused before sending (USAGE).";

/// The keyset page of a list ordered by id (web-api.md Pagination).
#[derive(Debug, Args)]
pub struct PageArgs {
    /// Start after this id, exclusive: the `next` of the previous page; an empty page or
    /// `next: null` ends the listing.
    #[arg(long, value_name = "ID", value_parser = designators::page_cursor)]
    pub after: Option<u32>,
    #[arg(
        long,
        value_name = "N",
        default_value_t = PageLimit::DEFAULT,
        value_parser = designators::page_limit,
        allow_negative_numbers = true,
        help = LIMIT_HELP
    )]
    pub limit: PageLimit,
    /// Order by id.
    #[arg(long, value_enum, default_value_t = Order::Asc)]
    pub order: Order,
}

impl PageArgs {
    /// Adds `after`, `limit` and `order` to `request`.
    #[must_use]
    pub fn apply(&self, request: ApiRequest) -> ApiRequest {
        request
            .query_opt("after", self.after)
            .query("limit", self.limit)
            .query("order", self.order.as_str())
    }
}

/// The order of a list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Order {
    /// Ascending.
    Asc,
    /// Descending; `--after` then pages backwards.
    Desc,
}

impl Order {
    /// The query value.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Asc => "asc",
            Self::Desc => "desc",
        }
    }
}

/// The Sprint and Release filters of the project views (FR-VIEW-006, FR-KBN-018).
#[derive(Debug, Args)]
pub struct FilterArgs {
    /// Only Work Items of this Sprint id.
    #[arg(long, value_name = "ID", value_parser = designators::sprint_id)]
    pub sprint: Option<u16>,
    /// Only Work Items of this Release id.
    #[arg(long, value_name = "ID", value_parser = designators::release_id)]
    pub release: Option<u16>,
}

impl FilterArgs {
    /// Adds `sprint` and `release` to `request` when given.
    #[must_use]
    pub fn apply(&self, request: ApiRequest) -> ApiRequest {
        request
            .query_opt("sprint", self.sprint)
            .query_opt("release", self.release)
    }
}

/// The help of every assignee argument (cli.md, Assignee arguments, C23).
pub const ASSIGNEE_HELP: &str = "The user: user id (digits only; planner member list --project \
                                 <NAME> lists the members with their user ids) or the user's \
                                 e-mail address, compared ignoring letter case among active \
                                 users; no match is NOT_FOUND (exit 5), several are \
                                 ACC_USER_AMBIGUOUS with matching_users (exit 6).";

/// The assignee filter of `wi list`, `board show` and `board cards` (FR-VIEW-034, FR-KBN-032;
/// cli.md, Assignee arguments, C23): `--assignee <USER>` or `--no-assignee`, never both.
#[derive(Debug, Args)]
pub struct AssigneeFilterArgs {
    /// Only Work Items assigned to this user, whatever the user's current role or state
    /// (former members included): user id (digits only; planner member list --project <NAME>
    /// lists the members with their user ids) or the user's e-mail address, compared ignoring
    /// letter case among active users; an unknown user id is `NOT_FOUND` with `user_id` (exit 5).
    #[arg(
        long,
        value_name = "USER",
        value_parser = designators::assignee_user,
        conflicts_with = "no_assignee"
    )]
    pub assignee: Option<UserArg>,
    /// Only Work Items with no assignee.
    #[arg(long)]
    pub no_assignee: bool,
}

impl AssigneeFilterArgs {
    /// Adds `assignee` (a user id as is, an e-mail address percent-encoded) or
    /// `no_assignee=true` to `request` when given.
    #[must_use]
    pub fn apply(&self, request: ApiRequest) -> ApiRequest {
        let request = request.query_opt("assignee", self.assignee.as_ref().map(UserArg::segment));
        if self.no_assignee {
            request.query("no_assignee", "true")
        } else {
            request
        }
    }
}

/// The `detail` of FR-CLI-019 for an assignee argument whose value `value`, not a user id, is
/// the `email` of no active user, in `project` (cli.md, Assignee arguments): it states both
/// readings and names `planner member list`, which lists the project's members with their user
/// ids (FR-CLI-019, FR-ACC-027).
#[must_use]
pub fn assignee_not_found_rewrite(project: &str, value: &str) -> DetailRewrite {
    DetailRewrite {
        status: 404,
        requirement: "FR-CLI-019",
        detail: DetailText::Replace(format!(
            "'{value}' is not a user id (a user id is digits only) and no active user has it as \
             e-mail address; designate the user by user id or e-mail address: run planner \
             member list --project {project} to list the project's members with their user ids."
        )),
    }
}

/// The body of a bulk assignment or unassignment, `{"wiids": [...]}` (web-api.md, Bulk
/// assignment, W11): the ids in the order given, repeats included, so that the server reports a
/// repeated id as a failure (FR-SPR-027, FR-REL-024).
#[derive(Debug, Serialize)]
struct BulkAssignment<'a> {
    wiids: &'a [u32],
}

/// `POST projects/{p}/{collection}/{id}/{verb}` with the body `{"wiids": [...]}`: a bulk
/// assignment (`verb` `assign`) or unassignment (`unassign`) of Work Items to a Sprint or a
/// Release (`collection` `sprints` or `releases`).
pub fn bulk_request(
    project: &ProjectArg,
    collection: &str,
    id: u16,
    verb: &str,
    wiids: &[u32],
) -> Result<ApiRequest, CliError> {
    let id = id.to_string();
    Ok(
        ApiRequest::post(&["projects", &project.project, collection, &id, verb])
            .json(body(&BulkAssignment { wiids })?),
    )
}

/// The value of a `PATCH` member from a `--<field>` / `--clear-<field>` pair: omitted
/// (`None`, unchanged), `null` (`Some(None)`, cleared) or a value (web-api.md Representation,
/// Update).
#[allow(
    clippy::option_option,
    reason = "PATCH: omitted is unchanged, null clears (web-api.md Representation)"
)]
#[must_use]
pub fn patch<T>(value: Option<T>, clear: bool) -> Option<Option<T>> {
    if clear { Some(None) } else { value.map(Some) }
}

/// A request body as JSON.
pub fn body<T: Serialize>(value: &T) -> Result<serde_json::Value, CliError> {
    serde_json::to_value(value).map_err(|e| {
        CliError::new(
            ErrorCode::IoError,
            format!("cannot serialise the request: {e}"),
        )
    })
}

/// A long text given inline or read from a file (`-` = stdin): the inline value when given,
/// else the file's content, else `None`.
///
/// Errors: the file or stdin cannot be read, or is not UTF-8 (exit 8, `IO_ERROR`).
pub fn text(inline: Option<String>, file: Option<&Path>) -> Result<Option<String>, CliError> {
    if inline.is_some() {
        return Ok(inline);
    }
    let Some(path) = file else {
        return Ok(None);
    };
    let read = if path == Path::new("-") {
        let mut text = String::new();
        io::stdin().lock().read_to_string(&mut text).map(|_| text)
    } else {
        fs::read_to_string(path)
    };
    read.map(Some).map_err(|e| {
        let source = if path == Path::new("-") {
            "stdin".to_owned()
        } else {
            path.display().to_string()
        };
        CliError::new(ErrorCode::IoError, format!("cannot read {source}: {e}"))
    })
}
