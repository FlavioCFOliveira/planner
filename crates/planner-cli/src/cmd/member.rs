//! `member`: list, search, add, set-role, remove (FR-ACC-001, FR-ACC-009, FR-ACC-014,
//! FR-ACC-018, FR-ACC-019, FR-ACC-020, FR-ACC-022). `--user` of `add`, `set-role` and
//! `remove` takes the user `id` or the user's `email`, which the server resolves
//! (FR-CLI-018…020; cli.md, User arguments, C18).

use clap::{Args, Subcommand, ValueEnum};
use planner_api_types::dto::{MemberCreateRequest, MemberPatchRequest, MemberUser};

use crate::client::ApiRequest;
use crate::cmd::Context;
use crate::cmd::args::{self, PageArgs, ProjectArg};
use crate::cmd::designators::{self, UserArg};
use crate::exit::Exit;
use crate::output::{CliError, DetailRewrite, DetailText};
use crate::schema::{Meta, Sends};

/// `planner member <verb>`.
#[derive(Debug, Subcommand)]
pub enum MemberCommand {
    /// List the project's members with their e-mail addresses and roles (a page; every role).
    ///
    /// Each item is {user: {id, display}, email, role}, email null when the user has none
    /// (FR-ACC-027). The user ids are what `wi assign --user` and the --assignee arguments take
    /// (an e-mail address works too); only owner and member can be assigned (FR-WI-030).
    List(ListArgs),
    /// Search active users (members included), by name, display name or e-mail (role owner).
    ///
    /// Prints the first 20 matches, each {id, display}, and `more`: true when there are more
    /// (refine --q); users who already hold a role in the project are listed too. The id is
    /// what `member add --user` takes (an e-mail address works too).
    Search(SearchArgs),
    /// Give a user a role in the project (role owner).
    ///
    /// A user id that is no user's is `NOT_FOUND` with requirement FR-ACC-023 and `user_id`
    /// (exit 5); a caller who is not owner is `FORBIDDEN` with `caller_role` and
    /// `required_role` (exit 4, FR-ACC-024), whatever the --user. A user who already holds a
    /// role in the project is `ACC_ALREADY_MEMBER` with `current_role`, whatever the --role
    /// (exit 6, FR-ACC-025), whose detail ends with the `planner member set-role` command to
    /// run to change it.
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

/// The help of `--user` of the membership verbs (C18).
const USER_HELP: &str = "The user: user id (digits only, from `planner member search`) or the \
                         user's e-mail address, compared ignoring letter case among active \
                         users; no match is NOT_FOUND, several are ACC_USER_AMBIGUOUS (with \
                         matching_users).";

/// `member add`.
#[derive(Debug, Args)]
pub struct AddArgs {
    #[command(flatten)]
    project: ProjectArg,
    #[arg(long, value_name = "USER", value_parser = designators::member_user, help = USER_HELP)]
    user: UserArg,
    /// Role to give.
    #[arg(long, value_enum)]
    role: Role,
}

/// `member set-role`.
#[derive(Debug, Args)]
pub struct SetRoleArgs {
    #[command(flatten)]
    project: ProjectArg,
    #[arg(long, value_name = "USER", value_parser = designators::member_user, help = USER_HELP)]
    user: UserArg,
    /// New role.
    #[arg(long, value_enum)]
    role: Role,
}

/// `member remove`.
#[derive(Debug, Args)]
pub struct RemoveArgs {
    #[command(flatten)]
    project: ProjectArg,
    #[arg(long, value_name = "USER", value_parser = designators::member_user, help = USER_HELP)]
    user: UserArg,
}

/// The output and codes of each verb (`planner schema`).
pub const META: &[Meta] = &[
    Meta {
        verb: "list",
        output: "Page<Member>",
        sends: Sends::Get,
        // A --after cursor beyond 16777215, the range of a membership id, is refused (field
        // after, W3; database-schema.md D2).
        codes: &["VALIDATION_FAILED"],
        field_codes: &["OUT_OF_RANGE"],
    },
    Meta {
        verb: "search",
        output: "UserSearchResult",
        sends: Sends::Get,
        codes: &["VALIDATION_FAILED"],
        field_codes: &["TOO_SHORT"],
    },
    Meta {
        verb: "add",
        output: "Member",
        sends: Sends::WriteBody,
        codes: &[
            "ACC_ALREADY_MEMBER",
            "ACC_USER_DEACTIVATED",
            "ACC_USER_AMBIGUOUS",
        ],
        field_codes: &[],
    },
    Meta {
        verb: "set-role",
        output: "Member",
        sends: Sends::WriteBody,
        codes: &["ACC_LAST_OWNER", "ACC_USER_AMBIGUOUS"],
        field_codes: &[],
    },
    Meta {
        verb: "remove",
        output: "{}",
        sends: Sends::Write,
        codes: &["ACC_LAST_OWNER", "ACC_USER_AMBIGUOUS"],
        field_codes: &[],
    },
];

/// Runs a `member` command. A 404 of FR-CLI-019 (a `--user` that is not digits and matches the
/// `email` of no active user) gets a `detail` naming `planner member search`; the 409
/// `ACC_ALREADY_MEMBER` of `member add` (FR-ACC-025) a `detail` ending with the `planner member
/// set-role` command to run (cli.md, User arguments).
pub fn run(command: MemberCommand, ctx: &Context) -> Result<Exit, CliError> {
    if let MemberCommand::Add(AddArgs { project, user, .. })
    | MemberCommand::SetRole(SetRoleArgs { project, user, .. })
    | MemberCommand::Remove(RemoveArgs { project, user }) = &command
        && let UserArg::Email(value) = user
    {
        ctx.rewrite_failure_detail(no_user_rewrite(&project.project, value));
    }
    if let MemberCommand::Add(AddArgs { project, user, .. }) = &command {
        ctx.rewrite_failure_detail(already_member_rewrite(&project.project, user));
    }
    ctx.call(&request(command)?)
}

/// The text appended to the `detail` of `ACC_ALREADY_MEMBER` (409, FR-ACC-025) of `member add`
/// for `project` and the `--user` value given: the `planner member set-role` command that
/// changes the role held, `<ROLE>` left for the role wanted (the server names the role held in
/// `current_role`).
fn already_member_rewrite(project: &str, user: &UserArg) -> DetailRewrite {
    DetailRewrite {
        status: 409,
        requirement: "FR-ACC-025",
        detail: DetailText::Append(format!(
            "; to change it, run planner member set-role --project {project} --user {} --role \
             <ROLE>",
            user.segment()
        )),
    }
}

/// The `detail` of FR-CLI-019 for `project` and the `--user` value given, which was not a
/// user id and so was looked up as an `email` (FR-CLI-018): it states both, since the value
/// need not look like an e-mail address (`bruno`), and names `planner member search`.
fn no_user_rewrite(project: &str, value: &str) -> DetailRewrite {
    DetailRewrite {
        status: 404,
        requirement: "FR-CLI-019",
        detail: DetailText::Replace(format!(
            "'{value}' is not a user id (a user id is digits only) and no active user has it as \
             e-mail address; designate the user by user id or e-mail address: run planner \
             member search --project {project} --q <text> to find the user id."
        )),
    }
}

/// The request of a `member` command: the user as a JSON number (id) or string (`email`) in
/// the `POST` body, and as the `{user}` path segment, an `email` percent-encoded outside the
/// RFC 3986 unreserved set (C18).
pub(super) fn request(command: MemberCommand) -> Result<ApiRequest, CliError> {
    Ok(match command {
        MemberCommand::List(a) => a.page.apply(ApiRequest::get(&[
            "projects",
            &a.project.project,
            "members",
        ])),
        MemberCommand::Search(a) => {
            ApiRequest::get(&["projects", &a.project.project, "user-search"]).query("q", a.q)
        }
        MemberCommand::Add(a) => {
            let user = match a.user {
                UserArg::Id(id) => MemberUser::Id(id),
                UserArg::Email(email) => MemberUser::Email(email),
            };
            let body = MemberCreateRequest {
                user: Some(user),
                role: Some(a.role.as_str().to_owned()),
            };
            ApiRequest::post(&["projects", &a.project.project, "members"]).json(args::body(&body)?)
        }
        MemberCommand::SetRole(a) => {
            let body = MemberPatchRequest {
                role: Some(a.role.as_str().to_owned()),
            };
            ApiRequest::patch(&["projects", &a.project.project, "members"])
                .strict_segment(&a.user.segment())
                .json(args::body(&body)?)
        }
        MemberCommand::Remove(a) => {
            ApiRequest::delete(&["projects", &a.project.project, "members"])
                .strict_segment(&a.user.segment())
        }
    })
}

#[cfg(test)]
mod tests {
    use reqwest::Method;
    use serde_json::json;

