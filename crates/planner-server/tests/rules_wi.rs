//! Rule tests of Work Items, closing rules, blocking links and deletion through the real server
//! (testing.md › Integration tests, Rules; work-items.md, closing-rules.md; web-api.md ›
//! Business-rule codes; data-integrity-and-concurrency.md › Rule enforcement, Work Item
//! deletion).
//!
//! Each test calls the `IServices` the production container builds, against MariaDB, as the
//! WEBSITE does; the PATCH and system-field cases go over HTTP with a token, since they are about
//! the WEB API representation. Every test name cites the requirements it proves.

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

use planner_business_contracts::dto::{
    NewCommentInput, NewReleaseInput, NewSprintInput, NewTagInput, ReleaseInput, WorkItemPatch,
};
use planner_business_contracts::error::{Code, ErrorExtension, FieldCode};
use planner_business_contracts::services::comments::ICommentService;
use planner_business_contracts::services::registry::IServices;
use planner_business_contracts::services::releases::IReleaseService;
use planner_business_contracts::services::sprints::ISprintService;
use planner_business_contracts::services::tags::ITagService;
use planner_business_contracts::services::work_items::IWorkItemService;
use planner_domain::enums::WorkItemKind;
use planner_testkit::clock::now;
use rules_support::{
    Env, PROJECT, assert_code, assert_field, assert_problem, json, keys, new_wi, today, within,
};
use serde_json::json;
use support::Method;

const KINDS: [&str; 8] = [
    "epic",
    "feature",
    "userstory",
    "task",
    "defect",
    "refactoring",
    "spike",
    "issue",
];

/// A Sprint of the project, as the member; `active` activates it.
async fn sprint(env: &Env, name: &str, active: bool) -> u16 {
    let input = NewSprintInput {
        name: Some(name.to_owned()),
        goal: None,
        startdt: Some("2026-01-01".to_owned()),
        enddt: Some("2026-01-14".to_owned()),
    };
    let sprints = env.services().sprints();
    let id = sprints
        .create_sprint(&env.member.caller, PROJECT, &input)
        .await
        .expect("create sprint")
        .sprint
        .id
        .get();
    if active {
        sprints
            .activate_sprint(&env.member.caller, PROJECT, id)
            .await
            .expect("activate sprint");
    }
    id
}

/// A Release of the project, as the member.
async fn release(env: &Env, name: &str) -> u16 {
    let input = NewReleaseInput {
        name: Some(name.to_owned()),
        ..NewReleaseInput::default()
    };
    env.services()
        .releases()
        .create_release(&env.member.caller, PROJECT, &input)
        .await
        .expect("create release")
        .release
        .id
        .get()
}

fn set_sprint(sprint: Option<u16>) -> WorkItemPatch {
    WorkItemPatch {
        sprint: Some(sprint.map(|id| id.to_string())),
        ..WorkItemPatch::default()
    }
}

fn set_release(release: Option<u16>) -> WorkItemPatch {
    WorkItemPatch {
        release: Some(release.map(|id| id.to_string())),
        ..WorkItemPatch::default()
    }
}

fn set_parent(parent: Option<u32>) -> WorkItemPatch {
    WorkItemPatch {
        parent: Some(parent.map(|id| id.to_string())),
        ..WorkItemPatch::default()
    }
}

/// FR-WI-001, FR-WI-002, FR-WI-003, FR-WI-004: every kind is created with the base structure;
/// ids are automatic, increasing and unique across kinds. FR-WI-005, FR-WI-025: missing
/// `kind`, `title` or `desc`, an unknown kind and a 201-character title are refused; 200 is
/// accepted. FR-WI-006: a new Work Item is open.
#[tokio::test(flavor = "multi_thread")]
async fn fr_wi_001_to_006_and_025_kinds_ids_and_mandatory_fields() {
    let env = Env::start().await;
    let mut previous = 0;
    for kind in KINDS {
        let id = env.wi(kind, None).await;
        assert!(
            id > previous,
            "ids increase across kinds (FR-WI-003, FR-WI-004)"
        );
        previous = id;
        let detail = env.get(id).await;
        assert_eq!(detail.item.kind().as_str(), kind);
        assert_eq!(detail.item.title.as_str(), format!("a {kind}"));
        assert!(detail.item.closeddt().is_none(), "FR-WI-006");
    }

    let caller = &env.member.caller;
    for (field, mut input) in [
        ("kind", new_wi("task", None)),
        ("title", new_wi("task", None)),
        ("desc", new_wi("task", None)),
    ] {
        match field {
            "kind" => input.kind = None,
            "title" => input.title = None,
            _ => input.desc = None,
        }
        assert_field(env.create(caller, &input).await, field, FieldCode::Required);
    }
    let mut blank = new_wi("task", None);
    blank.title = Some("   ".to_owned());
    assert_field(
        env.create(caller, &blank).await,
        "title",
        FieldCode::Required,
    );
    let mut unknown = new_wi("task", None);
    unknown.kind = Some("story".to_owned());
    assert_code(env.create(caller, &unknown).await, Code::ValidationFailed);

    let mut long = new_wi("task", None);
    long.title = Some("é".repeat(201));
    // The requirement cited at creation is the subject of the test below.
    assert_field(env.create(caller, &long).await, "title", FieldCode::TooLong);
    long.title = Some("é".repeat(200));
    let id = env.create(caller, &long).await.expect("200 code points");
    let too_long = WorkItemPatch {
        title: Some(Some("é".repeat(201))),
        ..WorkItemPatch::default()
    };
    let error = assert_field(env.patch(id, &too_long).await, "title", FieldCode::TooLong);
    assert_eq!(error.errors()[0].requirement, "FR-WI-025");

    env.stop().await;
}

