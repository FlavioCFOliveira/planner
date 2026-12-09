//! The `Boards` unit: boards and their columns, the board read and its card pages, the card
//! move and the manual card order (layered-architecture.md, Business units; kanban-boards.md;
//! web-api.md, Board column pages).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{
    BoardCardView, BoardColumnSummary, BoardColumnView, BoardPatch, BoardSummary, BoardView,
    CardMoveInput, CardPageInput, ColumnOrderInput, FilterInput, NewBoardInput, PageInput,
    ResultPage, UserRef, WorkItemDetail,
};
use planner_business_contracts::error::{
    BusinessError, Code, ErrorExtension, ErrorKind, FieldCode, FieldError,
};
use planner_business_contracts::services::boards::IBoardService;
use planner_data::backend::IDataBackend;
use planner_data::error::DataError;
use planner_data::page::{LockMode, PageRequest};
use planner_data::repositories::{BoardCardFilter, BoardFilter};
use planner_data::source::IDataSource;
use planner_domain::entities::{
    Board, BoardCard, BoardCardKey, EntityError, MAX_TAG_COLUMNS, NewBoard, Tag, WorkItemTag,
};
use planner_domain::enums::{AuditAction, BoardColumnKind, ProjectAuditEntity};
use planner_domain::ids::{BoardColumnId, BoardId, ReleaseId, SprintId, TagId, UserId, WorkItemId};
use planner_domain::values::{Name200, ProjectName};

use crate::internal::assignee;
use crate::internal::audit_writer::AuditWriter;
use crate::internal::calls;
use crate::internal::changes::{self, WorkItemChanges};
use crate::internal::clock::IClock;
use crate::internal::input::{DEFAULT_LIMIT, Fields, page_request, project_path};
use crate::internal::permission::{EffectivePermission, Need};
use crate::internal::plumbing::project::{
    board_cards, board_columns, boards, tags, work_item_tags, work_items,
};
use crate::internal::refusal::{entity_refusal, from_op, internal, not_found};
use crate::internal::repositories::{ICentralRepositories, IProjectRepositories};
use crate::internal::tx_runner::OpError;
use crate::internal::unit::{ProjectDeps, check_read_in, check_write, write_audit};
use crate::work_items::{
    close_locked, detail_in_tx, lock_assigned, reopen_locked, work_item_not_found,
};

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

/// The tag columns asked for, in column order: a tag given twice is `KBN_DUPLICATE_COLUMN`
/// (FR-KBN-020), more than 50 `KBN_TOO_MANY_COLUMNS` (FR-KBN-024).
fn tag_columns(tags: &[u16]) -> Result<Vec<TagId>, BusinessError> {
    let mut checked: Vec<TagId> = Vec::with_capacity(tags.len());
    for tag in tags.iter().copied().map(TagId::new) {
        if checked.contains(&tag) {
            return Err(entity_refusal(EntityError::BoardDuplicateTagColumn(tag)));
        }
        if checked.len() == MAX_TAG_COLUMNS {
            return Err(entity_refusal(EntityError::BoardTooManyTagColumns));
        }
        checked.push(tag);
    }
    Ok(checked)
}

/// Where a positioned card move puts the card relative to its neighbour (FR-KBN-026).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    /// Immediately before the neighbour.
    Before,
    /// Immediately after the neighbour.
    After,
}

/// The position of a card move (FR-KBN-026): the neighbour's raw `wiid` and the side. The
/// neighbour is not checked here: one that names no card of the target column when the move
/// is applied sends the card to the bottom (web-api.md, Board column pages).
type CardPosition = (u32, Place);

