//! `sprint`: list, show, create, update, delete, activate, close, assign, unassign (FR-SPR-*;
//! bulk assignment: FR-SPR-025…029, web-api.md W11).

use clap::{Args, Subcommand};
use planner_api_types::dto::{SprintCreateRequest, SprintPatchRequest};

use crate::client::ApiRequest;
use crate::cmd::Context;
use crate::cmd::args::{self, PageArgs, ProjectArg};
use crate::cmd::designators::{Id16, Id32};
use crate::exit::Exit;
use crate::limits::{Choice, SPRINT_STATE};
use crate::output::CliError;
use crate::schema::{Meta, Sends};

/// `planner sprint <verb>`.
#[derive(Debug, Subcommand)]
pub enum SprintCommand {
    /// List the project's Sprints by id (a page), optionally filtered.
    ///
    /// --state and --search filter the list and combine with AND; without them every Sprint is
    /// listed. The page's total counts the Sprints that pass the filter.
    ///
    /// Example: `planner sprint list --project <p> --state active --search checkout`.
    List(ListArgs),
    /// Show a Sprint.
    Show(IdArgs),
    /// Create a Sprint, in state planned.
    Create(CreateArgs),
    /// Change a Sprint's fields; omitted fields are unchanged; a closed Sprint is frozen.
    Update(UpdateArgs),
    /// Delete a Sprint that has no Work Items and is not closed.
    ///
    /// Refused with `SPR_HAS_ITEMS` while Work Items are assigned to it; the problem's
    /// `assigned_items` lists their ids, open and closed, ascending (FR-SPR-021). Unassign them
    /// first with `planner sprint unassign <id> --project <p> --wi <id> ...`.
    Delete(IdArgs),
    /// Make a planned Sprint active; one active Sprint per project.
    ///
    /// Planned to active (FR-SPR-007); no other command starts a Sprint. Refused with
    /// `SPR_ALREADY_ACTIVE` while another Sprint of the project is active, whose id the
    /// problem's `active_sprint` gives (FR-SPR-008).
    Activate(IdArgs),
    /// Close an active Sprint whose Work Items are all closed.
    ///
    /// Refused with `SPR_OPEN_ITEMS` while a Work Item of the Sprint is open; the problem's
    /// `open_items` lists the open ids, ascending (FR-SPR-009). Close them, or move them first
    /// to another Sprint with `planner sprint assign <other-id> --project <p> --wi <id> ...`
    /// (or out of this one with `planner sprint unassign <this-id> --project <p> --wi <id>
    /// ...`).
    Close(IdArgs),
    /// Assign Work Items to this Sprint, one by one; exit 9 when any is refused.
    #[command(long_about = concat!(
        "Assign Work Items to this Sprint: the short form of wi bulk-edit --sprint <ID>, with the same \
         rules and the same result.\n\n",
        bulk_rules!(),
        "\n\nRefused on its own: an Epic or a Feature (`SPR_KIND_NOT_ALLOWED`); any but those already in it \
         when this Sprint is closed, and one whose current Sprint is closed \
         (`SPR_ASSIGNMENT_FROZEN`, whose closed_sprint gives that current Sprint, null when it is this \
         one).\n\n\
         Refused as a whole: a Sprint that does not exist (`NOT_FOUND`, exit 5); no Work Item, more \
         than {bulk-items-max} (`LIMIT_EXCEEDED`) or one given twice (`REPEATED`, exit 2)."
    ))]
    Assign(BulkArgs),
    /// Remove Work Items from this Sprint, one by one; exit 9 when any is refused.
    #[command(long_about = concat!(
        "Remove Work Items from this Sprint: the short form of wi bulk-edit --clear-sprint, with the \
         same rules and the same result, for the Work Items of this Sprint only.\n\n",
        bulk_rules!(),
        "\n\nOne with no Sprint is accepted unchanged. Refused on its own: one in another Sprint \
         (`SPR_NOT_ASSIGNED`); one in this Sprint when it is closed (`SPR_ASSIGNMENT_FROZEN`, whose \
         closed_sprint is its id).\n\n\
         Refused as a whole: a Sprint that does not exist (`NOT_FOUND`, exit 5); no Work Item, more \
         than {bulk-items-max} (`LIMIT_EXCEEDED`) or one given twice (`REPEATED`, exit 2)."
    ))]
    Unassign(BulkArgs),
}

