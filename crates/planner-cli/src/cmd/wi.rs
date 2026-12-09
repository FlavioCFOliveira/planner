//! `wi`: Work Item commands (FR-WI-*, FR-CLS-*, FR-TAG-005, FR-TAG-006, FR-VIEW-002,
//! FR-VIEW-006, FR-VIEW-028…034, FR-CLI-001). The assignee arguments take a user id or an
//! `email`, which the server resolves (cli.md, Assignee arguments, C23; FR-CLI-018…020).

use std::path::PathBuf;

use clap::{Args, Subcommand, ValueEnum};
use planner_api_types::dto::{MemberUser, WorkItemCreateRequest, WorkItemPatchRequest};

use crate::client::ApiRequest;
use crate::cmd::Context;
use crate::cmd::args::{self, AssigneeFilterArgs, PageArgs, ProjectArg};
use crate::cmd::designators::{self, TagArg, UserArg};
use crate::exit::Exit;
use crate::output::{CliError, ErrorCode};
use crate::schema::{Meta, Sends};

/// `planner wi <verb>`.
#[derive(Debug, Subcommand)]
pub enum WiCommand {
    /// List Work Items by id (a page), optionally filtered.
    ///
    /// Filters: Sprint, Release, parent, kind, title text, open or closed state, and assignee
    /// (--assignee <USER> or --no-assignee); the given filters combine with AND (FR-VIEW-033,
    /// FR-VIEW-034). Each Work Item carries `assignee`: {id, display} or null.
    List(ListArgs),
    /// Show a Work Item with its tags and blocking links.
    Show(IdArgs),
    /// Create a Work Item, optionally assigned to a user (--assignee).
    Create(CreateArgs),
    /// Change a Work Item's fields; omitted fields are unchanged.
    ///
    /// The assignee is not changed here: use `wi assign` and `wi unassign`.
    Update(UpdateArgs),
    /// Assign a Work Item to a user, replacing any current assignee; prints the Work Item.
    ///
    /// --user is the user id or the user's e-mail address. Only a user who holds the owner or
    /// member role in the project can be assigned: a viewer, a non-member, a deactivated user
    /// or an administrator without a role is `WI_ASSIGNEE_INELIGIBLE` with `user_id` (exit 6,
    /// FR-WI-030); a user id that is no user's is `NOT_FOUND` with requirement FR-WI-031 and
    /// `user_id` (exit 5). Assigning the current assignee again changes nothing. Allowed for
    /// any kind, open or closed, and in a closed Sprint or a released Release (FR-WI-035).
    /// Needs the owner or member role (FR-WI-029).
    Assign(AssignArgs),
    /// Remove the assignee of a Work Item; prints the Work Item.
    ///
    /// A Work Item without assignee is left unchanged (FR-WI-034). Needs the owner or member
    /// role (FR-WI-029).
    Unassign(IdArgs),
    /// Delete a Work Item, its comments, links and tag assignments.
    ///
    /// Refused with `WI_DELETE_FROZEN` while it is in a closed Sprint or a released Release
    /// (`closed_sprint` and `released_release` give their ids, null when not applicable,
    /// FR-WI-024).
    Delete(IdArgs),
    /// Close a Work Item (sets closeddt), subject to the closing rules.
    ///
    /// Refused with `CLS_OPEN_CHILDREN` while it has open children (`open_children` lists their
    /// ids) and with `CLS_BLOCKED_BY_OPEN_ISSUE` while an open Issue blocks it (`blocking_issues`
    /// lists the Issue ids) (BR-CLS-001, BR-CLS-002).
    Close(IdArgs),
    /// Reopen a closed Work Item (clears closeddt), subject to the closing rules.
    ///
    /// Refused with `CLS_NOT_CLOSED` when it is open (FR-CLS-008), `CLS_PARENT_CLOSED` while its
    /// parent is closed (`parent` gives the parent's id, FR-CLS-002), `CLS_BLOCKS_CLOSED_ITEM`
    /// for an Issue that blocks closed Work Items (`closed_items` lists their ids, FR-CLS-003),
    /// and `CLS_REOPEN_FROZEN` while it is in a closed Sprint or a released Release
    /// (`closed_sprint` and `released_release` give their ids, null when not applicable,
    /// FR-CLS-006).
    Reopen(IdArgs),
    /// Apply a tag to a Work Item: `--tag` is the tag id or its name / `name::value`.
    Tag(TagArgs),
    /// Remove a tag from a Work Item: `--tag` is the tag id or its name / `name::value`.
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
    #[arg(long, value_name = "ID", value_parser = designators::sprint_id)]
    sprint: Option<u16>,
    /// Only Work Items of this Release id.
    #[arg(long, value_name = "ID", value_parser = designators::release_id)]
    release: Option<u16>,
    /// Only the children of this Work Item id.
    #[arg(long, value_name = "ID", value_parser = designators::work_item_id)]
    parent: Option<u32>,
    /// Only Work Items of this type, written in lower case as listed; repeat for several types
    /// (a Work Item of any of them).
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
    assignee: AssigneeFilterArgs,
    #[command(flatten)]
    page: PageArgs,
}

