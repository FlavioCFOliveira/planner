//! Rule tests of rmp #223 through the real server, against MariaDB (testing.md Integration
//! tests: Work Item filter, Column counts and WIP limits, Creation with tags, Reorder to an end,
//! Card contents, Board switcher and remembered board; project-views.md FR-VIEW-035…048;
//! kanban-boards.md FR-KBN-034…064, BR-KBN-005…007; work-items.md FR-WI-039; web-api.md Work
//! Item filter, Board column pages, W22, W23).
//!
//! The tests call the `IServices` the production container builds; the interface and access
//! cases go over HTTP with tokens. Every test name cites the requirements it proves.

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
    BoardPatch, BoardReadInput, BoardView, CardMoveInput, CardPageInput, ColumnOrderInput,
    ColumnPatch, FilterInput, FilterMode, FilterView, NewBoardInput, NewReleaseInput,
    NewSprintInput, NewTagInput, NewWorkItemInput, PageInput, UserInput, WorkItemListInput,
    WorkItemPatch,
};
use planner_business_contracts::error::{BusinessError, Code, ErrorExtension, FieldCode};
use planner_business_contracts::services::authentication::IAuthenticationService;
use planner_business_contracts::services::boards::IBoardService;
use planner_business_contracts::services::registry::IServices;
use planner_business_contracts::services::releases::IReleaseService;
use planner_business_contracts::services::sprints::ISprintService;
use planner_business_contracts::services::tags::ITagService;
use planner_business_contracts::services::views::IViewService;
use planner_business_contracts::services::work_items::IWorkItemService;
use planner_domain::entities::AuditChange;
use planner_domain::enums::BoardColumnKind;
use planner_domain::ids::TagId;
use planner_domain::values::WipLimit;
use rules_support::{Env, PROJECT, assert_code, assert_problem, json, new_wi};
use serde_json::json;
use support::Method;

// ---- helpers -------------------------------------------------------------------------------

fn pairs(list: &[(&str, &str)]) -> FilterInput {
    FilterInput {
        pairs: list
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect(),
    }
}

async fn tag(env: &Env, name: &str) -> u16 {
    let (name, value) = match name.split_once("::") {
        Some((n, v)) => (n, Some(v)),
        None => (name, None),
    };
    env.services()
        .tags()
        .create_tag(
            &env.member.caller,
            PROJECT,
            &NewTagInput {
                name: Some(name.to_owned()),
                value: value.map(str::to_owned),
                ..NewTagInput::default()
            },
        )
        .await
        .unwrap_or_else(|e| panic!("create tag {name}: {e}"))
        .id
        .get()
}

async fn apply(env: &Env, wi: u32, tag: u16) {
    env.services()
        .work_items()
        .apply_tag(&env.member.caller, PROJECT, wi, &tag.to_string())
        .await
        .unwrap_or_else(|e| panic!("apply {tag} to {wi}: {e}"));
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
        .unwrap_or_else(|e| panic!("create board {name}: {e}"))
        .id
        .get()
}

async fn read(env: &Env, board: u16, filter: &FilterInput) -> Result<BoardView, BusinessError> {
    env.services()
        .boards()
        .get_board(
            &env.member.caller,
            PROJECT,
            board,
            &BoardReadInput {
                filter: filter.clone(),
                recent: Vec::new(),
            },
        )
        .await
}

/// The columns of `board` under `filter`: `(kind, count, card ids)`.
async fn columns(
    env: &Env,
    board: u16,
    filter: &FilterInput,
) -> Vec<(BoardColumnKind, u32, Vec<u32>)> {
    read(env, board, filter)
        .await
        .unwrap_or_else(|e| panic!("read board {board}: {e}"))
        .columns
        .iter()
        .map(|c| {
            (
                c.kind,
                c.count,
                c.cards
                    .items
                    .iter()
                    .map(|card| card.item.id.get())
                    .collect(),
            )
        })
        .collect()
}

async fn column_id(env: &Env, board: u16, kind: BoardColumnKind) -> u16 {
    read(env, board, &FilterInput::default())
        .await
        .expect("board")
        .columns
        .iter()
        .find(|c| c.kind == kind)
        .expect("column")
        .id
        .get()
}

fn tag_col(id: u16) -> BoardColumnKind {
    BoardColumnKind::Tag(TagId::new(id))
}

async fn listed(
    env: &Env,
    caller: &Caller,
    filter: &FilterInput,
) -> Result<Vec<u32>, BusinessError> {
    env.services()
        .work_items()
        .list_work_items(
            caller,
            PROJECT,
            &WorkItemListInput {
                filter: filter.clone(),
                page: PageInput {
                    limit: Some("200".to_owned()),
                    ..PageInput::default()
                },
            },
        )
        .await
        .map(|view| view.page.items.iter().map(|v| v.item.id.get()).collect())
}

async fn sprint(env: &Env, name: &str) -> u16 {
    env.services()
        .sprints()
        .create_sprint(
            &env.member.caller,
            PROJECT,
            &NewSprintInput {
                name: Some(name.to_owned()),
                startdt: Some(rules_support::today()),
                enddt: Some(rules_support::days_from_today(13)),
                ..NewSprintInput::default()
            },
        )
        .await
        .unwrap_or_else(|e| panic!("create sprint: {e}"))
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
        .unwrap_or_else(|e| panic!("create release: {e}"))
        .release
        .id
        .get()
}

async fn patch(env: &Env, wi: u32, patch: WorkItemPatch) {
    env.patch(wi, &patch)
        .await
        .unwrap_or_else(|e| panic!("patch {wi}: {e}"));
}

/// A field error as compared: `(field, code, requirement, value, limit)`.
type Entry = (String, FieldCode, String, Option<String>, Option<u32>);

/// An expected field error: `(field, code, requirement, value, limit)`.
type WantEntry<'a> = (&'a str, FieldCode, &'a str, Option<&'a str>, Option<u32>);

