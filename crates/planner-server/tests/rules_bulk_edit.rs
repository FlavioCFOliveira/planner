//! Rule tests of the bulk edit of the Work Item list through the real server, against MariaDB
//! (testing.md Integration tests, Bulk edit; project-views.md FR-VIEW-098…103; data-integrity-
//! and-concurrency.md, Other composite operations, Bulk edit).
//!
//! The tests call the `IServices` the production container builds, as the applications do. Every
//! test name cites the requirements it proves.

#![allow(
    clippy::too_many_lines,
    reason = "a rule test walks its acceptance scenarios end to end"
)]

#[path = "../src/config.rs"]
#[allow(dead_code)]
mod config;
#[path = "../src/container.rs"]
#[allow(dead_code)]
mod container;
#[path = "../src/listener.rs"]
#[allow(dead_code)]
mod listener;
mod rules_support;
mod support;

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{
    BoardReadInput, BulkEditInput, BulkEditResult, NewBoardInput, NewReleaseInput, NewSprintInput,
    NewTagInput, NewWorkItemInput, PageInput, ReleaseInput, UserInput, WorkItemPatch,
};
use planner_business_contracts::error::{BusinessError, Code, ErrorExtension, FieldCode};
use planner_business_contracts::services::audit::IAuditService;
use planner_business_contracts::services::boards::IBoardService;
use planner_business_contracts::services::registry::IServices;
use planner_business_contracts::services::releases::IReleaseService;
use planner_business_contracts::services::sprints::ISprintService;
use planner_business_contracts::services::tags::ITagService;
use planner_business_contracts::services::views::IViewService;
use planner_business_contracts::services::work_items::IWorkItemService;
use planner_domain::entities::{AuditChange, AuditValue, WorkItem};
use planner_domain::enums::{AuditAction, BoardColumnKind};
use planner_domain::ids::{ReleaseId, SprintId, TagId, UserId};
use planner_domain::values::Title;
use rules_support::{Env, PROJECT, assert_code, assert_field, new_wi, today};

// ---------------------------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------------------------

/// One `modify` entry: its Work Item and its changes.
type Entry = (u32, Vec<AuditChange>);

/// The number of entries of the project audit log.
async fn log_len(env: &Env) -> usize {
    env.audit().await.len()
}

/// The entries after the first `since`, each a `modify` of a Work Item.
async fn modified(env: &Env, since: usize) -> Vec<Entry> {
    let page = PageInput {
        limit: Some("200".to_owned()),
        offset: Some(since.to_string()),
        ..PageInput::default()
    };
    env.services()
        .audit()
        .project_audit(&env.admin.caller, PROJECT, &page)
        .await
        .expect("project audit")
        .items
        .iter()
        .map(|view| {
            assert_eq!(view.entry.action(), AuditAction::Modify);
            assert_eq!(view.entry.entity().as_str(), "workitem");
            (
                view.entry.entityid(),
                view.entry.changes().expect("changes").to_vec(),
            )
        })
        .collect()
}

/// The names of the fields that `changes` lists.
fn fields(changes: &[AuditChange]) -> Vec<&'static str> {
    changes.iter().map(AuditChange::field).collect()
}

/// `(Work Item, fields changed)` of each entry.
fn summary(entries: &[Entry]) -> Vec<(u32, Vec<&'static str>)> {
    entries.iter().map(|(id, c)| (*id, fields(c))).collect()
}

async fn edit_as(
    env: &Env,
    caller: &Caller,
    input: &BulkEditInput,
) -> Result<BulkEditResult, BusinessError> {
    env.services()
        .work_items()
        .bulk_update_work_items(caller, PROJECT, input)
        .await
}

/// The outcome of `input`, edited by the member, which must not fail.
async fn edit(env: &Env, input: &BulkEditInput) -> BulkEditResult {
    let result = edit_as(env, &env.member.caller, input)
        .await
        .unwrap_or_else(|e| panic!("bulk edit {input:?}: {e}"));
    assert_eq!(result.failure, None);
    result
}

/// The ids changed.
fn changed(result: &BulkEditResult) -> Vec<u32> {
    result.changed.iter().map(|item| item.id.get()).collect()
}

/// The ids accepted and left unchanged.
fn unchanged(result: &BulkEditResult) -> Vec<u32> {
    result.unchanged.iter().map(|id| id.get()).collect()
}

/// `(id, code)` of each Work Item refused.
fn refused(result: &BulkEditResult) -> Vec<(u32, Code)> {
    result
        .refused
        .iter()
        .map(|r| (r.item.wiid, r.error.code()))
        .collect()
}

/// A bulk edit of `wiids` that closes them (`closed`) or reopens them (`open`).
fn to_state(wiids: &[u32], state: &str) -> BulkEditInput {
    BulkEditInput {
        wiids: wiids.iter().map(ToString::to_string).collect(),
        state: Some(Some(state.to_owned())),
        ..BulkEditInput::default()
    }
}

/// A bulk edit of `wiids` that only sets the assignee.
fn assign(wiids: &[u32], user: u32) -> BulkEditInput {
    BulkEditInput {
        wiids: wiids.iter().map(ToString::to_string).collect(),
        assignee: Some(Some(UserInput::from(user))),
        ..BulkEditInput::default()
    }
}

