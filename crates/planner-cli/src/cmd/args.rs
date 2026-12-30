//! Arguments and helpers shared by the noun modules (cli.md, Command map).
//!
//! Every project-scoped command takes `--project <name>`; every command that returns a
//! paged list takes `--limit` and `--offset` (FR-CLI-022) and, except `board cards`, `--order`,
//! and prints the API's `{"items", "total", "limit", "offset"}` unchanged (web-api.md
//! Pagination).

use std::fs;
use std::io::{self, Read};
use std::path::Path;

use std::collections::{BTreeMap, BTreeSet};

use clap::Args;
use planner_api_types::dto::BulkAssignmentRequest;
use planner_api_types::limits::FILTER_NO_ASSIGNEE;
use serde::Serialize;

use crate::client::ApiRequest;
use crate::cmd::designators::{
    CardLimit, FilterParent, FilterRelease, FilterSprint, FilterTag, FilterUser, Id16, Id32,
    PageLimit, PageOffset,
};
use crate::limits::{Choice, KIND, ORDER};
use crate::output::{CliError, DetailRewrite, DetailText, ErrorCode};

/// `--project <name>`: the project the command acts in (web-api.md W6).
#[derive(Debug, Args)]
pub struct ProjectArg {
    /// Project name.
    #[arg(long, value_name = "NAME")]
    pub project: String,
}

/// The interval of a paged list (FR-CLI-022; web-api.md W3, Pagination). An omitted option is
/// not sent: the default is the server's.
#[derive(Debug, Args)]
pub struct IntervalArgs {
    /// Page size: a whole number from 1 to {page-limit-max} (default {page-limit-default}).
    #[arg(long, value_name = "N")]
    limit: Option<PageLimit>,
    /// Elements to skip from the start of the list: a whole number of at least 0 (default 0).
    /// Next page: offset + limit of this one, while below total; at or beyond total the page
    /// is empty (exit 0).
    #[arg(long, value_name = "N")]
    offset: Option<PageOffset>,
}

impl IntervalArgs {
    /// Adds `limit` and `offset` to `request` when given.
    #[must_use]
    pub fn apply(&self, request: ApiRequest) -> ApiRequest {
        request
            .query_opt("limit", self.limit.as_ref())
            .query_opt("offset", self.offset.as_ref())
    }
}

/// The interval of the cards of a board column: as [`IntervalArgs`], with the default of the column
/// (FR-PLT-033, FR-CLI-022).
#[derive(Debug, Args)]
pub struct CardIntervalArgs {
    /// Page size: a whole number from 1 to {page-limit-max} (default {card-limit-default}).
    #[arg(long, value_name = "N")]
    limit: Option<CardLimit>,
    /// Cards to skip from the start of the column: a whole number of at least 0 (default 0).
    /// Next page: offset + limit of this one, while below total; at or beyond total the page
    /// is empty (exit 0).
    #[arg(long, value_name = "N")]
    offset: Option<PageOffset>,
}

impl CardIntervalArgs {
    /// Adds `limit` and `offset` to `request` when given.
    #[must_use]
    pub fn apply(&self, request: ApiRequest) -> ApiRequest {
        request
            .query_opt("limit", self.limit.as_ref())
            .query_opt("offset", self.offset.as_ref())
    }
}

/// The page of a list ordered by id (web-api.md Pagination).
#[derive(Debug, Args)]
pub struct PageArgs {
    #[command(flatten)]
    interval: IntervalArgs,
    /// Order by id (default asc).
    #[arg(long, value_name = "ORDER", value_parser = ORDER)]
    order: Option<Choice>,
}

impl PageArgs {
    /// Adds `limit`, `offset` and `order` to `request` when given.
    #[must_use]
    pub fn apply(&self, request: ApiRequest) -> ApiRequest {
        self.interval
            .apply(request)
            .query_opt("order", self.order.as_ref().map(|order| &order.0))
    }
}

/// Adds the filter of a list with one field and a free text to `request`, each value as given: the
/// `values` of `field`, then those of `search` (FR-CLI-027, FR-CLI-028).
#[must_use]
pub fn list_filter(
    request: ApiRequest,
    field: &'static str,
    values: &[Choice],
    search: &[String],
) -> ApiRequest {
    let request = values
        .iter()
        .fold(request, |request, value| request.query(field, &value.0));
    search
        .iter()
        .fold(request, |request, text| request.query("search", text))
}

/// The Sprint and Release filters of the Gantt chart (FR-VIEW-006): ids only.
#[derive(Debug, Args)]
pub struct FilterArgs {
    /// Only Work Items of this Sprint id.
    #[arg(long, value_name = "ID")]
    pub sprint: Option<Id16>,
    /// Only Work Items of this Release id.
    #[arg(long, value_name = "ID")]
    pub release: Option<Id16>,
}

