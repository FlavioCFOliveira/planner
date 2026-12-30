//! `board`: list, show, cards, wip-limit, create, update, add-column, remove-column, move-column,
//! delete, move, reorder (FR-CLI-001,
//! FR-KBN-*, UC-KBN-001; web-api.md Board column pages, Card move W12, board columns W13,
//! column count and WIP limit W22, reorder to an end W23; filter options C24, WIP limit and
//! reorder to an end C25).

use std::collections::BTreeMap;

use clap::{Args, Subcommand};
use planner_api_types::dto::{
    BoardCreateRequest, BoardPatchRequest, CardMoveRequest, ColumnCreateRequest,
    ColumnOrderRequest, ColumnPatchRequest, ColumnPlaceRequest, Number,
};
use serde_json::Value;

use crate::client::ApiRequest;
use crate::cmd::Context;
use crate::cmd::args::{self, CardIntervalArgs, IntervalArgs, ProjectArg, WorkItemFilterArgs};
use crate::cmd::designators::{Id16, Id32, TagArg, WipLimit};
use crate::exit::Exit;
use crate::limits::ORDER;
use crate::limits::{CARD_SIDE, COLUMN_END, COLUMN_SIDE, Choice};
use crate::output::{CliError, DetailRewrite, DetailText};
use crate::schema::{Meta, Sends};