/// `wi assign`.
#[derive(Debug, Args)]
pub struct AssignArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Work Item id.
    #[arg(value_parser = designators::work_item_id)]
    id: u32,
    #[arg(
        long,
        value_name = "USER",
        value_parser = designators::assignee_user,
        help = args::ASSIGNEE_HELP
    )]
    user: UserArg,
}

/// A command on one Work Item.
#[derive(Debug, Args)]
pub struct IdArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Work Item id.
    #[arg(value_parser = designators::work_item_id)]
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
    /// Work Item type, written in lower case as listed (e.g. userstory); cannot be changed
    /// later.
    #[arg(long, value_enum)]
    kind: Kind,
    /// Title, 1 to 200 characters.
    #[arg(long, value_name = "TEXT")]
    title: String,
    #[command(flatten)]
    desc: DescRequired,
    /// Parent Work Item id. Allowed parent kinds by child kind: feature under epic; userstory
    /// under feature; task under userstory, defect, refactoring or spike. epic, issue, defect,
    /// refactoring and spike never take a parent (BR-WI-014, BR-WI-016); a refused pair is
    /// `WI_PARENT_NOT_ALLOWED`, whose `allowed_parent_kinds` lists the allowed kinds.
    #[arg(long, value_name = "ID", value_parser = designators::work_item_id)]
    parent: Option<u32>,
    /// Planned start date, YYYY-MM-DD (UTC). Not checked against --planend: a start after the
    /// end is accepted (FR-WI-014).
    #[arg(long, value_name = "DATE")]
    planstart: Option<String>,
    /// Planned end date, YYYY-MM-DD (UTC). Not checked against --planstart: an end before the
    /// start is accepted (FR-WI-014).
    #[arg(long, value_name = "DATE")]
    planend: Option<String>,
    /// Start date-time, UTC, with the trailing Z: YYYY-MM-DDTHH:MM:SSZ, or with 1 to 3
    /// fractional second digits (YYYY-MM-DDTHH:MM:SS.sssZ; .25 is 250 ms). A value without the Z is
    /// refused before sending (`USAGE`); more than 3 digits are refused by the server
    /// (`VALIDATION_FAILED`, `MALFORMED`, FR-WI-026).
    #[arg(long, value_name = "DATETIME_MS", value_parser = designators::datetime_ms)]
    starteddt: Option<String>,
    /// Sprint id to assign it to.
    #[arg(long, value_name = "ID", value_parser = designators::sprint_id)]
    sprint: Option<u16>,
    /// Release id to assign it to.
    #[arg(long, value_name = "ID", value_parser = designators::release_id)]
    release: Option<u16>,
    /// The assignee, who must hold the owner or member role in the project (else
    /// `WI_ASSIGNEE_INELIGIBLE`, exit 6): user id (digits only; planner member list --project
    /// <NAME> lists the members with their user ids) or the user's e-mail address, compared
    /// ignoring letter case among active users. Omitted: no assignee.
    #[arg(long, value_name = "USER", value_parser = designators::assignee_user)]
    assignee: Option<UserArg>,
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
    #[arg(value_parser = designators::work_item_id)]
    id: u32,
    /// New title, 1 to 200 characters.
    #[arg(long, value_name = "TEXT")]
    title: Option<String>,
    #[command(flatten)]
    desc: DescOptional,
    /// New parent Work Item id; the allowed parent kinds are those of `wi create --parent`
    /// (epic, issue, defect, refactoring and spike never take a parent). A closed parent for
    /// an open Work Item is `CLS_NEW_PARENT_CLOSED`, whose `parent` gives its id (FR-CLS-005).
    #[arg(long, value_name = "ID", value_parser = designators::work_item_id)]
    parent: Option<u32>,
    /// Clear the parent (sends null).
    #[arg(long, conflicts_with = "parent")]
    clear_parent: bool,
    /// New planned start date, YYYY-MM-DD (UTC). Not checked against the planned end: a start
    /// after the end is accepted (FR-WI-014).
    #[arg(long, value_name = "DATE")]
    planstart: Option<String>,
    /// Clear the planned start date (sends null).
    #[arg(long, conflicts_with = "planstart")]
    clear_planstart: bool,
    /// New planned end date, YYYY-MM-DD (UTC). Not checked against the planned start: an end
    /// before the start is accepted (FR-WI-014).
    #[arg(long, value_name = "DATE")]
    planend: Option<String>,
    /// Clear the planned end date (sends null).
    #[arg(long, conflicts_with = "planend")]
    clear_planend: bool,
    /// New start date-time, UTC, with the trailing Z: YYYY-MM-DDTHH:MM:SSZ, or with 1 to 3
    /// fractional second digits (YYYY-MM-DDTHH:MM:SS.sssZ; .25 is 250 ms). A value without the Z is
    /// refused before sending (`USAGE`); more than 3 digits are refused by the server
    /// (`VALIDATION_FAILED`, `MALFORMED`, FR-WI-026).
    #[arg(long, value_name = "DATETIME_MS", value_parser = designators::datetime_ms)]
    starteddt: Option<String>,
    /// Clear the start date-time (sends null).
    #[arg(long, conflicts_with = "starteddt")]
    clear_starteddt: bool,
    /// New Sprint id.
    #[arg(long, value_name = "ID", value_parser = designators::sprint_id)]
    sprint: Option<u16>,
    /// Remove it from its Sprint (sends null).
    #[arg(long, conflicts_with = "sprint")]
    clear_sprint: bool,
    /// New Release id.
    #[arg(long, value_name = "ID", value_parser = designators::release_id)]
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
    #[arg(value_parser = designators::work_item_id)]
    id: u32,
    /// The tag: its id (digits only) or its written form, `name` for a simple tag or
    /// `name::value` for a scoped tag, matched exactly (e.g. `bug`, `prioridade::1-critica`).
    #[arg(long, value_name = "TAG", value_parser = designators::tag)]
    tag: TagArg,
}

