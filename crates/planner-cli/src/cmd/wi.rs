//! `wi`: Work Item commands (FR-WI-*, FR-CLS-*, FR-TAG-005, FR-TAG-006, FR-VIEW-002,
//! FR-VIEW-035…046, FR-CLI-001). The assignee arguments take a user id or an `email`, which
//! the server resolves (cli.md, Assignee arguments, C23; FR-CLI-018…020); `wi list` takes the
//! filter options (C24); `wi create --tag` applies tags in the same operation (C25, FR-WI-039);
//! `wi bulk-edit` is the bulk edit (C27, FR-VIEW-104, FR-CLI-025).

use std::collections::BTreeMap;
use std::path::PathBuf;

use clap::{Args, Subcommand};
use planner_api_types::dto::{BulkEditRequest, WorkItemCreateRequest, WorkItemPatchRequest};

use crate::client::ApiRequest;
use crate::cmd::Context;
use crate::cmd::args::{self, PageArgs, ProjectArg, WorkItemFilterArgs};
use crate::cmd::designators::{Id16, Id32, TagArg, UserArg};
use crate::exit::Exit;
use crate::limits::{Choice, KIND, STATE};
use crate::output::CliError;
use crate::schema::{Meta, Sends};

/// `planner wi <verb>`.
#[derive(Debug, Subcommand)]
pub enum WiCommand {
    /// List Work Items by id (a page), optionally filtered.
    ///
    /// The filter options (assignee, tag, sprint, release, kind, parent, each with its --not-
    /// and, where it exists, --or- form; --state; --search) combine with AND (FR-VIEW-043): see
    /// the `filter` convention of planner schema. Each Work Item carries `assignee`: {id,
    /// display} or null.
    List(Box<ListArgs>),
    /// Show a Work Item with its tags and blocking links.
    Show(IdArgs),
    /// Create a Work Item, optionally assigned to a user (--assignee) and tagged (--tag).
    ///
    /// The tags are applied in the same operation: a tag that does not exist refuses the whole
    /// creation and nothing is created (FR-WI-039). A Work Item has at most one tag of each name,
    /// simple or scoped: two different tags with the same name, such as prioridade and
    /// `prioridade::2-alta`, are refused with `TAG_NAME_CONFLICT` (exit 6), whose
    /// `conflicting_tags` lists them, and nothing is created (FR-TAG-017).
    Create(CreateArgs),
    /// Change a Work Item's fields; omitted fields are unchanged.
    ///
    /// The assignee is not changed here: use `wi assign` and `wi unassign`.
    Update(UpdateArgs),
    /// Make the same changes to several Work Items, one by one; exit 9 when any is refused.
    #[command(long_about = concat!(
        "Make the same changes to several Work Items: the state, the assignee, tags to add and to \
         remove, the Sprint, the Release and the parent. An option not given changes nothing.\n\n",
        bulk_rules!(),
        "\n\nFor each Work Item every change is made or none, the state first; every rule of the \
         command on one Work Item applies, except that closing a closed Work Item, reopening an \
         open one and adding a tag that it has are accepted. The order of the --wi does not matter: \
         a Work Item and its children, or a blocked one and its Issues, close together.\n\n\
         A Work Item has at most one tag of each name, simple or scoped: --add-tag \
         prioridade::2-alta removes prioridade or prioridade::1-critica from it, and replaced_tags \
         names, for each Work Item changed, the tags so removed (FR-TAG-016, FR-CLI-024). Two tags \
         to add with the same name are refused (`TAG_NAME_CONFLICT`, FR-TAG-017). A tag to add and \
         to remove ends removed.\n\n\
         Refused as a whole: no Work Item, more than {bulk-items-max} (`LIMIT_EXCEEDED`) or one \
         given twice (`REPEATED`); no change (field changes, `REQUIRED`); a user who cannot be \
         assigned; a tag, Sprint, Release or parent that does not exist (`NOT_FOUND` with \
         missing_tags, `REFERENCE_NOT_FOUND` with missing_reference); two tags to add with the same \
         name; no permission to write. A closed Sprint or a released Release refuses each Work Item \
         on its own."
    ))]
    BulkEdit(Box<BulkEditArgs>),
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
    ///
    /// A Work Item has at most one tag of each name, simple or scoped: applying
    /// `prioridade::2-alta` removes prioridade or `prioridade::1-critica` from it, in the same
    /// operation (FR-TAG-016). Prints the Work Item with its tags after the operation, and in
    /// `replaced_tags` the tags removed, [] when there was none (FR-CLI-024). A tag that it
    /// already has is refused with `TAG_ALREADY_APPLIED` (exit 6) and changes nothing.
    Tag(TagArgs),
    /// Remove a tag from a Work Item: `--tag` is the tag id or its name / `name::value`.
    Untag(TagArgs),
    /// Make an Issue block a Work Item.
    Block(BlockArgs),
    /// Remove the blocking link between an Issue and a Work Item.
    Unblock(BlockArgs),
}