/// `planner board <verb>`.
#[derive(Debug, Subcommand)]
pub enum BoardCommand {
    /// List the project's Kanban boards by name (a page), each with its columns, optionally filtered.
    ///
    /// --search filters the list; without it every board is listed. The page's total counts the boards
    /// that pass the filter.
    ///
    /// Example: `planner board list --project alpha --search team`.
    ///
    /// Each board carries its columns in board order: {id, kind, tag, `wip_limit`, `wip_exceeded`},
    /// kind open, tag or closed, tag the column's whole Tag (id, name, value, color, desc) for a
    /// tag column, null for open and closed (FR-KBN-027), `wip_limit` the tag column's WIP limit
    /// or null, and `wip_exceeded` whether its unfiltered card count exceeds it (FR-KBN-037).
    /// `base` is the board's configuration, which board update takes back unchanged as --base.
    List(ListArgs),
    /// Show a board: its columns, each with its count, WIP limit and first page of cards.
    ///
    /// The columns come in board order, each with its whole Tag (columns[].tag: id, name,
    /// value, color, desc; null for open and closed), count (its cards under the filter, every
    /// page counted, FR-KBN-035), `wip_limit` (null without one, always null for open and
    /// closed), `wip_exceeded` (count > `wip_limit`, FR-KBN-037), and its
    /// cards: the first {card-limit-default} in card order, as a page whose total is count. While total is above
    /// {card-limit-default}, `planner board cards --column <ID> --offset {card-limit-default}` prints the following ones. Each card
    /// carries its Work Item's `assignee` ({id, display} or null) and its tags. The filter options select the cards of every column, open and closed included
    /// (FR-KBN-034): see the `filter` convention of planner schema. `base` is the board's
    /// configuration, which board update takes back unchanged as --base.
    Show(Box<ShowArgs>),
    /// List the cards of one board column (a page), in card order.
    ///
    /// board show already prints the first {card-limit-default} cards of each column: --offset {card-limit-default} continues after
    /// them. Pass the same filter options as that `board show`, since the offset counts the
    /// cards that satisfy the filter.
    Cards(Box<CardsArgs>),
    /// Set or clear the WIP limit of a tag column (role owner); prints the board as board list.
    ///
    /// The limit is advisory: a column may hold more cards than it, never refused (FR-KBN-038);
    /// board show then gives `wip_exceeded` true. Only a tag column takes one: the open or closed
    /// column is refused with `VALIDATION_FAILED`, field `wip_limit`, `NOT_SETTABLE` (exit 2,
    /// FR-KBN-036). Setting the current value changes nothing.
    WipLimit(WipLimitArgs),
    /// Create a board: open, the given tag columns in order, closed (role owner).
    Create(CreateArgs),
    /// Rename a board or replace its tag columns, in order (role owner); needs --base.
    ///
    /// To add, remove or move one column, use board add-column, board remove-column or board
    /// move-column instead: they need no --base and keep every change made meanwhile to the other
    /// columns.
    ///
    /// --base states the configuration the change starts from, so that it never overwrites a
    /// change made meanwhile (FR-KBN-083). Every command that prints a board gives it in the
    /// member `base`: read the board with `planner board show <ID>` or `planner board list`, decide,
    /// then pass that JSON object unchanged. Example: `planner board update 2 --project p1
    /// --base '{"name":"Delivery","tags":[3,5]}' --column-tag 5 --column-tag 8`. In a shell, write
    /// a single quote of the name as `\u0027`.
    ///
    /// Without --base the update is refused with `VALIDATION_FAILED` (exit 2), field `base`,
    /// `REQUIRED`. When the name, the tag columns or their order are no longer those of --base, it
    /// is refused with `KBN_BOARD_CHANGED` (exit 6) and nothing changes (FR-KBN-068): read the
    /// board again, decide again from what it now shows, then retry with its new `base`. Sending
    /// the same --column-tag list with the new `base` undoes the change made meanwhile. A changed
    /// WIP limit or a moved card is no change of the board.
    Update(UpdateArgs),
    /// Add one tag column after the last one (role owner); prints the board.
    ///
    /// The other columns are kept as they are, changes made meanwhile included, so no --base is
    /// needed (FR-KBN-084). A tag that already defines a column of the board is refused with
    /// `KBN_DUPLICATE_COLUMN`. To place the new column elsewhere, take its id from the board printed
    /// and run board move-column. In a refusal, field `tags` means --column-tag.
    AddColumn(AddColumnArgs),
    /// Remove one tag column (role owner), at once, without confirmation; prints the board.
    ///
    /// Its tag stays in the project and on its Work Items; an open Work Item with none of the
    /// remaining column tags then shows in open (FR-KBN-049). The column's WIP limit goes with it.
    /// The other columns are kept as they are, changes made meanwhile included, so no --base is
    /// needed (FR-KBN-084). A column no longer on the board is `NOT_FOUND` (exit 5), requirement
    /// FR-KBN-070: already removed, nothing to retry. The open or closed column is refused with
    /// `VALIDATION_FAILED` (exit 2), field `column`, `NOT_SETTABLE`.
    RemoveColumn(RemoveColumnArgs),
    /// Move one tag column beside another (role owner); prints the board.
    ///
    /// The other columns keep their order, changes made meanwhile included, so no --base is
    /// needed (FR-KBN-084). An --anchor that is --column itself, or no tag column of the board (open,
    /// closed or a column removed meanwhile), sends the column last, which is no error: check the
    /// order printed. A --column no longer on the board is `NOT_FOUND` (exit 5), requirement
    /// FR-KBN-070. The open or closed column is refused with `VALIDATION_FAILED` (exit 2), field
    /// `column`, `NOT_SETTABLE`. A move that changes no place records nothing.
    MoveColumn(MoveColumnArgs),
    /// Delete a board (role owner).
    Delete(IdArgs),
    /// Move a card to another column; prints the moved Work Item.
    ///
    /// FR-KBN-007 to FR-KBN-014, FR-KBN-019: the card gains the
    /// target column's tag and loses the source column's tag (open and closed have none);
    /// moving to closed closes the Work Item (sets closeddt) and moving out of closed reopens
    /// it, each refused with a CLS_* code when the closing rules forbid it. A Work Item has
    /// at most one tag of each name, simple or scoped, so a move to a tag column also removes
    /// every other tag with the name of that column's tag; the tags with other names
    /// stay, and the open column lists the open Work Items that have none of the board's
    /// column tags, so a reopened card that keeps another column's tag shows there, not in
    /// open (BR-KBN-003). With --anchor and --place the card goes before or after that card
    /// of the target column, else to its bottom, or keeps its place if already there
    /// (FR-KBN-021, FR-KBN-026). Without --from the source is the column that holds the card
    /// (FR-KBN-029); a card in two or more columns is refused with `KBN_SOURCE_AMBIGUOUS`, whose
    /// problem lists those columns in columns: [{id, kind, tag}] (pass one as --from), and a
    /// card in no column with `KBN_CARD_NOT_ON_BOARD` (FR-KBN-030); with --from, a card not in
    /// that column is refused with `VALIDATION_FAILED` (exit 2), one errors entry `NOT_IN_COLUMN`
    /// on field from whose `work_items` names the card (FR-KBN-031). A move to the column the
    /// card is already in changes nothing. A refused close or reopen names its data:
    /// `CLS_OPEN_CHILDREN` with `open_children`, `CLS_BLOCKED_BY_OPEN_ISSUE` with
    /// `blocking_issues`, `CLS_PARENT_CLOSED` with `parent`, `CLS_BLOCKS_CLOSED_ITEM` with
    /// `closed_items`, `CLS_REOPEN_FROZEN` with `closed_sprint` and `released_release`
    /// (FR-KBN-013, FR-KBN-014). Prints the moved Work Item as wi show does, read after the move
    /// (FR-KBN-028).
    Move(MoveArgs),
    /// Reorder cards within a column: the named cards take, in order, the places they hold.
    ///
    /// Every other card keeps its place (FR-KBN-025). Example: a column holding 4, 7, 9 and
    /// `planner board reorder 2 --project p1 --column 5 --wi 9 --wi 4` gives 9, 7, 4. With
    /// --place start or end and exactly one --wi, that card goes first or last in the whole
    /// column, loaded or not, the others keeping their order; a card already there changes
    /// nothing (FR-KBN-043). A card not in the column, or named twice, refuses the whole reorder
    /// with `VALIDATION_FAILED` (exit 2): errors entry `NOT_IN_COLUMN` with `work_items`,
    /// `REPEATED` with `duplicates`. In those entries, field `wiid` means --wi (the request
    /// member that carries its values).
    Reorder(ReorderArgs),
}

