//! Pagination by `limit` and `offset` through the real server (testing.md › Pagination tests;
//! overview.md FR-PLT-023…033, FR-PLT-039, FR-PLT-040, kanban-boards.md FR-KBN-034, FR-KBN-035, FR-KBN-050, FR-KBN-061;
//! web-api.md › Pagination, Board column pages, List pages).
//!
//! The lower layers prove their own rules with fakes. These tests prove what only the whole stack
//! shows: that the page of an address is the interval of the rows in MariaDB, with the total
//! under the filter, on `/api/v1` and on the WEBSITE, and that a write changes the pages.

#![allow(
    clippy::too_many_lines,
    reason = "a rule test walks its acceptance scenarios end to end"
)]

use crate::{rules_support, support};

use planner_business_contracts::dto::{
    BoardReadInput, ColumnOrderInput, NewBoardInput, NewCommentInput, NewReleaseInput,
    NewSprintInput, NewTagInput, PlanningListInput, ReleaseInput,
};
use planner_business_contracts::services::audit::IAuditService as _;
use planner_business_contracts::services::boards::IBoardService;
use planner_business_contracts::services::comments::ICommentService;
use planner_business_contracts::services::registry::IServices;
use planner_business_contracts::services::releases::IReleaseService;
use planner_business_contracts::services::sprints::ISprintService;
use planner_business_contracts::services::tags::ITagService;
use planner_domain::enums::BoardColumnKind;
use rules_support::{Env, PROJECT, json, named};
use serde_json::{Value, json};
use support::{Method, PUBLIC_URL, SessionFixture, TokenFixture, session_cookie, set_cookie};

/// The page size that the addresses of these tests choose, and the cards of a load of a column
/// (FR-PLT-033, FR-PLT-040).
const PAGE: usize = 50;

// ---- fixtures --------------------------------------------------------------------------------

async fn tags(env: &Env, count: usize) -> Vec<u16> {
    let mut ids = Vec::with_capacity(count);
    for i in 1..=count {
        let input = NewTagInput {
            name: Some(format!("tag-{i:03}")),
            ..NewTagInput::default()
        };
        let tag = env
            .services()
            .tags()
            .create_tag(&env.member.caller, PROJECT, &input)
            .await
            .unwrap_or_else(|e| panic!("create tag {i}: {e}"));
        ids.push(tag.id.get());
    }
    ids
}

async fn sprints(env: &Env, count: usize) -> Vec<u16> {
    let mut ids = Vec::with_capacity(count);
    for i in 1..=count {
        let input = NewSprintInput {
            name: Some(format!("sprint-{i:03}")),
            goal: None,
            startdt: Some("2026-01-01".to_owned()),
            enddt: Some("2026-01-14".to_owned()),
        };
        let view = env
            .services()
            .sprints()
            .create_sprint(&env.member.caller, PROJECT, &input)
            .await
            .unwrap_or_else(|e| panic!("create sprint {i}: {e}"));
        ids.push(view.sprint.id.get());
    }
    ids
}

async fn releases(env: &Env, count: usize) -> Vec<u16> {
    let mut ids = Vec::with_capacity(count);
    for i in 1..=count {
        let input = NewReleaseInput {
            name: Some(format!("release-{i:03}")),
            ..NewReleaseInput::default()
        };
        let view = env
            .services()
            .releases()
            .create_release(&env.member.caller, PROJECT, &input)
            .await
            .unwrap_or_else(|e| panic!("create release {i}: {e}"));
        ids.push(view.release.id.get());
    }
    ids
}

async fn boards(env: &Env, count: usize) -> Vec<u16> {
    let mut ids = Vec::with_capacity(count);
    for i in 1..=count {
        let input = NewBoardInput {
            name: Some(format!("board-{i:03}")),
            tags: Vec::new(),
        };
        let board = env
            .services()
            .boards()
            .create_board(&env.owner.caller, PROJECT, &input)
            .await
            .unwrap_or_else(|e| panic!("create board {i}: {e}"));
        ids.push(board.id.get());
    }
    ids
}

async fn work_items(env: &Env, kind: &str, parent: Option<u32>, count: usize) -> Vec<u32> {
    let mut ids = Vec::with_capacity(count);
    for _ in 0..count {
        ids.push(env.wi(kind, parent).await);
    }
    ids
}

async fn comments(env: &Env, wi: u32, count: usize) -> Vec<u32> {
    let mut ids = Vec::with_capacity(count);
    for i in 1..=count {
        let input = NewCommentInput {
            kind: Some("NOTE".to_owned()),
            text: Some(format!("comment {i}")),
        };
        let view = env
            .services()
            .comments()
            .create_comment(&env.member.caller, PROJECT, wi, &input)
            .await
            .unwrap_or_else(|e| panic!("create comment {i}: {e}"));
        ids.push(view.comment.id.get());
    }
    ids
}

// ---- /api/v1 ---------------------------------------------------------------------------------

/// `GET path` on `/api/v1` with `token`: the status and the body.
async fn api(env: &Env, token: &TokenFixture, path: &str) -> (u16, Value) {
    let response = env
        .server
        .client()
        .api(Method::GET, &format!("/api/v1{path}"), token)
        .send()
        .await
        .unwrap_or_else(|e| panic!("GET {path}: {e}"));
    let (status, body) = json(response).await;
    (status.as_u16(), body)
}

/// A 200 page of `path`: its items, its total and the interval applied. The body holds exactly
/// the four members of web-api.md Pagination.
async fn api_page(env: &Env, token: &TokenFixture, path: &str) -> (Vec<Value>, u64, u64, u64) {
    let (status, body) = api(env, token, path).await;
    assert_eq!(status, 200, "{path}: {body}");
    let mut members: Vec<&str> = body
        .as_object()
        .expect("an object")
        .keys()
        .map(String::as_str)
        .collect();
    members.sort_unstable();
    assert_eq!(members, ["items", "limit", "offset", "total"], "{path}");
    let number = |name: &str| {
        body[name]
            .as_u64()
            .unwrap_or_else(|| panic!("{path}: {name}"))
    };
    (
        body["items"].as_array().expect("items").clone(),
        number("total"),
        number("limit"),
        number("offset"),
    )
}

fn ids(items: &[Value]) -> Vec<u32> {
    items
        .iter()
        .map(|item| {
            let id = item["id"].as_u64().expect("an id");
            u32::try_from(id).expect("a 32-bit id")
        })
        .collect()
}

/// overview.md, acceptance criteria of FR-PLT-024 and FR-PLT-025: 120 Work Items, of which 60
/// open, by `limit` and `offset`, with and without a filter; the refusals name each value.
#[tokio::test(flavor = "multi_thread")]
async fn fr_plt_024_025_026_work_items_by_offset_over_http() {
    let env = Env::start().await;
    let all = work_items(&env, "task", None, 120).await;
    for wi in all.iter().skip(1).step_by(2) {
        env.close(*wi).await.expect("close");
    }
    let open: Vec<u32> = all.iter().copied().step_by(2).collect();
    let token = env.token(env.viewer.id).await;
    let list = format!("/projects/{PROJECT}/workitems");

    for (query, want, limit, offset) in [
        ("", &all[..100], 100, 0),
        ("?limit=50&offset=100", &all[100..], 50, 100),
        ("?limit=50&offset=120", &[][..], 50, 120),
        ("?offset=500", &[][..], 100, 500),
        ("?limit=1", &all[..1], 1, 0),
        ("?limit=1000", &all[..], 1_000, 0),
        // Above 2^64 - 1: read as 2^64 - 1, not refused.
        (
            "?offset=999999999999999999999999999999",
            &[][..],
            100,
            u64::MAX,
        ),
    ] {
        let (items, total, l, o) = api_page(&env, &token, &format!("{list}{query}")).await;
        assert_eq!(ids(&items), want, "{query}");
        assert_eq!((total, l, o), (120, limit, offset), "{query}");
    }

    // Under a filter the offset counts, and the total is of, the filtered Work Items.
    let mut descending = open.clone();
    descending.reverse();
    for (order, want) in [("asc", &open), ("desc", &descending)] {
        let mut seen = Vec::new();
        for (offset, len) in [(0, 25), (25, 25), (50, 10), (60, 0)] {
            let query = format!("{list}?state=open&order={order}&limit=25&offset={offset}");
            let (items, total, ..) = api_page(&env, &token, &query).await;
            assert_eq!((items.len(), total), (len, 60), "{query}");
            seen.extend(ids(&items));
        }
        assert_eq!(&seen, want, "{order}: every open Work Item exactly once");
    }

    let (status, body) = api(&env, &token, &format!("{list}?limit=0&offset=-1")).await;
    assert_eq!((status, &body["code"]), (400, &json!("VALIDATION_FAILED")));
    assert_eq!(
        body["errors"],
        json!([
            {"field": "limit", "code": "OUT_OF_RANGE", "requirement": "FR-PLT-024", "value": "0"},
            {"field": "offset", "code": "OUT_OF_RANGE", "requirement": "FR-PLT-024", "value": "-1"},
        ])
    );
    let (status, body) = api(&env, &token, &format!("{list}?limit=1001&offset=x")).await;
    assert_eq!(status, 400);
    assert_eq!(
        body["errors"],
        json!([
            {"field": "limit", "code": "OUT_OF_RANGE", "requirement": "FR-PLT-024", "value": "1001"},
            {"field": "offset", "code": "MALFORMED", "requirement": "FR-PLT-024", "value": "x"},
        ])
    );
    // No cursor: `after` is no field of the filter.
    let (status, body) = api(&env, &token, &format!("{list}?after=1")).await;
    assert_eq!(status, 400);
    assert_eq!(
        body["errors"],
        json!([{"field": "after", "code": "UNKNOWN_FIELD", "requirement": "FR-VIEW-036"}])
    );
    env.stop().await;
}

