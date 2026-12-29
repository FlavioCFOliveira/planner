//! Board card maintenance (data-integrity-and-concurrency.md, Board card maintenance; FR-KBN-004…
//! 006, FR-KBN-021).
//!
//! Invariant: the `board_cards` rows of every column equal the contents FR-KBN-004…006 define:
//! `open` holds the open Work Items carrying none of the board's column tags, each tag column
//! the open Work Items carrying its tag, `closed` the closed Work Items. Cards are maintained
//! eagerly, in the transaction of every change that moves a Work Item into or out of a column,
//! by the units: `WorkItems` (create, close, reopen, tag apply and remove), `Tags` (delete), `Boards`
//! (create, column add and remove, card move). A Work Item deletion needs no call: the foreign
//! keys cascade its cards.
//!
//! A card entering a column is appended at `MAX(position) + 1`, read
//! under the X lock on the column's `board_columns` row; a next position above 4,294,967,295 (`INT UNSIGNED`) is
//! refused with `KBN_POSITION_EXHAUSTED` (FR-KBN-021). A card leaving a column has its row
//! deleted; the other cards keep their positions. Simultaneous entries are appended in
//! ascending Work Item id. Automatic placement records no audit entry (FR-KBN-015,
//! FR-KBN-021): nothing here calls the audit writer.
//!
//! Locks (data-integrity-and-concurrency.md L3, Board card maintenance). The boards and their columns
//! are read without a lock: the project row, which every write holds S and a change of them needs X,
//! keeps them (L11). [`CardMaintenance::sync_work_item`] is the last step of an operation on a Work
//! Item: it takes X on the columns the Work Item enters, in ascending id, and only then touches cards,
//! so two operations wait for each other only when both enter or order one column, and only for the
//! end of the other's transaction. The board operations run alone in the project
//! ([`super::permission::LockModes::ALONE_IN_PROJECT`]).

use std::collections::{BTreeMap, BTreeSet};

use planner_business_contracts::error::{BusinessError, Code, ErrorKind};
use planner_data::backend::IDataBackend;
use planner_data::page::LockMode;
use planner_data::repositories::{
    BoardCardFilter, BoardFilter, IBoardCardRepository, IBoardColumnRepository, IBoardRepository,
    IWorkItemRepository, IWorkItemTagRepository, WorkItemFilter, WorkItemTagFilter,
};
use planner_domain::entities::{Board, BoardCard, BoardCardKey, Place, WorkItem};
use planner_domain::enums::BoardColumnKind;
use planner_domain::ids::{BoardColumnId, TagId, WorkItemId};
use planner_domain::values::ProjectName;

use crate::internal::calls;
use crate::internal::plumbing::project::{
    board_cards, board_columns, boards, work_item_tags, work_items,
};
use crate::internal::tx_runner::{OnTable, OpError};

/// The largest card position: the maximum of `board_cards.position` (`INT UNSIGNED`).
pub const MAX_POSITION: u32 = u32::MAX;

/// The columns of `board` a Work Item belongs in (FR-KBN-004…006): `closed` when it is
/// closed; otherwise each tag column whose tag it carries, or `open` when it carries none.
#[must_use]
pub fn target_columns(board: &Board, closed: bool, tags: &BTreeSet<TagId>) -> Vec<BoardColumnId> {
    columns_showing(&columns_of(board), closed, tags)
}

/// A column as the rule reads it.
type Column = (BoardColumnId, BoardColumnKind);

/// The columns of `board`.
fn columns_of(board: &Board) -> Vec<Column> {
    board.columns().iter().map(|c| (c.id, c.kind)).collect()
}

/// [`target_columns`] among `columns`: the one statement of the rule, from which the cards of a new
/// board, of a column added and of a column removed are worked out too ([`cards_of`]).
fn columns_showing(columns: &[Column], closed: bool, tags: &BTreeSet<TagId>) -> Vec<BoardColumnId> {
    let of = |shown: &dyn Fn(BoardColumnKind) -> bool| -> Vec<BoardColumnId> {
        columns
            .iter()
            .filter(|(_, kind)| shown(*kind))
            .map(|(id, _)| *id)
            .collect()
    };
    if closed {
        return of(&|kind| kind == BoardColumnKind::Closed);
    }
    let tagged = of(&|kind| matches!(kind, BoardColumnKind::Tag(tag) if tags.contains(&tag)));
    if tagged.is_empty() {
        of(&|kind| kind == BoardColumnKind::Open)
    } else {
        tagged
    }
}

