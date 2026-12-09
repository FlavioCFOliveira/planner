//! `release`: list, show, create, update, delete, release, assign, unassign (FR-REL-*; bulk
//! assignment: FR-REL-022…026, web-api.md W11).

use clap::{Args, Subcommand};
use planner_api_types::dto::{ReleaseCreateRequest, ReleasePatchRequest, ReleaseReleaseRequest};

use crate::client::ApiRequest;
use crate::cmd::Context;
use crate::cmd::args::{self, PageArgs, ProjectArg};
use crate::cmd::designators;
use crate::exit::Exit;
use crate::output::CliError;
use crate::schema::{Meta, Sends};

/// `planner release <verb>`.
#[derive(Debug, Subcommand)]
pub enum ReleaseCommand {
    /// List the project's Releases by id (a page).
    List(ListArgs),
    /// Show a Release.
    Show(IdArgs),
    /// Create a Release, unreleased.
    Create(CreateArgs),
    /// Change an unreleased Release's fields; omitted fields are unchanged.
    Update(UpdateArgs),
    /// Delete a Release that has no Work Items and is not released.
    ///
    /// Refused with `REL_HAS_ITEMS` while Work Items are assigned to it; the problem's
    /// `assigned_items` lists their ids, open and closed, ascending (FR-REL-016). Unassign them
    /// first with `planner release unassign <id> --project <p> --wi <id> ...`.
    Delete(IdArgs),
    /// Release a Release: set its release date; all its Work Items must be closed.
    ///
    /// Refused with `REL_OPEN_ITEMS` while a Work Item of the Release is open; the problem's
    /// `open_items` lists the open ids, ascending (FR-REL-005). Close them, or move them first
    /// to another Release with `planner release assign <other-id> --project <p> --wi <id> ...`
    /// (or out of this one with `planner release unassign <this-id> --project <p> --wi <id>
    /// ...`). Also refused with `REL_DATE_IN_FUTURE` for a date after today (UTC) and
    /// `REL_FROZEN` for a Release already released.
    Release(ReleaseArgs),
    /// Assign Work Items to this Release, all-or-nothing; prints {changed, unchanged}.
    ///
    /// One all-or-nothing operation (FR-REL-022, FR-REL-024): each --wi leaves its current Release for this one under the rules of a
    /// single assignment (no Issue; neither this Release nor its current one released); one
    /// already in this Release is accepted unchanged. Prints {changed, unchanged}, the ids in
    /// request order. If any item fails, nothing changes and the 409 `REL_BULK_REFUSED` problem
    /// lists every failing item in failures: [{wiid, code, requirement}], code `REPEATED`,
    /// `NOT_FOUND`, `REL_KIND_NOT_ALLOWED` or `REL_ASSIGNMENT_FROZEN`; a `REL_ASSIGNMENT_FROZEN`
    /// entry also gives `released_release`: the id of the item's current Release when that one
    /// is released, null when this Release is the released one (FR-REL-015).
    Assign(BulkArgs),
    /// Remove Work Items from this Release, all-or-nothing; prints {changed, unchanged}.
    ///
    /// One all-or-nothing operation (FR-REL-023, FR-REL-024): each --wi must be in this Release, which must not be released; its release
    /// becomes null. Prints {changed, unchanged}, the ids in request order (unchanged is empty:
    /// an item not in the Release fails). If any item fails, nothing changes and the 409
    /// `REL_BULK_REFUSED` problem lists every failing item in failures: [{wiid, code,
    /// requirement}], code `REPEATED`, `NOT_FOUND`, `REL_NOT_ASSIGNED` or `REL_ASSIGNMENT_FROZEN`;
    /// a `REL_ASSIGNMENT_FROZEN` entry also gives `released_release`, this Release's id
    /// (FR-REL-015).
    Unassign(BulkArgs),
}

/// `release list`.
#[derive(Debug, Args)]
pub struct ListArgs {
    #[command(flatten)]
    project: ProjectArg,
    #[command(flatten)]
    page: PageArgs,
}