/// FR-PLT-023, FR-PLT-025, FR-PLT-026: every other list of `/api/v1`, read in intervals of two,
/// gives each element once, in its order and in the reverse one, always with the true total; an
/// offset at the total gives none. `total` counts what the caller may consult only.
#[tokio::test(flavor = "multi_thread")]
async fn fr_plt_023_025_026_every_list_by_offset_over_http() {
    let env = Env::start().await;
    tags(&env, 5).await;
    sprints(&env, 5).await;
    releases(&env, 5).await;
    let board = boards(&env, 5).await[0];
    let wi = work_items(&env, "task", None, 5).await[0];
    comments(&env, wi, 5).await;
    // Two projects of the owner's, one of the member's.
    env.server
        .create_project(&env.admin.session, "q", &[env.owner.id])
        .await;
    let owner = env.token(env.owner.id).await;
    let member = env.token(env.member.id).await;

    let p = format!("/projects/{PROJECT}");
    let open = env
        .services()
        .boards()
        .get_board(
            &env.member.caller,
            PROJECT,
            board,
            &BoardReadInput::default(),
        )
        .await
        .expect("board")
        .columns[0]
        .id
        .get();
    for (path, ordered) in [
        ("/projects".to_owned(), true),
        (format!("{p}/members"), true),
        (format!("{p}/workitems/{wi}/comments"), true),
        (format!("{p}/tags"), true),
        (format!("{p}/sprints"), true),
        (format!("{p}/releases"), true),
        (format!("{p}/boards"), true),
        (format!("{p}/audit"), true),
        (format!("{p}/boards/{board}/columns/{open}/cards"), false),
    ] {
        let (whole, total, limit, offset) =
            api_page(&env, &owner, &format!("{path}?limit=1000")).await;
        assert_eq!((limit, offset), (1_000, 0), "{path}");
        assert_eq!(whole.len() as u64, total, "{path}");
        let least = if path == "/projects" { 2 } else { 3 };
        assert!(total >= least, "{path}: {total} elements");
        let orders: &[&str] = if ordered { &["asc", "desc"] } else { &[""] };
        for order in orders {
            let mut seen = Vec::new();
            for offset in (0..=total).step_by(2) {
                let mut query = format!("{path}?limit=2&offset={offset}");
                if !order.is_empty() {
                    query = format!("{query}&order={order}");
                }
                let (items, of, ..) = api_page(&env, &owner, &query).await;
                assert_eq!(of, total, "{query}");
                assert_eq!(items.len() as u64, (total - offset).min(2), "{query}");
                seen.extend(items);
            }
            let mut want = whole.clone();
            if *order == "desc" {
                want.reverse();
            }
            assert_eq!(seen, want, "{path} {order}");
        }
        let (items, of, ..) = api_page(&env, &owner, &format!("{path}?offset={total}")).await;
        assert_eq!((items.len(), of), (0, total), "{path}");
        if !path.ends_with("cards") {
            // No cursor. On a filtered list `after` is a key of the filter, which has no such field.
            let filtered = match path.rsplit('/').next() {
                Some("sprints") => Some("FR-SPR-039"),
                Some("releases") => Some("FR-REL-031"),
                Some("tags") => Some("FR-TAG-022"),
                Some("members") => Some("FR-ACC-028"),
                Some("audit") => Some("FR-AUD-024"),
                Some("boards") => Some("FR-KBN-085"),
                Some("projects") => Some("FR-PRJ-032"),
                _ => None,
            };
            let (status, body) = api(&env, &owner, &format!("{path}?after=1")).await;
            assert_eq!(status, 400, "{path}?after=1: {body}");
            if let Some(requirement) = filtered {
                assert_eq!(body["code"], "VALIDATION_FAILED", "{path}?after=1");
                assert_eq!(
                    body["errors"],
                    json!([{"field": "after", "code": "UNKNOWN_FIELD", "requirement": requirement}]),
                    "{path}?after=1"
                );
            } else {
                assert_eq!(body["code"], "INVALID_REQUEST", "{path}?after=1");
            }
            let (status, body) = api(&env, &owner, &format!("{path}?offset=0&offset=1")).await;
            assert_eq!(status, 400, "{path}, two offsets: {body}");
            assert_eq!(body["code"], "INVALID_REQUEST", "{path}, two offsets");
        }
    }
    let (items, total, ..) = api_page(&env, &member, "/projects").await;
    assert_eq!((items.len(), total), (1, 1), "the member's project only");
    assert_eq!(items[0]["name"], PROJECT);
    env.stop().await;
}

// ---- the board -------------------------------------------------------------------------------

/// The Work Item id of each card of `html`, in order. The body of a card repeats `data-wiid`, so
/// only the card's own element counts.
fn cards(html: &str) -> Vec<u32> {
    html.split("<li class=\"card board-card\" data-wiid=\"")
        .skip(1)
        .map(|rest| {
            let id = rest.split('"').next().expect("a closing quote");
            id.parse().expect("a Work Item id")
        })
        .collect()
}

/// FR-PLT-033, FR-KBN-034, FR-KBN-035, FR-KBN-050 (web-api.md Board column pages): the cards of
/// a column by offset, in card order and under the filter, on `/api/v1` and on the WEBSITE; the
/// board read's `count` is the total of its first page. The board read takes no `limit`, `offset`
/// or `order`, and the cards no `order`: each is an unknown field.
#[tokio::test(flavor = "multi_thread")]
async fn fr_plt_033_fr_kbn_034_035_050_column_cards_by_offset() {
    let env = Env::start().await;
    let board = boards(&env, 1).await[0];
    let mut order = Vec::new();
    // Every sixth card is an Issue: 24 of 144, which the filter leaves out.
    for i in 0..144 {
        let kind = if i % 6 == 5 { "issue" } else { "task" };
        order.push((env.wi(kind, None).await, kind));
    }
    let view = env
        .services()
        .boards()
        .get_board(
            &env.member.caller,
            PROJECT,
            board,
            &BoardReadInput::default(),
        )
        .await
        .expect("board");
    let column = view
        .columns
        .iter()
        .find(|c| c.kind == BoardColumnKind::Open)
        .expect("the open column")
        .id
        .get();
    // Card order unlike the ids: reversed.
    order.reverse();
    env.services()
        .boards()
        .reorder_column(
            &env.member.caller,
            PROJECT,
            board,
            column,
            &ColumnOrderInput {
                wiids: order.iter().map(|(id, _)| id.to_string()).collect(),
                ..ColumnOrderInput::default()
            },
        )
        .await
        .expect("reorder");
    let whole: Vec<u32> = order.iter().map(|(id, _)| *id).collect();
    let tasks: Vec<u32> = order
        .iter()
        .filter(|(_, kind)| *kind == "task")
        .map(|(id, _)| *id)
        .collect();
    assert_eq!((whole.len(), tasks.len()), (144, 120));

    let token = env.token(env.viewer.id).await;
    let read = format!("/projects/{PROJECT}/boards/{board}");
    let page = format!("{read}/columns/{column}/cards");
    for (filter, want) in [("", &whole), ("kind=task", &tasks)] {
        let total = want.len() as u64;
        let (status, body) = api(&env, &token, &format!("{read}?{filter}")).await;
        assert_eq!(status, 200, "{body}");
        let shown = body["columns"]
            .as_array()
            .expect("columns")
            .iter()
            .find(|c| c["id"] == column)
            .expect("the open column");
        assert_eq!(shown["count"], total, "{filter}");
        assert_eq!(shown["cards"]["total"], total, "{filter}");
        assert_eq!(shown["cards"]["limit"], 50, "{filter}");
        assert_eq!(shown["cards"]["offset"], 0, "{filter}");
        let first = shown["cards"]["items"].as_array().expect("cards");
        assert_eq!(ids(first), want[..50], "{filter}");
        // Without a limit, the 50 cards that the board shows first.
        let query = format!("{page}?{filter}");
        let (items, _, limit, _) = api_page(&env, &token, query.trim_end_matches('?')).await;
        assert_eq!((items.as_slice(), limit), (first.as_slice(), 50), "{query}");
        for offset in [0, 50, 100, want.len(), 500] {
            let query = format!("{page}?{filter}&limit=50&offset={offset}");
            let query = query.replace("?&", "?");
            let (items, of, ..) = api_page(&env, &token, &query).await;
            let from = offset.min(want.len());
            let to = (offset + 50).min(want.len());
            assert_eq!(ids(&items), want[from..to], "{query}");
            assert_eq!(of, total, "{query}");
        }
    }

    // The WEBSITE: 50 cards and the offset of the next load, then the end line.
    let site = Site::new(&env, &env.member.session);
    for (offset, next) in [(50, Some(100)), (100, None), (120, None)] {
        let html = site.ok(&format!("{page}?kind=task&offset={offset}")).await;
        let to = (offset + PAGE).min(120);
        assert_eq!(cards(&html), tasks[offset..to], "{offset}");
        assert!(!html.contains("class=\"pagination"), "{offset}: no block");
        if let Some(next) = next {
            assert!(html.contains("Load more"), "{offset}");
            assert!(
                html.contains(&format!("hx-vals='{{\"offset\": \"{next}\"}}'")),
                "{offset}: {html}"
            );
            assert!(
                html.contains(&attribute("hx-get", &format!("{page}?kind=task"))),
                "{offset}: the filter is kept"
            );
        } else {
            assert!(!html.contains("Load more"), "{offset}");
            assert!(html.contains("Showing all Work Items"), "{offset}");
        }
    }
    let html = site.ok(&format!("{read}?kind=task")).await;
    assert!(!html.contains("class=\"pagination"), "FR-PLT-033");

    // Unknown parameters, on their own and with a filter, named all together.
    for (path, parameters) in [
        (&read, &["limit", "offset", "order"][..]),
        (&page, &["order"][..]),
    ] {
        for filter in ["", "kind=task&"] {
            for parameter in parameters {
                let value = if *parameter == "order" { "asc" } else { "1" };
                let query = format!("{path}?{filter}{parameter}={value}");
                let (status, body) = api(&env, &token, &query).await;
                assert_eq!(status, 400, "{query}: {body}");
                assert_eq!(body["code"], "VALIDATION_FAILED", "{query}");
                assert_eq!(
                    body["errors"],
                    json!([{
                        "field": parameter,
                        "code": "UNKNOWN_FIELD",
                        "requirement": "FR-VIEW-036"
                    }]),
                    "{query}"
                );
            }
        }
    }
    let (status, body) = api(&env, &token, &format!("{read}?limit=1&offset=1&order=asc")).await;
    assert_eq!(status, 400);
    let refused: Vec<&str> = body["errors"]
        .as_array()
        .expect("errors")
        .iter()
        .map(|e| e["field"].as_str().expect("a field"))
        .collect();
    assert_eq!(refused, ["limit", "offset", "order"]);
    env.stop().await;
}

