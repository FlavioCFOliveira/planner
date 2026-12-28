//! The `Boards` unit: boards and their columns, the board read and its card pages, the card
//! move and the manual card order (layered-architecture.md, Business units; kanban-boards.md;
//! web-api.md, Board column pages).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{
    BoardCardView, BoardColumnSummary, BoardColumnView, BoardConfiguration, BoardPatch,
    BoardReadInput, BoardRef, BoardSummary, BoardSwitcher, BoardTagOption, BoardTagOptions,
    BoardView, CardColumnView, CardMoveInput, CardPageInput, CardPlace, CardPlacesView,
    ColumnCardsView, ColumnOrderInput, ColumnPatch, ColumnPlaceInput, CreationColumn, FilterInput,
    FilterMode, FilterView, NewBoardInput, NewColumnInput, PageInput, RECENT_BOARDS, ReleaseOption,
    RememberedBoard, ResultPage, WorkItemDetail,
};
use planner_business_contracts::error::{
    BusinessError, Code, ErrorExtension, ErrorKind, FieldCode, FieldError,
};
use planner_business_contracts::services::boards::IBoardService;
use planner_data::backend::IDataBackend;
use planner_data::page::{LockMode, PageRequest};
use planner_data::query::WorkItemQuery;
use planner_data::repositories::{BoardCardFilter, BoardFilter, ReleaseFilter, TagFilter};
use planner_data::source::IDataSource;
use planner_domain::entities::{
    Board, BoardCard, BoardCardKey, BoardColumn, EntityError, MAX_TAG_COLUMNS, NewBoard, Place,
    Tag, WorkItem, check_tag_columns,
};
use planner_domain::enums::{AuditAction, BoardColumnKind, ProjectAuditEntity, WorkItemKind};
use planner_domain::ids::{BoardColumnId, BoardId, ReleaseId, TagId, UserId, WorkItemId};
use planner_domain::time::UtcDate;
use planner_domain::values::{Name200, ProjectName, WipLimit};

use crate::internal::assignee::CardAssignee;
use crate::internal::audit_writer::AuditWriter;
use crate::internal::calls;
use crate::internal::changes::{self, WorkItemChanges};
use crate::internal::clock::IClock;
use crate::internal::designators;
use crate::internal::filter::{self, LabelSearch};
use crate::internal::input::{
    DEFAULT_LIMIT, Fields, invalid_field, page_request, project_path, trimmed,
};
use crate::internal::permission::Need;
use crate::internal::plumbing::project::{
    board_cards, board_columns, boards, releases, tags, work_items,
};
use crate::internal::refusal::{
    conflict, entity_refusal, from_op, internal, not_found, work_item_not_found,
};
use crate::internal::repositories::{ICentralRepositories, IProjectRepositories};
use crate::internal::rows::{self, RowContext};
use crate::internal::tag_names::{self, AppliedTags};
use crate::internal::tx_runner::OpError;
use crate::internal::unit::{ProjectDeps, check_read_in, check_write, write_audit};
use crate::internal::work_item_detail;
use crate::internal::work_item_edit::{close_locked, lock_assigned, reopen_locked};

/// The `Boards` unit (LA2 naming: `IBoardService` / `BoardService`), over the data source `D`,
/// the clock `C`, the central repositories `R` and the project repositories `P`
/// (layered-architecture.md, Business units).
#[derive(Debug)]
pub struct BoardService<B, D, C, R, P> {
    deps: ProjectDeps<B, D, C, R, P>,
}

