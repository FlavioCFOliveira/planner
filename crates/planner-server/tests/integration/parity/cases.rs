//! The starting state of both projects and the table of cases.
//!
//! **To add a case**: one line in one of the functions below, with who asks, the request, its JSON
//! body (the form is made from it) and a part of the expected result. The request goes to
//! `/projects/<project>` followed by its path, on the WEB API after `/api/v1`. Each case starts
//! from the starting state, whatever the cases before it did.

use serde_json::{Value, json};

use super::goes_to;
use super::outcome::{Application, Clients};
use super::routes;

/// The ids of the starting state, which [`starting_state`] checks.
pub mod ids {
    /// The only owner; the user 1 is the administrator.
    pub const OWNER: u32 = 2;
    pub const MEMBER: u32 = 3;
    pub const VIEWER: u32 = 4;
    /// A user without a role.
    pub const OUTSIDER: u32 = 5;
    /// A deactivated user.
    pub const FORMER: u32 = 6;
    /// A user without a name to display.
    pub const NAMELESS: u32 = 7;
    /// `Ána Zulmira`, without a role; the users 8 to 32 are those that a search finds.
    pub const ACCENTED: u32 = 33;
    /// `ana zulmira`, without a role.
    pub const PLAIN_NAME: u32 = 34;

    pub const EPIC: u32 = 1;
    /// Child of [`EPIC`].
    pub const FEATURE: u32 = 2;
    /// Child of [`FEATURE`], with [`TASK`] open and [`DONE`] closed.
    pub const STORY: u32 = 3;
    /// Of [`MEMBER`], in [`NEXT`] and [`PLANNED`], blocked by [`ISSUE`], with the tags [`DOING`]
    /// and [`HIGH`] and both comments.
    pub const TASK: u32 = 4;
    pub const DONE: u32 = 5;
    /// Blocks [`TASK`] and [`FREE_ISSUE`].
    pub const ISSUE: u32 = 6;
    /// Closed, with [`OLD_TASK`], closed too.
    pub const OLD_STORY: u32 = 7;
    pub const OLD_TASK: u32 = 8;
    /// Closed, in [`CLOSED_SPRINT`].
    pub const IN_CLOSED_SPRINT: u32 = 9;
    /// Closed, in [`RELEASED`].
    pub const IN_RELEASED: u32 = 10;
    /// Open, without a relation, with the tags [`DOING`] and [`BUG`].
    pub const FREE: u32 = 11;
    /// Open, with the tag [`REVIEW`].
    pub const REVIEWED: u32 = 12;
    pub const FREE_ISSUE: u32 = 13;
    /// Open, without a tag; the first of those that fill the second page of the lists.
    pub const PLAIN: u32 = 14;
    /// The last Work Item.
    pub const LAST: u32 = 70;

    pub const CLOSED_SPRINT: u32 = 1;
    /// The active Sprint, empty.
    pub const ACTIVE: u32 = 2;
    /// Planned, with [`TASK`].
    pub const NEXT: u32 = 3;
    /// Planned, empty.
    pub const EMPTY_SPRINT: u32 = 4;

    pub const RELEASED: u32 = 1;
    /// With [`TASK`].
    pub const PLANNED: u32 = 2;
    pub const EMPTY_RELEASE: u32 = 3;

    /// `doing`
    pub const DOING: u32 = 1;
    /// `review`
    pub const REVIEW: u32 = 2;
    /// `priority::high`
    pub const HIGH: u32 = 3;
    /// `priority::low`
    pub const LOW: u32 = 4;
    /// `bug`
    pub const BUG: u32 = 5;
    /// `spare`, on no Work Item and no board.
    pub const SPARE: u32 = 6;

    /// With the columns [`DOING`] and [`REVIEW`].
    pub const BOARD: u32 = 1;
    /// Without a tag column.
    pub const PLAIN_BOARD: u32 = 2;
    /// The columns of [`BOARD`], in their order.
    pub const C_OPEN: u32 = 1;
    pub const C_DOING: u32 = 2;
    pub const C_REVIEW: u32 = 3;
    pub const C_CLOSED: u32 = 4;
    /// The column `open` of [`PLAIN_BOARD`].
    pub const C_PLAIN_OPEN: u32 = 5;

    /// By [`MEMBER`], on [`TASK`].
    pub const COMMENT: u32 = 1;
    /// By [`OWNER`], on [`TASK`].
    pub const OWNERS_COMMENT: u32 = 2;

    /// No row has this id.
    pub const NOBODY: u32 = 9999;
}
#[allow(clippy::wildcard_imports, reason = "the names of the table")]
use ids::*;

/// The milliseconds of `starteddt` of [`TASK`].
const STARTED: &str = "2026-01-05T10:11:12.250Z";

/// A text that a page has to escape.
const MARKUP: &str = "A <b>\"bold\"</b> & 'plain' &amp; text";

/// Who makes a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Who {
    Owner,
    Member,
    Viewer,
    /// A user without a role in the project.
    Outsider,
    /// A platform administrator without a role in the project.
    Admin,
}
use Who::{Admin, Member, Outsider, Owner, Viewer};

/// What a request carries.
#[derive(Debug, Clone)]
pub enum Body {
    None,
    /// The JSON body, from which the form is made.
    Json(Value),
    /// What only one of the formats can say, or a user or a tag that each names in its own way.
    Raw {
        form: &'static str,
        json: &'static str,
    },
}

impl From<Value> for Body {
    fn from(json: Value) -> Self {
        if json.is_null() {
            Self::None
        } else {
            Self::Json(json)
        }
    }
}

impl From<(&'static str, &'static str)> for Body {
    fn from((form, json): (&'static str, &'static str)) -> Self {
        Self::Raw { form, json }
    }
}

/// A request to one application.
#[derive(Debug, Clone)]
pub struct Request {
    pub method: String,
    /// After `/projects/<project>`; or `/projects` itself, or a path under `/users`.
    pub path: String,
    pub body: Body,
    /// Whether the address has spaces around the name of the project.
    pub spaced: bool,
    /// Whether the address names a project that does not exist.
    pub elsewhere: bool,
}

impl Request {
    fn new(line: &str, body: Body) -> Self {
        let (method, path) = line.split_once(' ').expect("a method and a path");
        Self {
            method: method.to_owned(),
            path: path.to_owned(),
            body,
            spaced: false,
            elsewhere: false,
        }
    }

    /// Its whole path, when it is about `project`.
    pub fn address(&self, project: &str) -> String {
        if ["/projects", "/users/"]
            .iter()
            .any(|own| self.path.starts_with(own))
        {
            self.path.clone()
        } else {
            let project = if self.elsewhere { "nowhere" } else { project };
            let space = if self.spaced { "%20" } else { "" };
            let path = self.path.trim_end_matches('/');
            format!("/projects/{space}{project}{space}{path}")
        }
    }
}

/// What an accepted read shows, and is compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shown {
    WorkItems,
    WorkItem,
    Tags,
    Tag,
    Sprints,
    Sprint,
    Releases,
    Release,
    Boards,
    Members,
    Comments,
    Comment,
    Audit,
    Projects,
    Project,
    /// The users found by a search.
    Users,
    User,
    Photo,
    Gantt,
    /// The cards of one column.
    Cards,
    /// The columns of a board, with their cards.
    Board,
}

/// One request, made through both applications.
#[derive(Debug)]
pub struct Case {
    /// Its name in the failure messages and in `differences.rs`.
    pub name: &'static str,
    pub who: Who,
    /// Requests that must succeed in both projects before it, by the WEB API.
    pub first: Vec<(Who, String, Value)>,
    pub website: Request,
    pub web_api: Request,
    /// What is compared of an accepted read; `None` for a write.
    pub shown: Option<Shown>,
    /// The Work Item whose update the database fails, in both projects.
    pub failing: Option<u32>,
    /// A part of the result, in both.
    pub expect: &'static str,
}

/// The results of the writes that are accepted.
pub const CHANGES: &str = "accepted, changes rows";
const NO_CHANGE: &str = "accepted, changes nothing";

/// A write.
fn write(
    name: &'static str,
    who: Who,
    request: impl AsRef<str>,
    body: impl Into<Body>,
    expect: &'static str,
) -> Case {
    let request = Request::new(request.as_ref(), body.into());
    Case {
        name,
        who,
        first: Vec::new(),
        website: request.clone(),
        web_api: request,
        shown: None,
        failing: None,
        expect,
    }
}

/// A read of `path`, with the query strings `website` and `web_api`.
fn read(
    name: &'static str,
    who: Who,
    shown: Shown,
    path: impl AsRef<str>,
    (website, web_api): (&str, &str),
    expect: &'static str,
) -> Case {
    let request = |query: &str| {
        let mark = if query.is_empty() { "" } else { "?" };
        Request::new(&format!("GET {}{mark}{query}", path.as_ref()), Body::None)
    };
    Case {
        name,
        who,
        first: Vec::new(),
        website: request(website),
        web_api: request(web_api),
        shown: Some(shown),
        failing: None,
        expect,
    }
}

impl Case {
    /// After this request, made in both projects.
    fn after(mut self, who: Who, request: impl Into<String>, body: Value) -> Self {
        self.first.push((who, request.into(), body));
        self
    }

    /// While the database fails every update of the Work Item `wiid`.
    fn failing_at(mut self, wiid: u32) -> Self {
        self.failing = Some(wiid);
        self
    }

    /// With spaces around the name of the project in both addresses (FR-PRJ-005, FR-PLT-006).
    fn with_spaces(mut self) -> Self {
        self.website.spaced = true;
        self.web_api.spaced = true;
        self
    }

    /// Whether both requests name the same things in the same way: else a refusal of each names
    /// what that request gave, and the data is not compared.
    pub fn is_said_once(&self) -> bool {
        (self.is_bulk() || self.website.path == self.web_api.path)
            && !matches!(self.website.body, Body::Raw { .. })
    }

    /// Whether it changes several Work Items, each on its own.
    pub fn is_bulk(&self) -> bool {
        self.website.path == "/workitems/bulk"
    }

    /// Against another operation of the WEB API with the same meaning.
    fn against(mut self, request: impl AsRef<str>, body: Value) -> Self {
        self.web_api = Request::new(request.as_ref(), body.into());
        self
    }

    /// With another address on the WEB API.
    fn web_api_at(mut self, path: impl Into<String>) -> Self {
        self.web_api.path = path.into();
        self
    }
}

/// Builds the project of the WEBSITE, which `Projects` then copies.
#[allow(clippy::too_many_lines, reason = "one list of requests")]
pub async fn starting_state(clients: &Clients) {
    let make = async |who: Who, request: String, body: Value| {
        clients
            .prepare(Application::Website, who, &request, &body)
            .await
    };
    let create = async |who: Who, what: &str, body: Value, id: u32| {
        let answer = make(who, format!("POST /{what}"), body).await;
        assert_eq!(answer["id"], id, "{answer}");
    };
    for (id, name, value) in [
        (DOING, "doing", None),
        (REVIEW, "review", None),
        (HIGH, "priority", Some("high")),
        (LOW, "priority", Some("low")),
        (BUG, "bug", None),
        (SPARE, "spare", None),
    ] {
        create(Member, "tags", json!({"name": name, "value": value}), id).await;
    }
    for (id, name) in [
        (CLOSED_SPRINT, "Closed"),
        (ACTIVE, "Active"),
        (NEXT, "Next"),
        (EMPTY_SPRINT, "Empty"),
    ] {
        let body = json!({"name": name, "startdt": "2026-01-05", "enddt": "2026-01-16"});
        create(Member, "sprints", body, id).await;
    }
    for (id, name) in [(RELEASED, "1.0"), (PLANNED, "2.0"), (EMPTY_RELEASE, "3.0")] {
        let body = json!({"name": name, "plandt": "2026-02-01"});
        create(Member, "releases", body, id).await;
    }
    let body = json!({"name": "Delivery", "tags": [DOING, REVIEW]});
    create(Owner, "boards", body, BOARD).await;
    create(Owner, "boards", json!({"name": "Plain"}), PLAIN_BOARD).await;
    let board = make(Member, format!("GET /boards/{BOARD}"), Value::Null).await;
    for (at, id) in [C_OPEN, C_DOING, C_REVIEW, C_CLOSED]
        .into_iter()
        .enumerate()
    {
        assert_eq!(board["columns"][at]["id"], id, "{board}");
    }
    let board = make(Member, format!("GET /boards/{PLAIN_BOARD}"), Value::Null).await;
    assert_eq!(board["columns"][0]["id"], C_PLAIN_OPEN, "{board}");

    for (id, kind, more) in [
        (EPIC, "epic", json!({})),
        (FEATURE, "feature", json!({"parent": EPIC})),
        (STORY, "userstory", json!({"parent": FEATURE})),
        (
            TASK,
            "task",
            json!({"parent": STORY, "sprint": NEXT, "release": PLANNED, "assignee": MEMBER,
                "tags": [DOING, HIGH], "planstart": "2026-01-06", "planend": "2026-01-08",
                "starteddt": STARTED}),
        ),
        (DONE, "task", json!({"parent": STORY})),
        (ISSUE, "issue", json!({})),
        (OLD_STORY, "userstory", json!({})),
        (OLD_TASK, "task", json!({"parent": OLD_STORY})),
        (IN_CLOSED_SPRINT, "task", json!({"sprint": CLOSED_SPRINT})),
        (IN_RELEASED, "task", json!({"release": RELEASED})),
        (FREE, "task", json!({"tags": [DOING, BUG]})),
        (REVIEWED, "task", json!({"tags": [REVIEW]})),
        (FREE_ISSUE, "issue", json!({})),
    ] {
        let mut body = json!({"kind": kind, "title": format!("A {kind}"), "desc": "As agreed."});
        let members = body.as_object_mut().expect("an object");
        members.extend(more.as_object().expect("an object").clone());
        create(Member, "workitems", body, id).await;
    }
    for id in PLAIN..=LAST {
        let body = json!({"kind": "task", "title": format!("Plain {id}"), "desc": "To fill."});
        create(Member, "workitems", body, id).await;
    }
    for request in [
        format!("PUT /workitems/{ISSUE}/blocks/{TASK}"),
        format!("PUT /workitems/{ISSUE}/blocks/{FREE_ISSUE}"),
        format!("POST /sprints/{CLOSED_SPRINT}/activate"),
        format!("POST /workitems/{DONE}/close"),
        format!("POST /workitems/{OLD_TASK}/close"),
        format!("POST /workitems/{OLD_STORY}/close"),
        format!("POST /workitems/{IN_CLOSED_SPRINT}/close"),
        format!("POST /workitems/{IN_RELEASED}/close"),
        format!("POST /sprints/{CLOSED_SPRINT}/close"),
        format!("POST /sprints/{ACTIVE}/activate"),
    ] {
        make(Member, request, Value::Null).await;
    }
    let body = json!({"releaseddt": "2026-02-02"});
    make(Member, format!("POST /releases/{RELEASED}/release"), body).await;
    for (who, id) in [(Member, COMMENT), (Owner, OWNERS_COMMENT)] {
        let what = format!("workitems/{TASK}/comments");
        create(who, &what, json!({"kind": "NOTE", "text": "Seen."}), id).await;
    }
    // Before the copy, so that both projects have the same instant of the change.
    let body = json!({"text": MARKUP});
    make(Owner, format!("PATCH /comments/{OWNERS_COMMENT}"), body).await;
    // Each other form of a change in the audit log, and back.
    for color in [json!("#ff8800"), Value::Null] {
        make(
            Member,
            format!("PATCH /tags/{SPARE}"),
            json!({"color": color}),
        )
        .await;
    }
    for limit in [json!(5), Value::Null] {
        let column = format!("PATCH /boards/{BOARD}/columns/{C_REVIEW}");
        make(Owner, column, json!({"wip_limit": limit})).await;
    }
    for (from, to) in [(C_REVIEW, C_DOING), (C_DOING, C_REVIEW)] {
        let body = json!({"wiid": REVIEWED, "from": from, "to": to});
        make(Member, format!("POST /boards/{BOARD}/moves"), body).await;
    }
    for wiids in [[FREE, TASK], [TASK, FREE]] {
        let column = format!("PUT /boards/{BOARD}/columns/{C_DOING}/order");
        make(Member, column, json!({"wiids": wiids})).await;
    }
}

