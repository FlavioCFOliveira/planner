//! Two transactions that meet on the cards of a board or on the Work Items of a Sprint, step by step, on
//! the repositories themselves (testing.md, Integration tests; data-integrity-and-concurrency.md L3, L10;
//! rmp #303). Each test ends in a deadlock (1213, `Retryable`) when a read takes an index entry with S or
//! X and its row, or another card, after it, as the first version of the code did.

mod support_repo;

use std::time::Duration;

use planner_data::capabilities::{
    CentralScope, ICreateRepository, IDeleteRepository, IReadRepository, IUpdateRepository,
};
use planner_data::error::DataError;
use planner_data::page::LockMode;
use planner_data::repositories::{
    AssignedTo, IBoardCardRepository, IProjectRepository, IWorkItemRepository,
    IWorkItemTagRepository,
};
use planner_data::source::IDataSource;
use planner_data_mariadb::repositories::central::ProjectRepository;
use planner_data_mariadb::repositories::project::{
    BoardCardRepository, BoardColumnRepository, BoardRepository, ReleaseRepository, TagRepository,
    WorkItemRepository, WorkItemTagRepository,
};
use planner_domain::entities::{BoardCardKey, NewBoard, NewProject, NewTag, WorkItemTag};
use planner_domain::enums::WorkItemKind;
use planner_domain::ids::{BoardColumnId, WorkItemId};
use planner_domain::values::{Name200, ProjectName, TagName};
use support_repo::{Env, Tx, create_release, create_sprint, create_work_item, dt_ms};

/// Time enough for a statement to be waiting for a lock.
const WAITING: Duration = Duration::from_millis(400);

/// A project whose board has the columns `open`, `doing` and `closed`; `open` holds two cards and
/// `doing` three.
struct Board {
    env: Env,
    project: ProjectName,
    cards: BoardCardRepository,
    columns: BoardColumnRepository,
    open: BoardColumnId,
    doing: BoardColumnId,
    in_open: Vec<WorkItemId>,
    in_doing: Vec<WorkItemId>,
}

impl Board {
    async fn new() -> Self {
        let (env, project) = Env::project().await;
        let name = TagName::new("doing").expect("tag name");
        let tag = TagRepository::new(env.pool.clone())
            .create(None, &project, &NewTag::new(name, None, None, None))
            .await
            .expect("tag");
        let new = NewBoard::new(Name200::new("B").expect("name"), [tag]).expect("board");
        let board = BoardRepository::new(env.pool.clone())
            .create(None, &project, &new)
            .await
            .expect("board");
        let columns = BoardColumnRepository::new(env.pool.clone());
        let mut ids = Vec::new();
        for column in new.columns(board) {
            ids.push(
                columns
                    .create(None, &project, &column)
                    .await
                    .expect("column"),
            );
        }
        let kept = columns
            .list_all(
                None,
                &project,
                &planner_data::repositories::BoardColumnFilter::default(),
            )
            .await
            .expect("columns");
        let of = |tagged: bool, literal: &str| {
            kept.iter()
                .find(|c| {
                    c.kind.tag_id().is_some() == tagged && (tagged || c.kind.as_str() == literal)
                })
                .expect("column")
                .id
        };
        let (open, doing) = (of(false, "open"), of(true, "tag"));
        let cards = BoardCardRepository::new(env.pool.clone());
        let mut filled = Vec::new();
        for (column, count) in [(open, 2), (doing, 3)] {
            let mut wiids = Vec::new();
            for _ in 0..count {
                wiids.push(create_work_item(&env, &project, WorkItemKind::Task).await);
            }
            cards
                .append(None, &project, column, 1, &wiids)
                .await
                .expect("append");
            filled.push(wiids);
        }
        let in_doing = filled.pop().expect("doing");
        let in_open = filled.pop().expect("open");
        Self {
            env,
            project,
            cards,
            columns,
            open,
            doing,
            in_open,
            in_doing,
        }
    }

    async fn begin(&self) -> Tx {
        self.env
            .source
            .begin_read_committed()
            .await
            .expect("begin read committed")
    }

    /// The first steps of a card that enters `column`: the column, its last position, the new card.
    async fn enter(&self, tx: &mut Tx, column: BoardColumnId, wiid: WorkItemId) {
        self.columns
            .get_locked(tx, &self.project, &column, LockMode::Exclusive)
            .await
            .expect("lock the column");
        let last = self
            .cards
            .max_position(tx, &self.project, column)
            .await
            .expect("last position")
            .unwrap_or(0);
        self.cards
            .append(Some(tx), &self.project, column, last + 1, &[wiid])
            .await
            .expect("append");
    }