impl<B, D, C, R, P> BoardService<B, D, C, R, P> {
    /// The unit over its dependencies, each shared by the container (LA20).
    #[must_use]
    pub const fn new(source: Arc<D>, clock: Arc<C>, central: Arc<R>, project: Arc<P>) -> Self {
        Self {
            deps: ProjectDeps::new(source, clock, central, project),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Refusals and input
// ---------------------------------------------------------------------------------------------

/// `NOT_FOUND` for a board id that names no board.
fn board_not_found() -> BusinessError {
    not_found("The board does not exist.")
}

/// `NOT_FOUND` for a column that is not on the board (`EntityError::BoardColumnNotOnBoard`).
fn column_not_found(column: BoardColumnId) -> BusinessError {
    entity_refusal(EntityError::BoardColumnNotOnBoard(column))
}

/// The kind of the column `id` of `board`; `NOT_FOUND` when it is not on the board.
fn column_kind(board: &Board, id: BoardColumnId) -> Result<BoardColumnKind, BusinessError> {
    board
        .columns()
        .iter()
        .find(|c| c.id == id)
        .map(|c| c.kind)
        .ok_or_else(|| column_not_found(id))
}

/// The tags `given` for the tag columns, in column order: one that the project does not have is
/// `NOT_FOUND`, naming it (FR-TAG-021); one given twice, however it is written,
/// `KBN_DUPLICATE_COLUMN` (FR-KBN-020); more than 50 `KBN_TOO_MANY_COLUMNS` (FR-KBN-024). By plain
/// reads: the foreign key of the columns holds each tag until the commit.
async fn tag_columns<B, P>(
    tx: &mut B::Tx<'_>,
    repositories: &P,
    name: &ProjectName,
    given: &[String],
) -> Result<Vec<TagId>, OpError>
where
    B: IDataBackend,
    P: IProjectRepositories<B>,
{
    // Each tag costs a read, and so many are refused whatever they name.
    if given.len() > MAX_TAG_COLUMNS {
        return Err(entity_refusal(EntityError::BoardTooManyTagColumns).into());
    }
    let mut tags = Vec::with_capacity(given.len());
    for text in given {
        tags.push(
            designators::tag::<B, P>(Some(&mut *tx), repositories, name, text)
                .await?
                .id,
        );
    }
    Ok(check_tag_columns(tags).map_err(entity_refusal)?)
}

/// The position of a card move (FR-KBN-026): the neighbour's raw `wiid` and the side. The
/// neighbour is not checked here: one that names no card of the target column when the move
/// is applied sends the card to the bottom (web-api.md, Board column pages).
type CardPosition = (u32, Place);

/// The side `place` names, when it is given: a text other than `before` or `after` is `MALFORMED`
/// on `place`, citing `requirement`.
fn side(place: Option<&str>, requirement: &'static str, fields: &mut Fields) -> Option<Place> {
    match place? {
        "before" => Some(Place::Before),
        "after" => Some(Place::After),
        _ => {
            fields.refuse("place", FieldCode::Malformed, requirement);
            None
        }
    }
}

/// Validates the optional `anchor` and `place` of a card move, given together or not at all
/// (FR-KBN-026; web-api.md, Board column pages): one without the other refuses the missing one
/// with `REQUIRED`, an `anchor` that is no number and a `place` other than `before` or `after` are
/// `MALFORMED`. Refusals are recorded in `fields`; returns the position when both are valid.
fn card_position(
    anchor: Option<&str>,
    place: Option<&str>,
    fields: &mut Fields,
) -> Option<CardPosition> {
    let side = side(place, "FR-KBN-026", fields);
    let anchor = if place.is_some() {
        fields.required_number("anchor", anchor, "FR-KBN-026")
    } else {
        let anchor = trimmed(anchor);
        if anchor.is_some() {
            fields.refuse("place", FieldCode::Required, "FR-KBN-026");
        }
        fields.number("anchor", anchor, "FR-KBN-026")
    };
    anchor.zip(side)
}

/// The order of a column's cards after a positioned move (FR-KBN-026;
/// data-integrity-and-concurrency.md, Board card maintenance): `order` without `moved`, with
/// `moved` inserted immediately before or after the neighbour when the neighbour is in it,
/// otherwise at the end.
fn place_card(
    order: &[WorkItemId],
    moved: WorkItemId,
    (anchor, place): CardPosition,
) -> Vec<WorkItemId> {
    let mut placed: Vec<WorkItemId> = order.iter().copied().filter(|w| *w != moved).collect();
    let at = placed
        .iter()
        .position(|w| w.get() == anchor)
        .map_or(placed.len(), |i| match place {
            Place::Before => i,
            Place::After => i + 1,
        });
    placed.insert(at, moved);
    placed
}

/// The card filter of `column`: its cards, every Work Item (the card order is that of the
/// unfiltered column, BR-KBN-006).
const fn column_filter(column: BoardColumnId) -> BoardCardFilter {
    BoardCardFilter {
        column: Some(column),
        wiid: None,
    }
}

/// The tag columns of `board` by tag.
fn tag_column_ids(board: &Board) -> BTreeMap<TagId, BoardColumnId> {
    board
        .columns()
        .iter()
        .filter_map(|c| c.kind.tag_id().map(|tag| (tag, c.id)))
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Reads
// ---------------------------------------------------------------------------------------------

/// The most boards the switcher lists (FR-KBN-054).
const SWITCHER_BOARDS: usize = 200;
/// The number of boards beyond which the switcher shows the recent boards (FR-KBN-058).
const RECENT_THRESHOLD: usize = 10;

/// `wip_exceeded`: `count` greater than `limit`; `false` without a limit (FR-KBN-037).
fn wip_exceeded(count: u32, limit: Option<WipLimit>) -> bool {
    limit.is_some_and(|limit| count > u32::from(limit.get()))
}

/// Whether a Work Item may be created from a column of kind `kind` (FR-KBN-042): not from
/// `closed`, because a Work Item is created open.
const fn takes_new_items(kind: BoardColumnKind) -> bool {
    !matches!(kind, BoardColumnKind::Closed)
}

/// The tag columns of `boards` that have a WIP limit, whose unfiltered count the summaries
/// need (FR-KBN-037, W22).
fn limited_columns(boards: &[Board]) -> Vec<BoardColumnId> {
    boards
        .iter()
        .flat_map(|b| {
            b.columns()
                .iter()
                .filter(|c| c.wip_limit().is_some())
                .map(|c| c.id)
        })
        .collect()
}

/// The [`BoardSummary`] of `board`, its tag columns' tags taken from `tags` and the unfiltered
/// counts of its limited columns from `counts` (FR-KBN-027, FR-KBN-037).
fn summary(
    board: Board,
    tags: &BTreeMap<TagId, Option<Tag>>,
    counts: &BTreeMap<BoardColumnId, u32>,
) -> BoardSummary {
    let columns = board
        .columns()
        .iter()
        .map(|c| column_summary(c, tags, counts))
        .collect();
    BoardSummary {
        id: board.id,
        name: board.name,
        columns,
    }
}

/// The [`BoardColumnSummary`] of `column` (FR-KBN-027, FR-KBN-030, FR-KBN-037).
fn column_summary(
    column: &BoardColumn,
    tags: &BTreeMap<TagId, Option<Tag>>,
    counts: &BTreeMap<BoardColumnId, u32>,
) -> BoardColumnSummary {
    let count = counts.get(&column.id).copied().unwrap_or(0);
    BoardColumnSummary {
        id: column.id,
        kind: column.kind,
        tag: column
            .kind
            .tag_id()
            .and_then(|t| tags.get(&t).cloned().flatten()),
        wip_limit: column.wip_limit(),
        wip_exceeded: wip_exceeded(count, column.wip_limit()),
    }
}

/// `tags`, every tag of the project, as the choices of the tag columns of a board whose columns
/// are `columns`: a tag that defines one of them is not offered (FR-KBN-020, FR-KBN-066).
fn tag_options(tags: Vec<Tag>, columns: &[BoardColumnSummary]) -> BoardTagOptions {
    let used: BTreeSet<TagId> = columns.iter().filter_map(|c| c.kind.tag_id()).collect();
    let tags: Vec<BoardTagOption> = tags
        .into_iter()
        .map(|tag| BoardTagOption {
            offered: !used.contains(&tag.id),
            tag,
        })
        .collect();
    BoardTagOptions {
        any_offered: tags.iter().any(|option| option.offered),
        tags,
    }
}

/// The board switcher of `boards`, every board of the project (FR-KBN-053, FR-KBN-054,
/// FR-KBN-058): ordered by `name` after `str::to_lowercase`, ties by id; the first 200 of those
/// that [`LabelSearch`] finds for `q`, when given, `more` when others match; the
/// `recent` ids that still name a board, in the given order, at most 4, only without a search and
/// when the project has more than 10 boards. A `q` empty after trimming is no search (FR-PLT-006).
fn switcher(boards: Vec<BoardRef>, recent: &[u16], q: Option<&str>) -> BoardSwitcher {
    let total = boards.len();
    let mut ordered: Vec<(String, BoardRef)> = boards
        .into_iter()
        .map(|b| (b.name.as_str().to_lowercase(), b))
        .collect();
    ordered.sort_by(|(a, x), (b, y)| a.cmp(b).then(x.id.cmp(&y.id)));
    let search = LabelSearch::new(q);
    let mut recent_refs = Vec::new();
    if trimmed(q).is_none() && total > RECENT_THRESHOLD {
        for id in recent {
            if recent_refs.len() == RECENT_BOARDS {
                break;
            }
            if recent_refs.iter().any(|r: &BoardRef| r.id.get() == *id) {
                continue;
            }
            if let Some((_, board)) = ordered.iter().find(|(_, b)| b.id.get() == *id) {
                recent_refs.push(board.clone());
            }
        }
    }
    let mut matching = ordered
        .into_iter()
        .map(|(_, b)| b)
        .filter(|b| search.finds(b.name.as_str()));
    let listed: Vec<BoardRef> = matching.by_ref().take(SWITCHER_BOARDS).collect();
    let more = matching.next().is_some();
    BoardSwitcher {
        boards: listed,
        more,
        recent: recent_refs,
    }
}

/// `boards`, every board of the project, as the switcher lists them, by id and name.
fn board_refs(boards: Vec<Board>) -> Vec<BoardRef> {
    boards
        .into_iter()
        .map(|b| BoardRef {
            id: b.id,
            name: b.name,
        })
        .collect()
}

impl<B, D, C, R, P> BoardService<B, D, C, R, P>
where
    B: IDataBackend,
    D: IDataSource<B>,
    C: IClock,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    /// The [`BoardSummary`] of the board `id`, after the check of `need`, with the project's name.
    async fn summary(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
        need: Need,
    ) -> Result<(ProjectName, BoardSummary), BusinessError> {
        let grant = self.deps.check_read(caller, project, need).await?;
        let name = grant.project.name().clone();
        let board =
            boards::get::<B, P::Boards>(self.deps.project.boards(), None, &name, &BoardId::new(id))
                .await
                .map_err(from_op)?
                .ok_or_else(board_not_found)?;
        let summary = self
            .summaries(&name, vec![board])
            .await?
            .pop()
            .ok_or_else(|| internal("a board summary is missing"))?;
        Ok((name, summary))
    }

    /// Every tag of the project `name`, by a plain read after the read permission check.
    async fn all_tags(&self, name: &ProjectName) -> Result<Vec<Tag>, BusinessError> {
        tags::list_all::<B, P::Tags>(self.deps.project.tags(), None, name, &TagFilter {})
            .await
            .map_err(from_op)
    }

    /// The [`BoardSummary`] of each of `boards`: the tag of each tag column read by id, each
    /// tag once, and the unfiltered count of each tag column with a WIP limit, with plain reads
    /// after the read permission check (FR-KBN-027, FR-KBN-037).
    async fn summaries(
        &self,
        name: &ProjectName,
        boards: Vec<Board>,
    ) -> Result<Vec<BoardSummary>, BusinessError> {
        let mut cache: BTreeMap<TagId, Option<Tag>> = BTreeMap::new();
        let wanted: BTreeSet<TagId> = boards
            .iter()
            .flat_map(|b| b.columns().iter().filter_map(|c| c.kind.tag_id()))
            .collect();
        for tag in wanted {
            if let std::collections::btree_map::Entry::Vacant(slot) = cache.entry(tag) {
                let row = tags::get::<B, P::Tags>(self.deps.project.tags(), None, name, &tag)
                    .await
                    .map_err(from_op)?;
                slot.insert(row);
            }
        }
        let limited = limited_columns(&boards);
        let counts = calls::count_by_column::<B, P::BoardCards>(
            self.deps.project.board_cards(),
            None,
            name,
            &limited,
            None,
        )
        .await
        .map_err(from_op)?;
        Ok(boards
            .into_iter()
            .map(|board| summary(board, &cache, &counts))
            .collect())
    }
}

/// What a card shows besides its Work Item, for one request: what a list row shows, and the
/// project's Releases by id (FR-KBN-040, FR-PLT-005).
struct CardContext {
    row: RowContext,
    releases: BTreeMap<ReleaseId, ReleaseOption>,
}

impl CardContext {
    /// The context of one request: the project's Sprints and Releases read once, in `tx`
    /// (business-outputs.md Board read, card page read), and the business clock's date.
    async fn read<B, P>(
        tx: &mut B::Tx<'_>,
        repositories: &P,
        name: &ProjectName,
        today: UtcDate,
    ) -> Result<Self, OpError>
    where
        B: IDataBackend,
        P: IProjectRepositories<B>,
    {
        let row = RowContext::read::<B, P>(&mut *tx, repositories, name, today).await?;
        let releases = releases::list_all::<B, P::Releases>(
            repositories.releases(),
            Some(&mut *tx),
            name,
            &ReleaseFilter {},
        )
        .await?
        .into_iter()
        .map(|r| {
            (
                r.id,
                ReleaseOption {
                    id: r.id,
                    name: r.name().clone(),
                },
            )
        })
        .collect();
        Ok(Self { row, releases })
    }
}

/// The [`BoardCardView`] of each of `items`, in their order, read in `tx` with three statements
/// whatever their number (business-outputs.md Board read, card page read): their child progress,
/// their tags and their open blocker counts; then one primary-key read of `users` per assignee
/// not yet in `users`, the names already read for the request (FR-KBN-040).
async fn card_views<B, R, P>(
    tx: &mut B::Tx<'_>,
    (central, repositories): (&R, &P),
    (users, context): (&mut BTreeMap<UserId, CardAssignee>, &CardContext),
    name: &ProjectName,
    items: Vec<WorkItem>,
) -> Result<Vec<BoardCardView>, OpError>
where
    B: IDataBackend,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    let wiids: Vec<WorkItemId> = items.iter().map(|item| item.id).collect();
    let children = calls::child_progress::<B, P::WorkItems>(
        repositories.work_items(),
        Some(&mut *tx),
        name,
        &wiids,
    )
    .await?;
    let rows = rows::read::<B, R, P>(
        &mut *tx,
        (central, repositories),
        (users, &context.row),
        name,
        items,
    )
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| BoardCardView {
            assignee: row.assignee,
            assignee_has_photo: row.assignee_has_photo,
            tags: row.tags,
            sprint: row.sprint,
            release: row
                .item
                .release()
                .and_then(|r| context.releases.get(&r).cloned()),
            overdue: row.overdue,
            open_blockers: row.open_blockers,
            children: children.get(&row.item.id).copied(),
            item: row.item,
        })
        .collect())
}

/// The card page `request` of `column` under `query`, whose cards number `total`, read in `tx`:
/// one statement for the cards with their Work Items, and those of [`card_views`].
async fn card_page<B, R, P>(
    tx: &mut B::Tx<'_>,
    (central, repositories): (&R, &P),
    (users, context): (&mut BTreeMap<UserId, CardAssignee>, &CardContext),
    name: &ProjectName,
    (column, query): (BoardColumnId, &WorkItemQuery),
    request: &PageRequest,
    total: u32,
) -> Result<ResultPage<BoardCardView>, OpError>
where
    B: IDataBackend,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    let page = calls::card_page::<B, P::BoardCards>(
        repositories.board_cards(),
        Some(&mut *tx),
        name,
        (column, query),
        request.offset,
        request.limit,
    )
    .await?;
    let items = card_views::<B, R, P>(
        &mut *tx,
        (central, repositories),
        (users, context),
        name,
        page.into_iter().map(|(_, item)| item).collect(),
    )
    .await?;
    Ok(ResultPage {
        items,
        total,
        limit: request.limit,
        offset: request.offset,
        // Cards have one order.
        order: None,
    })
}