/// Validates the optional `anchor` and `place` of a card move, given together or not at all
/// (FR-KBN-026; web-api.md, Board column pages): one without the other refuses the missing one
/// with `REQUIRED`, a `place` other than `before` or `after` is `MALFORMED`. Refusals are
/// recorded in `fields`; returns the position when both are valid.
fn card_position(
    anchor: Option<u32>,
    place: Option<&str>,
    fields: &mut Fields,
) -> Option<CardPosition> {
    let side = match place {
        None => None,
        Some("before") => Some(Place::Before),
        Some("after") => Some(Place::After),
        Some(_) => {
            fields.refuse("place", FieldCode::Malformed, "FR-KBN-026");
            None
        }
    };
    match (anchor, place) {
        (Some(_), None) => fields.refuse("place", FieldCode::Required, "FR-KBN-026"),
        (None, Some(_)) => fields.refuse("anchor", FieldCode::Required, "FR-KBN-026"),
        _ => {}
    }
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

/// The card filter of the Sprint, Release and assignee filters (FR-KBN-018, FR-KBN-032);
/// `assignee` is the pair `(assignee, no_assignee)` of [`assignee::filter`].
fn card_filter(
    column: BoardColumnId,
    sprint: Option<u16>,
    release: Option<u16>,
    (assignee, no_assignee): (Option<UserId>, bool),
) -> BoardCardFilter {
    BoardCardFilter {
        column: Some(column),
        wiid: None,
        sprint: sprint.map(SprintId::new),
        release: release.map(ReleaseId::new),
        assignee,
        no_assignee,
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

impl<B, D, C, R, P> BoardService<B, D, C, R, P>
where
    B: IDataBackend,
    D: IDataSource<B>,
    C: IClock,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    /// The board `id` of a readable project needing `need`, with the caller's permission.
    async fn read(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
        need: Need,
    ) -> Result<(ProjectName, Board, EffectivePermission), BusinessError> {
        let grant = self.deps.check_read(caller, project, need).await?;
        let name = grant.project.name().clone();
        let board =
            boards::get::<B, P::Boards>(self.deps.project.boards(), None, &name, &BoardId::new(id))
                .await
                .map_err(from_op)?
                .ok_or_else(board_not_found)?;
        Ok((name, board, grant.permission))
    }

    /// The [`BoardSummary`] of each of `boards`: the tag of each tag column read by id with
    /// plain reads after the read permission check, each tag once (FR-KBN-027).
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
        Ok(boards
            .into_iter()
            .map(|board| summary(board, &cache))
            .collect())
    }
}

/// The [`BoardSummary`] of `board`, its tag columns' tags taken from `tags` (FR-KBN-027).
fn summary(board: Board, tags: &BTreeMap<TagId, Option<Tag>>) -> BoardSummary {
    let columns = board
        .columns()
        .iter()
        .map(|c| column_summary(c.id, c.kind, tags))
        .collect();
    BoardSummary {
        id: board.id,
        name: board.name,
        columns,
    }
}

/// The [`BoardColumnSummary`] of the column `id` of `kind` (FR-KBN-027, FR-KBN-030).
fn column_summary(
    id: BoardColumnId,
    kind: BoardColumnKind,
    tags: &BTreeMap<TagId, Option<Tag>>,
) -> BoardColumnSummary {
    BoardColumnSummary {
        id,
        kind,
        tag: kind.tag_id().and_then(|t| tags.get(&t).cloned().flatten()),
    }
}

/// One card page of `column` after `after`, at most `limit` cards, under `filter`, read in
/// `tx` with two statements whatever its length (business-outputs.md Board read, card page
/// read): the cards with their Work Items, then the tags of all the page's Work Items, grouped
/// here in the page's order; then one primary-key read of `users` per assignee not yet in
/// `users`, the names already read for the request (FR-KBN-033). `BOARD_CURSOR_STALE` when the
/// card of `after` is no longer in the column (FR-KBN-015).
async fn card_page<B, R, P>(
    tx: &mut B::Tx<'_>,
    (central, repositories): (&R, &P),
    users: &mut BTreeMap<UserId, UserRef>,
    name: &ProjectName,
    (column, filter): (BoardColumnId, &BoardCardFilter),
    request: &PageRequest<WorkItemId>,
) -> Result<ResultPage<BoardCardView, WorkItemId>, OpError>
where
    B: IDataBackend,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    let page = calls::page_after::<B, P::BoardCards>(
        repositories.board_cards(),
        Some(&mut *tx),
        name,
        (column, filter),
        request.after,
        request.limit,
    )
    .await;
    let page = match page {
        Ok(page) => page,
        Err(DataError::NotFound) => {
            return Err(BusinessError::new(
                ErrorKind::Conflict,
                Code::BoardCursorStale,
                "The card of the cursor is no longer in the column; restart from the first page.",
            )
            .with_requirement("FR-KBN-015")
            .into());
        }
        Err(error) => return Err(OpError::data(error, board_cards::TABLE)),
    };
    let wiids: Vec<WorkItemId> = page.items.iter().map(|(card, _)| card.wiid()).collect();
    let mut by_item: BTreeMap<WorkItemId, Vec<Tag>> = BTreeMap::new();
    for (wiid, tag) in calls::tags_with_rows::<B, P::WorkItemTags>(
        repositories.work_item_tags(),
        Some(&mut *tx),
        name,
        &wiids,
    )
    .await?
    {
        by_item.entry(wiid).or_default().push(tag);
    }
    let assigned: Vec<UserId> = page
        .items
        .iter()
        .filter_map(|(_, item)| item.assignee())
        .collect();
    assignee::add_user_refs::<B, R>(Some(&mut *tx), central, users, assigned).await?;
    Ok(ResultPage {
        items: page
            .items
            .into_iter()
            .map(|(_, item)| BoardCardView {
                tags: by_item.remove(&item.id).unwrap_or_default(),
                assignee: assignee::lookup(users, item.assignee()),
                item,
            })
            .collect(),
        next: page.next,
    })
}