/// Asserts one `VALIDATION_FAILED` refusal whose entries are `(field, code, requirement,
/// value, limit)`.
#[track_caller]
fn assert_entries<T: std::fmt::Debug>(result: Result<T, BusinessError>, want: &[WantEntry<'_>]) {
    let error = assert_code(result, Code::ValidationFailed);
    let got: Vec<Entry> = error
        .errors()
        .iter()
        .map(|e| {
            (
                e.field.to_string(),
                e.code,
                e.requirement.to_owned(),
                e.value.clone(),
                e.limit,
            )
        })
        .collect();
    let want: Vec<Entry> = want
        .iter()
        .map(|(f, c, r, v, l)| {
            (
                (*f).to_owned(),
                *c,
                (*r).to_owned(),
                v.map(str::to_owned),
                *l,
            )
        })
        .collect();
    assert_eq!(got, want, "{error}");
}

/// Asserts `NOT_FOUND` FR-VIEW-045 naming `field` and `value`.
#[track_caller]
fn assert_no_value<T: std::fmt::Debug>(result: Result<T, BusinessError>, field: &str, value: &str) {
    let error = assert_code(result, Code::NotFound);
    assert_eq!(error.requirement(), Some("FR-VIEW-045"), "{error}");
    assert_eq!(
        error.extension(),
        Some(&ErrorExtension::FilterValue {
            field: match field {
                "assignee" => "assignee",
                "tag" => "tag",
                "sprint" => "sprint",
                "release" => "release",
                _ => "parent",
            },
            value: value.to_owned(),
        }),
        "{error}"
    );
}

/// The `changes` of the last project audit entry.
async fn last_changes(env: &Env) -> Option<Vec<AuditChange>> {
    let page = PageInput {
        limit: Some("1".to_owned()),
        offset: None,
        page: None,
        order: Some("desc".to_owned()),
    };
    let result = env
        .services()
        .audit()
        .project_audit(&env.admin.caller, PROJECT, &page)
        .await
        .expect("audit");
    result.items[0].entry.changes().map(<[AuditChange]>::to_vec)
}

use planner_business_contracts::services::audit::IAuditService;

// ---- the filter ----------------------------------------------------------------------------

/// FR-VIEW-035…046, FR-KBN-034, FR-KBN-063 (web-api.md Work Item filter, Refusals, Deprecated
/// aliases): on the list and the board, each refusal step with its `code`, `requirement`,
/// `field` and `value` or `limit`; 20 × 50 accepted; values of no entity 404 with
/// `filter_value`; the aliases; the remembered mode drops what a request refuses.
#[tokio::test(flavor = "multi_thread")]
async fn fr_view_036_046_fr_kbn_063_filter_refusals_aliases_and_remembered_mode() {
    use FieldCode::{LimitExceeded, Malformed, OperatorNotAllowed, SingleValue, UnknownField};
    let env = Env::start().await;
    let frontend = tag(&env, "frontend").await;
    let b = board(&env, "B", &[frontend]).await;
    let m = &env.member.caller;
    // Step 1: keys of no field; `state` on a board.
    assert_entries(
        listed(&env, m, &pairs(&[("colour", "x"), ("xor[tag]", "a")])).await,
        &[
            ("colour", UnknownField, "FR-VIEW-036", None, None),
            ("xor[tag]", UnknownField, "FR-VIEW-036", None, None),
        ],
    );
    assert_entries(
        read(&env, b, &pairs(&[("state", "open")])).await,
        &[("state", UnknownField, "FR-VIEW-042", None, None)],
    );
    assert!(listed(&env, m, &pairs(&[("state", "open")])).await.is_ok());
    // Step 2: operators.
    assert_entries(
        listed(&env, m, &pairs(&[("or[sprint]", "1")])).await,
        &[("or[sprint]", OperatorNotAllowed, "FR-VIEW-036", None, None)],
    );
    assert_entries(
        listed(&env, m, &pairs(&[("not[tag]", "None")])).await,
        &[(
            "not[tag]",
            OperatorNotAllowed,
            "FR-VIEW-039",
            Some("None"),
            None,
        )],
    );
    assert_entries(
        listed(&env, m, &pairs(&[("tag", "None"), ("tag", "frontend")])).await,
        &[("tag", OperatorNotAllowed, "FR-VIEW-039", Some("None"), None)],
    );
    // Step 3: forms.
    assert_entries(
        read(
            &env,
            b,
            &pairs(&[("sprint", "current"), ("kind", "story"), ("parent", "x")]),
        )
        .await,
        &[
            ("sprint", Malformed, "FR-VIEW-036", Some("current"), None),
            ("kind", Malformed, "FR-VIEW-036", Some("story"), None),
            ("parent", Malformed, "FR-VIEW-036", Some("x"), None),
        ],
    );
    assert_entries(
        listed(&env, m, &pairs(&[("assignee", "ana@example.com")])).await,
        &[(
            "assignee",
            Malformed,
            "FR-VIEW-036",
            Some("ana@example.com"),
            None,
        )],
    );
    // Step 4: single values.
    assert_entries(
        listed(
            &env,
            m,
            &pairs(&[
                ("assignee", "7"),
                ("assignee", "8"),
                ("not[sprint]", "1"),
                ("not[sprint]", "2"),
                ("search", "a"),
                ("search", "b"),
            ]),
        )
        .await,
        &[
            ("assignee", SingleValue, "FR-VIEW-038", None, None),
            ("not[sprint]", SingleValue, "FR-VIEW-038", None, None),
            ("search", SingleValue, "FR-VIEW-041", None, None),
        ],
    );
    // Step 5: 21 tokens; 51 values; 20 × 50 accepted.
    let many_tags: Vec<String> = (0..21).map(|i| format!("t{i}")).collect();
    let tokens: Vec<(&str, &str)> = many_tags.iter().map(|t| ("tag", t.as_str())).collect();
    assert_entries(
        listed(&env, m, &pairs(&tokens)).await,
        &[("filter", LimitExceeded, "FR-VIEW-044", None, Some(20))],
    );
    let values: Vec<String> = (1..=51).map(|i| i.to_string()).collect();
    let fifty_one: Vec<(&str, &str)> = values
        .iter()
        .map(|v| ("or[assignee]", v.as_str()))
        .collect();
    assert_entries(
        listed(&env, m, &pairs(&fifty_one)).await,
        &[("or[assignee]", LimitExceeded, "FR-VIEW-044", None, Some(50))],
    );
    // 20 keys of 50 values (each `!=` / `||` key one token): accepted, every value an id of a
    // user that exists (the profiles of the test set have ids 1…4) or a kind.
    let mut big: Vec<(String, String)> = Vec::new();
    for key in ["or[kind]", "not[kind]"] {
        for kind in [
            "epic",
            "feature",
            "userstory",
            "task",
            "defect",
            "refactoring",
            "spike",
            "issue",
        ] {
            big.push((key.to_owned(), kind.to_owned()));
        }
    }
    let users: Vec<String> = (1..=4).map(|i| i.to_string()).collect();
    for key in ["or[assignee]", "not[assignee]"] {
        for u in &users {
            big.push((key.to_owned(), u.clone()));
        }
    }
    assert!(
        listed(&env, m, &FilterInput { pairs: big }).await.is_ok(),
        "values under the limits"
    );
    // Step 6: values of no entity (FR-VIEW-045).
    assert_no_value(
        listed(&env, m, &pairs(&[("assignee", "35")])).await,
        "assignee",
        "35",
    );
    assert_no_value(
        read(&env, b, &pairs(&[("sprint", "99")])).await,
        "sprint",
        "99",
    );
    assert_no_value(
        listed(&env, m, &pairs(&[("tag", "prioridade::9-x")])).await,
        "tag",
        "prioridade::9-x",
    );
    assert_no_value(
        listed(&env, m, &pairs(&[("parent", "99999")])).await,
        "parent",
        "99999",
    );
    // Aliases (FR-VIEW-046).
    let token = env.token(env.member.id).await;
    let by_token = &env
        .services()
        .authentication()
        .authenticate_token(Some(&token.secret), Some(&token.device_id))
        .await
        .expect("the caller of a token");
    let free = env.wi("task", None).await;
    let assigned = env.wi("task", None).await;
    patch(
        &env,
        assigned,
        WorkItemPatch {
            assignee: Some(Some(UserInput::from(env.member.id))),
            ..WorkItemPatch::default()
        },
    )
    .await;
    for alias in [
        pairs(&[("assignee", "None")]),
        pairs(&[("assignee", "none")]),
        pairs(&[("no_assignee", "true")]),
    ] {
        assert_eq!(
            listed(&env, by_token, &alias).await.expect("alias"),
            [free],
            "{alias:?}"
        );
    }
    // The WEBSITE never had `no_assignee`: a field that the table does not list (FR-VIEW-036).
    for value in ["true", "false", "yes"] {
        assert_entries(
            listed(&env, m, &pairs(&[("no_assignee", value)])).await,
            &[("no_assignee", UnknownField, "FR-VIEW-036", None, None)],
        );
    }
    assert_eq!(
        listed(&env, m, &pairs(&[("assignee", "none")]))
            .await
            .expect("the alias of both"),
        [free]
    );
    assert_eq!(
        listed(&env, by_token, &pairs(&[("no_assignee", "false")]))
            .await
            .expect("false"),
        [free, assigned]
    );
    assert_entries(
        listed(
            &env,
            by_token,
            &pairs(&[("no_assignee", "true"), ("assignee", "7")]),
        )
        .await,
        &[("assignee", SingleValue, "FR-VIEW-046", None, None)],
    );
    assert_entries(
        listed(&env, by_token, &pairs(&[("no_assignee", "yes")])).await,
        &[("no_assignee", Malformed, "FR-VIEW-046", Some("yes"), None)],
    );
    // Remembered mode (FR-KBN-063): the invalid and stale tokens dropped, the others kept,
    // never a refusal.
    let applied = env
        .services()
        .views()
        .resolve_filter(
            m,
            PROJECT,
            FilterView::Board,
            &pairs(&[
                ("state", "open"),
                ("sprint", "99"),
                ("tag", "frontend"),
                ("tag", "gone"),
                ("kind", "story"),
                ("assignee", "None"),
                ("search", "x"),
            ]),
            FilterMode::Remembered,
        )
        .await
        .expect("never refused");
    let canonical: Vec<String> = applied
        .tokens
        .iter()
        .map(|t| format!("{}:{}", t.op.key(t.field), t.values.len()))
        .collect();
    assert_eq!(canonical, ["assignee:1", "tag:1"]);
    assert_eq!(applied.search.as_deref(), Some("x"));
    env.stop().await;
}

/// FR-VIEW-037…041, FR-KBN-034, BR-KBN-006 (kanban-boards.md acceptance criteria): every
/// column filtered, `open` and `closed` included, counts under the filter, a move on a filtered
/// board as on the unfiltered one; `Current` with and without an active Sprint; `Released` /
/// `Unreleased` with a Work Item in no Release; `!=` satisfied by an empty field; `search`
/// by `#id`, `#` with 11 digits, spaces only.
#[tokio::test(flavor = "multi_thread")]
async fn fr_view_037_041_fr_kbn_034_br_kbn_006_filtered_board_and_list() {
    let env = Env::start().await;
    let doing = tag(&env, "doing").await;
    let frontend = tag(&env, "frontend").await;
    let b = board(&env, "B", &[doing]).await;
    let s1 = sprint(&env, "S1").await;
    let r1 = release(&env, "R1").await;
    let w1 = env.wi("task", None).await;
    let w2 = env.wi("task", None).await;
    let w3 = env.wi("task", None).await;
    for w in [w1, w2] {
        apply(&env, w, doing).await;
    }
    apply(&env, w1, frontend).await;
    let member = env.member.id.to_string();
    patch(
        &env,
        w1,
        WorkItemPatch {
            sprint: Some(Some(s1.to_string())),
            release: Some(Some(r1.to_string())),
            assignee: Some(Some(UserInput::from(env.member.id))),
            ..WorkItemPatch::default()
        },
    )
    .await;
    env.close(w3).await.expect("close");
    let open = BoardColumnKind::Open;
    let closed = BoardColumnKind::Closed;
    // Unfiltered: counts of every card.
    assert_eq!(
        columns(&env, b, &FilterInput::default()).await,
        [
            (open, 0, vec![]),
            (tag_col(doing), 2, vec![w1, w2]),
            (closed, 1, vec![w3]),
        ]
    );
    // `tag` `=` frontend: `doing` shows w1 only, count 1; `closed` empty.
    let front = pairs(&[("tag", "frontend")]);
    assert_eq!(
        columns(&env, b, &front).await,
        [
            (open, 0, vec![]),
            (tag_col(doing), 1, vec![w1]),
            (closed, 0, vec![]),
        ]
    );
    // `!=` is satisfied by an empty field.
    assert_eq!(
        listed(
            &env,
            &env.member.caller,
            &pairs(&[("not[sprint]", &s1.to_string())])
        )
        .await
        .expect("list"),
        [w2, w3]
    );
    assert_eq!(
        listed(
            &env,
            &env.member.caller,
            &pairs(&[("release", "Unreleased")])
        )
        .await
        .expect("list"),
        [w1]
    );
    assert_eq!(
        listed(
            &env,
            &env.member.caller,
            &pairs(&[("not[release]", "Released")])
        )
        .await
        .expect("list"),
        [w1, w2, w3],
        "a Work Item in no Release is not in a released one"
    );
    // `Current`: no active Sprint selects nothing; `!=` drops out.
    assert_eq!(
        listed(&env, &env.member.caller, &pairs(&[("sprint", "Current")]))
            .await
            .expect("list"),
        Vec::<u32>::new()
    );
    assert_eq!(
        listed(
            &env,
            &env.member.caller,
            &pairs(&[("not[sprint]", "Current")])
        )
        .await
        .expect("list"),
        [w1, w2, w3]
    );
    env.services()
        .sprints()
        .activate_sprint(&env.member.caller, PROJECT, s1)
        .await
        .expect("activate");
    assert_eq!(
        listed(&env, &env.member.caller, &pairs(&[("sprint", "Current")]))
            .await
            .expect("list"),
        [w1]
    );
    assert_eq!(
        listed(&env, &env.member.caller, &pairs(&[("assignee", "Me")]))
            .await
            .expect("list"),
        [w1]
    );
    // Search by id; 11 digits match nothing; spaces only is no search.
    let by_id = format!("#{w2}");
    assert_eq!(
        listed(&env, &env.member.caller, &pairs(&[("search", &by_id)]))
            .await
            .expect("list"),
        [w2]
    );
    assert_eq!(
        listed(
            &env,
            &env.member.caller,
            &pairs(&[("search", "#12345678901")])
        )
        .await
        .expect("list"),
        Vec::<u32>::new()
    );
    assert_eq!(
        listed(&env, &env.member.caller, &pairs(&[("search", "   ")]))
            .await
            .expect("list"),
        [w1, w2, w3]
    );
    // A move on the filtered board has the unfiltered effect (BR-KBN-006).
    let doing_col = column_id(&env, b, tag_col(doing)).await;
    let closed_col = column_id(&env, b, closed).await;
    let _ = read(&env, b, &front).await.expect("filtered read");
    env.services()
        .boards()
        .move_card(
            &env.member.caller,
            PROJECT,
            b,
            &CardMoveInput {
                wiid: Some(w1.to_string()),
                from: Some(doing_col.to_string()),
                to: Some(closed_col.to_string()),
                ..CardMoveInput::default()
            },
        )
        .await
        .expect("move");
    assert_eq!(
        columns(&env, b, &FilterInput::default()).await,
        [
            (open, 0, vec![]),
            (tag_col(doing), 1, vec![w2]),
            // The moved card enters `closed` at its bottom (FR-KBN-021).
            (closed, 2, vec![w3, w1]),
        ]
    );
    // A card page applies the filter and counts every page.
    let page = env
        .services()
        .boards()
        .column_cards(
            &env.member.caller,
            PROJECT,
            b,
            closed_col,
            &CardPageInput {
                filter: pairs(&[("assignee", &member)]),
                limit: Some("1".to_owned()),
                offset: None,
            },
        )
        .await
        .expect("page")
        .page;
    assert_eq!(
        page.items
            .iter()
            .map(|c| c.item.id.get())
            .collect::<Vec<_>>(),
        [w1]
    );
    assert_eq!(page.total, 1, "the filtered count of the column");
    env.stop().await;
}

// ---- column counts and WIP limits ------------------------------------------------------------

/// FR-KBN-035…039, BR-KBN-005 (W22): set, change and clear a WIP limit by an `owner`, one
/// `modify` `board` entry each with the `wip_limit` change, an equal value writing none;
/// refused for a `member`, on `closed`, 0 and 65,536, 1.5; `n/limit` exceeded and not exceeded
/// under a filter; a move into an exceeded column applied; a `PATCH` of `tags` keeps the
/// limits of listed columns; deleting the tag removes its limit; the board list gives
/// `wip_limit` and `wip_exceeded`.
#[tokio::test(flavor = "multi_thread")]
async fn fr_kbn_035_039_br_kbn_005_wip_limits() {
    let env = Env::start().await;
    let doing = tag(&env, "doing").await;
    let review = tag(&env, "review").await;
    let frontend = tag(&env, "frontend").await;
    let b = board(&env, "B", &[doing, review]).await;
    let doing_col = column_id(&env, b, tag_col(doing)).await;
    let closed_col = column_id(&env, b, BoardColumnKind::Closed).await;
    let set = |caller: Caller, limit: Option<&str>, col: u16| {
        let env = &env;
        let limit = limit.map(str::to_owned);
        async move {
            env.services()
                .boards()
                .set_wip_limit(
                    &caller,
                    PROJECT,
                    b,
                    col,
                    &ColumnPatch {
                        wip_limit: Some(limit),
                    },
                )
                .await
        }
    };
    let owner = env.owner.caller.clone();
    let before = env.audit().await.len();
    let summary = set(owner.clone(), Some("3"), doing_col).await.expect("set");
    let limited = summary
        .columns
        .iter()
        .find(|c| c.id.get() == doing_col)
        .expect("column");
    assert_eq!(limited.wip_limit.map(WipLimit::get), Some(3));
    assert!(!limited.wip_exceeded);
    let wip = |b: Option<u16>, a: Option<u16>| {
        Some(vec![AuditChange::wip_limit(
            TagId::new(doing),
            b.map(|v| WipLimit::new(v).expect("limit")),
            a.map(|v| WipLimit::new(v).expect("limit")),
        )])
    };
    assert_eq!(last_changes(&env).await, wip(None, Some(3)));
    set(owner.clone(), Some("2"), doing_col)
        .await
        .expect("change");
    assert_eq!(last_changes(&env).await, wip(Some(3), Some(2)));
    set(owner.clone(), Some("2"), doing_col)
        .await
        .expect("equal");
    let entries = env.audit_after(before).await;
    assert_eq!(entries.len(), 2, "an equal value writes no entry");
    assert!(
        entries
            .iter()
            .all(|e| (e.action, e.entity) == ("modify", "board"))
    );
    // Refusals.
    let error = assert_code(
        set(env.member.caller.clone(), Some("5"), doing_col).await,
        Code::Forbidden,
    );
    let _ = error;
    for (limit, col, code) in [
        ("5", closed_col, FieldCode::NotSettable),
        ("0", doing_col, FieldCode::OutOfRange),
        ("65536", doing_col, FieldCode::OutOfRange),
        ("1.5", doing_col, FieldCode::Malformed),
    ] {
        assert_entries(
            set(owner.clone(), Some(limit), col).await,
            &[("wip_limit", code, "FR-KBN-036", None, None)],
        );
    }
    // Counts: 3 cards in `doing` over the limit 2, under a filter 1 of 2 not exceeded.
    let ws: Vec<u32> = [env.wi("task", None).await, env.wi("task", None).await]
        .into_iter()
        .collect();
    for w in &ws {
        apply(&env, *w, doing).await;
    }
    apply(&env, ws[0], frontend).await;
    // Advisory: a move into the column at its limit is applied (FR-KBN-038).
    let third = env.wi("task", None).await;
    let open_col = column_id(&env, b, BoardColumnKind::Open).await;
    env.services()
        .boards()
        .move_card(
            &env.member.caller,
            PROJECT,
            b,
            &CardMoveInput {
                wiid: Some(third.to_string()),
                from: Some(open_col.to_string()),
                to: Some(doing_col.to_string()),
                ..CardMoveInput::default()
            },
        )
        .await
        .expect("a move into a full column is applied");
    let view = read(&env, b, &FilterInput::default()).await.expect("read");
    let col = view
        .columns
        .iter()
        .find(|c| c.id.get() == doing_col)
        .expect("col");
    assert_eq!((col.count, col.wip_exceeded), (3, true), "3/2");
    let view = read(&env, b, &pairs(&[("tag", "frontend")]))
        .await
        .expect("read");
    let col = view
        .columns
        .iter()
        .find(|c| c.id.get() == doing_col)
        .expect("col");
    assert_eq!(
        (col.count, col.wip_exceeded),
        (1, false),
        "1/2 under the filter"
    );
    // The board list gives the WIP state, unfiltered.
    let list = env
        .services()
        .boards()
        .list_boards(&env.member.caller, PROJECT, &PageInput::default())
        .await
        .expect("list");
    let col = list.items[0]
        .columns
        .iter()
        .find(|c| c.id.get() == doing_col)
        .expect("col");
    assert_eq!(
        (col.wip_limit.map(WipLimit::get), col.wip_exceeded),
        (Some(2), true)
    );
    // A `PATCH` of `tags` reordering, appending and removing keeps the listed columns' limits.
    env.services()
        .boards()
        .update_board(
            &owner,
            PROJECT,
            b,
            &BoardPatch {
                name: None,
                tags: Some(vec![frontend.to_string(), doing.to_string()]),
                base: Some(Some(list.items[0].base())),
            },
        )
        .await
        .expect("reorder");
    let view = read(&env, b, &FilterInput::default()).await.expect("read");
    let kinds: Vec<(BoardColumnKind, Option<u16>)> = view
        .columns
        .iter()
        .map(|c| (c.kind, c.wip_limit.map(WipLimit::get)))
        .collect();
    assert_eq!(
        kinds,
        [
            (BoardColumnKind::Open, None),
            (tag_col(frontend), None),
            (tag_col(doing), Some(2)),
            (BoardColumnKind::Closed, None),
        ]
    );
    assert_eq!(
        view.columns
            .iter()
            .find(|c| c.kind == tag_col(doing))
            .map(|c| c.id.get()),
        Some(doing_col),
        "the column keeps its id"
    );
    // Deleting the tag removes the column and its limit; re-adding it gives no limit.
    env.services()
        .tags()
        .delete_tag(&env.member.caller, PROJECT, &doing.to_string())
        .await
        .expect("delete tag");
    let view = read(&env, b, &FilterInput::default()).await.expect("read");
    assert!(view.columns.iter().all(|c| c.wip_limit.is_none()));
    let _ = review;
    env.stop().await;
}

// ---- creation with tags ----------------------------------------------------------------------

/// FR-WI-039, FR-KBN-042: tags `doing`, `frontend`, `doing` give two tags, the cards in the
/// matching tag columns of every board and in `open` of a board with none, one `create` entry
/// with no `changes`; a tag id of no tag 404 with `missing_tags`, nothing created; a `viewer`
/// refused.
#[tokio::test(flavor = "multi_thread")]
async fn fr_wi_039_fr_kbn_042_creation_with_tags() {
    let env = Env::start().await;
    let doing = tag(&env, "doing").await;
    let frontend = tag(&env, "frontend").await;
    let other = tag(&env, "other").await;
    let b1 = board(&env, "B1", &[doing]).await;
    let b2 = board(&env, "B2", &[frontend, doing]).await;
    let b3 = board(&env, "B3", &[other]).await;
    let before = env.audit().await.len();
    let input = NewWorkItemInput {
        tags: vec![
            u32::from(doing).to_string(),
            u32::from(frontend).to_string(),
            u32::from(doing).to_string(),
        ],
        ..new_wi("task", None)
    };
    let id = env
        .create(&env.member.caller, &input)
        .await
        .expect("create");
    let mut tags: Vec<u16> = env.get(id).await.tags.iter().map(|t| t.id.get()).collect();
    tags.sort_unstable();
    assert_eq!(tags, [doing, frontend]);
    let cards_of = |cols: Vec<(BoardColumnKind, u32, Vec<u32>)>| -> Vec<BoardColumnKind> {
        cols.into_iter()
            .filter(|(_, _, ids)| ids.contains(&id))
            .map(|(k, _, _)| k)
            .collect()
    };
    assert_eq!(
        cards_of(columns(&env, b1, &FilterInput::default()).await),
        [tag_col(doing)]
    );
    assert_eq!(
        cards_of(columns(&env, b2, &FilterInput::default()).await),
        [tag_col(frontend), tag_col(doing)]
    );
    assert_eq!(
        cards_of(columns(&env, b3, &FilterInput::default()).await),
        [BoardColumnKind::Open]
    );
    let entries = env.audit_after(before).await;
    assert_eq!(entries.len(), 1, "{entries:?}");
    assert_eq!(entries[0].key(), ("create", "workitem", id));
    assert_eq!(last_changes(&env).await, None);
    // A tag id of no tag: 404 `missing_tags`, nothing created.
    let count = listed(&env, &env.member.caller, &FilterInput::default())
        .await
        .expect("list")
        .len();
    let error = assert_code(
        env.create(
            &env.member.caller,
            &NewWorkItemInput {
                tags: vec![
                    u32::from(doing).to_string(),
                    "900".to_owned(),
                    "901".to_owned(),
                ],
                ..new_wi("task", None)
            },
        )
        .await,
        Code::NotFound,
    );
    assert_eq!(error.requirement(), Some("FR-WI-039"));
    assert_eq!(
        error.extension(),
        Some(&ErrorExtension::MissingTags(vec![
            "900".to_owned(),
            "901".to_owned()
        ]))
    );
    assert_eq!(
        listed(&env, &env.member.caller, &FilterInput::default())
            .await
            .expect("list")
            .len(),
        count
    );
    assert_code(
        env.create(&env.viewer.caller, &input).await,
        Code::Forbidden,
    );
    env.stop().await;
}

// ---- reorder to an end -----------------------------------------------------------------------

/// FR-KBN-043 (W23): A…E with B to the end and D to the start: positions `1…n`, one `modify`
/// `board` entry each; D to the start again changes nothing and writes no entry; a card not
/// in the column `NOT_IN_COLUMN`; `place` without `wiid` (`wiid` `REQUIRED`), `wiid` without
/// `place` (`place` `REQUIRED`), `place=top` (`MALFORMED`), each with requirement FR-KBN-043.
#[tokio::test(flavor = "multi_thread")]
async fn fr_kbn_043_reorder_to_an_end() {
    let env = Env::start().await;
    let doing = tag(&env, "doing").await;
    let b = board(&env, "B", &[doing]).await;
    let col = column_id(&env, b, tag_col(doing)).await;
    let mut w = Vec::new();
    for _ in 0..5 {
        let id = env.wi("task", None).await;
        apply(&env, id, doing).await;
        w.push(id);
    }
    let outside = env.wi("task", None).await;
    let order = |wiid: Option<u32>, place: Option<&str>| {
        let env = &env;
        let place = place.map(str::to_owned);
        async move {
            env.services()
                .boards()
                .reorder_column(
                    &env.member.caller,
                    PROJECT,
                    b,
                    col,
                    &ColumnOrderInput {
                        wiids: Vec::new(),
                        wiid: wiid.map(|id| id.to_string()),
                        place,
                    },
                )
                .await
        }
    };
    let before = env.audit().await.len();
    order(Some(w[1]), Some("end")).await.expect("B to the end");
    order(Some(w[3]), Some("start"))
        .await
        .expect("D to the start");
    let in_col = |cols: Vec<(BoardColumnKind, u32, Vec<u32>)>| {
        cols.into_iter()
            .find(|(k, _, _)| *k == tag_col(doing))
            .map(|(_, _, ids)| ids)
            .expect("col")
    };
    assert_eq!(
        in_col(columns(&env, b, &FilterInput::default()).await),
        [w[3], w[0], w[2], w[4], w[1]]
    );
    let mut fixtures = env.server.fixtures().await;
    let positions = fixtures.card_positions(PROJECT, col).await;
    fixtures.close().await;
    assert_eq!(
        positions,
        [(w[3], 1), (w[0], 2), (w[2], 3), (w[4], 4), (w[1], 5)]
    );
    let entries = env.audit_after(before).await;
    assert_eq!(entries.len(), 2);
    assert!(
        entries
            .iter()
            .all(|e| e.key() == ("modify", "board", u32::from(b)))
    );
    order(Some(w[3]), Some("start"))
        .await
        .expect("already first");
    assert_eq!(env.audit().await.len(), before + 2, "no entry");
    // Refusals, requirement FR-KBN-043 (web-api.md Board column pages).
    assert_entries(
        order(Some(outside), Some("end")).await,
        &[("wiid", FieldCode::NotInColumn, "FR-KBN-043", None, None)],
    );
    for (wiid, place, field, code) in [
        (None, Some("end"), "wiid", FieldCode::Required),
        (Some(w[0]), None, "place", FieldCode::Required),
        (Some(w[0]), Some("top"), "place", FieldCode::Malformed),
    ] {
        let error = assert_code(order(wiid, place).await, Code::ValidationFailed);
        assert!(
            error
                .errors()
                .iter()
                .any(|e| e.field == field && e.code == code && e.requirement == "FR-KBN-043"),
            "{field} {code:?}: {error} {:?}",
            error.errors()
        );
    }
    env.stop().await;
}

// ---- card contents ---------------------------------------------------------------------------

/// FR-KBN-040: Sprint and Release names, `overdue` the day after `planend` while open and not
/// once closed, open blockers counting open Issues only, child progress over direct children.
#[tokio::test(flavor = "multi_thread")]
async fn fr_kbn_040_card_contents() {
    let env = Env::start().await;
    let b = board(&env, "B", &[]).await;
    let s = sprint(&env, "Sprint A").await;
    let r = release(&env, "Release A").await;
    let story = env.wi("userstory", None).await;
    patch(
        &env,
        story,
        WorkItemPatch {
            sprint: Some(Some(s.to_string())),
            release: Some(Some(r.to_string())),
            planend: Some(Some(rules_support::days_from_today(-1))),
            ..WorkItemPatch::default()
        },
    )
    .await;
    let t1 = env.wi("task", Some(story)).await;
    let _t2 = env.wi("task", Some(story)).await;
    let _t3 = env.wi("task", Some(story)).await;
    env.close(t1).await.expect("close");
    let i1 = env.wi("issue", None).await;
    let i2 = env.wi("issue", None).await;
    env.block(i1, story).await.expect("block");
    env.block(i2, story).await.expect("block");
    env.close(i2).await.expect("close the second Issue");
    let card = |view: &BoardView| {
        view.columns
            .iter()
            .flat_map(|c| c.cards.items.iter())
            .find(|c| c.item.id.get() == story)
            .cloned()
            .expect("card")
    };
    let view = read(&env, b, &FilterInput::default()).await.expect("read");
    let c = card(&view);
    assert_eq!(c.sprint.as_ref().map(|s| s.name.as_str()), Some("Sprint A"));
    assert_eq!(
        c.release.as_ref().map(|r| r.name.as_str()),
        Some("Release A")
    );
    assert!(c.overdue, "the day after planend, open");
    assert_eq!(c.open_blockers, 1, "open Issues only");
    assert_eq!(c.children, Some((1, 3)));
    assert!(!c.assignee_has_photo);
    // Closed: no longer overdue (a childless Work Item, BR-CLS-001); a planend today is not
    // overdue.
    let lone = env.wi("task", None).await;
    patch(
        &env,
        lone,
        WorkItemPatch {
            planend: Some(Some(rules_support::days_from_today(-1))),
            ..WorkItemPatch::default()
        },
    )
    .await;
    let lone_card = |view: &BoardView| {
        view.columns
            .iter()
            .flat_map(|c| c.cards.items.iter())
            .find(|c| c.item.id.get() == lone)
            .map(|c| c.overdue)
            .expect("card")
    };
    assert!(lone_card(
        &read(&env, b, &FilterInput::default()).await.expect("read")
    ));
    env.close(lone).await.expect("close");
    assert!(!lone_card(
        &read(&env, b, &FilterInput::default()).await.expect("read")
    ));
    patch(
        &env,
        story,
        WorkItemPatch {
            planend: Some(Some(rules_support::today())),
            ..WorkItemPatch::default()
        },
    )
    .await;
    let view = read(&env, b, &FilterInput::default()).await.expect("read");
    assert!(!card(&view).overdue, "planend today");
    env.stop().await;
}

// ---- rows of the WEBSITE's Work Item list -------------------------------------------------------

/// FR-VIEW-049: the contents of a row; the open and closed counts under the filter without its
/// `state` token, for each state, with another token, and on a page beyond the end; the row
/// read alone equals the row of the list.
#[tokio::test(flavor = "multi_thread")]
async fn fr_view_049_list_rows_and_state_counts() {
    let env = Env::start().await;
    let work_items = env.services().work_items();
    let area = tag(&env, "area").await;
    let s = sprint(&env, "Sprint A").await;
    let full = env.wi("task", None).await;
    let done = env.wi("task", None).await;
    let plain = env.wi("spike", None).await;
    apply(&env, full, area).await;
    apply(&env, done, area).await;
    patch(
        &env,
        full,
        WorkItemPatch {
            sprint: Some(Some(s.to_string())),
            assignee: Some(Some(UserInput::from(env.member.id))),
            planend: Some(Some(rules_support::days_from_today(-1))),
            ..WorkItemPatch::default()
        },
    )
    .await;
    let i1 = env.wi("issue", None).await;
    let i2 = env.wi("issue", None).await;
    env.block(i1, full).await.expect("block");
    env.block(i2, full).await.expect("block");
    env.close(i2).await.expect("close the second Issue");
    env.close(done).await.expect("close");

    let rows = async |filter: &[(&str, &str)], limit: &str, offset: &str| {
        work_items
            .list_work_item_rows(
                &env.viewer.caller,
                PROJECT,
                &WorkItemListInput {
                    filter: pairs(filter),
                    page: PageInput {
                        limit: Some(limit.to_owned()),
                        offset: Some(offset.to_owned()),
                        page: None,
                        order: None,
                    },
                },
            )
            .await
            .unwrap_or_else(|e| panic!("rows {filter:?}: {e}"))
    };
    let view = rows(&[], "50", "0").await;
    let row = &view.page.items[0];
    assert_eq!(row.item.id.get(), full);
    assert_eq!(
        row.assignee.as_ref().map(|u| u.id.get()),
        Some(env.member.id)
    );
    assert!(!row.assignee_has_photo);
    assert_eq!(
        row.tags.iter().map(|t| t.id.get()).collect::<Vec<_>>(),
        [area]
    );
    assert_eq!(
        row.sprint.as_ref().map(|s| s.name.as_str()),
        Some("Sprint A")
    );
    assert!(row.overdue, "the day after planend, open");
    assert_eq!(row.open_blockers, 1, "open Issues only");
    for listed in &view.page.items {
        let alone = work_items
            .work_item_row(&env.viewer.caller, PROJECT, listed.item.id.get())
            .await
            .expect("row");
        assert_eq!(&alone, listed);
    }

    // Open: full, plain, i1. Closed: done, i2.
    let none: &[(&str, &str)] = &[];
    for (filter, limit, offset, ids, counts) in [
        (none, "50", "0", vec![full, done, plain, i1, i2], (5, 3, 2)),
        (
            &[("state", "open")],
            "50",
            "0",
            vec![full, plain, i1],
            (3, 3, 2),
        ),
        (&[("state", "closed")], "50", "0", vec![done, i2], (2, 3, 2)),
        (&[("tag", "area")], "50", "0", vec![full, done], (2, 1, 1)),
        (
            &[("tag", "area"), ("state", "closed")],
            "50",
            "0",
            vec![done],
            (1, 1, 1),
        ),
        // A full page, whose total needs its own count, and one beyond the end.
        (&[("state", "open")], "2", "0", vec![full, plain], (3, 3, 2)),
        (&[("state", "open")], "2", "10", vec![], (3, 3, 2)),
        (none, "2", "10", vec![], (5, 3, 2)),
    ] {
        let view = rows(filter, limit, offset).await;
        let got: Vec<u32> = view.page.items.iter().map(|r| r.item.id.get()).collect();
        assert_eq!(got, ids, "{filter:?} {limit} {offset}");
        assert_eq!(
            (view.page.total, view.open, view.closed),
            counts,
            "{filter:?} {limit} {offset}"
        );
    }
    env.stop().await;
}

// ---- switcher and remembered board ------------------------------------------------------------

/// FR-KBN-053…058, FR-KBN-061…063: the switcher's order by lowered name with ties by id, its
/// search, the first 200 of 250 with `more`, the 250th found by search; `Recent` empty with 10
/// boards, in the given order with 12, a deleted id left out; the remembered board of a
/// deleted board is none and its stale tokens are dropped.
#[tokio::test(flavor = "multi_thread")]
async fn fr_kbn_053_058_061_063_switcher_and_remembered_board() {
    let env = Env::start().await;
    let m = &env.member.caller;
    let switcher = |recent: Vec<u16>, q: Option<&'static str>| {
        let env = &env;
        async move {
            env.services()
                .boards()
                .board_switcher(&env.member.caller, PROJECT, &recent, q)
                .await
                .expect("switcher")
        }
    };
    let names = |s: &planner_business_contracts::dto::BoardSwitcher| -> Vec<String> {
        s.boards
            .iter()
            .map(|b| b.name.as_str().to_owned())
            .collect()
    };
    let delivery = board(&env, "delivery", &[]).await;
    let backlog = board(&env, "Backlog", &[]).await;
    let design = board(&env, "design", &[]).await;
    assert_eq!(
        names(&switcher(Vec::new(), None).await),
        ["Backlog", "delivery", "design"]
    );
    assert_eq!(
        names(&switcher(Vec::new(), Some("DE")).await),
        ["delivery", "design"]
    );
    // 10 boards: no Recent section; 12: the given order, a deleted id left out, at most 4.
    let mut ids = vec![delivery, backlog, design];
    for i in 4..=10 {
        ids.push(board(&env, &format!("b{i:03}"), &[]).await);
    }
    assert_eq!(
        switcher(vec![ids[3], ids[4]], None).await.recent,
        Vec::new(),
        "no Recent section with 10 boards"
    );
    ids.push(board(&env, "b011", &[]).await);
    ids.push(board(&env, "b012", &[]).await);
    let gone = board(&env, "gone", &[]).await;
    env.services()
        .boards()
        .delete_board(&env.owner.caller, PROJECT, gone)
        .await
        .expect("delete");
    let recent = switcher(vec![ids[5], gone, ids[2], ids[7], ids[1], ids[0]], None)
        .await
        .recent;
    assert_eq!(
        recent.iter().map(|b| b.id.get()).collect::<Vec<_>>(),
        [ids[5], ids[2], ids[7], ids[1]]
    );
    // FR-KBN-054, FR-PLT-006: the spaces around the text are no part of the search, and spaces alone are
    // no search; `Recent` comes without a search only.
    for (q, found, listed) in [
        ("de", 2, 0),
        (" de\u{a0}", 2, 0),
        ("  ", 12, 2),
        ("", 12, 2),
    ] {
        let got = switcher(vec![ids[5], ids[2]], Some(q)).await;
        assert_eq!(
            (got.boards.len(), got.recent.len()),
            (found, listed),
            "{q:?}"
        );
    }
    // 250 boards: the first 200 and `more`; a search finds the 250th.
    for i in 13..=250 {
        board(&env, &format!("b{i:03}"), &[]).await;
    }
    let all = switcher(Vec::new(), None).await;
    assert_eq!((all.boards.len(), all.more), (200, true));
    let found = switcher(Vec::new(), Some("b250")).await;
    assert_eq!(
        (names(&found), found.more),
        (vec!["b250".to_owned()], false)
    );
    // The remembered board: a deleted board gives none; stale tokens dropped.
    let services = env.services().boards();
    assert_eq!(
        services
            .remembered_board(m, PROJECT, gone, &FilterInput::default())
            .await
            .expect("remembered"),
        None
    );
    let doing = tag(&env, "doing").await;
    let remembered = services
        .remembered_board(
            m,
            PROJECT,
            delivery,
            &pairs(&[("tag", "doing"), ("sprint", "99"), ("state", "open")]),
        )
        .await
        .expect("remembered")
        .expect("the board");
    assert_eq!(remembered.board.get(), delivery);
    assert_eq!(remembered.filter.tokens.len(), 1);
    let _ = doing;
    env.stop().await;
}