    use super::*;
    use crate::cmd::Command;
    use crate::cmd::testing::{parse, target};

    fn member_request(args: &[&str]) -> ApiRequest {
        match parse(args) {
            Ok(Command::Member(verb)) => request(verb).expect("request"),
            other => panic!("not a member command: {other:?}"),
        }
    }

    /// FR-CLI-018, C18: `--user` is sent as a number for an id and as a string for an e-mail
    /// address; in the path, an e-mail address is percent-encoded outside the unreserved set.
    #[test]
    fn fr_cli_018_user_is_sent_as_an_id_or_an_email() {
        let request = member_request(&[
            "member",
            "add",
            "--project",
            "p1",
            "--user",
            "7",
            "--role",
            "member",
        ]);
        assert_eq!(request.body(), Some(&json!({"user": 7, "role": "member"})));
        let request = member_request(&[
            "member",
            "add",
            "--project",
            "p1",
            "--user",
            "Ana@Example.com",
            "--role",
            "viewer",
        ]);
        assert_eq!(
            request.body(),
            Some(&json!({"user": "Ana@Example.com", "role": "viewer"}))
        );
        let request = member_request(&[
            "member",
            "set-role",
            "--project",
            "p1",
            "--user",
            "team+x@example.com",
            "--role",
            "owner",
        ]);
        assert_eq!(request.method(), Method::PATCH);
        assert_eq!(
            target(&request),
            "/api/v1/projects/p1/members/team%2Bx%40example.com"
        );
        let request = member_request(&["member", "remove", "--project", "p1", "--user", "9"]);
        assert_eq!(request.method(), Method::DELETE);
        assert_eq!(target(&request), "/api/v1/projects/p1/members/9");
        // Digits beyond an unsigned 32-bit integer are a usage failure before any request.
        assert!(
            parse(&[
                "member",
                "remove",
                "--project",
                "p1",
                "--user",
                "4294967296"
            ])
            .is_err()
        );
    }

