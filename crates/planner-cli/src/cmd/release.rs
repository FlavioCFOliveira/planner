//! `release`: list, show, create, update, delete, release, assign, unassign (FR-REL-*; bulk
//! assignment: FR-REL-022…026, web-api.md W11).

use clap::{Args, Subcommand};
use planner_api_types::dto::{ReleaseCreateRequest, ReleasePatchRequest, ReleaseReleaseRequest};

use crate::client::ApiRequest;
use crate::cmd::Context;
use crate::cmd::args::{self, PageArgs, ProjectArg};
use crate::cmd::designators::{Id16, Id32};
use crate::exit::Exit;
use crate::limits::{Choice, RELEASE_STATE};
use crate::output::CliError;
use crate::schema::{Meta, Sends};

/// `planner release <verb>`.
#[derive(Debug, Subcommand)]
pub enum ReleaseCommand {
    /// List the project's Releases by id (a page), optionally filtered.
    ///
    /// --state and --search filter the list and combine with AND; without them every Release is
    /// listed. The page's total counts the Releases that pass the filter.
    ///
    /// Example: `planner release list --project <p> --state unreleased --search 1.4`.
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
    /// Assign Work Items to this Release, one by one; exit 9 when any is refused.
    #[command(long_about = concat!(
        "Assign Work Items to this Release: the short form of wi bulk-edit --release <ID>, with the same \
         rules and the same result.\n\n",
        bulk_rules!(),
        "\n\nRefused on its own: an Issue (`REL_KIND_NOT_ALLOWED`); any but those already in it \
         when this Release is released, and one whose current Release is released \
         (`REL_ASSIGNMENT_FROZEN`, whose released_release gives that current Release, null when it is this \
         one).\n\n\
         Refused as a whole: a Release that does not exist (`NOT_FOUND`, exit 5); no Work Item, more \
         than {bulk-items-max} (`LIMIT_EXCEEDED`) or one given twice (`REPEATED`, exit 2)."
    ))]
    Assign(BulkArgs),
    /// Remove Work Items from this Release, one by one; exit 9 when any is refused.
    #[command(long_about = concat!(
        "Remove Work Items from this Release: the short form of wi bulk-edit --clear-release, with the \
         same rules and the same result, for the Work Items of this Release only.\n\n",
        bulk_rules!(),
        "\n\nOne with no Release is accepted unchanged. Refused on its own: one in another Release \
         (`REL_NOT_ASSIGNED`); one in this Release when it is released (`REL_ASSIGNMENT_FROZEN`, whose \
         released_release is its id).\n\n\
         Refused as a whole: a Release that does not exist (`NOT_FOUND`, exit 5); no Work Item, more \
         than {bulk-items-max} (`LIMIT_EXCEEDED`) or one given twice (`REPEATED`, exit 2)."
    ))]
    Unassign(BulkArgs),
}

/// `release list`.
#[derive(Debug, Args)]
pub struct ListArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Only Releases in this state: unreleased (releaseddt null) or released (releaseddt set), in
    /// lower case as written; any other value is refused (`MALFORMED`, FR-REL-031), and so are
    /// two different ones (`SINGLE_VALUE`).
    #[arg(long, value_name = "STATE", value_parser = RELEASE_STATE)]
    state: Vec<Choice>,
    /// Only Releases whose name contains this text, ignoring letter case but not accents;
    /// `#<id>` selects only the Release with that id (quote it in a shell: '#3'); the server trims
    /// the text, and an empty one applies no filter (BR-REL-003); two different texts are
    /// refused (`SINGLE_VALUE`).
    #[arg(long, value_name = "TEXT")]
    search: Vec<String>,
    #[command(flatten)]
    page: PageArgs,
}

/// A command on one Release.
#[derive(Debug, Args)]
pub struct IdArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Release id.
    id: Id16,
}

