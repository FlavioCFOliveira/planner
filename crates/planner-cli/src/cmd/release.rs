//! `release`: list, show, create, update, delete, release (FR-REL-*).

use clap::{Args, Subcommand};
use planner_api_types::dto::{ReleaseCreateRequest, ReleasePatchRequest, ReleaseReleaseRequest};

use crate::client::ApiRequest;
use crate::cmd::Context;
use crate::cmd::args::{self, PageArgs, ProjectArg};
use crate::exit::Exit;
use crate::output::CliError;
use crate::schema::Meta;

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
    Delete(IdArgs),
    /// Release a Release: set its release date; all its Work Items must be closed.
    Release(ReleaseArgs),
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
    id: u16,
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
        codes: &[],
    },
    Meta {
        verb: "show",
        output: "Release",
        codes: &[],
    },
    Meta {
        verb: "create",
        output: "Release",
        codes: &["REL_NAME_TAKEN", "ID_SPACE_EXHAUSTED"],
    },
    Meta {
        verb: "update",
        output: "Release",
        codes: &["REL_NAME_TAKEN", "REL_FROZEN"],
    },
    Meta {
        verb: "delete",
        output: "{}",
        codes: &["REL_HAS_ITEMS", "REL_DELETE_RELEASED"],
    },
    Meta {
        verb: "release",
        output: "Release",
        codes: &["REL_OPEN_ITEMS", "REL_DATE_IN_FUTURE", "REL_FROZEN"],
    },
];

/// Runs a `release` command.
pub fn run(command: ReleaseCommand, ctx: &Context) -> Result<Exit, CliError> {
    let request = match command {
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
    };
    ctx.call(&request)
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