/// The board read of `id` in `tx`, every statement on its one connection: the permission check,
/// the board with its columns, each tag column's tag, and each column's first card page (two
/// statements each). The statement count depends on the number of columns, never on the number
/// of cards (business-outputs.md Board read; NFR-PERF-003).
async fn board_in_tx<B, C, R, P>(
    tx: &mut B::Tx<'_>,
    (central, clock, repositories): (&R, &C, &P),
    caller: &Caller,
    name: &ProjectName,
    id: BoardId,
    filter: &FilterInput,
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
    // FR-KBN-032: an assignee id of no user is refused, after the read permission check.
    let by_assignee = assignee::filter::<B, R>(Some(&mut *tx), central, filter.assignee).await?;
    let mut users = BTreeMap::new();
    let request = PageRequest {
        after: None,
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
        let cards = card_page::<B, R, P>(
            &mut *tx,
            (central, repositories),
            &mut users,
            name,
            (
                column.id,
                &card_filter(column.id, filter.sprint, filter.release, by_assignee),
            ),
            &request,
        )
        .await?;
        columns.push(BoardColumnView {
            id: column.id,
            kind: column.kind,
            tag,
            cards,
        });
    }
    Ok(BoardView {
        id: board.id,
        name: board.name,
        columns,
        can_move: grant.permission.allows(Need::Write),
    })
}

/// A following card page of `column` of board `id` in `tx`, every statement on its one
/// connection (business-outputs.md Board read).
async fn column_cards_in_tx<B, C, R, P>(
    tx: &mut B::Tx<'_>,
    (central, clock, repositories): (&R, &C, &P),
    caller: &Caller,
    name: &ProjectName,
    (id, column): (BoardId, BoardColumnId),
    (input, request): (&CardPageInput, &PageRequest<WorkItemId>),
) -> Result<ResultPage<BoardCardView, WorkItemId>, OpError>
where
    B: IDataBackend,
    C: IClock,
    R: ICentralRepositories<B>,
    P: IProjectRepositories<B>,
{
    check_read_in::<B, R, C>(&mut *tx, central, clock, caller, name, Need::Read).await?;
    let board = boards::get::<B, P::Boards>(repositories.boards(), Some(&mut *tx), name, &id)
        .await?
        .ok_or_else(board_not_found)?;
    column_kind(&board, column)?;
    let by_assignee = assignee::filter::<B, R>(Some(&mut *tx), central, input.assignee).await?;
    card_page::<B, R, P>(
        &mut *tx,
        (central, repositories),
        &mut BTreeMap::new(),
        name,
        (
            column,
            &card_filter(column, input.sprint, input.release, by_assignee),
        ),
        request,
    )
    .await
}

