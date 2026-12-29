//! Rule tests of the Work Item assignee through the real server (testing.md › Integration
//! tests, Work Item assignee, Assignee filter, Member list; rmp #217, #221): the acceptance
//! criteria of work-items.md (Assignee, FR-WI-027…038), project-views.md (FR-VIEW-034),
//! kanban-boards.md (FR-KBN-032, FR-KBN-033), actors-and-roles.md (FR-ACC-026, FR-ACC-027),
//! users-and-identity.md (FR-IDN-033) and audit-log.md (FR-AUD-018), each checking the code,
//! the requirement, `user_id` and the audit entries (web-api.md Work Item assignee, W20).
//!
//! Rule cases call the built services with a session `Caller`; interface cases (the `email`
//! forms, the representations, the filter parameters) go over HTTP with a token (`/api/v1`).
//! The concurrency cases are in `concurrency.rs`.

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
    BoardReadInput, CardPageInput, FilterInput, MemberPatch, NewBoardInput, NewReleaseInput,
    NewSprintInput, NewTagInput, NewWorkItemInput, PageInput, ReleaseInput, UserInput, UserRef,
    WorkItemDetail, WorkItemListInput, WorkItemPatch,
};
use planner_business_contracts::error::{BusinessError, Code, ErrorExtension};
use planner_business_contracts::services::access::IAccessService;
use planner_business_contracts::services::audit::IAuditService;
use planner_business_contracts::services::boards::IBoardService;
use planner_business_contracts::services::identity::IIdentityService;
use planner_business_contracts::services::registry::IServices;
use planner_business_contracts::services::releases::IReleaseService;
use planner_business_contracts::services::sprints::ISprintService;
use planner_business_contracts::services::tags::ITagService;
use planner_business_contracts::services::work_items::IWorkItemService;
use planner_domain::entities::{AuditChange, AuditValue};
use planner_domain::enums::{AuditAction, BoardColumnKind, ProjectAuditEntity, Role};
use planner_domain::ids::UserId;
use rules_support::{Env, PROJECT, assert_code, json, named, new_wi, today};
use serde_json::{Value, json};
use support::{Method, NewUser, TokenFixture};

// ---------------------------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------------------------

/// One project audit entry with its changes.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Logged {
    action: AuditAction,
    entity: ProjectAuditEntity,
    entityid: u32,
    changes: Option<Vec<AuditChange>>,
}

/// Every project audit entry, in id order.
async fn log(env: &Env) -> Vec<Logged> {
    let mut entries = Vec::new();
    let mut page = PageInput {
        limit: Some("200".to_owned()),
        ..PageInput::default()
    };
    loop {
        let result = env
            .services()
            .audit()
            .project_audit(&env.admin.caller, PROJECT, &page)
            .await
            .expect("project audit");
        entries.extend(result.items.iter().map(|v| Logged {
            action: v.entry.action(),
            entity: v.entry.entity(),
            entityid: v.entry.entityid(),
            changes: v.entry.changes().map(<[_]>::to_vec),
        }));
        if entries.len() >= result.total as usize {
            return entries;
        }
        assert!(
            !result.items.is_empty(),
            "a page before the total has items"
        );
        page.offset = Some(entries.len().to_string());
    }
}

/// The entries appended after the first `since`.
async fn log_after(env: &Env, since: usize) -> Vec<Logged> {
    log(env).await.split_off(since)
}

/// The `modify` entry of Work Item `wi` whose changes are `assignee` from `before` to `after`
/// (FR-WI-036, FR-AUD-018).
fn assignee_entry(wi: u32, before: Option<u32>, after: Option<u32>) -> Logged {
    let value = |v: Option<u32>| v.map_or(AuditValue::Absent, AuditValue::Id);
    Logged {
        action: AuditAction::Modify,
        entity: ProjectAuditEntity::WorkItem,
        entityid: wi,
        changes: Some(vec![AuditChange::values(
            "assignee",
            value(before),
            value(after),
        )]),
    }
}

/// `PATCH` of the assignee alone as `caller`: `Some(id)` assigns, `None` unassigns.
async fn assign(
    env: &Env,
    caller: &Caller,
    wi: u32,
    user: Option<u32>,
) -> Result<WorkItemDetail, BusinessError> {
    env.services()
        .work_items()
        .update_work_item(
            caller,
            PROJECT,
            wi,
            &WorkItemPatch {
                assignee: Some(user.map(UserInput::from)),
                ..WorkItemPatch::default()
            },
        )
        .await
}

/// The assignee id of `detail`.
fn assignee_id(detail: &WorkItemDetail) -> Option<u32> {
    detail.assignee.as_ref().map(|a| a.id.get())
}

/// The `UserRef` of `id` with `display`.
fn user_ref(id: u32, display: &str) -> UserRef {
    UserRef {
        id: UserId::new(id).expect("user id"),
        display: Some(display.to_owned()),
    }
}

/// Asserts `WI_ASSIGNEE_INELIGIBLE`, FR-WI-030, naming `user` (`user_id`, and in `detail`).
#[track_caller]
fn assert_ineligible<T: std::fmt::Debug>(result: Result<T, BusinessError>, user: u32) {
    let error = assert_code(result, Code::WiAssigneeIneligible);
    assert_eq!(error.requirement(), Some("FR-WI-030"), "{error}");
    assert_eq!(
        error.extension(),
        Some(&ErrorExtension::UserId(user)),
        "{error}"
    );
    assert!(
        error.detail().contains(&format!("user id {user}"))
            && error.detail().contains("owner or member"),
        "{error}"
    );
}

/// Asserts `NOT_FOUND`, FR-VIEW-045, naming the `assignee` filter value `user`.
#[track_caller]
fn assert_no_filter_user<T: std::fmt::Debug>(result: Result<T, BusinessError>, user: u32) {
    let error = assert_code(result, Code::NotFound);
    assert_eq!(error.requirement(), Some("FR-VIEW-045"), "{error}");
    assert_eq!(
        error.extension(),
        Some(&ErrorExtension::FilterValue {
            field: "assignee",
            value: user.to_string(),
        }),
        "{error}"
    );
}

/// Asserts `NOT_FOUND` with `requirement`, naming `user` (`user_id`; "No user has user id …").
#[track_caller]
fn assert_no_user<T: std::fmt::Debug>(
    result: Result<T, BusinessError>,
    user: u32,
    requirement: &str,
) {
    let error = assert_code(result, Code::NotFound);
    assert_eq!(error.requirement(), Some(requirement), "{error}");
    assert_eq!(
        error.extension(),
        Some(&ErrorExtension::UserId(user)),
        "{error}"
    );
    assert_eq!(
        error.detail(),
        format!("No user has user id {user}."),
        "{error}"
    );
}