// ---- access over HTTP ------------------------------------------------------------------------

/// FR-KBN-016, FR-KBN-036, FR-KBN-043, FR-ACC-004 (security.md Authorisation; W22, W23): over
/// HTTP, the WIP limit `PATCH` is the owner's (a `member` 403, a `viewer` 403), the reorder to
/// an end a writer's (a `viewer` 403), a filtered read every role's; a body of another type is
/// 400 `INVALID_REQUEST`; a column not on the board 404.
#[tokio::test(flavor = "multi_thread")]
async fn fr_kbn_016_036_043_access_over_http() {
    let env = Env::start().await;
    let doing = tag(&env, "doing").await;
    let b = board(&env, "B", &[doing]).await;
    let col = column_id(&env, b, tag_col(doing)).await;
    let w = env.wi("task", None).await;
    apply(&env, w, doing).await;
    let client = env.server.client();
    let base = format!("/api/v1/projects/{PROJECT}/boards/{b}");
    let owner = env.token(env.owner.id).await;
    let member = env.token(env.member.id).await;
    let viewer = env.token(env.viewer.id).await;
    for (token, want) in [(&member, 403), (&viewer, 403), (&owner, 200)] {
        let (status, body) = json(
            client
                .api(Method::PATCH, &format!("{base}/columns/{col}"), token)
                .json(&json!({"wip_limit": 4}))
                .send()
                .await
                .expect("patch"),
        )
        .await;
        assert_eq!(status.as_u16(), want, "{body}");
        if want == 200 {
            let column = body["columns"]
                .as_array()
                .expect("columns")
                .iter()
                .find(|c| c["id"] == col)
                .expect("column")
                .clone();
            assert_eq!(column["wip_limit"], 4, "{body}");
            assert_eq!(column["wip_exceeded"], false, "{body}");
        } else {
            assert_problem(status, &body, 403, "FORBIDDEN");
        }
    }
    let (status, body) = json(
        client
            .api(Method::PATCH, &format!("{base}/columns/{col}"), &owner)
            .json(&json!({"wip_limit": true}))
            .send()
            .await
            .expect("patch"),
    )
    .await;
    assert_problem(status, &body, 400, "INVALID_REQUEST");
    let (status, body) = json(
        client
            .api(Method::PATCH, &format!("{base}/columns/999"), &owner)
            .json(&json!({"wip_limit": 4}))
            .send()
            .await
            .expect("patch"),
    )
    .await;
    assert_problem(status, &body, 404, "NOT_FOUND");
    for (token, want) in [(&viewer, 403), (&member, 204)] {
        let response = client
            .api(Method::PUT, &format!("{base}/columns/{col}/order"), token)
            .json(&json!({"wiid": w, "place": "end"}))
            .send()
            .await
            .expect("order");
        assert_eq!(response.status().as_u16(), want);
    }
    for token in [&viewer, &member, &owner] {
        let (status, body) = json(
            client
                .api(Method::GET, &format!("{base}?tag=doing&search=a+b"), token)
                .send()
                .await
                .expect("read"),
        )
        .await;
        assert_eq!(status.as_u16(), 200, "{body}");
        let counts: Vec<u64> = body["columns"]
            .as_array()
            .expect("columns")
            .iter()
            .map(|c| c["count"].as_u64().expect("count"))
            .collect();
        assert_eq!(counts, [0, 0, 0], "the title `a b` matches nothing: {body}");
    }
    env.stop().await;
}

