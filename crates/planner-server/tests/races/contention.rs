//! Many users at once on one project (testing.md, Integration tests, Contention; data-integrity-and-
//! concurrency.md L3, L10…L12; rmp #303, #304, #306).
//!
//! Each test runs service calls of the real server from several tasks at the same time and asserts
//! that no call ends in `INTERNAL`, `RETRY_EXHAUSTED` or `POOL_EXHAUSTED`
//! ([`race_support::assert_no_failure`]), that no statement was the victim of a deadlock,
//! and that what the rules promise holds in the database afterwards. Each prints one `RACE` line with
//! its transactions and retries. `deadlocks.rs` and `concurrency.rs` run pairs of calls instead.

use crate::{race_support, support};

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{
    BoardPatch, BoardReadInput, BoardSummary, CardMoveInput, ColumnOrderInput, FilterInput,
    NewBoardInput, NewTagInput, NewWorkItemInput, PageInput, PlanningListInput, TagPatch,
    WorkItemPatch,
};
use planner_business_contracts::error::{BusinessError, Code};
use planner_business_contracts::services::audit::IAuditService;
use planner_business_contracts::services::boards::IBoardService;
use planner_business_contracts::services::registry::IServices;
use planner_business_contracts::services::tags::ITagService;
use planner_business_contracts::services::work_items::IWorkItemService;
use planner_data::capabilities::{CentralScope, ICreateRepository, IReadRepository};
use planner_data::page::{LockMode, Order, PageRequest};
use planner_data::query::AuditQuery;
use planner_data::repositories::{
    BlockingFilter, BoardCardFilter, IProjectAuditLogRepository, IProjectRepository,
    IWorkItemTagRepository, ProjectAuditLogFilter, WorkItemFilter,
};
use planner_data_mariadb::repositories::central::ProjectRepository;
use planner_data_mariadb::repositories::project::{
    BlockingRepository, BoardCardRepository, BoardColumnRepository, ProjectAuditLogRepository,
    TagRepository, WorkItemRepository, WorkItemTagRepository,
};
use planner_domain::entities::{NewAuditEntry, NewTag};
use planner_domain::enums::{AuditAction, BoardColumnKind, ProjectAuditEntity};
use planner_domain::ids::{BoardColumnId, UserId, WorkItemId};
use planner_domain::time::UtcDateTimeMs;
use planner_domain::values::{DeviceId, ProjectName, TagName, TagValue};
use race_support::{Counts, Direct, Tally, assert_no_failure, count_transactions, outcome};
use support::TestServer;
use tokio::task::JoinSet;

/// The project of every test.
const P: &str = "crowd";

/// Tasks that call the services at the same time.
const WORKERS: u32 = 12;

/// A server with the project [`P`] and a token caller of its owner.
struct World {
    server: TestServer,
    owner: Caller,
    direct: Direct,
}

/// A sequence of numbers, the same for the same seed.
struct Numbers(u64);

impl Numbers {
    fn next(&mut self, below: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(self.0 >> 33).expect("31 bits") % below
    }

    fn of<T: Copy>(&mut self, items: &[T]) -> T {
        items[self.next(items.len())]
    }
}

/// `value` as a field of an input that was given.
#[allow(
    clippy::needless_pass_by_value,
    clippy::unnecessary_wraps,
    reason = "the fields of the inputs are optional texts"
)]
fn text(value: impl ToString) -> Option<String> {
    Some(value.to_string())
}

fn project() -> ProjectName {
    ProjectName::new(P).expect("project name")
}

impl World {
    async fn start() -> Arc<Self> {
        count_transactions();
        let server = TestServer::start_over(race_support::SET, |_| {}, |_| {}).await;
        let admin = server.admin("admin-1").await;
        let owner = server.user("owner-1").await;
        let admin_session = server.session(admin).await;
        server.create_project(&admin_session, P, &[owner]).await;
        let token = server.token(owner).await;
        let owner = server.token_caller(&token).await;
        let direct = Direct::open(&server).await;
        Arc::new(Self {
            server,
            owner,
            direct,
        })
    }