/// `wi list`.
#[derive(Debug, Args)]
pub struct ListArgs {
    #[command(flatten)]
    project: ProjectArg,
    #[command(flatten)]
    filter: WorkItemFilterArgs,
    /// Only open (closeddt null) or only closed (closeddt set) Work Items; repeating it is
    /// refused (`SINGLE_VALUE`).
    #[arg(long, value_name = "STATE", value_parser = STATE)]
    state: Vec<Choice>,
    /// Only Work Items whose title contains this text, ignoring letter case but not accents;
    /// `#<id>` selects only that Work Item; the server trims it, and an empty text applies no
    /// filter (FR-VIEW-041). Repeating it is refused (`SINGLE_VALUE`).
    #[arg(long, value_name = "TEXT", alias = "title")]
    search: Vec<String>,
    #[command(flatten)]
    page: PageArgs,
}

/// `wi assign`.
#[derive(Debug, Args)]
pub struct AssignArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Work Item id.
    id: Id32,
    #[arg(
        long,
        value_name = "USER",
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
    id: Id32,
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
    #[arg(long, value_name = "KIND", value_parser = KIND)]
    kind: Choice,
    /// Title, 1 to {title-max} characters.
    #[arg(long, value_name = "TEXT")]
    title: String,
    #[command(flatten)]
    desc: DescRequired,
    /// Parent Work Item id. Allowed parent kinds by child kind: feature under epic; userstory
    /// under feature; task under userstory, defect, refactoring or spike. epic, issue, defect,
    /// refactoring and spike never take a parent (BR-WI-014, BR-WI-016); a refused pair is
    /// `WI_PARENT_NOT_ALLOWED`, whose `allowed_parent_kinds` lists the allowed kinds.
    #[arg(long, value_name = "ID")]
    parent: Option<Id32>,
    /// Planned start date, YYYY-MM-DD (UTC). Not checked against --planend: a start after the
    /// end is accepted (FR-WI-014).
    #[arg(long, value_name = "DATE")]
    planstart: Option<String>,
    /// Planned end date, YYYY-MM-DD (UTC). Not checked against --planstart: an end before the
    /// start is accepted (FR-WI-014).
    #[arg(long, value_name = "DATE")]
    planend: Option<String>,
    /// Start date-time, UTC: YYYY-MM-DDTHH:MM:SSZ, or with 1 to 3 fractional second
    /// digits (YYYY-MM-DDTHH:MM:SS.sssZ; .25 is 250 ms). The seconds and the Z may be left out;
    /// another offset and more than 3 digits are refused (`MALFORMED`, FR-WI-026).
    #[arg(long, value_name = "DATETIME_MS")]
    starteddt: Option<String>,
    /// Sprint id to assign it to.
    #[arg(long, value_name = "ID")]
    sprint: Option<Id16>,
    /// Release id to assign it to.
    #[arg(long, value_name = "ID")]
    release: Option<Id16>,
    /// The assignee, who must hold the owner or member role in the project (else
    /// `WI_ASSIGNEE_INELIGIBLE`, exit 6): user id (digits only; planner member list --project
    /// <NAME> lists the members with their user ids) or the user's e-mail address, compared
    /// ignoring letter case among active users. Omitted: no assignee.
    #[arg(long, value_name = "USER")]
    assignee: Option<UserArg>,
    /// A tag to apply in the same operation: its id or its name / `name::value`; repeat for
    /// several, each applied once (FR-WI-039) and no two with the same name (FR-TAG-017).
    #[arg(long = "tag", value_name = "TAG")]
    tags: Vec<TagArg>,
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
    id: Id32,
    /// New title, 1 to {title-max} characters.
    #[arg(long, value_name = "TEXT")]
    title: Option<String>,
    #[command(flatten)]
    desc: DescOptional,
    /// New parent Work Item id; the allowed parent kinds are those of `wi create --parent`
    /// (epic, issue, defect, refactoring and spike never take a parent). A closed parent for
    /// an open Work Item is `CLS_NEW_PARENT_CLOSED`, whose `parent` gives its id (FR-CLS-005).
    #[arg(long, value_name = "ID")]
    parent: Option<Id32>,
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
    /// New start date-time, UTC: YYYY-MM-DDTHH:MM:SSZ, or with 1 to 3 fractional second
    /// digits (YYYY-MM-DDTHH:MM:SS.sssZ; .25 is 250 ms). The seconds and the Z may be left out;
    /// another offset and more than 3 digits are refused (`MALFORMED`, FR-WI-026).
    #[arg(long, value_name = "DATETIME_MS")]
    starteddt: Option<String>,
    /// Clear the start date-time (sends null).
    #[arg(long, conflicts_with = "starteddt")]
    clear_starteddt: bool,
    /// New Sprint id.
    #[arg(long, value_name = "ID")]
    sprint: Option<Id16>,
    /// Remove it from its Sprint (sends null).
    #[arg(long, conflicts_with = "sprint")]
    clear_sprint: bool,
    /// New Release id.
    #[arg(long, value_name = "ID")]
    release: Option<Id16>,
    /// Remove it from its Release (sends null).
    #[arg(long, conflicts_with = "release")]
    clear_release: bool,
}