/// `board list`.
#[derive(Debug, Args)]
pub struct ListArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Only boards whose name contains this text, ignoring letter case; `#<id>` selects only the
    /// board with that id (quote it in a shell: '#3'). The server trims the text, which has no
    /// minimum length, and an empty one applies no filter; two different texts are refused
    /// (`SINGLE_VALUE`, FR-KBN-085).
    #[arg(long, value_name = "TEXT")]
    search: Vec<String>,
    #[command(flatten)]
    interval: IntervalArgs,
    /// Order by name, ignoring letter case, then by id: asc, from A to Z, or desc, the exact reverse
    /// (default asc).
    #[arg(long, value_name = "ORDER", value_parser = ORDER)]
    order: Option<Choice>,
}

/// A command on one board.
#[derive(Debug, Args)]
pub struct IdArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Board id.
    id: Id16,
}

/// `board show`.
#[derive(Debug, Args)]
pub struct ShowArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Board id.
    id: Id16,
    #[command(flatten)]
    filter: WorkItemFilterArgs,
    /// Only Work Items whose title contains this text, ignoring letter case but not accents;
    /// `#<id>` selects only that Work Item (FR-VIEW-041). Repeating it is refused
    /// (`SINGLE_VALUE`).
    #[arg(long, value_name = "TEXT")]
    search: Vec<String>,
}

/// `board cards`: an interval of the column in card order, so no `--order` (web-api.md Board
/// column pages).
#[derive(Debug, Args)]
pub struct CardsArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Board id.
    id: Id16,
    /// Column id.
    #[arg(long, value_name = "ID")]
    column: Id16,
    #[command(flatten)]
    filter: WorkItemFilterArgs,
    /// Only Work Items whose title contains this text, ignoring letter case but not accents;
    /// `#<id>` selects only that Work Item (FR-VIEW-041).
    #[arg(long, value_name = "TEXT")]
    search: Vec<String>,
    #[command(flatten)]
    interval: CardIntervalArgs,
}

/// `board wip-limit`: exactly one of --limit and --clear (C25).
#[derive(Debug, Args)]
#[command(group(clap::ArgGroup::new("wip").required(true).args(["limit", "clear"])))]
pub struct WipLimitArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Board id.
    id: Id16,
    /// Column id of a tag column (board show lists the columns with their ids).
    #[arg(long, value_name = "ID")]
    column: Id16,
    /// The WIP limit: a whole number from 1 to {wip-limit-max}.
    #[arg(long, value_name = "N")]
    limit: Option<WipLimit>,
    /// Remove the column's WIP limit (sends null).
    #[arg(long)]
    clear: bool,
}