// ---- the WEBSITE -----------------------------------------------------------------------------

/// The WEBSITE as the browser of one session sees it.
struct Site<'a> {
    client: support::TestClient,
    session: &'a SessionFixture,
}

/// An answer of the WEBSITE: status, headers read by the tests, body.
struct Answer {
    status: u16,
    location: Option<String>,
    refresh: Option<String>,
    replace_url: Option<String>,
    redirect: Option<String>,
    body: String,
}

impl Answer {
    async fn of(response: support::Response) -> Self {
        let header = |name: &str| {
            response
                .headers()
                .get(name)
                .map(|v| v.to_str().expect("ASCII").to_owned())
        };
        Self {
            status: response.status().as_u16(),
            location: header("location"),
            refresh: header("hx-refresh"),
            replace_url: header("hx-replace-url"),
            redirect: header("hx-redirect"),
            body: response.text().await.expect("a body"),
        }
    }
}

impl<'a> Site<'a> {
    fn new(env: &Env, session: &'a SessionFixture) -> Self {
        Self {
            client: env.server.client(),
            session,
        }
    }

    async fn get(&self, path: &str) -> Answer {
        let response = self
            .client
            .web(Method::GET, path, self.session)
            .send()
            .await
            .unwrap_or_else(|e| panic!("GET {path}: {e}"));
        Answer::of(response).await
    }

    /// The body of a 200 answer to `GET path`.
    async fn ok(&self, path: &str) -> String {
        let answer = self.get(path).await;
        assert_eq!(answer.status, 200, "{path}: {}", answer.body);
        answer.body
    }

    /// Asserts that `GET path` is a 303 to `location`.
    async fn redirects(&self, path: &str, location: &str) {
        let answer = self.get(path).await;
        assert_eq!(answer.status, 303, "{path}: {}", answer.body);
        assert_eq!(answer.location.as_deref(), Some(location), "{path}");
    }

    /// An htmx write sent from the page `current`.
    async fn write(
        &self,
        method: Method,
        path: &str,
        current: &str,
        fields: &[(&str, &str)],
    ) -> Answer {
        let request = if method == Method::DELETE {
            self.client.web(method, path, self.session)
        } else {
            self.client.web_form(method, path, self.session, fields)
        };
        let response = request
            .header("hx-request", "true")
            .header("hx-current-url", format!("{PUBLIC_URL}{current}"))
            .send()
            .await
            .unwrap_or_else(|e| panic!("write {path}: {e}"));
        Answer::of(response).await
    }
}

/// The attribute `name` holding `address`, as the templates escape it.
fn attribute(name: &str, address: &str) -> String {
    format!("{name}=\"{}\"", address.replace('&', "&#38;"))
}

/// The page control's link `label` of `html` leads to `address`; `None`: it is disabled.
#[track_caller]
fn assert_link(html: &str, label: &str, address: Option<&str>) {
    let text = address.map_or_else(
        || format!("aria-disabled=\"true\" aria-label=\"{label}\""),
        |address| format!("{} aria-label=\"{label}\"", attribute("href", address)),
    );
    assert!(html.contains(&text), "{text} is not in {html}");
}

/// The summary of the block (FR-PLT-029).
#[track_caller]
fn assert_summary(html: &str, summary: &str) {
    assert!(
        html.contains(&format!(
            "<p class=\"m-0 me-auto text-secondary\">{summary}</p>"
        )),
        "{summary} is not in {html}"
    );
}

/// The part of `html` from `start` to the next `end`.
#[track_caller]
fn between<'h>(html: &'h str, start: &str, end: &str) -> &'h str {
    let rest = html
        .split_once(start)
        .unwrap_or_else(|| panic!("no {start} in {html}"))
        .1;
    rest.split_once(end)
        .unwrap_or_else(|| panic!("no {end} after {start}"))
        .0
}

/// The rows of the list of `html`, which every list but that of Work Items has (FR-SPR-045,
/// FR-PLT-041).
#[track_caller]
fn rows(html: &str) -> usize {
    between(html, " data-plan-list ", "</section>")
        .matches("<li class=\"wi-row\" data-plan-row ")
        .count()
}

/// The Work Item ids of the rows of the Work Item list page `html` (FR-VIEW-049).
fn list_ids(html: &str) -> Vec<u32> {
    row_ids(between(html, "id=\"wi-rows\"", "</section>"))
}

/// The Work Item ids of the rows of `html`, of the list or of an item page (FR-VIEW-076).
fn row_ids(html: &str) -> Vec<u32> {
    html.split("<li class=\"wi-row\" data-wiid=\"")
        .skip(1)
        .map(|row| {
            let id = row.split_once('"').expect("the end of the id").0;
            id.parse().expect("a Work Item id")
        })
        .collect()
}

