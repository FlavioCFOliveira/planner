//! `comment`: list, show, add, edit, delete (FR-CMT-*).

use std::path::PathBuf;

use clap::{Args, Subcommand, ValueEnum};
use planner_api_types::dto::{CommentCreateRequest, CommentPatchRequest};

use crate::client::ApiRequest;
use crate::cmd::Context;
use crate::cmd::args::{self, PageArgs, ProjectArg};
use crate::cmd::designators;
use crate::exit::Exit;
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

/// A comment type, `kind` (FR-CMT-003, BR-CMT-001).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Kind {
    /// Something to verify or evaluate: a probable explanation or an unvalidated approach;
    /// always requires a decision.
    #[value(name = "HYPOTHESIS")]
    Hypothesis,
    /// Result of tests that were run: what happened and how.
    #[value(name = "TEST")]
    Test,
    /// A fact observed or discovered during the work, backed by evidence.
    #[value(name = "FINDING")]
    Finding,
    /// A choice that was made, with the alternatives considered and the justification.
    #[value(name = "DECISION")]
    Decision,
    /// Concrete progress on the Work Item: what has been done since the last entry.
    #[value(name = "PROGRESS")]
    Progress,
    /// A change to the Work Item's scope, requirements, priority or context; not work done.
    #[value(name = "UPDATE")]
    Update,
    /// Free context or reference information (links, observations) that fits no other type.
    #[value(name = "NOTE")]
    Note,
    /// An open question that needs an answer for the work to proceed correctly.
    #[value(name = "QUESTION")]
    Question,
    /// Work identified for later, outside the current scope; may become a new Work Item.
    #[value(name = "FOLLOW-UP")]
    FollowUp,
    /// Something currently preventing progress on this Work Item, and why.
    #[value(name = "BLOCKER")]
    Blocker,
    /// Handing the Work Item over to another person: current state, context, next steps.
    #[value(name = "HANDOFF")]
    Handoff,
    /// A premise accepted as true without verification so the work can proceed.
    #[value(name = "ASSUMPTION")]
    Assumption,
    /// A problem that has not happened yet but may, with its impact and mitigation.
    #[value(name = "RISK")]
    Risk,
    /// Result of a review of the work: what was reviewed, observations, verdict.
    #[value(name = "REVIEW")]
    Review,
    /// Existing technical debt identified while working; may become a Refactoring.
    #[value(name = "DEBT")]
    Debt,
}

impl Kind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Hypothesis => "HYPOTHESIS",
            Self::Test => "TEST",
            Self::Finding => "FINDING",
            Self::Decision => "DECISION",
            Self::Progress => "PROGRESS",
            Self::Update => "UPDATE",
            Self::Note => "NOTE",
            Self::Question => "QUESTION",
            Self::FollowUp => "FOLLOW-UP",
            Self::Blocker => "BLOCKER",
            Self::Handoff => "HANDOFF",
            Self::Assumption => "ASSUMPTION",
            Self::Risk => "RISK",
            Self::Review => "REVIEW",
            Self::Debt => "DEBT",
        }
    }
}

/// `comment list`.
#[derive(Debug, Args)]
pub struct ListArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Work Item id.
    #[arg(long, value_name = "ID", value_parser = designators::work_item_id)]
    wi: u32,
    #[command(flatten)]
    page: PageArgs,
}

/// A command on one comment.
#[derive(Debug, Args)]
pub struct IdArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Comment id.
    #[arg(value_parser = designators::comment_id)]
    id: u32,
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
    #[arg(long, value_name = "ID", value_parser = designators::work_item_id)]
    wi: u32,
    /// Comment type, written in upper case exactly as listed (e.g. DECISION, FOLLOW-UP).
    #[arg(long, value_enum)]
    kind: Kind,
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
    #[arg(value_parser = designators::comment_id)]
    id: u32,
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
        field_codes: &["REQUIRED", "TOO_LONG"],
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
            &a.wi.to_string(),
            "comments",
        ])),
        CommentCommand::Show(a) => ApiRequest::get(&comment(&a.project, a.id)),
        CommentCommand::Add(a) => {
            let body = CommentCreateRequest {
                kind: Some(a.kind.as_str().to_owned()),
                text: args::text(a.text.text, a.text.text_file.as_deref())?,
            };
            ApiRequest::post(&[
                "projects",
                &a.project.project,
                "workitems",
                &a.wi.to_string(),
                "comments",
            ])
            .json(args::body(&body)?)
        }
        CommentCommand::Edit(a) => {
            let body = CommentPatchRequest {
                text: args::text(a.text.text, a.text.text_file.as_deref())?,
            };
            ApiRequest::patch(&comment(&a.project, a.id)).json(args::body(&body)?)
        }
        CommentCommand::Delete(a) => ApiRequest::delete(&comment(&a.project, a.id)),
    })
}

/// `projects/{p}/comments/{id}`.
fn comment(project: &ProjectArg, id: u32) -> [String; 4] {
    [
        "projects".to_owned(),
        project.project.clone(),
        "comments".to_owned(),
        id.to_string(),
    ]
}