    async fn leave(
        &self,
        tx: &mut Tx,
        column: BoardColumnId,
        wiid: WorkItemId,
    ) -> Result<bool, DataError> {
        let key = BoardCardKey { column, wiid };
        self.cards.delete(Some(tx), &self.project, &key).await
    }
}

/// The last card of `open` goes to `doing` while the last card of `doing` goes to `open`: each has read
/// the last position of the column that the other one leaves, and neither waits.
#[tokio::test]
async fn two_last_cards_that_change_places() {
    let board = Board::new().await;
    let (one, two) = (board.in_open[1], board.in_doing[2]);
    let (mut a, mut b) = (board.begin().await, board.begin().await);
    board.enter(&mut a, board.doing, one).await;
    board.enter(&mut b, board.open, two).await;
    let (left_a, left_b) = tokio::join!(
        board.leave(&mut a, board.open, one),
        board.leave(&mut b, board.doing, two)
    );
    assert!(left_a.expect("the first leaves open"));
    assert!(left_b.expect("the second leaves doing"));
    board.env.commit(a).await;
    board.env.commit(b).await;
}

/// A card dropped at a position of `doing` while the last card of `doing` leaves it, in both orders:
/// the second waits for the first, and both end.
#[tokio::test]
async fn a_card_dropped_in_the_column_that_the_last_card_leaves() {
    // The departure takes the row first; the reorder then waits for it.
    let board = Board::new().await;
    let (dropped, last) = (board.in_open[0], board.in_doing[2]);
    let (mut a, mut b) = (board.begin().await, board.begin().await);
    board.enter(&mut a, board.doing, dropped).await;
    let left = tokio::time::timeout(
        Duration::from_secs(2),
        board.leave(&mut b, board.doing, last),
    )
    .await
    .expect("nothing holds the last card");
    assert!(left.expect("the last card leaves"));
    let (cards, ()) = tokio::join!(
        board
            .cards
            .lock_cards_of_column(&mut a, &board.project, board.doing),
        async {
            tokio::time::sleep(WAITING).await;
            board.env.commit(b).await;
        }
    );
    let wiids: Vec<WorkItemId> = cards
        .expect("no deadlock")
        .iter()
        .map(planner_domain::entities::BoardCard::wiid)
        .collect();
    let mut expected = vec![dropped, board.in_doing[0], board.in_doing[1]];
    expected.sort();
    assert_eq!(wiids, expected, "without the card that left");
    board.env.commit(a).await;

    // The reorder locks the cards first; the departure waits, also while the numbers are written.
    // The test container serves one database set at a time.
    drop(board);
    let board = Board::new().await;
    let (dropped, last) = (board.in_open[0], board.in_doing[2]);
    let (mut a, mut b) = (board.begin().await, board.begin().await);
    board.enter(&mut a, board.doing, dropped).await;
    let locked = board
        .cards
        .lock_cards_of_column(&mut a, &board.project, board.doing)
        .await
        .expect("lock the cards");
    assert_eq!(locked.len(), 4);
    let (left, numbered) = tokio::join!(board.leave(&mut b, board.doing, last), async {
        tokio::time::sleep(WAITING).await;
        let positions = [
            (dropped, 1),
            (board.in_doing[0], 2),
            (board.in_doing[1], 3),
            (last, 4),
        ];
        let done = board
            .cards
            .set_positions(Some(&mut a), &board.project, board.doing, &positions)
            .await;
        board.env.commit(a).await;
        done
    });
    numbered.expect("no deadlock");
    assert!(left.expect("no deadlock"), "the last card leaves then");
    board.env.commit(b).await;
}