/// Asserts the role refusal of a `viewer` writing (FR-WI-029, FR-ACC-024).
#[track_caller]
fn assert_viewer_refused<T: std::fmt::Debug>(result: Result<T, BusinessError>) {
    let error = assert_code(result, Code::Forbidden);
    assert_eq!(
        error.extension(),
        Some(&ErrorExtension::RoleRefusal {
            caller_role: Some(Role::Viewer),
            required_role: Role::Member,
        }),
        "{error}"
    );
}

/// An `/api/v1` request with `token`; the status and the JSON body.
async fn http(
    env: &Env,
    method: Method,
    path: &str,
    token: &TokenFixture,
    body: Option<Value>,
) -> (u16, Value) {
    let mut request = env.server.client().api(method, path, token);
    if let Some(body) = body {
        request = request.json(&body);
    }
    let (status, body) = json(request.send().await.expect("request")).await;
    (status.as_u16(), body)
}

/// `/api/v1/projects/{PROJECT}/<rest>`.
fn api(rest: &str) -> String {
    format!("/api/v1/projects/{PROJECT}/{rest}")
}

/// The ids of the items of a page body.
fn page_ids(body: &Value) -> Vec<u32> {
    body["items"]
        .as_array()
        .unwrap_or_else(|| panic!("not a page: {body}"))
        .iter()
        .map(|item| {
            item["id"]
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .expect("id")
        })
        .collect()
}

/// The assignee token of a filter (web-api.md W21): one user id, or no assignee.
#[derive(Debug, Clone, Copy)]
enum AssigneeInput {
    User(u32),
    Unassigned,
}

/// `filter` with the token `assignee` `=` `assignee` appended, when given.
fn with_assignee(mut filter: FilterInput, assignee: Option<AssigneeInput>) -> FilterInput {
    if let Some(assignee) = assignee {
        let value = match assignee {
            AssigneeInput::User(id) => id.to_string(),
            AssigneeInput::Unassigned => "None".to_owned(),
        };
        filter.pairs.push(("assignee".to_owned(), value));
    }
    filter
}

/// The filter of the one pair `key=value`.
fn pair(key: &str, value: &str) -> FilterInput {
    FilterInput {
        pairs: vec![(key.to_owned(), value.to_owned())],
    }
}

/// A Work Item of `kind` created by the member with `assignee`; its id.
async fn wi_assigned(env: &Env, kind: &str, assignee: Option<u32>) -> u32 {
    let input = NewWorkItemInput {
        assignee: assignee.map(UserInput::from),
        ..new_wi(kind, None)
    };
    env.create(&env.member.caller, &input)
        .await
        .unwrap_or_else(|e| panic!("create {kind} assigned to {assignee:?}: {e}"))
}

/// The Work Item ids of the list under `assignee` and the other filters of `input`, read by
/// the viewer (a read, FR-VIEW-034).
async fn list(
    env: &Env,
    assignee: Option<AssigneeInput>,
    input: WorkItemListInput,
) -> Result<Vec<u32>, BusinessError> {
    env.services()
        .work_items()
        .list_work_items(
            &env.viewer.caller,
            PROJECT,
            &WorkItemListInput {
                filter: with_assignee(input.filter, assignee),
                ..input
            },
        )
        .await
        .map(|view| view.page.items.iter().map(|w| w.item.id.get()).collect())
}

