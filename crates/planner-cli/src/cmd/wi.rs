//! `wi`: Work Item commands (FR-WI-*, FR-CLS-*, FR-TAG-005, FR-TAG-006, FR-VIEW-002,
//! FR-VIEW-006, FR-VIEW-028…033, FR-CLI-001).

use std::path::PathBuf;

use clap::{Args, Subcommand, ValueEnum};
use planner_api_types::dto::{WorkItemCreateRequest, WorkItemPatchRequest};

use crate::client::ApiRequest;
use crate::cmd::Context;
use crate::cmd::args::{self, PageArgs, ProjectArg};
use crate::exit::Exit;
use crate::output::CliError;
use crate::schema::Meta;

/// `planner wi <verb>`.
#[derive(Debug, Subcommand)]
pub enum WiCommand {
    /// List Work Items by id (a page), optionally filtered by Sprint, Release, parent, kind,
    /// title text and open or closed state; the given filters combine with AND (FR-VIEW-033).
    List(ListArgs),
    /// Show a Work Item with its tags and blocking links.
    Show(IdArgs),
    /// Create a Work Item.
    Create(CreateArgs),
    /// Change a Work Item's fields; omitted fields are unchanged.
    Update(UpdateArgs),
    /// Delete a Work Item, its comments, links and tag assignments.
    Delete(IdArgs),
    /// Close a Work Item (sets closeddt), subject to the closing rules.
    Close(IdArgs),
    /// Reopen a closed Work Item (clears closeddt), subject to the closing rules.
    Reopen(IdArgs),
    /// Apply a tag to a Work Item.
    Tag(TagArgs),
    /// Remove a tag from a Work Item.
    Untag(TagArgs),
    /// Make an Issue block a Work Item.
    Block(BlockArgs),
    /// Remove the blocking link between an Issue and a Work Item.
    Unblock(BlockArgs),
}

/// A Work Item type, `kind` (FR-WI-001, BR-WI-001…008).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Kind {
    /// Epic: a large business initiative that cannot be delivered within one Sprint; broken down
    /// into Features (BR-WI-001).
    #[value(name = "epic")]
    Epic,
    /// Feature: a software component that delivers clear value to the end user, usually within one
    /// Release (BR-WI-002).
    #[value(name = "feature")]
    Feature,
    /// User Story: a user need from that user's point of view: who, what and why (BR-WI-003).
    #[value(name = "userstory")]
    UserStory,
    /// Task: the technical breakdown of a User Story, Defect, Refactoring or Spike: the actual
    /// work (BR-WI-004).
    #[value(name = "task")]
    Task,
    /// Defect: a problem or failure that makes the software behave differently from what is expected
    /// (BR-WI-005).
    #[value(name = "defect")]
    Defect,
    /// Refactoring: internal work on code quality, performance or architecture without visible behaviour
    /// change: technical debt (BR-WI-006).
    #[value(name = "refactoring")]
    Refactoring,
    /// Spike: research or a prototype, needed before the real work can be estimated (BR-WI-007).
    #[value(name = "spike")]
    Spike,
    /// Issue: a Work Item that blocks the progress of the team's work (BR-WI-008).
    #[value(name = "issue")]
    Issue,
}

impl Kind {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Epic => "epic",
            Self::Feature => "feature",
            Self::UserStory => "userstory",
            Self::Task => "task",
            Self::Defect => "defect",
            Self::Refactoring => "refactoring",
            Self::Spike => "spike",
            Self::Issue => "issue",
        }
    }
}

/// The state filter of `wi list` (FR-VIEW-032).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum State {
    /// Open Work Items: closeddt is null.
    Open,
    /// Closed Work Items: closeddt is set.
    Closed,
}

impl State {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Closed => "closed",
        }
    }
}