async fn item(env: &Env, id: u32) -> WorkItem {
    env.get(id).await.item
}

async fn is_open(env: &Env, id: u32) -> bool {
    item(env, id).await.closeddt().is_none()
}

async fn tags_of(env: &Env, id: u32) -> Vec<u16> {
    let mut tags: Vec<u16> = env.get(id).await.tags.iter().map(|t| t.id.get()).collect();
    tags.sort_unstable();
    tags
}

async fn tag(env: &Env, name: &str) -> u16 {
    env.services()
        .tags()
        .create_tag(
            &env.member.caller,
            PROJECT,
            &NewTagInput {
                name: Some(name.to_owned()),
                ..NewTagInput::default()
            },
        )
        .await
        .expect("tag")
        .id
        .get()
}

async fn apply(env: &Env, id: u32, tag: u16) {
    env.services()
        .work_items()
        .apply_tag(&env.member.caller, PROJECT, id, &tag.to_string())
        .await
        .expect("apply tag");
}

async fn sprint(env: &Env, name: &str) -> u16 {
    env.services()
        .sprints()
        .create_sprint(
            &env.member.caller,
            PROJECT,
            &NewSprintInput {
                name: Some(name.to_owned()),
                startdt: Some(today()),
                enddt: Some(today()),
                ..NewSprintInput::default()
            },
        )
        .await
        .expect("sprint")
        .sprint
        .id
        .get()
}

/// Activates and closes the Sprint `id`.
async fn close_sprint(env: &Env, id: u16) {
    let sprints = env.services().sprints();
    let caller = &env.member.caller;
    sprints
        .activate_sprint(caller, PROJECT, id)
        .await
        .expect("activate");
    sprints
        .close_sprint(caller, PROJECT, id)
        .await
        .expect("close");
}

async fn release(env: &Env, name: &str) -> u16 {
    env.services()
        .releases()
        .create_release(
            &env.member.caller,
            PROJECT,
            &NewReleaseInput {
                name: Some(name.to_owned()),
                ..NewReleaseInput::default()
            },
        )
        .await
        .expect("release")
        .release
        .id
        .get()
}

/// Releases the Release `id` today.
async fn ship(env: &Env, id: u16) {
    env.services()
        .releases()
        .release_release(
            &env.member.caller,
            PROJECT,
            id,
            &ReleaseInput {
                releaseddt: Some(today()),
            },
        )
        .await
        .expect("release the Release");
}

/// The ids of the cards of each column of `board`, by kind.
async fn cards(env: &Env, board: u16) -> Vec<(BoardColumnKind, Vec<u32>)> {
    env.services()
        .boards()
        .get_board(
            &env.member.caller,
            PROJECT,
            board,
            &BoardReadInput::default(),
        )
        .await
        .expect("board")
        .columns
        .iter()
        .map(|c| {
            let mut ids: Vec<u32> = c.cards.items.iter().map(|i| i.item.id.get()).collect();
            ids.sort_unstable();
            (c.kind, ids)
        })
        .collect()
}

async fn board(env: &Env, name: &str, tags: &[u16]) -> u16 {
    env.services()
        .boards()
        .create_board(
            &env.owner.caller,
            PROJECT,
            &NewBoardInput {
                name: Some(name.to_owned()),
                tags: tags.iter().map(ToString::to_string).collect(),
            },
        )
        .await
        .expect("board")
        .id
        .get()
}

// ---------------------------------------------------------------------------------------------
// The changes
// ---------------------------------------------------------------------------------------------