/// Every Work Item id of the project, read by the member.
async fn all_ids(env: &Env) -> Vec<u32> {
    list(env, None, WorkItemListInput::default())
        .await
        .expect("list")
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

/// The board read of `board` by the viewer under `assignee` and `sprint`.
async fn board_read(
    env: &Env,
    board: u16,
    assignee: Option<AssigneeInput>,
    sprint: Option<u16>,
) -> Result<planner_business_contracts::dto::BoardView, BusinessError> {
    env.services()
        .boards()
        .get_board(
            &env.viewer.caller,
            PROJECT,
            board,
            &BoardReadInput {
                filter: with_assignee(
                    sprint.map_or_else(FilterInput::default, |s| pair("sprint", &s.to_string())),
                    assignee,
                ),
                recent: Vec::new(),
            },
        )
        .await
}

/// A card page of `(board, column)` read by the viewer.
async fn card_page(
    env: &Env,
    (board, column): (u16, u16),
    input: CardPageInput,
) -> Result<
    planner_business_contracts::dto::ResultPage<planner_business_contracts::dto::BoardCardView>,
    BusinessError,
> {
    env.services()
        .boards()
        .column_cards(&env.viewer.caller, PROJECT, board, column, &input)
        .await
        .map(|cards| cards.page)
}

/// A `GET` of `path` with `token`.
async fn get(env: &Env, token: &TokenFixture, path: String) -> (u16, Value) {
    http(env, Method::GET, &path, token, None).await
}

// ---------------------------------------------------------------------------------------------
// Assign, reassign, unassign and their audit entries
// ---------------------------------------------------------------------------------------------

/// FR-WI-027, FR-WI-028, FR-WI-034, FR-WI-036, FR-WI-037, FR-AUD-018: a `member` assigns Task
/// #20 to a `member`, reassigns it to an `owner` and unassigns it; each change appends one
/// `modify` entry listing `assignee` only, with its previous and new value (absent when none);
/// re-assigning the current eligible assignee and unassigning a Work Item without assignee
/// change nothing and append no entry; a `PATCH` changing `title`, `release` and `assignee`
/// appends one entry listing the three, `assignee` after `release`. Every read shows the
/// assignee by user id and name to display.
#[tokio::test(flavor = "multi_thread")]
async fn fr_wi_027_028_034_036_037_assign_reassign_unassign_and_audit() {
    let env = Env::start().await;
    let (member, owner) = (env.member.id, env.owner.id);
    let wi = env.wi("task", None).await;
    assert_eq!(env.get(wi).await.assignee, None, "created without assignee");
    let since = log(&env).await.len();

    // Assign (FR-WI-028): the detail of the write and of a later read name the member.
    let detail = assign(&env, &env.member.caller, wi, Some(member))
        .await
        .expect("assign");
    assert_eq!(detail.assignee, Some(user_ref(member, "Mario Member")));
    assert_eq!(
        env.get(wi).await.assignee,
        Some(user_ref(member, "Mario Member"))
    );
    // Reassign: the owner replaces the member (one assignee at most, FR-WI-027).
    let detail = assign(&env, &env.member.caller, wi, Some(owner))
        .await
        .expect("reassign");
    assert_eq!(detail.assignee, Some(user_ref(owner, "Olga Owner")));
    // Unassign.
    let detail = assign(&env, &env.member.caller, wi, None)
        .await
        .expect("unassign");
    assert_eq!(detail.assignee, None);
    assert_eq!(
        log_after(&env, since).await,
        [
            assignee_entry(wi, None, Some(member)),
            assignee_entry(wi, Some(member), Some(owner)),
            assignee_entry(wi, Some(owner), None),
        ],
        "FR-WI-036: one modify entry per change, assignee only"
    );

    // FR-WI-034: unassigning a Work Item without assignee, and re-assigning the current
    // assignee who is still a member, are accepted, change nothing and append no entry.
    let since = log(&env).await.len();
    let detail = assign(&env, &env.member.caller, wi, None)
        .await
        .expect("unassign without assignee");
    assert_eq!(detail.assignee, None);
    assert!(log_after(&env, since).await.is_empty(), "no entry");
    assign(&env, &env.member.caller, wi, Some(member))
        .await
        .expect("assign");
    let since = log(&env).await.len();
    let detail = assign(&env, &env.owner.caller, wi, Some(member))
        .await
        .expect("assign the current assignee again");
    assert_eq!(assignee_id(&detail), Some(member));
    assert!(log_after(&env, since).await.is_empty(), "no entry");

    // FR-AUD-018: one PATCH changing title, release and assignee writes one entry listing the
    // three fields, assignee after release.
    let r = release(&env, "R1").await;
    let since = log(&env).await.len();
    env.patch(
        wi,
        &WorkItemPatch {
            title: Some(Some("Renamed".to_owned())),
            release: Some(Some(r.to_string())),
            assignee: Some(Some(UserInput::from(owner))),
            ..WorkItemPatch::default()
        },
    )
    .await
    .expect("patch");
    let entries = log_after(&env, since).await;
    assert_eq!(entries.len(), 1, "{entries:?}");
    let changes = entries[0].changes.as_deref().expect("changes");
    assert_eq!(
        changes.iter().map(AuditChange::field).collect::<Vec<_>>(),
        ["title", "release", "assignee"],
        "{changes:?}"
    );
    assert_eq!(
        changes[2],
        AuditChange::values("assignee", AuditValue::Id(member), AuditValue::Id(owner))
    );

    // FR-WI-037: the list item carries the assignee too.
    let page = env
        .services()
        .work_items()
        .list_work_items(&env.viewer.caller, PROJECT, &WorkItemListInput::default())
        .await
        .expect("list");
    let item = page
        .page
        .items
        .iter()
        .find(|v| v.item.id.get() == wi)
        .expect("listed");
    assert_eq!(item.assignee, Some(user_ref(owner, "Olga Owner")));
    env.stop().await;
}

// ---------------------------------------------------------------------------------------------
// Refusals and their precedence
// ---------------------------------------------------------------------------------------------

/// FR-WI-029…032, FR-ACC-026, FR-IDN-033: a `viewer` is refused for lack of permission
/// whatever the user designated (a member, an ineligible user, an id of no user) and also when
/// unassigning; a `member` assigning a `viewer`, a user without a role, a deactivated user or an
/// administrator without a role is refused `WI_ASSIGNEE_INELIGIBLE` naming the user id; ids 35,
/// 0 and 16,777,216 are `NOT_FOUND` (FR-WI-031) naming the id. Nothing changes and no entry is
/// appended in any refusal.
#[tokio::test(flavor = "multi_thread")]
async fn fr_wi_029_030_031_032_fr_acc_026_fr_idn_033_refusals_and_precedence() {
    let env = Env::start().await;
    let outsider = env
        .server
        .insert_user(&named("outsider-1", "Otto Outsider"))
        .await;
    let gone = env
        .server
        .insert_user(&NewUser::new("gone-1").deactivated())
        .await;
    let free = env.wi("task", None).await;
    let taken = wi_assigned(&env, "task", Some(env.member.id)).await;
    let since = log(&env).await.len();

    // FR-WI-029, FR-WI-032: the viewer's refusal is the same whatever the user is.
    for user in [
        Some(env.member.id),
        Some(env.viewer.id),
        Some(outsider),
        Some(gone),
        Some(35),
        None,
    ] {
        assert_viewer_refused(assign(&env, &env.viewer.caller, free, user).await);
        assert_viewer_refused(assign(&env, &env.viewer.caller, taken, user).await);
    }
    // FR-WI-030, FR-ACC-026: viewer, no role, deactivated (FR-IDN-033), administrator without a
    // role (FR-WI-030).
    for user in [env.viewer.id, outsider, gone, env.admin.id] {
        assert_ineligible(
            assign(&env, &env.member.caller, free, Some(user)).await,
            user,
        );
        assert_ineligible(
            assign(&env, &env.owner.caller, taken, Some(user)).await,
            user,
        );
    }
    // FR-WI-031: an id of no user, 0 and one beyond the users id range included.
    for user in [35, 0, 16_777_216] {
        assert_no_user(
            assign(&env, &env.member.caller, free, Some(user)).await,
            user,
            "FR-WI-031",
        );
    }
    assert_eq!(env.get(free).await.assignee, None, "unchanged");
    assert_eq!(assignee_id(&env.get(taken).await), Some(env.member.id));
    assert!(log_after(&env, since).await.is_empty(), "no entry");

    // The same over HTTP: 403 for the viewer, 409 with user_id, 404 with user_id; a number
    // beyond 32 bits is no user id (400, FR-PLT-036).
    let viewer = env.token(env.viewer.id).await;
    let member = env.token(env.member.id).await;
    let path = api(&format!("workitems/{free}"));
    for user in [json!(env.member.id), json!(35), json!(env.viewer.id)] {
        let (status, body) = http(
            &env,
            Method::PATCH,
            &path,
            &viewer,
            Some(json!({ "assignee": user })),
        )
        .await;
        assert_eq!(
            (status, body["code"].as_str()),
            (403, Some("FORBIDDEN")),
            "{body}"
        );
        assert_eq!(body["caller_role"], "viewer", "{body}");
        assert_eq!(body["required_role"], "member", "{body}");
    }
    let (status, body) = http(
        &env,
        Method::PATCH,
        &path,
        &member,
        Some(json!({ "assignee": env.viewer.id })),
    )
    .await;
    assert_eq!(status, 409, "{body}");
    assert_eq!(body["code"], "WI_ASSIGNEE_INELIGIBLE", "{body}");
    assert_eq!(body["requirement"], "FR-WI-030", "{body}");
    assert_eq!(body["user_id"], env.viewer.id, "{body}");
    for user in [35_u32, 0, 16_777_216] {
        let (status, body) = http(
            &env,
            Method::PATCH,
            &path,
            &member,
            Some(json!({ "assignee": user })),
        )
        .await;
        assert_eq!(
            (status, body["code"].as_str()),
            (404, Some("NOT_FOUND")),
            "{body}"
        );
        assert_eq!(body["requirement"], "FR-WI-031", "{body}");
        assert_eq!(body["user_id"], user, "{body}");
    }
    let (status, body) = http(
        &env,
        Method::PATCH,
        &path,
        &member,
        Some(json!({ "assignee": 4_294_967_296_u64 })),
    )
    .await;
    assert_eq!(
        (status, body["code"].as_str()),
        (400, Some("VALIDATION_FAILED")),
        "{body}"
    );
    assert_eq!(env.get(free).await.assignee, None, "unchanged");
    assert!(log_after(&env, since).await.is_empty(), "no entry");
    env.stop().await;
}

// ---------------------------------------------------------------------------------------------
// Frozen and closed Work Items, every kind
// ---------------------------------------------------------------------------------------------

/// FR-WI-035: a closed Task in a closed Sprint and a released Release is assigned and later
/// unassigned; it stays closed and keeps its Sprint and Release. An Epic and an Issue are
/// assigned too.
#[tokio::test(flavor = "multi_thread")]
async fn fr_wi_035_closed_frozen_and_every_kind_can_be_assigned() {
    let env = Env::start().await;
    let s = sprint(&env, "S2").await;
    let r = release(&env, "R4").await;
    let mut input = new_wi("task", None);
    input.sprint = Some(s.to_string());
    input.release = Some(r.to_string());
    let task = env.create(&env.member.caller, &input).await.expect("task");
    env.close(task).await.expect("close");
    let sprints = env.services().sprints();
    sprints
        .activate_sprint(&env.member.caller, PROJECT, s)
        .await
        .expect("activate");
    sprints
        .close_sprint(&env.member.caller, PROJECT, s)
        .await
        .expect("close sprint");
    env.services()
        .releases()
        .release_release(
            &env.member.caller,
            PROJECT,
            r,
            &ReleaseInput {
                releaseddt: Some(today()),
            },
        )
        .await
        .expect("release");
    let before = env.get(task).await.item;

    let detail = assign(&env, &env.member.caller, task, Some(env.member.id))
        .await
        .expect("assign a frozen, closed Work Item");
    assert_eq!(assignee_id(&detail), Some(env.member.id));
    let detail = assign(&env, &env.member.caller, task, None)
        .await
        .expect("unassign it");
    assert_eq!(detail.assignee, None);
    let after = env.get(task).await.item;
    assert!(after.closeddt().is_some(), "still closed");
    assert_eq!(
        (after.sprint(), after.release(), after.closeddt()),
        (before.sprint(), before.release(), before.closeddt())
    );

    for kind in ["epic", "issue"] {
        let wi = env.wi(kind, None).await;
        let detail = assign(&env, &env.member.caller, wi, Some(env.owner.id))
            .await
            .unwrap_or_else(|e| panic!("assign the {kind}: {e}"));
        assert_eq!(assignee_id(&detail), Some(env.owner.id), "{kind}");
    }
    env.stop().await;
}

// ---------------------------------------------------------------------------------------------
// The assignee survives role loss and deactivation
// ---------------------------------------------------------------------------------------------

/// FR-WI-033, FR-WI-034, FR-WI-037: Work Items assigned to three members keep their assignee
/// when an owner changes the first to `viewer`, removes the second and an administrator
/// deactivates the third; the item page, the list and the board card still show each by name.
/// Re-assigning the demoted or deactivated assignee is refused under FR-WI-030 and leaves the
/// assignee; unassigning is allowed.
#[tokio::test(flavor = "multi_thread")]
async fn fr_wi_033_034_037_assignee_kept_after_role_loss_and_deactivation() {
    let env = Env::start().await;
    let mut users = Vec::new();
    for (subject, display) in [("ana-1", "ana"), ("bea-1", "bea"), ("cid-1", "cid")] {
        let id = env.server.insert_user(&named(subject, display)).await;
        env.add_member(id, "member").await;
        users.push(id);
    }
    let (demoted, removed, deactivated) = (users[0], users[1], users[2]);
    let mut items = Vec::new();
    for &user in &users {
        items.push(wi_assigned(&env, "task", Some(user)).await);
    }
    let access = env.services().access();
    access
        .update_member(
            &env.owner.caller,
            PROJECT,
            &UserInput::from(demoted),
            &MemberPatch {
                role: Some(Some("viewer".to_owned())),
            },
        )
        .await
        .expect("demote");
    access
        .remove_member(&env.owner.caller, PROJECT, &UserInput::from(removed))
        .await
        .expect("remove");
    env.services()
        .identity()
        .deactivate_user(&env.admin.caller, deactivated)
        .await
        .expect("deactivate");

    let board = env
        .services()
        .boards()
        .create_board(
            &env.owner.caller,
            PROJECT,
            &NewBoardInput {
                name: Some("Main".to_owned()),
                tags: Vec::new(),
            },
        )
        .await
        .expect("board")
        .id
        .get();
    let view = env
        .services()
        .boards()
        .get_board(
            &env.viewer.caller,
            PROJECT,
            board,
            &BoardReadInput::default(),
        )
        .await
        .expect("board read");
    let page = env
        .services()
        .work_items()
        .list_work_items(&env.viewer.caller, PROJECT, &WorkItemListInput::default())
        .await
        .expect("list");
    for ((&wi, &user), display) in items.iter().zip(&users).zip(["ana", "bea", "cid"]) {
        let want = Some(user_ref(user, display));
        assert_eq!(env.get(wi).await.assignee, want, "item page of #{wi}");
        let listed = page
            .page
            .items
            .iter()
            .find(|v| v.item.id.get() == wi)
            .expect("listed");
        assert_eq!(listed.assignee, want, "list item #{wi}");
        let card = view
            .columns
            .iter()
            .flat_map(|c| &c.cards.items)
            .find(|c| c.item.id.get() == wi)
            .expect("card");
        assert_eq!(card.assignee, want, "card #{wi} (FR-KBN-033)");
    }

    // FR-WI-034: the demoted and the deactivated assignee cannot be re-assigned; the removed
    // one neither (no role); the assignee stays.
    for (&wi, &user) in items.iter().zip(&users) {
        assert_ineligible(assign(&env, &env.member.caller, wi, Some(user)).await, user);
        assert_eq!(assignee_id(&env.get(wi).await), Some(user));
    }
    let since = log(&env).await.len();
    for &wi in &items {
        let detail = assign(&env, &env.member.caller, wi, None)
            .await
            .expect("unassign");
        assert_eq!(detail.assignee, None);
    }
    assert_eq!(
        log_after(&env, since).await,
        items
            .iter()
            .zip(&users)
            .map(|(&wi, &user)| assignee_entry(wi, Some(user), None))
            .collect::<Vec<_>>()
    );
    env.stop().await;
}

// ---------------------------------------------------------------------------------------------
// Creation with an assignee
// ---------------------------------------------------------------------------------------------

/// FR-WI-038: a Task created with `assignee` 7 (a member) has it and exactly one `create` entry
/// with no `changes`; with a `viewer` or an id of no user the creation is refused under
/// FR-WI-030 / FR-WI-031, nothing is created and no entry appended; a `viewer` creating with an
/// assignee is refused for lack of permission. Over HTTP the assignee is an id, an `email`
/// (case ignored) or `null`.
#[tokio::test(flavor = "multi_thread")]
async fn fr_wi_038_creation_with_an_assignee() {
    let env = Env::start().await;
    let since = log(&env).await.len();
    let view = env
        .services()
        .work_items()
        .create_work_item(
            &env.member.caller,
            PROJECT,
            &NewWorkItemInput {
                assignee: Some(UserInput::from(env.member.id)),
                ..new_wi("task", None)
            },
        )
        .await
        .expect("create");
    let wi = view.item.id.get();
    assert_eq!(view.assignee, Some(user_ref(env.member.id, "Mario Member")));
    assert_eq!(assignee_id(&env.get(wi).await), Some(env.member.id));
    assert_eq!(
        log_after(&env, since).await,
        [Logged {
            action: AuditAction::Create,
            entity: ProjectAuditEntity::WorkItem,
            entityid: wi,
            changes: None,
        }],
        "one create entry, no modify entry"
    );

    let ids = all_ids(&env).await;
    let since = log(&env).await.len();
    let with = |user: u32| NewWorkItemInput {
        assignee: Some(UserInput::from(user)),
        ..new_wi("task", None)
    };
    assert_ineligible(
        env.create(&env.member.caller, &with(env.viewer.id)).await,
        env.viewer.id,
    );
    assert_no_user(
        env.create(&env.member.caller, &with(35)).await,
        35,
        "FR-WI-031",
    );
    assert_viewer_refused(env.create(&env.viewer.caller, &with(env.member.id)).await);
    assert_viewer_refused(env.create(&env.viewer.caller, &with(35)).await);
    assert_eq!(all_ids(&env).await, ids, "nothing created");
    assert!(log_after(&env, since).await.is_empty(), "no entry");

    // Over HTTP: email (case ignored, trimmed), id, null.
    let member = env.token(env.member.id).await;
    let body =
        |assignee: Value| json!({"kind": "task", "title": "T", "desc": "d", "assignee": assignee});
    let (status, created) = http(
        &env,
        Method::POST,
        &api("workitems"),
        &member,
        Some(body(json!(" OWNER-1@Example.TEST "))),
    )
    .await;
    assert_eq!(status, 201, "{created}");
    assert_eq!(
        created["assignee"],
        json!({"id": env.owner.id, "display": "Olga Owner"})
    );
    let (status, created) = http(
        &env,
        Method::POST,
        &api("workitems"),
        &member,
        Some(body(json!(env.member.id))),
    )
    .await;
    assert_eq!(status, 201, "{created}");
    assert_eq!(created["assignee"]["id"], env.member.id, "{created}");
    let (status, created) = http(
        &env,
        Method::POST,
        &api("workitems"),
        &member,
        Some(body(Value::Null)),
    )
    .await;
    assert_eq!(status, 201, "{created}");
    assert!(
        created
            .as_object()
            .is_some_and(|o| o.contains_key("assignee"))
            && created["assignee"].is_null(),
        "{created}"
    );
    let (status, problem) = http(
        &env,
        Method::POST,
        &api("workitems"),
        &member,
        Some(body(json!(env.viewer.id))),
    )
    .await;
    assert_eq!(status, 409, "{problem}");
    assert_eq!(problem["code"], "WI_ASSIGNEE_INELIGIBLE", "{problem}");
    assert_eq!(problem["user_id"], env.viewer.id, "{problem}");
    env.stop().await;
}

// ---------------------------------------------------------------------------------------------
// The WEB API forms (W20)
// ---------------------------------------------------------------------------------------------

/// W20, FR-CLI-018…020, FR-WI-032: the `PATCH` assignee as an `email` (trimmed, case ignored)
/// assigns the matching active user; a deactivated or unknown `email` is 404 FR-CLI-019; two
/// matches 409 `ACC_USER_AMBIGUOUS` with `matching_users` ascending; an empty or blank string
/// 400 `VALIDATION_FAILED` `MALFORMED` on `assignee`; `null` unassigns. A `viewer` is refused
/// 403 whether the `email` matches or not. Every representation carries `assignee`; a Work
/// Item with an assignee is deleted.
#[tokio::test(flavor = "multi_thread")]
async fn w20_fr_cli_018_019_020_assignee_email_forms_over_http() {
    let env = Env::start().await;
    let mut gone = NewUser::new("gone-2").deactivated();
    gone.email = Some("gone@example.com".to_owned());
    env.server.insert_user(&gone).await;
    let mut twins = Vec::new();
    for subject in ["twin-1", "twin-2"] {
        let mut twin = NewUser::new(subject);
        twin.email = Some("Team@Example.com".to_owned());
        let id = env.server.insert_user(&twin).await;
        env.add_member(id, "member").await;
        twins.push(id);
    }
    twins.sort_unstable();
    let member = env.token(env.member.id).await;
    let viewer = env.token(env.viewer.id).await;
    let wi = env.wi("task", None).await;
    let path = api(&format!("workitems/{wi}"));
    let since = log(&env).await.len();

    // Refusals first: nothing may change.
    for (token, user, status, code) in [
        (&member, json!("gone@example.com"), 404, "NOT_FOUND"),
        (&member, json!("nobody@example.com"), 404, "NOT_FOUND"),
        (
            &member,
            json!("team@example.com"),
            409,
            "ACC_USER_AMBIGUOUS",
        ),
        (&member, json!(""), 400, "VALIDATION_FAILED"),
        (&member, json!("   "), 400, "VALIDATION_FAILED"),
        (&viewer, json!("member-1@example.test"), 403, "FORBIDDEN"),
        (&viewer, json!("nobody@example.com"), 403, "FORBIDDEN"),
    ] {
        let (got, body) = http(
            &env,
            Method::PATCH,
            &path,
            token,
            Some(json!({ "assignee": user })),
        )
        .await;
        assert_eq!(
            (got, body["code"].as_str()),
            (status, Some(code)),
            "{user}: {body}"
        );
        match code {
            "NOT_FOUND" => assert_eq!(body["requirement"], "FR-CLI-019", "{body}"),
            "ACC_USER_AMBIGUOUS" => {
                assert_eq!(body["requirement"], "FR-CLI-020", "{body}");
                assert_eq!(body["matching_users"], json!(twins), "{body}");
            }
            "VALIDATION_FAILED" => {
                assert_eq!(body["errors"][0]["field"], "assignee", "{body}");
                assert_eq!(body["errors"][0]["code"], "MALFORMED", "{body}");
            }
            _ => assert_eq!(body["caller_role"], "viewer", "{body}"),
        }
    }
    assert_eq!(env.get(wi).await.assignee, None);
    assert!(log_after(&env, since).await.is_empty(), "no entry");

    // The e-mail, case ignored and trimmed, then the id form: the same assignee.
    let (status, body) = http(
        &env,
        Method::PATCH,
        &path,
        &member,
        Some(json!({"assignee": " Member-1@EXAMPLE.test "})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        body["assignee"],
        json!({"id": env.member.id, "display": "Mario Member"})
    );
    let (_, read) = http(&env, Method::GET, &path, &viewer, None).await;
    assert_eq!(read["assignee"], body["assignee"], "{read}");
    let (status, body) = http(
        &env,
        Method::PATCH,
        &path,
        &member,
        Some(json!({"assignee": env.owner.id})),
    )
    .await;
    assert_eq!(
        (status, body["assignee"]["id"].as_u64()),
        (200, Some(u64::from(env.owner.id)))
    );
    // null unassigns; the member stays present, null.
    let (status, body) = http(
        &env,
        Method::PATCH,
        &path,
        &member,
        Some(json!({"assignee": null})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert!(
        body.as_object().is_some_and(|o| o.contains_key("assignee")) && body["assignee"].is_null(),
        "{body}"
    );
    // A PATCH without assignee leaves it unchanged.
    http(
        &env,
        Method::PATCH,
        &path,
        &member,
        Some(json!({"assignee": env.member.id})),
    )
    .await;
    let (status, body) = http(
        &env,
        Method::PATCH,
        &path,
        &member,
        Some(json!({"title": "Renamed"})),
    )
    .await;
    assert_eq!(
        (status, body["assignee"]["id"].as_u64()),
        (200, Some(u64::from(env.member.id)))
    );
    // The list items carry the member too.
    let (_, page) = http(&env, Method::GET, &api("workitems"), &viewer, None).await;
    let items = page["items"].as_array().expect("items");
    assert!(
        items
            .iter()
            .all(|i| i.as_object().is_some_and(|o| o.contains_key("assignee"))),
        "{page}"
    );

    // A Work Item with an assignee is deleted (its assignee is no obstacle).
    let (status, body) = http(&env, Method::DELETE, &path, &member, None).await;
    assert_eq!(status, 204, "{body}");
    let (status, _) = http(&env, Method::GET, &path, &member, None).await;
    assert_eq!(status, 404);
    env.stop().await;
}

// ---------------------------------------------------------------------------------------------
// The assignee filter of the list and the boards
// ---------------------------------------------------------------------------------------------

/// FR-VIEW-037…040, FR-VIEW-045, FR-VIEW-046, FR-KBN-034, FR-KBN-040 (superseding FR-VIEW-033,
/// FR-VIEW-034, FR-KBN-032, FR-KBN-033, deprecated 2026-12-10): the list, the board read and a
/// card page filtered by a user (a former member included, by id and by `email`), by "no assignee", and
/// combined with `sprint` and `state` (AND), with pagination over the filtered rows; every
/// column, `open` and `closed` included, is filtered and each card carries its assignee. An id
/// of no user is 404 FR-VIEW-045 naming `filter_value`; `assignee` with `no_assignee=true`,
/// `no_assignee=yes` and a repeated `assignee` are 400 `VALIDATION_FAILED` (`SINGLE_VALUE`,
/// `MALFORMED`); an empty `assignee` 400 `MALFORMED`; the Gantt read refuses `assignee` as an
/// unknown parameter.
#[tokio::test(flavor = "multi_thread")]
async fn fr_view_039_045_046_fr_kbn_034_assignee_filters() {
    let env = Env::start().await;
    let former = env
        .server
        .insert_user(&named("former-1", "Fred Former"))
        .await;
    env.add_member(former, "member").await;
    let (member, owner) = (env.member.id, env.owner.id);
    let doing = env
        .services()
        .tags()
        .create_tag(
            &env.member.caller,
            PROJECT,
            &NewTagInput {
                name: Some("doing".to_owned()),
                ..NewTagInput::default()
            },
        )
        .await
        .expect("tag")
        .id
        .get();
    let s = sprint(&env, "S1").await;
    // w1 member, open, Sprint S1; w2 member, closed; w3 owner, doing; w4 none; w5 former;
    // w6 member, doing (a Defect).
    let mut input = new_wi("task", None);
    input.sprint = Some(s.to_string());
    input.assignee = Some(UserInput::from(member));
    let w1 = env.create(&env.member.caller, &input).await.expect("w1");
    let w2 = wi_assigned(&env, "task", Some(member)).await;
    env.close(w2).await.expect("close w2");
    let w3 = wi_assigned(&env, "task", Some(owner)).await;
    let w4 = wi_assigned(&env, "task", None).await;
    let w5 = wi_assigned(&env, "task", Some(former)).await;
    let w6 = wi_assigned(&env, "defect", Some(member)).await;
    let work_items = env.services().work_items();
    for wi in [w3, w6] {
        work_items
            .apply_tag(&env.member.caller, PROJECT, wi, &doing.to_string())
            .await
            .expect("apply");
    }
    env.services()
        .access()
        .remove_member(&env.owner.caller, PROJECT, &UserInput::from(former))
        .await
        .expect("remove the former member");
    let board = env
        .services()
        .boards()
        .create_board(
            &env.owner.caller,
            PROJECT,
            &NewBoardInput {
                name: Some("Flow".to_owned()),
                tags: vec![doing.to_string()],
            },
        )
        .await
        .expect("board");
    let column = |kind: BoardColumnKind| {
        board
            .columns
            .iter()
            .find(|c| c.kind == kind)
            .expect("column")
            .id
            .get()
    };
    let (open, closed) = (
        column(BoardColumnKind::Open),
        column(BoardColumnKind::Closed),
    );
    let board = board.id.get();

    // The list (FR-VIEW-034), with AND (FR-VIEW-033) and pagination.
    let user = |id| Some(AssigneeInput::User(id));
    let none = WorkItemListInput::default;
    assert_eq!(
        list(&env, user(member), none()).await.expect("member"),
        [w1, w2, w6]
    );
    assert_eq!(list(&env, user(owner), none()).await.expect("owner"), [w3]);
    assert_eq!(
        list(&env, user(former), none()).await.expect("former"),
        [w5]
    );
    assert_eq!(
        list(&env, Some(AssigneeInput::Unassigned), none())
            .await
            .expect("none"),
        [w4]
    );
    let open_only = || WorkItemListInput {
        filter: pair("state", "open"),
        ..WorkItemListInput::default()
    };
    assert_eq!(
        list(&env, user(member), open_only()).await.expect("open"),
        [w1, w6]
    );
    let in_sprint = || WorkItemListInput {
        filter: pair("sprint", &s.to_string()),
        ..WorkItemListInput::default()
    };
    assert_eq!(
        list(&env, user(member), in_sprint()).await.expect("sprint"),
        [w1]
    );
    assert!(
        list(&env, user(owner), in_sprint())
            .await
            .expect("sprint")
            .is_empty(),
        "the owner has no Work Item in S1"
    );
    let first = env
        .services()
        .work_items()
        .list_work_items(
            &env.viewer.caller,
            PROJECT,
            &WorkItemListInput {
                filter: with_assignee(FilterInput::default(), user(member)),
                page: PageInput {
                    limit: Some("2".to_owned()),
                    ..PageInput::default()
                },
            },
        )
        .await
        .expect("first page");
    assert_eq!(
        first
            .page
            .items
            .iter()
            .map(|v| v.item.id.get())
            .collect::<Vec<_>>(),
        [w1, w2]
    );
    assert_eq!((first.page.total, first.page.offset), (3, 0));
    let second = env
        .services()
        .work_items()
        .list_work_items(
            &env.viewer.caller,
            PROJECT,
            &WorkItemListInput {
                filter: with_assignee(FilterInput::default(), user(member)),
                page: PageInput {
                    limit: Some("2".to_owned()),
                    offset: Some("2".to_owned()),
                    page: None,
                    order: None,
                },
            },
        )
        .await
        .expect("second page");
    assert_eq!(
        second
            .page
            .items
            .iter()
            .map(|v| v.item.id.get())
            .collect::<Vec<_>>(),
        [w6]
    );
    assert_eq!((second.page.total, second.page.offset), (3, 2));
    assert_no_filter_user(list(&env, user(35), none()).await, 35);
    assert_no_filter_user(list(&env, user(0), none()).await, 0);

    // The board read (FR-KBN-032): every column filtered; each card carries its assignee
    // (FR-KBN-033).
    let read = |assignee, sprint| board_read(&env, board, assignee, sprint);
    let columns = |view: &planner_business_contracts::dto::BoardView| {
        view.columns
            .iter()
            .map(|c| {
                c.cards
                    .items
                    .iter()
                    .map(|card| card.item.id.get())
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>()
    };
    let view = read(None, None).await.expect("board");
    assert_eq!(columns(&view), [vec![w1, w4, w5], vec![w3, w6], vec![w2]]);
    let view = read(user(member), None).await.expect("board by member");
    assert_eq!(columns(&view), [vec![w1], vec![w6], vec![w2]]);
    for card in view.columns.iter().flat_map(|c| &c.cards.items) {
        assert_eq!(card.assignee, Some(user_ref(member, "Mario Member")));
    }
    let view = read(Some(AssigneeInput::Unassigned), None)
        .await
        .expect("unassigned");
    assert_eq!(columns(&view), [vec![w4], vec![], vec![]]);
    assert_eq!(view.columns[0].cards.items[0].assignee, None);
    let view = read(user(former), None).await.expect("former");
    assert_eq!(columns(&view), [vec![w5], vec![], vec![]]);
    assert_eq!(
        view.columns[0].cards.items[0].assignee,
        Some(user_ref(former, "Fred Former"))
    );
    let view = read(user(member), Some(s))
        .await
        .expect("member and sprint");
    assert_eq!(columns(&view), [vec![w1], vec![], vec![]]);
    assert_no_filter_user(read(user(35), None).await, 35);

    // A card page under the filter, with pagination over the filtered cards.
    let page = |offset: &str| {
        card_page(
            &env,
            (board, open),
            CardPageInput {
                filter: with_assignee(FilterInput::default(), Some(AssigneeInput::User(former))),
                offset: Some(offset.to_owned()),
                limit: Some("1".to_owned()),
            },
        )
    };
    let first = page("0").await.expect("card page");
    assert_eq!(
        first
            .items
            .iter()
            .map(|c| c.item.id.get())
            .collect::<Vec<_>>(),
        [w5]
    );
    assert_eq!(
        first.items[0].assignee,
        Some(user_ref(former, "Fred Former"))
    );
    assert_eq!(first.total, 1, "the filtered cards only");
    // At the end of the filtered cards: no card and the true total (FR-PLT-025).
    let rest = page("1").await.expect("next card page");
    assert!(rest.items.is_empty(), "one card of the former member");
    assert_eq!(rest.total, 1);
    let closed_page = card_page(
        &env,
        (board, closed),
        CardPageInput {
            filter: with_assignee(FilterInput::default(), Some(AssigneeInput::User(member))),
            ..CardPageInput::default()
        },
    )
    .await
    .expect("closed page");
    assert_eq!(
        closed_page
            .items
            .iter()
            .map(|c| c.item.id.get())
            .collect::<Vec<_>>(),
        [w2]
    );
    assert_no_filter_user(
        card_page(
            &env,
            (board, open),
            CardPageInput {
                filter: with_assignee(FilterInput::default(), Some(AssigneeInput::User(35))),
                ..CardPageInput::default()
            },
        )
        .await,
        35,
    );

    // Over HTTP (W20): id, e-mail, no_assignee, and the refusals.
    let viewer = env.token(env.viewer.id).await;
    let get = |path: String| get(&env, &viewer, path);
    let (status, body) = get(api(&format!("workitems?assignee={member}"))).await;
    assert_eq!((status, page_ids(&body)), (200, vec![w1, w2, w6]), "{body}");
    assert_eq!(
        body["items"][0]["assignee"],
        json!({"id": member, "display": "Mario Member"})
    );
    let (status, body) = get(api("workitems?assignee=MEMBER-1%40example.test&state=open")).await;
    assert_eq!((status, page_ids(&body)), (200, vec![w1, w6]), "{body}");
    let (status, body) = get(api("workitems?no_assignee=true")).await;
    assert_eq!((status, page_ids(&body)), (200, vec![w4]), "{body}");
    let (status, body) = get(api("workitems?no_assignee=false")).await;
    assert_eq!(
        (status, page_ids(&body)),
        (200, vec![w1, w2, w3, w4, w5, w6]),
        "{body}"
    );
    let (status, body) = get(api(&format!("workitems?assignee={former}&limit=1"))).await;
    assert_eq!((status, page_ids(&body)), (200, vec![w5]), "{body}");
    let (status, body) = get(api("workitems?assignee=35")).await;
    assert_eq!(
        (status, body["code"].as_str()),
        (404, Some("NOT_FOUND")),
        "{body}"
    );
    assert_eq!(body["requirement"], "FR-VIEW-045", "{body}");
    assert_eq!(
        body["filter_value"],
        json!({"field": "assignee", "value": "35"}),
        "{body}"
    );
    let (status, body) = get(api("workitems?assignee=nobody%40example.com")).await;
    assert_eq!(
        (status, body["requirement"].as_str()),
        (404, Some("FR-CLI-019")),
        "{body}"
    );
    // W21 (web-api.md Work Item filter, Refusals, Deprecated aliases): field errors of the
    // business layer, no longer `INVALID_REQUEST`; digits beyond 32 bits designate no user.
    for (query, field, code) in [
        (
            format!("assignee={member}&no_assignee=true"),
            "assignee",
            "SINGLE_VALUE",
        ),
        ("no_assignee=yes".to_owned(), "no_assignee", "MALFORMED"),
        (
            format!("assignee={member}&assignee={owner}"),
            "assignee",
            "SINGLE_VALUE",
        ),
    ] {
        let (status, body) = get(api(&format!("workitems?{query}"))).await;
        assert_eq!(
            (status, body["code"].as_str()),
            (400, Some("VALIDATION_FAILED")),
            "{query}: {body}"
        );
        assert_eq!(
            (
                body["errors"][0]["field"].as_str(),
                body["errors"][0]["code"].as_str()
            ),
            (Some(field), Some(code)),
            "{query}: {body}"
        );
    }
    let (status, body) = get(api("workitems?assignee=4294967296")).await;
    assert_eq!(
        (status, body["requirement"].as_str()),
        (404, Some("FR-VIEW-045")),
        "{body}"
    );
    let (status, body) = get(api("workitems?assignee=")).await;
    assert_eq!(
        (status, body["code"].as_str()),
        (400, Some("VALIDATION_FAILED")),
        "{body}"
    );
    assert_eq!(body["errors"][0]["field"], "assignee", "{body}");
    assert_eq!(body["errors"][0]["code"], "MALFORMED", "{body}");

    let board_ids = |body: &Value| {
        body["columns"]
            .as_array()
            .unwrap_or_else(|| panic!("not a board: {body}"))
            .iter()
            .map(|c| page_ids(&c["cards"]))
            .collect::<Vec<_>>()
    };
    let (status, body) = get(api(&format!("boards/{board}?assignee={member}"))).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(board_ids(&body), [vec![w1], vec![w6], vec![w2]]);
    assert_eq!(
        body["columns"][1]["cards"]["items"][0]["assignee"],
        json!({"id": member, "display": "Mario Member"})
    );
    let (status, body) = get(api(&format!("boards/{board}?no_assignee=true"))).await;
    assert_eq!(
        (status, board_ids(&body)),
        (200, vec![vec![w4], vec![], vec![]]),
        "{body}"
    );
    let (status, body) = get(api(&format!(
        "boards/{board}?assignee=FORMER-1%40example.test"
    )))
    .await;
    assert_eq!(
        (status, board_ids(&body)),
        (200, vec![vec![w5], vec![], vec![]]),
        "{body}"
    );
    let (status, body) = get(api(&format!("boards/{board}?assignee=35"))).await;
    assert_eq!(
        (status, body["requirement"].as_str()),
        (404, Some("FR-VIEW-045")),
        "{body}"
    );
    assert_eq!(body["filter_value"]["value"], "35", "{body}");
    let (status, body) = get(api(&format!(
        "boards/{board}/columns/{open}/cards?assignee={member}&limit=1"
    )))
    .await;
    assert_eq!((status, page_ids(&body)), (200, vec![w1]), "{body}");
    for path in [
        format!("boards/{board}?assignee={member}&no_assignee=true"),
        format!("boards/{board}?no_assignee=yes"),
        format!("boards/{board}/columns/{open}/cards?assignee={member}&no_assignee=true"),
    ] {
        let (status, body) = get(api(&path)).await;
        assert_eq!(
            (status, body["code"].as_str()),
            (400, Some("VALIDATION_FAILED")),
            "{path}: {body}"
        );
    }
    // The Gantt read takes no filter (W21): `assignee` is an unknown parameter.
    for path in [format!("gantt?assignee={member}")] {
        let (status, body) = get(api(&path)).await;
        assert_eq!(
            (status, body["code"].as_str()),
            (400, Some("INVALID_REQUEST")),
            "{path}: {body}"
        );
    }
    env.stop().await;
}

// ---------------------------------------------------------------------------------------------
// The member list carries the e-mail
// ---------------------------------------------------------------------------------------------

/// FR-ACC-027: every role and an administrator session list the members with their `email`
/// (`null` when absent) and role; a deactivated user is absent; a user without a role is
/// refused 403.
#[tokio::test(flavor = "multi_thread")]
async fn fr_acc_027_the_member_list_carries_the_email_for_every_role() {
    let env = Env::start().await;
    let mut silent = NewUser::new("silent-1");
    silent.email = None;
    let silent = env.server.insert_user(&silent).await;
    env.add_member(silent, "member").await;
    let gone = env.server.insert_user(&NewUser::new("gone-3")).await;
    env.add_member(gone, "viewer").await;
    env.services()
        .identity()
        .deactivate_user(&env.admin.caller, gone)
        .await
        .expect("deactivate");
    let want = {
        let mut want = vec![
            (
                env.owner.id,
                Some("owner-1@example.test".to_owned()),
                Role::Owner,
            ),
            (
                env.member.id,
                Some("member-1@example.test".to_owned()),
                Role::Member,
            ),
            (
                env.viewer.id,
                Some("viewer-1@example.test".to_owned()),
                Role::Viewer,
            ),
            (silent, None, Role::Member),
        ];
        want.sort_by_key(|m| m.0);
        want
    };
    for caller in [
        &env.owner.caller,
        &env.member.caller,
        &env.viewer.caller,
        &env.admin.caller,
    ] {
        let page = env
            .services()
            .access()
            .list_members(caller, PROJECT, &PageInput::default())
            .await
            .expect("list members");
        let mut got: Vec<_> = page
            .items
            .iter()
            .map(|m| (m.user.id.get(), m.email.clone(), m.role))
            .collect();
        got.sort_by_key(|m| m.0);
        assert_eq!(got, want);
    }
    // Over HTTP, as a viewer: `email` present on every item, null without one.
    let viewer = env.token(env.viewer.id).await;
    let (status, body) = http(&env, Method::GET, &api("members"), &viewer, None).await;
    assert_eq!(status, 200, "{body}");
    for item in body["items"].as_array().expect("items") {
        assert!(
            item.as_object().is_some_and(|o| o.contains_key("email")),
            "{item}"
        );
        let id = item["user"]["id"].as_u64().expect("id");
        let email = want
            .iter()
            .find(|m| u64::from(m.0) == id)
            .map(|m| m.1.clone())
            .expect("a listed member");
        assert_eq!(item["email"], json!(email), "{item}");
    }
    let outsider = env.server.insert_user(&NewUser::new("outsider-2")).await;
    let outsider = env.token(outsider).await;
    let (status, body) = http(&env, Method::GET, &api("members"), &outsider, None).await;
    assert_eq!(
        (status, body["code"].as_str()),
        (403, Some("FORBIDDEN")),
        "{body}"
    );
    env.stop().await;
}
