//! `gantt`: show (FR-CLI-001, FR-VIEW-003…018).

use clap::{Args, Subcommand};

use crate::client::ApiRequest;
use crate::cmd::Context;
use crate::cmd::args::{FilterArgs, ProjectArg};
use crate::exit::Exit;
use crate::output::CliError;
use crate::schema::{Meta, Sends};

/// `planner gantt <verb>`.
#[derive(Debug, Subcommand)]
pub enum GanttCommand {
    /// Show the Gantt chart model: axis, rows, Sprints, Releases (not paged).
    Show(ShowArgs),
}

/// `gantt show`.
#[derive(Debug, Args)]
pub struct ShowArgs {
    #[command(flatten)]
    project: ProjectArg,
    #[command(flatten)]
    filter: FilterArgs,
}

/// The output and codes of each verb (`planner schema`).
pub const META: &[Meta] = &[Meta {
    verb: "show",
    output: "Gantt",
    sends: Sends::Get,
    codes: &["VALIDATION_FAILED"],
    field_codes: &["MALFORMED"],
}];

/// Runs a `gantt` command.
pub fn run(command: GanttCommand, ctx: &Context) -> Result<Exit, CliError> {
    ctx.call(&request(command))
}

/// The request of a `gantt` command.
pub(super) fn request(command: GanttCommand) -> ApiRequest {
    match command {
        GanttCommand::Show(a) => {
            a.filter
                .apply(ApiRequest::get(&["projects", &a.project.project, "gantt"]))
        }
    }
}