/// The statements that lock the cards or the tags of one column or one Work Item read nothing else:
/// they do not wait for the rows of another one, held here. The tables are small and the lists long,
/// for which the optimiser, left alone, reads the whole table.
#[tokio::test]
async fn a_statement_locks_only_what_it_names() {
    let board = Board::new().await;
    let mut many = Vec::new();
    for _ in 0..40 {
        many.push(create_work_item(&board.env, &board.project, WorkItemKind::Task).await);
    }
    let p = &board.project;
    board
        .cards
        .append(None, p, board.doing, 4, &many)
        .await
        .expect("append");
    let tags = TagRepository::new(board.env.pool.clone());
    let applied = WorkItemTagRepository::new(board.env.pool.clone());
    let name = TagName::new("other").expect("tag name");
    let tag = tags
        .create(None, p, &NewTag::new(name, None, None, None))
        .await
        .expect("tag");
    for wiid in [board.in_open[0], many[0]] {
        applied
            .create(None, p, &WorkItemTag::new(wiid, tag))
            .await
            .expect("apply");
    }

    let mut other = board.begin().await;
    let held = board
        .cards
        .lock_cards_of_column(&mut other, p, board.open)
        .await
        .expect("the cards of open");
    assert_eq!(held.len(), 2);
    applied
        .lock_tags_of_work_items(&mut other, p, &[board.in_open[0]], LockMode::Exclusive)
        .await
        .expect("the tags of a Work Item of open");

    let mut tx = board.begin().await;
    tokio::time::timeout(Duration::from_secs(2), async {
        let cards = board
            .cards
            .lock_cards_of_column(&mut tx, p, board.doing)
            .await
            .expect("the cards of doing");
        assert_eq!(cards.len(), 43);
        let positions: Vec<(WorkItemId, u32)> = many.iter().rev().copied().zip(1..).collect();
        board
            .cards
            .set_positions(Some(&mut tx), p, board.doing, &positions)
            .await
            .expect("set the positions of doing");
        let found = applied
            .lock_tags_of_work_items(&mut tx, p, &many, LockMode::Exclusive)
            .await
            .expect("the tags of the others");
        assert_eq!(found.len(), 1);
    })
    .await
    .expect("no wait for the rows of another column or Work Item");
    board.env.rollback(tx).await;
    board.env.rollback(other).await;
}

/// FR-SPR-021 beside a close: the close holds the row of a Work Item of the Sprint and has yet to write
/// it; the deletion reads the Work Items assigned without waiting for that row; the write waits for the
/// deletion. The same reads serve a Release.
#[tokio::test]
async fn the_assigned_work_items_are_read_beside_a_close() {
    let (env, p) = Env::project().await;
    let items = WorkItemRepository::new(env.pool.clone());
    let sprint = create_sprint(&env, &p, "S").await;
    let id = create_work_item(&env, &p, WorkItemKind::Task).await;
    let mut item = items
        .get(None, &p, &id)
        .await
        .expect("get")
        .expect("exists");
    item.set_sprint(Some(sprint)).expect("assign");
    assert!(items.update(None, &p, &item).await.expect("update"));

    // The Sprint units run at REPEATABLE READ, a close at READ COMMITTED.
    let mut deletion = env.begin().await;
    let mut close = env.source.begin_read_committed().await.expect("begin");
    let mut item = items
        .get_locked(&mut close, &p, &id, LockMode::Exclusive)
        .await
        .expect("lock")
        .expect("exists");
    let reads = async |tx: &mut Tx| {
        let assigned = items
            .lock_ids_assigned(tx, &p, AssignedTo::Sprint(sprint), LockMode::Shared)
            .await
            .expect("read the Work Items assigned");
        let open = items
            .lock_open_of_sprint(tx, &p, sprint, LockMode::Shared)
            .await
            .expect("read the open ones");
        (assigned, open)
    };
    let found = tokio::time::timeout(Duration::from_secs(2), reads(&mut deletion))
        .await
        .expect("the read waits for no row");
    assert_eq!(found, (vec![id], vec![id]));
    item.close(dt_ms(2026, 12, 29, (1, 2, 3), 4))
        .expect("close");
    let (written, ()) = tokio::join!(items.update(Some(&mut close), &p, &item), async {
        tokio::time::sleep(WAITING).await;
        env.rollback(deletion).await;
    });
    assert!(written.expect("no deadlock"));
    env.commit(close).await;
}