/// Every field in one operation: each Work Item gets all the changes in one `modify` entry, from
/// the state before to the state after, and its cards follow on every board. Then every field
/// cleared. The same operation again changes nothing and is accepted.
#[tokio::test]
async fn fr_view_099_101_every_field_in_one_entry_per_work_item() {
    let env = Env::start().await;
    let (s1, r1) = (sprint(&env, "S1").await, release(&env, "R1").await);
    let (red, blue) = (tag(&env, "red").await, tag(&env, "blue").await);
    let story = env.wi("userstory", None).await;
    let (a, b) = (env.wi("task", None).await, env.wi("task", None).await);
    apply(&env, a, red).await;
    let boards = [
        board(&env, "B1", &[red, blue]).await,
        board(&env, "B2", &[blue]).await,
    ];
    let ana = env.member.id;
    let all = BulkEditInput {
        wiids: vec![b.to_string(), a.to_string()],
        state: None,
        assignee: Some(Some(UserInput::from(ana))),
        add_tags: vec![blue.to_string()],
        remove_tags: vec![red.to_string()],
        sprint: Some(Some(s1.to_string())),
        release: Some(Some(r1.to_string())),
        parent: Some(Some(story.to_string())),
    };
    let since = log_len(&env).await;
    let result = edit(&env, &all).await;
    assert_eq!(changed(&result), [b, a], "in request order");
    assert_eq!(refused(&result), []);
    for id in [a, b] {
        let item = item(&env, id).await;
        assert_eq!(item.assignee(), Some(UserId::new(ana).expect("user")));
        assert_eq!(item.sprint(), Some(SprintId::new(s1)));
        assert_eq!(item.release(), Some(ReleaseId::new(r1)));
        assert_eq!(item.parent().map(|p| p.id.get()), Some(story));
        assert_eq!(tags_of(&env, id).await, [blue]);
    }
    let entries = modified(&env, since).await;
    let every = ["parent", "sprint", "release", "assignee", "tags"];
    let mut listed = summary(&entries);
    for (_, names) in &mut listed {
        names.sort_unstable();
    }
    let mut sorted = every.to_vec();
    sorted.sort_unstable();
    assert_eq!(listed, [(b, sorted.clone()), (a, sorted)]);
    let ids = |tags: &[u16]| AuditValue::Ids(tags.iter().map(|t| u32::from(*t)).collect());
    assert!(
        entries[1]
            .1
            .contains(&AuditChange::values("tags", ids(&[red]), ids(&[blue])))
    );
    assert!(entries[0].1.contains(&AuditChange::values(
        "sprint",
        AuditValue::Absent,
        AuditValue::Id(s1.into())
    )));
    for id in boards {
        let blue_cards = cards(&env, id)
            .await
            .into_iter()
            .find(|(kind, _)| *kind == BoardColumnKind::Tag(TagId::new(blue)))
            .expect("the column");
        assert_eq!(blue_cards.1, [a, b], "board {id}");
    }

    // FR-VIEW-100: what is already so is accepted and writes nothing.
    let since = log_len(&env).await;
    let again = edit(&env, &all).await;
    assert_eq!((changed(&again), unchanged(&again)), (vec![], vec![b, a]));
    assert_eq!(modified(&env, since).await, []);

    let none = BulkEditInput {
        wiids: vec![a.to_string(), b.to_string()],
        assignee: Some(None),
        remove_tags: vec![blue.to_string()],
        sprint: Some(None),
        release: Some(None),
        parent: Some(None),
        ..BulkEditInput::default()
    };
    assert_eq!(changed(&edit(&env, &none).await), [a, b]);
    for id in [a, b] {
        let item = item(&env, id).await;
        assert_eq!(
            (item.assignee(), item.sprint(), item.release()),
            (None, None, None)
        );
        assert_eq!(item.parent(), None);
        assert_eq!(tags_of(&env, id).await, Vec::<u16>::new());
    }
    env.stop().await;
}

/// FR-VIEW-099, FR-VIEW-103: open Task #20 is closed and assigned; Task #24, blocked by an open
/// Issue that is not selected, is refused with that Issue and keeps its assignee; one entry.
#[tokio::test]
async fn fr_view_099_a_refused_work_item_does_not_prevent_the_others() {
    let env = Env::start().await;
    let (t20, t24) = (env.wi("task", None).await, env.wi("task", None).await);
    let issue = env.wi("issue", None).await;
    env.block(issue, t24).await.expect("block");
    let boards = [
        board(&env, "B1", &[]).await,
        board(&env, "B2", &[tag(&env, "x").await]).await,
    ];
    let since = log_len(&env).await;
    let input = BulkEditInput {
        assignee: Some(Some(UserInput::from(env.member.id))),
        ..to_state(&[t24, t20], "closed")
    };
    let result = edit(&env, &input).await;
    assert_eq!(changed(&result), [t20]);
    assert_eq!(refused(&result), [(t24, Code::ClsBlockedByOpenIssue)]);
    let refusal = &result.refused[0];
    assert_eq!(
        refusal.error.extension(),
        Some(&ErrorExtension::BlockingIssues(vec![issue]))
    );
    assert_eq!(
        refusal.item.title.as_ref().map(Title::as_str),
        Some("a task")
    );
    assert!(!is_open(&env, t20).await);
    let kept = item(&env, t24).await;
    assert_eq!((kept.closeddt(), kept.assignee()), (None, None));
    assert_eq!(
        summary(&modified(&env, since).await),
        [(t20, vec!["closeddt", "assignee"])]
    );
    for id in boards {
        let columns = cards(&env, id).await;
        assert_eq!(columns.last().expect("closed").1, [t20], "board {id}");
        assert!(!columns[0].1.contains(&t20), "board {id}");
    }
    env.stop().await;
}

/// FR-VIEW-100: closing a closed Work Item and reopening an open one change nothing, and count as
/// accepted.
#[tokio::test]
async fn fr_view_100_a_state_already_so_is_accepted() {
    let env = Env::start().await;
    let (t26, t27) = (env.wi("task", None).await, env.wi("task", None).await);
    env.close(t26).await.expect("close");
    let at = item(&env, t26).await.closeddt();
    let since = log_len(&env).await;
    let result = edit(&env, &to_state(&[t26, t27], "closed")).await;
    assert_eq!(
        (changed(&result), unchanged(&result)),
        (vec![t27], vec![t26])
    );
    assert_eq!(item(&env, t26).await.closeddt(), at);
    assert!(!is_open(&env, t27).await);
    assert_eq!(
        summary(&modified(&env, since).await),
        [(t27, vec!["closeddt"])]
    );
    env.reopen(t26).await.expect("reopen");
    let since = log_len(&env).await;
    let result = edit(&env, &to_state(&[t26, t27], "open")).await;
    assert_eq!(
        (changed(&result), unchanged(&result)),
        (vec![t27], vec![t26])
    );
    assert_eq!(
        summary(&modified(&env, since).await),
        [(t27, vec!["closeddt"])]
    );
    env.stop().await;
}