/// The `open` column among `columns`.
fn open_column(columns: &[Column]) -> Option<BoardColumnId> {
    columns
        .iter()
        .find(|(_, kind)| *kind == BoardColumnKind::Open)
        .map(|(id, _)| *id)
}

/// The Work Items that carry a tag, for each tag read.
type Carrying = [(TagId, BTreeSet<WorkItemId>)];

/// The cards of each of `columns` among `items`, all closed or all open, by [`columns_showing`]:
/// in ascending id, a column without any left out. `carrying` holds the tags that decide.
fn cards_of(
    columns: &[Column],
    closed: bool,
    items: &BTreeSet<WorkItemId>,
    carrying: &Carrying,
) -> BTreeMap<BoardColumnId, Vec<WorkItemId>> {
    let mut tags: BTreeMap<WorkItemId, BTreeSet<TagId>> = BTreeMap::new();
    for (tag, carriers) in carrying {
        for wiid in carriers.intersection(items) {
            tags.entry(*wiid).or_default().insert(*tag);
        }
    }
    let none = BTreeSet::new();
    let mut cards: BTreeMap<BoardColumnId, Vec<WorkItemId>> = BTreeMap::new();
    for wiid in items {
        for column in columns_showing(columns, closed, tags.get(wiid).unwrap_or(&none)) {
            cards.entry(column).or_default().push(*wiid);
        }
    }
    cards
}

/// The first of `count` positions appended after `max` (`MAX(position)`, `None` for an empty
/// column), refused with `KBN_POSITION_EXHAUSTED` when the last one would exceed
/// [`MAX_POSITION`] (FR-KBN-021).
pub fn first_position(max: Option<u32>, count: usize) -> Result<u32, BusinessError> {
    let first = max.map_or(Some(1), |m| m.checked_add(1));
    let last = first.and_then(|f| {
        u32::try_from(count.saturating_sub(1))
            .ok()
            .and_then(|n| f.checked_add(n))
    });
    match (first, last) {
        (Some(first), Some(_)) => Ok(first),
        _ => Err(BusinessError::new(
            ErrorKind::Conflict,
            Code::KbnPositionExhausted,
            "The column has no position left for another card.",
        )
        .with_requirement("FR-KBN-021")),
    }
}

/// The position of a card move (FR-KBN-026): the neighbour's raw `wiid` and the side. The
/// neighbour is not checked: one that names no card of the target column when the move is applied
/// sends the card to the bottom (web-api.md, Board column pages).
pub type CardPosition = (u32, Place);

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

/// The Work Items of `cards`, in their order.
#[must_use]
pub fn wiids(cards: &[BoardCard]) -> Vec<WorkItemId> {
    cards.iter().map(BoardCard::wiid).collect()
}

/// The cards of a column that change number when it is numbered from 1 to n in `order`
/// (FR-KBN-025), with their new number; `cards` are the cards of the column as stored.
fn renumbered(cards: &[BoardCard], order: &[WorkItemId]) -> Vec<(WorkItemId, u32)> {
    let stored: BTreeMap<WorkItemId, u32> =
        cards.iter().map(|c| (c.wiid(), c.position())).collect();
    order
        .iter()
        .copied()
        .zip(1..)
        .filter(|(wiid, number)| stored.get(wiid) != Some(number))
        .collect()
}

/// Card maintenance over the project repositories it reads and writes.
#[derive(Debug)]
pub struct CardMaintenance<'a, BR, CR, KR, TR, WR> {
    boards: &'a BR,
    columns: &'a CR,
    cards: &'a KR,
    work_item_tags: &'a TR,
    work_items: &'a WR,
}

impl<'a, BR, CR, KR, TR, WR> CardMaintenance<'a, BR, CR, KR, TR, WR> {
    /// Card maintenance over `boards`, `board_columns`, `board_cards`, `work_item_tags` and
    /// `work_items`.
    #[must_use]
    pub const fn new(
        boards: &'a BR,
        columns: &'a CR,
        cards: &'a KR,
        work_item_tags: &'a TR,
        work_items: &'a WR,
    ) -> Self {
        Self {
            boards,
            columns,
            cards,
            work_item_tags,
            work_items,
        }
    }