/// FR-WI-025, web-api.md › Field-error codes ("the requirement of the field's rule"): a
/// 201-character title at creation is `TOO_LONG` citing FR-WI-025, as the update does.
/// Regression for the FINDING on #117 (fixed by #187).
#[tokio::test(flavor = "multi_thread")]
async fn fr_wi_025_too_long_title_at_creation_cites_fr_wi_025() {
    let env = Env::start().await;
    let mut long = new_wi("task", None);
    long.title = Some("é".repeat(201));
    let error = assert_field(
        env.create(&env.member.caller, &long).await,
        "title",
        FieldCode::TooLong,
    );
    assert_eq!(error.errors()[0].requirement, "FR-WI-025");
    env.stop().await;
}

/// FR-WI-016: the dialog that creates a Work Item, opened with a parent that admits no child, is
/// refused with the kinds that admit one; no child is chosen yet, so none is named.
#[tokio::test(flavor = "multi_thread")]
async fn fr_wi_016_the_create_dialog_names_the_kinds_that_admit_a_child() {
    let env = Env::start().await;
    let task = env.wi("task", None).await;
    let response = env
        .server
        .client()
        .web(
            Method::GET,
            &format!("/projects/{PROJECT}/workitems/new?parent={task}"),
            &env.member.session,
        )
        .header("hx-request", "true")
        .send()
        .await
        .expect("the create dialog");
    assert_eq!(response.status().as_u16(), 409);
    let page = response.text().await.expect("body");
    assert!(page.contains("WI_PARENT_NOT_ALLOWED"), "{page}");
    assert!(
        page.contains(
            "Kinds allowed as parent: epic, feature, userstory, defect, refactoring, spike."
        ),
        "{page}"
    );
    assert!(!page.contains("Its kind"), "{page}");
    env.stop().await;
}

/// FR-WI-010 / `WI_KIND_IMMUTABLE`: a Task's kind cannot become `defect`.
/// FR-WI-016, BR-WI-014, BR-WI-015, BR-WI-016 / `WI_PARENT_NOT_ALLOWED`: an Epic cannot parent a
/// Task; a Defect cannot take a Feature parent; Epics and Issues never take a parent; every
/// allowed pair of BR-WI-014 is accepted. FR-WI-015, FR-WI-022: a parentless open Task takes an
/// open User Story as parent, and the parent can be changed and cleared.
#[tokio::test(flavor = "multi_thread")]
async fn fr_wi_010_016_022_kind_immutable_and_hierarchy() {
    let env = Env::start().await;
    let task = env.wi("task", None).await;
    let kind = WorkItemPatch {
        kind: Some(Some("defect".to_owned())),
        ..WorkItemPatch::default()
    };
    assert_code(env.patch(task, &kind).await, Code::WiKindImmutable);
    assert_eq!(env.get(task).await.item.kind(), WorkItemKind::Task);

    let epic = env.wi("epic", None).await;
    assert_code(
        env.create(&env.member.caller, &new_wi("task", Some(epic)))
            .await,
        Code::WiParentNotAllowed,
    );
    let feature = env.wi("feature", None).await;
    let defect = env.wi("defect", None).await;
    assert_code(
        env.patch(defect, &set_parent(Some(feature))).await,
        Code::WiParentNotAllowed,
    );
    let other_epic = env.wi("epic", None).await;
    let issue = env.wi("issue", None).await;
    assert_code(
        env.patch(other_epic, &set_parent(Some(epic))).await,
        Code::WiParentNotAllowed,
    );
    assert_code(
        env.create(&env.member.caller, &new_wi("issue", Some(defect)))
            .await,
        Code::WiParentNotAllowed,
    );
    assert_code(
        env.patch(issue, &set_parent(Some(feature))).await,
        Code::WiParentNotAllowed,
    );

    // Every allowed combination of BR-WI-014.
    let story = env.wi("userstory", Some(feature)).await;
    env.wi("feature", Some(epic)).await;
    for parent_kind in ["userstory", "defect", "refactoring", "spike"] {
        let parent = env.wi(parent_kind, None).await;
        env.wi("task", Some(parent)).await;
    }

    // FR-WI-015, FR-WI-022: set, change and clear.
    let parentless = env.wi("task", None).await;
    let detail = env
        .patch(parentless, &set_parent(Some(story)))
        .await
        .expect("set parent");
    assert_eq!(detail.item.parent().map(|p| p.id.get()), Some(story));
    let other_story = env.wi("userstory", None).await;
    let detail = env
        .patch(parentless, &set_parent(Some(other_story)))
        .await
        .expect("change parent");
    assert_eq!(detail.item.parent().map(|p| p.id.get()), Some(other_story));
    let detail = env
        .patch(parentless, &set_parent(None))
        .await
        .expect("clear parent");
    assert!(detail.item.parent().is_none());

    env.stop().await;
}

