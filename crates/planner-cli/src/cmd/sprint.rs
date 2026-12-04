//! `sprint`: list, show, create, update, delete, activate, close (FR-SPR-*).

use clap::{Args, Subcommand};
use planner_api_types::dto::{SprintCreateRequest, SprintPatchRequest};

use crate::client::ApiRequest;
use crate::cmd::Context;
use crate::cmd::args::{self, PageArgs, ProjectArg};
use crate::exit::Exit;
use crate::output::CliError;
use crate::schema::Meta;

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
    Delete(IdArgs),
    /// Make a planned Sprint active (planned to active, FR-SPR-007); no other command starts
    /// a Sprint; one active Sprint per project.
    Activate(IdArgs),
    /// Close an active Sprint whose Work Items are all closed.
    Close(IdArgs),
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
    id: u16,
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
        codes: &[],
    },
    Meta {
        verb: "show",
        output: "Sprint",
        codes: &[],
    },
    Meta {
        verb: "create",
        output: "Sprint",
        codes: &["SPR_NAME_TAKEN", "ID_SPACE_EXHAUSTED"],
    },
    Meta {
        verb: "update",
        output: "Sprint",
        codes: &["SPR_NAME_TAKEN", "SPR_FROZEN"],
    },
    Meta {
        verb: "delete",
        output: "{}",
        codes: &["SPR_HAS_ITEMS", "SPR_DELETE_CLOSED"],
    },
    Meta {
        verb: "activate",
        output: "Sprint",
        codes: &["SPR_INVALID_TRANSITION", "SPR_ALREADY_ACTIVE"],
    },
    Meta {
        verb: "close",
        output: "Sprint",
        codes: &["SPR_INVALID_TRANSITION", "SPR_OPEN_ITEMS"],
    },
];

/// Runs a `sprint` command.
pub fn run(command: SprintCommand, ctx: &Context) -> Result<Exit, CliError> {
    let request = match command {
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
    };
    ctx.call(&request)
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
