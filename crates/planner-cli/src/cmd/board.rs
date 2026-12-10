//! `board`: list, show, cards, create, update, delete, move, reorder (FR-CLI-001, FR-KBN-*,
//! UC-KBN-001; web-api.md Board column pages, Card move W12, board columns W13; assignee
//! filter C23, FR-KBN-032).

use clap::{Args, Subcommand, ValueEnum};
use planner_api_types::dto::{
    BoardCreateRequest, BoardPatchRequest, CardMoveRequest, ColumnOrderRequest,
};

use crate::client::ApiRequest;
use crate::cmd::Context;
use crate::cmd::args::{self, AssigneeFilterArgs, FilterArgs, PageArgs, ProjectArg};
use crate::cmd::designators::{self, PageLimit, TagArg, UserArg};
use crate::exit::Exit;
use crate::output::CliError;
use crate::schema::{Meta, Sends};

/// `planner board <verb>`.
#[derive(Debug, Subcommand)]
pub enum BoardCommand {
    /// List the project's Kanban boards (a page), each with its columns.
    ///
    /// Each board carries its columns in board order: {id, kind, tag}, kind open, tag or
    /// closed, and tag the column's whole Tag (id, name, value, color, desc) for a tag column,
    /// null for open and closed (FR-KBN-027).
    List(ListArgs),
    /// Show a board: its columns, each with its first page of up to 50 cards.
    ///
    /// The columns come in board order, each with its whole Tag (columns[].tag: id, name,
    /// value, color, desc; null for open and closed), its first page of up to 50 cards in card
    /// order and its next; pass next as `planner board cards --after` for the following page.
    /// Each card carries its Work Item's `assignee` ({id, display} or null); --assignee and
    /// --no-assignee filter the cards of every column (FR-KBN-032, FR-KBN-033).
    Show(ShowArgs),
    /// List the next page of cards of one board column, in card order.
    ///
    /// Pass the same --sprint, --release and --assignee / --no-assignee as the `board show`
    /// whose `next` is given as --after.
    Cards(CardsArgs),
    /// Create a board: open, the given tag columns in order, closed (role owner).
    Create(CreateArgs),
    /// Rename a board or replace its tag columns, in order (role owner).
    Update(UpdateArgs),
    /// Delete a board (role owner).
    Delete(IdArgs),
    /// Move a card to another column; prints the moved Work Item.
    ///
    /// FR-KBN-007 to FR-KBN-014, FR-KBN-019: the card gains the
    /// target column's tag and loses the source column's tag (open and closed have none);
    /// moving to closed closes the Work Item (sets closeddt) and moving out of closed reopens
    /// it, each refused with a CLS_* code when the closing rules forbid it; every other tag
    /// stays, and the open column lists the open Work Items that have none of the board's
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
    /// `planner board reorder 2 --project p1 --column 5 --wi 9 --wi 4` gives 9, 7, 4. A card not
    /// in the column, or named twice, refuses the whole reorder with `VALIDATION_FAILED`
    /// (exit 2): errors entry `NOT_IN_COLUMN` with `work_items`, `REPEATED` with `duplicates`.
    /// In those entries, field `wiid` means --wi (the request member that carries its values).
    Reorder(ReorderArgs),
}

/// `board list`.
#[derive(Debug, Args)]
pub struct ListArgs {
    #[command(flatten)]
    project: ProjectArg,
    #[command(flatten)]
    page: PageArgs,
}

/// A command on one board.
#[derive(Debug, Args)]
pub struct IdArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Board id.
    #[arg(value_parser = designators::board_id)]
    id: u16,
}

/// `board show`.
#[derive(Debug, Args)]
pub struct ShowArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Board id.
    #[arg(value_parser = designators::board_id)]
    id: u16,
    #[command(flatten)]
    filter: FilterArgs,
    #[command(flatten)]
    assignee: AssigneeFilterArgs,
}