/// overview.md, acceptance criteria of FR-PLT-027…032 and FR-PLT-040: the Work Item list filtered to
/// 60 of 120 Work Items, 50 shown per page: the summary, the page control, page 2 with the filter and the order kept, 303 to
/// the last page beyond it, and the page as it is after a deletion.
#[tokio::test(flavor = "multi_thread")]
async fn fr_plt_027_032_the_work_item_list_in_pages() {
    let env = Env::start().await;
    let all = work_items(&env, "task", None, 120).await;
    for wi in all.iter().skip(1).step_by(2) {
        env.close(*wi).await.expect("close");
    }
    let open: Vec<u32> = all.iter().copied().step_by(2).collect();
    let site = Site::new(&env, &env.member.session);
    let list = format!("/projects/{PROJECT}/workitems");

    let filtered = format!("{list}?state=open&limit=50");
    let second = format!("{filtered}&page=2");
    let html = site.ok(&filtered).await;
    assert_eq!(list_ids(&html), open[..50]);
    assert_summary(&html, "60 records, 2 pages");
    assert_link(&html, "Previous page", None);
    assert_link(&html, "Next page", Some(&second));
    assert!(html.contains("aria-label=\"Page 1\" aria-current=\"page\""));

    let html = site.ok(&second).await;
    assert_eq!(list_ids(&html), open[50..]);
    assert_summary(&html, "60 records, 2 pages");
    assert_link(&html, "Previous page", Some(&filtered));
    assert_link(&html, "Page 1", Some(&filtered));
    assert_link(&html, "Next page", None);
    assert!(html.contains("aria-label=\"Page 2\" aria-current=\"page\""));

    // The order is kept with the filter.
    let mut descending = open.clone();
    descending.reverse();
    let html = site
        .ok(&format!("{list}?state=open&order=desc&limit=50&page=2"))
        .await;
    assert_eq!(list_ids(&html), descending[50..]);
    assert_link(
        &html,
        "Page 1",
        Some(&format!("{list}?state=open&order=desc&limit=50")),
    );

    // Unfiltered: three pages of 50, or two of 100, the size when none is chosen.
    let html = site.ok(&format!("{list}?limit=50&page=3")).await;
    assert_eq!(list_ids(&html), all[100..]);
    assert_summary(&html, "120 records, 3 pages");
    let html = site.ok(&list).await;
    assert_eq!(list_ids(&html), all[..100]);
    assert_summary(&html, "120 records, 2 pages");
    assert!(html.contains(">100 per page</button>"));
    assert_link(&html, "Next page", Some(&format!("{list}?page=2")));
    let html = site.ok(&format!("{list}?page=2")).await;
    assert_eq!(list_ids(&html), all[100..]);
    // Another size that the rule accepts, and those that it refuses (FR-PLT-039).
    let html = site.ok(&format!("{list}?limit=75")).await;
    assert_eq!(list_ids(&html), all[..75]);
    assert!(html.contains(">75 per page</button>"));
    for limit in ["0", "1001", "abc", ""] {
        let refused = site.get(&format!("{list}?limit={limit}")).await;
        assert_eq!(refused.status, 400, "{limit:?}");
        assert!(
            refused
                .body
                .contains("Enter a whole number from 1 to 1000.")
        );
    }

    // Beyond the last page, and the canonical address of page 1.
    site.redirects(&format!("{filtered}&page=3"), &second).await;
    site.redirects(&format!("{filtered}&page=999999999999"), &second)
        .await;
    site.redirects(&format!("{list}?page=1"), &list).await;
    let refused = site.get(&format!("{list}?page=0")).await;
    assert_eq!(refused.status, 400);
    assert!(refused.body.contains("data-code=\"INVALID_REQUEST\""));

    // Page 2 empties: closing leaves the filter, so the last page is page 1.
    for wi in &open[50..] {
        env.close(*wi).await.expect("close");
    }
    site.redirects(&second, &filtered).await;
    let html = site.ok(&filtered).await;
    assert_summary(&html, "50 records, 1 page");
    assert_link(&html, "Next page", None);
    env.stop().await;
}

/// FR-PLT-027…032 (web-api.md List pages): every other list page with its real rows: page 1 with
/// 50, the last with the rest, 303 beyond it; an empty list has a block; the creation of the
/// 51st record and its deletion reload the page, whose page 2 comes and goes.
#[tokio::test(flavor = "multi_thread")]
async fn fr_plt_027_032_every_list_page_and_its_writes() {
    let env = Env::start().await;
    let p = format!("/projects/{PROJECT}");
    let site = Site::new(&env, &env.owner.session);
    let admin = Site::new(&env, &env.admin.session);

    // No record: 0 pages, and no page 2.
    let list = format!("{p}/releases");
    let html = site.ok(&list).await;
    assert_summary(&html, "0 records, 0 pages");
    assert_link(&html, "Previous page", None);
    assert_link(&html, "Next page", None);
    site.redirects(&format!("{list}?page=2"), &list).await;

    tags(&env, 3).await;
    let html = site.ok(&format!("{p}/tags")).await;
    assert_summary(&html, "3 records, 1 page");
    assert_link(&html, "Next page", None);

    // 50 of each, then the 51st through the WEBSITE. The owner, the member and the viewer are
    // members already.
    for i in 4..=50 {
        let input = NewTagInput {
            name: Some(format!("tag-{i:03}")),
            ..NewTagInput::default()
        };
        env.services()
            .tags()
            .create_tag(&env.member.caller, PROJECT, &input)
            .await
            .expect("tag");
    }
    sprints(&env, 50).await;
    releases(&env, 50).await;
    // The lists of tags and members are ordered by name: the names of the 51st are the last ones.
    let mut last_user = 0;
    for i in 4..=51 {
        last_user = env
            .server
            .insert_user(&named(
                &format!("u-{i:03}"),
                &format!("{} {i:03}", if i <= 50 { "User" } else { "Zoe" }),
            ))
            .await;
        if i <= 50 {
            env.add_member(last_user, "viewer").await;
        }
    }
    let user = last_user.to_string();
    for (list, form, shown) in [
        ("tags", vec![("name", "z-last-tag")], "z-last-tag"),
        (
            "sprints",
            vec![
                ("name", "last-sprint"),
                ("startdt", "2026-02-01"),
                ("enddt", "2026-02-14"),
            ],
            "last-sprint",
        ),
        ("releases", vec![("name", "last-release")], "last-release"),
        (
            "members",
            vec![("user", user.as_str()), ("role", "viewer")],
            "Zoe 051",
        ),
    ] {
        let path = format!("{p}/{list}");
        let list = format!("{path}?limit=50");
        let second = format!("{list}&page=2");
        let html = site.ok(&list).await;
        assert_eq!(rows(&html), 50, "{list}");
        assert_summary(&html, "50 records, 1 page");
        site.redirects(&second, &list).await;

        let created = site.write(Method::POST, &path, &list, &form).await;
        assert_eq!(created.status, 200, "{list}: {}", created.body);
        assert_eq!(created.refresh.as_deref(), Some("true"), "{list}");
        assert_eq!(created.body, "", "{list}");

        let html = site.ok(&list).await;
        assert_eq!(rows(&html), 50, "{list}");
        assert!(!html.contains(shown), "{list}: page 1");
        assert_summary(&html, "51 records, 2 pages");
        assert_link(&html, "Next page", Some(&second));
        let html = site.ok(&second).await;
        assert_eq!(rows(&html), 1, "{list}");
        assert!(html.contains(shown), "{list}: page 2");
        assert_summary(&html, "51 records, 2 pages");
        assert_link(&html, "Page 1", Some(&list));
        site.redirects(&format!("{path}?order=desc&limit=50&page=7"), &{
            format!("{path}?order=desc&limit=50&page=2")
        })
        .await;

        // The only record of page 2 deleted by the control the page offers.
        let delete = between(&html, "hx-delete=\"", "\"").to_owned();
        assert!(delete.starts_with(&path), "{delete}");
        let deleted = site.write(Method::DELETE, &delete, &second, &[]).await;
        assert_eq!(deleted.status, 200, "{delete}: {}", deleted.body);
        assert_eq!(deleted.refresh.as_deref(), Some("true"), "{delete}");
        assert_eq!(deleted.body, "", "{delete}");
        site.redirects(&second, &list).await;
        assert_summary(&site.ok(&list).await, "50 records, 1 page");
    }

    // The lists without a control that creates: tokens, users, projects and both audit logs.
    let mut fixtures = env.server.fixtures().await;
    for _ in 0..51 {
        fixtures
            .insert_token(&support::NewToken::new(env.owner.id))
            .await;
    }
    fixtures.close().await;
    let html = site.ok("/tokens?limit=50&page=2").await;
    assert_eq!(rows(&html), 1);
    assert_summary(&html, "51 records, 2 pages");
    site.redirects("/tokens?limit=50&page=3", "/tokens?limit=50&page=2")
        .await;
    // Four actors of the fixture and the 48 users above.
    let html = admin.ok("/admin/users?limit=50&page=2").await;
    assert_eq!(rows(&html), 2);
    assert_summary(&html, "52 records, 2 pages");
    let html = admin.ok("/admin/projects").await;
    assert_eq!(rows(&html), 1);
    assert_summary(&html, "1 record, 1 page");
    admin
        .redirects("/admin/projects?page=2", "/admin/projects")
        .await;
    for (list, total) in [
        (format!("{p}/audit"), env.audit().await.len()),
        ("/admin/audit".to_owned(), env.platform_audit().await.len()),
    ] {
        let pages = total.div_ceil(PAGE);
        assert!(pages >= 2, "{list}: {total} entries");
        let html = admin
            .ok(&format!("{list}?order=desc&limit=50&page={pages}"))
            .await;
        assert_eq!(rows(&html), total - (pages - 1) * PAGE, "{list}");
        assert_summary(&html, &format!("{total} records, {pages} pages"));
        assert_link(
            &html,
            "Page 1",
            Some(&format!("{list}?order=desc&limit=50")),
        );
    }
    env.stop().await;
}