/// `wi bulk-edit`: `--<field>` sets a field, `--clear-<field>` sends `null`, an omitted field is
/// unchanged, as in `wi update`.
#[derive(Debug, Args)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "one independent `--clear-<field>` flag per clearable field"
)]
pub struct BulkEditArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Work Item id; repeat --wi for each Work Item (at least one, at most {bulk-items-max}):
    /// --wi 39 --wi 31. Sent in the order given as the API field `wiids`, the name a refusal gives it
    /// (errors[].field); an id given twice refuses the whole operation (`REPEATED`, its duplicates
    /// listing them).
    #[arg(long = "wi", value_name = "ID", required = true)]
    wis: Vec<Id32>,
    /// Close the Work Items (closed) or reopen them (open), subject to the closing rules.
    #[arg(long, value_name = "STATE", value_parser = STATE)]
    state: Option<Choice>,
    #[arg(
        long,
        value_name = "USER",
        help = args::ASSIGNEE_HELP
    )]
    assignee: Option<UserArg>,
    /// Remove the assignee (sends null).
    #[arg(long, conflicts_with = "assignee")]
    clear_assignee: bool,
    /// A tag to add: its id or its name / `name::value`; repeat for several, no two with the same
    /// name (FR-TAG-017). Sent as the API field `add_tags`.
    #[arg(long = "add-tag", value_name = "TAG")]
    add_tags: Vec<TagArg>,
    /// A tag to remove: its id or its name / `name::value`; repeat for several. Sent as the API
    /// field `remove_tags`.
    #[arg(long = "remove-tag", value_name = "TAG")]
    remove_tags: Vec<TagArg>,
    /// New Sprint id.
    #[arg(long, value_name = "ID")]
    sprint: Option<Id16>,
    /// Remove them from their Sprint (sends null).
    #[arg(long, conflicts_with = "sprint")]
    clear_sprint: bool,
    /// New Release id.
    #[arg(long, value_name = "ID")]
    release: Option<Id16>,
    /// Remove them from their Release (sends null).
    #[arg(long, conflicts_with = "release")]
    clear_release: bool,
    /// New parent Work Item id; the allowed parent kinds are those of `wi create --parent`.
    #[arg(long, value_name = "ID")]
    parent: Option<Id32>,
    /// Clear the parent (sends null).
    #[arg(long, conflicts_with = "parent")]
    clear_parent: bool,
}

/// `wi tag` and `wi untag`.
#[derive(Debug, Args)]
pub struct TagArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Work Item id.
    id: Id32,
    /// The tag: its id (digits only) or its written form, `name` for a simple tag or
    /// `name::value` for a scoped tag, matched exactly (e.g. `bug`, `prioridade::1-critica`).
    #[arg(long, value_name = "TAG")]
    tag: TagArg,
}