    /// FR-CLI-019: the replacement `detail` states that the value is no user id and no active
    /// user's e-mail address, and names `planner member search` for the project.
    #[test]
    fn fr_cli_019_detail_names_member_search() {
        let rewrite = no_user_rewrite("p1", "bruno");
        assert_eq!((rewrite.status, rewrite.requirement), (404, "FR-CLI-019"));
        assert_eq!(
            rewrite.detail,
            DetailText::Replace(
                "'bruno' is not a user id (a user id is digits only) and no active user has it as \
             e-mail address; designate the user by user id or e-mail address: run planner member \
             search --project p1 --q <text> to find the user id."
                    .to_owned()
            )
        );
    }

    /// FR-ACC-025: `member add` refused because the user already holds a role gets the `planner
    /// member set-role` command for the project and the `--user` value given, appended to the
    /// server's `detail`.
    #[test]
    fn fr_acc_025_already_member_names_set_role() {
        for (user, written) in [
            (UserArg::Id(35), "35"),
            (
                UserArg::Email("ana@example.com".to_owned()),
                "ana@example.com",
            ),
        ] {
            let rewrite = already_member_rewrite("p1", &user);
            assert_eq!((rewrite.status, rewrite.requirement), (409, "FR-ACC-025"));
            assert_eq!(
                rewrite.detail,
                DetailText::Append(format!(
                    "; to change it, run planner member set-role --project p1 --user {written} \
                     --role <ROLE>"
                ))
            );
        }
    }

    /// FR-CLI-018: `--user ""` can match no user, so it is a usage failure before any request.
    #[test]
    fn fr_cli_018_empty_user_is_a_usage_failure() {
        for verb in [
            &[
                "member",
                "add",
                "--project",
                "p1",
                "--user",
                "",
                "--role",
                "member",
            ][..],
            &[
                "member",
                "set-role",
                "--project",
                "p1",
                "--user",
                "",
                "--role",
                "owner",
            ],
            &["member", "remove", "--project", "p1", "--user", ""],
        ] {
            let err = parse(verb).expect_err("empty --user");
            assert_eq!(
                err.kind(),
                clap::error::ErrorKind::ValueValidation,
                "{verb:?}"
            );
        }
    }
}
