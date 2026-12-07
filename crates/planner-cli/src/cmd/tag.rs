//! `tag`: list, show, create, update, delete (FR-TAG-*).

use clap::{Args, Subcommand};
use planner_api_types::dto::{TagCreateRequest, TagPatchRequest};

use crate::client::ApiRequest;
use crate::cmd::Context;
use crate::cmd::args::{self, PageArgs, ProjectArg};
use crate::exit::Exit;
use crate::output::CliError;
use crate::schema::Meta;

/// `planner tag <verb>`.
#[derive(Debug, Subcommand)]
pub enum TagCommand {
    /// List the project's tags by id (a page).
    List(ListArgs),
    /// Show a tag.
    Show(IdArgs),
    /// Create a tag; name and value together are unique.
    Create(CreateArgs),
    /// Change a tag's fields; omitted fields are unchanged.
    Update(UpdateArgs),
    /// Delete a tag: removes it from every Work Item and every board column it defines.
    Delete(IdArgs),
}

/// `tag list`.
#[derive(Debug, Args)]
pub struct ListArgs {
    #[command(flatten)]
    project: ProjectArg,
    #[command(flatten)]
    page: PageArgs,
}

/// A command on one tag.
#[derive(Debug, Args)]
pub struct IdArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Tag id.
    id: u16,
}

/// `tag create`.
#[derive(Debug, Args)]
pub struct CreateArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Tag name: 1 to 50 of a-z, 0-9, `-`, `_`.
    #[arg(long, value_name = "TEXT")]
    name: String,
    /// Sub-value of a scoped tag, written `name::value`: 1 to 50 of a-z, 0-9, `-`, `_`.
    #[arg(long, value_name = "TEXT")]
    value: Option<String>,
    /// Colour, #RRGGBB.
    #[arg(long, value_name = "COLOR")]
    color: Option<String>,
    /// Description.
    #[arg(long, value_name = "TEXT")]
    desc: Option<String>,
}

/// `tag update`: `--<field>` sets a field, `--clear-<field>` sends `null`.
#[derive(Debug, Args)]
pub struct UpdateArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Tag id.
    id: u16,
    /// New name: 1 to 50 of a-z, 0-9, `-`, `_`.
    #[arg(long, value_name = "TEXT")]
    name: Option<String>,
    /// New sub-value: 1 to 50 of a-z, 0-9, `-`, `_`.
    #[arg(long, value_name = "TEXT")]
    value: Option<String>,
    /// Clear the sub-value, making it a simple tag (sends null).
    #[arg(long, conflicts_with = "value")]
    clear_value: bool,
    /// New colour, #RRGGBB.
    #[arg(long, value_name = "COLOR")]
    color: Option<String>,
    /// Clear the colour (sends null).
    #[arg(long, conflicts_with = "color")]
    clear_color: bool,
    /// New description.
    #[arg(long, value_name = "TEXT")]
    desc: Option<String>,
    /// Clear the description (sends null).
    #[arg(long, conflicts_with = "desc")]
    clear_desc: bool,
}

/// The output and codes of each verb (`planner schema`).
pub const META: &[Meta] = &[
    Meta {
        verb: "list",
        output: "Page<Tag>",
        codes: &[],
    },
    Meta {
        verb: "show",
        output: "Tag",
        codes: &[],
    },
    Meta {
        verb: "create",
        output: "Tag",
        codes: &["TAG_DUPLICATE", "ID_SPACE_EXHAUSTED"],
    },
    Meta {
        verb: "update",
        output: "Tag",
        codes: &["TAG_DUPLICATE"],
    },
    Meta {
        verb: "delete",
        output: "{}",
        codes: &[],
    },
];

/// Runs a `tag` command.
pub fn run(command: TagCommand, ctx: &Context) -> Result<Exit, CliError> {
    let request = match command {
        TagCommand::List(a) => {
            a.page
                .apply(ApiRequest::get(&["projects", &a.project.project, "tags"]))
        }
        TagCommand::Show(a) => ApiRequest::get(&tag(&a.project, a.id)),
        TagCommand::Create(a) => {
            let body = TagCreateRequest {
                name: Some(a.name),
                value: a.value,
                color: a.color,
                desc: a.desc,
            };
            ApiRequest::post(&["projects", &a.project.project, "tags"]).json(args::body(&body)?)
        }
        TagCommand::Update(a) => {
            let body = TagPatchRequest {
                name: a.name,
                value: args::patch(a.value, a.clear_value),
                color: args::patch(a.color, a.clear_color),
                desc: args::patch(a.desc, a.clear_desc),
            };
            ApiRequest::patch(&tag(&a.project, a.id)).json(args::body(&body)?)
        }
        TagCommand::Delete(a) => ApiRequest::delete(&tag(&a.project, a.id)),
    };
    ctx.call(&request)
}

/// `projects/{p}/tags/{id}`.
fn tag(project: &ProjectArg, id: u16) -> [String; 4] {
    [
        "projects".to_owned(),
        project.project.clone(),
        "tags".to_owned(),
        id.to_string(),
    ]
}