    async fn create(&self, kind: &str, parent: Option<u32>) -> Result<u32, BusinessError> {
        let input = NewWorkItemInput {
            kind: text(kind),
            title: text("Of the crowd"),
            desc: text("A Work Item of a contention test."),
            parent: parent.map(|id| id.to_string()),
            ..NewWorkItemInput::default()
        };
        self.server
            .services()
            .work_items()
            .create_work_item(&self.owner, P, &input)
            .await
            .map(|view| view.item.id.get())
    }

    async fn item(&self, kind: &str) -> u32 {
        self.create(kind, None)
            .await
            .unwrap_or_else(|e| panic!("create a {kind}: {}", e.detail()))
    }

    async fn tag(&self, name: &str) -> u16 {
        let input = NewTagInput {
            name: text(name),
            ..NewTagInput::default()
        };
        self.server
            .services()
            .tags()
            .create_tag(&self.owner, P, &input)
            .await
            .unwrap_or_else(|e| panic!("create tag {name}: {}", e.detail()))
            .id
            .get()
    }

    async fn board(&self, name: &str, tags: &[u16]) -> Result<BoardSummary, BusinessError> {
        let input = NewBoardInput {
            name: text(name),
            tags: tags.iter().map(ToString::to_string).collect(),
        };
        self.server
            .services()
            .boards()
            .create_board(&self.owner, P, &input)
            .await
    }

    /// Moves the card of `wiid` to `to`; with `after`, immediately after that card.
    async fn move_card(
        &self,
        board: u16,
        wiid: u32,
        to: u16,
        after: Option<u32>,
    ) -> Result<(), BusinessError> {
        let input = CardMoveInput {
            wiid: text(wiid),
            from: None,
            to: text(to),
            anchor: after.map(|id| id.to_string()),
            place: after.map(|_| "after".to_owned()),
        };
        self.server
            .services()
            .boards()
            .move_card(&self.owner, P, board, &input)
            .await
            .map(|_| ())
    }

    async fn reorder(
        &self,
        board: u16,
        column: u16,
        wiid: u32,
        place: &str,
    ) -> Result<(), BusinessError> {
        let input = ColumnOrderInput {
            wiids: Vec::new(),
            wiid: text(wiid),
            place: text(place),
        };
        self.server
            .services()
            .boards()
            .reorder_column(&self.owner, P, board, column, &input)
            .await
            .map(|_| ())
    }

    async fn close(&self, wiid: u32) -> Result<(), BusinessError> {
        self.server
            .services()
            .work_items()
            .close_work_item(&self.owner, P, wiid)
            .await
            .map(|_| ())
    }

    async fn reopen(&self, wiid: u32) -> Result<(), BusinessError> {
        self.server
            .services()
            .work_items()
            .reopen_work_item(&self.owner, P, wiid)
            .await
            .map(|_| ())
    }

    async fn delete(&self, wiid: u32) -> Result<(), BusinessError> {
        self.server
            .services()
            .work_items()
            .delete_work_item(&self.owner, P, wiid)
            .await
    }

    /// The cards of `column` in card order, each with its position.
    async fn cards(&self, column: u16) -> Vec<(u32, u32)> {
        let filter = BoardCardFilter {
            column: Some(BoardColumnId::new(column)),
            wiid: None,
        };
        let mut cards: Vec<(u32, u32)> = BoardCardRepository::new(self.direct.pool())
            .list_all(None, &project(), &filter)
            .await
            .expect("read the cards")
            .iter()
            .map(|c| (c.wiid().get(), c.position()))
            .collect();
        cards.sort_by_key(|(wiid, position)| (*position, *wiid));
        cards
    }

    /// Asserts that every column holds the cards of its rule, each at a position of its own.
    async fn check_boards(&self, what: &str) {
        let violations = self.direct.card_violations(&project()).await;
        assert!(violations.contents.is_empty(), "{what}: {violations:#?}");
        assert!(violations.positions.is_empty(), "{what}: {violations:#?}");
    }
}

/// The columns of `board` in board order: `open`, the tag columns, `closed`.
fn columns(board: &BoardSummary) -> Vec<u16> {
    board.columns.iter().map(|c| c.id.get()).collect()
}

