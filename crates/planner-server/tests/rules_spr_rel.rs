//! Rule tests of Sprints, Releases and their assignments through the real server (testing.md ›
//! Integration tests, Rules; sprints.md, releases.md; web-api.md › Business-rule codes,
//! Resource map › Releases; data-integrity-and-concurrency.md › Rule enforcement).
//!
//! The tests call the `IServices` the production container builds, against MariaDB; the
//! interface cases (status, problem `code`, field errors) go over HTTP with a token. The
//! future-date case uses the real UTC date plus one day (T10). Every test name cites the
//! requirements it proves.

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
    BulkAssignmentInput, BulkEditInput, NewReleaseInput, NewSprintInput, NewWorkItemInput,
    ReleaseInput, ReleasePatch, ReleaseView, SprintPatch, SprintView, UserInput, WorkItemPatch,
};
use planner_business_contracts::error::{BusinessError, Code, ErrorExtension, FieldCode};
use planner_business_contracts::services::identity::IIdentityService;
use planner_business_contracts::services::registry::IServices;
use planner_business_contracts::services::releases::IReleaseService;
use planner_business_contracts::services::sprints::ISprintService;
use planner_business_contracts::services::work_items::IWorkItemService;
use planner_domain::enums::SprintState;
use rules_support::{
    Env, PROJECT, assert_code, assert_field, assert_problem, days_from_today, json, keys, named,
    new_wi, today,
};
use serde_json::json;
use support::{Method, SessionFixture};

fn sprint_input(name: &str, startdt: &str, enddt: &str) -> NewSprintInput {
    NewSprintInput {
        name: Some(name.to_owned()),
        goal: Some("a goal".to_owned()),
        startdt: Some(startdt.to_owned()),
        enddt: Some(enddt.to_owned()),
    }
}

async fn create_sprint(env: &Env, input: &NewSprintInput) -> Result<SprintView, BusinessError> {
    env.services()
        .sprints()
        .create_sprint(&env.member.caller, PROJECT, input)
        .await
}

async fn sprint(env: &Env, name: &str) -> u16 {
    create_sprint(env, &sprint_input(name, "2026-01-01", "2026-01-14"))
        .await
        .unwrap_or_else(|e| panic!("create sprint {name}: {e}"))
        .sprint
        .id
        .get()
}

async fn update_sprint(
    env: &Env,
    id: u16,
    patch: &SprintPatch,
) -> Result<SprintView, BusinessError> {
    env.services()
        .sprints()
        .update_sprint(&env.member.caller, PROJECT, id, patch)
        .await
}

async fn activate(env: &Env, id: u16) -> Result<SprintView, BusinessError> {
    env.services()
        .sprints()
        .activate_sprint(&env.member.caller, PROJECT, id)
        .await
}

async fn close_sprint(env: &Env, id: u16) -> Result<SprintView, BusinessError> {
    env.services()
        .sprints()
        .close_sprint(&env.member.caller, PROJECT, id)
        .await
}

async fn state(env: &Env, id: u16) -> SprintState {
    env.services()
        .sprints()
        .get_sprint(&env.member.caller, PROJECT, id)
        .await
        .expect("get sprint")
        .sprint
        .state()
}

async fn create_release(env: &Env, input: &NewReleaseInput) -> Result<ReleaseView, BusinessError> {
    env.services()
        .releases()
        .create_release(&env.member.caller, PROJECT, input)
        .await
}

fn release_input(name: &str) -> NewReleaseInput {
    NewReleaseInput {
        name: Some(name.to_owned()),
        desc: Some("a release".to_owned()),
        plandt: Some("2026-06-30".to_owned()),
        releaseddt: None,
    }
}

async fn release(env: &Env, name: &str) -> u16 {
    create_release(env, &release_input(name))
        .await
        .unwrap_or_else(|e| panic!("create release {name}: {e}"))
        .release
        .id
        .get()
}

async fn update_release(
    env: &Env,
    id: u16,
    patch: &ReleasePatch,
) -> Result<ReleaseView, BusinessError> {
    env.services()
        .releases()
        .update_release(&env.member.caller, PROJECT, id, patch)
        .await
}

async fn release_on(env: &Env, id: u16, date: &str) -> Result<ReleaseView, BusinessError> {
    env.services()
        .releases()
        .release_release(
            &env.member.caller,
            PROJECT,
            id,
            &ReleaseInput {
                releaseddt: Some(date.to_owned()),
            },
        )
        .await
}

async fn releaseddt(env: &Env, id: u16) -> Option<String> {
    env.services()
        .releases()
        .get_release(&env.member.caller, PROJECT, id)
        .await
        .expect("get release")
        .release
        .releaseddt()
        .map(|d| d.get().to_string())
}

fn sprint_of(sprint: Option<u16>) -> WorkItemPatch {
    WorkItemPatch {
        sprint: Some(sprint.map(|id| id.to_string())),
        ..WorkItemPatch::default()
    }
}

fn release_of(release: Option<u16>) -> WorkItemPatch {
    WorkItemPatch {
        release: Some(release.map(|id| id.to_string())),
        ..WorkItemPatch::default()
    }
}