    /// Every board of `project` with its columns, by a plain read, for an operation that moves a
    /// Work Item's cards. They stay as read until its commit: the permission check holds S on the
    /// project, and every operation that changes them needs X there (L11).
    pub fn boards<B>(
        &self,
        tx: &mut B::Tx<'_>,
        project: &ProjectName,
    ) -> impl Future<Output = Result<Vec<Board>, OpError>> + Send
    where
        B: IDataBackend,
        BR: IBoardRepository<B> + Sync,
    {
        // Only the boards repository enters the future, so it is `Send` with `BR: Sync` alone.
        let repository = self.boards;
        async move { boards::list_all(repository, Some(tx), project, &BoardFilter {}).await }
    }

    /// Brings the cards of `work_item` on every board of `project` in line with FR-KBN-004…
    /// 006, after a create, close, reopen, tag application or removal, or card move written in
    /// `tx`. `boards` are every board of the project as [`Self::boards`] returned them; the unit
    /// holds X on the Work Item. Appends it to the bottom of the columns it entered (FR-KBN-021),
    /// deletes its cards in the columns it left and, with `placing`, puts its card of that column at
    /// the position given (FR-KBN-026), or nowhere when it has no card there (BR-KBN-003).
    ///
    /// The last locks of an operation, so that they are held as shortly as possible: X on the columns
    /// entered and on the one to order, all of them first and in ascending id; then the new cards;
    /// then those deleted or numbered again, by ascending column. A column that the Work Item only
    /// leaves is not locked: its other cards keep their positions.
    #[expect(
        clippy::manual_async_fn,
        reason = "the future is declared Send so callers need no auto-trait leakage through \
                  `&mut B::Tx<'_>`, which rustc cannot prove (rust-lang/rust#100013)"
    )]
    pub fn sync_work_item<B>(
        &self,
        tx: &mut B::Tx<'_>,
        project: &ProjectName,
        boards: &[Board],
        work_item: &WorkItem,
        placing: Option<(BoardColumnId, CardPosition)>,
    ) -> impl Future<Output = Result<(), OpError>> + Send
    where
        B: IDataBackend,
        BR: IBoardRepository<B> + Sync,
        CR: IBoardColumnRepository<B> + Sync,
        KR: IBoardCardRepository<B> + Sync,
        TR: IWorkItemTagRepository<B> + Sync,
        WR: IWorkItemRepository<B> + Sync,
    {
        async move {
            let wiid = work_item.id;
            let tags = calls::lock_tag_set(
                self.work_item_tags,
                &mut *tx,
                project,
                wiid,
                LockMode::Shared,
            )
            .await?;
            let closed = work_item.closeddt().is_some();
            let targets: BTreeSet<BoardColumnId> = boards
                .iter()
                .flat_map(|board| target_columns(board, closed, &tags))
                .collect();

            let card_filter = BoardCardFilter {
                wiid: Some(wiid),
                ..BoardCardFilter::default()
            };
            // A plain read: only an operation that holds X on the Work Item gives it a card or takes
            // one from it. A locking read would lock cards before the columns.
            let present: BTreeSet<BoardColumnId> =
                board_cards::list_all(self.cards, Some(&mut *tx), project, &card_filter)
                    .await?
                    .iter()
                    .map(BoardCard::column)
                    .collect();
            let entered: BTreeSet<BoardColumnId> = targets.difference(&present).copied().collect();
            let placing = placing.filter(|(column, _)| targets.contains(column));
            let ordered = placing.map(|(column, _)| column);
            let to_lock: BTreeSet<BoardColumnId> = entered.iter().copied().chain(ordered).collect();
            for column in to_lock {
                self.lock_column(&mut *tx, project, column).await?;
            }
            for column in &entered {
                self.append(&mut *tx, project, *column, &[wiid]).await?;
            }
            let changed: BTreeSet<BoardColumnId> = present
                .difference(&targets)
                .copied()
                .chain(ordered)
                .collect();
            for column in changed {
                match placing {
                    Some((target, position)) if target == column => {
                        let cards = self.lock_cards(&mut *tx, project, column).await?;
                        let order = place_card(&wiids(&cards), wiid, position);
                        self.write_numbers(&mut *tx, project, column, &cards, &order)
                            .await?;
                    }
                    _ => {
                        let key = BoardCardKey { column, wiid };
                        board_cards::delete(self.cards, &mut *tx, project, &key).await?;
                    }
                }
            }
            Ok(())
        }
    }

    /// The cards of `column` in card order, for a reorder: X on the column, so that until the commit
    /// no card enters it and no other operation orders it, then X on its cards (L7).
    #[expect(
        clippy::manual_async_fn,
        reason = "the future is declared Send so callers need no auto-trait leakage through \
                  `&mut B::Tx<'_>`, which rustc cannot prove (rust-lang/rust#100013)"
    )]
    pub fn lock_order<B>(
        &self,
        tx: &mut B::Tx<'_>,
        project: &ProjectName,
        column: BoardColumnId,
    ) -> impl Future<Output = Result<Vec<BoardCard>, OpError>> + Send
    where
        B: IDataBackend,
        BR: IBoardRepository<B> + Sync,
        CR: IBoardColumnRepository<B> + Sync,
        KR: IBoardCardRepository<B> + Sync,
        TR: IWorkItemTagRepository<B> + Sync,
        WR: IWorkItemRepository<B> + Sync,
    {
        async move {
            self.lock_column(&mut *tx, project, column).await?;
            self.lock_cards(tx, project, column).await
        }
    }

    /// Numbers from 1 to n, in `order`, the cards of `column`, which are `cards` as
    /// [`Self::lock_order`] gave them (FR-KBN-025, FR-KBN-043); writes only those whose number
    /// changes.
    #[expect(
        clippy::manual_async_fn,
        reason = "the future is declared Send so callers need no auto-trait leakage through \
                  `&mut B::Tx<'_>`, which rustc cannot prove (rust-lang/rust#100013)"
    )]
    pub fn number<B>(
        &self,
        tx: &mut B::Tx<'_>,
        project: &ProjectName,
        column: BoardColumnId,
        cards: &[BoardCard],
        order: &[WorkItemId],
    ) -> impl Future<Output = Result<(), OpError>> + Send
    where
        B: IDataBackend,
        BR: IBoardRepository<B> + Sync,
        CR: IBoardColumnRepository<B> + Sync,
        KR: IBoardCardRepository<B> + Sync,
        TR: IWorkItemTagRepository<B> + Sync,
        WR: IWorkItemRepository<B> + Sync,
    {
        async move { self.write_numbers(tx, project, column, cards, order).await }
    }

    /// Fills every column of `board`, just created in `tx` with its columns (FR-KBN-002,
    /// FR-KBN-003), with its cards in ascending Work Item id (data-integrity-and-concurrency.md
    /// Board card maintenance: board created).
    #[expect(
        clippy::manual_async_fn,
        reason = "the future is declared Send so callers need no auto-trait leakage through \
                  `&mut B::Tx<'_>`, which rustc cannot prove (rust-lang/rust#100013)"
    )]
    pub fn fill_board<B>(
        &self,
        tx: &mut B::Tx<'_>,
        project: &ProjectName,
        board: &Board,
    ) -> impl Future<Output = Result<(), OpError>> + Send
    where
        B: IDataBackend,
        BR: IBoardRepository<B> + Sync,
        CR: IBoardColumnRepository<B> + Sync,
        KR: IBoardCardRepository<B> + Sync,
        TR: IWorkItemTagRepository<B> + Sync,
        WR: IWorkItemRepository<B> + Sync,
    {
        async move {
            let (open, closed) = self.open_and_closed::<B>(&mut *tx, project).await?;
            let columns = columns_of(board);
            let mut carrying = Vec::new();
            for tag in columns.iter().filter_map(|(_, kind)| kind.tag_id()) {
                carrying.push((tag, self.carrying(&mut *tx, project, tag).await?));
            }
            let mut cards = cards_of(&columns, false, &open, &carrying);
            cards.extend(cards_of(&columns, true, &closed, &[]));
            // In ascending column id (L3).
            for (column, members) in &cards {
                self.lock_and_append(&mut *tx, project, *column, members)
                    .await?;
            }
            Ok(())
        }
    }

    /// After the tag column `column` of `tag` was added in `tx` to `board` (as read under the
    /// X lock before the addition): appends the open Work Items carrying `tag` to the new
    /// column in ascending id, and deletes their cards from `open`, which they leave
    /// (FR-KBN-004, FR-KBN-005).
    #[expect(
        clippy::manual_async_fn,
        reason = "the future is declared Send so callers need no auto-trait leakage through \
                  `&mut B::Tx<'_>`, which rustc cannot prove (rust-lang/rust#100013)"
    )]
    pub fn column_added<B>(
        &self,
        tx: &mut B::Tx<'_>,
        project: &ProjectName,
        board: &Board,
        column: BoardColumnId,
        tag: TagId,
    ) -> impl Future<Output = Result<(), OpError>> + Send
    where
        B: IDataBackend,
        BR: IBoardRepository<B> + Sync,
        CR: IBoardColumnRepository<B> + Sync,
        KR: IBoardCardRepository<B> + Sync,
        TR: IWorkItemTagRepository<B> + Sync,
        WR: IWorkItemRepository<B> + Sync,
    {
        async move {
            let (open, _) = self.open_and_closed::<B>(&mut *tx, project).await?;
            let carrying = self.carrying(&mut *tx, project, tag).await?;
            let items: BTreeSet<WorkItemId> = carrying.intersection(&open).copied().collect();
            let mut columns = columns_of(board);
            let open_column = open_column(&columns);
            columns.push((column, BoardColumnKind::Tag(tag)));
            // The new column's tag alone says that they enter it and are not in `open`.
            let mut cards = cards_of(&columns, false, &items, &[(tag, carrying)]);
            let entering = cards.remove(&column).unwrap_or_default();
            // Both columns are locked X in ascending id (L3) before either is written.
            let mut order: Vec<BoardColumnId> = open_column.into_iter().chain([column]).collect();
            order.sort();
            for id in &order {
                board_columns::get_locked(self.columns, &mut *tx, project, id, LockMode::Exclusive)
                    .await?;
            }
            if let Some(open_column) = open_column {
                let staying = cards.remove(&open_column).unwrap_or_default();
                for wiid in entering.iter().filter(|wiid| !staying.contains(wiid)) {
                    let key = BoardCardKey {
                        column: open_column,
                        wiid: *wiid,
                    };
                    board_cards::delete(self.cards, &mut *tx, project, &key).await?;
                }
            }
            self.append(&mut *tx, project, column, &entering).await
        }
    }

    /// After the tag column `removed` was removed in `tx` from `board` (as read under the X
    /// lock before the removal) by a column change: appends to `open`, in ascending id, the
    /// open Work Items that carried the removed column's tag and carry none of the board's
    /// remaining column tags (FR-KBN-004). The removed column's cards are deleted with it
    /// (foreign-key cascade).
    #[expect(
        clippy::manual_async_fn,
        reason = "the future is declared Send so callers need no auto-trait leakage through \
                  `&mut B::Tx<'_>`, which rustc cannot prove (rust-lang/rust#100013)"
    )]
    pub fn column_removed<B>(
        &self,
        tx: &mut B::Tx<'_>,
        project: &ProjectName,
        board: &Board,
        removed: BoardColumnId,
    ) -> impl Future<Output = Result<(), OpError>> + Send
    where
        B: IDataBackend,
        BR: IBoardRepository<B> + Sync,
        CR: IBoardColumnRepository<B> + Sync,
        KR: IBoardCardRepository<B> + Sync,
        TR: IWorkItemTagRepository<B> + Sync,
        WR: IWorkItemRepository<B> + Sync,
    {
        async move {
            let (open, _) = self.open_and_closed::<B>(&mut *tx, project).await?;
            if let Some((open, entering)) = self
                .entering_open::<B>(&mut *tx, project, (board, removed), &open)
                .await?
            {
                self.append_to_column::<B>(&mut *tx, project, open, &entering)
                    .await?;
            }
            Ok(())
        }
    }

    /// The `open` column of `board` and the open Work Items, in ascending id, that enter it when
    /// the tag column `removed` leaves `board` (as read under the X lock before the removal):
    /// those of `open` (the open Work Items, from [`Self::open_and_closed`]) that carry the
    /// removed column's tag and none of the board's remaining column tags (FR-KBN-004). `None`
    /// when `removed` is not a tag column of `board`. Read while the tag assignments still
    /// exist: before the column removal, or before the deletion of its tag, whose cascade
    /// removes them (data-integrity-and-concurrency.md, Tag deletion step 2).
    #[expect(
        clippy::manual_async_fn,
        reason = "the future is declared Send so callers need no auto-trait leakage through \
                  `&mut B::Tx<'_>`, which rustc cannot prove (rust-lang/rust#100013)"
    )]
    pub fn entering_open<B>(
        &self,
        tx: &mut B::Tx<'_>,
        project: &ProjectName,
        (board, removed): (&Board, BoardColumnId),
        open: &BTreeSet<WorkItemId>,
    ) -> impl Future<Output = Result<Option<(BoardColumnId, Vec<WorkItemId>)>, OpError>> + Send
    where
        B: IDataBackend,
        BR: IBoardRepository<B> + Sync,
        CR: IBoardColumnRepository<B> + Sync,
        KR: IBoardCardRepository<B> + Sync,
        TR: IWorkItemTagRepository<B> + Sync,
        WR: IWorkItemRepository<B> + Sync,
    {
        async move {
            let (gone, remaining): (Vec<Column>, Vec<Column>) = columns_of(board)
                .into_iter()
                .partition(|(id, _)| *id == removed);
            let removed_tag = gone.first().and_then(|(_, kind)| kind.tag_id());
            let (Some(removed_tag), Some(open_column)) = (removed_tag, open_column(&remaining))
            else {
                return Ok(None);
            };
            let mut carrying = Vec::new();
            for tag in remaining.iter().filter_map(|(_, kind)| kind.tag_id()) {
                carrying.push((tag, self.carrying(&mut *tx, project, tag).await?));
            }
            let items: BTreeSet<WorkItemId> = self
                .carrying(&mut *tx, project, removed_tag)
                .await?
                .intersection(open)
                .copied()
                .collect();
            let entering = cards_of(&remaining, false, &items, &carrying)
                .remove(&open_column)
                .unwrap_or_default();
            Ok(Some((open_column, entering)))
        }
    }

    /// Takes X on `column`, then appends `wiids`, in order, to its bottom (FR-KBN-021); nothing
    /// when `wiids` is empty.
    #[expect(
        clippy::manual_async_fn,
        reason = "the future is declared Send so callers need no auto-trait leakage through \
                  `&mut B::Tx<'_>`, which rustc cannot prove (rust-lang/rust#100013)"
    )]
    pub fn append_to_column<B>(
        &self,
        tx: &mut B::Tx<'_>,
        project: &ProjectName,
        column: BoardColumnId,
        wiids: &[WorkItemId],
    ) -> impl Future<Output = Result<(), OpError>> + Send
    where
        B: IDataBackend,
        BR: IBoardRepository<B> + Sync,
        CR: IBoardColumnRepository<B> + Sync,
        KR: IBoardCardRepository<B> + Sync,
        TR: IWorkItemTagRepository<B> + Sync,
        WR: IWorkItemRepository<B> + Sync,
    {
        async move { self.lock_and_append(tx, project, column, wiids).await }
    }

    /// The open and the closed Work Items of `project`, by id, read with S (L7: a current read,
    /// taken after the boards and columns step and before any `tags` or `work_item_tags` lock,
    /// L3). The unit holds X on the board, which excludes the card syncs of concurrent Work
    /// Item changes.
    pub fn open_and_closed<B>(
        &self,
        tx: &mut B::Tx<'_>,
        project: &ProjectName,
    ) -> impl Future<Output = Result<(BTreeSet<WorkItemId>, BTreeSet<WorkItemId>), OpError>> + Send
    where
        B: IDataBackend,
        WR: IWorkItemRepository<B> + Sync,
    {
        // Only the Work Item repository enters the future (`Send` with `WR: Sync` alone).
        let repository = self.work_items;
        async move {
            let all = work_items::list_locked(
                repository,
                tx,
                project,
                &WorkItemFilter::default(),
                LockMode::Shared,
            )
            .await?;
            let (closed, open): (Vec<_>, Vec<_>) =
                all.iter().partition(|wi| wi.closeddt().is_some());
            Ok((
                open.iter().map(|wi| wi.id).collect(),
                closed.iter().map(|wi| wi.id).collect(),
            ))
        }
    }

    /// The Work Items carrying `tag`, read with S on their assignments.
    async fn carrying<B>(
        &self,
        tx: &mut B::Tx<'_>,
        project: &ProjectName,
        tag: TagId,
    ) -> Result<BTreeSet<WorkItemId>, OpError>
    where
        B: IDataBackend,
        TR: IWorkItemTagRepository<B>,
    {
        let filter = WorkItemTagFilter {
            wiid: None,
            tag: Some(tag),
        };
        Ok(self
            .work_item_tags
            .list_locked(tx, project, &filter, LockMode::Shared)
            .await
            .on(work_item_tags::TABLE)?
            .iter()
            .map(planner_domain::entities::WorkItemTag::wiid)
            .collect())
    }

    /// Takes X on `column`, then appends `wiids` to it.
    async fn lock_and_append<B>(
        &self,
        tx: &mut B::Tx<'_>,
        project: &ProjectName,
        column: BoardColumnId,
        wiids: &[WorkItemId],
    ) -> Result<(), OpError>
    where
        B: IDataBackend,
        CR: IBoardColumnRepository<B>,
        KR: IBoardCardRepository<B>,
    {
        if wiids.is_empty() {
            return Ok(());
        }
        self.lock_column(&mut *tx, project, column).await?;
        self.append(tx, project, column, wiids).await
    }

    /// Takes X on `column`: until the commit no other operation puts a card in it or orders it.
    async fn lock_column<B>(
        &self,
        tx: &mut B::Tx<'_>,
        project: &ProjectName,
        column: BoardColumnId,
    ) -> Result<(), OpError>
    where
        B: IDataBackend,
        CR: IBoardColumnRepository<B>,
    {
        self.columns
            .get_locked(tx, project, &column, LockMode::Exclusive)
            .await
            .on(board_columns::TABLE)
            .map(|_| ())
    }

    /// The cards of `column`, held X, in card order, each locked X.
    async fn lock_cards<B>(
        &self,
        tx: &mut B::Tx<'_>,
        project: &ProjectName,
        column: BoardColumnId,
    ) -> Result<Vec<BoardCard>, OpError>
    where
        B: IDataBackend,
        KR: IBoardCardRepository<B>,
    {
        let mut cards = self
            .cards
            .lock_cards_of_column(tx, project, column)
            .await
            .on(board_cards::TABLE)?;
        cards.sort_by_key(|c| (c.position(), c.wiid()));
        Ok(cards)
    }

    /// Writes the numbers of [`renumbered`].
    async fn write_numbers<B>(
        &self,
        tx: &mut B::Tx<'_>,
        project: &ProjectName,
        column: BoardColumnId,
        cards: &[BoardCard],
        order: &[WorkItemId],
    ) -> Result<(), OpError>
    where
        B: IDataBackend,
        KR: IBoardCardRepository<B>,
    {
        self.cards
            .set_positions(Some(tx), project, column, &renumbered(cards, order))
            .await
            .on(board_cards::TABLE)
    }

    /// Appends `wiids`, in order, to the bottom of `column`, whose X lock the caller holds:
    /// from `MAX(position) + 1` on, refused when a position would exceed [`MAX_POSITION`]
    /// (FR-KBN-021). `MAX(position)` is a plain read (L10): the X lock on the column keeps out
    /// every other card that would enter and every numbering, so what is committed is all there is;
    /// a card that is leaving meanwhile leaves a number unused at most. A lock on the last card would
    /// make its departure wait for this operation, which can itself wait for a card of that one.
    async fn append<B>(
        &self,
        tx: &mut B::Tx<'_>,
        project: &ProjectName,
        column: BoardColumnId,
        wiids: &[WorkItemId],
    ) -> Result<(), OpError>
    where
        B: IDataBackend,
        KR: IBoardCardRepository<B>,
    {
        if wiids.is_empty() {
            return Ok(());
        }
        let max = self
            .cards
            .max_position(&mut *tx, project, column)
            .await
            .on(board_cards::TABLE)?;
        let first = first_position(max, wiids.len())?;
        self.cards
            .append(Some(tx), project, column, first, wiids)
            .await
            .on(board_cards::TABLE)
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

    /// FR-KBN-025: after any reorder the column is numbered from 1 to n in the new order, and only
    /// the cards whose number changes are written, also when a card is put at one place again and
    /// again and when the stored numbers have gaps, as departures leave them, or are equal.
    #[test]
    fn a_reorder_writes_only_the_cards_whose_number_changes() {
        let column = BoardColumnId::new(1);
        let card = |wiid: &WorkItemId, position| BoardCard::new(column, *wiid, position);
        let apply = |cards: &[BoardCard], order: &[WorkItemId]| {
            let written = renumbered(cards, order);
            let numbers: BTreeMap<WorkItemId, u32> = written.iter().copied().collect();
            let mut after: Vec<BoardCard> = cards
                .iter()
                .map(|c| card(&c.wiid(), *numbers.get(&c.wiid()).unwrap_or(&c.position())))
                .collect();
            after.sort_by_key(|c| (c.position(), c.wiid()));
            assert_eq!(wiids(&after), order);
            let positions: Vec<u32> = after.iter().map(BoardCard::position).collect();
            let count = u32::try_from(order.len()).expect("few cards");
            assert_eq!(positions, (1..=count).collect::<Vec<_>>());
            (after, written.len())
        };
        let first = ids(&[1, 2, 3, 4, 5, 6]);
        let mut cards: Vec<BoardCard> = first.iter().zip(1..).map(|(w, p)| card(w, p)).collect();
        // #6 before #5: two cards change place.
        let (after, written) = apply(&cards, &ids(&[1, 2, 3, 4, 6, 5]));
        assert_eq!(written, 2);
        cards = after;
        // Again and again at one place, after #1: the cards before it are never written.
        for moved in [5, 4, 3, 2, 6, 5, 4, 3, 2, 6] {
            let moved = WorkItemId::new(moved).expect("id");
            let order = place_card(&wiids(&cards), moved, (1, Place::After));
            assert!(renumbered(&cards, &order).iter().all(|(w, _)| w.get() != 1));
            cards = apply(&cards, &order).0;
        }
        // Gaps and equal numbers.
        let stored = [card(&first[0], 4), card(&first[1], 4), card(&first[2], 90)];
        assert_eq!(apply(&stored, &ids(&[3, 1, 2])).1, 3);
        assert_eq!(apply(&stored, &ids(&[1, 2, 3])).1, 3);
        // The order as it is, already from 1 to n: nothing.
        let (settled, _) = apply(&stored, &ids(&[1, 2, 3]));
        assert_eq!(apply(&settled, &ids(&[1, 2, 3])).1, 0);
    }

    /// FR-KBN-004 to FR-KBN-006: the cards of the columns of a board, worked out for many Work
    /// Items, are those that each Work Item has by itself.
    #[test]
    fn the_cards_of_the_columns_follow_the_columns_of_each_work_item() {
        let (open, a, b, closed) = (1, 2, 3, 4);
        let column = BoardColumnId::new;
        let (first, second) = (TagId::new(10), TagId::new(20));
        let columns = [
            (column(open), BoardColumnKind::Open),
            (column(a), BoardColumnKind::Tag(first)),
            (column(b), BoardColumnKind::Tag(second)),
            (column(closed), BoardColumnKind::Closed),
        ];
        let items: BTreeSet<WorkItemId> = ids(&[1, 2, 3, 4]).into_iter().collect();
        // #9 is not among the items; #3 carries both.
        let carrying = [
            (first, ids(&[2, 3, 9]).into_iter().collect()),
            (second, ids(&[3]).into_iter().collect()),
        ];
        let cards = cards_of(&columns, false, &items, &carrying);
        assert_eq!(
            cards,
            BTreeMap::from([
                (column(open), ids(&[1, 4])),
                (column(a), ids(&[2, 3])),
                (column(b), ids(&[3])),
            ])
        );
        assert_eq!(
            cards_of(&columns, true, &items, &carrying),
            BTreeMap::from([(column(closed), ids(&[1, 2, 3, 4]))])
        );
    }
}