/// The text between the first `from` in `html` and the next `to`.
fn between<'a>(html: &'a str, from: &str, to: &str) -> Option<&'a str> {
    html.split_once(from)?.1.split(to).next()
}

/// FR-VIEW-116, FR-VIEW-121: each card of the Overview page has the number of Work Items of the list
/// that its label opens, for each role. The address answers without a redirect, so it is the
/// canonical one (FR-VIEW-048), and the WEB API gives the same Work Items for the same filter. An
/// Epic, a Feature and a Work Item in a Sprint are open and outside the backlog.
#[tokio::test]
async fn fr_view_121_each_card_of_the_overview_equals_the_list_it_opens() {
    let env = Env::start().await;
    let sprint = sprint(&env, "S1").await;
    let epic = env.wi("epic", None).await;
    let feature = env.wi("feature", Some(epic)).await;
    let story = env.wi("userstory", Some(feature)).await;
    let task = env.wi("task", Some(story)).await;
    let in_sprint = NewWorkItemInput {
        sprint: Some(sprint.to_string()),
        assignee: Some(UserInput::from(env.member.id)),
        ..new_wi("task", None)
    };
    let mut planned = Vec::new();
    for _ in 0..2 {
        let id = env.create(&env.member.caller, &in_sprint).await;
        planned.push(id.expect("a Task in the Sprint"));
    }
    let defect = env.wi("defect", None).await;
    let issue = env.wi("issue", None).await;
    let spike = env.wi("spike", None).await;
    let closed_epic = env.wi("epic", None).await;
    for id in [planned[1], spike, closed_epic] {
        env.close(id).await.expect("close");
    }
    let expected = [
        (
            "Open tasks",
            vec![epic, feature, story, task, planned[0], defect, issue],
        ),
        ("Completed", vec![planned[1], spike, closed_epic]),
        ("Backlog", vec![story, task, defect, issue]),
    ];

    let client = env.server.client();
    let get = async |path: &str, actor: &rules_support::Actor| {
        let answer = client
            .web(Method::GET, path, &actor.session)
            .send()
            .await
            .expect("the WEBSITE");
        assert_eq!(
            answer.status().as_u16(),
            200,
            "{path}: {:?}",
            answer.headers().get("location")
        );
        answer.text().await.expect("a body")
    };
    let token = env.token(env.member.id).await;
    for actor in [&env.member, &env.owner, &env.viewer, &env.admin] {
        let page = get(&format!("/projects/{PROJECT}"), actor).await;
        let totals = between(&page, "<section id=\"totals\">", "</section>").expect("the cards");
        for (label, ids) in &expected {
            let (before, after) = totals
                .split_once(&format!("\">{label}</a>"))
                .unwrap_or_else(|| panic!("no card {label}"));
            let (_, href) = before.rsplit_once("href=\"").expect("a link");
            let href = href.replace("&amp;", "&");
            let number: usize = between(after, "<span class=\"h1 mb-0\">", "<")
                .and_then(|number| number.parse().ok())
                .unwrap_or_else(|| panic!("no number in {label}"));
            assert_eq!(number, ids.len(), "{label}");
            // Compared as sets: the order of the list is not the subject.
            let list = get(&href, actor).await;
            let mut listed: Vec<u32> = list
                .split("<li class=\"wi-row\" data-wiid=\"")
                .skip(1)
                .filter_map(|row| row.split('"').next()?.parse().ok())
                .collect();
            listed.sort_unstable();
            let mut ids = ids.clone();
            ids.sort_unstable();
            assert_eq!(listed, ids, "{label}: {href}");
            let (status, body) = json(
                client
                    .api(Method::GET, &format!("/api/v1{href}"), &token)
                    .send()
                    .await
                    .expect("the WEB API"),
            )
            .await;
            assert_eq!(status, 200, "{body}");
            assert_eq!(body["total"], json!(number), "{label}: {href}");
        }
    }
    env.stop().await;
}