/// UC-CLS-001 main flow, FR-WI-007: a Feature whose User Stories are closed and which no open
/// Issue blocks is closed, `closeddt` the UTC time of the operation; an audit `modify`
/// `workitem` entry is written. FR-WI-008: reopen clears `closeddt`. BR-WI-019: an Epic with no
/// Features closes. FR-CLS-007 / `CLS_ALREADY_CLOSED`: closing again is refused and `closeddt`
/// is unchanged. FR-CLS-008 / `CLS_NOT_CLOSED`: reopening an open Task is refused.
#[tokio::test(flavor = "multi_thread")]
async fn uc_cls_001_fr_wi_007_008_fr_cls_007_008_close_and_reopen() {
    let env = Env::start().await;
    let feature = env.wi("feature", None).await;
    let story = env.wi("userstory", Some(feature)).await;
    env.close(story).await.expect("close the story");

    let since = env.audit().await.len();
    let before = now();
    let closed = env.close(feature).await.expect("close the feature");
    let after = now();
    let closeddt = closed.item.closeddt().expect("closeddt set (FR-WI-007)");
    assert!(
        within(closeddt.to_whole_seconds(), before, after),
        "{closeddt:?}"
    );
    let entries = env.audit_after(since).await;
    assert_eq!(keys(&entries), [("modify", "workitem", feature)]);
    assert_eq!(entries[0].deviceid, "GUI");

    // FR-CLS-007: refused, closeddt unchanged.
    assert_code(env.close(feature).await, Code::ClsAlreadyClosed);
    assert_eq!(env.get(feature).await.item.closeddt(), Some(closeddt));

    // FR-WI-008, then FR-CLS-008.
    let reopened = env.reopen(feature).await.expect("reopen");
    assert!(reopened.item.closeddt().is_none());
    let task = env.wi("task", None).await;
    assert_code(env.reopen(task).await, Code::ClsNotClosed);

    // BR-WI-019: no minimum number of children.
    let epic = env.wi("epic", None).await;
    env.close(epic)
        .await
        .expect("an Epic with no Features closes");

    env.stop().await;
}

/// UC-CLS-001 alternate flow 1a. BR-CLS-001, FR-CLS-001 / `CLS_OPEN_CHILDREN`: a User Story
/// with an open Task, an Epic with an open Feature, a Feature with an open User Story and a
/// Defect, Refactoring or Spike with an open Task stay open. BR-CLS-003: the User Story is done
/// only when all of its Tasks are closed. BR-CLS-002 / `CLS_BLOCKED_BY_OPEN_ISSUE`: a Task, and
/// an Issue, blocked by an open Issue stay open; once the blocker is closed they close.
#[tokio::test(flavor = "multi_thread")]
async fn br_cls_001_002_003_open_children_and_open_blockers() {
    let env = Env::start().await;
    let story = env.wi("userstory", None).await;
    let first = env.wi("task", Some(story)).await;
    let second = env.wi("task", Some(story)).await;
    let error = assert_code(env.close(story).await, Code::ClsOpenChildren);
    assert_eq!(error.requirement(), Some("BR-CLS-001"));
    assert!(
        env.get(story).await.item.closeddt().is_none(),
        "stays open (1a)"
    );
    env.close(first).await.expect("close the first task");
    assert_code(env.close(story).await, Code::ClsOpenChildren);
    env.close(second).await.expect("close the second task");
    env.close(story)
        .await
        .expect("BR-CLS-003: all Tasks finished");

    let epic = env.wi("epic", None).await;
    let feature = env.wi("feature", Some(epic)).await;
    assert_code(env.close(epic).await, Code::ClsOpenChildren);
    env.wi("userstory", Some(feature)).await;
    assert_code(env.close(feature).await, Code::ClsOpenChildren);
    for kind in ["defect", "refactoring", "spike"] {
        let parent = env.wi(kind, None).await;
        env.wi("task", Some(parent)).await;
        assert_code(env.close(parent).await, Code::ClsOpenChildren);
    }

    let task = env.wi("task", None).await;
    let blocker = env.wi("issue", None).await;
    env.block(blocker, task).await.expect("block the task");
    let error = assert_code(env.close(task).await, Code::ClsBlockedByOpenIssue);
    assert_eq!(error.requirement(), Some("BR-CLS-002"));
    let blocked_issue = env.wi("issue", None).await;
    env.block(blocker, blocked_issue)
        .await
        .expect("block the issue");
    assert_code(env.close(blocked_issue).await, Code::ClsBlockedByOpenIssue);
    env.close(blocker).await.expect("close the blocker");
    env.close(task).await.expect("no open blocker left");
    env.close(blocked_issue)
        .await
        .expect("no open blocker left");

    env.stop().await;
}