/// `board create`.
#[derive(Debug, Args)]
pub struct CreateArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Name, unique in the project (case and accents ignored).
    #[arg(long, value_name = "TEXT")]
    name: String,
    /// Tag of an intermediate column: its id or its name / `name::value`; repeat in column
    /// order (at most {board-tag-columns-max}).
    #[arg(long = "column-tag", value_name = "TAG")]
    column_tags: Vec<TagArg>,
}

/// `board update`.
#[derive(Debug, Args)]
pub struct UpdateArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Board id.
    id: Id16,
    /// New name.
    #[arg(long, value_name = "TEXT")]
    name: Option<String>,
    /// Tag of an intermediate column: its id or its name / `name::value`; repeat in the new
    /// column order; replaces them all.
    #[arg(long = "column-tag", value_name = "TAG")]
    column_tags: Vec<TagArg>,
    /// Remove every intermediate column (sends an empty list).
    #[arg(long, conflicts_with = "column_tags")]
    clear_column_tags: bool,
    /// The configuration the change starts from: the member `base` of the board as last read by
    /// board show or board list, a JSON object, passed unchanged. The server refuses a change
    /// without it (FR-KBN-083).
    #[arg(long, value_name = "JSON")]
    base: Option<String>,
}

/// `board add-column`.
#[derive(Debug, Args)]
pub struct AddColumnArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Board id.
    id: Id16,
    /// Tag that defines the new column: its id or its name / `name::value`.
    #[arg(long, value_name = "TAG")]
    column_tag: TagArg,
}

/// `board remove-column`.
#[derive(Debug, Args)]
pub struct RemoveColumnArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Board id.
    id: Id16,
    /// Column id of a tag column (board show lists the columns with their ids).
    #[arg(long, value_name = "ID")]
    column: Id16,
}

/// `board move-column`.
#[derive(Debug, Args)]
pub struct MoveColumnArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Board id.
    id: Id16,
    /// Column id of the tag column to move (board show lists the columns with their ids).
    #[arg(long, value_name = "ID")]
    column: Id16,
    /// Column id of the tag column to place it next to.
    #[arg(long, value_name = "ID")]
    anchor: Id16,
    /// Side of --anchor.
    #[arg(long, value_name = "PLACE", value_parser = COLUMN_SIDE)]
    place: Choice,
}

/// `board move`.
#[derive(Debug, Args)]
pub struct MoveArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Board id.
    id: Id16,
    /// Work Item id of the card.
    #[arg(long, value_name = "ID")]
    wi: Id32,
    /// Source column id; omitted: the column that holds the card (FR-KBN-029).
    #[arg(long, value_name = "ID")]
    from: Option<Id16>,
    /// Target column id.
    #[arg(long, value_name = "ID")]
    to: Id16,
    /// Work Item id of a card of the target column to place it next to; needs --place.
    /// Not a card there: the card goes to the bottom.
    #[arg(long, value_name = "ID")]
    anchor: Option<Id32>,
    /// Side of --anchor; needs --anchor. Without both, the card goes to the bottom.
    #[arg(long, value_name = "PLACE", value_parser = CARD_SIDE)]
    place: Option<Choice>,
}

/// `board reorder`.
#[derive(Debug, Args)]
pub struct ReorderArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Board id.
    id: Id16,
    /// Column id.
    #[arg(long, value_name = "ID")]
    column: Id16,
    /// Work Item id of a card of the column; repeat --wi for each card, in the new relative
    /// order: --wi 39 --wi 31. A refusal names it as errors[].field `wiid`.
    #[arg(long = "wi", value_name = "ID", required = true)]
    wis: Vec<Id32>,
    /// Move the one --wi to the start or the end of the column instead (FR-KBN-043); needs
    /// exactly one --wi.
    #[arg(long, value_name = "PLACE", value_parser = COLUMN_END)]
    place: Option<Choice>,
}