/// FR-SPR-002, FR-SPR-006, FR-SPR-015: a Sprint is created `planned` with increasing ids.
/// FR-SPR-003, FR-SPR-024: `name`, `startdt` and `enddt` are required; a 201-character name is
/// refused. FR-SPR-017 / `END_BEFORE_START`: on creation and on edit. FR-SPR-018: overlapping
/// Sprints are accepted. FR-SPR-016 / `SPR_NAME_TAKEN`: `S1`, `s1` and `Versao` against `S1` and
/// `Versão`, on creation and on rename. FR-SPR-014, FR-AUD-009: create, modify and delete are
/// audited with `entity` `sprint`.
#[tokio::test(flavor = "multi_thread")]
async fn fr_spr_002_003_014_to_018_024_sprint_fields_names_and_audit() {
    let env = Env::start().await;
    let since = env.audit().await.len();
    let first = create_sprint(&env, &sprint_input("S1", "2026-01-01", "2026-01-14"))
        .await
        .expect("create");
    assert_eq!(first.sprint.state(), SprintState::Planned, "FR-SPR-006");
    let overlapping = create_sprint(&env, &sprint_input("S2", "2026-01-10", "2026-01-24"))
        .await
        .expect("FR-SPR-018: overlapping dates");
    assert!(
        overlapping.sprint.id.get() > first.sprint.id.get(),
        "FR-SPR-015"
    );

    for field in ["name", "startdt", "enddt"] {
        let mut input = sprint_input("S9", "2026-01-01", "2026-01-14");
        match field {
            "name" => input.name = None,
            "startdt" => input.startdt = None,
            _ => input.enddt = None,
        }
        assert_field(
            create_sprint(&env, &input).await,
            field,
            FieldCode::Required,
        );
    }
    let long = sprint_input(&"x".repeat(201), "2026-01-01", "2026-01-14");
    assert_field(create_sprint(&env, &long).await, "name", FieldCode::TooLong);

    let error = assert_field(
        create_sprint(&env, &sprint_input("S3", "2026-01-14", "2026-01-13")).await,
        "enddt",
        FieldCode::EndBeforeStart,
    );
    assert_eq!(error.errors()[0].requirement, "FR-SPR-017");
    let s2 = overlapping.sprint.id.get();
    let backwards = SprintPatch {
        enddt: Some(Some("2026-01-09".to_owned())),
        ..SprintPatch::default()
    };
    assert_field(
        update_sprint(&env, s2, &backwards).await,
        "enddt",
        FieldCode::EndBeforeStart,
    );

    for name in ["S1", "s1"] {
        assert_code(
            create_sprint(&env, &sprint_input(name, "2026-02-01", "2026-02-14")).await,
            Code::SprNameTaken,
        );
        let rename = SprintPatch {
            name: Some(Some(name.to_owned())),
            ..SprintPatch::default()
        };
        assert_code(update_sprint(&env, s2, &rename).await, Code::SprNameTaken);
    }
    sprint(&env, "Versão").await;
    assert_code(
        create_sprint(&env, &sprint_input("Versao", "2026-02-01", "2026-02-14")).await,
        Code::SprNameTaken,
    );
    let rename = SprintPatch {
        name: Some(Some("Versao".to_owned())),
        ..SprintPatch::default()
    };
    assert_code(update_sprint(&env, s2, &rename).await, Code::SprNameTaken);

    // Audit: create, modify, delete with entity `sprint`.
    let goal = SprintPatch {
        goal: Some(None),
        ..SprintPatch::default()
    };
    update_sprint(&env, s2, &goal).await.expect("clear goal");
    env.services()
        .sprints()
        .delete_sprint(&env.member.caller, PROJECT, s2)
        .await
        .expect("delete");
    let entries = env.audit_after(since).await;
    let sprint_entries: Vec<_> = entries.iter().filter(|e| e.entity == "sprint").collect();
    let first_id = u32::from(first.sprint.id.get());
    let s2_id = u32::from(s2);
    assert!(
        sprint_entries
            .iter()
            .any(|e| e.key() == ("create", "sprint", first_id))
    );
    assert!(
        sprint_entries
            .iter()
            .any(|e| e.key() == ("create", "sprint", s2_id))
    );
    assert!(
        sprint_entries
            .iter()
            .any(|e| e.key() == ("modify", "sprint", s2_id))
    );
    assert!(
        sprint_entries
            .iter()
            .any(|e| e.key() == ("delete", "sprint", s2_id))
    );
    // S1, S2 and Versão created, S2 modified and deleted: refused requests write nothing.
    assert_eq!(
        entries.len(),
        5,
        "only the successful writes are audited: {entries:?}"
    );

    env.stop().await;
}

/// FR-SPR-024, FR-REL-021, web-api.md › Field-error codes ("the requirement of the field's
/// rule"): a 201-character name at creation is `TOO_LONG` citing the length rule.
/// Regression for the FINDING on #118 (fixed by #187).
#[tokio::test(flavor = "multi_thread")]
async fn fr_spr_024_fr_rel_021_too_long_name_at_creation_cites_the_length_rule() {
    let env = Env::start().await;
    let long = "x".repeat(201);
    let error = assert_field(
        create_sprint(&env, &sprint_input(&long, "2026-01-01", "2026-01-14")).await,
        "name",
        FieldCode::TooLong,
    );
    assert_eq!(error.errors()[0].requirement, "FR-SPR-024");
    let error = assert_field(
        create_release(&env, &release_input(&long)).await,
        "name",
        FieldCode::TooLong,
    );
    assert_eq!(error.errors()[0].requirement, "FR-REL-021");
    env.stop().await;
}

/// FR-SPR-005, FR-SPR-007 / `SPR_INVALID_TRANSITION`: `planned` → `closed` and `closed` →
/// `active` are refused, as is activating an active Sprint. FR-SPR-008, BR-SPR-001 /
/// `SPR_ALREADY_ACTIVE`: a second active Sprint is refused. UC-SPR-001 main flow, FR-SPR-009,
/// BR-SPR-002 / `SPR_OPEN_ITEMS`: an active Sprint with an open Task stays active (1a); once its
/// Work Items are closed it closes.
#[tokio::test(flavor = "multi_thread")]
async fn fr_spr_007_008_009_uc_spr_001_state_transitions() {
    let env = Env::start().await;
    let s1 = sprint(&env, "S1").await;
    let s2 = sprint(&env, "S2").await;
    assert_code(close_sprint(&env, s1).await, Code::SprInvalidTransition);
    assert_eq!(state(&env, s1).await, SprintState::Planned);

    let active = activate(&env, s1).await.expect("activate");
    assert_eq!(active.sprint.state(), SprintState::Active);
    assert_code(activate(&env, s1).await, Code::SprInvalidTransition);
    // FR-SPR-008: the refusal names the active Sprint (the service's locking read).
    let error = assert_code(activate(&env, s2).await, Code::SprAlreadyActive);
    assert_eq!(error.requirement(), Some("FR-SPR-008"));
    assert_eq!(
        error.extension(),
        Some(&ErrorExtension::ActiveSprint(u32::from(s1)))
    );
    assert_eq!(state(&env, s2).await, SprintState::Planned);

    let task = env.wi("task", None).await;
    let done = env.wi("task", None).await;
    env.patch(task, &sprint_of(Some(s1))).await.expect("assign");
    env.patch(done, &sprint_of(Some(s1))).await.expect("assign");
    env.close(done).await.expect("close one");
    let error = assert_code(close_sprint(&env, s1).await, Code::SprOpenItems);
    assert_eq!(error.requirement(), Some("FR-SPR-009"));
    // The open Work Item named, the closed one not.
    assert_eq!(
        error.extension(),
        Some(&ErrorExtension::OpenItems(vec![task]))
    );
    assert_eq!(state(&env, s1).await, SprintState::Active, "UC-SPR-001 1a");

    env.close(task).await.expect("close the other");
    let closed = close_sprint(&env, s1).await.expect("UC-SPR-001 main flow");
    assert_eq!(closed.sprint.state(), SprintState::Closed);
    assert_code(activate(&env, s1).await, Code::SprInvalidTransition);
    assert_code(close_sprint(&env, s1).await, Code::SprInvalidTransition);
    activate(&env, s2)
        .await
        .expect("no other active Sprint now");

    env.stop().await;
}