/// `wi block` and `wi unblock`.
#[derive(Debug, Args)]
pub struct BlockArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Id of the blocking Work Item, which must be an Issue.
    #[arg(value_parser = designators::work_item_id)]
    issue_id: u32,
    /// Id of the blocked Work Item.
    #[arg(long, value_name = "ID", value_parser = designators::work_item_id)]
    blocked: u32,
}

/// The codes of a change that moves cards on the boards (FR-KBN-021).
const POSITION: &str = "KBN_POSITION_EXHAUSTED";

/// The output and codes of each verb (`planner schema`).
pub const META: &[Meta] = &[
    Meta {
        verb: "list",
        output: "Page<WorkItem>",
        sends: Sends::Get,
        // A --after cursor beyond 16777215, the range of a Work Item id, is refused (field
        // after, W3; database-schema.md D2); --kind and --state are value enums checked before
        // sending, so their MALFORMED cannot happen, nor can the MALFORMED of an empty
        // --assignee, refused locally (C23).
        codes: &["ACC_USER_AMBIGUOUS", "VALIDATION_FAILED"],
        field_codes: &["OUT_OF_RANGE"],
    },
    Meta {
        verb: "show",
        output: "WorkItemDetail",
        sends: Sends::Get,
        codes: &[],
        field_codes: &[],
    },
    Meta {
        verb: "create",
        output: "WorkItem",
        sends: Sends::WriteBody,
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
            "WI_ASSIGNEE_INELIGIBLE",
            "ACC_USER_AMBIGUOUS",
            "VALIDATION_FAILED",
        ],
        field_codes: &["REQUIRED", "TOO_LONG", "MALFORMED"],
    },
    Meta {
        verb: "update",
        output: "WorkItemDetail",
        sends: Sends::WriteBody,
        codes: &[
            "WI_PARENT_NOT_ALLOWED",
            "CLS_NEW_PARENT_CLOSED",
            "SPR_KIND_NOT_ALLOWED",
            "SPR_ASSIGNMENT_FROZEN",
            "REL_KIND_NOT_ALLOWED",
            "REL_ASSIGNMENT_FROZEN",
            "REFERENCE_NOT_FOUND",
            POSITION,
            "VALIDATION_FAILED",
        ],
        field_codes: &["REQUIRED", "TOO_LONG", "MALFORMED"],
    },
    Meta {
        verb: "assign",
        output: "WorkItemDetail",
        sends: Sends::WriteBody,
        codes: &["WI_ASSIGNEE_INELIGIBLE", "ACC_USER_AMBIGUOUS"],
        field_codes: &[],
    },
    Meta {
        verb: "unassign",
        output: "WorkItemDetail",
        sends: Sends::WriteBody,
        codes: &[],
        field_codes: &[],
    },
    Meta {
        verb: "delete",
        output: "{}",
        sends: Sends::Write,
        codes: &["WI_DELETE_FROZEN"],
        field_codes: &[],
    },
    Meta {
        verb: "close",
        output: "WorkItemDetail",
        sends: Sends::Write,
        codes: &[
            "CLS_OPEN_CHILDREN",
            "CLS_BLOCKED_BY_OPEN_ISSUE",
            "CLS_ALREADY_CLOSED",
            POSITION,
        ],
        field_codes: &[],
    },
    Meta {
        verb: "reopen",
        output: "WorkItemDetail",
        sends: Sends::Write,
        codes: &[
            "CLS_NOT_CLOSED",
            "CLS_PARENT_CLOSED",
            "CLS_BLOCKS_CLOSED_ITEM",
            "CLS_REOPEN_FROZEN",
            POSITION,
        ],
        field_codes: &[],
    },
    Meta {
        verb: "tag",
        output: "WorkItemDetail",
        sends: Sends::Write,
        codes: &["TAG_ALREADY_APPLIED", POSITION],
        field_codes: &[],
    },
    Meta {
        verb: "untag",
        output: "WorkItemDetail",
        sends: Sends::Write,
        codes: &[POSITION],
        field_codes: &[],
    },
    Meta {
        verb: "block",
        output: "{}",
        sends: Sends::Write,
        codes: &[
            "WI_BLOCKER_NOT_ISSUE",
            "WI_SELF_BLOCK",
            "WI_LINK_EXISTS",
            "WI_BLOCKING_CYCLE",
            "CLS_LINK_TO_CLOSED_ITEM",
        ],
        field_codes: &[],
    },
    Meta {
        verb: "unblock",
        output: "{}",
        sends: Sends::Write,
        codes: &[],
        field_codes: &[],
    },
];