/// FR-CLS-002 / `CLS_PARENT_CLOSED`: no Task is created under a closed User Story, and a closed
/// Task under a closed User Story is not reopened. FR-CLS-003 / `CLS_BLOCKS_CLOSED_ITEM`: a
/// closed Issue that blocks a closed Task is not reopened. FR-CLS-004 /
/// `CLS_LINK_TO_CLOSED_ITEM`: an open Issue cannot start blocking a closed Task. FR-CLS-005 /
/// `CLS_NEW_PARENT_CLOSED`: an open Task cannot take a closed User Story as parent.
#[tokio::test(flavor = "multi_thread")]
async fn fr_cls_002_to_005_closed_parents_and_blocked_items() {
    let env = Env::start().await;
    let story = env.wi("userstory", None).await;
    let task = env.wi("task", Some(story)).await;
    env.close(task).await.expect("close task");
    env.close(story).await.expect("close story");
    // FR-CLS-002: both refusals name the closed parent (web-api.md Errors, `parent`).
    let error = assert_code(
        env.create(&env.member.caller, &new_wi("task", Some(story)))
            .await,
        Code::ClsParentClosed,
    );
    assert_eq!(error.extension(), Some(&ErrorExtension::Parent(story)));
    let error = assert_code(env.reopen(task).await, Code::ClsParentClosed);
    assert_eq!(error.requirement(), Some("FR-CLS-002"));
    assert_eq!(error.extension(), Some(&ErrorExtension::Parent(story)));

    // FR-CLS-003: the Issue blocks two closed Tasks and an open one: the closed ones named,
    // ascending, the open one not.
    let closed_task = env.wi("task", None).await;
    let second_closed = env.wi("task", None).await;
    let still_open = env.wi("task", None).await;
    let issue = env.wi("issue", None).await;
    for blocked in [still_open, second_closed, closed_task] {
        env.block(issue, blocked)
            .await
            .expect("link while both open");
    }
    env.close(issue).await.expect("close the issue");
    env.close(closed_task).await.expect("close the task");
    env.close(second_closed).await.expect("close the task");
    let error = assert_code(env.reopen(issue).await, Code::ClsBlocksClosedItem);
    assert_eq!(error.requirement(), Some("FR-CLS-003"));
    assert_eq!(
        error.extension(),
        Some(&ErrorExtension::ClosedItems(vec![
            closed_task,
            second_closed
        ]))
    );
    assert!(
        env.get(issue).await.item.closeddt().is_some(),
        "stays closed"
    );

    let open_issue = env.wi("issue", None).await;
    assert_code(
        env.block(open_issue, closed_task).await,
        Code::ClsLinkToClosedItem,
    );

    let open_task = env.wi("task", None).await;
    assert_code(
        env.patch(open_task, &set_parent(Some(story))).await,
        Code::ClsNewParentClosed,
    );

    env.stop().await;
}