/// BR-AUD-003, BR-KBN-008, BR-PRJ-003 (FR-AUD-023, FR-KBN-085, FR-PRJ-032): on MariaDB, `/api/v1`
/// applies the filter and the order of the lists of audit entries, boards and projects as the WEBSITE's
/// caller gets them from the business layer; only the order of the audit log, when none is given,
/// differs; and both get the same refusal.
#[tokio::test(flavor = "multi_thread")]
async fn the_lists_of_entries_boards_and_projects_are_filtered_on_the_database() {
    let env = Env::start().await;
    boards(&env, 3).await;
    tags(&env, 2).await;
    env.server
        .create_project(&env.admin.session, "other", &[env.member.id])
        .await;
    let token = env.token(env.member.id).await;
    let services = env.services();
    let session = &env.member.caller;
    let p = format!("/projects/{PROJECT}");
    let ids = |items: &[Value]| -> Vec<u64> {
        let ids = items.iter().map(|item| item["id"].as_u64());
        ids.map(|id| id.expect("an id")).collect()
    };
    let input = |query: &str| {
        let mut input = PlanningListInput::default();
        for (key, value) in query.split('&').filter_map(|pair| pair.split_once('=')) {
            let value = value.replace("%23", "#").replace('+', " ");
            match key {
                "order" => input.page.order = Some(value),
                "limit" => input.page.limit = Some(value),
                _ => input.filter.pairs.push((key.to_owned(), value)),
            }
        }
        input
    };

    let today = env.audit().await.len() as u64;
    for (query, some) in [
        ("order=asc", true),
        ("order=desc&limit=2", true),
        ("order=asc&action=create", true),
        ("order=asc&action=delete", false),
        ("order=asc&search=%231", true),
        ("order=asc&search=OLGA", true),
        ("order=desc&search=mario", true),
        ("order=asc&search=nobody", false),
        ("order=asc&from=1000-01-01&to=9999-12-31", true),
        ("order=asc&to=2000-01-01", false),
        ("order=asc&from=2000-01-01&action=create&search=olga", true),
    ] {
        let (items, total, ..) = api_page(&env, &token, &format!("{p}/audit?{query}")).await;
        let view = services
            .audit()
            .project_audit(session, PROJECT, &input(query))
            .await
            .expect("audit");
        let same: Vec<u64> = view
            .page
            .items
            .iter()
            .map(|view| view.entry.id.get().into())
            .collect();
        assert_eq!(ids(&items), same, "{query}");
        assert_eq!(total, u64::from(view.page.total), "{query}");
        assert_eq!(!items.is_empty(), some, "{query}");
    }
    // Without an order: the oldest first here, the newest first there (FR-PLT-035).
    let (items, total, ..) = api_page(&env, &token, &format!("{p}/audit")).await;
    assert_eq!(total, today);
    let mut newest = ids(&items);
    assert!(newest.is_sorted(), "{newest:?}");
    newest.reverse();
    let view = services
        .audit()
        .project_audit(session, PROJECT, &input(""))
        .await
        .expect("audit");
    let shown: Vec<u64> = view
        .page
        .items
        .iter()
        .map(|view| view.entry.id.get().into())
        .collect();
    assert_eq!(shown, newest);

    let names = |items: &[Value]| -> Vec<String> {
        let names = items.iter().map(|item| item["name"].as_str());
        names.map(|name| name.expect("a name").to_owned()).collect()
    };
    for (path, query, found) in [
        (
            format!("{p}/boards"),
            "",
            vec!["board-001", "board-002", "board-003"],
        ),
        (
            format!("{p}/boards"),
            "search=BOARD&order=desc&limit=1",
            vec!["board-003"],
        ),
        (format!("{p}/boards"), "search=2", vec!["board-002"]),
        (format!("{p}/boards"), "search=x", vec![]),
        ("/projects".to_owned(), "order=desc", vec!["other", PROJECT]),
        ("/projects".to_owned(), "search=+OTH+", vec!["other"]),
        ("/projects".to_owned(), "search=%231", vec![]),
    ] {
        let (items, ..) = api_page(&env, &token, &format!("{path}?{query}")).await;
        let mut found: Vec<String> = found.into_iter().map(str::to_owned).collect();
        if path == "/projects" && query == "order=desc" {
            found.sort_by(|a, b| b.cmp(a));
        }
        assert_eq!(names(&items), found, "{path}?{query}");
    }

    // The refusals name the field, the requirement and, where there is one, the value.
    for (path, errors) in [
        (
            format!("{p}/audit?action=Create"),
            json!([{"field": "action", "code": "MALFORMED", "requirement": "FR-AUD-024",
                    "value": "Create"}]),
        ),
        (
            format!("{p}/audit?from="),
            json!([{"field": "from", "code": "MALFORMED", "requirement": "FR-AUD-024",
                    "value": ""}]),
        ),
        (
            format!("{p}/audit?from=2026-12-30&to=2026-12-29"),
            json!([{"field": "from", "code": "END_BEFORE_START", "requirement": "FR-AUD-024",
                    "value": "2026-12-30"},
                   {"field": "to", "code": "END_BEFORE_START", "requirement": "FR-AUD-024",
                    "value": "2026-12-29"}]),
        ),
        (
            format!("{p}/boards?search=a&search=b"),
            json!([{"field": "search", "code": "SINGLE_VALUE", "requirement": "FR-KBN-085"}]),
        ),
        (
            "/projects?search=a&search=b".to_owned(),
            json!([{"field": "search", "code": "SINGLE_VALUE", "requirement": "FR-PRJ-032"}]),
        ),
    ] {
        let (status, body) = api(&env, &token, &path).await;
        assert_eq!(status, 400, "{path}: {body}");
        assert_eq!(body["code"], "VALIDATION_FAILED", "{path}");
        assert_eq!(body["errors"], errors, "{path}");
    }
    env.stop().await;
}

/// The ids of the rows of `html`, the page of a list of Sprints, Releases, tags or members, in order.
fn planning_ids(html: &str) -> Vec<u64> {
    html.split("<li class=\"wi-row\" data-plan-row ")
        .skip(1)
        .map(|row| {
            let id = between(row, "<span class=\"wi-row-item\">#", "</span>");
            id.parse().expect("an id")
        })
        .collect()
}

/// The numbers of the selector of `html`, in its order, `All` the last (FR-SPR-042).
fn selector(html: &str) -> Vec<u64> {
    between(html, "data-wi-states>", "</nav>")
        .split("<span class=\"badge\">")
        .skip(1)
        .map(|rest| {
            let count = rest.split_once('<').expect("the end of the number").0;
            count.parse().expect("a number")
        })
        .collect()
}

