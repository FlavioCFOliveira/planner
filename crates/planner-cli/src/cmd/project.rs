//! `project`: list, show, update (FR-PRJ-001, FR-PRJ-010, FR-PRJ-011, FR-CLI-008).

use clap::{ArgGroup, Args, Subcommand};
use planner_api_types::dto::ProjectPatchRequest;

use crate::client::ApiRequest;
use crate::cmd::Context;
use crate::cmd::args::{self, IntervalArgs, ProjectArg};
use crate::exit::Exit;
use crate::limits::{Choice, ORDER};
use crate::output::CliError;
use crate::schema::{Meta, Sends};

/// `planner project <verb>`.
#[derive(Debug, Subcommand)]
pub enum ProjectCommand {
    /// List the projects the token can read, by name (a page).
    List(ListArgs),
    /// Show a project and its description.
    Show(ShowArgs),
    /// Change a project's description (role owner).
    Update(UpdateArgs),
}

/// `project list`: ordered by project name, not by id (web-api.md Project listing).
#[derive(Debug, Args)]
pub struct ListArgs {
    #[command(flatten)]
    interval: IntervalArgs,
    /// Order by project name (default asc).
    #[arg(long, value_name = "ORDER", value_parser = ORDER)]
    order: Option<Choice>,
}

/// `project show`.
#[derive(Debug, Args)]
pub struct ShowArgs {
    #[command(flatten)]
    project: ProjectArg,
}

/// `project update`: exactly one of `--desc` and `--clear-desc`, declared as a group so that
/// `planner schema` describes the rule (`exactly_one`).
#[derive(Debug, Args)]
#[command(group(ArgGroup::new("change").args(["desc", "clear_desc"]).required(true)))]
pub struct UpdateArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// New description. Required: give this or --clear-desc.
    #[arg(long, value_name = "TEXT")]
    desc: Option<String>,
    /// Clear the description (sends null). Required: give this or --desc.
    #[arg(long)]
    clear_desc: bool,
}

/// The output and codes of each verb (`planner schema`).
pub const META: &[Meta] = &[
    Meta {
        verb: "list",
        output: "Page<ProjectItem>",
        sends: Sends::Get,
        codes: &[],
        field_codes: &[],
    },
    Meta {
        verb: "show",
        output: "Project",
        sends: Sends::Get,
        codes: &[],
        field_codes: &[],
    },
    Meta {
        verb: "update",
        output: "Project",
        sends: Sends::WriteBody,
        codes: &["VALIDATION_FAILED"],
        field_codes: &["TOO_LONG"],
    },
];

/// Runs a `project` command.
pub fn run(command: ProjectCommand, ctx: &Context) -> Result<Exit, CliError> {
    ctx.call(&request(command)?)
}

/// The request of a `project` command.
pub(super) fn request(command: ProjectCommand) -> Result<ApiRequest, CliError> {
    Ok(match command {
        ProjectCommand::List(a) => a
            .interval
            .apply(ApiRequest::get(&["projects"]))
            .query_opt("order", a.order.map(|order| order.0)),
        ProjectCommand::Show(a) => ApiRequest::get(&["projects", &a.project.project]),
        ProjectCommand::Update(a) => {
            let patch = ProjectPatchRequest {
                desc: args::patch(a.desc, a.clear_desc),
            };
            ApiRequest::patch(&["projects", &a.project.project]).json(args::body(&patch)?)
        }
    })
}