/// `lock_if_free` never waits: false at once while a write holds the project S, and nothing is then in
/// the way of another write; X when it is free.
#[tokio::test]
async fn a_project_is_locked_only_when_it_is_free() {
    let env = Env::central().await;
    let projects = ProjectRepository::new(env.pool.clone());
    let name = ProjectName::new("beta").expect("name");
    let id = projects
        .create(None, &CentralScope, &NewProject::new(name))
        .await
        .expect("create");
    let soon = Duration::from_secs(1);
    let shared = async |tx: &mut Tx| {
        projects
            .get_locked(tx, &CentralScope, &id, LockMode::Shared)
            .await
            .map(|row| row.is_some())
    };

    let mut writer = env.begin().await;
    assert!(shared(&mut writer).await.expect("the writer"));
    let mut asking = env.source.begin_read_committed().await.expect("begin");
    let free = tokio::time::timeout(soon, projects.lock_if_free(&mut asking, id))
        .await
        .expect("at once")
        .expect("no error");
    assert!(!free, "a write is in progress");
    let mut next = env.begin().await;
    let went_on = tokio::time::timeout(soon, shared(&mut next))
        .await
        .expect("the next write does not queue");
    assert!(went_on.expect("the next writer"));
    env.rollback(next).await;
    env.rollback(writer).await;
    env.rollback(asking).await;

    let mut asking = env.source.begin_read_committed().await.expect("begin");
    assert!(projects.lock_if_free(&mut asking, id).await.expect("free"));
    let mut writer = env.begin().await;
    let waits = tokio::time::timeout(WAITING, shared(&mut writer)).await;
    assert!(waits.is_err(), "a write waits for the lock taken");
    env.rollback(asking).await;
}

/// The deadlocks (1213) the server has detected since it started. `Retryable` is also a lock wait that
/// timed out (1205), so a test that expects a deadlock counts them here.
async fn deadlocks(tx: &mut Tx) -> u64 {
    let (_, count): (String, String) = sqlx::query_as("SHOW GLOBAL STATUS LIKE 'Innodb_deadlocks'")
        .fetch_one(&mut **tx)
        .await
        .expect("read the counter");
    count.parse().expect("a number")
}

/// The write of a close locks S the Release of the Work Item: `closeddt` is in the index of its foreign
/// key, so the server checks it again, and so for the Sprint. A close that took that row only then
/// deadlocks with the deletion of the Release, which holds it X and reads the entries of its Work Items
/// (first half, the order of release 0.2.0); one that takes it before the Work Item does not (L3).
#[tokio::test]
async fn a_close_locks_its_release_before_the_work_item() {
    let (env, p) = Env::project().await;
    let items = WorkItemRepository::new(env.pool.clone());
    let releases = ReleaseRepository::new(env.pool.clone());
    let release = create_release(&env, &p, "R").await;
    let id = create_work_item(&env, &p, WorkItemKind::Task).await;
    let mut item = items
        .get(None, &p, &id)
        .await
        .expect("get")
        .expect("exists");
    item.set_release(Some(release)).expect("assign");
    assert!(items.update(None, &p, &item).await.expect("update"));
    item.close(dt_ms(2026, 12, 29, (1, 2, 3), 4))
        .expect("close");
    let begin = async || env.source.begin_read_committed().await.expect("begin");
    let to = AssignedTo::Release(release);

    let (mut deletion, mut close) = (begin().await, begin().await);
    let before = deadlocks(&mut deletion).await;
    releases
        .get_locked(&mut deletion, &p, &release, LockMode::Exclusive)
        .await
        .expect("the deletion holds the Release");
    items
        .get_locked(&mut close, &p, &id, LockMode::Exclusive)
        .await
        .expect("the close holds the Work Item");
    let (written, assigned) = tokio::join!(items.update(Some(&mut close), &p, &item), async {
        tokio::time::sleep(WAITING).await;
        items
            .lock_ids_assigned(&mut deletion, &p, to, LockMode::Shared)
            .await
    });
    assert!(written.is_err() != assigned.is_err(), "one victim");
    env.rollback(close).await;
    env.rollback(deletion).await;

    let (mut deletion, mut close) = (begin().await, begin().await);
    assert_eq!(deadlocks(&mut deletion).await, before + 1, "a deadlock");
    releases
        .get_locked(&mut close, &p, &release, LockMode::Shared)
        .await
        .expect("the close holds the Release first");
    items
        .get_locked(&mut close, &p, &id, LockMode::Exclusive)
        .await
        .expect("then the Work Item");
    let (held, written) = tokio::join!(
        releases.get_locked(&mut deletion, &p, &release, LockMode::Exclusive),
        async {
            tokio::time::sleep(WAITING).await;
            let written = items.update(Some(&mut close), &p, &item).await;
            env.commit(close).await;
            written
        }
    );
    assert!(written.expect("the close"));
    held.expect("the deletion waited for it");
    let assigned = items
        .lock_ids_assigned(&mut deletion, &p, to, LockMode::Shared)
        .await
        .expect("read");
    assert_eq!(assigned, [id]);
    assert_eq!(deadlocks(&mut deletion).await, before + 1, "no other one");
    env.rollback(deletion).await;
}
