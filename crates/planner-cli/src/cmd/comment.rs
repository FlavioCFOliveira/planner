//! `comment`: list, show, add, edit, delete (FR-CMT-*).

use std::path::PathBuf;

use clap::{Args, Subcommand};
use planner_api_types::dto::{CommentCreateRequest, CommentPatchRequest};

use crate::client::ApiRequest;
use crate::cmd::Context;
use crate::cmd::args::{self, PageArgs, ProjectArg};
use crate::cmd::designators::Id32;
use crate::exit::Exit;
use crate::limits::{COMMENT_KIND, Choice};
use crate::output::CliError;
use crate::schema::{Meta, Sends};

/// `planner comment <verb>`.
#[derive(Debug, Subcommand)]
pub enum CommentCommand {
    /// List a Work Item's comments by id: its work log (a page).
    List(ListArgs),
    /// Show a comment.
    Show(IdArgs),
    /// Add a comment to a Work Item.
    Add(AddArgs),
    /// Replace a comment's text (author while member or owner, or owner).
    Edit(EditArgs),
    /// Delete a comment (author while member or owner, or owner).
    Delete(IdArgs),
}

/// `comment list`.
#[derive(Debug, Args)]
pub struct ListArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Work Item id.
    #[arg(long, value_name = "ID")]
    wi: Id32,
    #[command(flatten)]
    page: PageArgs,
}

/// A command on one comment.
#[derive(Debug, Args)]
pub struct IdArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Comment id.
    id: Id32,
}

/// The comment text: inline or from a file.
#[derive(Debug, Args)]
#[group(required = true, multiple = false)]
pub struct TextInput {
    /// Comment text. Required: give this or --text-file.
    #[arg(long, value_name = "TEXT")]
    text: Option<String>,
    /// Read the comment text from a file; `-` reads stdin. Required: give this or --text.
    #[arg(long, value_name = "PATH")]
    text_file: Option<PathBuf>,
}

/// `comment add`.
#[derive(Debug, Args)]
pub struct AddArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Work Item id.
    #[arg(long, value_name = "ID")]
    wi: Id32,
    /// Comment type, written in upper case exactly as listed (e.g. DECISION, FOLLOW-UP).
    #[arg(long, value_name = "KIND", value_parser = COMMENT_KIND)]
    kind: Choice,
    #[command(flatten)]
    text: TextInput,
}

/// `comment edit`: the API changes `text` only (`PATCH …/comments/{id}`, FR-CMT-006,
/// FR-CMT-008).
#[derive(Debug, Args)]
pub struct EditArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Comment id.
    id: Id32,
    #[command(flatten)]
    text: TextInput,
}

/// The output and codes of each verb (`planner schema`).
pub const META: &[Meta] = &[
    Meta {
        verb: "list",
        output: "Page<Comment>",
        sends: Sends::Get,
        codes: &[],
        field_codes: &[],
    },
    Meta {
        verb: "show",
        output: "Comment",
        sends: Sends::Get,
        codes: &[],
        field_codes: &[],
    },
    Meta {
        verb: "add",
        output: "Comment",
        sends: Sends::WriteBody,
        codes: &["ID_SPACE_EXHAUSTED", "VALIDATION_FAILED"],
        field_codes: &["REQUIRED", "TOO_LONG", "MALFORMED"],
    },
    Meta {
        verb: "edit",
        output: "Comment",
        sends: Sends::WriteBody,
        codes: &["VALIDATION_FAILED"],
        field_codes: &["REQUIRED", "TOO_LONG"],
    },
    Meta {
        verb: "delete",
        output: "{}",
        sends: Sends::Write,
        codes: &[],
        field_codes: &[],
    },
];

/// Runs a `comment` command.
pub fn run(command: CommentCommand, ctx: &Context) -> Result<Exit, CliError> {
    ctx.call(&request(command)?)
}

/// The request of a `comment` command; a `--text-file` is read here.
pub(super) fn request(command: CommentCommand) -> Result<ApiRequest, CliError> {
    Ok(match command {
        CommentCommand::List(a) => a.page.apply(ApiRequest::get(&[
            "projects",
            &a.project.project,
            "workitems",
            &a.wi.0,
            "comments",
        ])),
        CommentCommand::Show(a) => ApiRequest::get(&comment(&a.project, &a.id)),
        CommentCommand::Add(a) => {
            let body = CommentCreateRequest {
                kind: Some(a.kind.0),
                text: args::text(a.text.text, a.text.text_file.as_deref())?,
            };
            ApiRequest::post(&[
                "projects",
                &a.project.project,
                "workitems",
                &a.wi.0,
                "comments",
            ])
            .json(args::body(&body)?)
        }
        CommentCommand::Edit(a) => {
            let body = CommentPatchRequest {
                text: args::text(a.text.text, a.text.text_file.as_deref())?.map(Some),
            };
            ApiRequest::patch(&comment(&a.project, &a.id)).json(args::body(&body)?)
        }
        CommentCommand::Delete(a) => ApiRequest::delete(&comment(&a.project, &a.id)),
    })
}

/// `projects/{p}/comments/{id}`.
fn comment(project: &ProjectArg, Id32(id): &Id32) -> [String; 4] {
    [
        "projects".to_owned(),
        project.project.clone(),
        "comments".to_owned(),
        id.clone(),
    ]
}