/// Waits for every task of `tasks`, whose results are the operation and its outcome, and prints the
/// report; asserts that no deadlock was detected.
async fn finish(world: &World, name: &str, mut tasks: JoinSet<Tally>, counts: Counts<'_>) {
    let mut all = Tally::default();
    while let Some(done) = tasks.join_next().await {
        all.merge(done.expect("a worker panicked"));
    }
    let counts = counts.finish();
    all.report(name, counts);
    if counts.deadlocks != 0 {
        let latest = race_support::latest_deadlock(&world.server).await;
        panic!("{name}: no deadlock (1213): {counts:?}\n{latest}");
    }
}

/// Counts the outcome of `operation`, which may be a refusal of a rule but no failure.
#[track_caller]
fn record<T>(tally: &mut Tally, operation: &str, result: &Result<T, BusinessError>) {
    assert_no_failure(operation, result);
    tally.add(operation, outcome(result));
}

/// rmp #303: cards of one board created, moved with and without a position, closed, reopened, tagged and
/// reordered by many users at once. A reorder waits for its turn and succeeds; every column ends with
/// the cards of its rule, each at its own position, and a reorder after it all numbers its column
/// from 1 to n.
#[tokio::test(flavor = "multi_thread")]
async fn one_board_moved_filled_closed_and_reordered_at_once() {
    let world = World::start().await;
    let (doing, review) = (world.tag("doing").await, world.tag("review").await);
    let board = world.board("main", &[doing, review]).await.expect("board");
    world.board("second", &[review]).await.expect("board");
    let (id, ids) = (board.id.get(), columns(&board));
    let [open, in_doing, in_review, closed] = ids[..] else {
        panic!("four columns: {ids:?}");
    };
    // The cards that the reorders name stay in `doing`; those of each worker move.
    let mut stay = Vec::new();
    for _ in 0..40 {
        let wiid = world.item("task").await;
        world
            .move_card(id, wiid, in_doing, None)
            .await
            .expect("move");
        stay.push(wiid);
    }
    let counts = Counts::start(&world.server);
    let mut tasks = JoinSet::new();
    for worker in 0..WORKERS {
        let (world, stay) = (Arc::clone(&world), stay.clone());
        tasks.spawn(async move {
            let mut numbers = Numbers(u64::from(worker) + 1);
            let mut tally = Tally::default();
            let mut mine = Vec::new();
            for _ in 0..3 {
                mine.push(world.item("task").await);
            }
            for _ in 0..25 {
                let wiid = numbers.of(&mine);
                match numbers.next(10) {
                    0..=3 => {
                        let to = numbers.of(&[open, in_doing, in_review, closed]);
                        let moved = world.move_card(id, wiid, to, None).await;
                        record(&mut tally, "move", &moved);
                    }
                    4 => {
                        let anchor = numbers.of(&stay);
                        let moved = world.move_card(id, wiid, in_doing, Some(anchor)).await;
                        record(&mut tally, "move to a position", &moved);
                    }
                    5 => {
                        let created = world.create("task", None).await;
                        record(&mut tally, "create", &created);
                        mine.extend(created);
                    }
                    6 => record(&mut tally, "close", &world.close(wiid).await),
                    7 => record(&mut tally, "reopen", &world.reopen(wiid).await),
                    _ => {
                        let place = numbers.of(&["start", "end"]);
                        let done = world.reorder(id, in_doing, numbers.of(&stay), place).await;
                        record(&mut tally, "reorder", &done);
                        assert!(done.is_ok(), "a reorder succeeds: {}", outcome(&done));
                    }
                }
            }
            tally
        });
    }
    finish(&world, "one_board", tasks, counts).await;
    world.check_boards("after the crowd").await;

    let cards = world.cards(in_doing).await;
    let last = cards.last().expect("cards").0;
    world
        .reorder(id, in_doing, last, "start")
        .await
        .expect("a last reorder");
    let after = world.cards(in_doing).await;
    let mut expected: Vec<u32> = cards.iter().map(|(wiid, _)| *wiid).collect();
    expected.rotate_right(1);
    let numbered: Vec<(u32, u32)> = expected.into_iter().zip(1..).collect();
    assert_eq!(after, numbered, "FR-KBN-043: the order, numbered 1 to n");
}