/// FR-VIEW-101: User Story #40 with Tasks #41 and #42, and Task #43 blocked by Issue #44, close
/// together whatever their order, and reopen together; with #42 left out, #40 is refused naming
/// it alone, also when it came first.
#[tokio::test]
async fn fr_view_101_the_order_does_not_matter() {
    let env = Env::start().await;
    let story = env.wi("userstory", None).await;
    let t41 = env.wi("task", Some(story)).await;
    let t42 = env.wi("task", Some(story)).await;
    let t43 = env.wi("task", None).await;
    let i44 = env.wi("issue", None).await;
    env.block(i44, t43).await.expect("block");
    let mut order = vec![story, t41, t42, t43, i44];
    for _ in 0..2 {
        for state in ["closed", "open"] {
            let result = edit(&env, &to_state(&order, state)).await;
            assert_eq!(changed(&result), order, "{state} {order:?}");
            for id in &order {
                assert_eq!(is_open(&env, *id).await, state == "open", "{id}");
            }
        }
        order.reverse();
    }
    for order in [[story, t41], [t41, story]] {
        let result = edit(&env, &to_state(&order, "closed")).await;
        assert_eq!(changed(&result), [t41]);
        assert_eq!(refused(&result), [(story, Code::ClsOpenChildren)]);
        assert_eq!(
            result.refused[0].error.extension(),
            Some(&ErrorExtension::OpenChildren(vec![t42])),
            "{order:?}"
        );
        env.reopen(t41).await.expect("reopen");
    }
    env.stop().await;
}

/// FR-VIEW-101: a chain of Issues, each blocked by the next, named from the blocked end, closes
/// in one operation.
#[tokio::test]
async fn fr_view_101_a_chain_of_blocking_issues_closes_at_once() {
    let env = Env::start().await;
    let mut chain = Vec::new();
    for _ in 0..12 {
        chain.push(env.wi("issue", None).await);
    }
    for pair in chain.windows(2) {
        env.block(pair[1], pair[0]).await.expect("block");
    }
    let result = edit(&env, &to_state(&chain, "closed")).await;
    assert_eq!(changed(&result), chain);
    env.stop().await;
}

/// FR-VIEW-101: the state changes before the parent. A closed Task reopened under a new parent
/// that is reopened by the same operation is accepted; one whose present parent stays closed is
/// refused although the new one is open.
#[tokio::test]
async fn fr_view_101_the_state_changes_before_the_other_fields() {
    let env = Env::start().await;
    let (old, new) = (
        env.wi("userstory", None).await,
        env.wi("userstory", None).await,
    );
    let task = env.wi("task", Some(old)).await;
    for id in [task, old] {
        env.close(id).await.expect("close");
    }
    let input = BulkEditInput {
        parent: Some(Some(new.to_string())),
        ..to_state(&[task], "open")
    };
    let result = edit(&env, &input).await;
    assert_eq!(refused(&result), [(task, Code::ClsParentClosed)]);
    assert_eq!(
        item(&env, task).await.parent().map(|p| p.id.get()),
        Some(old)
    );
    // Closed first, a Task may then get a closed parent (FR-CLS-005).
    env.reopen(old).await.expect("reopen");
    env.reopen(task).await.expect("reopen");
    env.close(new).await.expect("close");
    let refusal = edit(
        &env,
        &BulkEditInput {
            wiids: vec![task.to_string()],
            parent: Some(Some(new.to_string())),
            ..BulkEditInput::default()
        },
    )
    .await;
    assert_eq!(refused(&refusal), [(task, Code::ClsNewParentClosed)]);
    let result = edit(
        &env,
        &BulkEditInput {
            parent: Some(Some(new.to_string())),
            ..to_state(&[task], "closed")
        },
    )
    .await;
    assert_eq!(changed(&result), [task]);
    env.stop().await;
}

/// FR-VIEW-101: a tag in both lists ends removed: Task #20, which has it, loses it with one entry,
/// and Task #27, which has not, is accepted unchanged.
#[tokio::test]
async fn fr_view_101_a_tag_in_both_lists_ends_removed() {
    let env = Env::start().await;
    let frontend = tag(&env, "frontend").await;
    let (t20, t27) = (env.wi("task", None).await, env.wi("task", None).await);
    apply(&env, t20, frontend).await;
    let since = log_len(&env).await;
    let result = edit(
        &env,
        &BulkEditInput {
            wiids: vec![t20.to_string(), t27.to_string()],
            add_tags: vec![frontend.to_string()],
            remove_tags: vec![frontend.to_string()],
            ..BulkEditInput::default()
        },
    )
    .await;
    assert_eq!(
        (changed(&result), unchanged(&result)),
        (vec![t20], vec![t27])
    );
    assert_eq!(result.changed[0].replaced, [], "removed on request");
    for id in [t20, t27] {
        assert_eq!(tags_of(&env, id).await, Vec::<u16>::new());
    }
    assert_eq!(summary(&modified(&env, since).await), [(t20, vec!["tags"])]);
    env.stop().await;
}