/// `board cards`: cursor `after` is a card's Work Item id (web-api.md Board column pages).
#[derive(Debug, Args)]
pub struct CardsArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Board id.
    #[arg(value_parser = designators::board_id)]
    id: u16,
    /// Column id.
    #[arg(long, value_name = "ID", value_parser = designators::column_id)]
    column: u16,
    #[command(flatten)]
    filter: FilterArgs,
    #[command(flatten)]
    assignee: AssigneeFilterArgs,
    /// Start after this card (Work Item id), exclusive: the column's `next`; an empty page or
    /// `next: null` ends the column.
    #[arg(long, value_name = "ID", value_parser = designators::work_item_id)]
    after: Option<u32>,
    #[arg(
        long,
        value_name = "N",
        default_value_t = PageLimit::DEFAULT,
        value_parser = designators::page_limit,
        allow_negative_numbers = true,
        help = args::LIMIT_HELP
    )]
    limit: PageLimit,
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
    /// order (at most 50).
    #[arg(long = "column-tag", value_name = "TAG", value_parser = designators::tag)]
    column_tags: Vec<TagArg>,
}

/// `board update`.
#[derive(Debug, Args)]
pub struct UpdateArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Board id.
    #[arg(value_parser = designators::board_id)]
    id: u16,
    /// New name.
    #[arg(long, value_name = "TEXT")]
    name: Option<String>,
    /// Tag of an intermediate column: its id or its name / `name::value`; repeat in the new
    /// column order; replaces them all.
    #[arg(long = "column-tag", value_name = "TAG", value_parser = designators::tag)]
    column_tags: Vec<TagArg>,
    /// Remove every intermediate column (sends an empty list).
    #[arg(long, conflicts_with = "column_tags")]
    clear_column_tags: bool,
}

/// Where a moved card goes relative to `--anchor` (FR-KBN-026).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Place {
    /// Immediately before the anchor card.
    Before,
    /// Immediately after the anchor card.
    After,
}

impl Place {
    fn as_str(self) -> &'static str {
        match self {
            Self::Before => "before",
            Self::After => "after",
        }
    }
}

/// `board move`.
#[derive(Debug, Args)]
pub struct MoveArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Board id.
    #[arg(value_parser = designators::board_id)]
    id: u16,
    /// Work Item id of the card.
    #[arg(long, value_name = "ID", value_parser = designators::work_item_id)]
    wi: u32,
    /// Source column id; omitted: the column that holds the card (FR-KBN-029).
    #[arg(long, value_name = "ID", value_parser = designators::column_id)]
    from: Option<u16>,
    /// Target column id.
    #[arg(long, value_name = "ID", value_parser = designators::column_id)]
    to: u16,
    /// Work Item id of a card of the target column to place it next to; needs --place.
    /// Not a card there: the card goes to the bottom.
    #[arg(
        long,
        value_name = "ID",
        requires = "place",
        value_parser = designators::work_item_id
    )]
    anchor: Option<u32>,
    /// Side of --anchor; needs --anchor. Without both, the card goes to the bottom.
    #[arg(long, value_enum, requires = "anchor")]
    place: Option<Place>,
}

/// `board reorder`.
#[derive(Debug, Args)]
pub struct ReorderArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Board id.
    #[arg(value_parser = designators::board_id)]
    id: u16,
    /// Column id.
    #[arg(long, value_name = "ID", value_parser = designators::column_id)]
    column: u16,
    /// Work Item id of a card of the column; repeat --wi for each card, in the new relative
    /// order: --wi 39 --wi 31. A refusal names it as errors[].field `wiid`.
    #[arg(
        long = "wi",
        value_name = "ID",
        required = true,
        value_parser = designators::repeated_work_item_id
    )]
    wis: Vec<u32>,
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

/// The output and codes of each verb (`planner schema`).
pub const META: &[Meta] = &[
    Meta {
        verb: "list",
        output: "Page<Board>",
        sends: Sends::Get,
        codes: &[],
        field_codes: &[],
    },
    Meta {
        verb: "show",
        output: "BoardView",
        sends: Sends::Get,
        codes: &["ACC_USER_AMBIGUOUS"],
        field_codes: &[],
    },
    Meta {
        verb: "cards",
        output: "Page<Card>",
        sends: Sends::Get,
        // A --after cursor beyond 16777215, the range of a Work Item id, is refused (field
        // after, W3; database-schema.md D2).
        codes: &[
            "BOARD_CURSOR_STALE",
            "ACC_USER_AMBIGUOUS",
            "VALIDATION_FAILED",
        ],
        field_codes: &["OUT_OF_RANGE"],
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
            "KBN_NAME_TAKEN",
            "KBN_DUPLICATE_COLUMN",
            "KBN_TOO_MANY_COLUMNS",
            "REFERENCE_NOT_FOUND",
            "VALIDATION_FAILED",
        ],
        field_codes: &["REQUIRED", "TOO_LONG"],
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
        field_codes: &["NOT_IN_COLUMN"],
    },
    Meta {
        verb: "reorder",
        output: "{}",
        sends: Sends::WriteBody,
        codes: &["VALIDATION_FAILED"],
        field_codes: &["NOT_IN_COLUMN", "REPEATED"],
    },
];