/// The codes of a card move: without a source column (FR-KBN-030), into or out of `closed`
/// (FR-KBN-013, FR-KBN-014), into a full column (FR-KBN-021), and with a `--from` that does
/// not hold the card (`VALIDATION_FAILED`, `NOT_IN_COLUMN`, FR-KBN-031, W19).
const MOVE_CODES: &[&str] = &[
    "KBN_SOURCE_AMBIGUOUS",
    "KBN_CARD_NOT_ON_BOARD",
    "CLS_OPEN_CHILDREN",
    "CLS_BLOCKED_BY_OPEN_ISSUE",
    "CLS_PARENT_CLOSED",
    "CLS_BLOCKS_CLOSED_ITEM",
    "CLS_REOPEN_FROZEN",
    "KBN_POSITION_EXHAUSTED",
    "VALIDATION_FAILED",
];

/// The codes of a filtered read (C24; cli.md, Command codes): `VALIDATION_FAILED` with the
/// filter's field codes, reachable through special values, repeated single-valued options and
/// the limits, and `ACC_USER_AMBIGUOUS` for an e-mail address of several users.
const FILTER_CODES: &[&str] = &["ACC_USER_AMBIGUOUS", "VALIDATION_FAILED"];

/// The field codes of a filtered read (C24).
const FILTER_FIELD_CODES: &[&str] = &[
    "OPERATOR_NOT_ALLOWED",
    "MALFORMED",
    "SINGLE_VALUE",
    "LIMIT_EXCEEDED",
];

/// The output and codes of each verb (`planner schema`).
pub const META: &[Meta] = &[
    Meta {
        verb: "list",
        output: "Page<Board>",
        sends: Sends::Get,
        // Two different texts of --search (FR-KBN-085, FR-CLI-030).
        codes: &["VALIDATION_FAILED"],
        field_codes: &["SINGLE_VALUE"],
    },
    Meta {
        verb: "show",
        output: "BoardView",
        sends: Sends::Get,
        codes: FILTER_CODES,
        field_codes: FILTER_FIELD_CODES,
    },
    Meta {
        verb: "cards",
        output: "Page<Card>",
        sends: Sends::Get,
        codes: FILTER_CODES,
        field_codes: FILTER_FIELD_CODES,
    },
    Meta {
        verb: "wip-limit",
        output: "Board",
        sends: Sends::WriteBody,
        codes: &["VALIDATION_FAILED"],
        field_codes: &["NOT_SETTABLE", "MALFORMED", "OUT_OF_RANGE"],
    },
    Meta {
        verb: "create",
        output: "Board",
        sends: Sends::WriteBody,
        codes: &[
            "KBN_NAME_TAKEN",
            "KBN_DUPLICATE_COLUMN",
            "KBN_TOO_MANY_COLUMNS",
            "REFERENCE_NOT_FOUND",
            "ID_SPACE_EXHAUSTED",
            "VALIDATION_FAILED",
        ],
        field_codes: &["REQUIRED", "TOO_LONG"],
    },
    Meta {
        verb: "update",
        output: "Board",
        sends: Sends::WriteBody,
        codes: &[
            "KBN_BOARD_CHANGED",
            "KBN_NAME_TAKEN",
            "KBN_DUPLICATE_COLUMN",
            "KBN_TOO_MANY_COLUMNS",
            "REFERENCE_NOT_FOUND",
            "VALIDATION_FAILED",
        ],
        field_codes: &["REQUIRED", "TOO_LONG"],
    },
    Meta {
        verb: "add-column",
        output: "Board",
        sends: Sends::WriteBody,
        codes: &[
            "KBN_DUPLICATE_COLUMN",
            "KBN_TOO_MANY_COLUMNS",
            "REFERENCE_NOT_FOUND",
            "ID_SPACE_EXHAUSTED",
            "VALIDATION_FAILED",
        ],
        field_codes: &["REQUIRED"],
    },
    Meta {
        verb: "remove-column",
        output: "Board",
        sends: Sends::Write,
        codes: &["KBN_POSITION_EXHAUSTED", "VALIDATION_FAILED"],
        field_codes: &["NOT_SETTABLE"],
    },
    Meta {
        verb: "move-column",
        output: "Board",
        sends: Sends::WriteBody,
        codes: &["VALIDATION_FAILED"],
        field_codes: &["REQUIRED", "MALFORMED", "NOT_SETTABLE"],
    },
    Meta {
        verb: "delete",
        output: "{}",
        sends: Sends::Write,
        codes: &[],
        field_codes: &[],
    },
    Meta {
        verb: "move",
        output: "WorkItemDetail",
        sends: Sends::WriteBody,
        codes: MOVE_CODES,
        field_codes: &["NOT_IN_COLUMN", "REQUIRED", "MALFORMED"],
    },
    Meta {
        verb: "reorder",
        output: "{}",
        sends: Sends::WriteBody,
        codes: &["VALIDATION_FAILED"],
        field_codes: &["NOT_IN_COLUMN", "REPEATED", "MALFORMED"],
    },
];