/// The board read of `id` in `tx`, every statement on its one connection: the permission check,
/// the board with its columns, the filter (refusal steps 1–6, view `Board`), the project's
/// Sprints and Releases, every column's count under the filter in one statement, each tag
/// column's tag, each column's first card page (four statements each), and the switcher's board
/// scan. The statement count depends on the number of columns, never on the number of cards
/// (business-outputs.md Board read; NFR-PERF-003).
async fn board_in_tx<B, C, R, P>(
    tx: &mut B::Tx<'_>,
    (central, clock, repositories): (&R, &C, &P),
    caller: &Caller,
    name: &ProjectName,
    id: BoardId,
    input: &BoardReadInput,
) -> Result<BoardView, OpError>
where
    B: IDataBackend,
    C: IClock,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    let grant =
        check_read_in::<B, R, C>(&mut *tx, central, clock, caller, name, Need::Read).await?;
    let board = boards::get::<B, P::Boards>(repositories.boards(), Some(&mut *tx), name, &id)
        .await?
        .ok_or_else(board_not_found)?;
    // FR-VIEW-036…045: the filter, after the read permission check.
    let parsed = filter::parse(
        &input.filter,
        FilterView::Board,
        FilterMode::Request,
        caller,
    )?;
    let resolved = filter::resolve::<B, R, P>(
        Some(&mut *tx),
        (central, repositories),
        name,
        caller.user(),
        parsed,
    )
    .await?;
    let context = CardContext::read::<B, P>(&mut *tx, repositories, name, clock.today()).await?;
    let column_ids: Vec<BoardColumnId> = board.columns().iter().map(|c| c.id).collect();
    let query = (!resolved.query.is_empty()).then_some(&resolved.query);
    let counts = calls::count_by_column::<B, P::BoardCards>(
        repositories.board_cards(),
        Some(&mut *tx),
        name,
        &column_ids,
        query,
    )
    .await?;
    let can_write = grant.permission.allows(Need::Write);
    let can_configure = grant.permission.allows(Need::OwnerWrite);
    let mut users = BTreeMap::new();
    let request = PageRequest {
        offset: 0,
        limit: DEFAULT_LIMIT,
        order: planner_data::page::Order::Asc,
    };
    let mut columns = Vec::with_capacity(board.columns().len());
    for column in board.columns() {
        let tag = match column.kind.tag_id() {
            Some(tag) => {
                tags::get::<B, P::Tags>(repositories.tags(), Some(&mut *tx), name, &tag).await?
            }
            None => None,
        };
        let count = counts.get(&column.id).copied().unwrap_or(0);
        let cards = card_page::<B, R, P>(
            &mut *tx,
            (central, repositories),
            (&mut users, &context),
            name,
            (column.id, &resolved.query),
            &request,
            count,
        )
        .await?;
        columns.push(BoardColumnView {
            id: column.id,
            kind: column.kind,
            tag,
            count,
            wip_limit: column.wip_limit(),
            wip_exceeded: wip_exceeded(count, column.wip_limit()),
            can_create: can_write && takes_new_items(column.kind),
            can_configure: can_configure && column.kind.tag_id().is_some(),
            cards,
        });
    }
    let refs = board_refs(
        boards::list_all::<B, P::Boards>(
            repositories.boards(),
            Some(&mut *tx),
            name,
            &BoardFilter {},
        )
        .await?,
    );
    Ok(BoardView {
        id: board.id,
        name: board.name,
        columns,
        can_move: can_write,
        filter: resolved.applied,
        switcher: switcher(refs, &input.recent, None),
    })
}

/// The card page `request` of `column` of board `id` in `tx`, every statement on its one
/// connection (business-outputs.md Board read), under the filter, with the column's count as its
/// total (FR-KBN-034, FR-KBN-035, FR-KBN-050).
async fn column_cards_in_tx<B, C, R, P>(
    tx: &mut B::Tx<'_>,
    (central, clock, repositories): (&R, &C, &P),
    caller: &Caller,
    name: &ProjectName,
    (id, column): (BoardId, BoardColumnId),
    (input, request): (&CardPageInput, &PageRequest),
) -> Result<ColumnCardsView, OpError>
where
    B: IDataBackend,
    C: IClock,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    let grant =
        check_read_in::<B, R, C>(&mut *tx, central, clock, caller, name, Need::Read).await?;
    let board = boards::get::<B, P::Boards>(repositories.boards(), Some(&mut *tx), name, &id)
        .await?
        .ok_or_else(board_not_found)?;
    column_kind(&board, column)?;
    let parsed = filter::parse(
        &input.filter,
        FilterView::Board,
        FilterMode::Request,
        caller,
    )?;
    let resolved = filter::resolve::<B, R, P>(
        Some(&mut *tx),
        (central, repositories),
        name,
        caller.user(),
        parsed,
    )
    .await?;
    let context = CardContext::read::<B, P>(&mut *tx, repositories, name, clock.today()).await?;
    let counts = calls::count_by_column::<B, P::BoardCards>(
        repositories.board_cards(),
        Some(&mut *tx),
        name,
        &[column],
        (!resolved.query.is_empty()).then_some(&resolved.query),
    )
    .await?;
    let page = card_page::<B, R, P>(
        &mut *tx,
        (central, repositories),
        (&mut BTreeMap::new(), &context),
        name,
        (column, &resolved.query),
        request,
        counts.get(&column).copied().unwrap_or(0),
    )
    .await?;
    Ok(ColumnCardsView {
        page,
        filter: resolved.applied,
        can_move: grant.permission.allows(Need::Write),
    })
}

/// Where the cards of `wiid` are on board `id` in `tx`, every statement on its one connection:
/// the board, the filter, the counts of its columns in one statement, the cards of the Work Item,
/// and, for each column of the board that holds it (nearly always one), one statement that tells
/// whether the filter keeps the card and which card comes before it; then, when a column shows
/// it, what a card page of one card costs. No statement depends on the number of cards read.
async fn card_places_in_tx<B, C, R, P>(
    tx: &mut B::Tx<'_>,
    (central, clock, repositories): (&R, &C, &P),
    caller: &Caller,
    name: &ProjectName,
    (id, wiid): (BoardId, WorkItemId),
    input: &FilterInput,
) -> Result<CardPlacesView, OpError>
where
    B: IDataBackend,
    C: IClock,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    let grant =
        check_read_in::<B, R, C>(&mut *tx, central, clock, caller, name, Need::Read).await?;
    let board = boards::get::<B, P::Boards>(repositories.boards(), Some(&mut *tx), name, &id)
        .await?
        .ok_or_else(board_not_found)?;
    let parsed = filter::parse(input, FilterView::Board, FilterMode::Request, caller)?;
    let resolved = filter::resolve::<B, R, P>(
        Some(&mut *tx),
        (central, repositories),
        name,
        caller.user(),
        parsed,
    )
    .await?;
    let column_ids: Vec<BoardColumnId> = board.columns().iter().map(|c| c.id).collect();
    let counts = calls::count_by_column::<B, P::BoardCards>(
        repositories.board_cards(),
        Some(&mut *tx),
        name,
        &column_ids,
        (!resolved.query.is_empty()).then_some(&resolved.query),
    )
    .await?;
    let cards = board_cards::list_all::<B, P::BoardCards>(
        repositories.board_cards(),
        Some(&mut *tx),
        name,
        &BoardCardFilter {
            column: None,
            wiid: Some(wiid),
        },
    )
    .await?;
    // BR-KBN-004: a Work Item of the project has a card on every board, this one included.
    if cards.is_empty() {
        return Err(work_item_not_found().into());
    }
    let mut item = None;
    let mut columns = Vec::with_capacity(board.columns().len());
    for column in board.columns() {
        let mut place = None;
        if let Some(card) = cards.iter().find(|c| c.column() == column.id) {
            // The card itself, unless the filter leaves it out, and the one before it.
            let mut nearest = calls::cards_up_to::<B, P::BoardCards>(
                repositories.board_cards(),
                Some(&mut *tx),
                name,
                card,
                &resolved.query,
                2,
            )
            .await?
            .into_iter();
            if let Some((_, first)) = nearest.next().filter(|(c, _)| c.wiid() == wiid) {
                item = Some(first);
                place = Some(CardPlace {
                    after: nearest.next().map(|(c, _)| c.wiid()),
                });
            }
        }
        let count = counts.get(&column.id).copied().unwrap_or(0);
        columns.push(CardColumnView {
            id: column.id,
            kind: column.kind,
            count,
            wip_limit: column.wip_limit(),
            wip_exceeded: wip_exceeded(count, column.wip_limit()),
            place,
        });
    }
    let card = match item {
        Some(item) => {
            let context =
                CardContext::read::<B, P>(&mut *tx, repositories, name, clock.today()).await?;
            card_views::<B, R, P>(
                &mut *tx,
                (central, repositories),
                (&mut BTreeMap::new(), &context),
                name,
                vec![item],
            )
            .await?
            .pop()
        }
        None => None,
    };
    Ok(CardPlacesView {
        columns,
        card,
        filter: resolved.applied,
        can_move: grant.permission.allows(Need::Write),
    })
}

/// The remembered board `id` in `tx`: `None` when it is not a board of the project; otherwise
/// the board with `filter` resolved in mode `Remembered` (FR-KBN-061, FR-KBN-063).
async fn remembered_in_tx<B, C, R, P>(
    tx: &mut B::Tx<'_>,
    (central, clock, repositories): (&R, &C, &P),
    caller: &Caller,
    name: &ProjectName,
    id: BoardId,
    input: &FilterInput,
) -> Result<Option<RememberedBoard>, OpError>
where
    B: IDataBackend,
    C: IClock,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    check_read_in::<B, R, C>(&mut *tx, central, clock, caller, name, Need::Read).await?;
    let exists =
        boards::exists::<B, P::Boards>(repositories.boards(), Some(&mut *tx), name, &id).await?;
    if !exists {
        return Ok(None);
    }
    let parsed = filter::parse(input, FilterView::Board, FilterMode::Remembered, caller)?;
    let resolved = filter::resolve::<B, R, P>(
        Some(&mut *tx),
        (central, repositories),
        name,
        caller.user(),
        parsed,
    )
    .await?;
    Ok(Some(RememberedBoard {
        board: id,
        filter: resolved.applied,
    }))
}

// ---------------------------------------------------------------------------------------------
// Writes
// ---------------------------------------------------------------------------------------------

