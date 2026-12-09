//! `sprint`: list, show, create, update, delete, activate, close, assign, unassign (FR-SPR-*;
//! bulk assignment: FR-SPR-025…029, web-api.md W11).

use clap::{Args, Subcommand};
use planner_api_types::dto::{SprintCreateRequest, SprintPatchRequest};

use crate::client::ApiRequest;
use crate::cmd::Context;
use crate::cmd::args::{self, PageArgs, ProjectArg};
use crate::cmd::designators;
use crate::exit::Exit;
use crate::output::CliError;
use crate::schema::{Meta, Sends};

/// `planner sprint <verb>`.
#[derive(Debug, Subcommand)]
pub enum SprintCommand {
    /// List the project's Sprints by id (a page).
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
    /// Assign Work Items to this Sprint, all-or-nothing; prints {changed, unchanged}.
    ///
    /// One all-or-nothing operation (FR-SPR-025, FR-SPR-027): each --wi leaves its current Sprint for this one under the rules of a single
    /// assignment (no Epic or Feature; neither this Sprint nor its current one closed); one
    /// already in this Sprint is accepted unchanged. Prints {changed, unchanged}, the ids in
    /// request order. If any item fails, nothing changes and the 409 `SPR_BULK_REFUSED` problem
    /// lists every failing item in failures: [{wiid, code, requirement}], code `REPEATED`,
    /// `NOT_FOUND`, `SPR_KIND_NOT_ALLOWED` or `SPR_ASSIGNMENT_FROZEN`; a `SPR_ASSIGNMENT_FROZEN`
    /// entry also gives `closed_sprint`: the id of the item's current Sprint when that one is
    /// closed, null when this Sprint is the closed one (FR-SPR-020).
    Assign(BulkArgs),
    /// Remove Work Items from this Sprint, all-or-nothing; prints {changed, unchanged}.
    ///
    /// One all-or-nothing operation (FR-SPR-026, FR-SPR-027): each --wi must be in this Sprint, which must not be closed; its sprint
    /// becomes null. Prints {changed, unchanged}, the ids in request order (unchanged is empty:
    /// an item not in the Sprint fails). If any item fails, nothing changes and the 409
    /// `SPR_BULK_REFUSED` problem lists every failing item in failures: [{wiid, code,
    /// requirement}], code `REPEATED`, `NOT_FOUND`, `SPR_NOT_ASSIGNED` or `SPR_ASSIGNMENT_FROZEN`;
    /// a `SPR_ASSIGNMENT_FROZEN` entry also gives `closed_sprint`, this Sprint's id (FR-SPR-020).
    Unassign(BulkArgs),
}

/// `sprint list`.
#[derive(Debug, Args)]
pub struct ListArgs {
    #[command(flatten)]
    project: ProjectArg,
    #[command(flatten)]
    page: PageArgs,
}

/// A command on one Sprint.
#[derive(Debug, Args)]
pub struct IdArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Sprint id.
    #[arg(value_parser = designators::sprint_id)]
    id: u16,
}

/// `sprint assign` and `sprint unassign`.
#[derive(Debug, Args)]
pub struct BulkArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Sprint id.
    #[arg(value_parser = designators::sprint_id)]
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
    #[arg(value_parser = designators::sprint_id)]
    id: u16,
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
        codes: &[],
        field_codes: &[],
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
        field_codes: &["REQUIRED", "TOO_LONG", "MALFORMED", "END_BEFORE_START"],
    },
    Meta {
        verb: "update",
        output: "Sprint",
        sends: Sends::WriteBody,
        codes: &["SPR_NAME_TAKEN", "SPR_FROZEN", "VALIDATION_FAILED"],
        field_codes: &["REQUIRED", "TOO_LONG", "MALFORMED", "END_BEFORE_START"],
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
        output: "BulkAssignment",
        sends: Sends::WriteBody,
        codes: &["SPR_BULK_REFUSED"],
        field_codes: &[],
    },
    Meta {
        verb: "unassign",
        output: "BulkAssignment",
        sends: Sends::WriteBody,
        codes: &["SPR_BULK_REFUSED"],
        field_codes: &[],
    },
];

/// Runs a `sprint` command.
pub fn run(command: SprintCommand, ctx: &Context) -> Result<Exit, CliError> {
    ctx.call(&request(command)?)
}

/// The request of a `sprint` command.
pub(super) fn request(command: SprintCommand) -> Result<ApiRequest, CliError> {
    Ok(match command {
        SprintCommand::List(a) => a.page.apply(ApiRequest::get(&[
            "projects",
            &a.project.project,
            "sprints",
        ])),
        SprintCommand::Show(a) => ApiRequest::get(&sprint(&a.project, a.id, None)),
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
                name: a.name,
                goal: args::patch(a.goal, a.clear_goal),
                startdt: a.startdt,
                enddt: a.enddt,
            };
            ApiRequest::patch(&sprint(&a.project, a.id, None)).json(args::body(&body)?)
        }
        SprintCommand::Delete(a) => ApiRequest::delete(&sprint(&a.project, a.id, None)),
        SprintCommand::Activate(a) => ApiRequest::post(&sprint(&a.project, a.id, Some("activate"))),
        SprintCommand::Close(a) => ApiRequest::post(&sprint(&a.project, a.id, Some("close"))),
        SprintCommand::Assign(a) => {
            args::bulk_request(&a.project, "sprints", a.id, "assign", &a.wis)?
        }
        SprintCommand::Unassign(a) => {
            args::bulk_request(&a.project, "sprints", a.id, "unassign", &a.wis)?
        }
    })
}

/// `projects/{p}/sprints/{id}[/{action}]`.
fn sprint(project: &ProjectArg, id: u16, action: Option<&str>) -> Vec<String> {
    let mut path = vec![
        "projects".to_owned(),
        project.project.clone(),
        "sprints".to_owned(),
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

    fn sprint_request(args: &[&str]) -> ApiRequest {
        match parse(args) {
            Ok(Command::Sprint(verb)) => request(verb).expect("request"),
            other => panic!("not a sprint command: {other:?}"),
        }
    }

    /// web-api.md W11: one POST per direction, body {"wiids": [...]} in the order given,
    /// repeats included (the server reports them, FR-SPR-027).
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