/// The `detail` of the refusals of `--base` of `board update <id>` in `project` (FR-KBN-083): each
/// names the command that reads the board.
fn base_rewrites(project: &str, Id16(id): &Id16) -> [DetailRewrite; 2] {
    let read = format!("planner board show {id} --project {project}");
    [
        DetailRewrite {
            status: 409,
            requirement: "FR-KBN-068",
            detail: DetailText::Append(format!(
                "; nothing was changed: run {read} to read the board again, decide again from what \
                 it shows, then retry with its base as --base."
            )),
        },
        DetailRewrite {
            status: 400,
            requirement: "FR-KBN-083",
            detail: DetailText::Append(format!(
                "; --base, the configuration that the change starts from, is required: run {read} \
                 and pass the base it prints, unchanged, as --base."
            )),
        },
    ]
}

/// Runs a `board` command. The tag ids of the filter options are resolved to their written forms
/// first (C24); a 404 of a user or a tag that does not exist gets a `detail` naming the command that
/// lists them (cli.md, Assignee arguments, Tag arguments).
pub fn run(command: BoardCommand, ctx: &Context) -> Result<Exit, CliError> {
    let filter = match &command {
        BoardCommand::Show(a) => Some((&a.project, &a.filter)),
        BoardCommand::Cards(a) => Some((&a.project, &a.filter)),
        BoardCommand::Create(CreateArgs { project, .. })
        | BoardCommand::Update(UpdateArgs { project, .. })
        | BoardCommand::AddColumn(AddColumnArgs { project, .. }) => {
            ctx.rewrite_failure_detail(args::tag_not_found_rewrite(&project.project, "FR-TAG-021"));
            if let BoardCommand::Update(a) = &command {
                for rewrite in base_rewrites(&project.project, &a.id) {
                    ctx.rewrite_failure_detail(rewrite);
                }
            }
            None
        }
        _ => None,
    };
    let mut written = BTreeMap::new();
    if let Some((project, filter)) = filter {
        // FR-CLI-019: an e-mail address of no active user names `planner member list`.
        let emails = filter.emails();
        if !emails.is_empty() {
            ctx.rewrite_failure_detail(args::assignee_not_found_rewrite(
                &project.project,
                &emails.join(", "),
            ));
        }
        match ctx.tag_written_forms(&project.project, &filter.tag_ids())? {
            Ok(found) => written = found,
            Err(exit) => return Ok(exit),
        }
    }
    ctx.call(&request(command, &written)?)
}