/// A board configuration change (FR-KBN-016).
#[derive(Debug)]
enum Configure {
    /// A new board with its name and its tag columns, in order, as given (FR-KBN-002, FR-KBN-003,
    /// FR-KBN-022).
    Create(Name200, Vec<String>),
    /// A rename and/or a new ordered set of tag columns (FR-KBN-003, FR-KBN-022, FR-KBN-023).
    Update {
        /// The board.
        id: BoardId,
        /// The new name.
        name: Option<Name200>,
        /// The new tag columns, in order, as given.
        tags: Option<Vec<String>>,
        /// The configuration the board must still have (FR-KBN-068); `None` only when nothing
        /// is to change (FR-KBN-083).
        base: Option<Base>,
    },
    /// A column for the tag given after the last tag column (FR-KBN-048, FR-KBN-084).
    AddColumn(BoardId, String),
    /// The change of one tag column of a board (FR-KBN-070).
    Column(BoardId, ColumnChange),
    /// The deletion (FR-KBN-016).
    Delete(BoardId),
}

/// The change of one tag column, the others being kept (FR-KBN-070, FR-KBN-084).
#[derive(Debug)]
enum ColumnChange {
    /// The removal (FR-KBN-049).
    Remove(BoardColumnId),
    /// The move of a column beside its neighbour `anchor` (FR-KBN-047).
    Move {
        /// The column.
        column: BoardColumnId,
        /// The neighbour.
        anchor: BoardColumnId,
        /// The side of the neighbour.
        place: Place,
    },
}

/// The configuration a change starts from, as given (FR-KBN-068, FR-KBN-083).
#[derive(Debug)]
struct Base {
    /// The name.
    name: String,
    /// The tags of the tag columns, in order.
    tags: Vec<String>,
}

/// The configuration that `patch` started from. A change of the name or of the tag columns that
/// states none is refused with `REQUIRED` on `base`, on every interface (FR-KBN-083); one that
/// states half of it, on the member it lacks. A `base` given as `null` is refused whatever the change
/// (FR-PLT-038).
fn starting_configuration(patch: &BoardPatch, fields: &mut Fields) -> Option<Base> {
    let Some(Some(base)) = &patch.base else {
        if patch.base.is_some() || patch.name.is_some() || patch.tags.is_some() {
            fields.refuse("base", FieldCode::Required, "FR-KBN-083");
        }
        return None;
    };
    let name = fields.required("base.name", base.name.as_deref(), "FR-KBN-083");
    if base.tags.is_none() {
        fields.refuse("base.tags", FieldCode::Required, "FR-KBN-083");
    }
    name.zip(base.tags.as_ref()).map(|(name, tags)| Base {
        name: name.to_owned(),
        tags: tags.clone(),
    })
}

