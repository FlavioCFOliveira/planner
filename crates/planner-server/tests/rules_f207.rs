//! Rule tests of rmp #206 / #207 through the real server (testing.md › Integration tests): the
//! Work Item list filters (FR-VIEW-028…033), bulk assignment (FR-SPR-025…029, FR-REL-022…026),
//! the card move result and inferred source and the board list (FR-KBN-027…030), millisecond
//! date-times (FR-PLT-009, FR-WI-026, FR-AUD-020) and audit change details (FR-AUD-017…021),
//! with their concurrency cases (L8, L9; data-integrity-and-concurrency.md, Other composite
//! operations).
//!
//! Interface cases go over HTTP with a token (`/api/v1`); rule cases call the built services.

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

use planner_testkit::clock::now_ms;
use std::time::{Duration, Instant};

use planner_business_contracts::dto::{
    BulkAssignmentInput, BulkEditResult, CardMoveInput, NewBoardInput, NewCommentInput,
    NewReleaseInput, NewSprintInput, NewTagInput, PageInput, TagPatch, WorkItemListInput,
    WorkItemPatch,
};
use planner_business_contracts::error::{BusinessError, Code, FieldCode};
use planner_business_contracts::services::audit::IAuditService;
use planner_business_contracts::services::boards::IBoardService;
use planner_business_contracts::services::comments::ICommentService;
use planner_business_contracts::services::registry::IServices;
use planner_business_contracts::services::releases::IReleaseService;
use planner_business_contracts::services::sprints::ISprintService;
use planner_business_contracts::services::tags::ITagService;
use planner_business_contracts::services::work_items::IWorkItemService;
use planner_domain::entities::{AuditChange, AuditValue, ChangeDetail};
use planner_domain::enums::{AuditAction, BoardColumnKind, ProjectAuditEntity};
use planner_domain::ids::SprintId;
use reqwest::Method;
use rules_support::{Env, PROJECT, assert_code, assert_problem, json, new_wi, today};
use serde_json::json;

// ---------------------------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------------------------

/// One project audit entry with its changes.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Logged {
    action: AuditAction,
    entity: ProjectAuditEntity,
    entityid: u32,
    createddt: planner_domain::time::UtcDateTimeMs,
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
            createddt: v.entry.createddt(),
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

fn values(field: &'static str, before: AuditValue, after: AuditValue) -> AuditChange {
    AuditChange::values(field, before, after)
}