/// FR-SPR-020, FR-REL-015, FR-VIEW-100, FR-VIEW-102: a closed Sprint and a released Release refuse
/// each Work Item on its own; one already in them is accepted, as is a change of the assignee.
#[tokio::test]
async fn fr_view_102_a_frozen_sprint_or_release_refuses_each_work_item() {
    let env = Env::start().await;
    let (s1, r1) = (sprint(&env, "S1").await, release(&env, "R1").await);
    let inside = env.wi("task", None).await;
    env.patch(
        inside,
        &WorkItemPatch {
            sprint: Some(Some(s1.to_string())),
            release: Some(Some(r1.to_string())),
            ..WorkItemPatch::default()
        },
    )
    .await
    .expect("assign");
    env.close(inside).await.expect("close");
    close_sprint(&env, s1).await;
    ship(&env, r1).await;
    let outside = env.wi("task", None).await;
    let wiids = vec![inside, outside];
    let to_sprint = |sprint| BulkEditInput {
        wiids: wiids.clone().iter().map(ToString::to_string).collect(),
        sprint: Some(sprint),
        ..BulkEditInput::default()
    };
    let to_release = |release| BulkEditInput {
        wiids: wiids.clone().iter().map(ToString::to_string).collect(),
        release: Some(release),
        ..BulkEditInput::default()
    };
    let result = edit(&env, &to_sprint(Some(s1.to_string()))).await;
    assert_eq!(unchanged(&result), [inside]);
    assert_eq!(refused(&result), [(outside, Code::SprAssignmentFrozen)]);
    let result = edit(&env, &to_sprint(None)).await;
    assert_eq!(unchanged(&result), [outside]);
    assert_eq!(refused(&result), [(inside, Code::SprAssignmentFrozen)]);
    assert_eq!(
        result.refused[0].error.extension(),
        Some(&ErrorExtension::ClosedSprint(Some(s1.into())))
    );
    let result = edit(&env, &to_release(Some(r1.to_string()))).await;
    assert_eq!(unchanged(&result), [inside]);
    assert_eq!(refused(&result), [(outside, Code::RelAssignmentFrozen)]);
    let result = edit(&env, &to_release(None)).await;
    assert_eq!(refused(&result), [(inside, Code::RelAssignmentFrozen)]);
    let result = edit(&env, &to_state(&wiids, "open")).await;
    assert_eq!(refused(&result), [(inside, Code::ClsReopenFrozen)]);
    // One change refused, none made (FR-VIEW-099).
    let result = edit(
        &env,
        &BulkEditInput {
            assignee: Some(Some(UserInput::from(env.member.id))),
            ..to_sprint(None)
        },
    )
    .await;
    assert_eq!(refused(&result), [(inside, Code::SprAssignmentFrozen)]);
    assert_eq!(item(&env, inside).await.assignee(), None);
    let result = edit(&env, &assign(&wiids, env.member.id)).await;
    assert_eq!(
        (changed(&result), unchanged(&result)),
        (vec![inside], vec![outside]),
        "the other was assigned above"
    );
    env.stop().await;
}

/// FR-VIEW-101, FR-SPR-011, FR-REL-007, FR-WI-016: a field that a kind does not admit refuses the
/// Work Items of that kind; clearing it is accepted, since it is already empty.
#[tokio::test]
async fn fr_view_101_the_kinds_are_checked_on_each_work_item() {
    let env = Env::start().await;
    let (s1, r1) = (sprint(&env, "S1").await, release(&env, "R1").await);
    let (epic, task, issue) = (
        env.wi("epic", None).await,
        env.wi("task", None).await,
        env.wi("issue", None).await,
    );
    let story = env.wi("userstory", None).await;
    let wiids = vec![epic, task, issue];
    let with = |sprint, release, parent| BulkEditInput {
        wiids: wiids.clone().iter().map(ToString::to_string).collect(),
        sprint,
        release,
        parent,
        ..BulkEditInput::default()
    };
    assert_eq!(
        refused(&edit(&env, &with(Some(Some(s1.to_string())), None, None)).await),
        [(epic, Code::SprKindNotAllowed)]
    );
    assert_eq!(
        refused(&edit(&env, &with(None, Some(Some(r1.to_string())), None)).await),
        [(issue, Code::RelKindNotAllowed)]
    );
    assert_eq!(
        refused(&edit(&env, &with(None, None, Some(Some(story.to_string())))).await),
        [
            (epic, Code::WiParentNotAllowed),
            (issue, Code::WiParentNotAllowed)
        ]
    );
    let cleared = edit(&env, &with(Some(None), Some(None), Some(None))).await;
    assert_eq!(changed(&cleared), wiids);
    env.stop().await;
}

// ---------------------------------------------------------------------------------------------
// The refusals of the whole operation, and failures
// ---------------------------------------------------------------------------------------------