/// Whether `board` still has the configuration `base`: its name and its tag columns in order
/// (FR-KBN-068). Line breaks in the names are not compared, because a browser rewrites them when
/// it submits a form. A tag that the project no longer has defines no column of the board. Only a
/// tag given by its written form costs a read.
async fn is_unchanged<B, P>(
    tx: &mut B::Tx<'_>,
    repositories: &P,
    project: &ProjectName,
    board: &Board,
    base: &Base,
) -> Result<bool, OpError>
where
    B: IDataBackend,
    P: IProjectRepositories<B>,
{
    let name = |text: &str| text.replace(['\r', '\n'], "");
    let tags = board.tags();
    if name(board.name.as_str()) != name(&base.name) || tags.len() != base.tags.len() {
        return Ok(false);
    }
    for (given, tag) in base.tags.iter().zip(tags) {
        let stated =
            designators::tag_id::<B, P>(Some(&mut *tx), repositories, project, given).await?;
        if stated != Some(tag) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The tag columns of `board` after `change`, as the tag list of a configuration change. A
/// column no longer on the board is `NOT_FOUND` citing FR-KBN-070, whose text the WEBSITE shows
/// (FR-PLT-010).
fn tags_after(board: &Board, change: &ColumnChange) -> Result<Vec<TagId>, BusinessError> {
    let mut after = board.clone();
    let changed = match *change {
        ColumnChange::Remove(column) => after.remove_tag_column(column),
        ColumnChange::Move {
            column,
            anchor,
            place,
        } => after.move_tag_column(column, anchor, place),
    };
    match changed {
        Ok(_) => Ok(after.tags()),
        Err(EntityError::BoardColumnNotOnBoard(_)) => {
            Err(not_found("The column is no longer on the board.").with_requirement("FR-KBN-070"))
        }
        Err(error) => Err(entity_refusal(error)),
    }
}

/// The transaction of a board creation: the board (`KBN_NAME_TAKEN` from `uq_boards_name`),
/// its columns (a missing tag is `REFERENCE_NOT_FOUND` from `fk_board_columns_tag`), its cards
/// (FR-KBN-004…006, data-integrity-and-concurrency.md Board card maintenance) and `create`
/// `board`. The new row is held X by its insert.
async fn create_in_tx<B, P>(
    tx: &mut B::Tx<'_>,
    repositories: &P,
    name: &ProjectName,
    new: &NewBoard,
    audit: &mut AuditWriter,
) -> Result<Board, OpError>
where
    B: IDataBackend,
    P: IProjectRepositories<B>,
{
    let id = boards::create::<B, P::Boards>(repositories.boards(), &mut *tx, name, new).await?;
    for column in new.columns(id) {
        board_columns::create::<B, P::BoardColumns>(
            repositories.board_columns(),
            &mut *tx,
            name,
            &column,
        )
        .await?;
    }
    let board = boards::get::<B, P::Boards>(repositories.boards(), Some(&mut *tx), name, &id)
        .await?
        .ok_or_else(|| internal("a board created in the transaction is missing"))?;
    repositories
        .cards()
        .fill_board::<B>(&mut *tx, name, &board)
        .await?;
    audit.project(
        AuditAction::Create,
        ProjectAuditEntity::Board,
        u32::from(id.get()),
    );
    Ok(board)
}

/// The transaction of a board update under the X lock on the board (FR-KBN-024): the rename
/// (`KBN_NAME_TAKEN`); the tag columns no longer asked for removed, each followed by the Work
/// Items that newly qualify for `open`; the new ones created at the end, each filled with the
/// open Work Items carrying its tag; then the positions 1…n in the order asked for
/// (FR-KBN-023). One `modify` `board` entry when something changed.
async fn update_in_tx<B, P>(
    tx: &mut B::Tx<'_>,
    repositories: &P,
    name: &ProjectName,
    mut board: Board,
    new_name: Option<&Name200>,
    new_tags: Option<&[TagId]>,
    audit: &mut AuditWriter,
) -> Result<Board, OpError>
where
    B: IDataBackend,
    P: IProjectRepositories<B>,
{
    let before = board.clone();
    if let Some(new_name) = new_name
        && *new_name != board.name
    {
        board.name = new_name.clone();
        boards::update::<B, P::Boards>(repositories.boards(), &mut *tx, name, &board).await?;
    }
    if let Some(new_tags) = new_tags {
        let cards = repositories.cards();
        let current = tag_column_ids(&board);
        let wanted: BTreeSet<TagId> = new_tags.iter().copied().collect();
        let removed: BTreeSet<BoardColumnId> = current
            .iter()
            .filter(|(tag, _)| !wanted.contains(tag))
            .map(|(_, column)| *column)
            .collect();
        for column in removed {
            let snapshot = board.clone();
            board_columns::delete::<B, P::BoardColumns>(
                repositories.board_columns(),
                &mut *tx,
                name,
                &column,
            )
            .await?;
            cards
                .column_removed::<B>(&mut *tx, name, &snapshot, column)
                .await?;
            board.remove_tag_column(column).map_err(entity_refusal)?;
        }
        for tag in new_tags.iter().filter(|t| !current.contains_key(t)) {
            let end = tag_column_ids(&board).len();
            let (column, _) = board.add_tag_column(*tag, end).map_err(entity_refusal)?;
            let id = board_columns::create::<B, P::BoardColumns>(
                repositories.board_columns(),
                &mut *tx,
                name,
                &column,
            )
            .await?;
            cards
                .column_added::<B>(&mut *tx, name, &board, id, *tag)
                .await?;
        }
        // A current read (L7) of the rows already held X: no lock upgrade.
        board = calls::lock_board::<B, P::Boards>(
            repositories.boards(),
            &mut *tx,
            name,
            before.id,
            (LockMode::Exclusive, LockMode::Exclusive),
        )
        .await?
        .ok_or_else(|| internal("a board locked in the transaction is missing"))?;
        let by_tag = tag_column_ids(&board);
        let order: Vec<BoardColumnId> = new_tags
            .iter()
            .filter_map(|tag| by_tag.get(tag).copied())
            .collect();
        let moved = board.reorder_tag_columns(&order).map_err(entity_refusal)?;
        for column in &moved {
            board_columns::update::<B, P::BoardColumns>(
                repositories.board_columns(),
                &mut *tx,
                name,
                column,
            )
            .await?;
        }
    }
    audit.project_modify(
        ProjectAuditEntity::Board,
        u32::from(board.id.get()),
        changes::board(&before, &board),
    );
    Ok(board)
}

/// The board `id` with its columns, both locked X in one step (L3, FR-KBN-024); `NOT_FOUND`
/// when absent.
async fn lock_board<B, P>(
    tx: &mut B::Tx<'_>,
    repositories: &P,
    name: &ProjectName,
    id: BoardId,
) -> Result<Board, OpError>
where
    B: IDataBackend,
    P: IProjectRepositories<B>,
{
    calls::lock_board::<B, P::Boards>(
        repositories.boards(),
        tx,
        name,
        id,
        (LockMode::Exclusive, LockMode::Exclusive),
    )
    .await?
    .ok_or_else(|| board_not_found().into())
}

/// The transaction of a board configuration change: the permission check with the owner's
/// rights (FR-KBN-016, FR-KBN-023), X on the board before its columns are read (FR-KBN-024),
/// the change and its `board` entry. Returns the board, `None` after a deletion.
async fn configure_in_tx<B, C, R, P>(
    tx: &mut B::Tx<'_>,
    (central, clock, repositories): (&R, &C, &P),
    caller: &Caller,
    name: &ProjectName,
    change: &Configure,
) -> Result<Option<Board>, OpError>
where
    B: IDataBackend,
    C: IClock,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    check_write::<B, R, C>(&mut *tx, central, clock, caller, name, Need::OwnerWrite).await?;
    let mut audit = AuditWriter::for_caller(caller);
    let board = match change {
        Configure::Create(board_name, given) => {
            let tags = tag_columns::<B, P>(&mut *tx, repositories, name, given).await?;
            let new = NewBoard::new(board_name.clone(), tags).map_err(entity_refusal)?;
            Some(create_in_tx::<B, P>(&mut *tx, repositories, name, &new, &mut audit).await?)
        }
        Configure::Update {
            id,
            name: new_name,
            tags: new_tags,
            base,
        } => {
            let board = lock_board::<B, P>(&mut *tx, repositories, name, *id).await?;
            if let Some(base) = base
                && !is_unchanged::<B, P>(&mut *tx, repositories, name, &board, base).await?
            {
                return Err(conflict(
                    Code::KbnBoardChanged,
                    "FR-KBN-068",
                    "The board changed meanwhile: its name or its tag columns are no longer those \
                     that the change started from.",
                )
                .into());
            }
            let new_tags = match new_tags {
                None => None,
                Some(given) => {
                    Some(tag_columns::<B, P>(&mut *tx, repositories, name, given).await?)
                }
            };
            Some(
                update_in_tx::<B, P>(
                    &mut *tx,
                    repositories,
                    name,
                    board,
                    new_name.as_ref(),
                    new_tags.as_deref(),
                    &mut audit,
                )
                .await?,
            )
        }
        Configure::AddColumn(id, given) => {
            let board = lock_board::<B, P>(&mut *tx, repositories, name, *id).await?;
            let tag = designators::tag::<B, P>(Some(&mut *tx), repositories, name, given).await?;
            let mut tags = board.tags();
            // Refuses the column; it is not part of the board until it is stored.
            board
                .clone()
                .add_tag_column(tag.id, tags.len())
                .map_err(entity_refusal)?;
            tags.push(tag.id);
            Some(
                update_in_tx::<B, P>(
                    &mut *tx,
                    repositories,
                    name,
                    board,
                    None,
                    Some(&tags),
                    &mut audit,
                )
                .await?,
            )
        }
        Configure::Column(id, change) => {
            let board = lock_board::<B, P>(&mut *tx, repositories, name, *id).await?;
            let tags = tags_after(&board, change)?;
            Some(
                update_in_tx::<B, P>(
                    &mut *tx,
                    repositories,
                    name,
                    board,
                    None,
                    Some(&tags),
                    &mut audit,
                )
                .await?,
            )
        }
        Configure::Delete(id) => {
            lock_board::<B, P>(&mut *tx, repositories, name, *id).await?;
            // The foreign keys cascade the columns and their cards.
            boards::delete::<B, P::Boards>(repositories.boards(), &mut *tx, name, id).await?;
            audit.project(
                AuditAction::Delete,
                ProjectAuditEntity::Board,
                u32::from(id.get()),
            );
            None
        }
    };
    write_audit::<B, P, C>(&mut *tx, repositories, clock, name, audit).await?;
    Ok(board)
}

/// The transaction of a card move (UC-KBN-001; data-integrity-and-concurrency.md, Other
/// composite operations), locks in L3 order: S on every board and X on every column; S on the
/// Work Item's Sprint and Release and X on the Work Item; the source column, when `from` is
/// absent, inferred by an X locking read of the Work Item's cards on the board (FR-KBN-029,
/// FR-KBN-030), otherwise the card must be in `from` (a locking read, L7); a close or reopen
/// through the closing rules (FR-KBN-013, FR-KBN-014); S on the target column's tag and on the
/// range of its name; the Work Item's tag set locked X (L8); the clock read (L9); the tag changes
/// of FR-KBN-008…012 and the removal of the other tags of the target tag's name (only those,
/// FR-KBN-019); the cards synced, the Work Item entering `to` at its bottom
/// (FR-KBN-021); with a position, the card then placed in `to` and that column renumbered
/// `1…n` (FR-KBN-026); one `modify` `workitem` entry with `tags`, `closeddt` when it changed and
/// `board_column` (FR-AUD-021). A move to the column the card is in changes nothing. Returns
/// the moved card's Work Item read last, in the transaction (FR-KBN-028).
#[expect(
    clippy::too_many_lines,
    reason = "the move's steps in their L3 lock order, in one transaction (data-integrity-and-\
              concurrency.md, Card move)"
)]
async fn move_in_tx<B, C, R, P>(
    tx: &mut B::Tx<'_>,
    (central, clock, repositories): (&R, &C, &P),
    caller: &Caller,
    name: &ProjectName,
    board_id: BoardId,
    (wiid, from, to): (WorkItemId, Option<BoardColumnId>, BoardColumnId),
    position: Option<CardPosition>,
) -> Result<WorkItemDetail, OpError>
where
    B: IDataBackend,
    C: IClock,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    let grant = check_write::<B, R, C>(&mut *tx, central, clock, caller, name, Need::Write).await?;
    let all_boards = repositories
        .cards()
        .lock_boards::<B>(&mut *tx, name)
        .await?;
    let board = all_boards
        .iter()
        .find(|b| b.id == board_id)
        .ok_or_else(board_not_found)?;
    // A column removed since the board was read: the requirement tells it from a missing board or
    // Work Item, so the WEBSITE names the column (FR-PLT-010).
    let gone = |error: BusinessError| error.with_requirement("UC-KBN-001");
    if let Some(from) = from {
        column_kind(board, from).map_err(gone)?;
    }
    let to_kind = column_kind(board, to).map_err(gone)?;
    let mut assigned =
        lock_assigned::<B, P>(&mut *tx, repositories, name, wiid, None, None).await?;
    let from = match from {
        Some(from) => {
            // X: the sync deletes this card when the Work Item leaves `from` (no S then X, L3).
            let in_from = board_cards::get_locked::<B, P::BoardCards>(
                repositories.board_cards(),
                &mut *tx,
                name,
                &BoardCardKey { column: from, wiid },
                LockMode::Exclusive,
            )
            .await?
            .is_some();
            if !in_from {
                // FR-KBN-031, W19: the card is not in the named source column; nothing changes.
                return Err(BusinessError::validation(
                    "The card is not in the source column.",
                    vec![
                        FieldError::new("from", FieldCode::NotInColumn, "FR-KBN-031")
                            .with_work_items([wiid.get()]),
                    ],
                )
                .into());
            }
            from
        }
        None => infer_source::<B, P>(&mut *tx, repositories, name, board, wiid).await?,
    };
    let from_kind = column_kind(board, from)?;
    if from == to {
        // No-op (web-api.md No-op requests): nothing changes, no audit entry.
        return work_item_detail::read::<B, R, P>(
            Some(tx),
            (central, repositories),
            name,
            assigned.item,
            &grant.permission,
        )
        .await;
    }
    let before = assigned.item.clone();
    // FR-KBN-013, FR-KBN-014: the state change and its closing rules decide first.
    let mut closed_at = None;
    if to_kind == BoardColumnKind::Closed {
        closed_at = Some(
            close_locked::<B, P, C>(&mut *tx, repositories, name, &mut assigned.item, clock)
                .await?,
        );
    }
    if from_kind == BoardColumnKind::Closed {
        reopen_locked::<B, P>(&mut *tx, repositories, name, &mut assigned).await?;
    }
    // S on the target column's tag, then on the range of its name (L3: `tags` before
    // `work_item_tags`).
    let applied = match to_kind {
        BoardColumnKind::Tag(tag) => {
            let row = tags::get_locked::<B, P::Tags>(
                repositories.tags(),
                &mut *tx,
                name,
                &tag,
                LockMode::Shared,
            )
            .await?
            .ok_or_else(|| internal("a board column names a tag that does not exist"))?;
            tag_names::lock_applied::<B, P>(&mut *tx, repositories, name, &[row]).await?
        }
        BoardColumnKind::Open | BoardColumnKind::Closed => AppliedTags::default(),
    };
    // FR-KBN-008…012, FR-KBN-019: the source column's tag is removed; the target column's is added,
    // unless the Work Item already carries it, and every other tag of its name is removed in
    // either case. L8: X on the Work Item's tag set.
    let left = from_kind.tag_id().into_iter().collect();
    let (tags_before, tags_after) =
        tag_names::change::<B, P>(&mut *tx, repositories, name, wiid, &applied, &left).await?;
    // L9: the one instant after the deciding locks; a close read it after its checks.
    let now = closed_at.unwrap_or_else(|| clock.now());
    let item = assigned.item;
    if matches!(to_kind, BoardColumnKind::Closed) || matches!(from_kind, BoardColumnKind::Closed) {
        work_items::update::<B, P::WorkItems>(repositories.work_items(), &mut *tx, name, &item)
            .await?;
    }
    repositories
        .cards()
        .sync_work_item::<B>(&mut *tx, name, &all_boards, &item)
        .await?;
    if let Some(position) = position {
        place_in_column::<B, P>(&mut *tx, repositories, name, (to, wiid), position).await?;
    }
    let mut audit = AuditWriter::for_caller(caller);
    audit.project_modify(
        ProjectAuditEntity::WorkItem,
        item.id.get(),
        WorkItemChanges::new()
            .fields(&before, &item)
            .tags(&tags_before, &tags_after)
            .board_column(board_id, from, to)
            .finish(),
    );
    audit
        .finish_at(now)?
        .write_project::<B, P::AuditLog>(&mut *tx, repositories.audit_log(), name)
        .await?;
    work_item_detail::read::<B, R, P>(
        Some(tx),
        (central, repositories),
        name,
        item,
        &grant.permission,
    )
    .await
}