/// FR-SPR-038, FR-REL-031, FR-TAG-022, FR-ACC-028 (BR-SPR-004, BR-REL-003, BR-TAG-004, BR-ACC-004):
/// the filter in the address of each of the four pages selects the rows in MariaDB, with its rules of
/// letter case and accents, and the numbers of the selector leave the field out; `/api/v1` gives
/// the same rows and the same total, and both refuse the same value.
#[tokio::test(flavor = "multi_thread")]
async fn a_filter_of_the_website_selects_the_rows_of_the_database() {
    let env = Env::start().await;
    let services = env.services();
    let caller = &env.member.caller;

    let (mut sprints, mut releases) = (Vec::new(), Vec::new());
    for name in ["Versão 1", "versão 2", "Beta 100%"] {
        let input = NewSprintInput {
            name: Some(name.to_owned()),
            goal: None,
            startdt: Some("2026-01-01".to_owned()),
            enddt: Some("2026-01-14".to_owned()),
        };
        let view = services
            .sprints()
            .create_sprint(caller, PROJECT, &input)
            .await
            .expect("sprint");
        sprints.push(view.sprint.id.get());
        let input = NewReleaseInput {
            name: Some(name.to_owned()),
            ..NewReleaseInput::default()
        };
        let view = services
            .releases()
            .create_release(caller, PROJECT, &input)
            .await
            .expect("release");
        releases.push(view.release.id.get());
    }
    services
        .sprints()
        .activate_sprint(caller, PROJECT, sprints[0])
        .await
        .expect("activate");
    let input = ReleaseInput {
        releaseddt: Some("2026-01-14".to_owned()),
    };
    services
        .releases()
        .release_release(caller, PROJECT, releases[0], &input)
        .await
        .expect("release");
    let mut tags = Vec::new();
    for (name, value) in [
        ("frontend", None),
        ("priority", Some("1-critical")),
        ("priority", Some("2-high")),
    ] {
        let input = NewTagInput {
            name: Some(name.to_owned()),
            value: value.map(str::to_owned),
            ..NewTagInput::default()
        };
        let tag = services
            .tags()
            .create_tag(caller, PROJECT, &input)
            .await
            .expect("tag");
        tags.push(tag.id.get());
    }
    let jose = env
        .server
        .insert_user(&named("ribeiro-1", "José Ribeiro"))
        .await;
    env.add_member(jose, "viewer").await;

    let ids =
        |all: &[u16], at: &[usize]| -> Vec<u64> { at.iter().map(|i| u64::from(all[*i])).collect() };
    let by_id = |id: u32| format!("search=%23{id}");
    let (owner, member, viewer, jose) = (
        u64::from(env.owner.id),
        u64::from(env.member.id),
        u64::from(env.viewer.id),
        u64::from(jose),
    );
    let cases: Vec<(&str, String, Vec<u64>, Vec<u64>)> = vec![
        // Active, Planned, Closed, All.
        (
            "sprints",
            "state=active&search=VERS%C3%83O".into(),
            ids(&sprints, &[0]),
            vec![1, 1, 0, 2],
        ),
        (
            "sprints",
            "search=vers%C3%A3o&order=desc".into(),
            ids(&sprints, &[1, 0]),
            vec![1, 1, 0, 2],
        ),
        ("sprints", "search=versao".into(), vec![], vec![0, 0, 0, 0]),
        (
            "sprints",
            "search=%25".into(),
            ids(&sprints, &[2]),
            vec![0, 1, 0, 1],
        ),
        (
            "sprints",
            by_id(sprints[1].into()),
            ids(&sprints, &[1]),
            vec![0, 1, 0, 1],
        ),
        // Unreleased, Released, All.
        (
            "releases",
            "state=unreleased&search=VERS%C3%83O".into(),
            ids(&releases, &[1]),
            vec![1, 1, 2],
        ),
        (
            "releases",
            "state=released".into(),
            ids(&releases, &[0]),
            vec![2, 1, 3],
        ),
        ("releases", "search=versao".into(), vec![], vec![0, 0, 0]),
        (
            "releases",
            by_id(releases[2].into()),
            ids(&releases, &[2]),
            vec![1, 0, 1],
        ),
        // Simple, Scoped, All.
        (
            "tags",
            "type=scoped&search=PRIORITY::1".into(),
            ids(&tags, &[1]),
            vec![0, 1, 1],
        ),
        (
            "tags",
            "type=simple".into(),
            ids(&tags, &[0]),
            vec![1, 2, 3],
        ),
        (
            "tags",
            "search=ri&order=desc".into(),
            ids(&tags, &[2, 1]),
            vec![0, 2, 2],
        ),
        (
            "tags",
            by_id(tags[0].into()),
            ids(&tags, &[0]),
            vec![1, 0, 1],
        ),
        // Owner, Member, Viewer, All: the accents are ignored too.
        (
            "members",
            "role=viewer&search=JOSE".into(),
            vec![jose],
            vec![0, 0, 1, 1],
        ),
        (
            "members",
            "role=viewer&order=desc".into(),
            vec![viewer, jose],
            vec![1, 1, 2, 4],
        ),
        (
            "members",
            "search=mario".into(),
            vec![member],
            vec![0, 1, 0, 1],
        ),
        (
            "members",
            by_id(env.owner.id),
            vec![owner],
            vec![1, 0, 0, 1],
        ),
    ];
    let site = Site::new(&env, &env.viewer.session);
    let token = env.token(env.viewer.id).await;
    for (list, query, want, numbers) in cases {
        let address = format!("/projects/{PROJECT}/{list}?{query}");
        let html = site.ok(&address).await;
        assert_eq!(planning_ids(&html), want, "{address}");
        assert_eq!(selector(&html), numbers, "{address}");
        let (items, total, ..) = api_page(&env, &token, &address).await;
        let of_api: Vec<u64> = items
            .iter()
            .map(|item| {
                let id = if list == "members" {
                    &item["user"]["id"]
                } else {
                    &item["id"]
                };
                id.as_u64().expect("an id")
            })
            .collect();
        assert_eq!((of_api.len() as u64, of_api), (total, want), "{address}");
    }

    for (list, field) in [
        ("sprints", "state"),
        ("releases", "state"),
        ("tags", "type"),
        ("members", "role"),
    ] {
        let address = format!("/projects/{PROJECT}/{list}?{field}=Other");
        let refused = site.get(&address).await;
        assert_eq!(refused.status, 400, "{address}");
        for part in ["data-code=\"VALIDATION_FAILED\"", field, "Other"] {
            assert!(refused.body.contains(part), "{address}: {part}");
        }
        let (status, body) = api(&env, &token, &address).await;
        assert_eq!(status, 400, "{address}: {body}");
        assert_eq!(body["errors"][0]["field"], field, "{address}");
        assert_eq!(body["errors"][0]["value"], "Other", "{address}");
    }
    env.stop().await;
}

/// The titles of the rows of `html`, in order.
fn titles(html: &str) -> Vec<&str> {
    html.split("data-card-title>")
        .skip(1)
        .map(|row| row.split_once("</h2>").expect("the end of the title").0)
        .collect()
}

/// FR-PRJ-024, FR-PRJ-025, FR-IDN-035, FR-AUD-023, FR-AUD-024 (BR-PRJ-002, BR-IDN-002, BR-AUD-003):
/// the three lists that the WEBSITE alone offers, to administrators alone, are filtered and ordered
/// in MariaDB by what their address has.
#[tokio::test(flavor = "multi_thread")]
async fn the_lists_of_the_administration_are_filtered_on_the_database() {
    let env = Env::start().await;
    let admin = Site::new(&env, &env.admin.session);
    let jose = env
        .server
        .insert_user(&named("ribeiro-1", "José Ribeiro"))
        .await;
    let gone = env.server.insert_user(&named("gone-1", "Zoe")).await;
    let answer = admin
        .write(
            Method::POST,
            &format!("/admin/users/{gone}/deactivate"),
            "/admin/users",
            &[],
        )
        .await;
    assert_eq!(answer.status, 200, "{}", answer.body);
    assert_eq!(answer.refresh.as_deref(), Some("true"));

    let (jose, gone) = (u64::from(jose), u64::from(gone));
    let named_er = [env.viewer.id, env.owner.id, env.member.id];
    // Active, Deactivated, All.
    for (query, want, numbers) in [
        ("search=JOSE".to_owned(), vec![jose], vec![1, 0, 1]),
        (
            "state=deactivated&search=JOSE".to_owned(),
            vec![],
            vec![1, 0, 1],
        ),
        ("state=deactivated".to_owned(), vec![gone], vec![5, 1, 6]),
        (format!("search=%23{gone}"), vec![gone], vec![0, 1, 1]),
        // The e-mail addresses, from Z to A by name: Vera, Olga, Mario.
        (
            "search=er-1&order=desc".to_owned(),
            named_er.map(u64::from).to_vec(),
            vec![3, 0, 3],
        ),
    ] {
        let html = admin.ok(&format!("/admin/users?{query}")).await;
        assert_eq!(planning_ids(&html), want, "{query}");
        assert_eq!(selector(&html), numbers, "{query}");
    }

    env.server
        .create_project(&env.admin.session, "other", &[env.member.id])
        .await;
    let html = admin.ok("/admin/projects?search=OTH").await;
    let other = planning_ids(&html);
    assert_eq!(other.len(), 1, "{html}");
    assert!(html.contains("Mario Member"), "its owner: {html}");
    let by_id = format!("/admin/projects?search=%23{}", other[0]);
    assert_eq!(planning_ids(&admin.ok(&by_id).await), other);
    let mut all = planning_ids(&admin.ok("/admin/projects").await);
    assert!(all.len() == 2 && all.contains(&other[0]), "{all:?}");
    all.reverse();
    let html = admin.ok("/admin/projects?order=desc").await;
    assert_eq!(planning_ids(&html), all);

    let newest = admin.ok("/admin/audit").await;
    assert_eq!(
        titles(&newest),
        titles(&admin.ok("/admin/audit?order=desc").await)
    );
    let oldest = admin.ok("/admin/audit?order=asc").await;
    let mut reversed = titles(&oldest);
    reversed.reverse();
    assert_eq!(titles(&newest), reversed);
    // Created, Modified, Deleted, All.
    let numbers = selector(&newest);
    assert_eq!(numbers[..3].iter().sum::<u64>(), numbers[3]);
    let html = admin.ok("/admin/audit?action=create").await;
    assert_eq!(rows(&html) as u64, numbers[0]);
    assert_eq!(selector(&html), numbers);
    assert_eq!(rows(&admin.ok("/admin/audit?to=2000-01-01").await), 0);

    for (path, parts) in [
        ("/admin/users?state=Active", ["state", "Active"]),
        ("/admin/projects?state=active", ["state", "FR-PRJ-025"]),
        (
            "/admin/audit?from=2026-12-30&to=2026-12-29",
            ["2026-12-30", "2026-12-29"],
        ),
    ] {
        let refused = admin.get(path).await;
        assert_eq!(refused.status, 400, "{path}: {}", refused.body);
        for part in parts {
            assert!(refused.body.contains(part), "{path}: {part}");
        }
    }
    // An administrator of the platform only, whatever the filter is.
    let owner = Site::new(&env, &env.owner.session);
    for list in ["projects", "users", "audit"] {
        for query in ["", "?colour=red"] {
            let path = format!("/admin/{list}{query}");
            assert_eq!(owner.get(&path).await.status, 403, "{path}");
        }
    }
    env.stop().await;
}