/// Every case.
pub fn cases() -> Vec<Case> {
    let mut cases = cases_by_hand();
    cases.extend(without_access(&cases));
    cases
}

/// Every operation that both applications offer in a project, asked by a user without a role in it, and
/// in a project that does not exist: with the valid request of its accepted case in `cases`, and with
/// one that the business layer refuses for its input. Whatever is wrong first, both say the same.
fn without_access(cases: &[Case]) -> Vec<Case> {
    const LISTS: [&str; 8] = [
        "workitems",
        "comments",
        "members",
        "tags",
        "sprints",
        "releases",
        "boards",
        "audit",
    ];
    let web_api = routes::web_api();
    let mut made = Vec::new();
    for route in routes::website() {
        if !web_api.contains(&route) || !route.path.starts_with("/projects/{}") {
            continue;
        }
        let valid = cases
            .iter()
            .find(|case| {
                !matches!(case.who, Outsider | Admin)
                    && !case.website.spaced
                    && (case.shown.is_some() || case.expect.ends_with(CHANGES))
                    && goes_to(&case.web_api, &route)
            })
            .unwrap_or_else(|| panic!("no accepted case for {route}"));
        let mut requests = vec![("", valid.website.clone(), valid.web_api.clone(), false)];
        if !matches!(valid.website.body, Body::None) {
            let empty = |request: &Request| Request {
                body: Body::Json(json!({})),
                ..request.clone()
            };
            let (website, web_api) = (empty(&valid.website), empty(&valid.web_api));
            requests.push((", nothing sent", website, web_api, true));
        }
        if route.method == "GET" && LISTS.iter().any(|list| route.path.ends_with(list)) {
            let ordered = |request: &Request| Request {
                path: format!(
                    "{}?order=x",
                    request.path.split('?').next().unwrap_or_default()
                ),
                ..request.clone()
            };
            let (website, web_api) = (ordered(&valid.website), ordered(&valid.web_api));
            requests.push((", a wrong order", website, web_api, true));
        }
        for (what, website, web_api, is_wrong) in requests {
            for (whose, who, elsewhere, refusal) in [
                ("without a role", Outsider, false, "FORBIDDEN (FR-ACC-024)"),
                ("in no project", valid.who, true, "refused 404 NOT_FOUND"),
            ] {
                let at = |request: &Request| Request {
                    elsewhere,
                    ..request.clone()
                };
                made.push(Case {
                    name: String::leak(format!("{route}: {whose}{what}")),
                    who,
                    first: Vec::new(),
                    website: at(&website),
                    web_api: at(&web_api),
                    shown: valid.shown,
                    failing: None,
                    expect: if is_wrong { "refused 4" } else { refusal },
                });
            }
        }
    }
    made
}

/// The cases written below.
fn cases_by_hand() -> Vec<Case> {
    [
        projects_and_members(),
        new_work_items(),
        changes_of_work_items(),
        closing_and_links(),
        tags_and_comments(),
        sprints(),
        releases(),
        boards(),
        changes_of_boards(),
        moves_of_columns(),
        cards(),
        no_value(),
        bulk_edits(),
        bulk_assignments(),
        requests_not_read(),
        reads(),
        limits_of_reads(),
        fields_of_reads(),
        filters(),
        filters_of_the_other_lists(),
        dates(),
        names_with_spaces(),
    ]
    .into_iter()
    .flatten()
    .collect()
}

