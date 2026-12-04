//! `member`: list, search, add, set-role, remove (FR-ACC-001, FR-ACC-009, FR-ACC-014,
//! FR-ACC-018, FR-ACC-019, FR-ACC-020, FR-ACC-022). Users are designated by their user `id`
//! (FR-IDN-026).

use clap::{Args, Subcommand, ValueEnum};
use planner_api_types::dto::{MemberCreateRequest, MemberPatchRequest};

use crate::client::ApiRequest;
use crate::cmd::Context;
use crate::cmd::args::{self, PageArgs, ProjectArg};
use crate::exit::Exit;
use crate::output::CliError;
use crate::schema::Meta;

/// `planner member <verb>`.
#[derive(Debug, Subcommand)]
pub enum MemberCommand {
    /// List the project's members and their roles (a page).
    List(ListArgs),
    /// Search active users to add, by name, display name or e-mail: first 20 and `more` (role owner).
    Search(SearchArgs),
    /// Give a user a role in the project (role owner).
    Add(AddArgs),
    /// Change a member's role (role owner).
    SetRole(SetRoleArgs),
    /// Remove a member from the project (role owner).
    Remove(RemoveArgs),
}

/// A project role (FR-ACC-002).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Role {
    /// Everything a member can, and also changes the project's settings (FR-ACC-003).
    Owner,
    /// Uses the project: Work Items, comments, tags, Sprints, Releases, card moves (FR-ACC-004).
    Member,
    /// Consults everything in the project and modifies nothing (FR-ACC-005).
    Viewer,
}

impl Role {
    fn as_str(self) -> &'static str {
        match self {
            Self::Owner => "owner",
            Self::Member => "member",
            Self::Viewer => "viewer",
        }
    }
}

/// `member list`.
#[derive(Debug, Args)]
pub struct ListArgs {
    #[command(flatten)]
    project: ProjectArg,
    #[command(flatten)]
    page: PageArgs,
}

/// `member search`.
#[derive(Debug, Args)]
pub struct SearchArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Search term: at least 2 characters; case and accents ignored.
    #[arg(long, value_name = "TEXT")]
    q: String,
}

/// `member add`.
#[derive(Debug, Args)]
pub struct AddArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// User id (from `member search`).
    #[arg(long, value_name = "ID")]
    user: u32,
    /// Role to give.
    #[arg(long, value_enum)]
    role: Role,
}

/// `member set-role`.
#[derive(Debug, Args)]
pub struct SetRoleArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// User id of the member.
    #[arg(long, value_name = "ID")]
    user: u32,
    /// New role.
    #[arg(long, value_enum)]
    role: Role,
}

/// `member remove`.
#[derive(Debug, Args)]
pub struct RemoveArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// User id of the member.
    #[arg(long, value_name = "ID")]
    user: u32,
}

/// The output and codes of each verb (`planner schema`).
pub const META: &[Meta] = &[
    Meta {
        verb: "list",
        output: "Page<Member>",
        codes: &[],
    },
    Meta {
        verb: "search",
        output: "UserSearchResult",
        codes: &[],
    },
    Meta {
        verb: "add",
        output: "Member",
        codes: &[
            "ACC_ALREADY_MEMBER",
            "ACC_NO_PROFILE",
            "ACC_USER_DEACTIVATED",
            "REFERENCE_NOT_FOUND",
        ],
    },
    Meta {
        verb: "set-role",
        output: "Member",
        codes: &["ACC_LAST_OWNER"],
    },
    Meta {
        verb: "remove",
        output: "{}",
        codes: &["ACC_LAST_OWNER"],
    },
];

/// Runs a `member` command.
pub fn run(command: MemberCommand, ctx: &Context) -> Result<Exit, CliError> {
    let request = match command {
        MemberCommand::List(a) => a.page.apply(ApiRequest::get(&[
            "projects",
            &a.project.project,
            "members",
        ])),
        MemberCommand::Search(a) => {
            ApiRequest::get(&["projects", &a.project.project, "user-search"]).query("q", a.q)
        }
        MemberCommand::Add(a) => {
            let body = MemberCreateRequest {
                user: Some(a.user),
                role: Some(a.role.as_str().to_owned()),
            };
            ApiRequest::post(&["projects", &a.project.project, "members"]).json(args::body(&body)?)
        }
        MemberCommand::SetRole(a) => {
            let body = MemberPatchRequest {
                role: Some(a.role.as_str().to_owned()),
            };
            ApiRequest::patch(&[
                "projects",
                &a.project.project,
                "members",
                &a.user.to_string(),
            ])
            .json(args::body(&body)?)
        }
        MemberCommand::Remove(a) => ApiRequest::delete(&[
            "projects",
            &a.project.project,
            "members",
            &a.user.to_string(),
        ]),
    };
    ctx.call(&request)
}