/// FR-SPR-011 before FR-SPR-020, FR-REL-007 before FR-REL-015: a kind that never joins, sent to a
/// closed Sprint or a released Release, is refused for its kind by every operation: the creation,
/// the edit, the bulk edit and the bulk assignment.
#[tokio::test(flavor = "multi_thread")]
async fn fr_spr_011_fr_rel_007_the_kind_is_refused_before_the_freeze_in_every_operation() {
    let env = Env::start().await;
    let caller = &env.member.caller;
    let (s1, open_sprint) = (sprint(&env, "S1").await, sprint(&env, "S2").await);
    let r1 = release(&env, "R1").await;
    activate(&env, s1).await.expect("activate");
    close_sprint(&env, s1).await.expect("close the sprint");
    release_on(&env, r1, &rules_support::today())
        .await
        .expect("release");

    for (kind, to_sprint, code) in [
        ("epic", true, Code::SprKindNotAllowed),
        ("issue", false, Code::RelKindNotAllowed),
    ] {
        let id = env.wi(kind, None).await;
        let (sprint, release) = if to_sprint {
            (Some(s1), None)
        } else {
            (None, Some(r1))
        };
        let created = NewWorkItemInput {
            sprint: sprint.map(|id| id.to_string()),
            release: release.map(|id| id.to_string()),
            ..rules_support::new_wi(kind, None)
        };
        assert_code(env.create(caller, &created).await, code);
        let patch = WorkItemPatch {
            sprint: sprint.map(Some).map(|id| id.map(|id| id.to_string())),
            release: release.map(Some).map(|id| id.map(|id| id.to_string())),
            ..WorkItemPatch::default()
        };
        assert_code(env.patch(id, &patch).await, code);
        let bulk = BulkEditInput {
            wiids: vec![id.to_string()],
            sprint: sprint.map(Some).map(|id| id.map(|id| id.to_string())),
            release: release.map(Some).map(|id| id.map(|id| id.to_string())),
            ..BulkEditInput::default()
        };
        let edited = env
            .services()
            .work_items()
            .bulk_update_work_items(caller, PROJECT, &bulk)
            .await
            .expect("bulk edit");
        assert_eq!(edited.refused.len(), 1, "{kind}");
        assert_eq!(edited.refused[0].error.code(), code);
        let wiids = BulkAssignmentInput {
            wiids: Some(vec![id.to_string()]),
        };
        let assigned = if to_sprint {
            let sprints = env.services().sprints();
            sprints.assign(caller, PROJECT, s1, &wiids).await
        } else {
            let releases = env.services().releases();
            releases.assign(caller, PROJECT, r1, &wiids).await
        };
        let assigned = assigned.expect("bulk assignment");
        assert_eq!(assigned.refused.len(), 1, "{kind}");
        assert_eq!(assigned.refused[0].error.code(), code);
    }

    // The place of the kind among the other refusals of a creation does not change: after the
    // parent, unless the Sprint is frozen.
    let parent = env.wi("epic", None).await;
    env.close(parent).await.expect("close the parent");
    for (sprint, code) in [
        (open_sprint, Code::ClsParentClosed),
        (s1, Code::SprKindNotAllowed),
    ] {
        let input = NewWorkItemInput {
            sprint: Some(sprint.to_string()),
            ..rules_support::new_wi("feature", Some(parent))
        };
        assert_code(env.create(caller, &input).await, code);
    }
    env.stop().await;
}

/// FR-SPR-011 / `SPR_KIND_NOT_ALLOWED`: an Epic or a Feature cannot join a Sprint; the other
/// kinds can. FR-SPR-019: a closed Task joins an active Sprint. FR-SPR-012: moving between
/// Sprints writes one `modify` `workitem` entry. FR-SPR-020 / `SPR_ASSIGNMENT_FROZEN`: no Work
/// Item joins, leaves or moves out of a closed Sprint. FR-SPR-022, BR-SPR-003 / `SPR_FROZEN`: no
/// field of a closed Sprint is edited.
#[tokio::test(flavor = "multi_thread")]
async fn fr_spr_011_012_019_020_022_assignments_and_frozen_sprints() {
    let env = Env::start().await;
    let s1 = sprint(&env, "S1").await;
    let s2 = sprint(&env, "S2").await;
    for kind in ["epic", "feature"] {
        let id = env.wi(kind, None).await;
        let error = assert_code(
            env.patch(id, &sprint_of(Some(s1))).await,
            Code::SprKindNotAllowed,
        );
        assert_eq!(error.requirement(), Some("FR-SPR-011"));
        let mut input = rules_support::new_wi(kind, None);
        input.sprint = Some(s1.to_string());
        assert_code(
            env.create(&env.member.caller, &input).await,
            Code::SprKindNotAllowed,
        );
    }
    for kind in [
        "userstory",
        "defect",
        "refactoring",
        "spike",
        "task",
        "issue",
    ] {
        let id = env.wi(kind, None).await;
        env.patch(id, &sprint_of(Some(s1)))
            .await
            .unwrap_or_else(|e| panic!("{kind}: {e}"));
        env.patch(id, &sprint_of(None)).await.expect("unassign");
    }

    activate(&env, s1).await.expect("activate");
    let closed_task = env.wi("task", None).await;
    env.close(closed_task).await.expect("close");
    env.patch(closed_task, &sprint_of(Some(s1)))
        .await
        .expect("FR-SPR-019");

    // FR-SPR-012: a move is one `modify` `workitem` entry.
    let mover = env.wi("task", None).await;
    env.patch(mover, &sprint_of(Some(s1)))
        .await
        .expect("assign");
    let since = env.audit().await.len();
    env.patch(mover, &sprint_of(Some(s2))).await.expect("move");
    assert_eq!(
        keys(&env.audit_after(since).await),
        [("modify", "workitem", mover)]
    );
    env.patch(mover, &sprint_of(None)).await.expect("unassign");

    close_sprint(&env, s1).await.expect("close the sprint");
    let outsider = env.wi("task", None).await;
    let error = assert_code(
        env.patch(outsider, &sprint_of(Some(s1))).await,
        Code::SprAssignmentFrozen,
    );
    assert_eq!(error.requirement(), Some("FR-SPR-020"));
    // An assignment to the closed Sprint leaves none: `closed_sprint` null.
    assert_eq!(error.extension(), Some(&ErrorExtension::ClosedSprint(None)));
    let mut input = rules_support::new_wi("task", None);
    input.sprint = Some(s1.to_string());
    assert_code(
        env.create(&env.member.caller, &input).await,
        Code::SprAssignmentFrozen,
    );
    // A removal and a move out of the closed Sprint name it.
    for target in [None, Some(s2)] {
        let error = assert_code(
            env.patch(closed_task, &sprint_of(target)).await,
            Code::SprAssignmentFrozen,
        );
        assert_eq!(
            error.extension(),
            Some(&ErrorExtension::ClosedSprint(Some(u32::from(s1))))
        );
    }

    let goal = SprintPatch {
        goal: Some(Some("new goal".to_owned())),
        ..SprintPatch::default()
    };
    let error = assert_code(update_sprint(&env, s1, &goal).await, Code::SprFrozen);
    assert_eq!(error.requirement(), Some("FR-SPR-022"));
    let rename = SprintPatch {
        name: Some(Some("S1 renamed".to_owned())),
        ..SprintPatch::default()
    };
    assert_code(update_sprint(&env, s1, &rename).await, Code::SprFrozen);

    env.stop().await;
}