/// The source column of a move that omits it (FR-KBN-029, FR-KBN-030; data-integrity-and-
/// concurrency.md, Card move without `from`): an X locking read of the Work Item's cards in the
/// columns of `board`, under the move's X on every column, so the set cannot change before the
/// commit. One column: the source. Two or more: `KBN_SOURCE_AMBIGUOUS` with those columns in
/// board order. None: `KBN_CARD_NOT_ON_BOARD`.
async fn infer_source<B, P>(
    tx: &mut B::Tx<'_>,
    repositories: &P,
    name: &ProjectName,
    board: &Board,
    wiid: WorkItemId,
) -> Result<BoardColumnId, OpError>
where
    B: IDataBackend,
    P: IProjectRepositories<B>,
{
    let columns: Vec<BoardColumnId> = board.columns().iter().map(|c| c.id).collect();
    let holding = calls::lock_columns_of_work_item::<B, P::BoardCards>(
        repositories.board_cards(),
        &mut *tx,
        name,
        wiid,
        &columns,
        LockMode::Exclusive,
    )
    .await?;
    match holding.as_slice() {
        [one] => Ok(*one),
        [] => Err(BusinessError::new(
            ErrorKind::Conflict,
            Code::KbnCardNotOnBoard,
            "The card is in no column of the board.",
        )
        .with_requirement("FR-KBN-030")
        .into()),
        _ => {
            let mut tag_rows = BTreeMap::new();
            for column in board.columns().iter().filter(|c| holding.contains(&c.id)) {
                if let Some(tag) = column.kind.tag_id() {
                    let row =
                        tags::get::<B, P::Tags>(repositories.tags(), Some(&mut *tx), name, &tag)
                            .await?;
                    tag_rows.insert(tag, row);
                }
            }
            let limited: Vec<BoardColumnId> = board
                .columns()
                .iter()
                .filter(|c| holding.contains(&c.id) && c.wip_limit().is_some())
                .map(|c| c.id)
                .collect();
            let counts = calls::count_by_column::<B, P::BoardCards>(
                repositories.board_cards(),
                Some(&mut *tx),
                name,
                &limited,
                None,
            )
            .await?;
            let summaries = board
                .columns()
                .iter()
                .filter(|c| holding.contains(&c.id))
                .map(|c| column_summary(c, &tag_rows, &counts))
                .collect();
            Err(BusinessError::new(
                ErrorKind::Conflict,
                Code::KbnSourceAmbiguous,
                "The card is in more than one column of the board; name the source column.",
            )
            .with_requirement("FR-KBN-030")
            .with_extension(ErrorExtension::Columns(summaries))
            .into())
        }
    }
}

/// The placement of a positioned move (FR-KBN-026; data-integrity-and-concurrency.md, Board
/// card maintenance), after the move's card maintenance and under the X lock on the column's
/// `board_columns` row the move holds (L3): an X locking read of the column's cards (L7) in
/// the order `(position, work_item_id)`; when the moved card is among them, it is placed at
/// the position (or at the end when the neighbour is not in the column, or is the card itself)
/// and the column is renumbered `1…n`. A card not in the column (BR-KBN-003) leaves it
/// untouched. No `board` entry: the move's `modify` `workitem` covers it (FR-AUD-014).
async fn place_in_column<B, P>(
    tx: &mut B::Tx<'_>,
    repositories: &P,
    name: &ProjectName,
    (column, wiid): (BoardColumnId, WorkItemId),
    position: CardPosition,
) -> Result<(), OpError>
where
    B: IDataBackend,
    P: IProjectRepositories<B>,
{
    let mut cards = board_cards::list_locked::<B, P::BoardCards>(
        repositories.board_cards(),
        &mut *tx,
        name,
        &column_filter(column),
        LockMode::Exclusive,
    )
    .await?;
    if !cards.iter().any(|c| c.wiid() == wiid) {
        return Ok(());
    }
    cards.sort_by_key(|c| (c.position(), c.wiid()));
    let order: Vec<WorkItemId> = cards.iter().map(BoardCard::wiid).collect();
    let order = place_card(&order, wiid, position);
    calls::renumber::<B, P::BoardCards>(repositories.board_cards(), &mut *tx, name, column, &order)
        .await?;
    Ok(())
}

/// An end of a column (FR-KBN-043).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum End {
    /// First in the column's order.
    Start,
    /// Last in the column's order.
    End,
}

/// A manual reordering of a column (FR-KBN-015).
#[derive(Debug, Clone)]
enum Reorder {
    /// A subset of the column's cards in their new relative order (FR-KBN-025), as given.
    Subset(Vec<u32>),
    /// One card, as given, to the start or the end of the column (FR-KBN-043).
    End(u32, End),
}

/// The reorder of a column whose cards are `current`, in card order, from `wiid` and `place`
/// (FR-KBN-025, FR-KBN-043; web-api.md, Board column pages): `wiid` without `place` refuses
/// `place` with `REQUIRED`, `place` without `wiid` refuses `wiid`, a `place` other than `start`
/// or `end` is `MALFORMED`, as a card that is no number is (FR-PLT-036); `wiid` and `place` with a
/// non-empty `wiids` are refused on `wiids`, the two forms being exclusive.
fn reorder_of(input: &ColumnOrderInput) -> Result<Reorder, BusinessError> {
    let mut fields = Fields::new();
    if input.wiid.is_none() && input.place.is_none() {
        let wiids = fields.numbers("wiid", &input.wiids, "FR-KBN-025");
        fields.finish()?;
        return Ok(Reorder::Subset(wiids));
    }
    if !input.wiids.is_empty() {
        fields.refuse("wiids", FieldCode::Malformed, "FR-KBN-043");
    }
    let end = match input.place.as_deref() {
        None => {
            fields.refuse("place", FieldCode::Required, "FR-KBN-043");
            None
        }
        Some("start") => Some(End::Start),
        Some("end") => Some(End::End),
        Some(_) => {
            fields.refuse("place", FieldCode::Malformed, "FR-KBN-043");
            None
        }
    };
    let wiid = fields.required_number("wiid", input.wiid.as_deref(), "FR-KBN-043");
    fields.finish()?;
    match (wiid, end) {
        (Some(wiid), Some(end)) => Ok(Reorder::End(wiid, end)),
        _ => Err(internal("reorder input accepted without a value")),
    }
}

/// The new order of a column whose cards are `current`, in card order, when the request names
/// `wiids` (FR-KBN-025): the named cards take, in the order given, the places those same cards
/// occupy, every other card keeps its place; `None` when it names no card. A named `wiid` not
/// in the column is `NOT_IN_COLUMN`, a card named twice `REPEATED` (one `VALIDATION_FAILED`).
fn subset_order(
    current: &[WorkItemId],
    wiids: &[u32],
) -> Result<Option<Vec<WorkItemId>>, BusinessError> {
    let present: BTreeSet<WorkItemId> = current.iter().copied().collect();
    let mut named = Vec::with_capacity(wiids.len());
    // FR-KBN-025: every named `wiid` not in the column (listed there only, repeated or not) and
    // every card of the column named more than once, as given (web-api.md Errors).
    let (mut repeated, mut outside) = (BTreeSet::new(), BTreeSet::new());
    for raw in wiids {
        match WorkItemId::new(*raw) {
            Ok(wiid) if present.contains(&wiid) => {
                if named.contains(&wiid) {
                    repeated.insert(*raw);
                } else {
                    named.push(wiid);
                }
            }
            _ => {
                outside.insert(*raw);
            }
        }
    }
    let mut fields = Fields::new();
    if !outside.is_empty() {
        fields.push(
            FieldError::new("wiid", FieldCode::NotInColumn, "FR-KBN-025").with_work_items(outside),
        );
    }
    if !repeated.is_empty() {
        fields.push(
            FieldError::new("wiid", FieldCode::Repeated, "FR-KBN-025").with_duplicates(repeated),
        );
    }
    fields.finish()?;
    if named.is_empty() {
        return Ok(None);
    }
    let chosen: BTreeSet<WorkItemId> = named.iter().copied().collect();
    let mut next = named.into_iter();
    Ok(Some(
        current
            .iter()
            .map(|wiid| {
                if chosen.contains(wiid) {
                    next.next().unwrap_or(*wiid)
                } else {
                    *wiid
                }
            })
            .collect(),
    ))
}

/// The new order of a column whose cards are `current`, in card order, when the request moves
/// the card `raw` to `end` (FR-KBN-043): the card first or last, every other card keeping its
/// place relative to the others; `None` when it is already there. A card not in the column is
/// `NOT_IN_COLUMN`, naming it.
fn end_order(
    current: &[WorkItemId],
    raw: u32,
    end: End,
) -> Result<Option<Vec<WorkItemId>>, BusinessError> {
    let Some(wiid) = WorkItemId::new(raw).ok().filter(|w| current.contains(w)) else {
        return Err(BusinessError::validation(
            "The card is not in the column.",
            vec![
                FieldError::new("wiid", FieldCode::NotInColumn, "FR-KBN-043")
                    .with_work_items([raw]),
            ],
        ));
    };
    let already = match end {
        End::Start => current.first() == Some(&wiid),
        End::End => current.last() == Some(&wiid),
    };
    if already {
        return Ok(None);
    }
    let mut order: Vec<WorkItemId> = current.iter().copied().filter(|w| *w != wiid).collect();
    match end {
        End::Start => order.insert(0, wiid),
        End::End => order.push(wiid),
    }
    Ok(Some(order))
}

/// The transaction of a WIP limit change (FR-KBN-036, FR-KBN-039; web-api.md Board column
/// pages): the permission check with the owner's rights (FR-KBN-016), X on the board and its
/// columns (data-integrity-and-concurrency.md, Rule enforcement), `Board::set_wip_limit`
/// (`NOT_SETTABLE` on `open` and `closed`, `NOT_FOUND` for a column not on the board), the
/// column written and one `modify` `board` entry naming the column's tag; an unchanged limit
/// writes nothing. Returns the board.
async fn wip_limit_in_tx<B, C, R, P>(
    tx: &mut B::Tx<'_>,
    (central, clock, repositories): (&R, &C, &P),
    caller: &Caller,
    name: &ProjectName,
    (board_id, column): (BoardId, BoardColumnId),
    limit: Option<WipLimit>,
) -> Result<Board, OpError>
where
    B: IDataBackend,
    C: IClock,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    check_write::<B, R, C>(&mut *tx, central, clock, caller, name, Need::OwnerWrite).await?;
    let mut board = lock_board::<B, P>(&mut *tx, repositories, name, board_id).await?;
    let Some((changed, before)) = board.set_wip_limit(column, limit).map_err(entity_refusal)?
    else {
        return Ok(board);
    };
    board_columns::update::<B, P::BoardColumns>(
        repositories.board_columns(),
        &mut *tx,
        name,
        &changed,
    )
    .await?;
    let tag = changed
        .kind
        .tag_id()
        .ok_or_else(|| internal("a WIP limit was set on a column without a tag"))?;
    let mut audit = AuditWriter::for_caller(caller);
    audit.project_modify(
        ProjectAuditEntity::Board,
        u32::from(board_id.get()),
        changes::wip_limit(tag, before, changed.wip_limit()),
    );
    write_audit::<B, P, C>(&mut *tx, repositories, clock, name, audit).await?;
    Ok(board)
}

