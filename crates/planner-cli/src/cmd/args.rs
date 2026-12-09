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
use crate::cmd::designators::{self, PageLimit};
use crate::output::{CliError, ErrorCode};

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