/// FR-CLS-006 / `CLS_REOPEN_FROZEN`: a closed Task of a closed Sprint, or of a released Release,
/// is not reopened. FR-WI-024 / `WI_DELETE_FROZEN`: nor deleted. FR-WI-020: a closed Task of an
/// open Sprint is deleted.
#[tokio::test(flavor = "multi_thread")]
async fn fr_cls_006_fr_wi_020_024_frozen_reopen_and_delete() {
    let env = Env::start().await;
    let work_items = env.services().work_items();

    let active = sprint(&env, "S1", true).await;
    let in_sprint = env.wi("task", None).await;
    env.patch(in_sprint, &set_sprint(Some(active)))
        .await
        .expect("assign");
    env.close(in_sprint).await.expect("close");
    env.services()
        .sprints()
        .close_sprint(&env.member.caller, PROJECT, active)
        .await
        .expect("close the sprint");
    // FR-CLS-006: the closed Sprint named, no Release (`released_release` null).
    let error = assert_code(env.reopen(in_sprint).await, Code::ClsReopenFrozen);
    assert_eq!(error.requirement(), Some("FR-CLS-006"));
    assert_eq!(
        error.extension(),
        Some(&ErrorExtension::Frozen {
            closed_sprint: Some(u32::from(active)),
            released_release: None,
        })
    );
    // FR-WI-024: the deletion names the same, both members present.
    let error = assert_code(
        work_items
            .delete_work_item(&env.member.caller, PROJECT, in_sprint)
            .await,
        Code::WiDeleteFrozen,
    );
    assert_eq!(error.requirement(), Some("FR-WI-024"));
    assert_eq!(
        error.extension(),
        Some(&ErrorExtension::Frozen {
            closed_sprint: Some(u32::from(active)),
            released_release: None,
        })
    );

    let rel = release(&env, "1.0.0").await;
    let in_release = env.wi("task", None).await;
    env.patch(in_release, &set_release(Some(rel)))
        .await
        .expect("assign");
    env.close(in_release).await.expect("close");
    env.services()
        .releases()
        .release_release(
            &env.member.caller,
            PROJECT,
            rel,
            &ReleaseInput {
                releaseddt: Some(today()),
            },
        )
        .await
        .expect("release");
    // FR-CLS-006: the released Release named, no Sprint (`closed_sprint` null).
    let error = assert_code(env.reopen(in_release).await, Code::ClsReopenFrozen);
    assert_eq!(
        error.extension(),
        Some(&ErrorExtension::Frozen {
            closed_sprint: None,
            released_release: Some(u32::from(rel)),
        })
    );
    let error = assert_code(
        work_items
            .delete_work_item(&env.member.caller, PROJECT, in_release)
            .await,
        Code::WiDeleteFrozen,
    );
    assert_eq!(
        error.extension(),
        Some(&ErrorExtension::Frozen {
            closed_sprint: None,
            released_release: Some(u32::from(rel)),
        })
    );
    assert!(env.get(in_release).await.item.closeddt().is_some());

    let open_sprint = sprint(&env, "S2", false).await;
    let deletable = env.wi("task", None).await;
    env.patch(deletable, &set_sprint(Some(open_sprint)))
        .await
        .expect("assign");
    env.close(deletable).await.expect("close");
    work_items
        .delete_work_item(&env.member.caller, PROJECT, deletable)
        .await
        .expect("FR-WI-020");

    env.stop().await;
}

/// FR-WI-009 / `WI_BLOCKER_NOT_ISSUE`, `WI_SELF_BLOCK`: only an Issue blocks, every kind can be
/// blocked, an Issue cannot block itself. FR-WI-017: many-to-many, `WI_LINK_EXISTS` for a link
/// already present. FR-WI-023 / `WI_BLOCKING_CYCLE`: A→B then B→A, and A→B→C then C→A, are
/// refused. A link and its removal are audited as `modify` `workitem` of both ends.
#[tokio::test(flavor = "multi_thread")]
async fn fr_wi_009_017_023_blocking_links() {
    let env = Env::start().await;
    let task = env.wi("task", None).await;
    let other = env.wi("task", None).await;
    assert_code(env.block(task, other).await, Code::WiBlockerNotIssue);

    let issue_a = env.wi("issue", None).await;
    assert_code(env.block(issue_a, issue_a).await, Code::WiSelfBlock);
    for kind in KINDS {
        let blocked = env.wi(kind, None).await;
        env.block(issue_a, blocked)
            .await
            .unwrap_or_else(|error| panic!("{kind}: {error}"));
    }

    // Many-to-many.
    let issue_b = env.wi("issue", None).await;
    let issue_c = env.wi("issue", None).await;
    let since = env.audit().await.len();
    env.block(issue_b, task).await.expect("b blocks task");
    env.block(issue_c, task).await.expect("c blocks task");
    env.block(issue_b, other).await.expect("b blocks other");
    let detail = env.get(task).await;
    let mut blockers: Vec<u32> = detail.blocked_by.iter().map(|id| id.get()).collect();
    blockers.sort_unstable();
    assert_eq!(blockers, [issue_b, issue_c]);
    let mut blocked: Vec<u32> = env
        .get(issue_b)
        .await
        .blocks
        .iter()
        .map(|id| id.get())
        .collect();
    blocked.sort_unstable();
    assert_eq!(blocked, [task, other]);
    let entries = env.audit_after(since).await;
    for id in [issue_b, issue_c, task, other] {
        assert!(
            entries
                .iter()
                .any(|entry| entry.key() == ("modify", "workitem", id)),
            "modify of {id}: {entries:?}"
        );
    }
    assert_code(env.block(issue_b, task).await, Code::WiLinkExists);

    // Cycles.
    let issue_d = env.wi("issue", None).await;
    let issue_e = env.wi("issue", None).await;
    let issue_f = env.wi("issue", None).await;
    env.block(issue_d, issue_e).await.expect("d blocks e");
    assert_code(env.block(issue_e, issue_d).await, Code::WiBlockingCycle);
    env.block(issue_e, issue_f).await.expect("e blocks f");
    assert_code(env.block(issue_f, issue_d).await, Code::WiBlockingCycle);

    // Removal.
    env.services()
        .work_items()
        .remove_blocking(&env.member.caller, PROJECT, issue_b, task)
        .await
        .expect("remove link");
    let after: Vec<u32> = env
        .get(task)
        .await
        .blocked_by
        .iter()
        .map(|id| id.get())
        .collect();
    assert_eq!(after, [issue_c]);

    env.stop().await;
}