/// FR-SPR-021 / `SPR_HAS_ITEMS`: a Sprint with an assigned Work Item is not deleted.
/// FR-SPR-023, BR-SPR-003 / `SPR_DELETE_CLOSED`: a closed Sprint without Work Items is not
/// deleted. A planned Sprint without Work Items is deleted.
#[tokio::test(flavor = "multi_thread")]
async fn fr_spr_021_023_sprint_deletion() {
    let env = Env::start().await;
    let sprints = env.services().sprints();
    let caller = &env.member.caller;
    let busy = sprint(&env, "S1").await;
    let task = env.wi("task", None).await;
    env.patch(task, &sprint_of(Some(busy)))
        .await
        .expect("assign");
    let done = env.wi("task", None).await;
    env.patch(done, &sprint_of(Some(busy)))
        .await
        .expect("assign");
    env.close(done).await.expect("close");
    // FR-SPR-021: every assigned Work Item named, open and closed, ascending (the service's
    // locking read, not the foreign key).
    let error = assert_code(
        sprints.delete_sprint(caller, PROJECT, busy).await,
        Code::SprHasItems,
    );
    assert_eq!(error.requirement(), Some("FR-SPR-021"));
    assert_eq!(
        error.extension(),
        Some(&ErrorExtension::AssignedItems(vec![task, done]))
    );

    let empty = sprint(&env, "S2").await;
    activate(&env, empty).await.expect("activate");
    close_sprint(&env, empty)
        .await
        .expect("close an empty sprint");
    assert_code(
        sprints.delete_sprint(caller, PROJECT, empty).await,
        Code::SprDeleteClosed,
    );

    let planned = sprint(&env, "S3").await;
    sprints
        .delete_sprint(caller, PROJECT, planned)
        .await
        .expect("delete");
    assert_code(
        sprints.get_sprint(caller, PROJECT, planned).await,
        Code::NotFound,
    );
    env.stop().await;
}

/// FR-SPR-013, FR-REL-008: a `viewer` cannot create, edit, activate or delete a Sprint, create
/// or release a Release, or assign a Work Item (403 `FORBIDDEN`); an `owner` can.
#[tokio::test(flavor = "multi_thread")]
async fn fr_spr_013_fr_rel_008_viewer_cannot_manage_sprints_or_releases() {
    let env = Env::start().await;
    let viewer: &Caller = &env.viewer.caller;
    let sprints = env.services().sprints();
    let releases = env.services().releases();
    let s1 = sprint(&env, "S1").await;
    let r1 = release(&env, "1.0").await;
    assert_code(
        sprints
            .create_sprint(
                viewer,
                PROJECT,
                &sprint_input("S2", "2026-01-01", "2026-01-02"),
            )
            .await,
        Code::Forbidden,
    );
    assert_code(
        sprints
            .update_sprint(viewer, PROJECT, s1, &SprintPatch::default())
            .await,
        Code::Forbidden,
    );
    assert_code(
        sprints.activate_sprint(viewer, PROJECT, s1).await,
        Code::Forbidden,
    );
    assert_code(
        sprints.delete_sprint(viewer, PROJECT, s1).await,
        Code::Forbidden,
    );
    assert_code(
        releases
            .create_release(viewer, PROJECT, &release_input("2.0"))
            .await,
        Code::Forbidden,
    );
    assert_code(
        releases
            .release_release(
                viewer,
                PROJECT,
                r1,
                &ReleaseInput {
                    releaseddt: Some(today()),
                },
            )
            .await,
        Code::Forbidden,
    );
    assert_code(
        releases.delete_release(viewer, PROJECT, r1).await,
        Code::Forbidden,
    );
    let task = env.wi("task", None).await;
    assert_code(
        env.services()
            .work_items()
            .update_work_item(viewer, PROJECT, task, &sprint_of(Some(s1)))
            .await,
        Code::Forbidden,
    );
    // The owner holds the member's rights (FR-ACC-003).
    sprints
        .activate_sprint(&env.owner.caller, PROJECT, s1)
        .await
        .expect("owner activates");
    env.stop().await;
}