/// `wi block` and `wi unblock`.
#[derive(Debug, Args)]
pub struct BlockArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Id of the blocking Work Item, which must be an Issue.
    issue_id: Id32,
    /// Id of the blocked Work Item.
    #[arg(long, value_name = "ID")]
    blocked: Id32,
}

/// The codes of a change that moves cards on the boards (FR-KBN-021).
const POSITION: &str = "KBN_POSITION_EXHAUSTED";

/// The output and codes of each verb (`planner schema`).
pub const META: &[Meta] = &[
    Meta {
        verb: "list",
        output: "Page<WorkItem>",
        sends: Sends::Get,
        // The filter's field codes are reachable through special values, repeated single-valued
        // options and the limits (C24).
        codes: &["ACC_USER_AMBIGUOUS", "VALIDATION_FAILED"],
        field_codes: &[
            "OPERATOR_NOT_ALLOWED",
            "MALFORMED",
            "SINGLE_VALUE",
            "LIMIT_EXCEEDED",
        ],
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
            "TAG_NAME_CONFLICT",
            "VALIDATION_FAILED",
        ],
        field_codes: &["REQUIRED", "TOO_LONG", "MALFORMED", "OUT_OF_RANGE"],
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
        field_codes: &["REQUIRED", "TOO_LONG", "MALFORMED", "OUT_OF_RANGE"],
    },
    Meta {
        verb: "bulk-edit",
        output: "BulkResult",
        sends: Sends::WriteBody,
        // Those of the whole operation; those of a Work Item refused are in
        // `schema::REFUSED_CODES`.
        codes: &[
            "WORK_ITEMS_REFUSED",
            "REFERENCE_NOT_FOUND",
            "WI_ASSIGNEE_INELIGIBLE",
            "ACC_USER_AMBIGUOUS",
            "TAG_NAME_CONFLICT",
            "VALIDATION_FAILED",
        ],
        field_codes: &["REQUIRED", "MALFORMED", "REPEATED", "LIMIT_EXCEEDED"],
    },
    Meta {
        verb: "assign",
        output: "WorkItemDetail",
        sends: Sends::WriteBody,
        codes: &[
            "WI_ASSIGNEE_INELIGIBLE",
            "ACC_USER_AMBIGUOUS",
            "VALIDATION_FAILED",
        ],
        field_codes: &["MALFORMED"],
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
        output: "TagApplication",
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

/// Runs a `wi` command. A tag id of a filter option is resolved to its written form first (C24). A
/// 404 of FR-CLI-019 for an assignee argument given as an e-mail address gets a `detail` naming
/// `planner member list`, and one of a tag that does not exist, a `detail` naming `planner tag
/// list` (cli.md, Assignee arguments, Tag arguments).
pub fn run(command: WiCommand, ctx: &Context) -> Result<Exit, CliError> {
    let emails: Option<(&ProjectArg, Vec<&str>)> = match &command {
        WiCommand::List(a) => Some((&a.project, a.filter.emails())),
        WiCommand::Create(a) => Some((
            &a.project,
            a.assignee.iter().filter_map(UserArg::email).collect(),
        )),
        WiCommand::Assign(a) => Some((&a.project, a.user.email().into_iter().collect())),
        WiCommand::BulkEdit(a) => Some((
            &a.project,
            a.assignee.iter().filter_map(UserArg::email).collect(),
        )),
        _ => None,
    };
    if let Some((project, emails)) = emails
        && !emails.is_empty()
    {
        ctx.rewrite_failure_detail(args::assignee_not_found_rewrite(
            &project.project,
            &emails.join(", "),
        ));
    }
    match &command {
        WiCommand::Tag(TagArgs { project, .. }) | WiCommand::Untag(TagArgs { project, .. }) => {
            ctx.rewrite_failure_detail(args::tag_not_found_rewrite(&project.project, "FR-TAG-021"));
        }
        WiCommand::BulkEdit(a) => {
            ctx.rewrite_failure_detail(args::tag_not_found_rewrite(
                &a.project.project,
                "FR-TAG-021",
            ));
        }
        WiCommand::Create(CreateArgs { project, .. }) => {
            ctx.rewrite_failure_detail(args::tag_not_found_rewrite(&project.project, "FR-WI-039"));
        }
        _ => {}
    }
    let written = match &command {
        WiCommand::List(a) => ctx.tag_written_forms(&a.project.project, &a.filter.tag_ids())?,
        _ => Ok(BTreeMap::new()),
    };
    let bulk = matches!(command, WiCommand::BulkEdit(_));
    match written {
        Ok(written) if bulk => ctx.call_bulk(&request(command, &written)?),
        Ok(written) => ctx.call(&request(command, &written)?),
        Err(exit) => Ok(exit),
    }
}

/// The request of a `wi` command, `written` holding the written forms of the tag ids of the filter
/// options.
pub(super) fn request(
    command: WiCommand,
    written: &BTreeMap<String, String>,
) -> Result<ApiRequest, CliError> {
    Ok(match command {
        WiCommand::List(a) => {
            let request = a.filter.apply(
                ApiRequest::get(&["projects", &a.project.project, "workitems"]),
                written,
            );
            let request = a
                .state
                .iter()
                .fold(request, |request, state| request.query("state", &state.0));
            let request = a
                .search
                .iter()
                .fold(request, |request, text| request.query("search", text));
            a.page.apply(request)
        }
        WiCommand::Show(a) => ApiRequest::get(&item(&a.project, &a.id)),
        WiCommand::Create(a) => {
            let body = WorkItemCreateRequest {
                kind: Some(a.kind.0),
                title: Some(a.title),
                desc: args::text(a.desc.desc, a.desc.desc_file.as_deref())?,
                parent: a.parent.map(Id32::number),
                planstart: a.planstart,
                planend: a.planend,
                starteddt: a.starteddt,
                sprint: a.sprint.map(Id16::number),
                release: a.release.map(Id16::number),
                assignee: a.assignee.map(UserArg::member),
                tags: a.tags.into_iter().map(TagArg::number).collect(),
            };
            ApiRequest::post(&["projects", &a.project.project, "workitems"])
                .json(args::body(&body)?)
        }
        WiCommand::Update(a) => {
            let body = WorkItemPatchRequest {
                kind: None,
                title: a.title.map(Some),
                desc: args::text(a.desc.desc, a.desc.desc_file.as_deref())?.map(Some),
                parent: args::patch(a.parent.map(Id32::number), a.clear_parent),
                planstart: args::patch(a.planstart, a.clear_planstart),
                planend: args::patch(a.planend, a.clear_planend),
                starteddt: args::patch(a.starteddt, a.clear_starteddt),
                starteddt_stored: None,
                sprint: args::patch(a.sprint.map(Id16::number), a.clear_sprint),
                release: args::patch(a.release.map(Id16::number), a.clear_release),
                assignee: None,
            };
            ApiRequest::patch(&item(&a.project, &a.id)).json(args::body(&body)?)
        }
        WiCommand::BulkEdit(a) => {
            let body = BulkEditRequest {
                wiids: a.wis.into_iter().map(Id32::number).collect(),
                state: a.state.map(|state| Some(state.0)),
                assignee: args::patch(a.assignee.map(UserArg::member), a.clear_assignee),
                add_tags: a.add_tags.into_iter().map(TagArg::number).collect(),
                remove_tags: a.remove_tags.into_iter().map(TagArg::number).collect(),
                sprint: args::patch(a.sprint.map(Id16::number), a.clear_sprint),
                release: args::patch(a.release.map(Id16::number), a.clear_release),
                parent: args::patch(a.parent.map(Id32::number), a.clear_parent),
            };
            ApiRequest::post(&["projects", &a.project.project, "workitems", "bulk"])
                .json(args::body(&body)?)
        }
        WiCommand::Assign(a) => {
            let body = WorkItemPatchRequest {
                assignee: Some(Some(a.user.member())),
                ..WorkItemPatchRequest::default()
            };
            ApiRequest::patch(&item(&a.project, &a.id)).json(args::body(&body)?)
        }
        WiCommand::Unassign(a) => {
            let body = WorkItemPatchRequest {
                assignee: Some(None),
                ..WorkItemPatchRequest::default()
            };
            ApiRequest::patch(&item(&a.project, &a.id)).json(args::body(&body)?)
        }
        WiCommand::Delete(a) => ApiRequest::delete(&item(&a.project, &a.id)),
        WiCommand::Close(a) => ApiRequest::post(&action(&a.project, &a.id, "close")),
        WiCommand::Reopen(a) => ApiRequest::post(&action(&a.project, &a.id, "reopen")),
        WiCommand::Tag(a) => ApiRequest::put(&link(&a.project, &a.id, "tags", &a.tag.0)),
        WiCommand::Untag(a) => ApiRequest::delete(&link(&a.project, &a.id, "tags", &a.tag.0)),
        WiCommand::Block(a) => {
            ApiRequest::put(&link(&a.project, &a.issue_id, "blocks", &a.blocked.0))
        }
        WiCommand::Unblock(a) => {
            ApiRequest::delete(&link(&a.project, &a.issue_id, "blocks", &a.blocked.0))
        }
    })
}

/// `projects/{p}/workitems/{id}`.
fn item(project: &ProjectArg, Id32(id): &Id32) -> Vec<String> {
    vec![
        "projects".to_owned(),
        project.project.clone(),
        "workitems".to_owned(),
        id.clone(),
    ]
}

/// `projects/{p}/workitems/{id}/{verb}`.
fn action(project: &ProjectArg, id: &Id32, verb: &str) -> Vec<String> {
    let mut path = item(project, id);
    path.push(verb.to_owned());
    path
}

/// `projects/{p}/workitems/{id}/{relation}/{other}`.
fn link(project: &ProjectArg, id: &Id32, relation: &str, other: &str) -> Vec<String> {
    let mut path = action(project, id, relation);
    path.push(other.to_owned());
    path
}

#[cfg(test)]
mod tests {
    use reqwest::Method;
    use serde_json::json;

    use super::*;
    use crate::cmd::Command;
    use crate::cmd::testing::{parse, target};

    fn wi_request(args: &[&str]) -> ApiRequest {
        match parse(args) {
            Ok(Command::Wi(verb)) => request(verb, &BTreeMap::new()).expect("request"),
            other => panic!("not a wi command: {other:?}"),
        }
    }

    /// FR-VIEW-035…041, web-api.md W21 (superseding W10): `kind` once per value in the order
    /// given, `state`, then `--title` as `search`, before the page parameters.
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
            // `--title` sends `search` (cli.md Filter options; FR-VIEW-041), after `--state`.
            "/api/v1/projects/p1/workitems?sprint=3&kind=userstory&kind=defect&kind=userstory\
             &state=open&search=+Password+reset%26x+"
        );
        let request = wi_request(&["wi", "list", "--project", "p1", "--state", "closed"]);
        assert_eq!(
            target(&request),
            "/api/v1/projects/p1/workitems?state=closed"
        );
        let request = wi_request(&["wi", "list", "--project", "p1"]);
        assert_eq!(target(&request), "/api/v1/projects/p1/workitems");
        // FR-CLI-022: the page parameters given, after the filter; an offset of any size.
        let request = wi_request(&[
            "wi",
            "list",
            "--project",
            "p1",
            "--state",
            "closed",
            "--order",
            "desc",
            "--offset",
            "100000000000000000000",
            "--limit",
            "200",
        ]);
        assert_eq!(
            target(&request),
            "/api/v1/projects/p1/workitems?state=closed&limit=200\
             &offset=100000000000000000000&order=desc"
        );
    }

    /// FR-PLT-034, cli.md Local validation: the CLI refuses no value. What the server refuses is
    /// sent as given: a number as a JSON number, any other text as a string (FR-PLT-036).
    #[test]
    fn fr_plt_034_values_are_sent_as_given() {
        let request = wi_request(&[
            "wi",
            "list",
            "--project",
            "p1",
            "--kind",
            "Task",
            "--state",
            "OPEN",
            "--assignee",
            "",
            "--no-assignee",
            "--sprint",
            "-1",
            "--limit",
            "0",
            "--offset",
            "-1",
            "--order",
            "up",
        ]);
        assert_eq!(
            target(&request),
            "/api/v1/projects/p1/workitems?assignee=&assignee=None&sprint=-1&kind=Task&state=OPEN\
             &limit=0&offset=-1&order=up"
        );
        let request = wi_request(&[
            "wi",
            "create",
            "--project",
            "p1",
            "--kind",
            "bug",
            "--title",
            "",
            "--desc",
            "d",
            "--parent",
            "abc",
            "--sprint",
            "-1",
            "--release",
            "70000",
            "--assignee",
            "4294967296",
            "--starteddt",
            "2026-12-07T10:11",
            "--tag",
            "3",
            "--tag",
            "prioridade::1-critica",
            "--tag",
            "1e2",
        ]);
        assert_eq!(
            request.body(),
            Some(&json!({
                "kind": "bug", "title": "", "desc": "d", "parent": "abc", "sprint": "-1",
                "release": 70_000, "assignee": 4_294_967_296_u64,
                "starteddt": "2026-12-07T10:11",
                "tags": [3, "prioridade::1-critica", "1e2"],
            }))
        );
        let request = wi_request(&["wi", "show", "--project", "p1", "abc"]);
        assert_eq!(target(&request), "/api/v1/projects/p1/workitems/abc");
    }

    /// FR-CLI-014 (C17): `--tag` is passed on as given; the server resolves it (FR-TAG-021).
    #[test]
    fn fr_cli_014_wi_tag_sends_the_tag_as_given() {
        for (given, segment) in [("12", "12"), ("prioridade::1", "prioridade%3A%3A1")] {
            let request = wi_request(&["wi", "tag", "--project", "p1", "5", "--tag", given]);
            assert_eq!(request.method(), Method::PUT);
            assert_eq!(
                target(&request),
                format!("/api/v1/projects/p1/workitems/5/tags/{segment}")
            );
        }
    }

    /// FR-VIEW-104 (C27): each option is its member of the request, as given; an option not given is
    /// absent, and `--clear-<field>` sends `null`.
    #[test]
    fn fr_view_104_bulk_edit_sends_the_changes_given() {
        let request = wi_request(&[
            "wi",
            "bulk-edit",
            "--project",
            "p1",
            "--wi",
            "12",
            "--wi",
            "abc",
            "--wi",
            "12",
            "--state",
            "closed",
            "--assignee",
            "ana@example.com",
            "--add-tag",
            "3",
            "--add-tag",
            "prioridade::2-alta",
            "--remove-tag",
            "bug",
            "--sprint",
            "4",
            "--clear-release",
            "--parent",
            "9",
        ]);
        assert_eq!(request.method(), Method::POST);
        assert_eq!(target(&request), "/api/v1/projects/p1/workitems/bulk");
        assert_eq!(
            request.body(),
            Some(&json!({
                "wiids": [12, "abc", 12], "state": "closed", "assignee": "ana@example.com",
                "add_tags": [3, "prioridade::2-alta"], "remove_tags": ["bug"], "sprint": 4,
                "release": null, "parent": 9,
            }))
        );
        let request = wi_request(&[
            "wi",
            "bulk-edit",
            "--project",
            "p1",
            "--wi",
            "12",
            "--clear-assignee",
            "--clear-sprint",
            "--clear-parent",
        ]);
        assert_eq!(
            request.body(),
            Some(&json!({"wiids": [12], "assignee": null, "sprint": null, "parent": null}))
        );
        // No change at all is the server's to refuse (FR-VIEW-102).
        let request = wi_request(&["wi", "bulk-edit", "--project", "p1", "--wi", "12"]);
        assert_eq!(request.body(), Some(&json!({"wiids": [12]})));
    }

    /// FR-VIEW-040: a tag id of a filter option is sent as its written form.
    #[test]
    fn fr_view_040_a_tag_id_of_the_filter_is_sent_as_its_written_form() {
        let Ok(Command::Wi(verb)) = parse(&[
            "wi",
            "list",
            "--project",
            "p1",
            "--tag",
            "12",
            "--not-tag",
            "bug",
            "--or-tag",
            "7",
        ]) else {
            panic!("not a wi command");
        };
        let written = BTreeMap::from([
            ("12".to_owned(), "prioridade::1".to_owned()),
            ("7".to_owned(), "ui".to_owned()),
        ]);
        assert_eq!(
            target(&request(verb, &written).expect("request")),
            "/api/v1/projects/p1/workitems?tag=prioridade%3A%3A1&not%5Btag%5D=bug&or%5Btag%5D=ui"
        );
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