/// FR-WI-021, FR-CMT-009, BR-WI-017, FR-AUD-014: deleting a User Story with two Tasks, three
/// comments, one tag and one blocking Issue makes the Tasks parentless (and still valid), deletes
/// the comments, removes the tag assignment and the link, and writes `delete` for the Work Item
/// and each comment and `modify` for each child and the Issue. audit-log.md: a Work Item with two
/// comments deleted gives three `delete` entries.
#[tokio::test(flavor = "multi_thread")]
async fn fr_wi_021_br_wi_017_fr_aud_014_deletion_effects_and_audit() {
    let env = Env::start().await;
    let services = env.services();
    let caller = &env.member.caller;
    let story = env.wi("userstory", None).await;
    let first = env.wi("task", Some(story)).await;
    let second = env.wi("task", Some(story)).await;
    let mut comments = Vec::new();
    for text in ["one", "two", "three"] {
        let input = NewCommentInput {
            kind: Some("NOTE".to_owned()),
            text: Some(text.to_owned()),
        };
        let comment = services
            .comments()
            .create_comment(caller, PROJECT, story, &input)
            .await
            .expect("comment");
        comments.push(comment.comment.id.get());
    }
    let tag = services
        .tags()
        .create_tag(
            caller,
            PROJECT,
            &NewTagInput {
                name: Some("frontend".to_owned()),
                ..NewTagInput::default()
            },
        )
        .await
        .expect("tag")
        .id
        .get();
    services
        .work_items()
        .apply_tag(caller, PROJECT, story, &tag.to_string())
        .await
        .expect("apply tag");
    let issue = env.wi("issue", None).await;
    env.block(issue, story).await.expect("block");

    let since = env.audit().await.len();
    services
        .work_items()
        .delete_work_item(caller, PROJECT, story)
        .await
        .expect("delete");
    let entries = env.audit_after(since).await;
    let mut expected = vec![
        ("delete", "workitem", story),
        ("modify", "workitem", first),
        ("modify", "workitem", second),
        ("modify", "workitem", issue),
    ];
    expected.extend(comments.iter().map(|id| ("delete", "comment", *id)));
    expected.sort_unstable();
    assert_eq!(keys(&entries), expected);
    let deletes = entries.iter().filter(|e| e.action == "delete").count();
    assert_eq!(deletes, 4, "one for the Work Item and one per comment");

    assert_code(
        services
            .work_items()
            .get_work_item(caller, PROJECT, story)
            .await,
        Code::NotFound,
    );
    for comment in &comments {
        assert_code(
            services
                .comments()
                .get_comment(caller, PROJECT, *comment)
                .await,
            Code::NotFound,
        );
    }
    for task in [first, second] {
        let detail = env.get(task).await;
        assert!(detail.item.parent().is_none(), "FR-WI-021: parentless");
        // BR-WI-017: a parentless Task is valid: it can be edited and closed.
        let title = WorkItemPatch {
            title: Some(Some("still valid".to_owned())),
            ..WorkItemPatch::default()
        };
        env.patch(task, &title).await.expect("BR-WI-017");
        env.close(task).await.expect("BR-WI-017");
    }
    assert_eq!(env.get(issue).await.blocks.len(), 0, "link removed");
    // The tag survives; only its assignment went with the Work Item.
    services
        .tags()
        .get_tag(caller, PROJECT, &tag.to_string())
        .await
        .expect("the tag itself remains");

    // Two comments: three `delete` entries (audit-log.md acceptance criterion).
    let task = env.wi("task", None).await;
    for text in ["a", "b"] {
        services
            .comments()
            .create_comment(
                caller,
                PROJECT,
                task,
                &NewCommentInput {
                    kind: Some("TEST".to_owned()),
                    text: Some(text.to_owned()),
                },
            )
            .await
            .expect("comment");
    }
    let since = env.audit().await.len();
    services
        .work_items()
        .delete_work_item(caller, PROJECT, task)
        .await
        .expect("delete");
    let entries = env.audit_after(since).await;
    assert_eq!(entries.len(), 3, "{entries:?}");
    assert!(entries.iter().all(|e| e.action == "delete"));

    env.stop().await;
}