/// FR-VIEW-098: 100 Work Items are accepted, 101 refused with the limit and nothing changed.
#[tokio::test]
async fn fr_view_098_at_most_100_work_items() {
    let env = Env::start().await;
    let mut wiids = Vec::new();
    for _ in 0..101 {
        wiids.push(env.wi("task", None).await);
    }
    let since = log_len(&env).await;
    let error = assert_field(
        edit_as(&env, &env.member.caller, &assign(&wiids, env.member.id)).await,
        "wiids",
        FieldCode::LimitExceeded,
    );
    assert_eq!(error.errors()[0].limit, Some(100));
    assert_eq!(modified(&env, since).await, []);
    let started = std::time::Instant::now();
    let result = edit(&env, &assign(&wiids[..100], env.member.id)).await;
    println!("100 Work Items edited in {:?}", started.elapsed());
    assert_eq!(changed(&result), wiids[..100]);
    assert_eq!(modified(&env, since).await.len(), 100);
    env.stop().await;
}

/// FR-VIEW-098, FR-VIEW-102: what refuses the whole operation, each with nothing changed: a caller
/// who may not write, no Work Item, a repeated one, no change, an unknown state, an assignee who
/// cannot be assigned, and a tag, Sprint, Release or parent that does not exist.
#[tokio::test]
async fn fr_view_102_refusals_of_the_whole_operation() {
    let env = Env::start().await;
    let task = env.wi("task", None).await;
    let good = assign(&[task], env.member.id);
    let since = log_len(&env).await;
    assert_code(
        edit_as(&env, &env.viewer.caller, &good).await,
        Code::Forbidden,
    );
    let whole = async |input: BulkEditInput| edit_as(&env, &env.member.caller, &input).await;
    assert_field(
        whole(assign(&[], env.member.id)).await,
        "wiids",
        FieldCode::Required,
    );
    let error = assert_field(
        whole(assign(&[task, 999, task], env.member.id)).await,
        "wiids",
        FieldCode::Repeated,
    );
    assert_eq!(error.errors()[0].duplicates, Some(vec![task]));
    assert_field(
        whole(BulkEditInput {
            wiids: vec![task.to_string()],
            ..BulkEditInput::default()
        })
        .await,
        "changes",
        FieldCode::Required,
    );
    assert_field(
        whole(to_state(&[task], "done")).await,
        "state",
        FieldCode::Malformed,
    );
    assert_code(
        whole(assign(&[task], env.viewer.id)).await,
        Code::WiAssigneeIneligible,
    );
    assert_code(whole(assign(&[task], 999_999)).await, Code::NotFound);
    let known = tag(&env, "known").await;
    let since_tag = log_len(&env).await;
    assert_eq!(since_tag, since + 1);
    let base = BulkEditInput {
        add_tags: vec![known.to_string()],
        ..good
    };
    for (field, input) in [
        (
            "add_tags",
            BulkEditInput {
                add_tags: vec![known.to_string(), "999".to_owned()],
                ..base.clone()
            },
        ),
        (
            "remove_tags",
            BulkEditInput {
                remove_tags: vec!["999".to_owned()],
                ..base.clone()
            },
        ),
        (
            "sprint",
            BulkEditInput {
                sprint: Some(Some("999".to_owned())),
                ..base.clone()
            },
        ),
        (
            "release",
            BulkEditInput {
                release: Some(Some("999".to_owned())),
                ..base.clone()
            },
        ),
        (
            "parent",
            BulkEditInput {
                parent: Some(Some("999".to_owned())),
                ..base.clone()
            },
        ),
        (
            // Beyond the range of the ids of Work Items.
            "parent",
            BulkEditInput {
                parent: Some(Some(u32::MAX.to_string())),
                ..base.clone()
            },
        ),
    ] {
        let given = match &input.parent {
            Some(Some(parent)) => parent.clone(),
            _ => "999".to_owned(),
        };
        // A tag is refused as in every other request (FR-TAG-021).
        let (code, requirement) = if field.ends_with("_tags") {
            (Code::NotFound, "FR-TAG-021")
        } else {
            (Code::ReferenceNotFound, "FR-VIEW-102")
        };
        let error = assert_code(whole(input).await, code);
        assert_eq!(
            error.extension(),
            Some(&ErrorExtension::MissingReference {
                field,
                given: vec![given],
            })
        );
        assert_eq!(error.requirement(), Some(requirement));
    }
    assert_eq!(modified(&env, since_tag).await, []);
    let kept = env.get(task).await;
    assert_eq!((kept.assignee, kept.tags), (None, Vec::new()));
    env.stop().await;
}

/// FR-VIEW-102: a selected Work Item that no longer exists is reported as refused, without a title,
/// and the others are updated.
#[tokio::test]
async fn fr_view_102_a_missing_work_item_is_a_refused_one() {
    let env = Env::start().await;
    let (t20, t27) = (env.wi("task", None).await, env.wi("task", None).await);
    env.services()
        .work_items()
        .delete_work_item(&env.member.caller, PROJECT, t27)
        .await
        .expect("delete");
    let result = edit(&env, &assign(&[t27, t20, u32::MAX], env.member.id)).await;
    assert_eq!(changed(&result), [t20]);
    assert_eq!(
        refused(&result),
        [(t27, Code::NotFound), (u32::MAX, Code::NotFound)]
    );
    assert!(result.refused.iter().all(|r| r.item.title.is_none()));
    env.stop().await;
}

