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
//! A card entering a column is appended at `MAX(position) + 1`, read with a locking read (L7)
//! under the X lock on the column's `board_columns` row; a next position above 4,294,967,295 (`INT UNSIGNED`) is
//! refused with `KBN_POSITION_EXHAUSTED` (FR-KBN-021). A card leaving a column has its row
//! deleted; the other cards keep their positions. Simultaneous entries are appended in
//! ascending Work Item id. Automatic placement records no audit entry (FR-KBN-015,
//! FR-KBN-021): nothing here calls the audit writer.
//!
//! Locks (data-integrity-and-concurrency.md L3): the unit takes the boards and columns step
//! first, before any Sprint, Release or Work Item lock. An operation that moves a Work Item's
//! cards takes S on every board and X on every column ([`CardMaintenance::lock_boards`]), which
//! excludes a concurrent column change (X on the board, FR-KBN-024) and makes every column it
//! may append to already held X, never S first; [`CardMaintenance::sync_work_item`] then reads
//! the Work Item's tag assignments with S and its cards with X. The board operations run under
//! X on the board and its columns that their unit has taken, which excludes concurrent syncs of
//! that board's cards; the open and closed Work Items are read there with S, a current read
//! after the board lock (L7).

use std::collections::{BTreeMap, BTreeSet};

use planner_business_contracts::error::{BusinessError, Code, ErrorKind};
use planner_data::backend::IDataBackend;
use planner_data::page::LockMode;
use planner_data::repositories::{
    BoardCardFilter, IBoardCardRepository, IBoardColumnRepository, IBoardRepository,
    IWorkItemRepository, IWorkItemTagRepository, WorkItemFilter, WorkItemTagFilter,
};
use planner_domain::entities::{Board, WorkItem};
use planner_domain::enums::BoardColumnKind;
use planner_domain::ids::{BoardColumnId, TagId, WorkItemId};
use planner_domain::values::ProjectName;

use crate::internal::calls;
use crate::internal::plumbing::project::{board_cards, board_columns, work_item_tags, work_items};
use crate::internal::tx_runner::{OnTable, OpError};

/// The largest card position: the maximum of `board_cards.position` (`INT UNSIGNED`).
pub const MAX_POSITION: u32 = u32::MAX;

