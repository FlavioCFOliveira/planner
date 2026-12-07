//! `project`: list, show, update (FR-PRJ-001, FR-PRJ-010, FR-PRJ-011, FR-CLI-008).

use clap::{ArgGroup, Args, Subcommand};
use planner_api_types::dto::ProjectPatchRequest;

use crate::client::ApiRequest;
use crate::cmd::Context;
use crate::cmd::args::{self, Order, ProjectArg};
use crate::exit::Exit;
use crate::output::CliError;
use crate::schema::Meta;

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

/// `project list`: paged by project name, not by id (web-api.md Project listing).
#[derive(Debug, Args)]
pub struct ListArgs {
    /// Start after this project name, exclusive: the `next` of the previous page.
    #[arg(long, value_name = "NAME")]
    after: Option<String>,
    /// Page size; the server refuses more than 200.
    #[arg(long, value_name = "N", default_value_t = 50)]
    limit: u32,
    /// Order by project name.
    #[arg(long, value_enum, default_value_t = Order::Asc)]
    order: Order,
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
        codes: &[],
    },
    Meta {
        verb: "show",
        output: "Project",
        codes: &[],
    },
    Meta {
        verb: "update",
        output: "Project",
        codes: &[],
    },
];

/// Runs a `project` command.
pub fn run(command: ProjectCommand, ctx: &Context) -> Result<Exit, CliError> {
    let request = match command {
        ProjectCommand::List(a) => ApiRequest::get(&["projects"])
            .query_opt("after", a.after)
            .query("limit", a.limit)
            .query("order", a.order.as_str()),
        ProjectCommand::Show(a) => ApiRequest::get(&["projects", &a.project.project]),
        ProjectCommand::Update(a) => {
            let patch = ProjectPatchRequest {
                desc: args::patch(a.desc, a.clear_desc),
            };
            ApiRequest::patch(&["projects", &a.project.project]).json(args::body(&patch)?)
        }
    };
    ctx.call(&request)
}