/// A command on one Release.
#[derive(Debug, Args)]
pub struct IdArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Release id.
    #[arg(value_parser = designators::release_id)]
    id: u16,
}

/// `release assign` and `release unassign`.
#[derive(Debug, Args)]
pub struct BulkArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Release id.
    #[arg(value_parser = designators::release_id)]
    id: u16,
    /// Work Item id; repeat --wi for each Work Item (at least one): --wi 39 --wi 31. Sent in the
    /// order given as the API field `wiids`, the name a refusal gives it (errors[].field); an
    /// id given twice fails as `REPEATED`.
    #[arg(
        long = "wi",
        value_name = "ID",
        required = true,
        value_parser = designators::repeated_work_item_id
    )]
    wis: Vec<u32>,
}

/// `release create`.
#[derive(Debug, Args)]
pub struct CreateArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Name (its version), unique in the project (case and accents ignored).
    #[arg(long, value_name = "TEXT")]
    name: String,
    /// Description.
    #[arg(long, value_name = "TEXT")]
    desc: Option<String>,
    /// Planned release date, YYYY-MM-DD (UTC).
    #[arg(long, value_name = "DATE")]
    plandt: Option<String>,
}

/// `release update`: `releaseddt` is set only by `release release` (FR-REL-013, FR-REL-019).
#[derive(Debug, Args)]
pub struct UpdateArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Release id.
    #[arg(value_parser = designators::release_id)]
    id: u16,
    /// New name.
    #[arg(long, value_name = "TEXT")]
    name: Option<String>,
    /// New description.
    #[arg(long, value_name = "TEXT")]
    desc: Option<String>,
    /// Clear the description (sends null).
    #[arg(long, conflicts_with = "desc")]
    clear_desc: bool,
    /// New planned release date, YYYY-MM-DD (UTC).
    #[arg(long, value_name = "DATE")]
    plandt: Option<String>,
    /// Clear the planned release date (sends null).
    #[arg(long, conflicts_with = "plandt")]
    clear_plandt: bool,
}

/// `release release`.
#[derive(Debug, Args)]
pub struct ReleaseArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Release id.
    #[arg(value_parser = designators::release_id)]
    id: u16,
    /// Release date, YYYY-MM-DD (UTC), not after today.
    #[arg(long, value_name = "DATE")]
    releaseddt: String,
}

/// The output and codes of each verb (`planner schema`).
pub const META: &[Meta] = &[
    Meta {
        verb: "list",
        output: "Page<Release>",
        sends: Sends::Get,
        codes: &[],
        field_codes: &[],
    },
    Meta {
        verb: "show",
        output: "Release",
        sends: Sends::Get,
        codes: &[],
        field_codes: &[],
    },
    Meta {
        verb: "create",
        output: "Release",
        sends: Sends::WriteBody,
        codes: &["REL_NAME_TAKEN", "ID_SPACE_EXHAUSTED", "VALIDATION_FAILED"],
        field_codes: &["REQUIRED", "TOO_LONG", "MALFORMED"],
    },
    Meta {
        verb: "update",
        output: "Release",
        sends: Sends::WriteBody,
        codes: &["REL_NAME_TAKEN", "REL_FROZEN", "VALIDATION_FAILED"],
        field_codes: &["REQUIRED", "TOO_LONG", "MALFORMED"],
    },
    Meta {
        verb: "delete",
        output: "{}",
        sends: Sends::Write,
        codes: &["REL_HAS_ITEMS", "REL_DELETE_RELEASED"],
        field_codes: &[],
    },
    Meta {
        verb: "release",
        output: "Release",
        sends: Sends::WriteBody,
        codes: &[
            "REL_OPEN_ITEMS",
            "REL_DATE_IN_FUTURE",
            "REL_FROZEN",
            "VALIDATION_FAILED",
        ],
        field_codes: &["REQUIRED", "MALFORMED"],
    },
    Meta {
        verb: "assign",
        output: "BulkAssignment",
        sends: Sends::WriteBody,
        codes: &["REL_BULK_REFUSED"],
        field_codes: &[],
    },
    Meta {
        verb: "unassign",
        output: "BulkAssignment",
        sends: Sends::WriteBody,
        codes: &["REL_BULK_REFUSED"],
        field_codes: &[],
    },
];