/// The request of a `board` command, `written` holding the written forms of the tag ids of the
/// filter options.
pub(super) fn request(
    command: BoardCommand,
    written: &BTreeMap<String, String>,
) -> Result<ApiRequest, CliError> {
    Ok(match command {
        BoardCommand::List(a) => {
            let list = ApiRequest::get(&["projects", &a.project.project, "boards"]);
            a.interval
                .apply(args::list_filter(list, "", &[], &a.search))
                .query_opt("order", a.order.as_ref().map(|order| &order.0))
        }
        BoardCommand::Show(a) => {
            let request = a
                .filter
                .apply(ApiRequest::get(&board(&a.project, &a.id, &[])), written);
            a.search
                .iter()
                .fold(request, |request, text| request.query("search", text))
        }
        BoardCommand::Cards(a) => {
            let request = a.filter.apply(
                ApiRequest::get(&board(
                    &a.project,
                    &a.id,
                    &["columns", &a.column.0, "cards"],
                )),
                written,
            );
            let request = a
                .search
                .iter()
                .fold(request, |request, text| request.query("search", text));
            a.interval.apply(request)
        }
        BoardCommand::WipLimit(a) => {
            let wip_limit = if a.clear {
                Some(None)
            } else {
                a.limit.map(|limit| Some(Number(limit.0)))
            };
            let body = ColumnPatchRequest { wip_limit };
            ApiRequest::patch(&board(&a.project, &a.id, &["columns", &a.column.0]))
                .json(args::body(&body)?)
        }
        BoardCommand::Create(a) => {
            let body = BoardCreateRequest {
                name: Some(a.name),
                tags: a.column_tags.into_iter().map(TagArg::number).collect(),
            };
            ApiRequest::post(&["projects", &a.project.project, "boards"]).json(args::body(&body)?)
        }
        BoardCommand::Update(a) => update_request(a)?,
        BoardCommand::AddColumn(a) => {
            let body = ColumnCreateRequest {
                tag: Some(a.column_tag.number()),
            };
            ApiRequest::post(&board(&a.project, &a.id, &["columns"])).json(args::body(&body)?)
        }
        BoardCommand::RemoveColumn(a) => {
            ApiRequest::delete(&board(&a.project, &a.id, &["columns", &a.column.0]))
        }
        BoardCommand::MoveColumn(a) => {
            let body = ColumnPlaceRequest {
                anchor: Some(a.anchor.number()),
                place: Some(a.place.0),
            };
            ApiRequest::put(&board(
                &a.project,
                &a.id,
                &["columns", &a.column.0, "place"],
            ))
            .json(args::body(&body)?)
        }
        BoardCommand::Delete(a) => ApiRequest::delete(&board(&a.project, &a.id, &[])),
        BoardCommand::Move(a) => {
            let body = CardMoveRequest {
                wiid: Some(a.wi.number()),
                from: a.from.map(Id16::number),
                to: Some(a.to.number()),
                anchor: a.anchor.map(Id32::number),
                place: a.place.map(|place| place.0),
            };
            ApiRequest::post(&board(&a.project, &a.id, &["moves"])).json(args::body(&body)?)
        }
        BoardCommand::Reorder(a) => {
            let mut wiids: Vec<_> = a.wis.into_iter().map(Id32::number).collect();
            // `--place` takes one card; with several, both forms go and the server refuses them.
            let wiid = (a.place.is_some() && wiids.len() == 1)
                .then(|| wiids.pop())
                .flatten();
            let body = ColumnOrderRequest {
                wiids,
                wiid,
                place: a.place.map(|place| place.0),
            };
            ApiRequest::put(&board(
                &a.project,
                &a.id,
                &["columns", &a.column.0, "order"],
            ))
            .json(args::body(&body)?)
        }
    })
}

/// The request of `board update`. `--base` goes as given, its JSON or, when it is none, its text:
/// the server reads it and refuses what is no configuration (FR-KBN-083, FR-PLT-034).
fn update_request(a: UpdateArgs) -> Result<ApiRequest, CliError> {
    let tags: Vec<_> = a.column_tags.into_iter().map(TagArg::number).collect();
    let mut body = args::body(&BoardPatchRequest {
        name: a.name.map(Some),
        tags: (a.clear_column_tags || !tags.is_empty()).then_some(tags),
        base: None,
    })?;
    if let (Some(base), Some(members)) = (a.base, body.as_object_mut()) {
        let base = serde_json::from_str(&base).unwrap_or(Value::String(base));
        members.insert("base".to_owned(), base);
    }
    Ok(ApiRequest::patch(&board(&a.project, &a.id, &[])).json(body))
}

/// `projects/{p}/boards/{id}[/{rest…}]`.
fn board(project: &ProjectArg, Id16(id): &Id16, rest: &[&str]) -> Vec<String> {
    let mut path = vec![
        "projects".to_owned(),
        project.project.clone(),
        "boards".to_owned(),
        id.clone(),
    ];
    path.extend(rest.iter().map(|&s| s.to_owned()));
    path
}

#[cfg(test)]
mod tests {
    use reqwest::Method;
    use serde_json::json;

    use super::*;
    use crate::cmd::Command;
    use crate::cmd::testing::{parse, target};

    fn board_request(args: &[&str]) -> ApiRequest {
        match parse(args) {
            Ok(Command::Board(verb)) => request(verb, &BTreeMap::new()).expect("request"),
            other => panic!("not a board command: {other:?}"),
        }
    }