// ---------------------------------------------------------------------------------------------
// Writes
// ---------------------------------------------------------------------------------------------

/// A board configuration change (FR-KBN-016).
#[derive(Debug)]
enum Configure {
    /// A new board with its name and ordered tag columns (FR-KBN-002, FR-KBN-003, FR-KBN-022).
    Create(NewBoard),
    /// A rename and/or a new ordered set of tag columns (FR-KBN-003, FR-KBN-022, FR-KBN-023).
    Update(BoardId, Option<Name200>, Option<Vec<TagId>>),
    /// The deletion (FR-KBN-016).
    Delete(BoardId),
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
        Configure::Create(new) => {
            Some(create_in_tx::<B, P>(&mut *tx, repositories, name, new, &mut audit).await?)
        }
        Configure::Update(id, new_name, new_tags) => {
            let board = lock_board::<B, P>(&mut *tx, repositories, name, *id).await?;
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
/// through the closing rules (FR-KBN-013, FR-KBN-014); S on the target column's tag; the Work
/// Item's tag set locked X (L8); the clock read (L9); the tag changes of FR-KBN-008…012 (only
/// those, FR-KBN-019); the cards synced, the Work Item entering `to` at its bottom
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
    if let Some(from) = from {
        column_kind(board, from)?;
    }
    let to_kind = column_kind(board, to)?;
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
        return detail_in_tx::<B, R, P>(
            tx,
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
    if let BoardColumnKind::Tag(tag) = to_kind {
        // S on the target column's tag (L3: `tags` before `work_item_tags`).
        tags::get_locked::<B, P::Tags>(repositories.tags(), &mut *tx, name, &tag, LockMode::Shared)
            .await?
            .ok_or_else(|| internal("a board column names a tag that does not exist"))?;
    }
    // L8: the Work Item's tag set, X: the source column's tag row may be deleted.
    let tags_before = calls::lock_tag_set::<B, P::WorkItemTags>(
        repositories.work_item_tags(),
        &mut *tx,
        name,
        wiid,
        LockMode::Exclusive,
    )
    .await?;
    // L9: the one instant after the deciding locks; a close read it after its checks.
    let now = closed_at.unwrap_or_else(|| clock.now());
    let mut tags_after = tags_before.clone();
    // FR-KBN-008, FR-KBN-010, FR-KBN-011: the source column's tag is removed.
    if let BoardColumnKind::Tag(tag) = from_kind
        && tags_after.remove(&tag)
    {
        work_item_tags::delete::<B, P::WorkItemTags>(
            repositories.work_item_tags(),
            &mut *tx,
            name,
            &WorkItemTag::new(wiid, tag).key(),
        )
        .await?;
    }
    // FR-KBN-008, FR-KBN-009, FR-KBN-012: the target column's tag is added, unless the Work
    // Item already carries it.
    if let BoardColumnKind::Tag(tag) = to_kind
        && tags_after.insert(tag)
    {
        work_item_tags::create::<B, P::WorkItemTags>(
            repositories.work_item_tags(),
            &mut *tx,
            name,
            &WorkItemTag::new(wiid, tag),
        )
        .await?;
    }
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
    detail_in_tx::<B, R, P>(tx, (central, repositories), name, item, &grant.permission).await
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
            let summaries = board
                .columns()
                .iter()
                .filter(|c| holding.contains(&c.id))
                .map(|c| column_summary(c.id, c.kind, &tag_rows))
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
        &card_filter(column, None, None, (None, false)),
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
    wiids: &[u32],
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
    column_kind(&board, column)?;
    let mut cards = board_cards::list_locked::<B, P::BoardCards>(
        repositories.board_cards(),
        &mut *tx,
        name,
        &card_filter(column, None, None, (None, false)),
        LockMode::Exclusive,
    )
    .await?;
    cards.sort_by_key(|c| (c.position(), c.wiid()));
    let present: BTreeSet<WorkItemId> = cards.iter().map(BoardCard::wiid).collect();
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
        return Ok(());
    }
    let chosen: BTreeSet<WorkItemId> = named.iter().copied().collect();
    let mut next = named.into_iter();
    let order: Vec<WorkItemId> = cards
        .iter()
        .map(|card| {
            if chosen.contains(&card.wiid()) {
                next.next().unwrap_or_else(|| card.wiid())
            } else {
                card.wiid()
            }
        })
        .collect();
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
        page: &PageInput<u16>,
    ) -> Result<ResultPage<BoardSummary, BoardId>, BusinessError> {
        let request = page_request(page, |after| Some(BoardId::new(after)))?;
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
            next: page.next,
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
        let tags = tag_columns(&input.tags)?;
        let new = NewBoard::new(board_name, tags).map_err(entity_refusal)?;
        let board = self
            .configure(caller, project, Configure::Create(new))
            .await?
            .ok_or_else(|| internal("a board creation returned no board"))?;
        self.summary_after_write(project, board).await
    }