/// FR-REL-002, FR-REL-010, FR-REL-011, FR-REL-021: a Release is created unreleased with an
/// increasing id; `name` is required and at most 200 characters. DM6 / `NOT_SETTABLE`: a
/// creation carrying `releaseddt` is refused; FR-REL-013: a PATCH cannot set `releaseddt`. A
/// PATCH clearing `releaseddt` of an unreleased Release is a no-op with no audit entry.
/// FR-REL-012 / `REL_NAME_TAKEN`: `1.0.0`, `V1.0` against `v1.0`, `Versao 1` against `Versão 1`,
/// on creation and on rename. FR-REL-009, FR-AUD-009: audit `entity` `release`.
#[tokio::test(flavor = "multi_thread")]
async fn fr_rel_002_009_to_013_021_release_fields_names_and_audit() {
    let env = Env::start().await;
    let since = env.audit().await.len();
    let first = create_release(&env, &release_input("1.0.0"))
        .await
        .expect("create");
    assert!(
        first.release.releaseddt().is_none(),
        "unreleased (FR-REL-004)"
    );
    let second = release(&env, "v1.0").await;
    assert!(second > first.release.id.get(), "FR-REL-010");
    let third = release(&env, "Versão 1").await;
    let spare = release(&env, "spare").await;

    let mut nameless = release_input("x");
    nameless.name = None;
    assert_field(
        create_release(&env, &nameless).await,
        "name",
        FieldCode::Required,
    );
    assert_field(
        create_release(&env, &release_input(&"x".repeat(201))).await,
        "name",
        FieldCode::TooLong,
    );

    let mut released = release_input("2.0");
    released.releaseddt = Some(today());
    let error = assert_field(
        create_release(&env, &released).await,
        "releaseddt",
        FieldCode::NotSettable,
    );
    assert_eq!(error.errors()[0].requirement, "DM6");
    let set = ReleasePatch {
        releaseddt: Some(Some(today())),
        ..ReleasePatch::default()
    };
    let error = assert_field(
        update_release(&env, spare, &set).await,
        "releaseddt",
        FieldCode::NotSettable,
    );
    assert_eq!(error.errors()[0].requirement, "FR-REL-013");

    for name in ["1.0.0", "V1.0", "Versao 1"] {
        assert_code(
            create_release(&env, &release_input(name)).await,
            Code::RelNameTaken,
        );
        let rename = ReleasePatch {
            name: Some(Some(name.to_owned())),
            ..ReleasePatch::default()
        };
        assert_code(
            update_release(&env, spare, &rename).await,
            Code::RelNameTaken,
        );
    }
    let _ = third;

    let before_noop = env.audit().await.len();
    let clear = ReleasePatch {
        releaseddt: Some(None),
        ..ReleasePatch::default()
    };
    update_release(&env, spare, &clear)
        .await
        .expect("no-op clear");
    assert_eq!(
        env.audit_after(before_noop).await.len(),
        0,
        "no-op: no audit entry"
    );

    let desc = ReleasePatch {
        desc: Some(None),
        ..ReleasePatch::default()
    };
    update_release(&env, spare, &desc)
        .await
        .expect("clear desc");
    env.services()
        .releases()
        .delete_release(&env.member.caller, PROJECT, spare)
        .await
        .expect("delete");
    let entries = env.audit_after(since).await;
    let spare_id = u32::from(spare);
    let mut expected = vec![
        ("create", "release", u32::from(first.release.id.get())),
        ("create", "release", u32::from(second)),
        ("create", "release", u32::from(third)),
        ("create", "release", spare_id),
        ("modify", "release", spare_id),
        ("delete", "release", spare_id),
    ];
    expected.sort_unstable();
    assert_eq!(keys(&entries), expected);

    env.stop().await;
}

/// UC-REL-001 main and alternate flows. FR-REL-005, BR-REL-001 / `REL_OPEN_ITEMS`: a Release with
/// an open User Story stays unreleased (1a). FR-REL-018 / `REL_DATE_IN_FUTURE`: tomorrow (real
/// UTC date + 1) is refused. FR-REL-004, FR-REL-013, FR-REL-017: with its Work Items closed, the
/// entered date (today, or a past date) releases it. FR-REL-014 / `REL_UNRELEASE`: clearing
/// `releaseddt` is refused. FR-REL-019, BR-REL-002 / `REL_FROZEN`: editing `desc`, changing
/// `releaseddt` or releasing again is refused.
#[tokio::test(flavor = "multi_thread")]
async fn uc_rel_001_fr_rel_004_005_013_014_017_018_019_release_flow() {
    let env = Env::start().await;
    let rel = release(&env, "1.0").await;
    let story = env.wi("userstory", None).await;
    env.patch(story, &release_of(Some(rel)))
        .await
        .expect("assign");
    let error = assert_code(release_on(&env, rel, &today()).await, Code::RelOpenItems);
    assert_eq!(error.requirement(), Some("FR-REL-005"));
    assert_eq!(
        error.extension(),
        Some(&ErrorExtension::OpenItems(vec![story]))
    );
    assert_eq!(releaseddt(&env, rel).await, None, "UC-REL-001 1a");

    env.close(story).await.expect("close");
    let error = assert_code(
        release_on(&env, rel, &days_from_today(1)).await,
        Code::RelDateInFuture,
    );
    assert_eq!(error.requirement(), Some("FR-REL-018"));
    assert_eq!(releaseddt(&env, rel).await, None);

    let since = env.audit().await.len();
    let view = release_on(&env, rel, &today())
        .await
        .expect("UC-REL-001 main flow");
    assert_eq!(
        view.release.releaseddt().map(|d| d.get().to_string()),
        Some(today())
    );
    assert_eq!(
        keys(&env.audit_after(since).await),
        [("modify", "release", u32::from(rel))]
    );

    let past = release(&env, "0.9").await;
    release_on(&env, past, &days_from_today(-30))
        .await
        .expect("a past date");

    let clear = ReleasePatch {
        releaseddt: Some(None),
        ..ReleasePatch::default()
    };
    let error = assert_code(update_release(&env, rel, &clear).await, Code::RelUnrelease);
    assert_eq!(error.requirement(), Some("FR-REL-014"));
    let desc = ReleasePatch {
        desc: Some(Some("changed".to_owned())),
        ..ReleasePatch::default()
    };
    let error = assert_code(update_release(&env, rel, &desc).await, Code::RelFrozen);
    assert_eq!(error.requirement(), Some("FR-REL-019"));
    let other_date = ReleasePatch {
        releaseddt: Some(Some(days_from_today(-1))),
        ..ReleasePatch::default()
    };
    assert_code(
        update_release(&env, rel, &other_date).await,
        Code::RelFrozen,
    );
    assert_code(
        release_on(&env, rel, &days_from_today(-1)).await,
        Code::RelFrozen,
    );
    assert_eq!(releaseddt(&env, rel).await, Some(today()));

    env.stop().await;
}