/// FR-PRJ-036 to FR-PRJ-041, FR-PRJ-027, FR-PRJ-013: an administrator with no role in a project opens its
/// administration page from the list, edits its description and its members there, with the refusals of
/// the project's own pages, and deletes it; a project named `new` included. No other user opens it.
#[tokio::test(flavor = "multi_thread")]
async fn fr_prj_036_the_administration_page_of_a_project() {
    let env = Env::start().await;
    let admin = Site::new(&env, &env.admin.session);
    let owner = Site::new(&env, &env.owner.session);
    env.server
        .create_project(&env.admin.session, "new", &[env.owner.id])
        .await;
    for (name, held) in [(PROJECT, 3), ("new", 1)] {
        let page = format!("/admin/projects/{name}");
        let own = format!("/projects/{name}/members");
        let list = admin.ok("/admin/projects").await;
        assert!(list.contains(&attribute("href", &page)), "{list}");
        let html = admin.ok(&page).await;
        assert!(html.contains("No description."), "{html}");
        assert!(html.contains(&attribute("href", &format!("/projects/{name}"))));
        assert_eq!(rows(&html), held, "{name}");
        assert_eq!(planning_ids(&html), planning_ids(&admin.ok(&own).await));

        // The description, in its dialog, on both pages after the save.
        let edit = format!("/projects/{name}/edit");
        let dialog = admin.write(Method::GET, &edit, &page, &[]).await;
        assert_eq!(dialog.status, 200, "{}", dialog.body);
        assert!(dialog.body.contains("id=\"project-desc-dialog\""));
        let text = [("desc", "Administered.")];
        let project = format!("/projects/{name}");
        let saved = admin.write(Method::PATCH, &project, &page, &text).await;
        assert_eq!(saved.status, 200, "{}", saved.body);
        for shown in [saved.body, admin.ok(&page).await, admin.ok(&project).await] {
            assert!(shown.contains("Administered."), "{shown}");
        }

        // The members: the administrator, who holds no role, adds one, refused as on the own page.
        let id = env.admin.id.to_string();
        let member = [("user", id.as_str()), ("role", "owner")];
        for current in [&page, &own] {
            let wrong = [("user", id.as_str()), ("role", "Owner")];
            let refused = admin.write(Method::POST, &own, current, &wrong).await;
            assert_eq!(refused.status, 400, "{current}: {}", refused.body);
            assert_eq!(refused.refresh, None);
        }
        let added = admin.write(Method::POST, &own, &page, &member).await;
        assert_eq!(added.status, 200, "{}", added.body);
        assert_eq!(added.refresh.as_deref(), Some("true"));
        let html = admin.ok(&format!("{page}?role=owner")).await;
        assert_eq!(rows(&html), 2, "{html}");

        // Out of the project again: the page and its actions stay.
        let itself = format!("{own}/{id}");
        let removed = admin.write(Method::DELETE, &itself, &page, &[]).await;
        assert_eq!(removed.status, 200, "{}", removed.body);
        assert_eq!(removed.refresh.as_deref(), Some("true"));
        let html = admin.ok(&page).await;
        assert_eq!(rows(&html), held, "{name}");
        assert!(html.contains("Add member</button>"), "{html}");

        // The last owner.
        let only_owner = format!("{own}/{}", env.owner.id);
        for (method, fields) in [
            (Method::PATCH, &[("role", "viewer")][..]),
            (Method::DELETE, &[][..]),
        ] {
            let refused = admin.write(method, &only_owner, &page, fields).await;
            assert_eq!(refused.status, 409, "{}", refused.body);
            assert_eq!(refused.refresh, None);
            assert!(
                refused
                    .body
                    .contains("A project must keep at least one owner."),
                "{}",
                refused.body
            );
        }
        assert_eq!(rows(&admin.ok(&page).await), held, "{name}");
    }

    // The filter, the order, the page and the refusals of the member list, at the address of the page.
    let page = format!("/admin/projects/{PROJECT}");
    let own = format!("/projects/{PROJECT}/members");
    for query in [
        "?order=desc",
        "?role=viewer",
        "?search=er&order=desc",
        "?limit=50",
    ] {
        let html = admin.ok(&format!("{page}{query}")).await;
        let same = admin.ok(&format!("{own}{query}")).await;
        assert_eq!(planning_ids(&html), planning_ids(&same), "{query}");
        assert_eq!(selector(&html), selector(&same), "{query}");
        assert!(
            !html.contains(&format!("\"{own}?")),
            "{query}: a link leaves"
        );
    }
    let written = format!("{page}?role=viewer&search=vera");
    admin
        .redirects(&format!("{page}?search=+vera&role=viewer"), &written)
        .await;
    admin
        .redirects(&format!("{written}&page=9"), &written)
        .await;
    let refused = admin.get(&format!("{page}?role=Owner")).await;
    let same = admin.get(&format!("{own}?role=Owner")).await;
    assert_eq!((refused.status, same.status), (400, 400));
    for part in [
        "FR-ACC-028",
        "Use one of these values: owner, member, viewer.",
    ] {
        assert!(refused.body.contains(part) && same.body.contains(part));
    }

    // Who opens the page: an owner gets the same refusal for every project.
    for path in [
        page.as_str(),
        "/admin/projects/nope",
        "/admin/projects/Bad%20Name",
    ] {
        assert_eq!(owner.get(path).await.status, 403, "{path}");
    }
    for path in ["/admin/projects/nope", "/admin/projects/Bad%20Name"] {
        assert_eq!(admin.get(path).await.status, 404, "{path}");
    }
    let refused = owner.write(Method::DELETE, &page, &page, &[]).await;
    assert_eq!((refused.status, refused.redirect), (403, None));

    // Deleted on its page, then in the list.
    let deleted = admin
        .write(
            Method::DELETE,
            "/admin/projects/new",
            "/admin/projects/new",
            &[],
        )
        .await;
    assert_eq!(deleted.status, 200, "{}", deleted.body);
    assert_eq!(deleted.redirect.as_deref(), Some("/admin/projects"));
    assert_eq!(deleted.refresh, None);
    assert_eq!(admin.get("/admin/projects/new").await.status, 404);
    env.server
        .create_project(&env.admin.session, "new", &[env.owner.id])
        .await;
    let deleted = admin
        .write(
            Method::DELETE,
            "/admin/projects/new",
            "/admin/projects",
            &[],
        )
        .await;
    assert_eq!(deleted.status, 200, "{}", deleted.body);
    assert_eq!(
        (deleted.refresh.as_deref(), deleted.redirect),
        (Some("true"), None)
    );
    assert_eq!(rows(&admin.ok("/admin/projects").await), 1);
    env.stop().await;
}

/// The comment ids of `html`, in order.
fn comment_ids(html: &str) -> Vec<u32> {
    html.split("id=\"comment-")
        .skip(1)
        .filter_map(|rest| {
            rest.split('"')
                .next()
                .expect("a closing quote")
                .parse()
                .ok()
        })
        .collect()
}

/// The ids of the lines of history of `html`, in order.
fn change_ids(html: &str) -> Vec<u32> {
    html.split("id=\"change-")
        .skip(1)
        .map(|rest| {
            let id = rest.split_once('"').expect("a closing quote").0;
            id.parse().expect("an entry id")
        })
        .collect()
}

/// The children and the activity of the item page `html`.
#[track_caller]
fn item_parts(html: &str) -> (&str, &str) {
    (
        between(html, "id=\"children\"", "</section>"),
        between(html, "id=\"activity\"", "</section>"),
    )
}