/// FR-KBN-026, FR-KBN-021: cards put at one place of a column again and again, each immediately
/// after the same card, by several users at once and then by one. The last one put there is the
/// nearest; the other cards keep their order; the column is numbered from 1 to n.
#[tokio::test(flavor = "multi_thread")]
async fn cards_put_again_and_again_at_one_place() {
    let world = World::start().await;
    let doing = world.tag("doing").await;
    let board = world.board("main", &[doing]).await.expect("board");
    let (id, column) = (board.id.get(), columns(&board)[1]);
    let mut fixed = Vec::new();
    for _ in 0..6 {
        let wiid = world.item("task").await;
        world.move_card(id, wiid, column, None).await.expect("move");
        fixed.push(wiid);
    }
    let anchor = fixed[1];
    let counts = Counts::start(&world.server);
    let mut tasks = JoinSet::new();
    for _ in 0..WORKERS {
        let world = Arc::clone(&world);
        tasks.spawn(async move {
            let mut tally = Tally::default();
            for _ in 0..4 {
                let wiid = world.item("task").await;
                let moved = world.move_card(id, wiid, column, Some(anchor)).await;
                record(&mut tally, "move to a position", &moved);
                assert!(moved.is_ok());
            }
            tally
        });
    }
    finish(&world, "one_place", tasks, counts).await;
    let mut put = Vec::new();
    for _ in 0..8 {
        let wiid = world.item("task").await;
        world
            .move_card(id, wiid, column, Some(anchor))
            .await
            .expect("move");
        put.insert(0, wiid);
    }
    let cards = world.cards(column).await;
    let positions: Vec<u32> = cards.iter().map(|(_, position)| *position).collect();
    let count = 6 + WORKERS * 4 + 8;
    assert_eq!(positions, (1..=count).collect::<Vec<_>>());
    let order: Vec<u32> = cards.iter().map(|(wiid, _)| *wiid).collect();
    assert_eq!(order[..2], fixed[..2]);
    assert_eq!(order[2..10], put[..], "the last one put is the nearest");
    assert_eq!(order[order.len() - 4..], fixed[2..]);
    world.check_boards("one place").await;
}

/// L3: a reorder locks one column. While the `open` column of a board is held, a reorder of a
/// column of another board, and moves between the other columns, go on; what needs the column waits.
#[tokio::test(flavor = "multi_thread")]
async fn the_lock_of_a_column_stops_no_other_column() {
    let world = World::start().await;
    let (doing, review) = (world.tag("doing").await, world.tag("review").await);
    let first = world.board("first", &[doing, review]).await.expect("board");
    let second = world.board("second", &[]).await.expect("board");
    let (one, two) = (world.item("task").await, world.item("task").await);
    let (first_id, second_id) = (first.id.get(), second.id.get());
    let (of_first, of_second) = (columns(&first), columns(&second));
    world
        .move_card(first_id, one, of_first[1], None)
        .await
        .expect("move to doing");

    let mut held = world.direct.begin().await;
    BoardColumnRepository::new(world.direct.pool())
        .get_locked(
            &mut held,
            &project(),
            &BoardColumnId::new(of_first[0]),
            LockMode::Exclusive,
        )
        .await
        .expect("lock the open column of the first board");
    // Far below the 5 s lock wait timeout: these wait for nothing.
    let soon = Duration::from_secs(2);
    tokio::time::timeout(soon, async {
        world
            .reorder(second_id, of_second[0], two, "start")
            .await
            .expect("reorder another board");
        world
            .move_card(first_id, one, of_first[2], None)
            .await
            .expect("move between two other columns");
    })
    .await
    .expect("neither needs the column that is held");
    let waits = tokio::time::timeout(
        Duration::from_millis(500),
        world.reorder(first_id, of_first[0], two, "end"),
    )
    .await;
    assert!(waits.is_err(), "a reorder of the column held waits");
    world.direct.rollback(held).await;
    world.check_boards("after the lock").await;
}