/// FR-REL-006, FR-REL-007 / `REL_KIND_NOT_ALLOWED`: an Issue cannot join a Release; every other
/// kind can. FR-REL-015, BR-REL-002 / `REL_ASSIGNMENT_FROZEN`: no Work Item joins, leaves or
/// moves out of a released Release. FR-REL-016 / `REL_HAS_ITEMS`: a Release with an assigned
/// Work Item is not deleted. FR-REL-020 / `REL_DELETE_RELEASED`: a released Release without Work
/// Items is not deleted.
#[tokio::test(flavor = "multi_thread")]
async fn fr_rel_007_015_016_020_assignments_frozen_and_deletion() {
    let env = Env::start().await;
    let releases = env.services().releases();
    let caller = &env.member.caller;
    let r1 = release(&env, "1.0").await;
    let r2 = release(&env, "2.0").await;
    let issue = env.wi("issue", None).await;
    let error = assert_code(
        env.patch(issue, &release_of(Some(r1))).await,
        Code::RelKindNotAllowed,
    );
    assert_eq!(error.requirement(), Some("FR-REL-007"));
    let mut input = rules_support::new_wi("issue", None);
    input.release = Some(r1.to_string());
    assert_code(env.create(caller, &input).await, Code::RelKindNotAllowed);
    for kind in [
        "epic",
        "feature",
        "userstory",
        "task",
        "defect",
        "refactoring",
        "spike",
    ] {
        let id = env.wi(kind, None).await;
        env.patch(id, &release_of(Some(r2)))
            .await
            .unwrap_or_else(|e| panic!("{kind}: {e}"));
        env.patch(id, &release_of(None)).await.expect("unassign");
    }

    let task = env.wi("task", None).await;
    env.patch(task, &release_of(Some(r1)))
        .await
        .expect("assign");
    let error = assert_code(
        releases.delete_release(caller, PROJECT, r1).await,
        Code::RelHasItems,
    );
    assert_eq!(error.requirement(), Some("FR-REL-016"));
    assert_eq!(
        error.extension(),
        Some(&ErrorExtension::AssignedItems(vec![task]))
    );
    env.close(task).await.expect("close");
    release_on(&env, r1, &today()).await.expect("release");

    let outsider = env.wi("task", None).await;
    let error = assert_code(
        env.patch(outsider, &release_of(Some(r1))).await,
        Code::RelAssignmentFrozen,
    );
    assert_eq!(error.requirement(), Some("FR-REL-015"));
    assert_eq!(
        error.extension(),
        Some(&ErrorExtension::ReleasedRelease(None))
    );
    let mut input = rules_support::new_wi("task", None);
    input.release = Some(r1.to_string());
    assert_code(env.create(caller, &input).await, Code::RelAssignmentFrozen);
    for target in [None, Some(r2)] {
        let error = assert_code(
            env.patch(task, &release_of(target)).await,
            Code::RelAssignmentFrozen,
        );
        assert_eq!(
            error.extension(),
            Some(&ErrorExtension::ReleasedRelease(Some(u32::from(r1))))
        );
    }

    let empty = release(&env, "3.0").await;
    release_on(&env, empty, &today())
        .await
        .expect("release an empty release");
    let error = assert_code(
        releases.delete_release(caller, PROJECT, empty).await,
        Code::RelDeleteReleased,
    );
    assert_eq!(error.requirement(), Some("FR-REL-020"));
    releases
        .delete_release(caller, PROJECT, r2)
        .await
        .expect("delete an empty unreleased");

    env.stop().await;
}

/// The interface of the time and date rules over HTTP (web-api.md › Status mapping, LA33):
/// FR-REL-018 tomorrow → 409 `REL_DATE_IN_FUTURE` with its requirement; FR-SPR-017 → 400
/// `VALIDATION_FAILED` with the `END_BEFORE_START` field error; FR-SPR-008 → 409
/// `SPR_ALREADY_ACTIVE`; a Release POST with `releaseddt` → 400 `NOT_SETTABLE` (DM6).
#[tokio::test(flavor = "multi_thread")]
async fn fr_rel_018_fr_spr_008_017_refusals_over_http() {
    let env = Env::start().await;
    let token = env.token(env.member.id).await;
    let client = env.server.client();
    let base = format!("/api/v1/projects/{PROJECT}");

    let (status, body) = json(
        client
            .api(Method::POST, &format!("{base}/sprints"), &token)
            .json(&json!({"name": "S1", "startdt": "2026-01-14", "enddt": "2026-01-13"}))
            .send()
            .await
            .expect("POST sprint"),
    )
    .await;
    assert_problem(status, &body, 400, "VALIDATION_FAILED");
    assert_eq!(body["errors"][0]["code"], "END_BEFORE_START", "{body}");
    assert_eq!(body["errors"][0]["requirement"], "FR-SPR-017", "{body}");

    let mut sprint_ids = Vec::new();
    for name in ["S1", "S2"] {
        let (status, body) = json(
            client
                .api(Method::POST, &format!("{base}/sprints"), &token)
                .json(&json!({"name": name, "startdt": "2026-01-01", "enddt": "2026-01-14"}))
                .send()
                .await
                .expect("POST sprint"),
        )
        .await;
        assert_eq!(status.as_u16(), 201, "{body}");
        assert_eq!(body["state"], "planned", "{body}");
        sprint_ids.push(body["id"].as_u64().expect("id"));
    }
    for (i, id) in sprint_ids.iter().enumerate() {
        let (status, body) = json(
            client
                .api(
                    Method::POST,
                    &format!("{base}/sprints/{id}/activate"),
                    &token,
                )
                .send()
                .await
                .expect("activate"),
        )
        .await;
        if i == 0 {
            assert_eq!(status.as_u16(), 200, "{body}");
        } else {
            assert_problem(status, &body, 409, "SPR_ALREADY_ACTIVE");
            assert_eq!(body["requirement"], "FR-SPR-008");
        }
    }

    let (status, body) = json(
        client
            .api(Method::POST, &format!("{base}/releases"), &token)
            .json(&json!({"name": "1.0", "releaseddt": today()}))
            .send()
            .await
            .expect("POST release"),
    )
    .await;
    assert_problem(status, &body, 400, "VALIDATION_FAILED");
    assert_eq!(body["errors"][0]["code"], "NOT_SETTABLE", "{body}");
    let (status, body) = json(
        client
            .api(Method::POST, &format!("{base}/releases"), &token)
            .json(&json!({"name": "1.0"}))
            .send()
            .await
            .expect("POST release"),
    )
    .await;
    assert_eq!(status.as_u16(), 201, "{body}");
    let id = body["id"].as_u64().expect("id");
    let (status, body) = json(
        client
            .api(
                Method::POST,
                &format!("{base}/releases/{id}/release"),
                &token,
            )
            .json(&json!({"releaseddt": days_from_today(1)}))
            .send()
            .await
            .expect("release"),
    )
    .await;
    assert_problem(status, &body, 409, "REL_DATE_IN_FUTURE");
    assert_eq!(body["requirement"], "FR-REL-018");
    let (status, body) = json(
        client
            .api(
                Method::POST,
                &format!("{base}/releases/{id}/release"),
                &token,
            )
            .json(&json!({"releaseddt": today()}))
            .send()
            .await
            .expect("release"),
    )
    .await;
    assert_eq!(status.as_u16(), 200, "{body}");
    assert_eq!(body["releaseddt"], today(), "{body}");

    env.stop().await;
}