/// FR-TAG-005, FR-TAG-006 / `TAG_ALREADY_APPLIED`, BR-TAG-001: a tag is applied once, a second
/// application is refused; tags of different names stay together, and of two with one name the
/// last applied stays (the rest of that rule: `rules_tag_names.rs`); removal works; apply and
/// remove are audited as `modify` `workitem`.
#[tokio::test(flavor = "multi_thread")]
async fn fr_tag_005_006_apply_and_remove_tags() {
    let env = Env::start().await;
    let services = env.services();
    let caller = &env.member.caller;
    let task = env.wi("task", None).await;
    let mut tags = Vec::new();
    for (name, value) in [
        ("frontend", None),
        ("prioridade", Some("1-critica")),
        ("prioridade", Some("2-alta")),
    ] {
        let tag = services
            .tags()
            .create_tag(
                caller,
                PROJECT,
                &NewTagInput {
                    name: Some(name.to_owned()),
                    value: value.map(str::to_owned),
                    ..NewTagInput::default()
                },
            )
            .await
            .expect("tag");
        tags.push(tag.id.get());
    }
    let since = env.audit().await.len();
    for tag in &tags {
        services
            .work_items()
            .apply_tag(caller, PROJECT, task, &(*tag).to_string())
            .await
            .expect("apply");
    }
    let held: Vec<u16> = env
        .get(task)
        .await
        .tags
        .iter()
        .map(|t| t.id.get())
        .collect();
    assert_eq!(held, [tags[0], tags[2]], "FR-TAG-005, FR-TAG-016");
    assert_code(
        services
            .work_items()
            .apply_tag(caller, PROJECT, task, &tags[0].to_string())
            .await,
        Code::TagAlreadyApplied,
    );
    let detail = services
        .work_items()
        .remove_tag(caller, PROJECT, task, &tags[0].to_string())
        .await
        .expect("remove");
    assert_eq!(detail.tags.len(), 1);
    let entries = env.audit_after(since).await;
    assert_eq!(entries.len(), 4, "{entries:?}");
    assert!(
        entries
            .iter()
            .all(|e| e.key() == ("modify", "workitem", task))
    );

    env.stop().await;
}

/// FR-WI-011, FR-WI-012, FR-WI-014: dates are set, changed and cleared; `planstart` later than
/// `planend` is accepted, as `starteddt` later than `closeddt`. BR-WI-018: a Task sits in a
/// different Sprint and Release from its User Story.
#[tokio::test(flavor = "multi_thread")]
async fn fr_wi_011_012_014_br_wi_018_dates_and_independent_assignments() {
    let env = Env::start().await;
    let mut input = new_wi("task", None);
    input.planstart = Some("2026-03-10".to_owned());
    input.planend = Some("2026-03-01".to_owned());
    input.starteddt = Some("2026-03-05T10:20:30Z".to_owned());
    let task = env
        .create(&env.member.caller, &input)
        .await
        .expect("FR-WI-014");
    let detail = env.get(task).await;
    assert_eq!(
        detail
            .item
            .planstart
            .map(|d| d.get().to_string())
            .as_deref(),
        Some("2026-03-10")
    );
    assert_eq!(
        detail.item.planend.map(|d| d.get().to_string()).as_deref(),
        Some("2026-03-01")
    );

    // starteddt later than closeddt: set it into the future after the close.
    env.close(task).await.expect("close");
    let future = WorkItemPatch {
        starteddt: Some(Some("2099-01-01T00:00:00Z".to_owned())),
        ..WorkItemPatch::default()
    };
    env.patch(task, &future)
        .await
        .expect("FR-WI-014: starteddt after closeddt");
    let clear = WorkItemPatch {
        starteddt: Some(None),
        planstart: Some(None),
        ..WorkItemPatch::default()
    };
    let detail = env.patch(task, &clear).await.expect("FR-WI-012: clear");
    assert!(detail.item.starteddt.is_none() && detail.item.planstart.is_none());
    assert_eq!(
        detail.item.planend.map(|d| d.get().to_string()).as_deref(),
        Some("2026-03-01")
    );

    let s1 = sprint(&env, "S1", false).await;
    let s2 = sprint(&env, "S2", false).await;
    let r1 = release(&env, "1.0").await;
    let r2 = release(&env, "2.0").await;
    let story = env.wi("userstory", None).await;
    let child = env.wi("task", Some(story)).await;
    env.patch(
        story,
        &WorkItemPatch {
            sprint: Some(Some(s1.to_string())),
            release: Some(Some(r1.to_string())),
            ..WorkItemPatch::default()
        },
    )
    .await
    .expect("story assignments");
    let detail = env
        .patch(
            child,
            &WorkItemPatch {
                sprint: Some(Some(s2.to_string())),
                release: Some(Some(r2.to_string())),
                ..WorkItemPatch::default()
            },
        )
        .await
        .expect("BR-WI-018");
    assert_eq!(
        detail.item.sprint().map(planner_domain::ids::SprintId::get),
        Some(s2)
    );
    assert_eq!(
        detail
            .item
            .release()
            .map(planner_domain::ids::ReleaseId::get),
        Some(r2)
    );

    env.stop().await;
}