impl FilterArgs {
    /// Adds `sprint` and `release` to `request` when given.
    #[must_use]
    pub fn apply(&self, request: ApiRequest) -> ApiRequest {
        request
            .query_opt("sprint", self.sprint.as_ref())
            .query_opt("release", self.release.as_ref())
    }
}

/// The help of every assignee argument (cli.md, Assignee arguments, C23).
pub const ASSIGNEE_HELP: &str = "The user: user id (digits only; planner member list --project \
                                 <NAME> lists the members with their user ids) or the user's \
                                 e-mail address, compared ignoring letter case among active \
                                 users; no match is NOT_FOUND (exit 5), several are \
                                 ACC_USER_AMBIGUOUS with matching_users (exit 6).";

/// The filter options of `wi list`, `board show` and `board cards` but `--state` and
/// `--search` (FR-CLI-001, FR-VIEW-035…046, FR-KBN-034; cli.md, Filter options, C24): one
/// repeatable option per filter key, each value sent as one query pair, in the order given.
/// Options of different keys and the free text combine with AND; `--x` is "is", `--not-x` "is
/// not one of", `--or-x` "is one of"; a repeated `--tag` means every tag given; at most
/// 20 tokens and 50 values per option; `None` and `Any` only with the plain option and alone.
#[derive(Debug, Args)]
pub struct WorkItemFilterArgs {
    /// Only Work Items assigned to this user, whatever the user's current role or state;
    /// repeating it is refused (`SINGLE_VALUE`). USER: user id, e-mail address, or None (no
    /// assignee), Any (an assignee), Me (the user of the token), exact.
    #[arg(long = "assignee", value_name = "USER")]
    pub assignee: Vec<FilterUser>,
    /// Only Work Items assigned to none of these users (no assignee included); repeatable.
    /// USER: user id, e-mail address or Me.
    #[arg(long = "not-assignee", value_name = "USER")]
    pub not_assignee: Vec<FilterUser>,
    /// Only Work Items assigned to one of these users; repeatable. USER: user id, e-mail
    /// address or Me.
    #[arg(long = "or-assignee", value_name = "USER")]
    pub or_assignee: Vec<FilterUser>,
    /// Only Work Items with no assignee: the same as --assignee None.
    #[arg(long)]
    pub no_assignee: bool,
    /// Only Work Items that have this tag; repeat for every tag given (all of them). TAG: tag id
    /// or written form (name, or `name::value`), or None (no tag), Any (a tag), exact.
    #[arg(long = "tag", value_name = "TAG")]
    pub tag: Vec<FilterTag>,
    /// Only Work Items that have none of these tags; repeatable. TAG: tag id or written form.
    #[arg(long = "not-tag", value_name = "TAG")]
    pub not_tag: Vec<FilterTag>,
    /// Only Work Items that have at least one of these tags; repeatable. TAG: tag id or written
    /// form.
    #[arg(long = "or-tag", value_name = "TAG")]
    pub or_tag: Vec<FilterTag>,
    /// Only Work Items of this Sprint. SPRINT: Sprint id, or None (no Sprint), Any (a Sprint),
    /// Current (the active Sprint), exact.
    #[arg(long = "sprint", value_name = "SPRINT")]
    pub sprint: Vec<FilterSprint>,
    /// Only Work Items not of this Sprint (no Sprint included). SPRINT: Sprint id or Current.
    #[arg(long = "not-sprint", value_name = "SPRINT")]
    pub not_sprint: Vec<FilterSprint>,
    /// Only Work Items of this Release. RELEASE: Release id, or None (no Release), Any (a
    /// Release), Unreleased, Released, exact.
    #[arg(long = "release", value_name = "RELEASE")]
    pub release: Vec<FilterRelease>,
    /// Only Work Items not of this Release (no Release included). RELEASE: Release id,
    /// Unreleased or Released.
    #[arg(long = "not-release", value_name = "RELEASE")]
    pub not_release: Vec<FilterRelease>,
    /// Only Work Items of these types (any of them); repeatable.
    #[arg(long = "kind", value_name = "KIND", value_parser = KIND)]
    pub kind: Vec<Choice>,
    /// Only Work Items of none of these types; repeatable.
    #[arg(long = "not-kind", value_name = "KIND", value_parser = KIND)]
    pub not_kind: Vec<Choice>,
    /// Only Work Items of one of these types; repeatable.
    #[arg(long = "or-kind", value_name = "KIND", value_parser = KIND)]
    pub or_kind: Vec<Choice>,
    /// Only the children of this Work Item. PARENT: Work Item id, or None (no parent), Any (a
    /// parent), exact.
    #[arg(long = "parent", value_name = "PARENT")]
    pub parent: Vec<FilterParent>,
    /// Only Work Items that are not children of this Work Item (no parent included). PARENT:
    /// Work Item id.
    #[arg(long = "not-parent", value_name = "PARENT")]
    pub not_parent: Vec<FilterParent>,
}

