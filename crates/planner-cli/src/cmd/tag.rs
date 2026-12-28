//! `tag`: list, show, create, update, delete (FR-TAG-*).

use clap::{Args, Subcommand};
use planner_api_types::dto::{TagCreateRequest, TagPatchRequest};

use crate::client::ApiRequest;
use crate::cmd::Context;
use crate::cmd::args::{self, PageArgs, ProjectArg};
use crate::cmd::designators::TagArg;
use crate::exit::Exit;
use crate::output::CliError;
use crate::schema::{Meta, Sends};

/// `planner tag <verb>`.
#[derive(Debug, Subcommand)]
pub enum TagCommand {
    /// List the project's tags by id (a page).
    List(ListArgs),
    /// Show a tag, given by its id or its name / `name::value`.
    Show(IdArgs),
    /// Create a tag; name and value together are unique.
    Create(CreateArgs),
    /// Change a tag's fields; omitted fields are unchanged.
    ///
    /// A Work Item has at most one tag of each name, simple or scoped: a new --name that another
    /// tag of a Work Item with this tag already has is refused with `TAG_NAME_CONFLICT` (exit 6),
    /// whose `conflicting_items` lists every such Work Item, open and closed, and nothing changes
    /// (FR-TAG-018). A change of the value alone is never refused for that.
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

/// The help of a positional tag argument (C17).
const TAG_HELP: &str = "The tag: its id (digits only) or its written form, `name` for a simple \
                        tag or `name::value` for a scoped tag, matched exactly (e.g. `bug`, \
                        `prioridade::1-critica`); `planner tag list` lists them.";

/// A command on one tag.
#[derive(Debug, Args)]
pub struct IdArgs {
    #[command(flatten)]
    project: ProjectArg,
    #[arg(value_name = "TAG", help = TAG_HELP)]
    tag: TagArg,
}

/// `tag create`.
#[derive(Debug, Args)]
pub struct CreateArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Tag name: 1 to {tag-text-max} of a-z, 0-9, `-`, `_`.
    #[arg(long, value_name = "TEXT")]
    name: String,
    /// Sub-value of a scoped tag, written `name::value`: 1 to {tag-text-max} of a-z, 0-9, `-`, `_`.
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
    #[arg(value_name = "TAG", help = TAG_HELP)]
    tag: TagArg,
    /// New name: 1 to {tag-text-max} of a-z, 0-9, `-`, `_`.
    #[arg(long, value_name = "TEXT")]
    name: Option<String>,
    /// New sub-value: 1 to {tag-text-max} of a-z, 0-9, `-`, `_`.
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
        sends: Sends::Get,
        codes: &[],
        field_codes: &[],
    },
    Meta {
        verb: "show",
        output: "Tag",
        sends: Sends::Get,
        codes: &[],
        field_codes: &[],
    },
    Meta {
        verb: "create",
        output: "Tag",
        sends: Sends::WriteBody,
        codes: &["TAG_DUPLICATE", "ID_SPACE_EXHAUSTED", "VALIDATION_FAILED"],
        field_codes: &["REQUIRED", "TOO_LONG", "MALFORMED"],
    },
    Meta {
        verb: "update",
        output: "Tag",
        sends: Sends::WriteBody,
        codes: &["TAG_DUPLICATE", "TAG_NAME_CONFLICT", "VALIDATION_FAILED"],
        field_codes: &["REQUIRED", "TOO_LONG", "MALFORMED"],
    },
    Meta {
        verb: "delete",
        output: "{}",
        sends: Sends::Write,
        codes: &[],
        field_codes: &[],
    },
];

/// Runs a `tag` command. A 404 of FR-TAG-021 gets a `detail` naming `planner tag list` (cli.md, Tag
/// arguments).
pub fn run(command: TagCommand, ctx: &Context) -> Result<Exit, CliError> {
    if let TagCommand::Show(IdArgs { project, .. })
    | TagCommand::Delete(IdArgs { project, .. })
    | TagCommand::Update(UpdateArgs { project, .. }) = &command
    {
        ctx.rewrite_failure_detail(args::tag_not_found_rewrite(&project.project, "FR-TAG-021"));
    }
    ctx.call(&request(command)?)
}

/// The request of a `tag` command: the tag as the path segment, as given.
pub(super) fn request(command: TagCommand) -> Result<ApiRequest, CliError> {
    Ok(match command {
        TagCommand::List(a) => {
            a.page
                .apply(ApiRequest::get(&["projects", &a.project.project, "tags"]))
        }
        TagCommand::Show(a) => ApiRequest::get(&tag(&a.project, &a.tag)),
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
                name: a.name.map(Some),
                value: args::patch(a.value, a.clear_value),
                color: args::patch(a.color, a.clear_color),
                desc: args::patch(a.desc, a.clear_desc),
            };
            ApiRequest::patch(&tag(&a.project, &a.tag)).json(args::body(&body)?)
        }
        TagCommand::Delete(a) => ApiRequest::delete(&tag(&a.project, &a.tag)),
    })
}

/// `projects/{p}/tags/{tag}`.
fn tag(project: &ProjectArg, TagArg(tag): &TagArg) -> [String; 4] {
    [
        "projects".to_owned(),
        project.project.clone(),
        "tags".to_owned(),
        tag.clone(),
    ]
}

#[cfg(test)]
mod tests {
    use reqwest::Method;

    use super::*;
    use crate::cmd::Command;
    use crate::cmd::testing::{parse, target};

    /// FR-CLI-014 (C17): `tag show|update|delete` pass on a tag id or its written form as given,
    /// percent-encoded; the server resolves it (FR-TAG-021).
    #[test]
    fn fr_cli_014_tag_commands_send_the_tag_as_given() {
        for (verb, given, segment) in [
            ("show", "12", "12"),
            ("show", "70000", "70000"),
            (
                "delete",
                "prioridade::1-critica",
                "prioridade%3A%3A1-critica",
            ),
            ("update", "a b/c", "a%20b%2Fc"),
        ] {
            let Ok(Command::Tag(command)) = parse(&["tag", verb, "--project", "p1", given]) else {
                panic!("not a tag command");
            };
            let request = request(command).expect("request");
            assert_eq!(
                target(&request),
                format!("/api/v1/projects/p1/tags/{segment}")
            );
            assert_eq!(request.method() == Method::DELETE, verb == "delete");
        }
    }
}