/// `wi list`. `--kind` and `--state` are value enums, so a value outside them is refused
/// locally with `USAGE` before any request (cli.md C15).
#[derive(Debug, Args)]
pub struct ListArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Only Work Items of this Sprint id.
    #[arg(long, value_name = "ID")]
    sprint: Option<u16>,
    /// Only Work Items of this Release id.
    #[arg(long, value_name = "ID")]
    release: Option<u16>,
    /// Only the children of this Work Item id.
    #[arg(long, value_name = "ID")]
    parent: Option<u32>,
    /// Only Work Items of this type; repeat for several types (a Work Item of any of them).
    #[arg(long = "kind", value_enum, value_name = "KIND")]
    kinds: Vec<Kind>,
    /// Only Work Items whose title contains this text, ignoring letter case but not accents;
    /// the server trims it, and an empty text applies no filter.
    #[arg(long, value_name = "TEXT")]
    title: Option<String>,
    /// Only open (closeddt null) or only closed (closeddt set) Work Items.
    #[arg(long, value_enum)]
    state: Option<State>,
    #[command(flatten)]
    page: PageArgs,
}

/// A command on one Work Item.
#[derive(Debug, Args)]
pub struct IdArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Work Item id.
    id: u32,
}

/// The required description of `wi create`: inline or from a file.
#[derive(Debug, Args)]
#[group(required = true, multiple = false)]
pub struct DescRequired {
    /// Description text. Required: give this or --desc-file.
    #[arg(long, value_name = "TEXT")]
    desc: Option<String>,
    /// Read the description from a file; `-` reads stdin. Required: give this or --desc.
    #[arg(long, value_name = "PATH")]
    desc_file: Option<PathBuf>,
}

/// `wi create`.
#[derive(Debug, Args)]
pub struct CreateArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Work Item type; cannot be changed later.
    #[arg(long, value_enum)]
    kind: Kind,
    /// Title, 1 to 200 characters.
    #[arg(long, value_name = "TEXT")]
    title: String,
    #[command(flatten)]
    desc: DescRequired,
    /// Parent Work Item id (epic > feature > userstory > task; defect, refactoring, spike >
    /// task).
    #[arg(long, value_name = "ID")]
    parent: Option<u32>,
    /// Planned start date, YYYY-MM-DD (UTC).
    #[arg(long, value_name = "DATE")]
    planstart: Option<String>,
    /// Planned end date, YYYY-MM-DD (UTC).
    #[arg(long, value_name = "DATE")]
    planend: Option<String>,
    /// Start date-time, UTC: YYYY-MM-DDTHH:MM:SSZ, or with 1 to 3 fractional second digits
    /// (YYYY-MM-DDTHH:MM:SS.sssZ; .25 is 250 ms); more digits are refused.
    #[arg(long, value_name = "DATETIME_MS")]
    starteddt: Option<String>,
    /// Sprint id to assign it to.
    #[arg(long, value_name = "ID")]
    sprint: Option<u16>,
    /// Release id to assign it to.
    #[arg(long, value_name = "ID")]
    release: Option<u16>,
}

/// The optional description of `wi update`: inline or from a file.
#[derive(Debug, Args)]
#[group(required = false, multiple = false)]
pub struct DescOptional {
    /// New description text.
    #[arg(long, value_name = "TEXT")]
    desc: Option<String>,
    /// Read the new description from a file; `-` reads stdin.
    #[arg(long, value_name = "PATH")]
    desc_file: Option<PathBuf>,
}

