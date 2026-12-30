//! `member`: list, search, add, set-role, remove (FR-ACC-001, FR-ACC-009, FR-ACC-014,
//! FR-ACC-018, FR-ACC-019, FR-ACC-020, FR-ACC-022). `--user` of `add`, `set-role` and
//! `remove` takes the user `id` or the user's `email`, which the server resolves
//! (FR-CLI-018…020; cli.md, User arguments, C18).

use clap::{Args, Subcommand};
use planner_api_types::dto::{MemberCreateRequest, MemberPatchRequest};

use crate::client::ApiRequest;
use crate::cmd::Context;
use crate::cmd::args::{self, IntervalArgs, ProjectArg};
use crate::cmd::designators::UserArg;
use crate::exit::Exit;
use crate::limits::{Choice, ORDER, ROLE};
use crate::output::{CliError, DetailRewrite, DetailText};
use crate::schema::{Meta, Sends};

/// `planner member <verb>`.
#[derive(Debug, Subcommand)]
pub enum MemberCommand {
    /// List the project's members with their e-mail addresses and roles (a page; every role), in
    /// the order of their names to display, optionally filtered.
    ///
    /// --role and --search filter the list and combine with AND; without them every member is
    /// listed. The page's total counts the members that pass the filter. A user who is not a
    /// member is never in it: `member search` finds those.
    ///
    /// Example: `planner member list --project <p> --role owner --search jose`.
    ///
    /// Each item is {user: {id, display}, email, role}, email null when the user has none
    /// (FR-ACC-027). The user ids are what `wi assign --user` and the --assignee arguments take
    /// (an e-mail address works too); only owner and member can be assigned (FR-WI-030).
    List(ListArgs),
    /// Search active users (members included), by name, display name or e-mail (role owner).
    ///
    /// It searches every active user of the platform, to find whom to add; to search only the
    /// project's members, with their roles and in any role, use `member list --search`.
    ///
    /// Prints the first {user-search-results} matches, each {id, display}, and `more`: true when there are more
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

/// `member list`.
#[derive(Debug, Args)]
pub struct ListArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Only members with this role: owner, member or viewer, in lower case as written; any other
    /// value is refused (`MALFORMED`, FR-ACC-028), and so are two different ones
    /// (`SINGLE_VALUE`).
    #[arg(long, value_name = "ROLE", value_parser = ROLE)]
    role: Vec<Choice>,
    /// Only members whose name to display (`display`) or `email` contains this text, ignoring
    /// letter case and accents (`jose` finds `José`), unlike the --search of the other lists,
    /// which do not ignore accents. `#<id>` selects only the member with that user id (quote it
    /// in a shell: '#3'); the server trims the text, which has no minimum length, and an empty
    /// one applies no filter (BR-ACC-004); two different texts are refused (`SINGLE_VALUE`).
    #[arg(long, value_name = "TEXT")]
    search: Vec<String>,
    #[command(flatten)]
    interval: IntervalArgs,
    /// Order by name to display, ignoring letter case and accents, then by user id; a member
    /// without a name is ordered as `User #<id>`: asc, from A to Z, or desc, the exact reverse
    /// (default asc).
    #[arg(long, value_name = "ORDER", value_parser = ORDER)]
    order: Option<Choice>,
}

/// `member search`.
#[derive(Debug, Args)]
pub struct SearchArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Search term: at least {search-term-min} characters; case and accents ignored.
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
    #[arg(long, value_name = "USER", help = USER_HELP)]
    user: UserArg,
    /// Role to give.
    #[arg(long, value_name = "ROLE", value_parser = ROLE)]
    role: Choice,
}

/// `member set-role`.
#[derive(Debug, Args)]
pub struct SetRoleArgs {
    #[command(flatten)]
    project: ProjectArg,
    #[arg(long, value_name = "USER", help = USER_HELP)]
    user: UserArg,
    /// New role.
    #[arg(long, value_name = "ROLE", value_parser = ROLE)]
    role: Choice,
}

/// `member remove`.
#[derive(Debug, Args)]
pub struct RemoveArgs {
    #[command(flatten)]
    project: ProjectArg,
    #[arg(long, value_name = "USER", help = USER_HELP)]
    user: UserArg,
}

/// The output and codes of each verb (`planner schema`).
pub const META: &[Meta] = &[
    Meta {
        verb: "list",
        output: "Page<Member>",
        sends: Sends::Get,
        // A --role outside its list, or two different values of an option (FR-ACC-028).
        codes: &["VALIDATION_FAILED"],
        field_codes: &["MALFORMED", "SINGLE_VALUE"],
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
            "VALIDATION_FAILED",
        ],
        field_codes: &["REQUIRED", "MALFORMED"],
    },
    Meta {
        verb: "set-role",
        output: "Member",
        sends: Sends::WriteBody,
        codes: &["ACC_LAST_OWNER", "ACC_USER_AMBIGUOUS", "VALIDATION_FAILED"],
        field_codes: &["REQUIRED", "MALFORMED"],
    },
    Meta {
        verb: "remove",
        output: "{}",
        sends: Sends::Write,
        codes: &["ACC_LAST_OWNER", "ACC_USER_AMBIGUOUS", "VALIDATION_FAILED"],
        field_codes: &["MALFORMED"],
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
        && let Some(value) = user.email()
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
            user.0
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
        MemberCommand::List(a) => {
            let list = ApiRequest::get(&["projects", &a.project.project, "members"]);
            a.interval
                .apply(args::list_filter(list, "role", &a.role, &a.search))
                .query_opt("order", a.order.as_ref().map(|order| &order.0))
        }
        MemberCommand::Search(a) => {
            ApiRequest::get(&["projects", &a.project.project, "user-search"]).query("q", a.q)
        }
        MemberCommand::Add(a) => {
            let body = MemberCreateRequest {
                user: Some(a.user.member()),
                role: Some(a.role.0),
            };
            ApiRequest::post(&["projects", &a.project.project, "members"]).json(args::body(&body)?)
        }
        MemberCommand::SetRole(a) => {
            let body = MemberPatchRequest {
                role: Some(Some(a.role.0)),
            };
            ApiRequest::patch(&["projects", &a.project.project, "members", &a.user.0])
                .json(args::body(&body)?)
        }
        MemberCommand::Remove(a) => {
            ApiRequest::delete(&["projects", &a.project.project, "members", &a.user.0])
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

    /// FR-CLI-028, FR-PLT-034: `--role` and `--search` are sent as given, before the page
    /// parameters, one that the server refuses and a repeated one included.
    #[test]
    fn list_sends_the_filter_as_given() {
        for (options, query) in [
            (&[][..], ""),
            (&["--role", "owner"], "?role=owner"),
            (&["--search", " José "], "?search=+Jos%C3%A9+"),
            (&["--search", "#3"], "?search=%233"),
            (&["--search", ""], "?search="),
            (&["--role", "Owner"], "?role=Owner"),
            (&["--role", "a", "--role", "b"], "?role=a&role=b"),
            (
                &[
                    "--order", "desc", "--limit", "10", "--search", "ana", "--role", "viewer",
                ],
                "?role=viewer&search=ana&limit=10&order=desc",
            ),
        ] {
            let mut args = vec!["member", "list", "--project", "p1"];
            args.extend(options);
            let request = member_request(&args);
            assert_eq!(request.method(), Method::GET, "{options:?}");
            assert_eq!(
                target(&request),
                format!("/api/v1/projects/p1/members{query}"),
                "{options:?}"
            );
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
        for written in ["35", "ana@example.com"] {
            let rewrite = already_member_rewrite("p1", &UserArg(written.to_owned()));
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
}