    async fn get_board(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
        filter: &FilterInput,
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
                    filter,
                )
                .await;
                (tx, result)
            })
            .await
    }

    async fn board_configuration(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
    ) -> Result<BoardSummary, BusinessError> {
        let (name, board, _) = self.read(caller, project, id, Need::OwnerWrite).await?;
        self.summaries(&name, vec![board])
            .await?
            .pop()
            .ok_or_else(|| internal("a board summary is missing"))
    }

    async fn column_cards(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
        column_id: u16,
        input: &CardPageInput,
    ) -> Result<ResultPage<BoardCardView, WorkItemId>, BusinessError> {
        let request = page_request(
            &PageInput {
                after: input.after,
                limit: input.limit,
                order: None,
            },
            |after| WorkItemId::new(after).ok(),
        )?;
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

    async fn update_board(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
        patch: &BoardPatch,
    ) -> Result<BoardSummary, BusinessError> {
        let mut fields = Fields::new();
        let new_name = patch
            .name
            .as_deref()
            .and_then(|n| fields.check("name", Name200::new(n), "FR-KBN-022"));
        fields.finish()?;
        let new_tags = patch.tags.as_deref().map(tag_columns).transpose()?;
        let board = self
            .configure(
                caller,
                project,
                Configure::Update(BoardId::new(id), new_name, new_tags),
            )
            .await?
            .ok_or_else(|| internal("a board update returned no board"))?;
        self.summary_after_write(project, board).await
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
        for (field, missing) in [("wiid", input.wiid.is_none()), ("to", input.to.is_none())] {
            if missing {
                fields.refuse(field, FieldCode::Required, "UC-KBN-001");
            }
        }
        let position = card_position(input.anchor, input.place.as_deref(), &mut fields);
        fields.finish()?;
        let (Some(wiid), Some(to)) = (input.wiid, input.to) else {
            return Err(internal("card move accepted without a value"));
        };
        let wiid = WorkItemId::new(wiid).map_err(|_| work_item_not_found())?;
        let card = (
            wiid,
            input.from.map(BoardColumnId::new),
            BoardColumnId::new(to),
        );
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
    ) -> Result<(), BusinessError> {
        let name = project_path(project)?;
        let target = (BoardId::new(id), BoardColumnId::new(column_id));
        let (central, clock, repositories) =
            (&*self.deps.central, &*self.deps.clock, &*self.deps.project);
        let (name, wiids) = (&name, input.wiids.as_slice());
        self.deps
            .runner()
            .run(|mut tx| async move {
                let result = reorder_in_tx::<B, C, R, P>(
                    &mut tx,
                    (central, clock, repositories),
                    caller,
                    name,
                    target,
                    wiids,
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
            codes(Some(4), Some("before")),
            (Some((4, Place::Before)), false)
        );
        assert_eq!(
            codes(Some(4), Some("after")),
            (Some((4, Place::After)), false)
        );
        for (anchor, place) in [
            (Some(4), None),
            (None, Some("after")),
            (Some(4), Some("After")),
        ] {
            let (position, refused) = codes(anchor, place);
            assert_eq!(position, None);
            assert!(refused, "{anchor:?} {place:?} must be refused");
        }
    }
}