/// The WIP limit of a column `PATCH` (FR-KBN-036; web-api.md Board column pages): absent is
/// `REQUIRED`; `null` or a text empty after trimming clears it; otherwise the text of a number,
/// which must be a whole number (`MALFORMED`) from 1 to 65,535 (`OUT_OF_RANGE`, D33).
fn wip_limit_input(patch: &ColumnPatch) -> Result<Option<WipLimit>, BusinessError> {
    let refuse = |code| invalid_field("wip_limit", code, "FR-KBN-036");
    let Some(value) = &patch.wip_limit else {
        return Err(refuse(FieldCode::Required));
    };
    let Some(text) = value.as_deref().map(str::trim).filter(|t| !t.is_empty()) else {
        return Ok(None);
    };
    let in_range = |n: u16| {
        WipLimit::new(n)
            .map(Some)
            .map_err(|_| refuse(FieldCode::OutOfRange))
    };
    if let Ok(whole) = text.parse::<i128>() {
        return u16::try_from(whole)
            .map_err(|_| refuse(FieldCode::OutOfRange))
            .and_then(in_range);
    }
    // A JSON number written with a fraction or an exponent: whole (`5.0`, `1e3`) or not.
    match text.parse::<f64>() {
        Ok(number) if number.is_finite() && number.fract() == 0.0 => {
            if (1.0..=f64::from(u16::MAX)).contains(&number) {
                // Display writes a whole `f64` without a fraction (`5`, `1000`).
                format!("{number}")
                    .parse::<u16>()
                    .map_err(|_| refuse(FieldCode::OutOfRange))
                    .and_then(in_range)
            } else {
                Err(refuse(FieldCode::OutOfRange))
            }
        }
        _ => Err(refuse(FieldCode::Malformed)),
    }
}

/// The transaction of a column reorder (FR-KBN-015, FR-KBN-025; web-api.md, Board column
/// pages): S on the board and X on its columns in one step (L3), X on the column's cards; a named card that is not in the
/// column is `NOT_IN_COLUMN`, a card named twice `REPEATED` (one `VALIDATION_FAILED`); the
/// named cards take, in the order given, the places those same cards occupy in the card order
/// `(position, work_item_id)`, every other card keeps its place, and the column is renumbered
/// `1…n` in that order (database-schema.md, `board_cards.position` growth); `modify` `board`.
async fn reorder_in_tx<B, C, R, P>(
    tx: &mut B::Tx<'_>,
    (central, clock, repositories): (&R, &C, &P),
    caller: &Caller,
    name: &ProjectName,
    (board_id, column): (BoardId, BoardColumnId),
    reorder: &Reorder,
) -> Result<(), OpError>
where
    B: IDataBackend,
    C: IClock,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    check_write::<B, R, C>(&mut *tx, central, clock, caller, name, Need::Write).await?;
    let board = calls::lock_board::<B, P::Boards>(
        repositories.boards(),
        &mut *tx,
        name,
        board_id,
        (LockMode::Shared, LockMode::Exclusive),
    )
    .await?
    .ok_or_else(board_not_found)?;
    // As in a card move: the requirement tells the column from the board.
    column_kind(&board, column).map_err(|error| error.with_requirement("FR-KBN-025"))?;
    let mut cards = board_cards::list_locked::<B, P::BoardCards>(
        repositories.board_cards(),
        &mut *tx,
        name,
        &column_filter(column),
        LockMode::Exclusive,
    )
    .await?;
    cards.sort_by_key(|c| (c.position(), c.wiid()));
    let current: Vec<WorkItemId> = cards.iter().map(BoardCard::wiid).collect();
    let order = match reorder {
        Reorder::Subset(wiids) => subset_order(&current, wiids)?,
        Reorder::End(raw, end) => end_order(&current, *raw, *end)?,
    };
    // A request that names no card, or a card already at that end, changes nothing and is not
    // audited (FR-KBN-025, FR-KBN-043).
    let Some(order) = order else {
        return Ok(());
    };
    calls::renumber::<B, P::BoardCards>(repositories.board_cards(), &mut *tx, name, column, &order)
        .await?;
    let mut audit = AuditWriter::for_caller(caller);
    audit.project_modify(
        ProjectAuditEntity::Board,
        u32::from(board_id.get()),
        changes::card_order(column),
    );
    write_audit::<B, P, C>(&mut *tx, repositories, clock, name, audit).await
}

impl<B, D, C, R, P> BoardService<B, D, C, R, P>
where
    B: IDataBackend,
    D: IDataSource<B>,
    C: IClock,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    /// The [`BoardSummary`] of a board just written, its tags read after the commit with plain
    /// reads (FR-KBN-027).
    async fn summary_after_write(
        &self,
        project: &str,
        board: Board,
    ) -> Result<BoardSummary, BusinessError> {
        let name = project_path(project)?;
        self.summaries(&name, vec![board])
            .await?
            .pop()
            .ok_or_else(|| internal("a board summary is missing"))
    }

    /// Runs a board configuration change that leaves a board; returns that board.
    async fn configured(
        &self,
        caller: &Caller,
        project: &str,
        change: Configure,
    ) -> Result<BoardSummary, BusinessError> {
        let board = self
            .configure(caller, project, change)
            .await?
            .ok_or_else(|| internal("a board configuration change returned no board"))?;
        self.summary_after_write(project, board).await
    }

    /// Runs a board configuration change in its transaction.
    async fn configure(
        &self,
        caller: &Caller,
        project: &str,
        change: Configure,
    ) -> Result<Option<Board>, BusinessError> {
        let name = project_path(project)?;
        let (central, clock, repositories) =
            (&*self.deps.central, &*self.deps.clock, &*self.deps.project);
        let (name, change) = (&name, &change);
        self.deps
            .runner()
            .run(|mut tx| async move {
                let result = configure_in_tx::<B, C, R, P>(
                    &mut tx,
                    (central, clock, repositories),
                    caller,
                    name,
                    change,
                )
                .await;
                (tx, result)
            })
            .await
    }
}