/// FR-PLT-010 over HTTP (web-api.md Errors, members of 2026-12-09): `SPR_HAS_ITEMS` carries
/// `assigned_items`; `SPR_ASSIGNMENT_FROZEN` carries `closed_sprint`, `null` for an assignment
/// to the closed Sprint; a bulk `failures` entry of that code carries `closed_sprint`, other
/// entries none; `WI_DELETE_FROZEN` carries both `closed_sprint` and `released_release`.
#[tokio::test(flavor = "multi_thread")]
async fn fr_plt_010_refusal_members_over_http() {
    let env = Env::start().await;
    let token = env.token(env.member.id).await;
    let client = env.server.client();
    let base = format!("/api/v1/projects/{PROJECT}");
    let s1 = sprint(&env, "S1").await;
    let task = env.wi("task", None).await;
    env.patch(task, &sprint_of(Some(s1))).await.expect("assign");
    let (status, body) = json(
        client
            .api(Method::DELETE, &format!("{base}/sprints/{s1}"), &token)
            .send()
            .await
            .expect("DELETE sprint"),
    )
    .await;
    assert_problem(status, &body, 409, "SPR_HAS_ITEMS");
    assert_eq!(body["requirement"], "FR-SPR-021", "{body}");
    assert_eq!(body["assigned_items"], json!([task]), "{body}");
    assert!(body.get("closed_sprint").is_none(), "{body}");

    env.close(task).await.expect("close");
    activate(&env, s1).await.expect("activate");
    close_sprint(&env, s1).await.expect("close the sprint");
    let outsider = env.wi("task", None).await;
    let (status, body) = json(
        client
            .api(
                Method::PATCH,
                &format!("{base}/workitems/{outsider}"),
                &token,
            )
            .json(&json!({"sprint": s1}))
            .send()
            .await
            .expect("PATCH"),
    )
    .await;
    assert_problem(status, &body, 409, "SPR_ASSIGNMENT_FROZEN");
    assert!(body["closed_sprint"].is_null(), "{body}");
    assert!(
        body.as_object()
            .expect("object")
            .contains_key("closed_sprint"),
        "{body}"
    );
    let (status, body) = json(
        client
            .api(Method::PATCH, &format!("{base}/workitems/{task}"), &token)
            .json(&json!({"sprint": null}))
            .send()
            .await
            .expect("PATCH"),
    )
    .await;
    assert_problem(status, &body, 409, "SPR_ASSIGNMENT_FROZEN");
    assert_eq!(body["closed_sprint"], s1, "{body}");

    let (status, body) = json(
        client
            .api(
                Method::POST,
                &format!("{base}/sprints/{s1}/unassign"),
                &token,
            )
            .json(&json!({"wiids": [task, 999_999]}))
            .send()
            .await
            .expect("unassign"),
    )
    .await;
    assert_eq!(status.as_u16(), 200, "{body}");
    assert_eq!(body["outcome"], "none", "{body}");
    let refused = &body["refused"];
    assert_eq!(
        (
            &refused[0]["id"],
            &refused[0]["code"],
            &refused[0]["requirement"],
            &refused[0]["closed_sprint"]
        ),
        (
            &json!(task),
            &json!("SPR_ASSIGNMENT_FROZEN"),
            &json!("FR-SPR-020"),
            &json!(s1)
        ),
        "{body}"
    );
    assert_eq!(
        (&refused[1]["id"], &refused[1]["code"]),
        (&json!(999_999), &json!("NOT_FOUND")),
        "{body}"
    );
    assert!(refused[1].get("closed_sprint").is_none(), "{body}");

    let (status, body) = json(
        client
            .api(Method::DELETE, &format!("{base}/workitems/{task}"), &token)
            .send()
            .await
            .expect("DELETE work item"),
    )
    .await;
    assert_problem(status, &body, 409, "WI_DELETE_FROZEN");
    assert_eq!(body["requirement"], "FR-WI-024", "{body}");
    assert_eq!(body["closed_sprint"], s1, "{body}");
    assert!(body["released_release"].is_null(), "{body}");
    assert!(
        body.as_object()
            .expect("object")
            .contains_key("released_release"),
        "{body}"
    );
    env.stop().await;
}

// ---------------------------------------------------------------------------------------------
// The item pages of the WEBSITE: Work Items in groups and progress
// ---------------------------------------------------------------------------------------------

/// The WEBSITE page `path` as `session` sees it.
async fn page(env: &Env, session: &SessionFixture, path: &str) -> String {
    let response = env
        .server
        .client()
        .web(Method::GET, path, session)
        .send()
        .await
        .unwrap_or_else(|e| panic!("GET {path}: {e}"));
    let status = response.status().as_u16();
    let body = response.text().await.expect("a body");
    assert_eq!(status, 200, "{path}: {body}");
    body
}

/// The groups of an item page, in order: the count shown and the Work Item ids listed.
fn groups(html: &str) -> [(usize, Vec<u32>); 3] {
    ["unstarted", "ongoing", "completed"].map(|id| {
        let section = html
            .split_once(&format!("id=\"{id}\""))
            .unwrap_or_else(|| panic!("no #{id} in {html}"))
            .1;
        let section = section.split_once("</section>").expect("its end").0;
        let count = section
            .split_once("<span class=\"badge ms-auto\">")
            .and_then(|(_, rest)| rest.split_once('<'))
            .expect("the count")
            .0
            .parse()
            .expect("a number");
        let ids: Vec<u32> = section
            .split("/workitems/")
            .skip(1)
            .map(|rest| rest.split_once('"').expect("a link").0.parse().expect("id"))
            .collect();
        assert_eq!(ids.is_empty(), section.contains("No Work Items"), "#{id}");
        (count, ids)
    })
}