#[rustfmt::skip]
fn projects_and_members() -> Vec<Case> {
    let owner = format!("/members/{OWNER}");
    let viewer = format!("/members/{VIEWER}");
    vec![
        write("project: edit", Owner, "PATCH /", json!({"desc": "New."}), CHANGES),
        write("project: edit as a member", Member, "PATCH /", json!({"desc": "New."}), "FORBIDDEN"),
        write("project: edit without a role", Outsider, "PATCH /", json!({"desc": "N"}), "FORBIDDEN"),
        write("project: edit nothing", Owner, "PATCH /", json!({}), NO_CHANGE),
        write("member: add", Owner, "POST /members", json!({"user": OUTSIDER, "role": "viewer"}), CHANGES),
        write("member: add by e-mail address", Owner, "POST /members", ("user=5&role=viewer",
            r#"{"user":"Outsider-1@example.test","role":"viewer"}"#), CHANGES),
        write("member: add one who is", Owner, "POST /members", json!({"user": VIEWER, "role": "owner"}),
            "ACC_ALREADY_MEMBER"),
        write("member: add without a field", Owner, "POST /members", json!({}),
            "[user REQUIRED FR-ACC-009, role REQUIRED FR-ACC-002]"),
        // FR-ACC-032: the role that the form shows at first is not a default of the operation.
        write("member: add without a role", Owner, "POST /members", json!({"user": OUTSIDER}),
            "[role REQUIRED FR-ACC-002]"),
        write("member: add with a wrong role as a member", Member, "POST /members",
            json!({"user": OUTSIDER, "role": "chief"}), "VALIDATION_FAILED"),
        write("member: add as a member", Member, "POST /members", json!({"user": OUTSIDER,
            "role": "viewer"}), "FORBIDDEN"),
        write("member: add nobody as a member", Member, "POST /members", ("user=9999&role=viewer",
            r#"{"user":"nobody@example.test","role":"viewer"}"#), "FORBIDDEN"),
        write("member: add nobody with a wrong role", Owner, "POST /members", ("user=9999&role=chief",
            r#"{"user":"nobody@example.test","role":"chief"}"#), "VALIDATION_FAILED"),
        write("member: add one who is no user", Owner, "POST /members", json!({"user": NOBODY,
            "role": "viewer"}), "NOT_FOUND"),
        write("member: add a deactivated user", Owner, "POST /members", json!({"user": FORMER,
            "role": "viewer"}), "ACC_USER_DEACTIVATED"),
        write("member: change the role", Owner, format!("PATCH {viewer}"), json!({"role": "member"}),
            CHANGES),
        write("member: the same role", Owner, format!("PATCH {viewer}"), json!({"role": "viewer"}),
            NO_CHANGE),
        write("member: another role for the last owner", Owner, format!("PATCH {owner}"),
            json!({"role": "member"}), "ACC_LAST_OWNER"),
        write("member: a wrong role for the last owner", Owner, format!("PATCH {owner}"),
            json!({"role": "Owner"}), "VALIDATION_FAILED"),
        write("member: another role for one of two owners", Owner, format!("PATCH {owner}"),
            json!({"role": "member"}), CHANGES).after(Owner, format!("PATCH {viewer}"),
            json!({"role": "owner"})),
        write("member: a role for one who is none", Owner, format!("PATCH /members/{OUTSIDER}"),
            json!({"role": "member"}), "NOT_FOUND"),
        write("member: a role as a viewer", Viewer, format!("PATCH {viewer}"), json!({"role": "owner"}),
            "FORBIDDEN"),
        write("member: remove", Owner, format!("DELETE {viewer}"), Value::Null, CHANGES),
        write("member: remove by e-mail address", Owner, format!("DELETE {viewer}"), Value::Null, CHANGES)
            .web_api_at("/members/viewer-1@example.test"),
        write("member: remove the last owner", Owner, format!("DELETE {owner}"), Value::Null,
            "ACC_LAST_OWNER"),
        write("member: remove one who is none", Owner, format!("DELETE /members/{OUTSIDER}"), Value::Null,
            "NOT_FOUND"),
        write("member: remove as a member", Member, format!("DELETE {viewer}"), Value::Null, "FORBIDDEN"),
        write("member: remove the last owner as a member", Member, format!("DELETE {owner}"), Value::Null,
            "FORBIDDEN"),
    ]
}

/// A new Work Item of `kind` with `more`.
fn item(kind: &str, more: &Value) -> Value {
    let mut body = json!({"kind": kind, "title": "New", "desc": "As agreed."});
    let members = body.as_object_mut().expect("an object");
    members.extend(more.as_object().expect("an object").clone());
    body
}

#[rustfmt::skip]
fn new_work_items() -> Vec<Case> {
    let new = |name, who, body: Value, expect| write(name, who, "POST /workitems", body, expect);
    vec![
        new("new item: every field", Member, item("task", &json!({"parent": STORY, "sprint": ACTIVE,
            "release": PLANNED, "assignee": MEMBER, "tags": [DOING, BUG], "planstart": "2026-01-06",
            "planend": "2026-01-07", "starteddt": "2026-01-06T08:00:00"})), CHANGES),
        new("new item: only what is required", Member, item("epic", &json!({})), CHANGES),
        new("new item: nothing", Member, json!({}), "VALIDATION_FAILED"),
        new("new item: wrong fields and references", Member, json!({"kind": "bug", "title": " ",
            "desc": "", "parent": NOBODY, "sprint": NOBODY, "planstart": "2026-02-30",
            "starteddt": "soon"}), "VALIDATION_FAILED"),
        new("new item: a wrong field as a viewer", Viewer, item("task", &json!({"title": ""})),
            "VALIDATION_FAILED"),
        new("new item: a wrong field without a role", Outsider, item("task", &json!({"title": ""})),
            "[title REQUIRED"),
        new("new item: as a viewer", Viewer, item("task", &json!({})), "FORBIDDEN"),
        new("new item: references that are not there as a viewer", Viewer, item("task",
            &json!({"parent": NOBODY, "tags": [NOBODY]})), "FORBIDDEN"),
        new("new item: without a role", Outsider, item("task", &json!({})), "FORBIDDEN"),
        new("new item: end before start", Member, item("task", &json!({"planstart": "2026-01-07",
            "planend": "2026-01-06"})), CHANGES),
        new("new item: a parent that is not there", Member, item("task", &json!({"parent": NOBODY})),
            "REFERENCE_NOT_FOUND"),
        new("new item: a Sprint that is not there", Member, item("task", &json!({"sprint": NOBODY})),
            "REFERENCE_NOT_FOUND"),
        new("new item: a Release that is not there", Member, item("task", &json!({"release": NOBODY})),
            "REFERENCE_NOT_FOUND"),
        new("new item: a tag that is not there", Member, item("task", &json!({"tags": [BUG, NOBODY]})),
            "NOT_FOUND"),
        new("new item: a parent of a wrong kind", Member, item("epic", &json!({"parent": STORY})),
            "WI_PARENT_NOT_ALLOWED"),
        new("new item: a closed parent", Member, item("task", &json!({"parent": OLD_STORY})),
            "CLS_PARENT_CLOSED"),
        new("new item: a closed parent of a wrong kind", Member, item("epic",
            &json!({"parent": OLD_STORY})), "CLS_PARENT_CLOSED"),
        new("new item: a closed Sprint", Member, item("task", &json!({"sprint": CLOSED_SPRINT})),
            "SPR_ASSIGNMENT_FROZEN"),
        new("new item: an Epic in a Sprint", Member, item("epic", &json!({"sprint": ACTIVE})),
            "SPR_KIND_NOT_ALLOWED"),
        new("new item: an Epic in a closed Sprint", Member, item("epic",
            &json!({"sprint": CLOSED_SPRINT})), "SPR_KIND_NOT_ALLOWED"),
        new("new item: in a released Release", Member, item("task", &json!({"release": RELEASED})),
            "REL_ASSIGNMENT_FROZEN"),
        new("new item: an Issue in a released Release", Member, item("issue",
            &json!({"release": RELEASED})), "REL_KIND_NOT_ALLOWED"),
        new("new item: a closed parent, Sprint and Release at once", Member, item("task",
            &json!({"parent": OLD_STORY, "sprint": CLOSED_SPRINT, "release": RELEASED,
            "assignee": OUTSIDER, "tags": [HIGH, LOW]})), "WI_ASSIGNEE_INELIGIBLE"),
        new("new item: two tags of one name", Member, item("task", &json!({"tags": [HIGH, LOW]})),
            "TAG_NAME_CONFLICT"),
        new("new item: a tag given twice", Member, item("task", &json!({"tags": [BUG, BUG]})), CHANGES),
        new("new item: a user without a role", Member, item("task", &json!({"assignee": OUTSIDER})),
            "WI_ASSIGNEE_INELIGIBLE"),
        new("new item: a deactivated user", Member, item("task", &json!({"assignee": FORMER})),
            "WI_ASSIGNEE_INELIGIBLE"),
        new("new item: a viewer", Member, item("task", &json!({"assignee": VIEWER})),
            "WI_ASSIGNEE_INELIGIBLE"),
        new("new item: nobody", Member, item("task", &json!({"assignee": NOBODY})), "NOT_FOUND"),
        // The same user, named by id on the WEBSITE and by e-mail address on the WEB API.
        write("new item: a user by e-mail address", Member, "POST /workitems",
            ("kind=task&title=New&desc=D&assignee=3",
            r#"{"kind":"task","title":"New","desc":"D","assignee":"member-1@example.test"}"#), CHANGES),
        write("new item: no title, and nobody by e-mail address", Member, "POST /workitems",
            ("kind=task&title=&desc=D&assignee=9999",
            r#"{"kind":"task","title":"","desc":"D","assignee":"nobody@example.test"}"#),
            "VALIDATION_FAILED"),
        write("new item: nobody by e-mail address as a viewer", Viewer, "POST /workitems",
            ("kind=task&title=New&desc=D&assignee=9999",
            r#"{"kind":"task","title":"New","desc":"D","assignee":"nobody@example.test"}"#), "FORBIDDEN"),
        write("new item: no title, by e-mail address as a viewer", Viewer, "POST /workitems",
            ("kind=task&title=&desc=D&assignee=3",
            r#"{"kind":"task","title":"","desc":"D","assignee":"member-1@example.test"}"#),
            "VALIDATION_FAILED"),
        // FR-TAG-021: the same tag, by its id and by its written form.
        write("new item: tags by their written form", Member, "POST /workitems",
            ("kind=task&title=New&desc=D&tag=1&tag=3",
            r#"{"kind":"task","title":"New","desc":"D","tags":["doing","priority::high"]}"#), CHANGES),
        write("new item: no title, and an unknown tag by its written form", Member, "POST /workitems",
            ("kind=task&title=&desc=D&tag=9999",
            r#"{"kind":"task","title":"","desc":"D","tags":["nope"]}"#), "VALIDATION_FAILED"),
    ]
}

#[rustfmt::skip]
fn changes_of_work_items() -> Vec<Case> {
    let edit = |name, who, id: u32, body: Value, expect| {
        write(name, who, format!("PATCH /workitems/{id}"), body, expect)
    };
    vec![
        edit("edit item: several fields", Member, FREE, json!({"title": "Other", "desc": "Other.",
            "parent": STORY, "sprint": ACTIVE, "release": PLANNED, "assignee": OWNER,
            "planstart": "2026-01-06", "planend": "2026-01-07"}), CHANGES),
        edit("edit item: clear every field", Member, TASK, json!({"parent": null, "sprint": null,
            "release": null, "assignee": null, "planstart": null, "planend": null, "starteddt": null}),
            CHANGES),
        edit("edit item: nothing", Member, FREE, json!({}), NO_CHANGE),
        edit("edit item: the values it has", Member, TASK, json!({"title": "A task", "sprint": NEXT,
            "assignee": MEMBER}), NO_CHANGE),
        edit("edit item: no title", Member, FREE, json!({"title": ""}), "VALIDATION_FAILED"),
        edit("edit item: no title as a viewer", Viewer, FREE, json!({"title": ""}), "VALIDATION_FAILED"),
        edit("edit item: no title of one that is not there", Member, NOBODY, json!({"title": ""}),
            "VALIDATION_FAILED"),
        edit("edit item: as a viewer", Viewer, FREE, json!({"title": "Other"}), "FORBIDDEN"),
        edit("edit item: one that is not there as a viewer", Viewer, NOBODY, json!({"title": "Other"}),
            "FORBIDDEN"),
        edit("edit item: without a role", Outsider, FREE, json!({"title": "Other"}), "FORBIDDEN"),
        edit("edit item: one that is not there", Member, NOBODY, json!({"title": "Other"}), "NOT_FOUND"),
        edit("edit item: another kind", Member, FREE, json!({"kind": "defect"}), "WI_KIND_IMMUTABLE"),
        edit("edit item: the same kind", Member, FREE, json!({"kind": "task"}), NO_CHANGE),
        edit("edit item: itself as parent", Member, STORY, json!({"parent": STORY}),
            "WI_PARENT_NOT_ALLOWED"),
        edit("edit item: a parent of a wrong kind", Member, FREE, json!({"parent": TASK}),
            "WI_PARENT_NOT_ALLOWED"),
        edit("edit item: a closed parent", Member, FREE, json!({"parent": OLD_STORY}),
            "CLS_NEW_PARENT_CLOSED"),
        edit("edit item: into a closed Sprint", Member, FREE, json!({"sprint": CLOSED_SPRINT}),
            "SPR_ASSIGNMENT_FROZEN"),
        edit("edit item: an Epic into a closed Sprint", Member, EPIC, json!({"sprint": CLOSED_SPRINT}),
            "SPR_KIND_NOT_ALLOWED"),
        edit("edit item: out of a closed Sprint", Member, IN_CLOSED_SPRINT, json!({"sprint": null}),
            "SPR_ASSIGNMENT_FROZEN"),
        edit("edit item: into a released Release", Member, FREE, json!({"release": RELEASED}),
            "REL_ASSIGNMENT_FROZEN"),
        edit("edit item: an Issue into a released Release", Member, FREE_ISSUE,
            json!({"release": RELEASED}), "REL_KIND_NOT_ALLOWED"),
        edit("edit item: out of a released Release", Member, IN_RELEASED, json!({"release": null}),
            "REL_ASSIGNMENT_FROZEN"),
        edit("edit item: a closed Sprint and a released Release", Member, FREE,
            json!({"sprint": CLOSED_SPRINT, "release": RELEASED, "parent": OLD_STORY}),
            "CLS_NEW_PARENT_CLOSED"),
        edit("edit item: a closed one", Member, DONE, json!({"title": "Other"}), CHANGES),
        edit("edit item: a user without a role", Member, FREE, json!({"assignee": OUTSIDER}),
            "WI_ASSIGNEE_INELIGIBLE"),
        edit("edit item: end before the start it has", Member, TASK, json!({"planend": "2026-01-01"}),
            CHANGES),
        // FR-PLT-006, FR-WI-026: the forms of a date-time, all but the one with four digits accepted.
        edit("edit item: a start without `Z`", Member, FREE, json!({"starteddt": "2026-01-06T08:00:00"}),
            CHANGES),
        edit("edit item: a start without seconds", Member, FREE, json!({"starteddt": "2026-01-06T08:00"}),
            CHANGES),
        edit("edit item: a start with milliseconds", Member, FREE,
            json!({"starteddt": "2026-01-06T08:00:00.125Z"}), CHANGES),
        edit("edit item: a start with four digits", Member, FREE,
            json!({"starteddt": "2026-01-06T08:00:00.1250Z"}), "VALIDATION_FAILED"),
        edit("edit item: the start shown, without its milliseconds", Member, TASK,
            json!({"starteddt": "2026-01-05T10:11:12", "starteddt_stored": STARTED}), NO_CHANGE),
        write("edit item: a user by e-mail address", Member, format!("PATCH /workitems/{FREE}"),
            ("assignee=2", r#"{"assignee":"owner-1@example.test"}"#), CHANGES),
        write("edit item: no title, and nobody by e-mail address", Member,
            format!("PATCH /workitems/{FREE}"), ("title=&assignee=9999",
            r#"{"title":"","assignee":"nobody@example.test"}"#), "VALIDATION_FAILED"),
    ]
}

/// FR-PLT-038: a field that cannot be cleared given with no value, `null` on the WEB API and an empty
/// text on the WEBSITE: refused in the same way, with nothing changed. The state of a bulk edit, which
/// the WEBSITE cannot say, is in `rules_bulk_edit.rs`.
#[rustfmt::skip]
fn no_value() -> Vec<Case> {
    let edit = |name, path: String, body: Value, expect| {
        write(name, Owner, format!("PATCH {path}"), body, expect)
    };
    let free = || format!("/workitems/{FREE}");
    vec![
        edit("no value: the title of a Work Item", free(), json!({"title": null, "sprint": ACTIVE}),
            "[title REQUIRED FR-PLT-006]"),
        edit("no value: kind, title and description", free(), json!({"kind": null, "title": null,
            "desc": null}), "[kind REQUIRED FR-PLT-006, title REQUIRED FR-PLT-006, desc REQUIRED FR-PLT-006]"),
        edit("no value: the text of a comment", format!("/comments/{COMMENT}"), json!({"text": null}),
            "[text REQUIRED FR-PLT-006]"),
        edit("no value: the name of a tag", format!("/tags/{BUG}"), json!({"name": null}),
            "[name REQUIRED FR-PLT-006]"),
        edit("no value: the name and the dates of a Sprint", format!("/sprints/{NEXT}"),
            json!({"name": null, "startdt": null, "enddt": null}),
            "[name REQUIRED FR-PLT-006, startdt REQUIRED FR-PLT-006, enddt REQUIRED FR-PLT-006]"),
        edit("no value: the name of a Release", format!("/releases/{PLANNED}"), json!({"name": null}),
            "[name REQUIRED FR-PLT-006]"),
        edit("no value: the name of a board", format!("/boards/{BOARD}"), json!({"name": null,
            "base": base()}), "[name REQUIRED FR-PLT-006]"),
        edit("no value: the role of a member", format!("/members/{VIEWER}"), json!({"role": null}),
            "[role REQUIRED FR-PLT-006]"),
    ]
}

#[rustfmt::skip]
fn closing_and_links() -> Vec<Case> {
    let act = |name, who, request: String, expect| write(name, who, request, Value::Null, expect);
    let close = |name, who, id: u32, expect| act(name, who, format!("POST /workitems/{id}/close"), expect);
    let reopen = |name, who, id: u32, expect| act(name, who, format!("POST /workitems/{id}/reopen"), expect);
    let delete = |name, who, id: u32, expect| act(name, who, format!("DELETE /workitems/{id}"), expect);
    let block = |name, who, (id, blocked): (u32, u32), expect| {
        act(name, who, format!("PUT /workitems/{id}/blocks/{blocked}"), expect)
    };
    let unblock = |name, who, (id, blocked): (u32, u32), expect| {
        act(name, who, format!("DELETE /workitems/{id}/blocks/{blocked}"), expect)
    };
    vec![
        close("close", Member, FREE, CHANGES),
        close("close: with an open child", Member, STORY, "CLS_OPEN_CHILDREN"),
        close("close: blocked", Member, TASK, "CLS_BLOCKED_BY_OPEN_ISSUE"),
        close("close: a closed one", Member, DONE, "CLS_ALREADY_CLOSED"),
        close("close: as a viewer, with an open child", Viewer, STORY, "FORBIDDEN"),
        close("close: without a role", Outsider, FREE, "FORBIDDEN"),
        close("close: one that is not there", Member, NOBODY, "NOT_FOUND"),
        reopen("reopen", Member, DONE, CHANGES),
        reopen("reopen: with a closed parent", Member, OLD_TASK, "CLS_PARENT_CLOSED"),
        reopen("reopen: in a closed Sprint", Member, IN_CLOSED_SPRINT, "CLS_REOPEN_FROZEN"),
        reopen("reopen: in a released Release", Member, IN_RELEASED, "CLS_REOPEN_FROZEN"),
        reopen("reopen: an open one", Member, FREE, "CLS_NOT_CLOSED"),
        reopen("reopen: as a viewer", Viewer, DONE, "FORBIDDEN"),
        delete("delete item", Member, FREE, CHANGES),
        delete("delete item: with children", Member, STORY, CHANGES),
        delete("delete item: with links, tags and comments", Member, TASK, CHANGES),
        delete("delete item: in a closed Sprint", Member, IN_CLOSED_SPRINT, "WI_DELETE_FROZEN"),
        delete("delete item: in a released Release", Member, IN_RELEASED, "WI_DELETE_FROZEN"),
        delete("delete item: in a closed Sprint as a viewer", Viewer, IN_CLOSED_SPRINT, "FORBIDDEN"),
        delete("delete item: one that is not there", Member, NOBODY, "NOT_FOUND"),
        block("block", Member, (FREE_ISSUE, FREE), CHANGES),
        block("block: itself", Member, (ISSUE, ISSUE), "WI_SELF_BLOCK"),
        block("block: itself, by a Task", Member, (TASK, TASK), "WI_BLOCKER_NOT_ISSUE"),
        block("block: by a Task", Member, (TASK, FREE), "WI_BLOCKER_NOT_ISSUE"),
        block("block: a link that is there", Member, (ISSUE, TASK), "WI_LINK_EXISTS"),
        block("block: a closed one", Member, (ISSUE, DONE), "CLS_LINK_TO_CLOSED_ITEM"),
        block("block: in a circle", Member, (FREE_ISSUE, ISSUE), "WI_BLOCKING_CYCLE"),
        block("block: one that is not there", Member, (ISSUE, NOBODY), "NOT_FOUND"),
        block("block: itself as a viewer", Viewer, (ISSUE, ISSUE), "FORBIDDEN"),
        unblock("unblock", Member, (ISSUE, TASK), CHANGES),
        unblock("unblock: a link that is not there", Member, (ISSUE, FREE), "NOT_FOUND"),
        unblock("unblock: as a viewer", Viewer, (ISSUE, TASK), "FORBIDDEN"),
    ]
}

#[rustfmt::skip]
fn tags_and_comments() -> Vec<Case> {
    let apply = |name, who, (id, tag): (u32, u32), expect| {
        write(name, who, format!("PUT /workitems/{id}/tags/{tag}"), Value::Null, expect)
    };
    let remove = |name, who, (id, tag): (u32, u32), expect| {
        write(name, who, format!("DELETE /workitems/{id}/tags/{tag}"), Value::Null, expect)
    };
    let written = |id: u32, tag: &str| format!("/workitems/{id}/tags/{tag}");
    let comments = format!("/workitems/{TASK}/comments");
    let note = json!({"kind": "NOTE", "text": "Done."});
    vec![
        apply("apply a tag", Member, (FREE, SPARE), CHANGES),
        apply("apply a tag: another of its name", Member, (TASK, LOW), CHANGES),
        apply("apply a tag: one that it has", Member, (TASK, HIGH), "TAG_ALREADY_APPLIED"),
        apply("apply a tag: one that is not there", Member, (TASK, NOBODY), "NOT_FOUND"),
        apply("apply a tag: one that is not there as a viewer", Viewer, (TASK, NOBODY), "FORBIDDEN"),
        apply("apply a tag: to a closed Work Item", Member, (DONE, BUG), CHANGES),
        apply("apply a tag: by its written form", Member, (TASK, LOW), CHANGES).web_api_at(written(TASK,
            "priority::low")),
        apply("apply a tag: an unknown written form as a viewer", Viewer, (TASK, NOBODY), "FORBIDDEN")
            .web_api_at(written(TASK, "nope")),
        apply("apply a tag: an unknown written form", Member, (TASK, NOBODY), "NOT_FOUND")
            .web_api_at(written(TASK, "nope")),
        remove("remove a tag", Member, (TASK, DOING), CHANGES),
        remove("remove a tag: one that it has not", Member, (TASK, SPARE), "NOT_FOUND"),
        remove("remove a tag: as a viewer", Viewer, (TASK, DOING), "FORBIDDEN"),
        write("new tag", Member, "POST /tags", json!({"name": "area", "value": "web", "color": "#1122aa",
            "desc": "The site."}), CHANGES),
        write("new tag: one that is there", Member, "POST /tags", json!({"name": "priority",
            "value": "high"}), "TAG_DUPLICATE"),
        write("new tag: wrong fields", Member, "POST /tags", json!({"name": "Bug", "value": "a b",
            "color": "red"}), "VALIDATION_FAILED"),
        write("new tag: wrong fields as a viewer", Viewer, "POST /tags", json!({"name": "Bug"}),
            "VALIDATION_FAILED"),
        write("new tag: one that is there as a viewer", Viewer, "POST /tags", json!({"name": "bug"}),
            "FORBIDDEN"),
        write("edit tag", Member, format!("PATCH /tags/{BUG}"), json!({"name": "defect",
            "desc": "Wrong."}), CHANGES),
        write("edit tag: clear its value", Member, format!("PATCH /tags/{LOW}"), json!({"value": null}),
            CHANGES),
        write("edit tag: the name of another", Member, format!("PATCH /tags/{BUG}"),
            json!({"name": "spare"}), "TAG_DUPLICATE"),
        write("edit tag: a second of one name on a Work Item", Member, format!("PATCH /tags/{BUG}"),
            json!({"name": "doing", "value": "late"}), "TAG_NAME_CONFLICT"),
        write("edit tag: one that is not there", Member, format!("PATCH /tags/{NOBODY}"),
            json!({"name": "other"}), "NOT_FOUND"),
        write("delete tag: with its column", Member, format!("DELETE /tags/{DOING}"), Value::Null, CHANGES),
        write("delete tag: as a viewer", Viewer, format!("DELETE /tags/{SPARE}"), Value::Null, "FORBIDDEN"),
        write("new comment", Member, format!("POST {comments}"), note.clone(), CHANGES),
        write("new comment: wrong fields", Member, format!("POST {comments}"), json!({"kind": "note",
            "text": " "}), "VALIDATION_FAILED"),
        write("new comment: wrong fields as a viewer", Viewer, format!("POST {comments}"),
            json!({"kind": "note", "text": ""}), "VALIDATION_FAILED"),
        write("new comment: as a viewer", Viewer, format!("POST {comments}"), note.clone(), "FORBIDDEN"),
        write("new comment: on nothing", Member, format!("POST /workitems/{NOBODY}/comments"), note,
            "NOT_FOUND"),
        write("edit comment", Member, format!("PATCH /comments/{COMMENT}"), json!({"text": "Else."}),
            CHANGES),
        write("edit comment: of another user", Member, format!("PATCH /comments/{OWNERS_COMMENT}"),
            json!({"text": "Else."}), "FORBIDDEN"),
        write("edit comment: of a member, as the owner", Owner, format!("PATCH /comments/{COMMENT}"),
            json!({"text": "Else."}), CHANGES),
        write("edit comment: no text, of another user", Member,
            format!("PATCH /comments/{OWNERS_COMMENT}"), json!({"text": ""}), "VALIDATION_FAILED"),
        write("delete comment", Member, format!("DELETE /comments/{COMMENT}"), Value::Null, CHANGES),
        write("delete comment: of another user", Member, format!("DELETE /comments/{OWNERS_COMMENT}"),
            Value::Null, "FORBIDDEN"),
        write("delete comment: of a member, as the owner", Owner, format!("DELETE /comments/{COMMENT}"),
            Value::Null, CHANGES),
        write("delete comment: as a viewer", Viewer, format!("DELETE /comments/{COMMENT}"), Value::Null,
            "FORBIDDEN"),
        write("delete comment: one that is not there", Member, format!("DELETE /comments/{NOBODY}"),
            Value::Null, "NOT_FOUND"),
    ]
}

#[rustfmt::skip]
fn sprints() -> Vec<Case> {
    let act = |name, who, request: String, expect| write(name, who, request, Value::Null, expect);
    let dates = |name: &str| json!({"name": name, "startdt": "2026-03-02", "enddt": "2026-03-13"});
    vec![
        write("new Sprint", Member, "POST /sprints", dates("March"), CHANGES),
        write("new Sprint: a name that is taken", Member, "POST /sprints", dates("Next"), "SPR_NAME_TAKEN"),
        write("new Sprint: wrong fields", Member, "POST /sprints", json!({"name": "",
            "startdt": "2026-03-13", "enddt": "2026-03-02"}), "VALIDATION_FAILED"),
        write("new Sprint: a name that is taken as a viewer", Viewer, "POST /sprints", dates("Next"),
            "FORBIDDEN"),
        write("edit Sprint", Member, format!("PATCH /sprints/{NEXT}"), json!({"name": "Later",
            "goal": "Parity.", "enddt": "2026-01-20"}), CHANGES),
        write("edit Sprint: end before the start it has", Member, format!("PATCH /sprints/{NEXT}"),
            json!({"enddt": "2026-01-01"}), "END_BEFORE_START"),
        write("edit Sprint: a closed one", Member, format!("PATCH /sprints/{CLOSED_SPRINT}"),
            json!({"goal": "Else."}), "SPR_FROZEN"),
        write("edit Sprint: a closed one, a name that is taken", Member,
            format!("PATCH /sprints/{CLOSED_SPRINT}"), json!({"name": "Next"}), "SPR_FROZEN"),
        act("delete Sprint", Member, format!("DELETE /sprints/{EMPTY_SPRINT}"), CHANGES),
        act("delete Sprint: with Work Items", Member, format!("DELETE /sprints/{NEXT}"), "SPR_HAS_ITEMS"),
        act("delete Sprint: a closed one, with Work Items", Member,
            format!("DELETE /sprints/{CLOSED_SPRINT}"), "SPR_DELETE_CLOSED"),
        act("delete Sprint: with Work Items as a viewer", Viewer, format!("DELETE /sprints/{NEXT}"),
            "FORBIDDEN"),
        act("activate Sprint", Member, format!("POST /sprints/{EMPTY_SPRINT}/activate"), CHANGES)
            .after(Member, format!("POST /sprints/{ACTIVE}/close"), Value::Null),
        act("activate Sprint: with another active", Member, format!("POST /sprints/{NEXT}/activate"),
            "SPR_ALREADY_ACTIVE"),
        act("activate Sprint: a closed one, with another active", Member,
            format!("POST /sprints/{CLOSED_SPRINT}/activate"), "SPR_INVALID_TRANSITION"),
        act("close Sprint", Member, format!("POST /sprints/{ACTIVE}/close"), CHANGES),
        act("close Sprint: with an open Work Item", Member, format!("POST /sprints/{ACTIVE}/close"),
            "SPR_OPEN_ITEMS").after(Member, format!("PATCH /workitems/{FREE}"), json!({"sprint": ACTIVE})),
        act("close Sprint: a planned one, with an open Work Item", Member,
            format!("POST /sprints/{NEXT}/close"), "SPR_INVALID_TRANSITION"),
        act("close Sprint: as a viewer", Viewer, format!("POST /sprints/{ACTIVE}/close"), "FORBIDDEN"),
    ]
}

#[rustfmt::skip]
fn releases() -> Vec<Case> {
    let release = |name, who, id: u32, body: Value, expect| {
        write(name, who, format!("POST /releases/{id}/release"), body, expect)
    };
    let edit =
        |name, id: u32, body: Value, expect| write(name, Member, format!("PATCH /releases/{id}"), body, expect);
    let delete =
        |name, id: u32, expect| write(name, Member, format!("DELETE /releases/{id}"), Value::Null, expect);
    let day = || json!({"releaseddt": "2026-02-03"});
    vec![
        write("new Release", Member, "POST /releases", json!({"name": "4.0", "desc": "The fourth.",
            "plandt": "2026-04-01"}), CHANGES),
        write("new Release: with an empty release date", Member, "POST /releases", json!({"name": "4.0",
            "releaseddt": null}), CHANGES),
        write("new Release: with a release date", Member, "POST /releases", json!({"name": "4.0",
            "releaseddt": "2026-02-03"}), "NOT_SETTABLE"),
        write("new Release: a name that is taken", Member, "POST /releases", json!({"name": "2.0"}),
            "REL_NAME_TAKEN"),
        write("new Release: no name as a viewer", Viewer, "POST /releases", json!({"name": ""}),
            "VALIDATION_FAILED"),
        edit("edit Release", PLANNED, json!({"name": "2.1", "plandt": null}), CHANGES),
        edit("edit Release: a released one", RELEASED, json!({"desc": "Else."}), "REL_FROZEN"),
        edit("edit Release: take the release back", RELEASED, json!({"releaseddt": null}), "REL_UNRELEASE"),
        edit("edit Release: a release date", PLANNED, day(), "[releaseddt NOT_SETTABLE"),
        delete("delete Release", EMPTY_RELEASE, CHANGES),
        delete("delete Release: with Work Items", PLANNED, "REL_HAS_ITEMS"),
        delete("delete Release: a released one", RELEASED, "REL_DELETE_RELEASED"),
        release("release", Member, EMPTY_RELEASE, day(), CHANGES),
        release("release: without a date", Member, EMPTY_RELEASE, json!({}), "[releaseddt REQUIRED"),
        release("release: in the future", Member, EMPTY_RELEASE, json!({"releaseddt": "2099-01-01"}),
            "REL_DATE_IN_FUTURE"),
        release("release: with an open Work Item", Member, PLANNED, day(), "REL_OPEN_ITEMS"),
        release("release: in the future, with an open Work Item", Member, PLANNED,
            json!({"releaseddt": "2099-01-01"}), "REL_DATE_IN_FUTURE"),
        release("release: a released one", Member, RELEASED, day(), "REL_FROZEN"),
        release("release: a wrong date as a viewer", Viewer, PLANNED, json!({"releaseddt": "soon"}),
            "VALIDATION_FAILED"),
        release("release: as a viewer", Viewer, EMPTY_RELEASE, day(), "FORBIDDEN"),
    ]
}

#[rustfmt::skip]
fn boards() -> Vec<Case> {
    let board = format!("/boards/{BOARD}");
    let limit = |name, who, column: u32, body: Value, expect| {
        write(name, who, format!("PATCH /boards/{BOARD}/columns/{column}"), body, expect)
    };
    vec![
        write("new board", Owner, "POST /boards", json!({"name": "New", "tags": [BUG, REVIEW]}), CHANGES),
        write("new board: a name that is taken", Owner, "POST /boards", json!({"name": "Plain"}),
            "KBN_NAME_TAKEN"),
        write("new board: a tag given twice", Owner, "POST /boards", json!({"name": "New", "tags": [BUG,
            BUG]}), "KBN_DUPLICATE_COLUMN"),
        write("new board: a tag that is not there", Owner, "POST /boards", json!({"name": "New",
            "tags": [NOBODY]}), "404 NOT_FOUND (FR-TAG-021)"),
        write("new board: no name as a member", Member, "POST /boards", json!({"name": ""}),
            "VALIDATION_FAILED"),
        write("new board: as a member", Member, "POST /boards", json!({"name": "New"}), "FORBIDDEN"),
        write("new board: tags by their written form", Owner, "POST /boards", ("name=New&tag=5&tag=2",
            r#"{"name":"New","tags":["bug","review"]}"#), CHANGES),
        write("edit board: its name", Owner, format!("PATCH {board}"), json!({"base": base(), "name": "Other"}), CHANGES),
        write("edit board: the order of its columns", Owner, format!("PATCH {board}"),
            json!({"base": base(), "tags": [REVIEW, DOING]}), CHANGES),
        write("edit board: without a column", Owner, format!("PATCH {board}"), json!({"base": base(), "tags": []}),
            CHANGES),
        write("edit board: a tag given twice", Owner, format!("PATCH {board}"), json!({"base": base(), "tags": [DOING,
            DOING]}), "KBN_DUPLICATE_COLUMN"),
        write("edit board: the name of another", Owner, format!("PATCH {board}"), json!({"base": base(), "name": "Plain"}),
            "KBN_NAME_TAKEN"),
        write("edit board: as a member", Member, format!("PATCH {board}"), json!({"base": base(), "name": "Other"}),
            "FORBIDDEN"),
        write("delete board", Owner, format!("DELETE {board}"), Value::Null, CHANGES),
        write("delete board: as a member", Member, format!("DELETE {board}"), Value::Null, "FORBIDDEN"),
        write("delete board: one that is not there", Owner, format!("DELETE /boards/{NOBODY}"),
            Value::Null, "NOT_FOUND"),
        limit("WIP limit", Owner, C_DOING, json!({"wip_limit": 1}), CHANGES),
        limit("WIP limit: none", Owner, C_DOING, json!({"wip_limit": null}), CHANGES).after(Owner,
            format!("PATCH /boards/{BOARD}/columns/{C_DOING}"), json!({"wip_limit": 3})),
        limit("WIP limit: zero", Owner, C_DOING, json!({"wip_limit": 0}), "VALIDATION_FAILED"),
        limit("WIP limit: of the column `open`", Owner, C_OPEN, json!({"wip_limit": 3}), "NOT_SETTABLE"),
        limit("WIP limit: zero as a member", Member, C_DOING, json!({"wip_limit": 0}), "VALIDATION_FAILED"),
        limit("WIP limit: as a member", Member, C_DOING, json!({"wip_limit": 3}), "FORBIDDEN"),
        limit("WIP limit: of the column of another board", Owner, C_PLAIN_OPEN, json!({"wip_limit": 3}),
            "NOT_FOUND"),
    ]
}

/// The configuration of [`BOARD`], from which a change of it starts (FR-KBN-083).
fn base() -> Value {
    json!({"name": "Delivery", "tags": [DOING, REVIEW]})
}

/// The protection of a board against the changes of others, and the changes of one column
/// (FR-KBN-068, FR-KBN-070, FR-KBN-083, FR-KBN-084).
#[rustfmt::skip]
fn changes_of_boards() -> Vec<Case> {
    let board = format!("PATCH /boards/{BOARD}");
    let edit = |name, who, body: Value, expect| write(name, who, &board, body, expect);
    let add = |name, who, body: Value, expect| {
        write(name, who, format!("POST /boards/{BOARD}/columns"), body, expect)
    };
    let remove = |name, who, column: u32, expect| {
        write(name, who, format!("DELETE /boards/{BOARD}/columns/{column}"), Value::Null, expect)
    };
    let other = |name: &str, tags: Value| json!({"name": name, "tags": tags});
    // FR-KBN-024: a board with 50 tag columns, and one tag more.
    let mut full = add("add a column: the fifty-first", Owner, json!({"tag": 51}),
        "KBN_TOO_MANY_COLUMNS (FR-KBN-024)");
    for id in SPARE + 1..=51 {
        full = full.after(Member, "POST /tags", json!({"name": format!("column-{id}")}));
    }
    let fifty: Vec<u32> = (1..=50).collect();
    vec![
        full.after(Owner, board.clone(), json!({"tags": fifty, "base": base()})),
        edit("change board: name and columns", Owner, json!({"name": "Other", "tags": [REVIEW, BUG],
            "base": base()}), CHANGES),
        edit("change board: nothing", Owner, json!({}), NO_CHANGE),
        edit("change board: what it has", Owner, json!({"name": "Delivery", "tags": [DOING, REVIEW],
            "base": base()}), NO_CHANGE),
        edit("change board: without the start", Owner, json!({"name": "Other"}),
            "[base REQUIRED FR-KBN-083]"),
        edit("change board: columns without the start", Owner, json!({"tags": [BUG]}),
            "[base REQUIRED FR-KBN-083]"),
        edit("change board: no name, without the start", Owner, json!({"name": ""}), "VALIDATION_FAILED"),
        edit("change board: without the start as a member", Member, json!({"name": "Other"}),
            "[base REQUIRED"),
        edit("change board: a start without its name", Owner, json!({"name": "Other", "base": {"tags": [DOING,
            REVIEW]}}), "[base.name REQUIRED"),
        edit("change board: it had another name", Owner, json!({"tags": [BUG], "base": other("Old",
            json!([DOING, REVIEW]))}), "KBN_BOARD_CHANGED"),
        edit("change board: a column was added", Owner, json!({"name": "Other", "base": other("Delivery",
            json!([DOING]))}), "KBN_BOARD_CHANGED"),
        edit("change board: a column was removed", Owner, json!({"name": "Other", "base": other("Delivery",
            json!([DOING, REVIEW, BUG]))}), "KBN_BOARD_CHANGED"),
        edit("change board: its columns were moved", Owner, json!({"name": "Other", "base": other("Delivery",
            json!([REVIEW, DOING]))}), "KBN_BOARD_CHANGED"),
        edit("change board: the tag of a column was deleted", Owner, json!({"name": "Other", "base": base()}),
            "KBN_BOARD_CHANGED")
            .after(Member, format!("DELETE /tags/{DOING}"), Value::Null),
        edit("change board: only a WIP limit changed", Owner, json!({"name": "Other", "base": base()}),
            CHANGES)
            .after(Owner, format!("PATCH /boards/{BOARD}/columns/{C_DOING}"), json!({"wip_limit": 3})),
        edit("change board: only a card moved", Owner, json!({"name": "Other", "tags": [REVIEW, DOING],
            "base": base()}), CHANGES)
            .after(Member, format!("POST /boards/{BOARD}/moves"), json!({"wiid": FREE, "from": C_DOING,
                "to": C_REVIEW})),
        edit("change board: it changed, and a tag that is not there", Owner, json!({"tags": [NOBODY],
            "base": other("Old", json!([]))}), "KBN_BOARD_CHANGED"),
        edit("change board: it changed, and a tag given twice", Owner, json!({"tags": [BUG, BUG],
            "base": other("Old", json!([]))}), "KBN_BOARD_CHANGED"),
        edit("change board: it changed, and a name that is taken", Owner, json!({"name": "Plain",
            "base": other("Old", json!([]))}), "KBN_BOARD_CHANGED"),
        edit("change board: it changed, as a member", Member, json!({"name": "Other", "base": other("Old",
            json!([]))}), "FORBIDDEN"),
        add("add a column", Owner, json!({"tag": BUG}), CHANGES),
        write("add a column: by its written form", Owner, format!("POST /boards/{BOARD}/columns"),
            ("tag=5", r#"{"tag":"bug"}"#), CHANGES),
        add("add a column: one that is there", Owner, json!({"tag": DOING}), "KBN_DUPLICATE_COLUMN"),
        add("add a column: a tag that is not there", Owner, json!({"tag": NOBODY}), "NOT_FOUND (FR-TAG-021)"),
        add("add a column: no tag", Owner, json!({}), "[tags REQUIRED"),
        add("add a column: an empty tag", Owner, json!({"tag": null}), "[tags REQUIRED"),
        add("add a column: a tag that is not there as a member", Member, json!({"tag": NOBODY}), "FORBIDDEN"),
        remove("remove a column", Owner, C_DOING, CHANGES),
        remove("remove a column: open", Owner, C_OPEN, "[column NOT_SETTABLE"),
        remove("remove a column: closed", Owner, C_CLOSED, "[column NOT_SETTABLE"),
        remove("remove a column: of another board", Owner, C_PLAIN_OPEN, "NOT_FOUND (FR-KBN-070)"),
        remove("remove a column: already removed", Owner, C_DOING, "NOT_FOUND (FR-KBN-070)")
            .after(Owner, format!("DELETE /boards/{BOARD}/columns/{C_DOING}"), Value::Null),
        remove("remove a column: as a member", Member, C_DOING, "FORBIDDEN"),
    ]
}

/// The moves of one column (FR-KBN-070, FR-KBN-084).
#[rustfmt::skip]
fn moves_of_columns() -> Vec<Case> {
    let place = |name, who, column: u32, body: Value, expect| {
        write(name, who, format!("PUT /boards/{BOARD}/columns/{column}/place"), body, expect)
    };
    vec![
        place("move a column: after", Owner, C_DOING, json!({"anchor": C_REVIEW, "place": "after"}), CHANGES),
        place("move a column: before", Owner, C_REVIEW, json!({"anchor": C_DOING, "place": "before"}),
            CHANGES),
        place("move a column: where it is", Owner, C_DOING, json!({"anchor": C_REVIEW, "place": "before"}),
            NO_CHANGE),
        place("move a column: beside itself", Owner, C_DOING, json!({"anchor": C_DOING, "place": "before"}),
            CHANGES),
        place("move a column: beside open", Owner, C_DOING, json!({"anchor": C_OPEN, "place": "after"}),
            CHANGES),
        place("move a column: beside closed", Owner, C_DOING, json!({"anchor": C_CLOSED, "place": "before"}),
            CHANGES),
        // Of `doing`, `review` and `bug`, the first is gone: `review` goes after `bug`.
        place("move a column: beside one that was removed", Owner, C_REVIEW, json!({"anchor": C_DOING,
            "place": "before"}), CHANGES)
            .after(Owner, format!("POST /boards/{BOARD}/columns"), json!({"tag": BUG}))
            .after(Owner, format!("DELETE /boards/{BOARD}/columns/{C_DOING}"), Value::Null),
        place("move a column: beside one that is not there", Owner, C_DOING, json!({"anchor": NOBODY,
            "place": "after"}), CHANGES),
        place("move a column: one that is not there", Owner, NOBODY, json!({"anchor": C_DOING,
            "place": "after"}), "NOT_FOUND (FR-KBN-070)"),
        place("move a column: open", Owner, C_OPEN, json!({"anchor": C_DOING, "place": "after"}),
            "[column NOT_SETTABLE"),
        place("move a column: nothing said", Owner, C_DOING, json!({}), "[anchor REQUIRED"),
        place("move a column: an empty neighbour", Owner, C_DOING, json!({"anchor": "", "place": "after"}),
            "[anchor REQUIRED FR-KBN-070]"),
        place("move a column: an empty side", Owner, C_DOING, json!({"anchor": C_REVIEW, "place": ""}),
            "[place MALFORMED FR-KBN-070]"),
        place("move a column: an empty neighbour and an empty side", Owner, C_DOING, json!({"anchor": "",
            "place": ""}), "[anchor REQUIRED FR-KBN-070, place MALFORMED FR-KBN-070]"),
        place("move a column: a wrong neighbour and a wrong side", Owner, C_DOING, json!({"anchor": "abc",
            "place": "up"}), "[anchor MALFORMED"),
        place("move a column: as a member", Member, C_DOING, json!({"anchor": C_REVIEW, "place": "after"}),
            "FORBIDDEN"),
    ]
}

/// The bulk edit (FR-VIEW-098 to FR-VIEW-105): the outcome of each Work Item, or the refusal of the
/// whole operation.
#[rustfmt::skip]
fn bulk_edits() -> Vec<Case> {
    let bulk = |name, who, body: Value, expect| write(name, who, "POST /workitems/bulk", body, expect);
    let many = |count: u32| (1..=count).collect::<Vec<u32>>();
    vec![
        bulk("bulk edit: every field", Member, json!({"wiids": [FREE, REVIEWED], "assignee": OWNER,
            "add_tags": [SPARE], "remove_tags": [DOING],
            "sprint": ACTIVE, "release": PLANNED, "parent": STORY}),
            "2 accepted, refused []; accepted, changes rows"),
        bulk("bulk edit: what they have", Member, json!({"wiids": [TASK], "assignee": MEMBER,
            "add_tags": [DOING], "remove_tags": [SPARE], "sprint": NEXT}),
            "1 accepted, refused []; accepted, changes nothing"),
        bulk("bulk edit: clear every field", Member, json!({"wiids": [TASK, FREE], "assignee": null,
            "sprint": null, "release": null, "parent": null}),
            "2 accepted, refused []; accepted, changes rows"),
        // Whatever the Sprint or the Release is: see `unassignments`.
        bulk("bulk edit: clear the Sprint", Member, json!({"wiids": [TASK, FREE], "sprint": null}),
            "2 accepted, refused []; accepted, changes rows"),
        bulk("bulk edit: clear the Release", Member, json!({"wiids": [TASK, FREE], "release": null}),
            "2 accepted, refused []; accepted, changes rows"),
        // web-api.md, Bulk edit: what was done before a failure of the server, and what was not.
        bulk("bulk edit: the server fails in the middle", Member, json!({"wiids": [STORY, DONE, FREE,
            REVIEWED, PLAIN, LAST], "state": "closed"}), r##"2 accepted, refused [#3 CLS_OPEN_CHILDREN (BR-CLS-001) names ["#4"]], failed at #12 INTERNAL () names [], not reached ["#14", "#70"]; accepted, changes rows"##)
            .failing_at(REVIEWED),
        bulk("bulk edit: the server fails at the first", Member, json!({"wiids": [REVIEWED, FREE],
            "state": "closed"}), "refused 500 INTERNAL").failing_at(REVIEWED),
        bulk("bulk edit: an Epic among Tasks to a Sprint", Member, json!({"wiids": [FREE, EPIC, PLAIN],
            "sprint": ACTIVE}), "2 accepted, refused [#1 SPR_KIND_NOT_ALLOWED"),
        bulk("bulk edit: an Issue to a Release", Member, json!({"wiids": [FREE_ISSUE, FREE],
            "release": PLANNED}), "1 accepted, refused [#13 REL_KIND_NOT_ALLOWED"),
        bulk("bulk edit: one that is not there", Member, json!({"wiids": [FREE, NOBODY], "sprint": ACTIVE}),
            "1 accepted, refused [#9999 NOT_FOUND"),
        bulk("bulk edit: to a closed Sprint", Member, json!({"wiids": [IN_CLOSED_SPRINT, FREE, EPIC],
            "sprint": CLOSED_SPRINT}), "1 accepted, refused [#11 SPR_ASSIGNMENT_FROZEN"),
        bulk("bulk edit: out of a closed Sprint", Member, json!({"wiids": [IN_CLOSED_SPRINT, FREE],
            "sprint": ACTIVE}), r##"names ["#1"]"##),
        bulk("bulk edit: to a released Release", Member, json!({"wiids": [IN_RELEASED, FREE],
            "release": RELEASED}), "1 accepted, refused [#11 REL_ASSIGNMENT_FROZEN"),
        bulk("bulk edit: out of a released Release", Member, json!({"wiids": [IN_RELEASED, TASK],
            "release": null}), r##"names ["#1"]"##),
        bulk("bulk edit: close, a parent before its child", Member, json!({"wiids": [ISSUE, STORY, TASK],
            "state": "closed"}), "3 accepted, refused []; accepted, changes rows"),
        bulk("bulk edit: close, a child before its parent", Member, json!({"wiids": [TASK, STORY, ISSUE],
            "state": "closed"}), "3 accepted, refused []; accepted, changes rows"),
        bulk("bulk edit: close, an open child left out", Member, json!({"wiids": [STORY, FREE],
            "state": "closed"}), r##"#3 CLS_OPEN_CHILDREN (BR-CLS-001) names ["#4"]"##),
        bulk("bulk edit: close, its Issue left out", Member, json!({"wiids": [TASK, FREE],
            "state": "closed"}), r##"#4 CLS_BLOCKED_BY_OPEN_ISSUE (BR-CLS-002) names ["#6"]"##),
        bulk("bulk edit: reopen a parent and its child", Member, json!({"wiids": [OLD_TASK, OLD_STORY],
            "state": "open"}), "2 accepted, refused []; accepted, changes rows"),
        bulk("bulk edit: reopen, a closed parent left out", Member, json!({"wiids": [OLD_TASK, DONE],
            "state": "open"}), "1 accepted, refused [#8 CLS_PARENT_CLOSED"),
        bulk("bulk edit: a parent of a wrong kind for one", Member, json!({"wiids": [FREE, EPIC],
            "parent": STORY}), "refused [#1 WI_PARENT_NOT_ALLOWED"),
        bulk("bulk edit: a tag instead of another of its name", Member, json!({"wiids": [TASK, FREE],
            "add_tags": [LOW]}), "2 accepted, refused []; accepted, changes rows"),
        bulk("bulk edit: a tag in both lists", Member, json!({"wiids": [TASK, FREE], "add_tags": [DOING],
            "remove_tags": [DOING]}), "2 accepted, refused []; accepted, changes rows"),
        write("bulk edit: tags and a user as each names them", Member, "POST /workitems/bulk",
            ("wiid=11&add_tags=4&remove_tags=5&assignee=2",
            r#"{"wiids":[11],"add_tags":["priority::low"],"remove_tags":["bug"],"assignee":"owner-1@example.test"}"#), "1 accepted, refused []; accepted, changes rows"),
        bulk("bulk edit: two tags of one name", Member, json!({"wiids": [FREE], "add_tags": [HIGH, LOW]}),
            "TAG_NAME_CONFLICT (FR-TAG-017)"),
        bulk("bulk edit: no Work Item", Member, json!({"wiids": [], "state": "closed"}),
            "[wiids REQUIRED FR-VIEW-102]"),
        bulk("bulk edit: one twice", Member, json!({"wiids": [FREE, FREE], "state": "closed"}),
            "[wiids REPEATED FR-VIEW-102]"),
        bulk("bulk edit: one hundred", Member, json!({"wiids": many(100), "add_tags": [SPARE]}),
            "70 accepted, refused [#71 NOT_FOUND"),
        bulk("bulk edit: one hundred and one", Member, json!({"wiids": many(101), "state": "closed"}),
            "[wiids LIMIT_EXCEEDED FR-VIEW-098]"),
        bulk("bulk edit: no change", Member, json!({"wiids": [FREE]}), "[changes REQUIRED FR-VIEW-102]"),
        bulk("bulk edit: an unknown state", Member, json!({"wiids": [FREE], "state": "done"}),
            "[state MALFORMED"),
        bulk("bulk edit: as a viewer", Viewer, json!({"wiids": [FREE], "state": "closed"}), "FORBIDDEN"),
        bulk("bulk edit: no Work Item and no change as a viewer", Viewer, json!({"wiids": []}),
            "VALIDATION_FAILED"),
        bulk("bulk edit: a tag that is not there as a viewer", Viewer, json!({"wiids": [FREE],
            "add_tags": [NOBODY]}), "FORBIDDEN"),
        bulk("bulk edit: a user without a role", Member, json!({"wiids": [FREE], "assignee": OUTSIDER}),
            "WI_ASSIGNEE_INELIGIBLE"),
        bulk("bulk edit: nobody", Member, json!({"wiids": [FREE], "assignee": NOBODY}),
            "NOT_FOUND (FR-WI-031)"),
        bulk("bulk edit: a tag to add that is not there", Member, json!({"wiids": [FREE], "add_tags": [BUG,
            NOBODY]}), "404 NOT_FOUND (FR-TAG-021)"),
        bulk("bulk edit: a tag to remove that is not there", Member, json!({"wiids": [FREE],
            "remove_tags": [NOBODY]}), "404 NOT_FOUND (FR-TAG-021)"),
        bulk("bulk edit: a Sprint that is not there", Member, json!({"wiids": [FREE], "sprint": NOBODY}),
            "422 REFERENCE_NOT_FOUND (FR-VIEW-102)"),
        bulk("bulk edit: a Release that is not there", Member, json!({"wiids": [FREE], "release": NOBODY}),
            "422 REFERENCE_NOT_FOUND (FR-VIEW-102)"),
        bulk("bulk edit: a parent that is not there", Member, json!({"wiids": [FREE], "parent": NOBODY}),
            "422 REFERENCE_NOT_FOUND (FR-VIEW-102)"),
        bulk("bulk edit: a tag, a Sprint and a user that are not there", Member, json!({"wiids": [FREE],
            "add_tags": [NOBODY], "sprint": NOBODY, "assignee": NOBODY}), "refused 404 NOT_FOUND"),
    ]
}

/// The bulk assignment of the WEB API, a shorter form of the bulk edit (FR-SPR-029, FR-REL-026),
/// against the bulk edit of the WEBSITE that says the same.
#[rustfmt::skip]
fn bulk_assignments() -> Vec<Case> {
    let same = |name, who, field: &str, id: Option<u32>, path: String, wiids: Vec<u32>, expect| {
        write(name, who, "POST /workitems/bulk", json!({"wiids": wiids, field: id}), expect)
            .against(format!("POST {path}"), json!({"wiids": wiids}))
    };
    let sprint = |id: u32, verb: &str| format!("/sprints/{id}/{verb}");
    let release = |id: u32, verb: &str| format!("/releases/{id}/{verb}");
    vec![
        same("assign to a Sprint", Member, "sprint", Some(ACTIVE), sprint(ACTIVE, "assign"), vec![FREE, TASK,
            EPIC], "2 accepted, refused [#1 SPR_KIND_NOT_ALLOWED"),
        same("assign to a closed Sprint", Member, "sprint", Some(CLOSED_SPRINT), sprint(CLOSED_SPRINT,
            "assign"), vec![FREE, IN_CLOSED_SPRINT], "1 accepted, refused [#11 SPR_ASSIGNMENT_FROZEN"),
        same("assign to a Sprint: one twice", Member, "sprint", Some(ACTIVE), sprint(ACTIVE, "assign"),
            vec![FREE, FREE], "[wiids REPEATED FR-VIEW-102]"),
        same("assign to a Sprint: as a viewer", Viewer, "sprint", Some(ACTIVE), sprint(ACTIVE, "assign"),
            vec![FREE], "FORBIDDEN"),
        same("take out of a Sprint", Member, "sprint", None, sprint(NEXT, "unassign"), vec![TASK, FREE],
            "2 accepted, refused []; accepted, changes rows"),
        same("take out of a closed Sprint", Member, "sprint", None, sprint(CLOSED_SPRINT, "unassign"),
            vec![IN_CLOSED_SPRINT, FREE], r##"names ["#1"]"##),
        same("assign to a Release", Member, "release", Some(PLANNED), release(PLANNED, "assign"), vec![FREE,
            FREE_ISSUE, NOBODY], "1 accepted, refused [#13 REL_KIND_NOT_ALLOWED"),
        same("assign to a released Release", Member, "release", Some(RELEASED), release(RELEASED, "assign"),
            vec![FREE], "0 accepted, refused [#11 REL_ASSIGNMENT_FROZEN"),
        same("take out of a Release", Member, "release", None, release(PLANNED, "unassign"), vec![TASK, FREE],
            "2 accepted, refused []; accepted, changes rows"),
    ]
}

/// The one thing that the bulk unassignment does and the bulk edit that clears the field does not: it
/// refuses a Work Item of another Sprint or Release than the one it names (FR-SPR-026, FR-REL-023).
/// Only the WEB API offers it (FR-SPR-029, FR-REL-026), so these are sent to it alone; the bulk edit
/// of both applications takes the same Work Items out (`bulk edit: clear the Sprint`, `the Release`).
#[rustfmt::skip]
pub fn unassignments() -> Vec<Case> {
    let out_of = |name, field: &str, path: String, expect| {
        let wiids = [TASK, FREE];
        write(name, Member, "POST /workitems/bulk", json!({"wiids": wiids, field: null}), expect)
            .against(format!("POST {path}"), json!({"wiids": wiids}))
    };
    vec![
        out_of("take out of a Sprint: one of another", "sprint", format!("/sprints/{EMPTY_SPRINT}/unassign"),
            "1 accepted, refused [#4 SPR_NOT_ASSIGNED (FR-SPR-026) names []]; accepted, changes nothing"),
        out_of("take out of a Release: one of another", "release",
            format!("/releases/{EMPTY_RELEASE}/unassign"),
            "1 accepted, refused [#4 REL_NOT_ASSIGNED (FR-REL-023) names []]; accepted, changes nothing"),
    ]
}

#[rustfmt::skip]
fn cards() -> Vec<Case> {
    let a_move = |name, who, (wiid, from, to): (u32, u32, u32), expect| {
        write(
            name,
            who,
            format!("POST /boards/{BOARD}/moves"),
            json!({"wiid": wiid, "from": from, "to": to}),
            expect,
        )
    };
    let order = format!("PUT /boards/{BOARD}/columns/{C_DOING}/order");
    let reorder = |name, who, body: Body, expect| write(name, who, &order, body, expect);
    vec![
        a_move("move a card: from open", Member, (PLAIN, C_OPEN, C_DOING), CHANGES),
        a_move("move a card: to another tag", Member, (FREE, C_DOING, C_REVIEW), CHANGES),
        a_move("move a card: to open", Member, (FREE, C_DOING, C_OPEN), CHANGES),
        a_move("move a card: to closed", Member, (FREE, C_DOING, C_CLOSED), CHANGES),
        a_move("move a card: a blocked one to closed", Member, (TASK, C_DOING, C_CLOSED),
            "CLS_BLOCKED_BY_OPEN_ISSUE"),
        a_move("move a card: out of closed", Member, (DONE, C_CLOSED, C_REVIEW), CHANGES),
        a_move("move a card: out of closed, in a closed Sprint", Member, (IN_CLOSED_SPRINT, C_CLOSED,
            C_REVIEW), "CLS_REOPEN_FROZEN"),
        a_move("move a card: not in that column", Member, (FREE, C_REVIEW, C_DOING), "[from NOT_IN_COLUMN"),
        a_move("move a card: to the column of another board", Member, (FREE, C_DOING, C_PLAIN_OPEN),
            "NOT_FOUND"),
        a_move("move a card: as a viewer", Viewer, (FREE, C_DOING, C_REVIEW), "FORBIDDEN"),
        write("move a card: nothing said, as a viewer", Viewer, format!("POST /boards/{BOARD}/moves"),
            json!({}), "VALIDATION_FAILED"),
        write("move a card: beside another", Member, format!("POST /boards/{BOARD}/moves"),
            json!({"wiid": PLAIN, "from": C_OPEN, "to": C_DOING, "anchor": FREE, "place": "before"}),
            CHANGES),
        write("move a card: beside another without a side", Member, format!("POST /boards/{BOARD}/moves"),
            json!({"wiid": PLAIN, "from": C_OPEN, "to": C_DOING, "anchor": FREE}), "VALIDATION_FAILED"),
        reorder("reorder", Member, json!({"wiids": [FREE, TASK]}).into(), CHANGES),
        reorder("reorder: the order it has", Member, json!({"wiids": [TASK, FREE]}).into(), NO_CHANGE),
        reorder("reorder: one card, which keeps its place", Member, json!({"wiids": [FREE]}).into(),
            NO_CHANGE),
        reorder("reorder: a card given twice", Member, json!({"wiids": [FREE, FREE]}).into(), "REPEATED"),
        reorder("reorder: a card of another column", Member, json!({"wiids": [REVIEWED]}).into(),
            "NOT_IN_COLUMN"),
        reorder("reorder: no card", Member, json!({}).into(), NO_CHANGE),
        reorder("reorder: one card to the start", Member, json!({"wiid": FREE, "place": "start"}).into(),
            CHANGES),
        reorder("reorder: the first card to the start", Member, json!({"wiid": TASK,
            "place": "start"}).into(), NO_CHANGE),
        reorder("reorder: a card of another column to the end", Member, json!({"wiid": REVIEWED,
            "place": "end"}).into(), "NOT_IN_COLUMN"),
        reorder("reorder: a wrong side", Member, json!({"wiid": FREE, "place": "START"}).into(),
            "VALIDATION_FAILED"),
        reorder("reorder: a side without a card", Member, json!({"place": "start"}).into(),
            "VALIDATION_FAILED"),
        // FR-KBN-043: both forms at once.
        reorder("reorder: several cards to the start", Member, json!({"wiids": [FREE, TASK],
            "place": "start"}).into(), "VALIDATION_FAILED"),
        reorder("reorder: several cards to the start as a viewer", Viewer, json!({"wiids": [FREE, TASK],
            "place": "start"}).into(), "VALIDATION_FAILED"),
        reorder("reorder: as a viewer", Viewer, json!({"wiids": [FREE, TASK]}).into(), "FORBIDDEN"),
    ]
}

/// `case`, in a project that also has the tags `priority`, `ab`, `a::z` and `priority-x`, created in
/// this order.
fn named_tags(case: Case) -> Case {
    [
        json!({"name": "priority"}),
        json!({"name": "ab"}),
        json!({"name": "a", "value": "z"}),
        json!({"name": "priority-x"}),
    ]
    .into_iter()
    .fold(case, |case, tag| case.after(Member, "POST /tags", tag))
}

/// `case`, in a project that also has as members a user without a name and two whose names differ
/// only in letter case and accents.
fn named_members(case: Case) -> Case {
    [NAMELESS, PLAIN_NAME, ACCENTED]
        .into_iter()
        .fold(case, |case, user| {
            let member = json!({"user": user, "role": "viewer"});
            case.after(Owner, "POST /members", member)
        })
}

/// Requests that one application, or both, cannot read as they are written (FR-PLT-034,
/// FR-PLT-036): nothing given is dropped or changed.
#[rustfmt::skip]
fn requests_not_read() -> Vec<Case> {
    let new = |name, who, form, json, expect| write(name, who, "POST /workitems", (form, json), expect);
    let free = format!("PATCH /workitems/{FREE}");
    // FR-KBN-036, FR-PLT-036: the whole number of every field.
    let malformed = "[wip_limit MALFORMED FR-KBN-036]";
    let wip = |name, form, json, expect| {
        write(name, Owner, format!("PATCH /boards/{BOARD}/columns/{C_DOING}"), (form, json), expect)
    };
    vec![
        new("a field given twice", Member, "kind=task&title=A&title=B&desc=D",
            r#"{"kind":"task","title":"A","title":"B","desc":"D"}"#, "INVALID_REQUEST"),
        new("a field that does not exist", Member, "kind=task&title=A&desc=D&closeddt=2026-01-01",
            r#"{"kind":"task","title":"A","desc":"D","closeddt":"2026-01-01"}"#, "INVALID_REQUEST"),
        write("a field that does not exist, in a board", Owner, format!("PATCH /boards/{BOARD}"),
            ("name=Other&base=1&base_name=Delivery&base_tag=1&base_tag=2&colour=red",
            r#"{"name":"Other","base":{"name":"Delivery","tags":[1,2]},"colour":"red"}"#), "INVALID_REQUEST"),
        write("a number that is a fraction", Member, &free, json!({"parent": 1.5}),
            "VALIDATION_FAILED () [parent MALFORMED FR-WI-015]"),
        write("a number out of range", Member, &free, json!({"sprint": 70_000}), "VALIDATION_FAILED"),
        write("a number that is negative, and no title", Member, &free, json!({"title": "", "parent": -1}),
            "VALIDATION_FAILED"),
        write("a number that is a text", Member, &free, json!({"parent": "abc"}),
            "VALIDATION_FAILED () [parent MALFORMED FR-WI-015]"),
        write("a wrong number as a viewer", Viewer, &free, json!({"release": 1.5}), "VALIDATION_FAILED"),
        write("a tag that is a fraction", Member, "POST /workitems", item("task", &json!({"tags": [BUG,
            1.5]})), "404 NOT_FOUND"),
        write("a wrong number in a move", Member, format!("POST /boards/{BOARD}/moves"),
            json!({"wiid": 1.5, "from": C_OPEN, "to": C_DOING}), "VALIDATION_FAILED"),
        write("a wrong number for a user", Owner, "POST /members", json!({"user": 1.5, "role": "viewer"}),
            "VALIDATION_FAILED"),
        write("a WIP limit that is a text", Owner, format!("PATCH /boards/{BOARD}/columns/{C_DOING}"),
            json!({"wip_limit": "abc"}), "VALIDATION_FAILED"),
        wip("a WIP limit with a sign", "wip_limit=%2B5", r#"{"wip_limit":"+5"}"#, malformed),
        wip("a WIP limit with an exponent", "wip_limit=1e2", r#"{"wip_limit":1e2}"#, malformed),
        wip("a WIP limit with an exponent, as a text", "wip_limit=1e2", r#"{"wip_limit":"1e2"}"#,
            malformed),
        wip("a WIP limit with a fraction", "wip_limit=5.0", r#"{"wip_limit":5.0}"#, malformed),
        wip("a WIP limit beyond 64 bits", "wip_limit=99999999999999999999",
            r#"{"wip_limit":99999999999999999999}"#, malformed),
        wip("a WIP limit that is negative", "wip_limit=-1", r#"{"wip_limit":-1}"#,
            "[wip_limit OUT_OF_RANGE FR-KBN-036]"),
        write("an id that is no number", Member, "POST /workitems/abc/close", Value::Null,
            "INVALID_REQUEST"),
    ]
}

/// The first page and the second one, as each application asks for it.
const FIRST: (&str, &str) = ("", "");
const SECOND: (&str, &str) = ("limit=50&page=2", "limit=50&offset=50");

#[rustfmt::skip]
fn reads() -> Vec<Case> {
    let same = |query: &'static str| (query, query);
    let comments = format!("/workitems/{TASK}/comments");
    let open_cards = format!("/boards/{PLAIN_BOARD}/columns/{C_PLAIN_OPEN}/cards");
    vec![
        read("list projects", Member, Shown::Projects, "/projects", FIRST, r#"["p", "q"]"#),
        read("list projects without a role", Outsider, Shown::Projects, "/projects", FIRST, "[]"),
        read("read a project", Viewer, Shown::Project, "/", FIRST, "shows Parity.")
            .after(Owner, "PATCH /", json!({"desc": "Parity."})),
        read("read a project without a role", Outsider, Shown::Project, "/", FIRST, "FORBIDDEN"),
        read("read a Work Item", Viewer, Shown::WorkItem,
            format!("/workitems/{STORY}"), FIRST, "shows A userstory"),
        read("read a Work Item that is not there", Viewer, Shown::WorkItem,
            format!("/workitems/{NOBODY}"), FIRST, "NOT_FOUND"),
        read("read a Work Item as an administrator without a role", Admin, Shown::WorkItem,
            format!("/workitems/{STORY}"), FIRST, "shows A userstory"),
        read("list Work Items", Viewer, Shown::WorkItems, "/workitems", FIRST, "of 70"),
        read("list Work Items: newest first", Viewer, Shown::WorkItems, "/workitems", same("order=desc"),
            r#"["70", "69""#),
        read("list Work Items: newest first, with spaces", Viewer, Shown::WorkItems, "/workitems",
            same("order=%20desc%20"), r#"["70", "69""#),
        read("list comments: newest first, with spaces", Viewer, Shown::Comments, &comments,
            same("order=%20desc"), r#"["2", "1"] of 2"#),
        read("list Work Items: a wrong order", Viewer, Shown::WorkItems, "/workitems",
            same("order=newest"), "[order MALFORMED"),
        read("list Work Items: second page", Viewer, Shown::WorkItems, "/workitems", SECOND,
            r#"["51", "52""#),
        read("list Work Items: beyond the last page", Viewer, Shown::WorkItems, "/workitems", ("limit=50&page=9",
            "limit=50&offset=400"), "of 70"),
        read("list Work Items: the second page of another size", Viewer, Shown::WorkItems, "/workitems",
            ("limit=30&page=2", "limit=30&offset=30"), r#"["31", "32""#),
        read("list Work Items without a role", Outsider, Shown::WorkItems, "/workitems", FIRST,
            "FORBIDDEN"),
        // bug, doing, priority::high, priority::low, review, spare (FR-TAG-022).
        read("list tags", Member, Shown::Tags, "/tags", FIRST,
            r#"["5", "1", "3", "4", "2", "6"] of 6"#),
        named_tags(read("list tags: by name", Viewer, Shown::Tags, "/tags", FIRST,
            r#"["9", "8", "5", "1", "7", "3", "4", "10", "2", "6"] of 10"#)),
        named_tags(read("list tags: from Z to A, the second page", Viewer, Shown::Tags, "/tags",
            ("page=2&order=desc&limit=4", "offset=4&order=desc&limit=4"), r#"["3", "7", "1", "5"] of 10"#)),
        read("list Sprints", Viewer, Shown::Sprints, "/sprints", same("order=desc"), "of 4"),
        read("list Releases", Viewer, Shown::Releases, "/releases", FIRST, "of 3"),
        read("list boards", Viewer, Shown::Boards, "/boards", ("all=1", ""), "of 2"),
        read("list members", Owner, Shown::Members, "/members", FIRST, r#"["3", "2", "4"] of 3"#),
        // Ána Zulmira, ana zulmira, Mario Member, Olga Owner, User #7, Vera Viewer (FR-ACC-028).
        named_members(read("list members: by name", Viewer, Shown::Members, "/members", FIRST,
            r#"["33", "34", "3", "2", "7", "4"] of 6"#)),
        named_members(read("list members: from Z to A, the second page", Viewer, Shown::Members,
            "/members", ("page=2&order=desc&limit=4", "offset=4&order=desc&limit=4"),
            r#"["34", "33"] of 6"#)),
        read("list comments", Viewer, Shown::Comments, &comments, FIRST, r#"["1", "2"] of 2"#),
        read("list comments: newest first", Viewer, Shown::Comments, &comments, same("order=desc"),
            r#"["2", "1"] of 2"#),
        read("list comments of nothing", Viewer, Shown::Comments, format!("/workitems/{NOBODY}/comments"),
            FIRST, "NOT_FOUND"),
        read("audit log", Owner, Shown::Audit, "/audit", same("order=desc"), r#"shows ["2"#),
        read("audit log: a WIP limit", Owner, Shown::Audit, "/audit", same("order=desc"),
            "WIP limit of the column of tag #2 none → 5"),
        read("audit log: a colour", Owner, Shown::Audit, "/audit", same("order=desc"),
            "color none → #FF8800"),
        read("audit log: a card moved", Owner, Shown::Audit, "/audit", same("order=desc"),
            "column #3 → #2 on board #1"),
        read("audit log: cards put in order", Owner, Shown::Audit, "/audit", same("order=desc"),
            "card order of column #2"),
        read("audit log: second page", Owner, Shown::Audit, "/audit",
            ("limit=50&page=2&order=asc", "limit=50&offset=50&order=asc"), r#"shows ["2"#),
        read("audit log as a viewer", Viewer, Shown::Audit, "/audit", same("order=desc"), r#"shows ["2"#),
        read("audit log without a role", Outsider, Shown::Audit, "/audit", FIRST, "FORBIDDEN"),
        read("search users", Owner, Shown::Users, "/user-search", same("q=er-1"),
            r#"["3", "2", "5", "4"]"#),
        read("search users: one character", Owner, Shown::Users, "/user-search", same("q=o"), "TOO_SHORT"),
        read("search users as a member", Member, Shown::Users, "/user-search", same("q=er-1"), "FORBIDDEN"),
        read("search users: one character without a role", Outsider, Shown::Users, "/user-search",
            same("q=o"), "FORBIDDEN"),
        read("Gantt chart", Viewer, Shown::Gantt, "/gantt", FIRST, r#"["4", "5", "7", "8", "9", "10"]"#),
        read("Gantt chart: of a Sprint", Viewer, Shown::Gantt, "/gantt", same("sprint=3"), r#"["4"]"#),
        read("Gantt chart: of a Sprint that is not there", Viewer, Shown::Gantt, "/gantt",
            same("sprint=9999"), "shows []"),
        read("Gantt chart: a field given twice", Viewer, Shown::Gantt, "/gantt", same("sprint=1&sprint=3"),
            "INVALID_REQUEST"),
        read("Gantt chart: a field that does not exist", Viewer, Shown::Gantt, "/gantt",
            same("assignee=3"), "INVALID_REQUEST"),
        read("cards of a column", Viewer, Shown::Cards, &open_cards, FIRST, r#"shows ["1", "2""#),
        read("cards of a column: the next ones", Viewer, Shown::Cards, &open_cards, same("offset=50"),
            r#"shows ["56", "57""#),
        read("cards of a column: a wrong offset", Viewer, Shown::Cards, &open_cards, same("offset=-1"),
            "[offset OUT_OF_RANGE"),
        read("cards of a column of another board", Viewer, Shown::Cards,
            format!("/boards/{BOARD}/columns/{C_PLAIN_OPEN}/cards"), FIRST, "NOT_FOUND"),
        read("board", Viewer, Shown::Board, format!("/boards/{BOARD}"), FIRST, "shows 1: ["),
        read("board that is not there", Viewer, Shown::Board, format!("/boards/{NOBODY}"), FIRST,
            "NOT_FOUND"),
        read("board: of one tag", Viewer, Shown::Board, format!("/boards/{BOARD}"), same("tag=bug"),
            r#"2: ["11"] of 1"#),
        read("board: a state", Viewer, Shown::Board, format!("/boards/{BOARD}"), same("state=open"),
            "UNKNOWN_FIELD"),
    ]
}

/// FR-PLT-024, FR-PLT-039: the limits accepted and refused, on every list that both offer.
#[rustfmt::skip]
fn limits_of_reads() -> Vec<Case> {
    let same = |query: &'static str| (query, query);
    let comments = format!("/workitems/{TASK}/comments");
    vec![
        read("list Work Items: a limit of 1", Viewer, Shown::WorkItems, "/workitems", same("limit=1"),
            r#"shows ["1"] of 70"#),
        read("list Work Items: a limit that no menu offers", Viewer, Shown::WorkItems, "/workitems",
            same("limit=69"), r#""69"] of 70"#),
        read("list Work Items: the greatest limit", Viewer, Shown::WorkItems, "/workitems",
            same("limit=1000"), r#""70"] of 70"#),
        read("list Work Items: a limit above the greatest", Viewer, Shown::WorkItems, "/workitems",
            same("limit=1001"), "[limit OUT_OF_RANGE FR-PLT-024]"),
        read("list Work Items: a limit and an order refused", Viewer, Shown::WorkItems, "/workitems",
            same("order=newest&limit=0"), "[limit OUT_OF_RANGE FR-PLT-024, order MALFORMED W3]"),
        read("list Work Items: a limit without a value", Viewer, Shown::WorkItems, "/workitems",
            same("limit="), "[limit MALFORMED FR-PLT-024]"),
        read("list tags: a limit of 0", Member, Shown::Tags, "/tags", same("limit=0"),
            "[limit OUT_OF_RANGE FR-PLT-024]"),
        read("list Sprints: a negative limit", Viewer, Shown::Sprints, "/sprints", same("limit=-1"),
            "[limit OUT_OF_RANGE FR-PLT-024]"),
        read("list Releases: a limit that is a text", Viewer, Shown::Releases, "/releases",
            same("limit=abc"), "[limit MALFORMED FR-PLT-024]"),
        read("list boards: a limit that is a fraction", Viewer, Shown::Boards, "/boards",
            same("limit=1.5"), "[limit MALFORMED FR-PLT-024]"),
        read("list members: a limit of 1", Owner, Shown::Members, "/members", same("limit=1"), "of 3"),
        read("list members: a limit above the greatest", Owner, Shown::Members, "/members",
            same("limit=1001"), "[limit OUT_OF_RANGE FR-PLT-024]"),
        read("list comments: a limit of 1", Viewer, Shown::Comments, &comments, same("limit=1"),
            r#"["1"] of 2"#),
        read("list comments: a limit of 0", Viewer, Shown::Comments, &comments, same("limit=0"),
            "[limit OUT_OF_RANGE FR-PLT-024]"),
        read("audit log: a limit of 2", Owner, Shown::Audit, "/audit", same("order=desc&limit=2"),
            r#"shows ["2"#),
        read("audit log: a limit that is a text", Owner, Shown::Audit, "/audit", same("limit=abc"),
            "[limit MALFORMED FR-PLT-024]"),
    ]
}

/// Reads of records with every field set, or with a value that the page has to escape.
#[rustfmt::skip]
fn fields_of_reads() -> Vec<Case> {
    let edit = || json!({"title": MARKUP, "desc": format!("{MARKUP}\nA second line")});
    let marked = |case: Case| case.after(Member, format!("PATCH /workitems/{TASK}"), edit());
    let item = |name, who, id: u32, expect| {
        read(name, who, Shown::WorkItem, format!("/workitems/{id}"), FIRST, expect)
    };
    let board = format!("/boards/{BOARD}");
    let limited = |case: Case| {
        [(C_DOING, 1), (C_REVIEW, 5)].into_iter().fold(case, |case, (column, limit)| {
            case.after(Owner, format!("PATCH /boards/{BOARD}/columns/{column}"),
                json!({"wip_limit": limit}))
        })
    };
    let coloured = |case: Case| case.after(Member, format!("PATCH /tags/{HIGH}"),
        json!({"color": "#ff8800", "desc": MARKUP}));
    let aimed = |case: Case| case.after(Member, format!("PATCH /sprints/{NEXT}"),
        json!({"name": MARKUP, "goal": MARKUP}));
    let described = |case: Case| case
        .after(Member, format!("PATCH /releases/{PLANNED}"), json!({"name": MARKUP, "desc": MARKUP}))
        .after(Member, format!("PATCH /releases/{EMPTY_RELEASE}"), json!({"plandt": null}));
    let same = |query: &'static str| (query, query);
    vec![
        marked(item("fields of a Work Item: as a viewer", Viewer, TASK, "shows A <b>")),
        marked(item("fields of a Work Item: as a member", Member, TASK, "shows A <b>")),
        item("fields of a Work Item: closed", Viewer, DONE, "state=\"closed\""),
        item("fields of a Work Item: closed, as a member", Member, OLD_TASK, "state=\"closed\""),
        item("fields of a Work Item: an Issue that blocks two", Viewer, ISSUE, "blocks=\"4, 13\""),
        item("fields of a Work Item: without optional fields", Member, PLAIN, "assignee=none"),
        marked(read("fields of the Work Item list", Viewer, Shown::WorkItems, "/workitems", FIRST,
            "of 70")),
        read("fields of the Work Item list: as a member", Member, Shown::WorkItems, "/workitems",
            same("state=open&order=desc"), "of 65"),
        coloured(read("fields of the tags", Member, Shown::Tags, "/tags", FIRST, "color=\"#FF8800\"")),
        coloured(read("fields of a tag", Member, Shown::Tag, format!("/tags/{HIGH}"), FIRST,
            "color=\"#FF8800\"")),
        aimed(read("fields of the Sprints", Viewer, Shown::Sprints, "/sprints", FIRST, "goal=\"A <b>")),
        aimed(read("fields of a Sprint", Viewer, Shown::Sprint, format!("/sprints/{NEXT}"), FIRST,
            "goal=\"A <b>")),
        read("fields of a Sprint: closed", Member, Shown::Sprint, format!("/sprints/{CLOSED_SPRINT}"),
            FIRST, "state=\"closed\""),
        described(read("fields of the Releases", Member, Shown::Releases, "/releases", FIRST,
            "plandt=none")),
        described(read("fields of a Release", Viewer, Shown::Release, format!("/releases/{PLANNED}"),
            FIRST, "desc=\"A <b>")),
        read("fields of a Release: released", Viewer, Shown::Release, format!("/releases/{RELEASED}"),
            FIRST, "releaseddt=\"2026-02-02\""),
        read("fields of the boards", Member, Shown::Boards, "/boards", ("all=1", ""), "name=\"A <b>")
            .after(Owner, format!("PATCH /boards/{PLAIN_BOARD}"), json!({"name": MARKUP,
                "base": {"name": "Plain", "tags": []}})),
        limited(marked(read("fields of a board", Viewer, Shown::Board, &board, FIRST,
            "wip_exceeded=\"true\""))),
        limited(read("fields of a board: of one tag", Member, Shown::Board, &board, same("tag=bug"),
            "wip_limit=\"1\"")),
        read("fields of a board: a long column", Member, Shown::Board,
            format!("/boards/{PLAIN_BOARD}"), FIRST, "shows 5: ["),
        marked(read("fields of the cards", Viewer, Shown::Cards,
            format!("/boards/{BOARD}/columns/{C_DOING}/cards"), FIRST, r#"["4", "11"]"#)),
        read("fields of the members: as a viewer", Viewer, Shown::Members, "/members", FIRST,
            "of 3"),
        read("fields of a comment", Member, Shown::Comment, format!("/comments/{COMMENT}"), FIRST,
            "editeddt=none"),
        read("fields of a comment: edited", Viewer, Shown::Comment,
            format!("/comments/{OWNERS_COMMENT}"), FIRST, "text=\"A <b>"),
        read("fields of a project", Owner, Shown::Project, "/", FIRST, "shows A <b>")
            .after(Owner, "PATCH /", json!({"desc": MARKUP})),
        read("fields of a user", Viewer, Shown::User, format!("/users/{MEMBER}"), FIRST,
            "shows Mario Member"),
        read("fields of a user: without a name", Viewer, Shown::User, format!("/users/{NAMELESS}"),
            FIRST, "shows User #7"),
        read("photo of a user", Viewer, Shown::Photo, format!("/users/{MEMBER}/photo"), FIRST,
            "shows a photo"),
        read("search users: more than shown", Owner, Shown::Users, "/user-search", same("q=crowd"),
            "more=\"true\""),
        marked(read("fields of the Gantt chart", Viewer, Shown::Gantt, "/gantt", FIRST, " inverted")
            .after(Member, format!("PATCH /workitems/{FREE}"), json!({"planstart": "2026-01-20"}))
            .after(Member, format!("PATCH /workitems/{PLAIN}"), json!({"planstart": "2026-01-22",
                "planend": "2026-01-20"}))
            .after(Member, format!("PATCH /workitems/{REVIEWED}"),
                json!({"starteddt": "2030-01-10T08:00:00"}))),
    ]
}

#[rustfmt::skip]
fn filters() -> Vec<Case> {
    let list = |name, query: &'static str, expect| {
        read(name, Member, Shown::WorkItems, "/workitems", (query, query), expect)
    };
    let two = |name, website: &'static str, web_api: &'static str, expect| {
        read(name, Member, Shown::WorkItems, "/workitems", (website, web_api), expect)
    };
    vec![
        list("filter: mine", "assignee=Me", r#"["4"] of 1"#),
        list("filter: of nobody", "assignee=None", "of 69"),
        list("filter: of anybody", "assignee=Any", "of 1"),
        list("filter: of nobody, as it was written once", "assignee=none", "of 69"),
        list("filter: of nobody, by the old parameter", "no_assignee=true", "of 69"),
        list("filter: not mine", "not%5Bassignee%5D=Me", "of 69"),
        list("filter: the active Sprint", "sprint=Current", "of 0"),
        list("filter: no Sprint", "sprint=None", "of 68"),
        list("filter: unreleased", "release=Unreleased", r#"["4"] of 1"#),
        list("filter: released", "release=Released", r#"["10"] of 1"#),
        list("filter: without a tag", "tag=None", "of 67"),
        list("filter: two tags", "tag=doing&tag=bug", r#"["11"] of 1"#),
        list("filter: one of two tags", "or%5Btag%5D=bug&or%5Btag%5D=review", r#"["11", "12"] of 2"#),
        list("filter: not a tag", "not%5Btag%5D=doing&tag=Any", r#"["12"] of 1"#),
        list("filter: kinds", "or%5Bkind%5D=epic&or%5Bkind%5D=issue", r#"["1", "6", "13"] of 3"#),
        list("filter: children", "parent=3", r#"["4", "5"] of 2"#),
        list("filter: without a parent", "parent=None&kind=userstory", r#"["7"] of 1"#),
        list("filter: closed", "state=closed", "of 5"),
        list("filter: a text", "search=userstory", r#"["3", "7"] of 2"#),
        list("filter: an id", "search=%2311", r#"["11"] of 1"#),
        // FR-VIEW-041: only `#` and digits is an id.
        list("filter: an id of nothing", "search=%239999", "of 0"),
        list("filter: `#` and letters", "search=%23abc", r#"["14"] of 1"#)
            .after(Member, format!("PATCH /workitems/{PLAIN}"), json!({"title": "Fix #abc and #+5"})),
        list("filter: `#` and a number with a sign", "search=%23%2B5", r#"["14"] of 1"#)
            .after(Member, format!("PATCH /workitems/{PLAIN}"), json!({"title": "Fix #abc and #+5"})),
        list("filter: several fields", "kind=task&state=open&tag=doing&search=task", r#"["4", "11"] of 2"#),
        list("filter: a field that does not exist", "colour=red", "UNKNOWN_FIELD"),
        list("filter: an operator that does not exist", "or%5Bsprint%5D=1", "OPERATOR_NOT_ALLOWED"),
        list("filter: two values for one", "sprint=1&sprint=2", "SINGLE_VALUE"),
        list("filter: a value beside `None`", "tag=None&tag=bug", "[tag OPERATOR_NOT_ALLOWED"),
        list("filter: a special value of another field", "sprint=Released", "[sprint MALFORMED"),
        list("filter: a special value in small letters", "sprint=current", "[sprint MALFORMED"),
        list("filter: a tag that is not there", "tag=nope", "NOT_FOUND"),
        list("filter: a tag by its id", "tag=5", "NOT_FOUND"),
        list("filter: a kind that is none", "kind=bug", "[kind MALFORMED"),
        list("filter: a user that is not there", "assignee=9999", "NOT_FOUND"),
        list("filter: a wrong value and a wrong page", "kind=bug&order=newest", "[order MALFORMED"),
        read("filter: a field that does not exist, without a role", Outsider, Shown::WorkItems,
            "/workitems", ("colour=red", "colour=red"), "FORBIDDEN"),
        // The same user, by id on the WEBSITE and by e-mail address on the WEB API.
        two("filter: a user by e-mail address", "assignee=3", "assignee=member-1%40example.test",
            r#"["4"] of 1"#),
        two("filter: nobody by e-mail address, and a field that does not exist",
            "assignee=9999&colour=red", "assignee=nobody%40example.test&colour=red", "UNKNOWN_FIELD"),
        two("filter: nobody by e-mail address, and a wrong kind", "assignee=9999&kind=bug",
            "assignee=nobody%40example.test&kind=bug", "[kind MALFORMED"),
    ]
}

/// FR-AUD-023, FR-AUD-024, FR-KBN-085, FR-PRJ-032: the filter of the lists of audit entries, boards and
/// projects, with the same parameters in both applications.
#[rustfmt::skip]
fn filters_of_the_other_lists() -> Vec<Case> {
    let audit = |name, query: &'static str, expect| {
        read(name, Viewer, Shown::Audit, "/audit", (query, query), expect)
    };
    let boards = |name, query: &'static str, expect| {
        read(name, Viewer, Shown::Boards, "/boards", (query, query), expect)
    };
    let projects = |name, query: &'static str, expect| {
        read(name, Member, Shown::Projects, "/projects", (query, query), expect)
    };
    vec![
        audit("audit log: no order", "action=create&limit=1", r#"shows ["2"#),
        audit("audit log: the oldest first", "order=asc&action=create&limit=1", "what=\"created tag #1\""),
        audit("audit log: what was modified", "order=desc&action=modify", "what=\"modified "),
        audit("audit log: an object", "order=asc&search=%231&action=create", "what=\"created sprint #1\""),
        audit("audit log: a user", "order=desc&search=+OLGA+", "user=\"Olga Owner\""),
        audit("audit log: nobody", "order=asc&search=nobody", "shows [] of 0"),
        audit("audit log: every day", "order=asc&from=1000-01-01&to=9999-12-31&limit=1",
            "what=\"created tag #1\""),
        audit("audit log: days before", "order=asc&to=2000-01-01", "shows [] of 0"),
        audit("audit log: from a day after its last", "from=2026-12-30&to=2026-12-29",
            "[from END_BEFORE_START FR-AUD-024, to END_BEFORE_START FR-AUD-024]"),
        audit("audit log: a day that is none", "from=2026-02-30", "[from MALFORMED FR-AUD-024]"),
        audit("audit log: an empty day", "to=", "[to MALFORMED FR-AUD-024]"),
        audit("audit log: a year typed with two digits", "from=0026-12-01", "[from OUT_OF_RANGE"),
        audit("audit log: two days", "from=2026-12-01&from=2026-12-02", "[from SINGLE_VALUE FR-AUD-024]"),
        audit("audit log: an action that is none", "action=Create", "[action MALFORMED FR-AUD-024]"),
        audit("audit log: two actions", "action=create&action=delete", "[action SINGLE_VALUE FR-AUD-024]"),
        audit("audit log: a field that does not exist", "entity=tag", "[entity UNKNOWN_FIELD FR-AUD-024]"),
        boards("list boards: from Z to A", "order=desc", r#"["2", "1"] of 2"#),
        boards("list boards: a text", "search=+DELI+", r#"["1"] of 1"#),
        boards("list boards: an id", "search=%232", r#"["2"] of 1"#),
        boards("list boards: a text of nothing", "search=nope", "shows [] of 0"),
        boards("list boards: two texts", "search=a&search=b", "[search SINGLE_VALUE FR-KBN-085]"),
        boards("list boards: a field that does not exist", "state=open", "[state UNKNOWN_FIELD FR-KBN-085]"),
        projects("list projects: from Z to A", "order=desc", r#"["q", "p"] of 2"#),
        projects("list projects: a text", "search=Q", r#"["q"] of 1"#),
        projects("list projects: a text of nothing", "search=nope", "shows [] of 0"),
        projects("list projects: two texts", "search=a&search=b", "[search SINGLE_VALUE FR-PRJ-032]"),
        projects("list projects: a field that does not exist", "state=open",
            "[state UNKNOWN_FIELD FR-PRJ-032]"),
    ]
}

/// FR-PLT-037: the dates accepted, in every operation that takes one, and those just outside.
#[rustfmt::skip]
fn dates() -> Vec<Case> {
    let new = |name, body: Value, expect| write(name, Member, "POST /workitems", item("task", &body), expect);
    let edit = |name, body: Value, expect| {
        write(name, Member, format!("PATCH /workitems/{FREE}"), body, expect)
    };
    let sprint = |name, start: &str, end: &str, expect| write(name, Member, "POST /sprints",
        json!({"name": "Dates", "startdt": start, "enddt": end}), expect);
    let edit_sprint = |name, body: Value, expect| {
        write(name, Member, format!("PATCH /sprints/{NEXT}"), body, expect)
    };
    let release = |name, date: &str, expect| write(name, Member, "POST /releases",
        json!({"name": "Dates", "plandt": date}), expect);
    let edit_release = |name, date: &str, expect| {
        write(name, Member, format!("PATCH /releases/{PLANNED}"), json!({"plandt": date}), expect)
    };
    let released = |name, date: &str, expect| write(name, Member,
        format!("POST /releases/{EMPTY_RELEASE}/release"), json!({"releaseddt": date}), expect);
    vec![
        new("dates: new item, the first and the last", json!({"planstart": "1000-01-01",
            "planend": "9999-12-31", "starteddt": "9999-12-31T23:59:59.999Z"}), CHANGES),
        new("dates: new item, before the first", json!({"planstart": "0026-12-01",
            "planend": "0999-12-31", "starteddt": "0999-12-31T23:59:59.999Z"}),
            "[planstart OUT_OF_RANGE FR-PLT-037, planend OUT_OF_RANGE FR-PLT-037, starteddt OUT_OF_RANGE FR-PLT-037]"),
        new("dates: new item, after the last", json!({"planstart": "10000-01-01",
            "starteddt": "10000-01-01T00:00:00Z"}),
            "[planstart OUT_OF_RANGE FR-PLT-037, starteddt OUT_OF_RANGE FR-PLT-037]"),
        edit("dates: edit item, the first", json!({"planstart": "1000-01-01", "planend": "1000-01-01",
            "starteddt": "1000-01-01T00:00:00Z"}), CHANGES),
        edit("dates: edit item, the last", json!({"planstart": "9999-12-31", "planend": "9999-12-31",
            "starteddt": "9999-12-31T23:59"}), CHANGES),
        edit("dates: edit item, a start before the first", json!({"planstart": "0999-12-31"}),
            "[planstart OUT_OF_RANGE"),
        edit("dates: edit item, an end typed with two digits", json!({"planend": "0026-12-01"}),
            "[planend OUT_OF_RANGE"),
        edit("dates: edit item, an instant before the first", json!({"starteddt": "0999-12-31T23:59:59Z"}),
            "[starteddt OUT_OF_RANGE"),
        edit("dates: edit item, an instant after the last", json!({"starteddt": "10000-01-01T00:00:00Z"}),
            "[starteddt OUT_OF_RANGE"),
        // Another offset is refused as before, whatever the instant is in UTC.
        edit("dates: edit item, an offset over the first", json!({"starteddt": "1000-01-01T00:30:00+01:00"}),
            "[starteddt MALFORMED FR-WI-026]"),
        edit("dates: edit item, an offset over the last", json!({"starteddt": "9999-12-31T23:30:00-01:00"}),
            "[starteddt MALFORMED FR-WI-026]"),
        sprint("dates: new Sprint, the first and the last", "1000-01-01", "9999-12-31", CHANGES),
        sprint("dates: new Sprint, before the first", "0026-12-01", "0999-12-31",
            "[startdt OUT_OF_RANGE FR-PLT-037, enddt OUT_OF_RANGE FR-PLT-037]"),
        sprint("dates: new Sprint, after the last", "2026-12-01", "10000-01-01", "[enddt OUT_OF_RANGE"),
        edit_sprint("dates: edit Sprint, the first and the last", json!({"startdt": "1000-01-01",
            "enddt": "9999-12-31"}), CHANGES),
        edit_sprint("dates: edit Sprint, before the first", json!({"startdt": "0999-12-31"}),
            "[startdt OUT_OF_RANGE"),
        edit_sprint("dates: edit Sprint, an end typed with two digits", json!({"enddt": "0026-12-01"}),
            "[enddt OUT_OF_RANGE"),
        release("dates: new Release, the first", "1000-01-01", CHANGES),
        release("dates: new Release, the last", "9999-12-31", CHANGES),
        release("dates: new Release, before the first", "0999-12-31", "[plandt OUT_OF_RANGE"),
        edit_release("dates: edit Release, the first", "1000-01-01", CHANGES),
        edit_release("dates: edit Release, the last", "9999-12-31", CHANGES),
        edit_release("dates: edit Release, a year typed with two digits", "0026-12-01",
            "[plandt OUT_OF_RANGE"),
        released("dates: release, the first", "1000-01-01", CHANGES),
        released("dates: release, before the first", "0999-12-31", "[releaseddt OUT_OF_RANGE"),
        released("dates: release, a year typed with two digits", "0026-12-01", "[releaseddt OUT_OF_RANGE"),
        released("dates: release, the last", "9999-12-31", "REL_DATE_IN_FUTURE"),
    ]
}

/// The name of the project in the address with spaces around it, which the business layer takes off
/// (FR-PLT-006): the answers have the name, and so have the addresses they give.
#[rustfmt::skip]
fn names_with_spaces() -> Vec<Case> {
    let named = |name, request: &str, body: Value| write(name, Owner, request, body, CHANGES).with_spaces();
    vec![
        read("a name with spaces: read the project", Viewer, Shown::Project, "/", FIRST, "shows ")
            .with_spaces(),
        read("a name with spaces: list Work Items", Viewer, Shown::WorkItems, "/workitems", FIRST, "of 70")
            .with_spaces(),
        named("a name with spaces: edit the project", "PATCH /", json!({"desc": "New."})),
        named("a name with spaces: new tag", "POST /tags", json!({"name": "spaced"})),
        named("a name with spaces: new board", "POST /boards", json!({"name": "Spaced", "tags": []})),
        named("a name with spaces: edit a board", &format!("PATCH /boards/{BOARD}"), json!({"base": base(), "name": "Spaced"})),
        named("a name with spaces: delete a board", &format!("DELETE /boards/{PLAIN_BOARD}"), Value::Null),
        named("a name with spaces: delete a Work Item", &format!("DELETE /workitems/{PLAIN}"), Value::Null),
    ]
}