fn ids(raw: &[u32]) -> AuditValue {
    AuditValue::Ids(raw.to_vec())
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

async fn tag(env: &Env, name: &str, value: Option<&str>, color: Option<&str>) -> u16 {
    env.services()
        .tags()
        .create_tag(
            &env.member.caller,
            PROJECT,
            &NewTagInput {
                name: Some(name.to_owned()),
                value: value.map(str::to_owned),
                color: color.map(str::to_owned),
                ..NewTagInput::default()
            },
        )
        .await
        .expect("tag")
        .id
        .get()
}

async fn wi_titled(env: &Env, kind: &str, title: &str, sprint: Option<u16>) -> u32 {
    let mut input = new_wi(kind, None);
    input.title = Some(title.to_owned());
    input.sprint = sprint.map(|id| id.to_string());
    env.create(&env.member.caller, &input)
        .await
        .unwrap_or_else(|e| panic!("create {kind}: {e}"))
}

async fn apply(env: &Env, wi: u32, tag: u16) {
    env.services()
        .work_items()
        .apply_tag(&env.member.caller, PROJECT, wi, &tag.to_string())
        .await
        .expect("apply tag");
}

fn bulk(wiids: &[u32]) -> BulkAssignmentInput {
    BulkAssignmentInput {
        wiids: Some(wiids.iter().map(ToString::to_string).collect()),
    }
}

/// The Work Items that a bulk assignment refused, with the code of each.
fn refused(result: &BulkEditResult) -> Vec<(u32, Code)> {
    result
        .refused
        .iter()
        .map(|r| (r.item.wiid, r.error.code()))
        .collect()
}

/// The Work Items that a bulk assignment changed.
fn changed(result: &BulkEditResult) -> Vec<u32> {
    result.changed.iter().map(|item| item.id.get()).collect()
}

/// The Work Items that a bulk assignment accepted and left unchanged.
fn unchanged(result: &BulkEditResult) -> Vec<u32> {
    result.unchanged.iter().map(|id| id.get()).collect()
}

/// The filter of the query pairs `pairs` (web-api.md W21).
fn pairs(pairs: &[(&str, &str)]) -> planner_business_contracts::dto::FilterInput {
    planner_business_contracts::dto::FilterInput {
        pairs: pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect(),
    }
}

async fn list(env: &Env, input: WorkItemListInput) -> Result<Vec<u32>, BusinessError> {
    env.services()
        .work_items()
        .list_work_items(&env.viewer.caller, PROJECT, &input)
        .await
        .map(|view| view.page.items.iter().map(|w| w.item.id.get()).collect())
}

/// Waits until a transaction of the server waits for a row lock (`Innodb_row_lock_current_waits`),
/// 10 s at most. Not read from `information_schema.INNODB_TRX`: the engine serves that table from a
/// cache it renews only after 100 ms without a read, so a poll this frequent that starts before
/// the wait never sees it.
async fn wait_for_lock_wait(env: &Env) {
    let mut root = env.server.root().await;
    let deadline = Instant::now() + Duration::from_secs(10);
    while root
        .count(
            "SELECT CAST(VARIABLE_VALUE AS SIGNED) FROM information_schema.GLOBAL_STATUS \
             WHERE VARIABLE_NAME = 'INNODB_ROW_LOCK_CURRENT_WAITS'",
        )
        .await
        == 0
    {
        assert!(Instant::now() < deadline, "no transaction waits for a lock");
        tokio::task::yield_now().await;
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    root.close().await;
}

// ---------------------------------------------------------------------------------------------
// Work Item list filters (FR-VIEW-028…033)
// ---------------------------------------------------------------------------------------------

/// FR-VIEW-036, FR-VIEW-037, FR-VIEW-041, FR-VIEW-042 (superseding FR-VIEW-030…033): the
/// tokens combine with AND, a value given twice counts once, `search` of spaces is absent, and
/// a bad value, a repeated single value and an unknown key are refused with their field codes.
#[tokio::test]
async fn fr_view_036_042_filters_combine_and_refuse_their_bad_values() {
    let env = Env::start().await;
    let s1 = sprint(&env, "S1").await;
    let s2 = sprint(&env, "S2").await;
    let t7 = wi_titled(&env, "task", "Reset email", Some(s1)).await;
    let t8 = wi_titled(&env, "task", "Reset email", Some(s1)).await;
    let d9 = wi_titled(&env, "defect", "Reset email", Some(s1)).await;
    let t10 = wi_titled(&env, "task", "Reset email", Some(s2)).await;
    env.close(t8).await.expect("close");
    assert_eq!(
        list(
            &env,
            WorkItemListInput {
                filter: pairs(&[
                    ("sprint", &s1.to_string()),
                    ("kind", "task"),
                    ("search", "reset"),
                    ("state", "open"),
                ]),
                ..WorkItemListInput::default()
            }
        )
        .await
        .expect("list"),
        [t7]
    );
    assert_eq!(
        list(
            &env,
            WorkItemListInput {
                filter: pairs(&[("kind", "defect"), ("kind", "defect")]),
                ..WorkItemListInput::default()
            }
        )
        .await
        .expect("list"),
        [d9],
        "a kind given twice counts once"
    );
    assert_eq!(
        list(
            &env,
            WorkItemListInput {
                filter: pairs(&[("state", "closed")]),
                ..WorkItemListInput::default()
            }
        )
        .await
        .expect("list"),
        [t8]
    );
    let everything = list(&env, WorkItemListInput::default())
        .await
        .expect("list");
    assert_eq!(
        list(
            &env,
            WorkItemListInput {
                filter: pairs(&[("search", " \t ")]),
                ..WorkItemListInput::default()
            }
        )
        .await
        .expect("list"),
        everything,
        "a title of spaces only applies no filter"
    );
    assert!(everything.contains(&t10));

    // Refusals over HTTP: `kind=story` names the value; `state=all`; a repeated single value.
    let token = env.token(env.viewer.id).await;
    let client = env.server.client();
    let path = format!("/api/v1/projects/{PROJECT}/workitems");
    let (status, body) = json(
        client
            .api(Method::GET, &format!("{path}?kind=task&kind=story"), &token)
            .send()
            .await
            .expect("send"),
    )
    .await;
    assert_problem(status, &body, 400, "VALIDATION_FAILED");
    assert_eq!(
        body["errors"],
        // FR-VIEW-036 (superseding FR-VIEW-030, deprecated 2026-12-10).
        json!([{"field": "kind", "code": "MALFORMED", "requirement": "FR-VIEW-036", "value": "story"}])
    );
    let (status, body) = json(
        client
            .api(Method::GET, &format!("{path}?state=all"), &token)
            .send()
            .await
            .expect("send"),
    )
    .await;
    assert_problem(status, &body, 400, "VALIDATION_FAILED");
    assert_eq!(body["errors"][0]["requirement"], "FR-VIEW-036", "{body}");
    let (status, body) = json(
        client
            .api(
                Method::GET,
                &format!("{path}?state=open&state=closed"),
                &token,
            )
            .send()
            .await
            .expect("send"),
    )
    .await;
    // W21: a repeated single-valued key is the business layer's `SINGLE_VALUE` (FR-VIEW-042);
    // `title` is no longer a key (`UNKNOWN_FIELD`, FR-VIEW-036).
    assert_problem(status, &body, 400, "VALIDATION_FAILED");
    assert_eq!(
        body["errors"],
        json!([{"field": "state", "code": "SINGLE_VALUE", "requirement": "FR-VIEW-042"}])
    );
    let (status, body) = json(
        client
            .api(Method::GET, &format!("{path}?title=a"), &token)
            .send()
            .await
            .expect("send"),
    )
    .await;
    assert_problem(status, &body, 400, "VALIDATION_FAILED");
    assert_eq!(
        body["errors"],
        json!([{"field": "title", "code": "UNKNOWN_FIELD", "requirement": "FR-VIEW-036"}])
    );
    let (status, body) = json(
        client
            .api(
                Method::GET,
                &format!("{path}?kind=defect&kind=task&state=open"),
                &token,
            )
            .send()
            .await
            .expect("send"),
    )
    .await;
    assert_eq!(status.as_u16(), 200, "{body}");
    let got: Vec<u64> = body["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|w| w["id"].as_u64().expect("id"))
        .collect();
    assert_eq!(got, [u64::from(t7), u64::from(d9), u64::from(t10)]);
    env.stop().await;
}

// ---------------------------------------------------------------------------------------------
// Bulk assignment (FR-SPR-025…029, FR-REL-022…026)
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn fr_spr_025_029_bulk_assignment_does_what_it_can_and_reports_each_refusal() {
    let env = Env::start().await;
    let sprints = env.services().sprints();
    let s1 = sprint(&env, "S1").await;
    let s2 = sprint(&env, "S2").await;
    sprints
        .activate_sprint(&env.member.caller, PROJECT, s2)
        .await
        .expect("activate S2");
    // Acceptance: open Task #4, closed Defect #5, User Story #6 in planned S1 → all in S2.
    let t4 = env.wi("task", None).await;
    let d5 = env.wi("defect", None).await;
    env.close(d5).await.expect("close");
    let u6 = wi_titled(&env, "userstory", "US", Some(s1)).await;
    let since = log(&env).await.len();
    let done = sprints
        .assign(&env.member.caller, PROJECT, s2, &bulk(&[t4, d5, u6]))
        .await
        .expect("assign");
    assert_eq!(changed(&done), [t4, d5, u6]);
    assert_eq!((unchanged(&done), refused(&done)), (vec![], vec![]));
    let entries = log_after(&env, since).await;
    assert_eq!(
        entries
            .iter()
            .map(|e| (e.action, e.entityid, e.changes.clone()))
            .collect::<Vec<_>>(),
        [
            (
                AuditAction::Modify,
                t4,
                Some(vec![values(
                    "sprint",
                    AuditValue::Absent,
                    AuditValue::Id(s2.into())
                )])
            ),
            (
                AuditAction::Modify,
                d5,
                Some(vec![values(
                    "sprint",
                    AuditValue::Absent,
                    AuditValue::Id(s2.into())
                )])
            ),
            (
                AuditAction::Modify,
                u6,
                Some(vec![values(
                    "sprint",
                    AuditValue::Id(s1.into()),
                    AuditValue::Id(s2.into())
                )])
            ),
        ]
    );
    // Each Work Item has its own transaction, and so its own instant (FR-VIEW-099).
    assert!(entries.windows(2).all(|w| w[0].createddt <= w[1].createddt));

    // An item already in the target is accepted unchanged and absent from the audit.
    let since = log(&env).await.len();
    let again = sprints
        .assign(&env.member.caller, PROJECT, s2, &bulk(&[t4]))
        .await
        .expect("again");
    assert_eq!((changed(&again), unchanged(&again)), (vec![], vec![t4]));
    assert_eq!(log_after(&env, since).await, []);

    // FR-SPR-027: each Work Item refused is reported, and does not prevent the others.
    let feature = env.wi("feature", None).await;
    let fresh = env.wi("task", None).await;
    let since = log(&env).await.len();
    let done = sprints
        .assign(
            &env.member.caller,
            PROJECT,
            s2,
            &bulk(&[feature, fresh, 999_999, t4]),
        )
        .await
        .expect("what it can");
    assert_eq!((changed(&done), unchanged(&done)), (vec![fresh], vec![t4]));
    assert_eq!(
        refused(&done),
        [
            (feature, Code::SprKindNotAllowed),
            (999_999, Code::NotFound)
        ],
        "in request order"
    );
    let entries = log_after(&env, since).await;
    assert_eq!(
        entries.iter().map(|e| e.entityid).collect::<Vec<_>>(),
        [fresh],
        "FR-SPR-028: one entry per Work Item changed"
    );

    // FR-SPR-026: out of S2: one with no Sprint is accepted unchanged, one in another Sprint is
    // refused on its own and stays there.
    let free = env.wi("task", None).await;
    let elsewhere = wi_titled(&env, "task", "in S1", Some(s1)).await;
    let done = sprints
        .unassign(
            &env.member.caller,
            PROJECT,
            s2,
            &bulk(&[t4, free, elsewhere, d5, fresh]),
        )
        .await
        .expect("unassign");
    assert_eq!(changed(&done), [t4, d5, fresh]);
    assert_eq!(unchanged(&done), [free]);
    assert_eq!(refused(&done), [(elsewhere, Code::SprNotAssigned)]);
    let refusal = &done.refused[0].error;
    assert_eq!(refusal.requirement(), Some("FR-SPR-026"));
    assert!(refusal.detail().contains(&format!("Sprint {s2}")));
    assert_eq!(env.get(t4).await.item.sprint(), None);
    assert_eq!(
        env.get(elsewhere).await.item.sprint().map(SprintId::get),
        Some(s1)
    );

    // FR-SPR-027: what refuses the whole operation, with nothing changed: no Work Item, one named
    // twice, more than 100, a Sprint that does not exist, no permission.
    let since = log(&env).await.len();
    let too_many: Vec<u32> = (1..=101).collect();
    for (named, code) in [
        (&[][..], FieldCode::Required),
        (&[t4, d5, t4], FieldCode::Repeated),
        (&too_many, FieldCode::LimitExceeded),
    ] {
        for assign in [true, false] {
            let named = bulk(named);
            let result = if assign {
                let result = sprints.assign(&env.member.caller, PROJECT, s2, &named);
                result.await
            } else {
                let result = sprints.unassign(&env.member.caller, PROJECT, s2, &named);
                result.await
            };
            rules_support::assert_field(result, "wiids", code);
        }
    }
    for assign in [true, false] {
        let named = bulk(&[t4]);
        let (missing, forbidden) = if assign {
            (
                sprints
                    .assign(&env.member.caller, PROJECT, 9_999, &named)
                    .await,
                sprints
                    .assign(&env.viewer.caller, PROJECT, s2, &named)
                    .await,
            )
        } else {
            (
                sprints
                    .unassign(&env.member.caller, PROJECT, 9_999, &named)
                    .await,
                sprints
                    .unassign(&env.viewer.caller, PROJECT, s2, &named)
                    .await,
            )
        };
        assert_code(missing, Code::NotFound);
        assert_code(forbidden, Code::Forbidden);
    }
    assert_eq!(log_after(&env, since).await, []);

    // Frozen: an assignment to a closed Sprint is refused on its own, and one already in it is
    // accepted unchanged.
    let late = env.wi("task", None).await;
    env.close(late).await.expect("close");
    env.close(u6).await.expect("close the story still in S2");
    sprints
        .close_sprint(&env.member.caller, PROJECT, s2)
        .await
        .expect("close S2: its items are closed or unassigned");
    // Precedence (OQ-235): a Feature named for the closed Sprint reports its kind, not the freeze.
    let done = sprints
        .assign(&env.member.caller, PROJECT, s2, &bulk(&[late, u6, feature]))
        .await
        .expect("assign to a closed Sprint");
    assert_eq!((changed(&done), unchanged(&done)), (vec![], vec![u6]));
    assert_eq!(
        refused(&done),
        [
            (late, Code::SprAssignmentFrozen),
            (feature, Code::SprKindNotAllowed)
        ]
    );
    let done = sprints
        .assign(&env.member.caller, PROJECT, s1, &bulk(&[u6]))
        .await
        .expect("assign out of a closed Sprint");
    assert_eq!(
        refused(&done),
        [(u6, Code::SprAssignmentFrozen)],
        "its current Sprint is closed"
    );
    env.stop().await;
}

#[tokio::test]
async fn fr_rel_022_026_bulk_release_assignment_over_http() {
    let env = Env::start().await;
    let r1 = release(&env, "1.1.0").await;
    let r0 = release(&env, "0.9.0").await;
    let f2 = env.wi("feature", None).await;
    let t3 = env.wi("task", None).await;
    env.close(t3).await.expect("close");
    let i6 = env.wi("issue", None).await;
    let t7 = env.wi("task", None).await;
    env.patch(
        t7,
        &WorkItemPatch {
            release: Some(Some(r0.to_string())),
            ..WorkItemPatch::default()
        },
    )
    .await
    .expect("t7 in 0.9.0");
    env.close(t7).await.expect("close t7");
    env.services()
        .releases()
        .release_release(
            &env.member.caller,
            PROJECT,
            r0,
            &planner_business_contracts::dto::ReleaseInput {
                releaseddt: Some(today()),
            },
        )
        .await
        .expect("release 0.9.0");
    let token = env.token(env.member.id).await;
    let client = env.server.client();
    let post = |path: String, body: serde_json::Value| {
        let client = client.clone();
        let token = token.clone();
        async move {
            json(
                client
                    .api(Method::POST, &path, &token)
                    .json(&body)
                    .send()
                    .await
                    .expect("send"),
            )
            .await
        }
    };
    let assign = format!("/api/v1/projects/{PROJECT}/releases/{r1}/assign");
    let (status, body) = post(assign.clone(), json!({"wiids": [t3, i6, t7]})).await;
    // FR-REL-024: the others are assigned all the same.
    assert_eq!(status.as_u16(), 200, "{body}");
    assert_eq!(body["outcome"], "some");
    assert_eq!(body["changed"], json!([t3]));
    let mut refused = body["refused"].clone();
    for entry in refused.as_array_mut().expect("refused") {
        let entry = entry.as_object_mut().expect("an entry");
        assert!(entry.remove("detail").is_some_and(|text| text.is_string()));
    }
    assert_eq!(
        refused,
        json!([
            {"id": i6, "code": "REL_KIND_NOT_ALLOWED", "requirement": "FR-REL-007"},
            // t7 would leave the released 0.9.0, which the entry names (FR-REL-015).
            {"id": t7, "code": "REL_ASSIGNMENT_FROZEN", "requirement": "FR-REL-015", "released_release": r0}
        ])
    );
    // Precedence: an Issue named for the released Release reports the kind, not the freeze.
    let (status, body) = post(
        format!("/api/v1/projects/{PROJECT}/releases/{r0}/assign"),
        json!({"wiids": [i6]}),
    )
    .await;
    assert_eq!(status.as_u16(), 200, "{body}");
    assert_eq!(body["outcome"], "none");
    assert_eq!(body["refused"][0]["code"], "REL_KIND_NOT_ALLOWED");
    let (status, body) = post(assign.clone(), json!({"wiids": [f2, t3]})).await;
    assert_eq!(status.as_u16(), 200, "{body}");
    assert_eq!(
        body,
        json!({
            "outcome": "all", "changed": [f2], "unchanged": [t3], "replaced_tags": [], "refused": [],
        })
    );
    let (status, body) = post(assign, json!({})).await;
    assert_problem(status, &body, 400, "VALIDATION_FAILED");
    assert_eq!(
        body["errors"],
        json!([{"field": "wiids", "code": "REQUIRED", "requirement": "FR-VIEW-102"}])
    );
    let (status, body) = post(
        format!("/api/v1/projects/{PROJECT}/releases/{r1}/unassign"),
        json!({"wiids": [f2, t3]}),
    )
    .await;
    assert_eq!(status.as_u16(), 200, "{body}");
    assert_eq!(body["changed"], json!([f2, t3]));
    env.stop().await;
}

// ---------------------------------------------------------------------------------------------
// Card move result, inferred source, board list (FR-KBN-027…030, FR-AUD-021)
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn fr_kbn_027_030_move_result_inferred_source_and_board_list() {
    let env = Env::start().await;
    let doing = tag(&env, "status", Some("doing"), Some("#1e90ff")).await;
    let review = tag(&env, "review", None, None).await;
    let board = env
        .services()
        .boards()
        .create_board(
            &env.owner.caller,
            PROJECT,
            &NewBoardInput {
                name: Some("Delivery".into()),
                tags: vec![doing.to_string(), review.to_string()],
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
    let doing_col = column(BoardColumnKind::Tag(planner_domain::ids::TagId::new(doing)));
    let review_col = column(BoardColumnKind::Tag(planner_domain::ids::TagId::new(
        review,
    )));
    // FR-KBN-027: the list carries the whole tag of each tag column, `null` for the others; W22:
    // each column's WIP state (FR-KBN-037).
    let token = env.token(env.member.id).await;
    let client = env.server.client();
    let (status, body) = json(
        client
            .api(
                Method::GET,
                &format!("/api/v1/projects/{PROJECT}/boards"),
                &token,
            )
            .send()
            .await
            .expect("send"),
    )
    .await;
    assert_eq!(status.as_u16(), 200, "{body}");
    assert_eq!(
        body["items"][0]["columns"],
        json!([
            {"id": open, "kind": "open", "tag": null, "wip_limit": null, "wip_exceeded": false},
            {"id": doing_col, "kind": "tag", "tag": {"id": doing, "name": "status", "value": "doing", "color": "#1E90FF", "desc": null}, "wip_limit": null, "wip_exceeded": false},
            {"id": review_col, "kind": "tag", "tag": {"id": review, "name": "review", "value": null, "color": null, "desc": null}, "wip_limit": null, "wip_exceeded": false},
            {"id": closed, "kind": "closed", "tag": null, "wip_limit": null, "wip_exceeded": false}
        ])
    );

    // FR-KBN-029: without `from`, the column the card is in; FR-KBN-028: the 200 body equals a
    // following read; FR-AUD-021: tags and board column in the entry.
    let w3 = env.wi("task", None).await;
    apply(&env, w3, doing).await;
    let since = log(&env).await.len();
    let moves_path = format!("/api/v1/projects/{PROJECT}/boards/{}/moves", board.id.get());
    let (status, moved) = json(
        client
            .api(Method::POST, &moves_path, &token)
            .json(&json!({"wiid": w3, "to": review_col}))
            .send()
            .await
            .expect("send"),
    )
    .await;
    assert_eq!(status.as_u16(), 200, "{moved}");
    let (_, read) = json(
        client
            .api(
                Method::GET,
                &format!("/api/v1/projects/{PROJECT}/workitems/{w3}"),
                &token,
            )
            .send()
            .await
            .expect("send"),
    )
    .await;
    assert_eq!(moved, read);
    let entries = log_after(&env, since).await;
    assert_eq!(entries.len(), 1);
    assert_eq!(
        entries[0].changes,
        Some(vec![
            values("tags", ids(&[doing.into()]), ids(&[review.into()])),
            AuditChange::board_column(
                board.id,
                planner_domain::ids::BoardColumnId::new(doing_col),
                planner_domain::ids::BoardColumnId::new(review_col)
            ),
        ])
    );
    // From `open` (no column tag) and back from `closed` (reopen), source inferred.
    let w4 = env.wi("task", None).await;
    let moved = env
        .services()
        .boards()
        .move_card(
            &env.member.caller,
            PROJECT,
            board.id.get(),
            &CardMoveInput {
                wiid: Some(w4.to_string()),
                to: Some(closed.to_string()),
                ..CardMoveInput::default()
            },
        )
        .await
        .expect("open → closed");
    assert!(moved.item.closeddt().is_some(), "closed by the move");
    let since = log(&env).await.len();
    let moved = env
        .services()
        .boards()
        .move_card(
            &env.member.caller,
            PROJECT,
            board.id.get(),
            &CardMoveInput {
                wiid: Some(w4.to_string()),
                to: Some(open.to_string()),
                ..CardMoveInput::default()
            },
        )
        .await
        .expect("closed → open");
    assert!(moved.item.closeddt().is_none(), "reopened");
    let entry = &log_after(&env, since).await[0];
    let changes = entry.changes.as_ref().expect("changes");
    assert_eq!(changes[0].field(), "closeddt");
    assert!(matches!(
        changes[0].detail(),
        ChangeDetail::Values {
            after: AuditValue::Absent,
            ..
        }
    ));
    assert_eq!(changes[1].field(), "board_column");
    // FR-KBN-030: a card in two tag columns is ambiguous, nothing changes.
    let w5 = env.wi("task", None).await;
    apply(&env, w5, doing).await;
    apply(&env, w5, review).await;
    let since = log(&env).await.len();
    let (status, body) = json(
        client
            .api(Method::POST, &moves_path, &token)
            .json(&json!({"wiid": w5, "to": closed}))
            .send()
            .await
            .expect("send"),
    )
    .await;
    assert_problem(status, &body, 409, "KBN_SOURCE_AMBIGUOUS");
    assert_eq!(body["requirement"], "FR-KBN-030");
    let columns: Vec<u64> = body["columns"]
        .as_array()
        .expect("columns")
        .iter()
        .map(|c| c["id"].as_u64().expect("id"))
        .collect();
    assert_eq!(columns, [u64::from(doing_col), u64::from(review_col)]);
    assert_eq!(body["columns"][0]["tag"]["value"], "doing");
    assert_eq!(log_after(&env, since).await, []);
    assert!(env.get(w5).await.item.closeddt().is_none());
    // A no-op (source equal to target) returns the Work Item and writes no entry.
    let (status, body) = json(
        client
            .api(Method::POST, &moves_path, &token)
            .json(&json!({"wiid": w3, "to": review_col}))
            .send()
            .await
            .expect("send"),
    )
    .await;
    assert_eq!(status.as_u16(), 200, "{body}");
    assert_eq!(body["id"], w3);
    assert_eq!(log_after(&env, since).await, []);
    // KBN_CARD_NOT_ON_BOARD: BR-KBN-004 broken by hand.
    let mut root = env.server.root().await;
    root.execute(&format!(
        "DELETE FROM planner_{PROJECT}.board_cards WHERE work_item_id = {w3}"
    ))
    .await;
    root.close().await;
    let (status, body) = json(
        client
            .api(Method::POST, &moves_path, &token)
            .json(&json!({"wiid": w3, "to": open}))
            .send()
            .await
            .expect("send"),
    )
    .await;
    assert_problem(status, &body, 409, "KBN_CARD_NOT_ON_BOARD");
    env.stop().await;
}

// ---------------------------------------------------------------------------------------------
// Millisecond date-times (FR-PLT-009, FR-WI-026, FR-AUD-020)
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn fr_wi_026_starteddt_keeps_its_milliseconds_and_closes_keep_their_order() {
    let env = Env::start().await;
    let token = env.token(env.member.id).await;
    let client = env.server.client();
    let wi = env.wi("task", None).await;
    let path = format!("/api/v1/projects/{PROJECT}/workitems/{wi}");
    for (input, stored) in [
        ("2026-12-07T09:00:00.250Z", "2026-12-07T09:00:00.250Z"),
        ("2026-12-07T09:00:00.25Z", "2026-12-07T09:00:00.250Z"),
        ("2026-12-07T09:00:00Z", "2026-12-07T09:00:00.000Z"),
    ] {
        let (status, body) = json(
            client
                .api(Method::PATCH, &path, &token)
                .json(&json!({"starteddt": input}))
                .send()
                .await
                .expect("send"),
        )
        .await;
        assert_eq!(status.as_u16(), 200, "{body}");
        assert_eq!(body["starteddt"], stored, "{input}");
    }
    let (status, body) = json(
        client
            .api(Method::PATCH, &path, &token)
            .json(&json!({"starteddt": "2026-12-07T09:00:00.2501Z"}))
            .send()
            .await
            .expect("send"),
    )
    .await;
    assert_problem(status, &body, 400, "VALIDATION_FAILED");
    assert_eq!(
        body["errors"],
        json!([{"field": "starteddt", "code": "MALFORMED", "requirement": "FR-WI-026"}])
    );

    // TOQ-050: the value shown by a control of whole seconds, with the one it was opened with, says
    // the same through the WEBSITE and the WEB API: unchanged, with no entry in the audit log.
    let shown = "2026-12-07T09:00:00";
    for (path_of, stored) in [
        ("api", "2026-12-07T09:00:00.250Z"),
        ("web", "2026-12-07T09:00:00.750Z"),
    ] {
        env.patch(
            wi,
            &planner_business_contracts::dto::WorkItemPatch {
                starteddt: Some(Some(stored.to_owned())),
                ..Default::default()
            },
        )
        .await
        .expect("a start with milliseconds");
        let since = log(&env).await.len();
        let response = if path_of == "api" {
            client
                .api(Method::PATCH, &path, &token)
                .json(&json!({"starteddt": shown, "starteddt_stored": stored}))
                .send()
                .await
        } else {
            client
                .web_form(
                    Method::PATCH,
                    &format!("/projects/{PROJECT}/workitems/{wi}"),
                    &env.member.session,
                    &[("starteddt", shown), ("starteddt_stored", stored)],
                )
                .send()
                .await
        }
        .expect("send");
        assert_eq!(response.status().as_u16(), 200, "{path_of}");
        let start = env.get(wi).await.item.starteddt.expect("a start");
        assert_eq!(start.format(), stored, "{path_of}");
        assert_eq!(log(&env).await.len(), since, "{path_of}: nothing changed");
    }

    // A Task and its User Story closed one after the other, within one second: increasing
    // `closeddt` and audit `createddt`, in the W15 form.
    let story = env.wi("userstory", None).await;
    let task = env.wi("task", Some(story)).await;
    let since = log(&env).await.len();
    let task_closed = env.close(task).await.expect("close task");
    let story_closed = env.close(story).await.expect("close story");
    let (t, s) = (
        task_closed.item.closeddt().expect("task closeddt"),
        story_closed.item.closeddt().expect("story closeddt"),
    );
    assert!(s > t, "{s:?} after {t:?}");
    let entries = log_after(&env, since).await;
    assert!(entries[1].createddt > entries[0].createddt);
    assert_eq!(
        entries[0].createddt, t,
        "L5: the entry carries the close instant"
    );
    let (_, body) = json(
        client
            .api(
                Method::GET,
                &format!("/api/v1/projects/{PROJECT}/workitems/{story}"),
                &token,
            )
            .send()
            .await
            .expect("send"),
    )
    .await;
    let text = body["closeddt"].as_str().expect("closeddt");
    assert_eq!(text.len(), "2026-12-07T10:15:30.120Z".len(), "{text}");
    assert_eq!(text, s.format());
    let (_, audit) = json(
        client
            .api(
                Method::GET,
                &format!("/api/v1/projects/{PROJECT}/audit?order=desc&limit=1"),
                &token,
            )
            .send()
            .await
            .expect("send"),
    )
    .await;
    assert!(
        audit["items"][0]["createddt"]
            .as_str()
            .expect("createddt")
            .ends_with('Z')
    );
    assert_eq!(
        audit["items"][0]["createddt"]
            .as_str()
            .expect("createddt")
            .len(),
        24
    );

    // Comment `createddt` keeps whole seconds (FR-PLT-009 scope).
    let comment = env
        .services()
        .comments()
        .create_comment(
            &env.member.caller,
            PROJECT,
            wi,
            &NewCommentInput {
                kind: Some("NOTE".into()),
                text: Some("x".into()),
            },
        )
        .await
        .expect("comment");
    assert_eq!(comment.comment.createddt().get().nanosecond(), 0);
    env.stop().await;
}

#[tokio::test]
async fn l9_a_close_that_waited_for_its_childs_close_records_a_later_instant() {
    let env = Env::start().await;
    let story = env.wi("userstory", None).await;
    let task = env.wi("task", Some(story)).await;
    // A concurrent Task close holds the Task's entry of `ix_work_items_parent` X (the entry
    // its `closeddt` update changes); the Story's close reads its open children through that
    // covering index with S locks (BR-CLS-001), so it waits. The Task's close instant is taken
    // only after the Story's operation started, from the clock the Story's instant comes from,
    // this host's: the database server's may differ (a container in a virtual machine).
    let mut root = env.server.root().await;
    root.execute("START TRANSACTION").await;
    root.execute(&format!(
        "SELECT id FROM planner_{PROJECT}.work_items WHERE parent_id = {story} \
         AND closeddt IS NULL FOR UPDATE"
    ))
    .await;
    let close_story =
        env.services()
            .work_items()
            .close_work_item(&env.member.caller, PROJECT, story);
    let close_task = async {
        wait_for_lock_wait(&env).await;
        // The Task is closed now, after the Story's operation started, and committed.
        let now = now_ms().format();
        let now = now.trim_end_matches('Z');
        root.execute(&format!(
            "UPDATE planner_{PROJECT}.work_items SET closeddt = '{now}' WHERE id = {task}"
        ))
        .await;
        root.execute("COMMIT").await;
        root.close().await;
    };
    let (story_closed, ()) = tokio::join!(close_story, close_task);
    let story_closed = story_closed.expect("the Story closes once its Task is closed");
    let task_closed = env.get(task).await.item.closeddt().expect("task closeddt");
    let story_at = story_closed.item.closeddt().expect("story closeddt");
    assert!(
        story_at >= task_closed,
        "the Story's closeddt {story_at:?} is no earlier than the Task's {task_closed:?}"
    );
    env.stop().await;
}

// ---------------------------------------------------------------------------------------------
// Audit change details (FR-AUD-017…021)
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn fr_aud_017_019_changes_name_each_changed_field_only() {
    let env = Env::start().await;
    let wi = env.wi("task", None).await;
    let sprints = env.services().sprints();
    let s2 = sprint(&env, "S2").await;
    // Sprint activation: `state` only.
    let since = log(&env).await.len();
    sprints
        .activate_sprint(&env.member.caller, PROJECT, s2)
        .await
        .expect("activate");
    let entries = log_after(&env, since).await;
    assert_eq!(
        entries[0].changes,
        Some(vec![values(
            "state",
            AuditValue::Literal("planned"),
            AuditValue::Literal("active")
        )])
    );
    // Close: `closeddt` from absent; then a Sprint assignment: `sprint` only.
    let since = log(&env).await.len();
    let closed = env.close(wi).await.expect("close");
    env.patch(
        wi,
        &WorkItemPatch {
            sprint: Some(Some(s2.to_string())),
            ..WorkItemPatch::default()
        },
    )
    .await
    .expect("assign");
    let entries = log_after(&env, since).await;
    assert_eq!(
        entries[0].changes,
        Some(vec![values(
            "closeddt",
            AuditValue::Absent,
            AuditValue::DateTimeMs(closed.item.closeddt().expect("closeddt"))
        )])
    );
    assert_eq!(
        entries[1].changes,
        Some(vec![values(
            "sprint",
            AuditValue::Absent,
            AuditValue::Id(s2.into())
        )])
    );
    // Title and desc in one edit: title with values, desc by name only, nothing else.
    let since = log(&env).await.len();
    env.patch(
        wi,
        &WorkItemPatch {
            title: Some(Some("New title".into())),
            desc: Some(Some("New desc".into())),
            ..WorkItemPatch::default()
        },
    )
    .await
    .expect("edit");
    let entries = log_after(&env, since).await;
    assert_eq!(
        entries[0].changes,
        Some(vec![
            values(
                "title",
                AuditValue::Text("a task".into()),
                AuditValue::Text("New title".into())
            ),
            AuditChange::name_only("desc"),
        ])
    );
    // A PATCH repeating the stored values writes no entry (TOQ-052).
    let since = log(&env).await.len();
    env.patch(
        wi,
        &WorkItemPatch {
            title: Some(Some("New title".into())),
            ..WorkItemPatch::default()
        },
    )
    .await
    .expect("same");
    assert_eq!(log_after(&env, since).await, []);
    // A tag: name/value/color by values, desc by name; create and delete carry no changes.
    let t = tag(&env, "area", None, None).await;
    let since = log(&env).await.len();
    env.services()
        .tags()
        .update_tag(
            &env.member.caller,
            PROJECT,
            &t.to_string(),
            &TagPatch {
                color: Some(Some("#00ff00".into())),
                desc: Some(Some("About".into())),
                ..TagPatch::default()
            },
        )
        .await
        .expect("tag edit");
    let entries = log_after(&env, since).await;
    assert_eq!(
        entries[0].changes,
        Some(vec![
            values(
                "color",
                AuditValue::Absent,
                AuditValue::Color(planner_domain::values::Color::new("#00FF00").expect("colour"))
            ),
            AuditChange::name_only("desc"),
        ])
    );
    assert!(
        log(&env)
            .await
            .iter()
            .filter(|e| e.action != AuditAction::Modify)
            .all(|e| e.changes.is_none()),
        "create and delete entries carry no changes"
    );
    env.stop().await;
}

#[tokio::test]
async fn fr_aud_014_consequence_entries_list_what_changed_on_their_object() {
    let env = Env::start().await;
    let story = env.wi("userstory", None).await;
    let child = env.wi("task", Some(story)).await;
    let issue = env.wi("issue", None).await;
    let other = env.wi("task", None).await;
    env.block(issue, story).await.expect("issue blocks story");
    env.block(issue, other).await.expect("issue blocks other");
    // Removing a link: both ends, `blocks` and `blocked_by` (L8 lock on both sets).
    let since = log(&env).await.len();
    env.services()
        .work_items()
        .remove_blocking(&env.member.caller, PROJECT, issue, other)
        .await
        .expect("unblock");
    let entries = log_after(&env, since).await;
    let by_id = |id: u32| {
        entries
            .iter()
            .find(|e| e.entityid == id)
            .and_then(|e| e.changes.clone())
            .expect("entry")
    };
    assert_eq!(
        by_id(issue),
        vec![values("blocks", ids(&[story, other]), ids(&[story]))]
    );
    assert_eq!(
        by_id(other),
        vec![values("blocked_by", ids(&[issue]), ids(&[]))]
    );
    // Deleting the story: the child's parent → null; the Issue loses the story in `blocks`.
    let since = log(&env).await.len();
    env.services()
        .work_items()
        .delete_work_item(&env.member.caller, PROJECT, story)
        .await
        .expect("delete");
    let entries = log_after(&env, since).await;
    let changes_of = |id: u32| {
        entries
            .iter()
            .find(|e| e.entityid == id && e.action == AuditAction::Modify)
            .and_then(|e| e.changes.clone())
            .expect("modify entry")
    };
    assert_eq!(
        changes_of(child),
        vec![values("parent", AuditValue::Id(story), AuditValue::Absent)]
    );
    assert_eq!(
        changes_of(issue),
        vec![values("blocks", ids(&[story]), ids(&[]))]
    );
    // Deleting a tag: each Work Item that carried it, `tags`.
    let a = tag(&env, "a", None, None).await;
    let b = tag(&env, "b", None, None).await;
    apply(&env, child, a).await;
    apply(&env, child, b).await;
    let since = log(&env).await.len();
    env.services()
        .tags()
        .delete_tag(&env.member.caller, PROJECT, &a.to_string())
        .await
        .expect("delete tag");
    let entries = log_after(&env, since).await;
    assert_eq!(
        entries
            .iter()
            .find(|e| e.entityid == child)
            .and_then(|e| e.changes.clone()),
        Some(vec![values(
            "tags",
            ids(&[a.into(), b.into()]),
            ids(&[b.into()])
        )])
    );
    env.stop().await;
}

#[tokio::test]
async fn l8_two_concurrent_tag_applications_record_sets_that_chain() {
    let env = Env::start().await;
    let wi = env.wi("task", None).await;
    let a = tag(&env, "a", None, None).await;
    let b = tag(&env, "b", None, None).await;
    let since = log(&env).await.len();
    let (first, second) = tokio::join!(apply(&env, wi, a), apply(&env, wi, b));
    let ((), ()) = (first, second);
    let entries = log_after(&env, since).await;
    let sets: Vec<(Vec<u32>, Vec<u32>)> = entries
        .iter()
        .map(|e| match e.changes.as_deref() {
            Some([change]) => match change.detail() {
                ChangeDetail::Values {
                    before: AuditValue::Ids(before),
                    after: AuditValue::Ids(after),
                } => (before.clone(), after.clone()),
                other => panic!("{other:?}"),
            },
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(sets.len(), 2);
    assert!(sets[0].0.is_empty(), "{sets:?}");
    assert_eq!(
        sets[1].0, sets[0].1,
        "the second's before is the first's after"
    );
    assert_eq!(sets[1].1, [u32::from(a), u32::from(b)]);
    env.stop().await;
}

#[tokio::test]
async fn bulk_assignment_re_runs_when_a_named_item_moved_between_its_read_and_its_lock() {
    let env = Env::start().await;
    let s1 = sprint(&env, "S1").await;
    let s2 = sprint(&env, "S2").await;
    let target = sprint(&env, "T").await;
    let wi = wi_titled(&env, "task", "moving", Some(s1)).await;
    // Hold the Work Item X: the bulk assignment reads S1, locks it and the target, then waits
    // on the Work Item; meanwhile the Work Item moves to S2, which the bulk did not lock.
    let mut root = env.server.root().await;
    root.execute("START TRANSACTION").await;
    root.execute(&format!(
        "SELECT id FROM planner_{PROJECT}.work_items WHERE id = {wi} FOR UPDATE"
    ))
    .await;
    let input = bulk(&[wi]);
    let assign = env
        .services()
        .sprints()
        .assign(&env.member.caller, PROJECT, target, &input);
    let move_it = async {
        wait_for_lock_wait(&env).await;
        root.execute(&format!(
            "UPDATE planner_{PROJECT}.work_items SET sprint_id = {s2} WHERE id = {wi}"
        ))
        .await;
        root.execute("COMMIT").await;
        root.close().await;
    };
    let (done, ()) = tokio::join!(assign, move_it);
    let done = done.expect("assign after the re-run");
    assert_eq!(changed(&done), [wi]);
    let entry = log(&env).await.pop().expect("entry");
    assert_eq!(
        entry.changes,
        Some(vec![values(
            "sprint",
            AuditValue::Id(s2.into()),
            AuditValue::Id(target.into())
        )]),
        "the before value is the one read under the lock of the re-run"
    );
    env.stop().await;
}

#[tokio::test]
async fn bulk_assignment_and_the_close_of_its_target_end_as_one_serial_order_allows() {
    let env = Env::start().await;
    let s = sprint(&env, "S").await;
    env.services()
        .sprints()
        .activate_sprint(&env.member.caller, PROJECT, s)
        .await
        .expect("activate");
    let wi = env.wi("task", None).await;
    env.close(wi).await.expect("close");
    let input = bulk(&[wi]);
    let (assigned, closed) = tokio::join!(
        env.services()
            .sprints()
            .assign(&env.member.caller, PROJECT, s, &input),
        env.services()
            .sprints()
            .close_sprint(&env.member.caller, PROJECT, s)
    );
    closed.expect("the close succeeds in either order (the item is closed)");
    let in_sprint = env.get(wi).await.item.sprint().map(SprintId::get);
    let assigned = assigned.expect("the operation itself is accepted in either order");
    if changed(&assigned) == [wi] {
        assert_eq!(in_sprint, Some(s));
    } else {
        assert_eq!(refused(&assigned), [(wi, Code::SprAssignmentFrozen)]);
        assert_eq!(in_sprint, None);
    }
    env.stop().await;
}

#[tokio::test]
async fn a_move_without_from_against_a_second_column_tag_infers_or_refuses() {
    let env = Env::start().await;
    let doing = tag(&env, "doing", None, None).await;
    let review = tag(&env, "review", None, None).await;
    let board = env
        .services()
        .boards()
        .create_board(
            &env.owner.caller,
            PROJECT,
            &NewBoardInput {
                name: Some("B".into()),
                tags: vec![doing.to_string(), review.to_string()],
            },
        )
        .await
        .expect("board");
    let closed = board
        .columns
        .iter()
        .find(|c| c.kind == BoardColumnKind::Closed)
        .expect("closed")
        .id
        .get();
    let wi = env.wi("task", None).await;
    apply(&env, wi, doing).await;
    let input = CardMoveInput {
        wiid: Some(wi.to_string()),
        to: Some(closed.to_string()),
        ..CardMoveInput::default()
    };
    let review = review.to_string();
    let (moved, tagged) = tokio::join!(
        env.services()
            .boards()
            .move_card(&env.member.caller, PROJECT, board.id.get(), &input),
        env.services()
            .work_items()
            .apply_tag(&env.member.caller, PROJECT, wi, &review)
    );
    match moved {
        Ok(detail) => assert!(detail.item.closeddt().is_some()),
        Err(error) => assert_eq!(error.code(), Code::KbnSourceAmbiguous),
    }
    tagged.expect("the tag application succeeds in either order");
    env.stop().await;
}