/// A failure of the database is no refusal: the Work Items updated before it stay updated and are
/// reported so, the one at which it happened and those after it are named apart; as the first
/// thing that happens, it is the error of the whole operation.
#[tokio::test]
async fn fr_view_102_a_database_failure_is_reported_as_one() {
    let env = Env::start().await;
    let mut ids = Vec::new();
    for title in ["A", "B", "C", "D"] {
        let input = NewWorkItemInput {
            title: Some(title.to_owned()),
            ..new_wi("task", None)
        };
        ids.push(
            env.create(&env.member.caller, &input)
                .await
                .expect("create"),
        );
    }
    let story = env.wi("userstory", None).await;
    let child = env.wi("task", Some(story)).await;
    let mut root = env.server.root().await;
    root.execute(&format!(
        "CREATE TRIGGER planner_{PROJECT}.broken BEFORE UPDATE ON planner_{PROJECT}.work_items \
         FOR EACH ROW BEGIN IF NEW.id = {} THEN SIGNAL SQLSTATE '45000'; END IF; END",
        ids[1]
    ))
    .await;
    let since = log_len(&env).await;
    let mut wiids = vec![story];
    wiids.extend(&ids);
    let result = edit_as(&env, &env.member.caller, &to_state(&wiids, "closed"))
        .await
        .expect("a partial outcome");
    assert_eq!(changed(&result), [ids[0]]);
    assert_eq!(refused(&result), [(story, Code::ClsOpenChildren)]);
    let failure = result.failure.expect("the failure");
    assert_eq!(failure.error.code(), Code::Internal);
    assert_eq!(failure.at.wiid, ids[1]);
    assert_eq!(failure.at.title.as_ref().map(Title::as_str), Some("B"));
    assert_eq!(
        failure
            .not_reached
            .iter()
            .map(|i| i.wiid)
            .collect::<Vec<_>>(),
        ids[2..]
    );
    assert_eq!(
        summary(&modified(&env, since).await),
        [(ids[0], vec!["closeddt"])]
    );
    for id in [ids[1], ids[2], ids[3], child] {
        assert!(is_open(&env, id).await, "{id}");
    }
    let since = log_len(&env).await;
    let order = [ids[1], ids[2]];
    assert_code(
        edit_as(&env, &env.member.caller, &to_state(&order, "closed")).await,
        Code::Internal,
    );
    assert_eq!(modified(&env, since).await, []);
    assert!(is_open(&env, ids[2]).await);
    root.execute(&format!("DROP TRIGGER planner_{PROJECT}.broken"))
        .await;
    root.close().await;
    env.stop().await;
}

/// Two bulk edits of the same Work Items in opposite orders, with a tag change that maintains the
/// cards, both end, and leave what one of the two serial orders leaves (L3, L4).
#[tokio::test]
async fn fr_view_099_two_bulk_edits_at_once() {
    let env = Env::start().await;
    let (red, blue) = (tag(&env, "red").await, tag(&env, "blue").await);
    board(&env, "B", &[red, blue]).await;
    let mut wiids = Vec::new();
    for _ in 0..8 {
        wiids.push(env.wi("task", None).await);
    }
    let one = BulkEditInput {
        add_tags: vec![red.to_string()],
        ..to_state(&wiids, "closed")
    };
    wiids.reverse();
    let two = BulkEditInput {
        wiids: wiids.clone().iter().map(ToString::to_string).collect(),
        add_tags: vec![blue.to_string()],
        ..BulkEditInput::default()
    };
    let (a, b) = tokio::join!(edit(&env, &one), edit(&env, &two));
    assert_eq!((a.refused.len(), b.refused.len()), (0, 0));
    for id in wiids {
        assert_eq!(tags_of(&env, id).await, [red, blue]);
        assert!(!is_open(&env, id).await);
    }
    env.stop().await;
}

/// FR-VIEW-095: the panel offers the Sprints that are not closed and the Releases that are not
/// released.
#[tokio::test]
async fn fr_view_095_the_sprints_and_releases_offered() {
    let env = Env::start().await;
    let (s1, s2) = (sprint(&env, "S1").await, sprint(&env, "S2").await);
    let (r1, r2) = (release(&env, "R1").await, release(&env, "R2").await);
    close_sprint(&env, s1).await;
    ship(&env, r1).await;
    env.services()
        .sprints()
        .activate_sprint(&env.member.caller, PROJECT, s2)
        .await
        .expect("an active Sprint is offered");
    let options = env
        .services()
        .views()
        .bulk_edit_options(&env.member.caller, PROJECT)
        .await
        .expect("options");
    let sprints: Vec<_> = options.sprints.iter().map(|s| s.id.get()).collect();
    let releases: Vec<_> = options.releases.iter().map(|r| r.id.get()).collect();
    assert_eq!((sprints, releases), (vec![s2], vec![r2]));
    env.stop().await;
}

// ---------------------------------------------------------------------------------------------
// The bulk edit of the WEB API (FR-VIEW-104, FR-VIEW-105)
// ---------------------------------------------------------------------------------------------