/// L11: a board created and changed while Work Items are created, closed and tagged holds every one of
/// them, whatever came first: the operation on the board runs alone in the project.
#[tokio::test(flavor = "multi_thread")]
async fn boards_created_while_work_items_change() {
    let world = World::start().await;
    let doing = world.tag("doing").await;
    let counts = Counts::start(&world.server);
    let mut tasks = JoinSet::new();
    for worker in 0..WORKERS {
        let world = Arc::clone(&world);
        tasks.spawn(async move {
            let mut tally = Tally::default();
            if worker == 0 {
                // The first board of a project is created beside Work Items too.
                for n in 0..8 {
                    let created = world.board(&format!("board{n}"), &[]).await;
                    record(&mut tally, "create a board", &created);
                    let board = created.expect("a board").id.get();
                    let boards = world.server.services().boards();
                    let configuration = boards
                        .board_configuration(&world.owner, P, board)
                        .await
                        .expect("configuration");
                    let patch = BoardPatch {
                        name: None,
                        tags: Some(vec![doing.to_string()]),
                        base: Some(Some(configuration.board.base())),
                    };
                    let changed = boards.update_board(&world.owner, P, board, &patch).await;
                    record(&mut tally, "add a column", &changed);
                }
                return tally;
            }
            for _ in 0..10 {
                let wiid = world.item("task").await;
                let applied = world
                    .server
                    .services()
                    .work_items()
                    .apply_tag(&world.owner, P, wiid, &doing.to_string())
                    .await;
                record(&mut tally, "apply", &applied);
                record(&mut tally, "close", &world.close(wiid).await);
            }
            tally
        });
    }
    finish(&world, "boards_created", tasks, counts).await;
    world.check_boards("after the boards").await;
}

/// rmp #306: blocking links added and removed, with the Work Items at their ends closed, reopened,
/// deleted, given a parent and moved, by many users at once and over a few Work Items, so that they
/// meet. No deadlock; and no rule is broken by two at once: no closed Work Item has an open Issue that
/// blocks it (BR-CLS-002, FR-CLS-003, FR-CLS-004) or an open child (BR-CLS-001, FR-CLS-002), and the
/// links have no cycle (FR-WI-023).
#[tokio::test(flavor = "multi_thread")]
async fn links_change_while_their_ends_are_closed() {
    let world = World::start().await;
    world.board("main", &[]).await.expect("board");
    let mut issues = Vec::new();
    let mut others = Vec::new();
    for _ in 0..5 {
        issues.push(world.item("issue").await);
        others.push(world.item("task").await);
        others.push(world.item("defect").await);
    }
    let parents: Vec<u32> = others.iter().skip(1).step_by(2).copied().collect();
    let children: Vec<u32> = others.iter().step_by(2).copied().collect();
    let counts = Counts::start(&world.server);
    let mut tasks = JoinSet::new();
    for worker in 0..WORKERS {
        let world = Arc::clone(&world);
        let (issues, others) = (issues.clone(), others.clone());
        let (parents, children) = (parents.clone(), children.clone());
        tasks.spawn(async move {
            let mut numbers = Numbers(u64::from(worker) + 100);
            let mut tally = Tally::default();
            let all: Vec<u32> = issues.iter().chain(&others).copied().collect();
            for _ in 0..40 {
                let items = world.server.services().work_items();
                let (issue, end) = (numbers.of(&issues), numbers.of(&all));
                match numbers.next(12) {
                    0..=3 => {
                        let added = items.add_blocking(&world.owner, P, issue, end).await;
                        record(&mut tally, "add a link", &added);
                    }
                    4..=5 => {
                        let removed = items.remove_blocking(&world.owner, P, issue, end).await;
                        record(&mut tally, "remove a link", &removed);
                    }
                    6..=8 => record(&mut tally, "close", &world.close(end).await),
                    9..=10 => record(&mut tally, "reopen", &world.reopen(end).await),
                    _ => {
                        let patch = WorkItemPatch {
                            parent: Some(text(numbers.of(&parents))),
                            ..WorkItemPatch::default()
                        };
                        let child = numbers.of(&children);
                        let changed = items.update_work_item(&world.owner, P, child, &patch).await;
                        record(&mut tally, "change the parent", &changed);
                        let own = world.create("issue", None).await.expect("create");
                        let linked = items.add_blocking(&world.owner, P, own, end).await;
                        record(&mut tally, "add a link", &linked);
                        record(&mut tally, "delete", &world.delete(own).await);
                    }
                }
            }
            tally
        });
    }
    finish(&world, "links", tasks, counts).await;

    let items: BTreeMap<WorkItemId, (bool, Option<WorkItemId>)> =
        WorkItemRepository::new(world.direct.pool())
            .list_all(None, &project(), &WorkItemFilter::default())
            .await
            .expect("read the Work Items")
            .iter()
            .map(|w| (w.id, (w.closeddt().is_some(), w.parent().map(|p| p.id))))
            .collect();
    for (wiid, (closed, parent)) in &items {
        if let Some(parent) = parent {
            assert!(
                *closed || !items[parent].0,
                "open {wiid:?} in closed {parent:?}"
            );
        }
    }
    let mut blocks: BTreeMap<WorkItemId, BTreeSet<WorkItemId>> = BTreeMap::new();
    for link in BlockingRepository::new(world.direct.pool())
        .list_all(None, &project(), &BlockingFilter { involving: None })
        .await
        .expect("read the links")
    {
        let (issue, held) = (link.blocker(), link.blocked());
        assert!(
            items[&issue].0 || !items[&held].0,
            "open {issue:?} blocks closed {held:?}"
        );
        blocks.entry(issue).or_default().insert(held);
    }
    // Without a cycle, taking away again and again those that nothing left blocks ends with none.
    while !blocks.is_empty() {
        let blocked: BTreeSet<WorkItemId> = blocks.values().flatten().copied().collect();
        let before = blocks.len();
        blocks.retain(|blocker, _| blocked.contains(blocker));
        assert!(blocks.len() < before, "a cycle among {blocks:?}");
    }
    world.check_boards("after the links").await;
}