/// Runs a `wi` command; a tag given by its written form is resolved first (C17). A 404 of
/// FR-CLI-019 for an assignee argument given as an e-mail address gets a `detail` naming
/// `planner member list` (cli.md, Assignee arguments).
pub fn run(command: WiCommand, ctx: &Context) -> Result<Exit, CliError> {
    let assignee = match &command {
        WiCommand::List(a) => Some((&a.project, a.assignee.assignee.as_ref())),
        WiCommand::Create(a) => Some((&a.project, a.assignee.as_ref())),
        WiCommand::Assign(a) => Some((&a.project, Some(&a.user))),
        _ => None,
    };
    if let Some((project, Some(UserArg::Email(value)))) = assignee {
        ctx.rewrite_failure_detail(args::assignee_not_found_rewrite(&project.project, value));
    }
    let tags = match &command {
        WiCommand::Tag(a) | WiCommand::Untag(a) => {
            match ctx.resolve_tags(&a.project.project, std::slice::from_ref(&a.tag))? {
                Ok(ids) => ids,
                Err(exit) => return Ok(exit),
            }
        }
        _ => Vec::new(),
    };
    ctx.call(&request(command, &tags)?)
}

/// The request of a `wi` command; `tags` holds the resolved id of the `--tag` of `wi tag` and
/// `wi untag`.
pub(super) fn request(command: WiCommand, tags: &[u16]) -> Result<ApiRequest, CliError> {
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
                a.assignee.apply(
                    request
                        .query_opt("title", a.title)
                        .query_opt("state", a.state.map(State::as_str)),
                ),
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
                assignee: a.assignee.map(member_user),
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
                assignee: None,
            };
            ApiRequest::patch(&item(&a.project, a.id)).json(args::body(&body)?)
        }
        WiCommand::Assign(a) => {
            let body = WorkItemPatchRequest {
                assignee: Some(Some(member_user(a.user))),
                ..WorkItemPatchRequest::default()
            };
            ApiRequest::patch(&item(&a.project, a.id)).json(args::body(&body)?)
        }
        WiCommand::Unassign(a) => {
            let body = WorkItemPatchRequest {
                assignee: Some(None),
                ..WorkItemPatchRequest::default()
            };
            ApiRequest::patch(&item(&a.project, a.id)).json(args::body(&body)?)
        }
        WiCommand::Delete(a) => ApiRequest::delete(&item(&a.project, a.id)),
        WiCommand::Close(a) => ApiRequest::post(&action(&a.project, a.id, "close")),
        WiCommand::Reopen(a) => ApiRequest::post(&action(&a.project, a.id, "reopen")),
        WiCommand::Tag(a) => ApiRequest::put(&link(&a.project, a.id, "tags", tag_id(tags)?)),
        WiCommand::Untag(a) => ApiRequest::delete(&link(&a.project, a.id, "tags", tag_id(tags)?)),
        WiCommand::Block(a) => ApiRequest::put(&link(&a.project, a.issue_id, "blocks", a.blocked)),
        WiCommand::Unblock(a) => {
            ApiRequest::delete(&link(&a.project, a.issue_id, "blocks", a.blocked))
        }
    })
}