/// `wi update`: `--<field>` sets a field, `--clear-<field>` sends `null`, an omitted field is
/// unchanged (web-api.md Representation, Update). `kind` is not offered: it cannot change
/// (FR-WI-010).
#[derive(Debug, Args)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "one independent `--clear-<field>` flag per clearable field"
)]
pub struct UpdateArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Work Item id.
    id: u32,
    /// New title, 1 to 200 characters.
    #[arg(long, value_name = "TEXT")]
    title: Option<String>,
    #[command(flatten)]
    desc: DescOptional,
    /// New parent Work Item id.
    #[arg(long, value_name = "ID")]
    parent: Option<u32>,
    /// Clear the parent (sends null).
    #[arg(long, conflicts_with = "parent")]
    clear_parent: bool,
    /// New planned start date, YYYY-MM-DD (UTC).
    #[arg(long, value_name = "DATE")]
    planstart: Option<String>,
    /// Clear the planned start date (sends null).
    #[arg(long, conflicts_with = "planstart")]
    clear_planstart: bool,
    /// New planned end date, YYYY-MM-DD (UTC).
    #[arg(long, value_name = "DATE")]
    planend: Option<String>,
    /// Clear the planned end date (sends null).
    #[arg(long, conflicts_with = "planend")]
    clear_planend: bool,
    /// New start date-time, UTC: YYYY-MM-DDTHH:MM:SSZ, or with 1 to 3 fractional second digits
    /// (YYYY-MM-DDTHH:MM:SS.sssZ; .25 is 250 ms); more digits are refused.
    #[arg(long, value_name = "DATETIME_MS")]
    starteddt: Option<String>,
    /// Clear the start date-time (sends null).
    #[arg(long, conflicts_with = "starteddt")]
    clear_starteddt: bool,
    /// New Sprint id.
    #[arg(long, value_name = "ID")]
    sprint: Option<u16>,
    /// Remove it from its Sprint (sends null).
    #[arg(long, conflicts_with = "sprint")]
    clear_sprint: bool,
    /// New Release id.
    #[arg(long, value_name = "ID")]
    release: Option<u16>,
    /// Remove it from its Release (sends null).
    #[arg(long, conflicts_with = "release")]
    clear_release: bool,
}

/// `wi tag` and `wi untag`.
#[derive(Debug, Args)]
pub struct TagArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Work Item id.
    id: u32,
    /// Tag id.
    #[arg(long, value_name = "ID")]
    tag: u16,
}

/// `wi block` and `wi unblock`.
#[derive(Debug, Args)]
pub struct BlockArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Id of the blocking Work Item, which must be an Issue.
    issue_id: u32,
    /// Id of the blocked Work Item.
    #[arg(long, value_name = "ID")]
    blocked: u32,
}

/// The codes of a change that moves cards on the boards (FR-KBN-021).
const POSITION: &str = "KBN_POSITION_EXHAUSTED";

/// The output and codes of each verb (`planner schema`).
pub const META: &[Meta] = &[
    Meta {
        verb: "list",
        output: "Page<WorkItem>",
        codes: &[],
    },
    Meta {
        verb: "show",
        output: "WorkItemDetail",
        codes: &[],
    },
    Meta {
        verb: "create",
        output: "WorkItem",
        codes: &[
            "WI_PARENT_NOT_ALLOWED",
            "CLS_PARENT_CLOSED",
            "SPR_KIND_NOT_ALLOWED",
            "SPR_ASSIGNMENT_FROZEN",
            "REL_KIND_NOT_ALLOWED",
            "REL_ASSIGNMENT_FROZEN",
            "REFERENCE_NOT_FOUND",
            "ID_SPACE_EXHAUSTED",
            POSITION,
        ],
    },
    Meta {
        verb: "update",
        output: "WorkItemDetail",
        codes: &[
            "WI_PARENT_NOT_ALLOWED",
            "CLS_NEW_PARENT_CLOSED",
            "SPR_KIND_NOT_ALLOWED",
            "SPR_ASSIGNMENT_FROZEN",
            "REL_KIND_NOT_ALLOWED",
            "REL_ASSIGNMENT_FROZEN",
            "REFERENCE_NOT_FOUND",
            POSITION,
        ],
    },
    Meta {
        verb: "delete",
        output: "{}",
        codes: &["WI_DELETE_FROZEN"],
    },
    Meta {
        verb: "close",
        output: "WorkItemDetail",
        codes: &[
            "CLS_OPEN_CHILDREN",
            "CLS_BLOCKED_BY_OPEN_ISSUE",
            "CLS_ALREADY_CLOSED",
            POSITION,
        ],
    },
    Meta {
        verb: "reopen",
        output: "WorkItemDetail",
        codes: &[
            "CLS_NOT_CLOSED",
            "CLS_PARENT_CLOSED",
            "CLS_BLOCKS_CLOSED_ITEM",
            "CLS_REOPEN_FROZEN",
            POSITION,
        ],
    },
    Meta {
        verb: "tag",
        output: "WorkItemDetail",
        codes: &["TAG_ALREADY_APPLIED", POSITION],
    },
    Meta {
        verb: "untag",
        output: "WorkItemDetail",
        codes: &[POSITION],
    },
    Meta {
        verb: "block",
        output: "{}",
        codes: &[
            "WI_BLOCKER_NOT_ISSUE",
            "WI_SELF_BLOCK",
            "WI_LINK_EXISTS",
            "WI_BLOCKING_CYCLE",
            "CLS_LINK_TO_CLOSED_ITEM",
        ],
    },
    Meta {
        verb: "unblock",
        output: "{}",
        codes: &[],
    },
];

