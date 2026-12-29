//! The L3 deadlock pairs on the current code (task #182; data-integrity-and-concurrency.md L3,
//! L4; task #181).
//!
//! Before the lock-order fix of #181 (commits `73b1abf`, `ac43c44`), these pairs of operations
//! could deadlock: a `board_cards` insert, whose foreign-key check takes S on the Work Item,
//! after X on a board, against an operation holding X on that Work Item and waiting for the
//! board; and S on board columns upgraded to X by two transactions at once. The raw-SQL
//! reproduction of the old orders, and of the new ones, is
//! `crates/planner-data-mariadb/tests/integration/deadlocks.rs`. Here each pair runs as two concurrent
//! service calls of the real server, 50 times, and the test asserts:
//!
//! * both calls succeed, every time (the pairs do not conflict logically), so no failure is
//!   left unretried and none ends in `RETRY_EXHAUSTED` or `INTERNAL`;
//! * the board contents stay right (FR-KBN-004…006);
//! * no statement was the victim of a deadlock ([`race_support::Counts`]).
//!
//! Each test prints one `RACE` line with its counts: transactions, retries (snapshot conflicts,
//! 1020, are retried too, L4) and deadlocks. Card positions are reported, not asserted: two
//! appends to one column can share a position (FINDING #701 on task #122), which is not a lock
//! order matter.
//!
//! The fifth pair of #182, user deactivation against a first-administrator login, needs an
//! OIDC login, and the in-process harness has no Identity Provider (`support` module
//! documentation); its old and new orders are reproduced in raw SQL only.

use crate::{race_support, support};

use std::time::Duration;

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::BoardSummary;
use planner_business_contracts::dto::{
    BoardBase, BoardPatch, CardMoveInput, ColumnOrderInput, CommentPatch, NewBoardInput,
    NewCommentInput, NewReleaseInput, NewSprintInput, NewTagInput, NewWorkItemInput, TagPatch,
};
use planner_business_contracts::error::BusinessError;
use planner_business_contracts::services::boards::IBoardService;
use planner_business_contracts::services::comments::ICommentService;
use planner_business_contracts::services::registry::IServices;
use planner_business_contracts::services::releases::IReleaseService;
use planner_business_contracts::services::sprints::ISprintService;
use planner_business_contracts::services::tags::ITagService;
use planner_business_contracts::services::work_items::IWorkItemService;
use planner_data::capabilities::IReadRepository;
use planner_data::page::LockMode;
use planner_data::repositories::CommentFilter;
use planner_data_mariadb::repositories::project::{CommentRepository, WorkItemRepository};
use planner_domain::enums::BoardColumnKind;
use planner_domain::ids::WorkItemId;
use planner_domain::values::ProjectName;
use race_support::{
    Counts, Direct, RaceCounts, Tally, assert_no_failure, count_transactions, outcome, race,
};
use support::TestServer;

/// The project of every test.
const P: &str = "locks";

/// Repetitions of each pair.
const N: u32 = 50;

/// A server with the project [`P`] and a token caller of its owner.
struct World {
    server: TestServer,
    owner: Caller,
    direct: Direct,
}

impl World {
    async fn start() -> Self {
        count_transactions();
        let server = TestServer::start_over(race_support::SET, |_| {}, |_| {}).await;
        let admin = server.admin("admin-1").await;
        let owner = server.user("owner-1").await;
        let admin_session = server.session(admin).await;
        server.create_project(&admin_session, P, &[owner]).await;
        let token = server.token(owner).await;
        let owner = server.token_caller(&token).await;
        let direct = Direct::open(&server).await;
        Self {
            server,
            owner,
            direct,
        }
    }

    async fn stop(self) {
        self.direct.close().await;
        self.server.stop().await;
    }

    async fn task(&self, title: &str) -> u32 {
        let input = NewWorkItemInput {
            kind: Some("task".to_owned()),
            title: Some(title.to_owned()),
            desc: Some("Deadlock pair item.".to_owned()),
            ..NewWorkItemInput::default()
        };
        self.server
            .services()
            .work_items()
            .create_work_item(&self.owner, P, &input)
            .await
            .unwrap_or_else(|e| panic!("create {title}: {}", e.detail()))
            .item
            .id
            .get()
    }