/// FR-PLT-030, FR-PLT-032, FR-VIEW-079 to FR-VIEW-084 (web-api.md List pages, Writes: comments,
/// Drawer): the item page pages its children and its activity independently, one 303 corrects
/// both, and a comment created or deleted answers the activity at the page that holds it, or the
/// last one left.
#[tokio::test(flavor = "multi_thread")]
async fn fr_plt_030_032_the_item_page_and_its_activity() {
    let env = Env::start().await;
    let story = env.wi("userstory", None).await;
    let children = work_items(&env, "task", Some(story), 51).await;
    let written = comments(&env, story, 100).await;
    // Rows of neither list.
    let other = env.wi("task", None).await;
    comments(&env, other, 2).await;
    let site = Site::new(&env, &env.member.session);
    let item = format!("/projects/{PROJECT}/workitems/{story}");
    // The comments, oldest first: 100 of them, so that each page is known.
    let asked = "activity=comments&activity_limit=50";

    let html = site
        .ok(&format!(
            "{item}?children_limit=50&children_page=2&{asked}&activity_page=2"
        ))
        .await;
    let (rows, section) = item_parts(&html);
    assert_eq!(row_ids(rows), children[50..]);
    assert_eq!(comment_ids(section), written[50..]);
    assert_summary(rows, "51 records, 2 pages");
    assert_summary(section, "100 records, 2 pages");
    // Each block's links keep what the other list shows.
    assert_link(
        rows,
        "Page 1",
        Some(&format!(
            "{item}?children_limit=50&{asked}&activity_page=2#children"
        )),
    );
    assert!(
        section.contains(&attribute(
            "href",
            &format!("{item}?children_limit=50&children_page=2&{asked}#activity")
        )),
        "{section}"
    );
    site.redirects(
        &format!("{item}?children_limit=50&children_page=9&{asked}&activity_page=9"),
        &format!("{item}?children_limit=50&children_page=2&{asked}&activity_page=2"),
    )
    .await;
    // By default, all the activity, oldest first: the creation, then the 100 comments; the history
    // holds the creation alone (FR-VIEW-080, FR-VIEW-082). `asc` says the same.
    for order in ["", "&activity_order=asc"] {
        let first = site.ok(&format!("{item}?activity_limit=50{order}")).await;
        let first = item_parts(&first).1;
        assert_eq!(comment_ids(first), written[..49], "{order}");
        assert_eq!(change_ids(first).len(), 1, "{order}");
        assert_summary(first, "101 records, 3 pages");
        assert!(first.contains("Order: oldest first. Show newest first"));
    }
    // `desc` is the exact reverse: the creation is the last of them.
    let newest: Vec<u32> = written[50..].iter().rev().copied().collect();
    let desc = format!("{item}?activity_order=desc&activity_limit=50");
    let first = site.ok(&desc).await;
    assert_eq!(comment_ids(item_parts(&first).1), newest);
    assert!(
        item_parts(&first)
            .1
            .contains("Order: newest first. Show oldest first")
    );
    let last = site.ok(&format!("{desc}&activity_page=3")).await;
    assert_eq!(comment_ids(item_parts(&last).1).len(), 0);
    let created = change_ids(item_parts(&last).1);
    assert_eq!(created.len(), 1);
    let history = site.ok(&format!("{item}?activity=history")).await;
    assert_eq!(change_ids(item_parts(&history).1), created);
    assert!(item_parts(&history).1.contains(" created this Work Item"));

    // The 101st comment, written from page 1, oldest first: page 3 holds it.
    let post = format!("{item}/comments");
    let form = [("kind", "NOTE"), ("text", "the 101st"), ("place", "page")];
    let created = site
        .write(
            Method::POST,
            &post,
            &format!("{item}?children_limit=50&children_page=2&{asked}"),
            &form,
        )
        .await;
    assert_eq!(created.status, 200, "{}", created.body);
    let address = format!("{item}?children_limit=50&children_page=2&{asked}&activity_page=3");
    assert_eq!(created.replace_url.as_deref(), Some(address.as_str()));
    assert_eq!(created.refresh, None);
    assert_summary(&created.body, "101 records, 3 pages");
    let new = comment_ids(&created.body);
    assert_eq!(new.len(), 1, "{new:?}");
    assert!(created.body.contains("the 101st"));
    // The address it states shows the same comments and the same children.
    let html = site.ok(&address).await;
    let (rows, section) = item_parts(&html);
    assert_eq!(row_ids(rows), children[50..]);
    assert_eq!(comment_ids(section), new);

    // Deleted by its own control, it empties page 3: the section at page 2.
    let delete = between(section, "hx-delete=\"", "\"").replace("&#38;", "&");
    assert_eq!(
        delete,
        format!("/projects/{PROJECT}/comments/{}?place=page", new[0])
    );
    let deleted = site.write(Method::DELETE, &delete, &address, &[]).await;
    assert_eq!(deleted.status, 200, "{}", deleted.body);
    let before = format!("{item}?children_limit=50&children_page=2&{asked}&activity_page=2");
    assert_eq!(deleted.replace_url.as_deref(), Some(before.as_str()));
    assert_eq!(comment_ids(&deleted.body), written[50..]);
    assert_summary(&deleted.body, "100 records, 2 pages");
    site.redirects(&address, &before).await;

    // Newest first, from page 2: page 1 holds the new comment, first.
    let created = site
        .write(
            Method::POST,
            &post,
            &format!("{desc}&activity_page=2"),
            &form,
        )
        .await;
    assert_eq!(created.replace_url.as_deref(), Some(desc.as_str()));
    let shown = comment_ids(&created.body);
    assert_eq!(shown.len(), 50);
    assert!(shown[0] > written[99], "{shown:?}");
    let delete = format!("/projects/{PROJECT}/comments/{}?place=page", shown[0]);
    let deleted = site.write(Method::DELETE, &delete, &desc, &[]).await;
    assert_eq!(deleted.replace_url.as_deref(), Some(desc.as_str()));
    assert_eq!(comment_ids(&deleted.body), newest);

    // From the drawer of a board: the comments alone, at the last page, links that swap the
    // section, no address (FR-CMT-016).
    let form = [("kind", "NOTE"), ("text", "in the drawer"), ("drawer", "1")];
    let board = format!("/projects/{PROJECT}/boards/1");
    let drawer = format!("{post}?limit=50");
    let created = site.write(Method::POST, &drawer, &board, &form).await;
    assert_eq!(created.status, 200, "{}", created.body);
    assert_eq!(created.replace_url, None, "the board keeps its address");
    assert_summary(&created.body, "101 records, 3 pages");
    assert!(created.body.contains("in the drawer"));
    assert_eq!(change_ids(&created.body).len(), 0);
    assert!(
        created.body.contains(&attribute("hx-get", &drawer)),
        "{}",
        created.body
    );
    // A page beyond the last is the last, without a redirect.
    let html = site.ok(&format!("{drawer}&page=9")).await;
    assert_eq!(html, site.ok(&format!("{drawer}&page=3")).await);
    assert_eq!(comment_ids(&html).len(), 1);
    // Without a size, the default one (FR-PLT-040).
    let html = site.ok(&post).await;
    assert_eq!(comment_ids(&html), written);
    assert_summary(&html, "101 records, 2 pages");
    env.stop().await;
}

/// FR-KBN-061, FR-PLT-030 (web-api.md List pages): with a remembered board the board list opens
/// with any query, whose canonical address has `all=1`, and its page 1 link has it too: an address
/// without a query opens the remembered board.
#[tokio::test(flavor = "multi_thread")]
async fn fr_kbn_061_fr_plt_030_the_board_list_beside_the_remembered_board() {
    let env = Env::start().await;
    let ids = boards(&env, 51).await;
    let session = &env.member.session;
    let client = env.server.client();
    let list = format!("/projects/{PROJECT}/boards");
    let page = client
        .web(Method::GET, &format!("{list}/{}", ids[0]), session)
        .send()
        .await
        .expect("board");
    assert_eq!(page.status().as_u16(), 200);
    let remembered = set_cookie(&page, "__Secure-planner_board")
        .expect("the remembered board")
        .split(';')
        .next()
        .expect("the pair")
        .to_owned();
    let get = async |path: &str| {
        let response = client
            .get(path)
            .header(
                "cookie",
                format!("{}; {remembered}", session_cookie(session)),
            )
            .send()
            .await
            .unwrap_or_else(|e| panic!("GET {path}: {e}"));
        Answer::of(response).await
    };

    let answer = get(&list).await;
    assert_eq!(answer.status, 303, "{}", answer.body);
    let board = format!("{list}/{}", ids[0]);
    assert_eq!(answer.location.as_deref(), Some(board.as_str()));

    let (first, second) = (
        format!("{list}?all=1&limit=50"),
        format!("{list}?all=1&limit=50&page=2"),
    );
    for (given, canonical) in [
        ("limit=50", &first),
        ("limit=50&page=1", &first),
        ("limit=50&page=2", &second),
        ("limit=50&page=3", &second),
        ("all=1&limit=50&page=3", &second),
    ] {
        let answer = get(&format!("{list}?{given}")).await;
        assert_eq!(answer.status, 303, "{given}: {}", answer.body);
        assert_eq!(
            answer.location.as_deref(),
            Some(canonical.as_str()),
            "{given}"
        );
    }
    let answer = get(&second).await;
    assert_eq!(answer.status, 200, "{}", answer.body);
    assert_eq!(rows(&answer.body), 1);
    assert!(answer.body.contains("board-051"));
    assert_summary(&answer.body, "51 records, 2 pages");
    assert_link(&answer.body, "Page 1", Some(&first));
    assert_link(&answer.body, "Previous page", Some(&first));

    // Without a size: page 2 does not exist, and page 1 is no empty query.
    let answer = get(&format!("{list}?page=2")).await;
    assert_eq!(answer.status, 303);
    let all = format!("{list}?all=1");
    assert_eq!(answer.location.as_deref(), Some(all.as_str()));
    let answer = get(&all).await;
    assert_eq!((answer.status, rows(&answer.body)), (200, 51));
    let answer = get(&first).await;
    assert_eq!(answer.status, 200, "{}", answer.body);
    assert_eq!(rows(&answer.body), 50);
    assert_link(&answer.body, "Next page", Some(&second));
    assert_link(&answer.body, "Previous page", None);
    env.stop().await;
}