/// An assignee argument as the body member: a JSON number for a user id, a JSON string for an
/// `email` (cli.md, Assignee arguments).
fn member_user(user: UserArg) -> MemberUser {
    match user {
        UserArg::Id(id) => MemberUser::Id(id),
        UserArg::Email(email) => MemberUser::Email(email),
    }
}

/// The one resolved tag id of `wi tag` or `wi untag`.
fn tag_id(tags: &[u16]) -> Result<u32, CliError> {
    tags.first()
        .map(|id| u32::from(*id))
        .ok_or_else(|| CliError::new(ErrorCode::IoError, "the tag argument was not resolved"))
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
            Ok(Command::Wi(verb)) => request(verb, &[12]).expect("request"),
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

    /// FR-CLI-014 (C17): `--tag` takes an id or a written form; the request carries the
    /// resolved id.
    #[test]
    fn fr_cli_014_wi_tag_sends_the_resolved_tag_id() {
        let Ok(Command::Wi(WiCommand::Tag(args))) = parse(&[
            "wi",
            "tag",
            "--project",
            "p1",
            "5",
            "--tag",
            "prioridade::1-critica",
        ]) else {
            panic!("not wi tag");
        };
        assert_eq!(args.tag, TagArg::Written("prioridade::1-critica".into()));
        let request = request(WiCommand::Tag(args), &[12]).expect("request");
        assert_eq!(request.method(), Method::PUT);
        assert_eq!(target(&request), "/api/v1/projects/p1/workitems/5/tags/12");
    }

    /// The `DATETIME_MS` format of `planner schema`: a value without the trailing Z is refused
    /// before any request, as `--help` says.
    #[test]
    fn starteddt_without_z_is_refused_locally() {
        let err = parse(&[
            "wi",
            "create",
            "--project",
            "p1",
            "--kind",
            "task",
            "--title",
            "t",
            "--desc",
            "d",
            "--starteddt",
            "2026-12-07T10:11:12",
        ])
        .expect_err("no Z");
        assert_eq!(err.kind(), ErrorKind::ValueValidation);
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