/// Runs a `release` command.
pub fn run(command: ReleaseCommand, ctx: &Context) -> Result<Exit, CliError> {
    ctx.call(&request(command)?)
}

/// The request of a `release` command.
pub(super) fn request(command: ReleaseCommand) -> Result<ApiRequest, CliError> {
    Ok(match command {
        ReleaseCommand::List(a) => a.page.apply(ApiRequest::get(&[
            "projects",
            &a.project.project,
            "releases",
        ])),
        ReleaseCommand::Show(a) => ApiRequest::get(&release(&a.project, a.id, None)),
        ReleaseCommand::Create(a) => {
            let body = ReleaseCreateRequest {
                name: Some(a.name),
                desc: a.desc,
                plandt: a.plandt,
                releaseddt: None,
            };
            ApiRequest::post(&["projects", &a.project.project, "releases"]).json(args::body(&body)?)
        }
        ReleaseCommand::Update(a) => {
            let body = ReleasePatchRequest {
                name: a.name,
                desc: args::patch(a.desc, a.clear_desc),
                plandt: args::patch(a.plandt, a.clear_plandt),
                releaseddt: None,
            };
            ApiRequest::patch(&release(&a.project, a.id, None)).json(args::body(&body)?)
        }
        ReleaseCommand::Delete(a) => ApiRequest::delete(&release(&a.project, a.id, None)),
        ReleaseCommand::Release(a) => {
            let body = ReleaseReleaseRequest {
                releaseddt: Some(a.releaseddt),
            };
            ApiRequest::post(&release(&a.project, a.id, Some("release"))).json(args::body(&body)?)
        }
        ReleaseCommand::Assign(a) => {
            args::bulk_request(&a.project, "releases", a.id, "assign", &a.wis)?
        }
        ReleaseCommand::Unassign(a) => {
            args::bulk_request(&a.project, "releases", a.id, "unassign", &a.wis)?
        }
    })
}

/// `projects/{p}/releases/{id}[/{action}]`.
fn release(project: &ProjectArg, id: u16, action: Option<&str>) -> Vec<String> {
    let mut path = vec![
        "projects".to_owned(),
        project.project.clone(),
        "releases".to_owned(),
        id.to_string(),
    ];
    path.extend(action.map(str::to_owned));
    path
}

#[cfg(test)]
mod tests {
    use clap::error::ErrorKind;
    use reqwest::Method;
    use serde_json::json;

    use super::*;
    use crate::cmd::Command;
    use crate::cmd::testing::{parse, target};

    fn release_request(args: &[&str]) -> ApiRequest {
        match parse(args) {
            Ok(Command::Release(verb)) => request(verb).expect("request"),
            other => panic!("not a release command: {other:?}"),
        }
    }

    /// web-api.md W11: one POST per direction, body {"wiids": [...]} in the order given,
    /// repeats included (the server reports them, FR-REL-024).
    #[test]
    fn bulk_commands_send_the_ids_in_order() {
        for verb in ["assign", "unassign"] {
            let request = release_request(&[
                "release",
                verb,
                "--project",
                "p1",
                "4",
                "--wi",
                "12",
                "--wi",
                "3",
                "--wi",
                "12",
            ]);
            assert_eq!(request.method(), Method::POST, "{verb}");
            assert_eq!(
                target(&request),
                format!("/api/v1/projects/p1/releases/4/{verb}")
            );
            assert_eq!(
                request.body(),
                Some(&json!({"wiids": [12, 3, 12]})),
                "{verb}"
            );
        }
    }

    /// At least one --wi: none is a parse error (USAGE, exit 2), so no request is built.
    #[test]
    fn bulk_commands_require_a_work_item() {
        for verb in ["assign", "unassign"] {
            let err = parse(&["release", verb, "--project", "p1", "4"]).expect_err("refused");
            assert_eq!(err.kind(), ErrorKind::MissingRequiredArgument, "{verb}");
        }
    }
}