/// `count` entries of the project audit log, as an operation writes them.
fn entries(count: usize) -> Vec<NewAuditEntry<ProjectAuditEntity>> {
    let entry = NewAuditEntry::new(
        UtcDateTimeMs::from_millis(planner_testkit::clock::now().get()).expect("whole seconds"),
        UserId::new(1).expect("id"),
        DeviceId::new("GUI").expect("device"),
        AuditAction::Create,
        ProjectAuditEntity::WorkItem,
        1,
        None,
    )
    .expect("entry");
    vec![entry; count]
}

/// More entries than a total counts before the reader stores the count.
const MANY: usize = 5_200;

impl World {
    /// A write of the project in progress: its transaction, with the project held S as the permission
    /// check of every write holds it, and `count` entries of the log written.
    async fn write_in_progress(&self, count: usize) -> race_support::Tx {
        let projects = ProjectRepository::new(self.direct.pool());
        let id = projects
            .find_by_name(None, &project())
            .await
            .expect("read")
            .expect("the project")
            .id;
        let mut tx = self.direct.begin().await;
        projects
            .get_locked(&mut tx, &CentralScope, &id, LockMode::Shared)
            .await
            .expect("lock")
            .expect("the project");
        self.log()
            .create_many(Some(&mut tx), &project(), &entries(count))
            .await
            .expect("write the log");
        tx
    }

    fn log(&self) -> ProjectAuditLogRepository {
        ProjectAuditLogRepository::new(self.direct.pool())
    }

    /// The total that a page of the audit log gives.
    async fn total(&self) -> u32 {
        let input = PlanningListInput {
            page: PageInput {
                limit: text(1),
                ..PageInput::default()
            },
            ..PlanningListInput::default()
        };
        self.server
            .services()
            .audit()
            .project_audit(&self.owner, P, &input)
            .await
            .expect("read the audit log")
            .page
            .total
    }

    /// The entries of the log, counted one by one, and how many of them a total still counts.
    async fn counted(&self) -> (u32, u32) {
        let log = self.log();
        let all = log
            .list_all(None, &project(), &ProjectAuditLogFilter {})
            .await
            .expect("every entry")
            .len();
        let request = PageRequest {
            offset: 0,
            limit: 1,
            order: Order::Desc,
        };
        let page = log
            .page(None, &project(), &AuditQuery::default(), &request)
            .await
            .expect("a page");
        (u32::try_from(all).expect("few"), page.counted)
    }
}