/// `release assign` and `release unassign`.
#[derive(Debug, Args)]
pub struct BulkArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Release id.
    id: Id16,
    /// Work Item id; repeat --wi for each Work Item (at least one): --wi 39 --wi 31. Sent in the
    /// order given as the API field `wiids`, the name a refusal gives it (errors[].field); an
    /// id given twice refuses the whole operation (`REPEATED`, its duplicates listing them).
    #[arg(long = "wi", value_name = "ID", required = true)]
    wis: Vec<Id32>,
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
    id: Id16,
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
    id: Id16,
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
        // A --state outside its list, or two different values of an option (FR-REL-031).
        codes: &["VALIDATION_FAILED"],
        field_codes: &["MALFORMED", "SINGLE_VALUE"],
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
        field_codes: &["REQUIRED", "TOO_LONG", "MALFORMED", "OUT_OF_RANGE"],
    },
    Meta {
        verb: "update",
        output: "Release",
        sends: Sends::WriteBody,
        codes: &["REL_NAME_TAKEN", "REL_FROZEN", "VALIDATION_FAILED"],
        field_codes: &["REQUIRED", "TOO_LONG", "MALFORMED", "OUT_OF_RANGE"],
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
        field_codes: &["REQUIRED", "MALFORMED", "OUT_OF_RANGE"],
    },
    Meta {
        verb: "assign",
        output: "BulkResult",
        sends: Sends::WriteBody,
        codes: &["WORK_ITEMS_REFUSED", "VALIDATION_FAILED"],
        field_codes: &["MALFORMED", "REPEATED", "LIMIT_EXCEEDED"],
    },
    Meta {
        verb: "unassign",
        output: "BulkResult",
        sends: Sends::WriteBody,
        codes: &["WORK_ITEMS_REFUSED", "VALIDATION_FAILED"],
        field_codes: &["MALFORMED", "REPEATED", "LIMIT_EXCEEDED"],
    },
];

/// Runs a `release` command.
pub fn run(command: ReleaseCommand, ctx: &Context) -> Result<Exit, CliError> {
    let bulk = matches!(
        command,
        ReleaseCommand::Assign(_) | ReleaseCommand::Unassign(_)
    );
    let request = request(command)?;
    if bulk {
        ctx.call_bulk(&request)
    } else {
        ctx.call(&request)
    }
}

/// The request of a `release` command.
pub(super) fn request(command: ReleaseCommand) -> Result<ApiRequest, CliError> {
    Ok(match command {
        ReleaseCommand::List(a) => {
            let list = ApiRequest::get(&["projects", &a.project.project, "releases"]);
            a.page
                .apply(args::list_filter(list, "state", &a.state, &a.search))
        }
        ReleaseCommand::Show(a) => ApiRequest::get(&release(&a.project, &a.id, None)),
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
                name: a.name.map(Some),
                desc: args::patch(a.desc, a.clear_desc),
                plandt: args::patch(a.plandt, a.clear_plandt),
                releaseddt: None,
            };
            ApiRequest::patch(&release(&a.project, &a.id, None)).json(args::body(&body)?)
        }
        ReleaseCommand::Delete(a) => ApiRequest::delete(&release(&a.project, &a.id, None)),
        ReleaseCommand::Release(a) => {
            let body = ReleaseReleaseRequest {
                releaseddt: Some(a.releaseddt),
            };
            ApiRequest::post(&release(&a.project, &a.id, Some("release"))).json(args::body(&body)?)
        }
        ReleaseCommand::Assign(a) => {
            args::bulk_request(&a.project, "releases", &a.id, "assign", a.wis)?
        }
        ReleaseCommand::Unassign(a) => {
            args::bulk_request(&a.project, "releases", &a.id, "unassign", a.wis)?
        }
    })
}

/// `projects/{p}/releases/{id}[/{action}]`.
fn release(project: &ProjectArg, Id16(id): &Id16, action: Option<&str>) -> Vec<String> {
    let mut path = vec![
        "projects".to_owned(),
        project.project.clone(),
        "releases".to_owned(),
        id.clone(),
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

    /// FR-CLI-027, FR-PLT-034: `--state` and `--search` are sent as given, before the page
    /// parameters, one that the server refuses and a repeated one included.
    #[test]
    fn list_sends_the_filter_as_given() {
        for (options, query) in [
            (&[][..], ""),
            (&["--state", "unreleased"], "?state=unreleased"),
            (&["--search", " Pay & go "], "?search=+Pay+%26+go+"),
            (&["--search", "#3"], "?search=%233"),
            (&["--search", ""], "?search="),
            (&["--state", "Closed"], "?state=Closed"),
            (&["--state", "a", "--state", "b"], "?state=a&state=b"),
            (
                &[
                    "--order", "desc", "--limit", "10", "--search", "pay", "--state", "closed",
                ],
                "?state=closed&search=pay&limit=10&order=desc",
            ),
        ] {
            let mut args = vec!["release", "list", "--project", "p1"];
            args.extend(options);
            let request = release_request(&args);
            assert_eq!(request.method(), Method::GET, "{options:?}");
            assert_eq!(
                target(&request),
                format!("/api/v1/projects/p1/releases{query}"),
                "{options:?}"
            );
        }
    }

    /// web-api.md W11: one POST per direction, body {"wiids": [...]} in the order given,
    /// repeats included (the server refuses them, FR-REL-024).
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