impl<B, D, C, R, P> IBoardService for BoardService<B, D, C, R, P>
where
    B: IDataBackend,
    D: IDataSource<B>,
    C: IClock,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    async fn list_boards(
        &self,
        caller: &Caller,
        project: &str,
        page: &PageInput,
    ) -> Result<ResultPage<BoardSummary>, BusinessError> {
        let request = page_request(page)?;
        let grant = self.deps.check_read(caller, project, Need::Read).await?;
        let name = grant.project.name();
        let page = boards::list::<B, P::Boards>(
            self.deps.project.boards(),
            None,
            name,
            &BoardFilter {},
            &request,
        )
        .await
        .map_err(from_op)?;
        Ok(ResultPage {
            items: self.summaries(name, page.items).await?,
            total: page.total,
            limit: request.limit,
            offset: request.offset,
            order: request.given,
        })
    }

    async fn create_board(
        &self,
        caller: &Caller,
        project: &str,
        input: &NewBoardInput,
    ) -> Result<BoardSummary, BusinessError> {
        let mut fields = Fields::new();
        let board_name = fields.text(
            "name",
            input.name.as_deref(),
            Name200::new,
            "FR-KBN-022",
            "FR-KBN-022",
        );
        fields.finish()?;
        let board_name =
            board_name.ok_or_else(|| internal("board input accepted without a name"))?;
        let change = Configure::Create(board_name, input.tags.clone());
        self.configured(caller, project, change).await
    }

    async fn get_board(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
        input: &BoardReadInput,
    ) -> Result<BoardView, BusinessError> {
        let name = project_path(project)?;
        let (central, clock, repositories) =
            (&*self.deps.central, &*self.deps.clock, &*self.deps.project);
        let name = &name;
        // One transaction: every statement of the read on one connection taken once
        // (business-outputs.md Board read); plain reads only.
        self.deps
            .runner()
            .run(|mut tx| async move {
                let result = board_in_tx::<B, C, R, P>(
                    &mut tx,
                    (central, clock, repositories),
                    caller,
                    name,
                    BoardId::new(id),
                    input,
                )
                .await;
                (tx, result)
            })
            .await
    }

    async fn creation_column(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
        column_id: u16,
    ) -> Result<CreationColumn, BusinessError> {
        let (_, board) = self.summary(caller, project, id, Need::Write).await?;
        board
            .columns
            .into_iter()
            .find(|c| c.id.get() == column_id && takes_new_items(c.kind))
            .map(|column| CreationColumn {
                column,
                kinds: WorkItemKind::ALL.to_vec(),
            })
            .ok_or_else(|| not_found("No column of this board takes new Work Items here."))
    }

    async fn board_configuration(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
    ) -> Result<BoardConfiguration, BusinessError> {
        let (name, board) = self.summary(caller, project, id, Need::OwnerWrite).await?;
        Ok(BoardConfiguration {
            tags: tag_options(self.all_tags(&name).await?, &board.columns),
            board,
        })
    }

    async fn new_board_tags(
        &self,
        caller: &Caller,
        project: &str,
    ) -> Result<BoardTagOptions, BusinessError> {
        let grant = self
            .deps
            .check_read(caller, project, Need::OwnerWrite)
            .await?;
        Ok(tag_options(self.all_tags(grant.project.name()).await?, &[]))
    }

    async fn column_cards(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
        column_id: u16,
        input: &CardPageInput,
    ) -> Result<ColumnCardsView, BusinessError> {
        let request = page_request(&PageInput {
            limit: input.limit.clone(),
            offset: input.offset.clone(),
            order: None,
        })?;
        let name = project_path(project)?;
        let (central, clock, repositories) =
            (&*self.deps.central, &*self.deps.clock, &*self.deps.project);
        let (name, request) = (&name, &request);
        let target = (BoardId::new(id), BoardColumnId::new(column_id));
        self.deps
            .runner()
            .run(|mut tx| async move {
                let result = column_cards_in_tx::<B, C, R, P>(
                    &mut tx,
                    (central, clock, repositories),
                    caller,
                    name,
                    target,
                    (input, request),
                )
                .await;
                (tx, result)
            })
            .await
    }

    async fn card_places(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
        wiid: u32,
        filter: &FilterInput,
    ) -> Result<CardPlacesView, BusinessError> {
        let name = project_path(project)?;
        let target = (
            BoardId::new(id),
            WorkItemId::new(wiid).map_err(|_| work_item_not_found())?,
        );
        let (central, clock, repositories) =
            (&*self.deps.central, &*self.deps.clock, &*self.deps.project);
        let name = &name;
        self.deps
            .runner()
            .run(|mut tx| async move {
                let result = card_places_in_tx::<B, C, R, P>(
                    &mut tx,
                    (central, clock, repositories),
                    caller,
                    name,
                    target,
                    filter,
                )
                .await;
                (tx, result)
            })
            .await
    }

    async fn update_board(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
        patch: &BoardPatch,
    ) -> Result<BoardSummary, BusinessError> {
        let mut fields = Fields::new();
        let new_name = fields
            .not_cleared("name", patch.name.as_ref())
            .and_then(|n| fields.check("name", Name200::new(n), "FR-KBN-022"));
        let base = starting_configuration(patch, &mut fields);
        fields.finish()?;
        let change = Configure::Update {
            id: BoardId::new(id),
            name: new_name,
            tags: patch.tags.clone(),
            base,
        };
        self.configured(caller, project, change).await
    }

    async fn add_column(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
        input: &NewColumnInput,
    ) -> Result<BoardSummary, BusinessError> {
        let tag = input
            .tag
            .as_ref()
            .filter(|tag| !tag.trim().is_empty())
            .ok_or_else(|| invalid_field("tags", FieldCode::Required, "FR-KBN-048"))?;
        let change = Configure::AddColumn(BoardId::new(id), tag.clone());
        self.configured(caller, project, change).await
    }

    async fn remove_column(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
        column_id: u16,
    ) -> Result<BoardSummary, BusinessError> {
        let change = ColumnChange::Remove(BoardColumnId::new(column_id));
        self.configured(caller, project, Configure::Column(BoardId::new(id), change))
            .await
    }

    async fn place_column(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
        column_id: u16,
        input: &ColumnPlaceInput,
    ) -> Result<BoardSummary, BusinessError> {
        let mut fields = Fields::new();
        let anchor = fields.required_number("anchor", input.anchor.as_deref(), "FR-KBN-070");
        if input.place.is_none() {
            fields.refuse("place", FieldCode::Required, "FR-KBN-070");
        }
        let place = side(input.place.as_deref(), "FR-KBN-070", &mut fields);
        fields.finish()?;
        let (Some(anchor), Some(place)) = (anchor, place) else {
            return Err(internal("column move accepted without a value"));
        };
        let change = ColumnChange::Move {
            column: BoardColumnId::new(column_id),
            anchor: BoardColumnId::new(anchor),
            place,
        };
        self.configured(caller, project, Configure::Column(BoardId::new(id), change))
            .await
    }

    async fn delete_board(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
    ) -> Result<(), BusinessError> {
        self.configure(caller, project, Configure::Delete(BoardId::new(id)))
            .await
            .map(|_| ())
    }

    async fn move_card(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
        input: &CardMoveInput,
    ) -> Result<WorkItemDetail, BusinessError> {
        let name = project_path(project)?;
        let mut fields = Fields::new();
        let wiid = fields.required_number("wiid", input.wiid.as_deref(), "UC-KBN-001");
        let to = fields.required_number("to", input.to.as_deref(), "UC-KBN-001");
        let from = fields.number("from", input.from.as_deref(), "UC-KBN-001");
        let position = card_position(input.anchor.as_deref(), input.place.as_deref(), &mut fields);
        fields.finish()?;
        let (Some(wiid), Some(to)) = (wiid, to) else {
            return Err(internal("card move accepted without a value"));
        };
        let wiid = WorkItemId::new(wiid).map_err(|_| work_item_not_found())?;
        let card = (wiid, from.map(BoardColumnId::new), BoardColumnId::new(to));
        let board = BoardId::new(id);
        let (central, clock, repositories) =
            (&*self.deps.central, &*self.deps.clock, &*self.deps.project);
        let name = &name;
        self.deps
            .runner()
            .run(|mut tx| async move {
                let result = move_in_tx::<B, C, R, P>(
                    &mut tx,
                    (central, clock, repositories),
                    caller,
                    name,
                    board,
                    card,
                    position,
                )
                .await;
                (tx, result)
            })
            .await
    }

    async fn reorder_column(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
        column_id: u16,
        input: &ColumnOrderInput,
    ) -> Result<Option<WorkItemId>, BusinessError> {
        let name = project_path(project)?;
        let target = (BoardId::new(id), BoardColumnId::new(column_id));
        let (central, clock, repositories) =
            (&*self.deps.central, &*self.deps.clock, &*self.deps.project);
        let (name, reorder) = (&name, &reorder_of(input)?);
        self.deps
            .runner()
            .run(|mut tx| async move {
                let result = reorder_in_tx::<B, C, R, P>(
                    &mut tx,
                    (central, clock, repositories),
                    caller,
                    name,
                    target,
                    reorder,
                )
                .await;
                (tx, result)
            })
            .await?;
        match *reorder {
            Reorder::Subset(_) => Ok(None),
            Reorder::End(wiid, _) => WorkItemId::new(wiid)
                .map(Some)
                .map_err(|_| internal("a card was moved without a Work Item id")),
        }
    }

    async fn set_wip_limit(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
        column_id: u16,
        patch: &ColumnPatch,
    ) -> Result<BoardSummary, BusinessError> {
        let name = project_path(project)?;
        let limit = wip_limit_input(patch)?;
        let target = (BoardId::new(id), BoardColumnId::new(column_id));
        let (central, clock, repositories) =
            (&*self.deps.central, &*self.deps.clock, &*self.deps.project);
        let name_ref = &name;
        let board = self
            .deps
            .runner()
            .run(|mut tx| async move {
                let result = wip_limit_in_tx::<B, C, R, P>(
                    &mut tx,
                    (central, clock, repositories),
                    caller,
                    name_ref,
                    target,
                    limit,
                )
                .await;
                (tx, result)
            })
            .await?;
        self.summary_after_write(project, board).await
    }

    async fn board_switcher(
        &self,
        caller: &Caller,
        project: &str,
        recent: &[u16],
        q: Option<&str>,
    ) -> Result<BoardSwitcher, BusinessError> {
        let grant = self.deps.check_read(caller, project, Need::Read).await?;
        let refs = board_refs(
            boards::list_all::<B, P::Boards>(
                self.deps.project.boards(),
                None,
                grant.project.name(),
                &BoardFilter {},
            )
            .await
            .map_err(from_op)?,
        );
        Ok(switcher(refs, recent, q))
    }

    async fn remembered_board(
        &self,
        caller: &Caller,
        project: &str,
        board: u16,
        filter: &FilterInput,
    ) -> Result<Option<RememberedBoard>, BusinessError> {
        let name = project_path(project)?;
        let (central, clock, repositories) =
            (&*self.deps.central, &*self.deps.clock, &*self.deps.project);
        let name = &name;
        self.deps
            .runner()
            .run(|mut tx| async move {
                let result = remembered_in_tx::<B, C, R, P>(
                    &mut tx,
                    (central, clock, repositories),
                    caller,
                    name,
                    BoardId::new(board),
                    filter,
                )
                .await;
                (tx, result)
            })
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(raw: &[u32]) -> Vec<WorkItemId> {
        raw.iter()
            .map(|r| WorkItemId::new(*r).expect("test ids are non-zero"))
            .collect()
    }

    #[test]
    fn place_card_before_after_and_fallback() {
        let order = ids(&[1, 2, 3]);
        let x = WorkItemId::new(9).expect("non-zero");
        assert_eq!(
            place_card(&order, x, (1, Place::Before)),
            ids(&[9, 1, 2, 3])
        );
        assert_eq!(place_card(&order, x, (1, Place::After)), ids(&[1, 9, 2, 3]));
        assert_eq!(place_card(&order, x, (3, Place::After)), ids(&[1, 2, 3, 9]));
        assert_eq!(
            place_card(&order, x, (7, Place::Before)),
            ids(&[1, 2, 3, 9])
        );
        // The moved card already in the column, as its own neighbour: the end (FR-KBN-026).
        let with = ids(&[1, 9, 2]);
        assert_eq!(place_card(&with, x, (9, Place::Before)), ids(&[1, 2, 9]));
        assert_eq!(place_card(&with, x, (2, Place::After)), ids(&[1, 2, 9]));
        assert_eq!(place_card(&with, x, (1, Place::Before)), ids(&[9, 1, 2]));
    }

    #[test]
    fn card_position_validation() {
        let codes = |anchor, place| {
            let mut fields = Fields::new();
            let position = card_position(anchor, place, &mut fields);
            (position, fields.finish().is_err())
        };
        assert_eq!(codes(None, None), (None, false));
        assert_eq!(
            codes(Some("4"), Some("before")),
            (Some((4, Place::Before)), false)
        );
        assert_eq!(
            codes(Some("4"), Some("after")),
            (Some((4, Place::After)), false)
        );
        for (anchor, place) in [
            (Some("4"), None),
            (Some("x"), Some("after")),
            (Some(""), Some("after")),
            (None, Some("after")),
            (Some("4"), Some("After")),
        ] {
            let (position, refused) = codes(anchor, place);
            assert_eq!(position, None);
            assert!(refused, "{anchor:?} {place:?} must be refused");
        }
    }
}