/// `sprint list`.
#[derive(Debug, Args)]
pub struct ListArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Only Sprints in this state: planned, active or closed, in lower case as written; any other
    /// value is refused (`MALFORMED`, FR-SPR-039), and so are two different ones (`SINGLE_VALUE`).
    #[arg(long, value_name = "STATE", value_parser = SPRINT_STATE)]
    state: Vec<Choice>,
    /// Only Sprints whose name contains this text, ignoring letter case but not accents;
    /// `#<id>` selects only the Sprint with that id (quote it in a shell: '#3'); the server trims
    /// the text, and an empty one applies no filter (BR-SPR-004); two different texts are
    /// refused (`SINGLE_VALUE`).
    #[arg(long, value_name = "TEXT")]
    search: Vec<String>,
    #[command(flatten)]
    page: PageArgs,
}

/// A command on one Sprint.
#[derive(Debug, Args)]
pub struct IdArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Sprint id.
    id: Id16,
}

/// `sprint assign` and `sprint unassign`.
#[derive(Debug, Args)]
pub struct BulkArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Sprint id.
    id: Id16,
    /// Work Item id; repeat --wi for each Work Item (at least one): --wi 39 --wi 31. Sent in the
    /// order given as the API field `wiids`, the name a refusal gives it (errors[].field); an
    /// id given twice refuses the whole operation (`REPEATED`, its duplicates listing them).
    #[arg(long = "wi", value_name = "ID", required = true)]
    wis: Vec<Id32>,
}

/// `sprint create`.
#[derive(Debug, Args)]
pub struct CreateArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Name, unique in the project (case and accents ignored).
    #[arg(long, value_name = "TEXT")]
    name: String,
    /// Start date, YYYY-MM-DD (UTC).
    #[arg(long, value_name = "DATE")]
    startdt: String,
    /// End date, YYYY-MM-DD (UTC), not before the start date.
    #[arg(long, value_name = "DATE")]
    enddt: String,
    /// Sprint goal.
    #[arg(long, value_name = "TEXT")]
    goal: Option<String>,
}

/// `sprint update`.
#[derive(Debug, Args)]
pub struct UpdateArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Sprint id.
    id: Id16,
    /// New name.
    #[arg(long, value_name = "TEXT")]
    name: Option<String>,
    /// New goal.
    #[arg(long, value_name = "TEXT")]
    goal: Option<String>,
    /// Clear the goal (sends null).
    #[arg(long, conflicts_with = "goal")]
    clear_goal: bool,
    /// New start date, YYYY-MM-DD (UTC).
    #[arg(long, value_name = "DATE")]
    startdt: Option<String>,
    /// New end date, YYYY-MM-DD (UTC).
    #[arg(long, value_name = "DATE")]
    enddt: Option<String>,
}