/// Runs a `board` command; the `--column-tag` values given by their written form are resolved
/// first (C17).
pub fn run(command: BoardCommand, ctx: &Context) -> Result<Exit, CliError> {
    // FR-CLI-019: an --assignee e-mail address of no active user names `planner member list`.
    if let BoardCommand::Show(ShowArgs {
        project, assignee, ..
    })
    | BoardCommand::Cards(CardsArgs {
        project, assignee, ..
    }) = &command
        && let Some(UserArg::Email(value)) = &assignee.assignee
    {
        ctx.rewrite_failure_detail(args::assignee_not_found_rewrite(&project.project, value));
    }
    let tags = match &command {
        BoardCommand::Create(a) => ctx.resolve_tags(&a.project.project, &a.column_tags)?,
        BoardCommand::Update(a) => ctx.resolve_tags(&a.project.project, &a.column_tags)?,
        _ => Ok(Vec::new()),
    };
    match tags {
        Ok(tags) => ctx.call(&request(command, tags)?),
        Err(exit) => Ok(exit),
    }
}

/// The request of a `board` command; `tags` holds the resolved ids of `--column-tag`, in
/// order.
pub(super) fn request(command: BoardCommand, tags: Vec<u16>) -> Result<ApiRequest, CliError> {
    Ok(match command {
        BoardCommand::List(a) => {
            a.page
                .apply(ApiRequest::get(&["projects", &a.project.project, "boards"]))
        }
        BoardCommand::Show(a) => a.assignee.apply(a.filter.apply(ApiRequest::get(&board(
            &a.project,
            a.id,
            &[],
        )))),
        BoardCommand::Cards(a) => {
            let column = a.column.to_string();
            a.assignee
                .apply(a.filter.apply(ApiRequest::get(&board(
                    &a.project,
                    a.id,
                    &["columns", &column, "cards"],
                ))))
                .query_opt("after", a.after)
                .query("limit", a.limit)
        }
        BoardCommand::Create(a) => {
            let body = BoardCreateRequest {
                name: Some(a.name),
                tags,
            };
            ApiRequest::post(&["projects", &a.project.project, "boards"]).json(args::body(&body)?)
        }
        BoardCommand::Update(a) => {
            let tags = if a.clear_column_tags {
                Some(Vec::new())
            } else {
                Some(tags).filter(|tags| !tags.is_empty())
            };
            let body = BoardPatchRequest { name: a.name, tags };
            ApiRequest::patch(&board(&a.project, a.id, &[])).json(args::body(&body)?)
        }
        BoardCommand::Delete(a) => ApiRequest::delete(&board(&a.project, a.id, &[])),
        BoardCommand::Move(a) => {
            let body = CardMoveRequest {
                wiid: Some(a.wi),
                from: a.from,
                to: Some(a.to),
                anchor: a.anchor,
                place: a.place.map(|p| p.as_str().to_owned()),
            };
            ApiRequest::post(&board(&a.project, a.id, &["moves"])).json(args::body(&body)?)
        }
        BoardCommand::Reorder(a) => {
            let column = a.column.to_string();
            let body = ColumnOrderRequest { wiids: a.wis };
            ApiRequest::put(&board(&a.project, a.id, &["columns", &column, "order"]))
                .json(args::body(&body)?)
        }
    })
}

/// `projects/{p}/boards/{id}[/{rest…}]`.
fn board(project: &ProjectArg, id: u16, rest: &[&str]) -> Vec<String> {
    let mut path = vec![
        "projects".to_owned(),
        project.project.clone(),
        "boards".to_owned(),
        id.to_string(),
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
            Ok(Command::Board(verb)) => request(verb, vec![3, 8]).expect("request"),
            other => panic!("not a board command: {other:?}"),
        }
    }

    /// FR-CLI-014 (C17): `--column-tag` takes ids and written forms; the body carries the
    /// resolved ids in argument order.
    #[test]
    fn fr_cli_014_column_tags_are_sent_resolved_in_order() {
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
            Some(&json!({"name": "Flow", "tags": [3, 8]}))
        );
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