/// The columns of `board` a Work Item belongs in (FR-KBN-004…006): `closed` when it is
/// closed; otherwise each tag column whose tag it carries, or `open` when it carries none.
#[must_use]
pub fn target_columns(board: &Board, closed: bool, tags: &BTreeSet<TagId>) -> Vec<BoardColumnId> {
    let columns = board.columns();
    if closed {
        return columns
            .iter()
            .filter(|c| c.kind == BoardColumnKind::Closed)
            .map(|c| c.id)
            .collect();
    }
    let tagged: Vec<BoardColumnId> = columns
        .iter()
        .filter(|c| matches!(c.kind, BoardColumnKind::Tag(tag) if tags.contains(&tag)))
        .map(|c| c.id)
        .collect();
    if tagged.is_empty() {
        columns
            .iter()
            .filter(|c| c.kind == BoardColumnKind::Open)
            .map(|c| c.id)
            .collect()
    } else {
        tagged
    }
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

    /// The boards and columns step of L3 for an operation that moves a Work Item's cards: every
    /// board of `project` with its columns, read with S on the boards and X on the columns
    /// (data-integrity-and-concurrency.md, Board card maintenance), before any Sprint, Release
    /// or Work Item lock.
    pub fn lock_boards<B>(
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
        async move {
            calls::lock_boards::<B, BR>(
                repository,
                tx,
                project,
                (LockMode::Shared, LockMode::Exclusive),
            )
            .await
        }
    }

    /// Brings the cards of `work_item` on every board of `project` in line with FR-KBN-004…
    /// 006, after a create, close, reopen, tag application or removal, or card move written in
    /// `tx`. `boards` are every board of the project as [`Self::lock_boards`] returned them,
    /// with S on the boards and X on the columns; the unit holds X on the Work Item. Deletes its
    /// cards in the columns it left and appends it to the bottom of the columns it entered
    /// (FR-KBN-021).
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
            let tag_filter = WorkItemTagFilter {
                wiid: Some(wiid),
                tag: None,
            };
            let tags: BTreeSet<TagId> = work_item_tags::list_locked(
                self.work_item_tags,
                &mut *tx,
                project,
                &tag_filter,
                LockMode::Shared,
            )
            .await?
            .iter()
            .map(planner_domain::entities::WorkItemTag::tag)
            .collect();
            let closed = work_item.closeddt().is_some();
            // Every target column is held X since the boards and columns step.
            let targets: BTreeSet<BoardColumnId> = boards
                .iter()
                .flat_map(|board| target_columns(board, closed, &tags))
                .collect();

            let card_filter = BoardCardFilter {
                wiid: Some(wiid),
                ..BoardCardFilter::default()
            };
            let current = board_cards::list_locked(
                self.cards,
                &mut *tx,
                project,
                &card_filter,
                LockMode::Exclusive,
            )
            .await?;
            let mut present = BTreeSet::new();
            for card in &current {
                if targets.contains(&card.column()) {
                    present.insert(card.column());
                } else {
                    board_cards::delete(self.cards, &mut *tx, project, &card.key()).await?;
                }
            }
            for column in targets.difference(&present) {
                self.append(&mut *tx, project, *column, &[wiid]).await?;
            }
            Ok(())
        }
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
            let mut tagged: BTreeMap<TagId, BTreeSet<WorkItemId>> = BTreeMap::new();
            for column in board.columns() {
                if let BoardColumnKind::Tag(tag) = column.kind {
                    let carrying = self.carrying(&mut *tx, project, tag).await?;
                    tagged.insert(tag, carrying.intersection(&open).copied().collect());
                }
            }
            let any_tag: BTreeSet<WorkItemId> = tagged.values().flatten().copied().collect();
            let mut columns: Vec<_> = board.columns().iter().collect();
            columns.sort_by_key(|c| c.id);
            for column in columns {
                let members: Vec<WorkItemId> = match column.kind {
                    BoardColumnKind::Open => open.difference(&any_tag).copied().collect(),
                    BoardColumnKind::Closed => closed.iter().copied().collect(),
                    BoardColumnKind::Tag(tag) => tagged
                        .get(&tag)
                        .map_or_default(|s| s.iter().copied().collect()),
                };
                self.lock_and_append(&mut *tx, project, column.id, &members)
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
            let entering: Vec<WorkItemId> = carrying.intersection(&open).copied().collect();
            let open_column = board
                .columns()
                .iter()
                .find(|c| c.kind == BoardColumnKind::Open)
                .map(|c| c.id);
            // Both columns are locked X in ascending id (L3) before either is written.
            let mut order: Vec<BoardColumnId> = open_column.into_iter().chain([column]).collect();
            order.sort();
            for id in &order {
                board_columns::get_locked(self.columns, &mut *tx, project, id, LockMode::Exclusive)
                    .await?;
            }
            if let Some(open_column) = open_column {
                for wiid in &entering {
                    let key = planner_domain::entities::BoardCardKey {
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
            let mut removed_tag = None;
            let mut remaining = Vec::new();
            let mut open_column = None;
            for column in board.columns() {
                match column.kind {
                    BoardColumnKind::Tag(tag) if column.id == removed => removed_tag = Some(tag),
                    BoardColumnKind::Tag(tag) => remaining.push(tag),
                    BoardColumnKind::Open => open_column = Some(column.id),
                    BoardColumnKind::Closed => {}
                }
            }
            let (Some(removed_tag), Some(open_column)) = (removed_tag, open_column) else {
                return Ok(None);
            };
            let mut still_tagged = BTreeSet::new();
            for tag in remaining {
                still_tagged.extend(self.carrying(&mut *tx, project, tag).await?);
            }
            let entering: Vec<WorkItemId> = self
                .carrying(&mut *tx, project, removed_tag)
                .await?
                .intersection(open)
                .filter(|wiid| !still_tagged.contains(wiid))
                .copied()
                .collect();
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
        self.columns
            .get_locked(&mut *tx, project, &column, LockMode::Exclusive)
            .await
            .on(board_columns::TABLE)?;
        self.append(tx, project, column, wiids).await
    }

    /// Appends `wiids`, in order, to the bottom of `column`, whose X lock the caller holds:
    /// from `MAX(position) + 1` on, refused when a position would exceed [`MAX_POSITION`]
    /// (FR-KBN-021). `MAX(position)` is a locking read (L7): a plain one would read the snapshot
    /// opened by the permission check, before the wait for the column lock, and miss the cards
    /// appended meanwhile. S suffices, as the X lock on the column already excludes every other
    /// writer of its cards, and S on the covering `ix_board_cards_order` entries reads them
    /// current without the snapshot conflict (1020) a locking read of the clustered rows raises
    /// (local test on MariaDB 11.8.9, 2026-12-02).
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
            .lock_max_position(&mut *tx, project, column, LockMode::Shared)
            .await
            .on(board_cards::TABLE)?;
        let first = first_position(max, wiids.len())?;
        self.cards
            .append(Some(tx), project, column, first, wiids)
            .await
            .on(board_cards::TABLE)
    }
}