/// FR-VIEW-104, FR-VIEW-105, FR-TAG-016, FR-CLI-018: the WEB API makes the same bulk edit, with a tag
/// by its written form and the assignee by e-mail address, and answers with what became of each Work
/// Item and the tags replaced; a refusal of the whole operation is a problem and changes nothing.
#[tokio::test]
async fn fr_view_104_105_the_bulk_edit_over_http() {
    use rules_support::{assert_problem, json};
    use serde_json::json;

    let env = Env::start().await;
    let (low, high) = (
        scoped(&env, "prioridade", "3-baixa").await,
        scoped(&env, "prioridade", "2-alta").await,
    );
    let s1 = sprint(&env, "S1").await;
    let (t20, t27) = (env.wi("task", None).await, env.wi("task", None).await);
    let epic = env.wi("epic", None).await;
    apply(&env, t20, low).await;
    let token = env.token(env.member.id).await;
    let client = env.server.client();
    let post = async |body: serde_json::Value| {
        json(
            client
                .api(
                    reqwest::Method::POST,
                    &format!("/api/v1/projects/{PROJECT}/workitems/bulk"),
                    &token,
                )
                .json(&body)
                .send()
                .await
                .expect("send"),
        )
        .await
    };
    let input = json!({
        "wiids": [t27, epic, t20, 999_999], "add_tags": ["prioridade::2-alta"], "sprint": s1,
    });
    let (status, body) = post(input.clone()).await;
    assert_eq!(status.as_u16(), 200, "{body}");
    assert_eq!(body["outcome"], "some");
    assert_eq!(body["changed"], json!([t27, t20]));
    assert_eq!(body["unchanged"], json!([]));
    assert_eq!(body["replaced_tags"].as_array().map(Vec::len), Some(1));
    assert_eq!(body["replaced_tags"][0]["id"], t20);
    assert_eq!(body["replaced_tags"][0]["tags"][0]["id"], low);
    assert_eq!(body["replaced_tags"][0]["tags"][0]["value"], "3-baixa");
    assert_eq!(
        (&body["refused"][0]["id"], &body["refused"][0]["code"]),
        (&json!(epic), &json!("SPR_KIND_NOT_ALLOWED"))
    );
    assert_eq!(
        (&body["refused"][1]["id"], &body["refused"][1]["code"]),
        (&json!(999_999), &json!("NOT_FOUND"))
    );
    assert_eq!(tags_of(&env, epic).await, Vec::<u16>::new(), "all or none");
    assert_eq!(tags_of(&env, t20).await, [high]);

    let since = log_len(&env).await;
    let (_, body) = post(input).await;
    assert_eq!(
        (&body["changed"], &body["unchanged"]),
        (&json!([]), &json!([t27, t20]))
    );
    assert_eq!(modified(&env, since).await, []);
    let (_, body) = post(json!({"wiids": [t27, t20], "sprint": null})).await;
    assert_eq!(body["outcome"], "all");
    assert_eq!(body["refused"], json!([]));

    let since = log_len(&env).await;
    let (status, body) = post(json!({"wiids": [t20], "add_tags": ["prioridade::9"]})).await;
    assert_problem(status, &body, 404, "NOT_FOUND");
    assert_eq!(body["missing_tags"], json!(["prioridade::9"]));
    let (status, body) = post(json!({"wiids": [t20], "release": 99})).await;
    assert_problem(status, &body, 422, "REFERENCE_NOT_FOUND");
    assert_eq!(
        body["missing_reference"],
        json!({"field": "release", "value": "99"})
    );
    let (status, body) = post(json!({
        "wiids": [t20], "add_tags": [low, "prioridade::2-alta"],
    }))
    .await;
    assert_problem(status, &body, 409, "TAG_NAME_CONFLICT");
    let (status, body) = post(json!({"wiids": [t20]})).await;
    assert_problem(status, &body, 400, "VALIDATION_FAILED");
    assert_eq!(body["errors"][0]["field"], "changes");
    // FR-PLT-038, FR-VIEW-102: the state cannot be cleared.
    let (status, body) = post(json!({"wiids": [t20], "state": null, "sprint": s1})).await;
    assert_problem(status, &body, 400, "VALIDATION_FAILED");
    assert_eq!(
        body["errors"],
        json!([{"field": "state", "code": "REQUIRED", "requirement": "FR-VIEW-102"}])
    );
    let (status, body) =
        post(json!({"wiids": (1..=101).collect::<Vec<_>>(), "state": "open"})).await;
    assert_problem(status, &body, 400, "VALIDATION_FAILED");
    assert_eq!(body["errors"][0]["limit"], 100);
    assert_eq!(modified(&env, since).await, []);
    env.stop().await;
}

/// The tag `name::value`.
async fn scoped(env: &Env, name: &str, value: &str) -> u16 {
    env.services()
        .tags()
        .create_tag(
            &env.member.caller,
            PROJECT,
            &NewTagInput {
                name: Some(name.to_owned()),
                value: Some(value.to_owned()),
                ..NewTagInput::default()
            },
        )
        .await
        .expect("tag")
        .id
        .get()
}