/// FR-SPR-030 to FR-SPR-036, FR-REL-027 to FR-REL-029: the pages of a Sprint and of a Release
/// group the Work Items stored in MariaDB, groups of 250 and 210 whole and without a pagination
/// block; each link leads to the list under its two tokens; the progress is rounded down; a deactivated assignee keeps a Work Item in
/// "Ongoing"; a `viewer` sees the same; a closed Sprint and a released Release keep theirs.
#[tokio::test(flavor = "multi_thread")]
async fn fr_spr_030_036_fr_rel_027_029_the_item_pages_show_every_work_item() {
    let env = Env::start().await;
    let sprint = sprint(&env, "S1").await;
    let release = release(&env, "R1").await;
    let empty = self::sprint(&env, "S2").await;
    let paths = [
        (
            format!("/projects/{PROJECT}/sprints/{sprint}"),
            format!("sprint={sprint}"),
        ),
        (
            format!("/projects/{PROJECT}/releases/{release}"),
            format!("release={release}"),
        ),
    ];
    let gone = env.server.insert_user(&named("gone-1", "Gone User")).await;
    env.add_member(gone, "member").await;
    let create = async |kind: &str, change: &dyn Fn(&mut NewWorkItemInput)| {
        let mut input = NewWorkItemInput {
            sprint: Some(sprint.to_string()),
            release: Some(release.to_string()),
            ..new_wi(kind, None)
        };
        change(&mut input);
        env.create(&env.member.caller, &input)
            .await
            .expect("create")
    };
    let started = create("task", &|i| {
        i.starteddt = Some("2026-01-01T09:00:00Z".to_owned());
    })
    .await;
    let ongoing = create("defect", &|i| i.assignee = Some(UserInput::from(gone))).await;
    let done = create("spike", &|i| {
        i.assignee = Some(UserInput::from(env.member.id));
    })
    .await;
    env.wi("task", None).await;
    env.close(done).await.expect("close");
    env.services()
        .identity()
        .deactivate_user(&env.admin.caller, gone)
        .await
        .expect("deactivate");

    for (path, token) in &paths {
        let html = page(&env, &env.member.session, path).await;
        assert_eq!(
            groups(&html),
            [(1, vec![started]), (1, vec![ongoing]), (1, vec![done])],
            "{path}"
        );
        assert!(html.contains("Gone User"), "{path}: FR-WI-033");
        assert!(html.contains("<span>1/3</span>"), "{path}: {html}");
        assert!(html.contains("width:33%"), "{path}");
        for state in ["open", "closed"] {
            let list = format!("/projects/{PROJECT}/workitems?{token}&state={state}");
            let href = format!("href=\"{}\"", list.replace('&', "&#38;"));
            assert!(html.contains(&href), "{path}: {href}");
            // The canonical address: answered with the list, not a redirect, under both tokens.
            let html = page(&env, &env.member.session, &list).await;
            let (field, id) = token.split_once('=').expect("a token");
            for (name, value) in [(field, id), ("state", state)] {
                let input = format!("<input type=\"hidden\" name=\"{name}\" value=\"{value}\">");
                assert!(html.contains(&input), "{list}: {input}");
            }
            assert_eq!(html.matches("data-filter-applied").count(), 2, "{list}");
        }
        let viewed = page(&env, &env.viewer.session, path).await;
        let section = |html: &str| {
            let (_, rest) = html.split_once("id=\"progress\"").expect("the progress");
            rest.split_once("</main>").expect("the end").0.to_owned()
        };
        assert_eq!(section(&viewed), section(&html), "{path}: FR-SPR-036");
    }

    // The acceptance criteria of the large groups, above the 200 that one request of a list
    // returns: 250 in "Unstarted" of the Sprint and in "Ongoing" of the Release, 210 in
    // "Completed" of both.
    let mut completed = vec![done];
    for _ in 0..209 {
        let id = create("task", &|_| {}).await;
        env.close(id).await.expect("close");
        completed.push(id);
    }
    let (mut of_sprint, mut of_release) = (vec![started], vec![ongoing]);
    for _ in 0..249 {
        of_sprint.push(create("task", &|i| i.release = None).await);
        of_release.push(
            create("task", &|i| {
                i.sprint = None;
                i.assignee = Some(UserInput::from(env.member.id));
            })
            .await,
        );
    }
    let large = [
        [
            (250, of_sprint.clone()),
            (1, vec![ongoing]),
            (210, completed.clone()),
        ],
        [
            (1, vec![started]),
            (250, of_release.clone()),
            (210, completed),
        ],
    ];
    for ((path, _), want) in paths.iter().zip(large) {
        let html = page(&env, &env.member.session, path).await;
        assert_eq!(groups(&html), want, "{path}");
        assert!(html.contains("<span>210/461</span>"), "{path}");
        assert!(html.contains("width:45%"), "{path}");
        assert!(!html.contains("class=\"pagination"), "{path}: FR-SPR-033");
    }

    // Closed and released: the groups and the progress stay.
    for id in of_sprint.iter().chain(&of_release) {
        env.close(*id).await.expect("close");
    }
    activate(&env, sprint).await.expect("activate");
    close_sprint(&env, sprint).await.expect("close the Sprint");
    release_on(&env, release, &today()).await.expect("release");
    for (path, _) in &paths {
        let html = page(&env, &env.member.session, path).await;
        let [unstarted, ongoing, completed] = groups(&html);
        assert_eq!((unstarted.0, ongoing.0, completed.0), (0, 0, 461), "{path}");
        assert_eq!(completed.1.len(), 461, "{path}");
        assert!(html.contains("<span>461/461</span>"), "{path}");
        assert!(html.contains("width:100%"), "{path}");
    }

    // No Work Item: neither a percentage nor a bar.
    let path = format!("/projects/{PROJECT}/sprints/{empty}");
    let html = page(&env, &env.member.session, &path).await;
    assert_eq!(groups(&html), [(0, vec![]), (0, vec![]), (0, vec![])]);
    assert!(html.contains("<span>0/0</span>"));
    assert!(!html.contains("role=\"progressbar\""));
    env.stop().await;
}