/// D34: an entry whose id came before those of others and that commits after them is in the total,
/// though the log was read meanwhile with more entries than a total counts: the count is stored only
/// when no write is in progress. The page and the next write wait for nothing (L11).
#[tokio::test(flavor = "multi_thread")]
async fn an_entry_that_commits_late_is_counted() {
    let world = World::start().await;
    let soon = Duration::from_secs(2);
    for round in 0..3 {
        let (before, _) = world.counted().await;
        // The slow write takes its id first.
        let slow = world.write_in_progress(1).await;
        world
            .log()
            .create_many(None, &project(), &entries(MANY))
            .await
            .expect("later entries");
        let many = u32::try_from(MANY).expect("few");
        let total = tokio::time::timeout(soon, world.total())
            .await
            .expect("the page does not wait for the write in progress");
        assert_eq!(total, before + many, "round {round}: without the slow one");
        let (_, counted) = world.counted().await;
        assert!(
            counted >= many,
            "round {round}: nothing is stored: {counted}"
        );
        // A page is read and a new write starts at the same moment, again and again.
        for _ in 0..5 {
            let (_, created) = tokio::time::timeout(soon, async {
                tokio::join!(world.total(), world.create("task", None))
            })
            .await
            .expect("a new write does not queue behind the reader");
            created.expect("create");
        }
        world.direct.commit(slow).await;

        // Nothing is in progress: the count is stored, and the late entry is in it.
        let total = world.total().await;
        let (all, counted) = world.counted().await;
        assert_eq!((total, counted), (all, 0), "round {round}");
        assert_eq!(all, before + many + 1 + 5);
        assert_eq!(
            world.total().await,
            all,
            "round {round}: from the count stored"
        );
    }
}