    async fn tag(&self, name: &str) -> u16 {
        let input = NewTagInput {
            name: Some(name.to_owned()),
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

    async fn board(&self, name: &str, tags: &[u16]) -> BoardSummary {
        let input = NewBoardInput {
            name: Some(name.to_owned()),
            tags: tags.iter().map(ToString::to_string).collect(),
        };
        self.server
            .services()
            .boards()
            .create_board(&self.owner, P, &input)
            .await
            .unwrap_or_else(|e| panic!("create board {name}: {}", e.detail()))
    }

    /// The configuration of `board` as it is (FR-KBN-083).
    async fn base(&self, board: u16) -> BoardBase {
        self.server
            .services()
            .boards()
            .board_configuration(&self.owner, P, board)
            .await
            .unwrap_or_else(|e| panic!("read board {board}: {}", e.detail()))
            .board
            .base()
    }

    async fn set_columns(&self, board: u16, tags: &[u16]) {
        let patch = BoardPatch {
            name: None,
            tags: Some(tags.iter().map(ToString::to_string).collect()),
            base: Some(Some(self.base(board).await)),
        };
        self.server
            .services()
            .boards()
            .update_board(&self.owner, P, board, &patch)
            .await
            .unwrap_or_else(|e| panic!("set the columns of board {board}: {}", e.detail()));
    }

    async fn apply(&self, wiid: u32, tag: u16) {
        self.server
            .services()
            .work_items()
            .apply_tag(&self.owner, P, wiid, &tag.to_string())
            .await
            .unwrap_or_else(|e| panic!("apply tag {tag} to {wiid}: {}", e.detail()));
    }

    /// Asserts the board contents and returns the number of positions shared.
    async fn check_cards(&self, what: &str) -> usize {
        let violations = self
            .direct
            .card_violations(&ProjectName::new(P).expect("project name"))
            .await;
        assert!(violations.contents.is_empty(), "{what}: {violations:#?}");
        violations.positions.len()
    }
}

/// Asserts the outcome of one repetition: both calls succeed.
#[track_caller]
fn assert_both_ok<A, B>(
    name: &str,
    i: u32,
    a: &Result<A, BusinessError>,
    b: &Result<B, BusinessError>,
    tally: &mut Tally,
) {
    assert_no_failure(name, a);
    assert_no_failure(name, b);
    let pair = (outcome(a), outcome(b));
    tally.add(pair.0, pair.1);
    assert_eq!(pair, ("ok", "ok"), "{name} #{i}: both calls succeed");
}

/// Prints the report and asserts that no deadlock was detected.
async fn finish(
    server: &TestServer,
    name: &str,
    tally: &Tally,
    counts: RaceCounts,
    shared_positions: usize,
) {
    let line = tally.report(name, counts);
    eprintln!("RACE {name}: positions shared after the repetitions: {shared_positions}");
    if counts.deadlocks != 0 {
        let latest = race_support::latest_deadlock(server).await;
        panic!("{name}: no deadlock (1213): {line}\n{latest}");
    }
}

/// Board configuration change against a Work Item close: the close syncs the Work Item's cards
/// (old order: X on the Work Item, then S on the boards); the change adds or removes a tag
/// column the Work Item carries, appending or moving its card (old order: X on the board, then
/// a `board_cards` insert whose foreign-key check takes S on the Work Item).
#[tokio::test(flavor = "multi_thread")]
async fn board_update_vs_close() {
    let world = World::start().await;
    let t = world.tag("doing").await;
    let board = world.board("flow", &[]).await.id.get();
    let services = world.server.services();
    let counts = Counts::start(&world.server);
    let mut tally = Tally::default();
    for i in 0..N {
        let wiid = world.task(&format!("close{i}")).await;
        world.apply(wiid, t).await;
        // Even repetitions add the column, odd ones remove it.
        let columns = if i % 2 == 0 { vec![t] } else { Vec::new() };
        let patch = BoardPatch {
            name: None,
            tags: Some(columns.iter().map(ToString::to_string).collect()),
            base: Some(Some(world.base(board).await)),
        };
        let (a, b) = race(
            i,
            services
                .boards()
                .update_board(&world.owner, P, board, &patch),
            services.work_items().close_work_item(&world.owner, P, wiid),
        )
        .await;
        assert_both_ok("board update vs close", i, &a, &b, &mut tally);
        world.check_cards(&format!("#{i}")).await;
    }
    let shared = world.check_cards("end").await;
    finish(
        &world.server,
        "board_update_vs_close",
        &tally,
        counts.finish(),
        shared,
    )
    .await;
    world.stop().await;
}

/// Two card syncs at once: two Work Items closed concurrently, each leaving `open` and entering
/// `closed` on every board (old order: S on every column, then X on the target column: two
/// holders of S both waiting for X).
#[tokio::test(flavor = "multi_thread")]
async fn two_concurrent_card_syncs() {
    let world = World::start().await;
    let t = world.tag("doing").await;
    world.board("main", &[t]).await;
    world.board("second", &[]).await;
    let items = world.server.services().work_items();
    let counts = Counts::start(&world.server);
    let mut tally = Tally::default();
    for i in 0..N {
        let first = world.task(&format!("sync{i}-a")).await;
        let second = world.task(&format!("sync{i}-b")).await;
        let (a, b) = race(
            i,
            items.close_work_item(&world.owner, P, first),
            items.close_work_item(&world.owner, P, second),
        )
        .await;
        assert_both_ok("two card syncs", i, &a, &b, &mut tally);
        world.check_cards(&format!("#{i}")).await;
    }
    let shared = world.check_cards("end").await;
    finish(
        &world.server,
        "two_concurrent_card_syncs",
        &tally,
        counts.finish(),
        shared,
    )
    .await;
    world.stop().await;
}

/// Two reorders of one column (old order: S on the board and its columns, then X on the
/// column: two holders of S both waiting for X).
#[tokio::test(flavor = "multi_thread")]
async fn two_reorders_of_one_board() {
    let world = World::start().await;
    let board = world.board("order", &[]).await;
    let open = board
        .columns
        .iter()
        .find(|c| c.kind == BoardColumnKind::Open)
        .map(|c| c.id.get())
        .expect("the open column");
    let mut cards = Vec::new();
    for k in 0..4 {
        cards.push(world.task(&format!("card{k}")).await);
    }
    let reversed: Vec<u32> = cards.iter().rev().copied().collect();
    let swapped = vec![cards[1], cards[0], cards[3], cards[2]];
    let boards = world.server.services().boards();
    let counts = Counts::start(&world.server);
    let mut tally = Tally::default();
    for i in 0..N {
        let first = ColumnOrderInput {
            wiids: reversed.clone().iter().map(ToString::to_string).collect(),
            ..ColumnOrderInput::default()
        };
        let second = ColumnOrderInput {
            wiids: swapped.clone().iter().map(ToString::to_string).collect(),
            ..ColumnOrderInput::default()
        };
        let (a, b) = race(
            i,
            boards.reorder_column(&world.owner, P, board.id.get(), open, &first),
            boards.reorder_column(&world.owner, P, board.id.get(), open, &second),
        )
        .await;
        assert_both_ok("two reorders", i, &a, &b, &mut tally);
        // A reorder renumbers the whole column, so no position is shared afterwards.
        let shared = world.check_cards(&format!("#{i}")).await;
        assert_eq!(
            shared, 0,
            "#{i}: the renumbered column has distinct positions"
        );
    }
    finish(
        &world.server,
        "two_reorders_of_one_board",
        &tally,
        counts.finish(),
        0,
    )
    .await;
    world.stop().await;
}

/// A tag applied to a Work Item while another tag it carries, a column of a board, is deleted
/// (old order: the application holds X on the Work Item and waits for S on the boards; the
/// deletion holds X on the board and appends the Work Item to `open`, a `board_cards` insert
/// whose foreign-key check takes S on the Work Item).
#[tokio::test(flavor = "multi_thread")]
async fn tag_apply_vs_tag_delete() {
    let world = World::start().await;
    let applied = world.tag("applied").await;
    let board = world.board("tags", &[]).await.id.get();
    world.board("applied-board", &[applied]).await;
    let services = world.server.services();
    let counts = Counts::start(&world.server);
    let mut tally = Tally::default();
    for i in 0..N {
        let deleted = world.tag(&format!("gone{i}")).await;
        world.set_columns(board, &[deleted]).await;
        let wiid = world.task(&format!("tagged{i}")).await;
        world.apply(wiid, deleted).await;
        let (a, b) = race(
            i,
            services
                .work_items()
                .apply_tag(&world.owner, P, wiid, &applied.to_string()),
            services
                .tags()
                .delete_tag(&world.owner, P, &deleted.to_string()),
        )
        .await;
        assert_both_ok("tag apply vs tag delete", i, &a, &b, &mut tally);
        world.check_cards(&format!("#{i}")).await;
    }
    let shared = world.check_cards("end").await;
    finish(
        &world.server,
        "tag_apply_vs_tag_delete",
        &tally,
        counts.finish(),
        shared,
    )
    .await;
    world.stop().await;
}

/// A tag applied while another tag is renamed into its name, or out of it (FR-TAG-019;
/// data-integrity-and-concurrency.md, One tag of each name): the application takes the row of its
/// tag, then the range of the name; the rename holds its row X and waits for that range. An
/// application that read the rows of the range would wait for the rename, and each for the other.
/// No Work Item has the two tags, so both calls succeed.
#[tokio::test(flavor = "multi_thread")]
async fn tag_apply_vs_rename_into_and_out_of_its_name() {
    let world = World::start().await;
    let services = world.server.services();
    let applied = world.tag("prio").await;
    world.board("flow", &[applied]).await;
    let renamed = world.tag("free").await;
    world.apply(world.task("other").await, renamed).await;
    let counts = Counts::start(&world.server);
    let mut tally = Tally::default();
    for i in 0..N {
        let wiid = world.task(&format!("renamed{i}")).await;
        // Even repetitions rename it into the name, odd ones out of it.
        let patch = TagPatch {
            name: Some(Some(if i % 2 == 0 { "prio" } else { "free" }.to_owned())),
            value: Some(Some(format!("v{i}"))),
            ..TagPatch::default()
        };
        let (a, b) = race(
            i,
            services
                .work_items()
                .apply_tag(&world.owner, P, wiid, &applied.to_string()),
            services
                .tags()
                .update_tag(&world.owner, P, &renamed.to_string(), &patch),
        )
        .await;
        assert_both_ok("tag apply vs rename", i, &a, &b, &mut tally);
        world.check_cards(&format!("#{i}")).await;
    }
    let shared = world.check_cards("end").await;
    finish(
        &world.server,
        "tag_apply_vs_rename_into_and_out_of_its_name",
        &tally,
        counts.finish(),
        shared,
    )
    .await;
    world.stop().await;
}

/// The move of the card of `wiid` to the column `to`, after the card `after` when given.
fn moved(wiid: u32, to: u16, after: Option<u32>) -> CardMoveInput {
    CardMoveInput {
        wiid: Some(wiid.to_string()),
        from: None,
        to: Some(to.to_string()),
        anchor: after.map(|id| id.to_string()),
        place: after.map(|_| "after".to_owned()),
    }
}

/// The last cards of two columns change places, and a card is dropped at a position of the column
/// that the last card leaves (rmp #303): a move that locked the last card of the column it enters
/// waited for the other one, and the other one for it.
#[tokio::test(flavor = "multi_thread")]
async fn moves_that_meet_on_the_last_card_of_a_column() {
    let world = World::start().await;
    let doing = world.tag("doing").await;
    let board = world.board("flow", &[doing]).await;
    let id = board.id.get();
    let (open, column) = (board.columns[0].id.get(), board.columns[1].id.get());
    let boards = world.server.services().boards();
    let mut first = world.task("first").await;
    let mut second = world.task("second").await;
    let anchor = world.task("anchor").await;
    for wiid in [anchor, second] {
        boards
            .move_card(&world.owner, P, id, &moved(wiid, column, None))
            .await
            .expect("move to doing");
    }
    let counts = Counts::start(&world.server);
    let mut tally = Tally::default();
    for i in 0..N {
        // `first` is the last card of `open` and `second` that of `doing`.
        let after = (i % 2 == 1).then_some(anchor);
        let (down, up) = (moved(first, column, after), moved(second, open, None));
        let (a, b) = race(
            i / 2,
            boards.move_card(&world.owner, P, id, &down),
            boards.move_card(&world.owner, P, id, &up),
        )
        .await;
        assert_both_ok("two last cards", i, &a, &b, &mut tally);
        world.check_cards(&format!("#{i}")).await;
        std::mem::swap(&mut first, &mut second);
    }
    let shared = world.check_cards("end").await;
    finish(
        &world.server,
        "moves_that_meet_on_the_last_card",
        &tally,
        counts.finish(),
        shared,
    )
    .await;
    world.stop().await;
}

/// The deletion of a Sprint, or of a Release, while a Work Item assigned to it is closed (FR-SPR-021,
/// FR-REL-016): the deletion is refused, the close succeeds, and neither waits for a row that the
/// other holds.
#[tokio::test(flavor = "multi_thread")]
async fn deletion_of_a_sprint_or_a_release_vs_close() {
    let world = World::start().await;
    let services = world.server.services();
    let text = |value: &str| Some(value.to_owned());
    let sprint = NewSprintInput {
        name: text("S"),
        startdt: text("2026-01-01"),
        enddt: text("2026-01-14"),
        ..NewSprintInput::default()
    };
    let sprint = services
        .sprints()
        .create_sprint(&world.owner, P, &sprint)
        .await
        .expect("sprint")
        .sprint
        .id
        .get();
    let release = NewReleaseInput {
        name: text("R"),
        ..NewReleaseInput::default()
    };
    let release = services
        .releases()
        .create_release(&world.owner, P, &release)
        .await
        .expect("release")
        .release
        .id
        .get();
    let counts = Counts::start(&world.server);
    let mut tally = Tally::default();
    for i in 0..N {
        let input = NewWorkItemInput {
            kind: text("task"),
            title: text("assigned"),
            desc: text("d"),
            sprint: Some(sprint.to_string()),
            release: Some(release.to_string()),
            ..NewWorkItemInput::default()
        };
        let wiid = services
            .work_items()
            .create_work_item(&world.owner, P, &input)
            .await
            .expect("create")
            .item
            .id
            .get();
        let (deleted, closed) = race(
            i / 2,
            async {
                if i % 2 == 0 {
                    services
                        .sprints()
                        .delete_sprint(&world.owner, P, sprint)
                        .await
                } else {
                    services
                        .releases()
                        .delete_release(&world.owner, P, release)
                        .await
                }
            },
            services.work_items().close_work_item(&world.owner, P, wiid),
        )
        .await;
        assert_no_failure("deletion", &deleted);
        assert_no_failure("close", &closed);
        let expected = if i % 2 == 0 {
            "SPR_HAS_ITEMS"
        } else {
            "REL_HAS_ITEMS"
        };
        assert_eq!(
            (outcome(&deleted), outcome(&closed)),
            (expected, "ok"),
            "#{i}"
        );
        tally.add(outcome(&deleted), outcome(&closed));
    }
    let shared = world.check_cards("end").await;
    finish(
        &world.server,
        "deletion_vs_close",
        &tally,
        counts.finish(),
        shared,
    )
    .await;
    world.stop().await;
}

/// A child closed while its parent is (BR-CLS-001): the parent is refused or, when it comes after,
/// closes too.
#[tokio::test(flavor = "multi_thread")]
async fn a_child_and_its_parent_closed_at_once() {
    let world = World::start().await;
    let items = world.server.services().work_items();
    let counts = Counts::start(&world.server);
    let mut tally = Tally::default();
    for i in 0..N * 2 {
        let mut made = Vec::new();
        for kind in ["userstory", "task"] {
            let input = NewWorkItemInput {
                kind: Some(kind.to_owned()),
                title: Some("family".to_owned()),
                desc: Some("d".to_owned()),
                parent: made.first().map(ToString::to_string),
                ..NewWorkItemInput::default()
            };
            let created = items.create_work_item(&world.owner, P, &input).await;
            made.push(created.expect("create").item.id.get());
        }
        let (parent, child) = race(
            // The two at the same moment, or one of them 1 ms later.
            [0, 5, 1, 4][usize::try_from(i % 4).expect("small")],
            items.close_work_item(&world.owner, P, made[0]),
            items.close_work_item(&world.owner, P, made[1]),
        )
        .await;
        assert_no_failure("close the parent", &parent);
        assert_eq!(outcome(&child), "ok", "#{i}");
        assert!(["ok", "CLS_OPEN_CHILDREN"].contains(&outcome(&parent)));
        tally.add(outcome(&parent), outcome(&child));
    }
    finish(
        &world.server,
        "child_and_parent",
        &tally,
        counts.finish(),
        0,
    )
    .await;
    world.stop().await;
}

/// L3 (rmp #306): the editing and the deletion of a comment take its Work Item before the comment, as the
/// deletion of the Work Item does. That one locks the entries of its comments and then their rows, and a
/// comment that is deleted its row and then its entry, so the two would each hold what the other needs.
/// Here the test holds the Work Item as its deletion does: the change of the comment waits, and holds
/// nothing of the comment meanwhile.
#[tokio::test(flavor = "multi_thread")]
async fn a_comment_is_edited_and_deleted_after_its_work_item_is_free() {
    let world = World::start().await;
    let services = world.server.services();
    let project = ProjectName::new(P).expect("project name");
    let wiid = world.task("commented").await;
    let input = NewCommentInput {
        kind: Some("NOTE".to_owned()),
        text: Some("before".to_owned()),
    };
    let made = services
        .comments()
        .create_comment(&world.owner, P, wiid, &input)
        .await
        .expect("comment");
    let comment = made.comment.id.get();
    let id = WorkItemId::new(wiid).expect("id");
    let counts = Counts::start(&world.server);
    // The text while each change waits: the deletion comes after the editing.
    for (change, text) in [("edit", "before"), ("delete", "after")] {
        let mut held = world.direct.begin().await;
        WorkItemRepository::new(world.direct.pool())
            .get_locked(&mut held, &project, &id, LockMode::Exclusive)
            .await
            .expect("lock the Work Item");
        let (changed, ()) = tokio::join!(
            async {
                let comments = services.comments();
                if change == "edit" {
                    let patch = CommentPatch {
                        text: Some(Some("after".to_owned())),
                    };
                    let edited = comments.update_comment(&world.owner, P, comment, &patch);
                    edited.await.map(|_| ())
                } else {
                    let deleted = comments.delete_comment(&world.owner, P, comment);
                    deleted.await.map(|_| ())
                }
            },
            async {
                tokio::time::sleep(Duration::from_millis(400)).await;
                let of_item = CommentFilter {
                    work_item: Some(id),
                };
                let comments = CommentRepository::new(world.direct.pool());
                let found = tokio::time::timeout(
                    Duration::from_secs(2),
                    comments.list_locked(&mut held, &project, &of_item, LockMode::Exclusive),
                )
                .await
                .unwrap_or_else(|_| panic!("{change}: nobody holds the comment"))
                .unwrap_or_else(|e| panic!("{change}: the comment is as it was: {e:?}"));
                let texts: Vec<&str> = found.iter().map(|c| c.text().as_str()).collect();
                assert_eq!(texts, [text], "{change}: nothing is changed yet");
                world.direct.rollback(held).await;
            }
        );
        assert!(changed.is_ok(), "{change}: {}", outcome(&changed));
    }
    assert_eq!(counts.finish().deadlocks, 0);
    world.stop().await;
}