/// The output and codes of each verb (`planner schema`).
pub const META: &[Meta] = &[
    Meta {
        verb: "list",
        output: "Page<Sprint>",
        sends: Sends::Get,
        // A --state outside its list, or two different values of an option (FR-SPR-039).
        codes: &["VALIDATION_FAILED"],
        field_codes: &["MALFORMED", "SINGLE_VALUE"],
    },
    Meta {
        verb: "show",
        output: "Sprint",
        sends: Sends::Get,
        codes: &[],
        field_codes: &[],
    },
    Meta {
        verb: "create",
        output: "Sprint",
        sends: Sends::WriteBody,
        codes: &["SPR_NAME_TAKEN", "ID_SPACE_EXHAUSTED", "VALIDATION_FAILED"],
        field_codes: &[
            "REQUIRED",
            "TOO_LONG",
            "MALFORMED",
            "OUT_OF_RANGE",
            "END_BEFORE_START",
        ],
    },
    Meta {
        verb: "update",
        output: "Sprint",
        sends: Sends::WriteBody,
        codes: &["SPR_NAME_TAKEN", "SPR_FROZEN", "VALIDATION_FAILED"],
        field_codes: &[
            "REQUIRED",
            "TOO_LONG",
            "MALFORMED",
            "OUT_OF_RANGE",
            "END_BEFORE_START",
        ],
    },
    Meta {
        verb: "delete",
        output: "{}",
        sends: Sends::Write,
        codes: &["SPR_HAS_ITEMS", "SPR_DELETE_CLOSED"],
        field_codes: &[],
    },
    Meta {
        verb: "activate",
        output: "Sprint",
        sends: Sends::Write,
        codes: &["SPR_INVALID_TRANSITION", "SPR_ALREADY_ACTIVE"],
        field_codes: &[],
    },
    Meta {
        verb: "close",
        output: "Sprint",
        sends: Sends::Write,
        codes: &["SPR_INVALID_TRANSITION", "SPR_OPEN_ITEMS"],
        field_codes: &[],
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

/// Runs a `sprint` command.
pub fn run(command: SprintCommand, ctx: &Context) -> Result<Exit, CliError> {
    let bulk = matches!(
        command,
        SprintCommand::Assign(_) | SprintCommand::Unassign(_)
    );
    let request = request(command)?;
    if bulk {
        ctx.call_bulk(&request)
    } else {
        ctx.call(&request)
    }
}

/// The request of a `sprint` command.
pub(super) fn request(command: SprintCommand) -> Result<ApiRequest, CliError> {
    Ok(match command {
        SprintCommand::List(a) => {
            let list = ApiRequest::get(&["projects", &a.project.project, "sprints"]);
            a.page
                .apply(args::list_filter(list, "state", &a.state, &a.search))
        }
        SprintCommand::Show(a) => ApiRequest::get(&sprint(&a.project, &a.id, None)),
        SprintCommand::Create(a) => {
            let body = SprintCreateRequest {
                name: Some(a.name),
                goal: a.goal,
                startdt: Some(a.startdt),
                enddt: Some(a.enddt),
            };
            ApiRequest::post(&["projects", &a.project.project, "sprints"]).json(args::body(&body)?)
        }
        SprintCommand::Update(a) => {
            let body = SprintPatchRequest {
                name: a.name.map(Some),
                goal: args::patch(a.goal, a.clear_goal),
                startdt: a.startdt.map(Some),
                enddt: a.enddt.map(Some),
            };
            ApiRequest::patch(&sprint(&a.project, &a.id, None)).json(args::body(&body)?)
        }
        SprintCommand::Delete(a) => ApiRequest::delete(&sprint(&a.project, &a.id, None)),
        SprintCommand::Activate(a) => {
            ApiRequest::post(&sprint(&a.project, &a.id, Some("activate")))
        }
        SprintCommand::Close(a) => ApiRequest::post(&sprint(&a.project, &a.id, Some("close"))),
        SprintCommand::Assign(a) => {
            args::bulk_request(&a.project, "sprints", &a.id, "assign", a.wis)?
        }
        SprintCommand::Unassign(a) => {
            args::bulk_request(&a.project, "sprints", &a.id, "unassign", a.wis)?
        }
    })
}

/// `projects/{p}/sprints/{id}[/{action}]`.
fn sprint(project: &ProjectArg, Id16(id): &Id16, action: Option<&str>) -> Vec<String> {
    let mut path = vec![
        "projects".to_owned(),
        project.project.clone(),
        "sprints".to_owned(),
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

    fn sprint_request(args: &[&str]) -> ApiRequest {
        match parse(args) {
            Ok(Command::Sprint(verb)) => request(verb).expect("request"),
            other => panic!("not a sprint command: {other:?}"),
        }
    }

    /// FR-CLI-027, FR-PLT-034: `--state` and `--search` are sent as given, before the page
    /// parameters, one that the server refuses and a repeated one included.
    #[test]
    fn list_sends_the_filter_as_given() {
        for (options, query) in [
            (&[][..], ""),
            (&["--state", "active"], "?state=active"),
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
            let mut args = vec!["sprint", "list", "--project", "p1"];
            args.extend(options);
            let request = sprint_request(&args);
            assert_eq!(request.method(), Method::GET, "{options:?}");
            assert_eq!(
                target(&request),
                format!("/api/v1/projects/p1/sprints{query}"),
                "{options:?}"
            );
        }
    }

    /// web-api.md W11: one POST per direction, body {"wiids": [...]} in the order given,
    /// repeats included (the server refuses them, FR-SPR-027).
    #[test]
    fn bulk_commands_send_the_ids_in_order() {
        for verb in ["assign", "unassign"] {
            let request = sprint_request(&[
                "sprint",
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
                format!("/api/v1/projects/p1/sprints/4/{verb}")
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
            let err = parse(&["sprint", verb, "--project", "p1", "4"]).expect_err("refused");
            assert_eq!(err.kind(), ErrorKind::MissingRequiredArgument, "{verb}");
        }
    }
}