/// rmp #304, FR-PLT-025, FR-PLT-029, FR-KBN-035: the totals of the audit log and the counts of a board
/// are those of the rows after concurrent writes, refused ones and deletions, while the log is read
/// and its count is stored, several times, beside them.
#[allow(
    clippy::too_many_lines,
    reason = "readers, writers and what must hold after them, read top to bottom"
)]
#[tokio::test(flavor = "multi_thread")]
async fn the_totals_stay_exact_while_a_project_is_written() {
    let world = World::start().await;
    let doing = world.tag("doing").await;
    let board = world.board("main", &[doing]).await.expect("board");
    let counts = Counts::start(&world.server);
    let mut tasks = JoinSet::new();
    let (done, _) = tokio::sync::watch::channel(false);
    for _ in 0..3 {
        // Readers: a total never goes back.
        let (world, done) = (Arc::clone(&world), done.subscribe());
        tasks.spawn(async move {
            let mut last = 0;
            while !*done.borrow() {
                let total = world.total().await;
                assert!(total >= last, "{total} after {last}");
                last = total;
            }
            Tally::default()
        });
    }
    // The point up to which the log is counted, as the database has it, again and again.
    // The loop ends when `true` is sent, or when a panic drops the sender.
    let ended = done.subscribe();
    let mut root = world.server.root().await;
    let points = tokio::spawn(async move {
        let mut points = BTreeSet::new();
        while matches!(ended.has_changed(), Ok(false)) {
            let point = root
                .count("SELECT CAST(upto_id AS SIGNED) FROM planner_crowd.audit_checkpoint WHERE id = 1")
                .await;
            points.insert(point);
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        root.close().await;
        points
    });
    let mut writers = JoinSet::new();
    {
        // A log that grows past the limit again and again, each time with an older id still to come.
        let world = Arc::clone(&world);
        writers.spawn(async move {
            for _ in 0..6 {
                let slow = world.write_in_progress(1).await;
                let large = world.write_in_progress(MANY).await;
                world.direct.commit(large).await;
                tokio::time::sleep(Duration::from_millis(30)).await;
                world.direct.commit(slow).await;
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            Tally::default()
        });
    }
    for _ in 0..4 {
        let world = Arc::clone(&world);
        writers.spawn(async move {
            let mut tally = Tally::default();
            for n in 0..12 {
                let wiid = world.item("task").await;
                record(&mut tally, "close", &world.close(wiid).await);
                // Refused after its locks: rolled back.
                let again = world.close(wiid).await;
                assert_eq!(again.expect_err("closed").code(), Code::ClsAlreadyClosed);
                if n % 3 == 0 {
                    record(&mut tally, "delete", &world.delete(wiid).await);
                } else if n % 3 == 1 {
                    record(&mut tally, "reopen", &world.reopen(wiid).await);
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            tally
        });
    }
    let mut written = Tally::default();
    while let Some(tally) = writers.join_next().await {
        written.merge(tally.expect("a writer panicked"));
    }
    done.send_replace(true);
    tasks.spawn(async move { written });
    finish(&world, "totals", tasks, counts).await;
    let points = points.await.expect("the points");
    eprintln!("RACE totals: points stored beside the writers: {points:?}");
    assert!(
        points.len() >= 3,
        "it advances while they write: {points:?}"
    );

    let total = world.total().await;
    let (all, _) = world.counted().await;
    assert_eq!(total, all);
    assert_eq!(world.total().await, all);
    assert!(world.counted().await.1 < 5_000, "a count is stored");

    // With a filter that every Work Item meets, and without: the counts are the cards.
    for filter in [vec![], vec![("kind".to_owned(), "task".to_owned())]] {
        let input = BoardReadInput {
            filter: FilterInput { pairs: filter },
            ..BoardReadInput::default()
        };
        let view = world
            .server
            .services()
            .boards()
            .get_board(&world.owner, P, board.id.get(), &input)
            .await
            .expect("read the board");
        for column in &view.columns {
            let cards = world.cards(column.id.get()).await.len();
            assert_eq!(usize::try_from(column.count).expect("few"), cards);
            if column.kind == BoardColumnKind::Closed {
                assert!(cards > 0, "closed Work Items are left");
            }
        }
    }
}

/// BR-TAG-003, FR-TAG-019: a tag applied while another tag of its name, which the Work Item has,
/// gets another value. The application reads the tags of the name in the order of their values and is
/// made to wait in the middle of them by a tag being created there; the edit moves the other tag
/// from after that place to before it. An edit that did not wait for the application would hide the
/// tag from it, and the Work Item would keep both.
#[tokio::test(flavor = "multi_thread")]
async fn a_tag_applied_while_another_of_its_name_changes_value() {
    let world = World::start().await;
    let tags = world.server.services().tags();
    let scoped = async |value: &str| {
        let input = NewTagInput {
            name: text("prio"),
            value: text(value),
            ..NewTagInput::default()
        };
        let tag = tags.create_tag(&world.owner, P, &input).await;
        tag.expect("tag").id.get()
    };
    let (applied, held) = (scoped("m").await, scoped("z").await);
    let wiid = world.item("task").await;
    let items = world.server.services().work_items();
    items
        .apply_tag(&world.owner, P, wiid, &held.to_string())
        .await
        .expect("the tag it has");

    // A tag between the two values, not committed.
    let mut created = world.direct.begin().await;
    let between = NewTag::new(
        TagName::new("prio").expect("name"),
        Some(TagValue::new("n").expect("value")),
        None,
        None,
    );
    TagRepository::new(world.direct.pool())
        .create(Some(&mut created), &project(), &between)
        .await
        .expect("a tag being created");
    let application = {
        let world = Arc::clone(&world);
        tokio::spawn(async move {
            let items = world.server.services().work_items();
            let applied = applied.to_string();
            items
                .apply_tag(&world.owner, P, wiid, &applied)
                .await
                .map(|_| ())
        })
    };
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(!application.is_finished(), "it waits for the tag created");
    let edit = {
        let world = Arc::clone(&world);
        tokio::spawn(async move {
            let patch = TagPatch {
                value: Some(text("a")),
                ..TagPatch::default()
            };
            let tags = world.server.services().tags();
            tags.update_tag(&world.owner, P, &held.to_string(), &patch)
                .await
                .map(|_| ())
        })
    };
    tokio::time::sleep(Duration::from_millis(400)).await;
    world.direct.commit(created).await;
    application.await.expect("task").expect("the application");
    edit.await.expect("task").expect("the edit");

    let left = WorkItemTagRepository::new(world.direct.pool())
        .list_tags_of_work_item(None, &project(), WorkItemId::new(wiid).expect("id"))
        .await
        .expect("read the tags");
    let left: Vec<u16> = left.iter().map(|tag| tag.get()).collect();
    assert_eq!(left, [applied], "one tag of the name");
}