    /// FR-CLI-014 (C17): `--column-tag` takes ids and written forms; the body carries them as given,
    /// in argument order.
    #[test]
    fn fr_cli_014_column_tags_are_sent_as_given_in_order() {
        let request = board_request(&[
            "board",
            "create",
            "--project",
            "p1",
            "--name",
            "Flow",
            "--column-tag",
            "bug",
            "--column-tag",
            "8",
        ]);
        assert_eq!(request.method(), Method::POST);
        assert_eq!(
            request.body(),
            Some(&json!({"name": "Flow", "tags": ["bug", 8]}))
        );
    }

    /// FR-PLT-034, FR-KBN-043: `--place` with several cards, an anchor without its side and a wrong
    /// WIP limit are the server's to refuse.
    #[test]
    fn fr_plt_034_what_the_server_refuses_is_sent() {
        let board = |rest: &[&str]| {
            let mut args = vec!["board", rest[0], "--project", "p1", "2"];
            args.extend(&rest[1..]);
            board_request(&args).body().cloned()
        };
        for (args, body) in [
            (
                &["reorder", "--column", "5", "--wi", "9", "--wi", "4"][..],
                json!({"wiids": [9, 4]}),
            ),
            (
                &["reorder", "--column", "5", "--wi", "9", "--place", "end"],
                json!({"wiid": 9, "place": "end"}),
            ),
            (
                &[
                    "reorder", "--column", "5", "--wi", "9", "--wi", "4", "--place", "up",
                ],
                json!({"wiids": [9, 4], "place": "up"}),
            ),
            (
                &["move", "--wi", "9", "--to", "-5", "--anchor", "8"],
                json!({"wiid": 9, "to": "-5", "anchor": 8}),
            ),
            (
                &["wip-limit", "--column", "5", "--limit", "0"],
                json!({"wip_limit": 0}),
            ),
            (
                &["wip-limit", "--column", "5", "--limit", "x"],
                json!({"wip_limit": "x"}),
            ),
            (
                &["wip-limit", "--column", "5", "--clear"],
                json!({"wip_limit": null}),
            ),
        ] {
            assert_eq!(board(args), Some(body), "{args:?}");
        }
    }

    /// FR-KBN-083, FR-PLT-034: `--base` is sent as given, in the member `base`: its JSON, whatever
    /// it holds, or its text when it is none; without the option there is no member.
    #[test]
    fn fr_kbn_083_the_base_is_sent_as_given() {
        let body = |base: Option<&str>| {
            let mut args = vec!["board", "update", "2", "--project", "p1", "--name", "B"];
            args.extend(base.iter().flat_map(|base| ["--base", base]));
            board_request(&args).body().cloned()
        };
        assert_eq!(body(None), Some(json!({"name": "B"})));
        for (given, sent) in [
            (
                r#"{"name":"D\u0027s","tags":[3,"p::high"]}"#,
                json!({"name": "D's", "tags": [3, "p::high"]}),
            ),
            (r#"{"id":2}"#, json!({"id": 2})),
            ("null", json!(null)),
            ("{name", json!("{name")),
        ] {
            assert_eq!(
                body(Some(given)),
                Some(json!({"name": "B", "base": sent})),
                "{given}"
            );
        }
    }

    /// web-api.md W12: `from` is sent only when given (FR-KBN-029).
    #[test]
    fn move_sends_from_only_when_given() {
        let request = board_request(&[
            "board",
            "move",
            "--project",
            "p1",
            "2",
            "--wi",
            "9",
            "--to",
            "5",
        ]);
        assert_eq!(request.method(), Method::POST);
        assert_eq!(target(&request), "/api/v1/projects/p1/boards/2/moves");
        assert_eq!(request.body(), Some(&json!({"wiid": 9, "to": 5})));

        let request = board_request(&[
            "board",
            "move",
            "--project",
            "p1",
            "2",
            "--wi",
            "9",
            "--from",
            "4",
            "--to",
            "5",
            "--anchor",
            "8",
            "--place",
            "before",
        ]);
        assert_eq!(
            request.body(),
            Some(&json!({"wiid": 9, "from": 4, "to": 5, "anchor": 8, "place": "before"}))
        );
    }
}