/// Runs a `wi` command.
pub fn run(command: WiCommand, ctx: &Context) -> Result<Exit, CliError> {
    ctx.call(&request(command)?)
}

/// The request of a `wi` command.
fn request(command: WiCommand) -> Result<ApiRequest, CliError> {
    Ok(match command {
        WiCommand::List(a) => {
            // `kind` once per value, in the order given (web-api.md W10).
            let request = a.kinds.iter().fold(
                ApiRequest::get(&["projects", &a.project.project, "workitems"])
                    .query_opt("sprint", a.sprint)
                    .query_opt("release", a.release)
                    .query_opt("parent", a.parent),
                |request, kind| request.query("kind", kind.as_str()),
            );
            a.page.apply(
                request
                    .query_opt("title", a.title)
                    .query_opt("state", a.state.map(State::as_str)),
            )
        }
        WiCommand::Show(a) => ApiRequest::get(&item(&a.project, a.id)),
        WiCommand::Create(a) => {
            let body = WorkItemCreateRequest {
                kind: Some(a.kind.as_str().to_owned()),
                title: Some(a.title),
                desc: args::text(a.desc.desc, a.desc.desc_file.as_deref())?,
                parent: a.parent,
                planstart: a.planstart,
                planend: a.planend,
                starteddt: a.starteddt,
                sprint: a.sprint,
                release: a.release,
            };
            ApiRequest::post(&["projects", &a.project.project, "workitems"])
                .json(args::body(&body)?)
        }
        WiCommand::Update(a) => {
            let body = WorkItemPatchRequest {
                kind: None,
                title: a.title,
                desc: args::text(a.desc.desc, a.desc.desc_file.as_deref())?,
                parent: args::patch(a.parent, a.clear_parent),
                planstart: args::patch(a.planstart, a.clear_planstart),
                planend: args::patch(a.planend, a.clear_planend),
                starteddt: args::patch(a.starteddt, a.clear_starteddt),
                sprint: args::patch(a.sprint, a.clear_sprint),
                release: args::patch(a.release, a.clear_release),
            };
            ApiRequest::patch(&item(&a.project, a.id)).json(args::body(&body)?)
        }
        WiCommand::Delete(a) => ApiRequest::delete(&item(&a.project, a.id)),
        WiCommand::Close(a) => ApiRequest::post(&action(&a.project, a.id, "close")),
        WiCommand::Reopen(a) => ApiRequest::post(&action(&a.project, a.id, "reopen")),
        WiCommand::Tag(a) => ApiRequest::put(&link(&a.project, a.id, "tags", a.tag.into())),
        WiCommand::Untag(a) => ApiRequest::delete(&link(&a.project, a.id, "tags", a.tag.into())),
        WiCommand::Block(a) => ApiRequest::put(&link(&a.project, a.issue_id, "blocks", a.blocked)),
        WiCommand::Unblock(a) => {
            ApiRequest::delete(&link(&a.project, a.issue_id, "blocks", a.blocked))
        }
    })
}