/// web-api.md › Representation (Update), FR-WI-022, FR-WI-012: over HTTP an omitted PATCH member
/// is unchanged and `null` clears it; FR-WI-013: `closeddt` (and `id`) are refused as input
/// with 400. W8: create answers 201 with `Location`. Problem details carry `code` and
/// `requirement` (W2, LA33) for a business-rule refusal (409).
#[tokio::test(flavor = "multi_thread")]
async fn fr_wi_013_patch_null_versus_omitted_over_http() {
    let env = Env::start().await;
    let token = env.token(env.member.id).await;
    let client = env.server.client();
    let base = format!("/api/v1/projects/{PROJECT}/workitems");

    let response = client
        .api(Method::POST, &base, &token)
        .json(&json!({
            "kind": "task", "title": "t", "desc": "d",
            "planstart": "2026-02-01", "planend": "2026-02-03",
            "starteddt": "2026-02-01T08:00:00Z"
        }))
        .send()
        .await
        .expect("POST");
    let location = response
        .headers()
        .get("location")
        .map(|v| v.to_str().expect("ascii").to_owned());
    let (status, body) = json(response).await;
    assert_eq!(status.as_u16(), 201, "{body}");
    let id = body["id"].as_u64().expect("id");
    assert_eq!(location.as_deref(), Some(format!("{base}/{id}").as_str()));
    let path = format!("{base}/{id}");

    // Omitted members are unchanged.
    let (status, body) = json(
        client
            .api(Method::PATCH, &path, &token)
            .json(&json!({"title": "renamed"}))
            .send()
            .await
            .expect("PATCH"),
    )
    .await;
    assert_eq!(status.as_u16(), 200, "{body}");
    assert_eq!(body["title"], "renamed");
    assert_eq!(body["planstart"], "2026-02-01");
    assert_eq!(body["planend"], "2026-02-03");
    // W15: the FR-PLT-009 date-times carry three fractional digits.
    assert_eq!(body["starteddt"], "2026-02-01T08:00:00.000Z");

    // `null` clears.
    let (status, body) = json(
        client
            .api(Method::PATCH, &path, &token)
            .json(&json!({"planstart": null, "starteddt": null}))
            .send()
            .await
            .expect("PATCH"),
    )
    .await;
    assert_eq!(status.as_u16(), 200, "{body}");
    assert!(
        body["planstart"].is_null() && body["starteddt"].is_null(),
        "{body}"
    );
    assert_eq!(body["planend"], "2026-02-03");
    assert_eq!(body["title"], "renamed");

    // FR-WI-013: system fields refused as input.
    for member in [
        json!({"closeddt": "2026-02-01T08:00:00Z"}),
        json!({"id": 7}),
    ] {
        let (status, body) = json(
            client
                .api(Method::PATCH, &path, &token)
                .json(&member)
                .send()
                .await
                .expect("PATCH"),
        )
        .await;
        assert_problem(status, &body, 400, "INVALID_REQUEST");
    }
    let (status, body) = json(
        client
            .api(Method::POST, &base, &token)
            .json(&json!({"kind": "task", "title": "t", "desc": "d", "closeddt": "2026-02-01T08:00:00Z"}))
            .send()
            .await
            .expect("POST"),
    )
    .await;
    assert_problem(status, &body, 400, "INVALID_REQUEST");

    // A business-rule refusal: 409 with code and requirement.
    let (status, body) = json(
        client
            .api(Method::PATCH, &path, &token)
            .json(&json!({"kind": "defect"}))
            .send()
            .await
            .expect("PATCH"),
    )
    .await;
    assert_problem(status, &body, 409, "WI_KIND_IMMUTABLE");
    assert_eq!(body["requirement"], "FR-WI-010");
    // Reopening an open Work Item: 409 CLS_NOT_CLOSED.
    let (status, body) = json(
        client
            .api(Method::POST, &format!("{path}/reopen"), &token)
            .send()
            .await
            .expect("POST reopen"),
    )
    .await;
    assert_problem(status, &body, 409, "CLS_NOT_CLOSED");
    assert_eq!(body["requirement"], "FR-CLS-008");

    env.stop().await;
}

/// FR-ACC-004, FR-ACC-005 (permission summary): a `viewer` cannot create, modify, close or
/// delete a Work Item (403 `FORBIDDEN`) but reads it; FR-AUD-003: reads write no audit entry.
#[tokio::test(flavor = "multi_thread")]
async fn fr_acc_005_fr_aud_003_viewer_reads_but_does_not_write() {
    let env = Env::start().await;
    let task = env.wi("task", None).await;
    let viewer = &env.viewer.caller;
    let work_items = env.services().work_items();
    let since = env.audit().await.len();
    work_items
        .get_work_item(viewer, PROJECT, task)
        .await
        .expect("viewer reads");
    assert_eq!(env.audit_after(since).await.len(), 0, "FR-AUD-003");
    assert_code(
        env.create(viewer, &new_wi("task", None)).await,
        Code::Forbidden,
    );
    assert_code(
        work_items
            .update_work_item(viewer, PROJECT, task, &set_parent(None))
            .await,
        Code::Forbidden,
    );
    assert_code(
        work_items.close_work_item(viewer, PROJECT, task).await,
        Code::Forbidden,
    );
    assert_code(
        work_items.delete_work_item(viewer, PROJECT, task).await,
        Code::Forbidden,
    );
    env.stop().await;
}