impl WorkItemFilterArgs {
    /// The tag ids among the tag options, as given, to resolve to their written forms (cli.md,
    /// Tag arguments, Filter).
    #[must_use]
    pub fn tag_ids(&self) -> BTreeSet<&str> {
        self.tag
            .iter()
            .chain(&self.not_tag)
            .chain(&self.or_tag)
            .filter_map(FilterTag::id)
            .collect()
    }

    /// The e-mail addresses among the user options, in the order given.
    #[must_use]
    pub fn emails(&self) -> Vec<&str> {
        self.assignee
            .iter()
            .chain(&self.not_assignee)
            .chain(&self.or_assignee)
            .filter_map(FilterUser::email)
            .collect()
    }

    /// Adds one query pair per value to `request`, key by key (cli.md, Filter options):
    /// `assignee`, `not[assignee]`, `or[assignee]`, `tag`, `not[tag]`, `or[tag]`, `sprint`,
    /// `not[sprint]`, `release`, `not[release]`, `kind`, `not[kind]`, `or[kind]`, `parent`,
    /// `not[parent]`; `--no-assignee` sends `assignee=None`. A tag id is sent as its written
    /// form, from `written` (the ids resolved).
    #[must_use]
    pub fn apply(&self, request: ApiRequest, written: &BTreeMap<String, String>) -> ApiRequest {
        let tag_value = |tag: &FilterTag| written.get(&tag.0).unwrap_or(&tag.0).clone();
        let mut request = request;
        let users: [(&'static str, &[FilterUser]); 3] = [
            ("assignee", &self.assignee),
            ("not[assignee]", &self.not_assignee),
            ("or[assignee]", &self.or_assignee),
        ];
        for (key, values) in users {
            for value in values {
                request = request.query(key, &value.0);
            }
        }
        if self.no_assignee {
            request = request.query("assignee", FILTER_NO_ASSIGNEE);
        }
        let tags: [(&'static str, &[FilterTag]); 3] = [
            ("tag", &self.tag),
            ("not[tag]", &self.not_tag),
            ("or[tag]", &self.or_tag),
        ];
        for (key, values) in tags {
            for value in values {
                request = request.query(key, tag_value(value));
            }
        }
        for value in &self.sprint {
            request = request.query("sprint", &value.0);
        }
        for value in &self.not_sprint {
            request = request.query("not[sprint]", &value.0);
        }
        for value in &self.release {
            request = request.query("release", &value.0);
        }
        for value in &self.not_release {
            request = request.query("not[release]", &value.0);
        }
        let kinds: [(&'static str, &[Choice]); 3] = [
            ("kind", &self.kind),
            ("not[kind]", &self.not_kind),
            ("or[kind]", &self.or_kind),
        ];
        for (key, values) in kinds {
            for value in values {
                request = request.query(key, &value.0);
            }
        }
        for value in &self.parent {
            request = request.query("parent", &value.0);
        }
        for value in &self.not_parent {
            request = request.query("not[parent]", &value.0);
        }
        request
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

/// The `detail` of FR-CLI-015 for the 404 of a tag that `project` does not have (cli.md, Tag
/// arguments): it names the tags that the refusal names, and `planner tag list`. `requirement` is
/// FR-TAG-021, or FR-WI-039 for the creation of a Work Item.
#[must_use]
pub fn tag_not_found_rewrite(project: &str, requirement: &'static str) -> DetailRewrite {
    DetailRewrite {
        status: 404,
        requirement,
        detail: DetailText::Tags {
            project: project.to_owned(),
        },
    }
}

/// The `detail` of FR-CLI-015 (cli.md, Tag arguments): the tags `given` name none of `project`.
#[must_use]
pub fn tag_not_found_detail(project: &str, given: &[&str]) -> String {
    format!(
        "No tag of project {project} is written {}; run planner tag list --project {project} for \
         the valid tags.",
        given.join(", ")
    )
}

/// `POST projects/{p}/{collection}/{id}/{verb}` with the body `{"wiids": [...]}`: a bulk
/// assignment (`verb` `assign`) or unassignment (`unassign`) of Work Items to a Sprint or a
/// Release (`collection` `sprints` or `releases`): the ids in the order given, repeats included,
/// which the server refuses (web-api.md, W11; FR-SPR-027, FR-REL-024).
pub fn bulk_request(
    project: &ProjectArg,
    collection: &str,
    Id16(id): &Id16,
    verb: &str,
    wiids: Vec<Id32>,
) -> Result<ApiRequest, CliError> {
    let wiids = BulkAssignmentRequest {
        wiids: Some(wiids.into_iter().map(Id32::number).collect()),
    };
    Ok(ApiRequest::post(&["projects", &project.project, collection, id, verb]).json(body(&wiids)?))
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