/// `projects/{p}/workitems/{id}`.
fn item(project: &ProjectArg, id: u32) -> Vec<String> {
    vec![
        "projects".to_owned(),
        project.project.clone(),
        "workitems".to_owned(),
        id.to_string(),
    ]
}

/// `projects/{p}/workitems/{id}/{verb}`.
fn action(project: &ProjectArg, id: u32, verb: &str) -> Vec<String> {
    let mut path = item(project, id);
    path.push(verb.to_owned());
    path
}

/// `projects/{p}/workitems/{id}/{relation}/{other}`.
fn link(project: &ProjectArg, id: u32, relation: &str, other: u32) -> Vec<String> {
    let mut path = action(project, id, relation);
    path.push(other.to_string());
    path
}

#[cfg(test)]
mod tests {
    use clap::error::ErrorKind;
    use reqwest::Method;
    use serde_json::json;

    use super::*;
    use crate::cmd::Command;
    use crate::cmd::testing::{parse, target};

    fn wi_request(args: &[&str]) -> ApiRequest {
        match parse(args) {
            Ok(Command::Wi(verb)) => request(verb).expect("request"),
            other => panic!("not a wi command: {other:?}"),
        }
    }

    /// FR-VIEW-028…033, web-api.md W10: `kind` once per value in the order given, then
    /// `title` as given and `state`, before the page parameters.
    #[test]
    fn list_sends_the_filters_with_repeated_kind() {
        let request = wi_request(&[
            "wi",
            "list",
            "--project",
            "p1",
            "--sprint",
            "3",
            "--kind",
            "userstory",
            "--kind",
            "defect",
            "--kind",
            "userstory",
            "--title",
            " Password reset&x ",
            "--state",
            "open",
        ]);
        assert_eq!(request.method(), Method::GET);
        assert_eq!(
            target(&request),
            "/api/v1/projects/p1/workitems?sprint=3&kind=userstory&kind=defect&kind=userstory\
             &title=+Password+reset%26x+&state=open&limit=50&order=asc"
        );
        let request = wi_request(&["wi", "list", "--project", "p1", "--state", "closed"]);
        assert_eq!(
            target(&request),
            "/api/v1/projects/p1/workitems?state=closed&limit=50&order=asc"
        );
        let request = wi_request(&["wi", "list", "--project", "p1"]);
        assert_eq!(
            target(&request),
            "/api/v1/projects/p1/workitems?limit=50&order=asc"
        );
    }

    /// cli.md C15: an unknown `--kind` or `--state` is a parse error (`USAGE`, exit 2), so no
    /// request is built; the error names the value.
    #[test]
    fn list_refuses_unknown_kind_and_state_locally() {
        for (flag, value) in [
            ("--kind", "story"),
            ("--kind", "Task"),
            ("--state", "done"),
            ("--state", "OPEN"),
        ] {
            let err = parse(&["wi", "list", "--project", "p1", flag, value])
                .expect_err("refused before any request");
            assert_eq!(err.kind(), ErrorKind::InvalidValue, "{flag} {value}");
            assert!(
                err.to_string().contains(&format!("'{value}'")),
                "{flag} {value}: {err}"
            );
        }
    }

    /// web-api.md W15: a `starteddt` is passed as given, fractional digits included.
    #[test]
    fn starteddt_is_passed_as_given() {
        let request = wi_request(&[
            "wi",
            "update",
            "--project",
            "p1",
            "7",
            "--starteddt",
            "2026-12-07T10:11:12.25Z",
        ]);
        assert_eq!(request.method(), Method::PATCH);
        assert_eq!(target(&request), "/api/v1/projects/p1/workitems/7");
        assert_eq!(
            request.body(),
            Some(&json!({"starteddt": "2026-12-07T10:11:12.25Z"}))
        );
    }
}
