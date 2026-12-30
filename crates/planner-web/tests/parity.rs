//! Parity of the WEBSITE and the WEB API, level 1 (#296; CLAUDE.md, Layers: MANDATORY barriers).
//!
//! The same operation, asked through both applications with the same input, must ask the business
//! layer for the same thing, or be refused in the same way. Both requests of a case go through
//! `planner_web::router()` over the fake services, which record the arguments of every call, and
//! three things are compared ([`outcome`]): what is asked before the operation, the input of the
//! operation (or the refusal, when it is never asked), and the answer.
//!
//! | File | Holds |
//! |------|-------|
//! | `parity/operations.rs` | the operations offered by both applications: **add a new one here** |
//! | `parity/cases.rs` | the inputs tried on every field, by its kind |
//! | `parity/differences.rs` | the differences accepted: by requirement, or to be corrected |
//! | `parity/routes.rs` | the routes of both applications, read from their source |
//! | `parity/outcome.rs` | what a request did |
//! | `parity/cli_requests.json` | what the commands of the CLI send, tested there too |
//!
//! The rules behind the business layer are not run here: a rule that business applies in a
//! different order by operation (D22) needs level 2, with the real services and the database.

mod common;
mod harness;

#[path = "parity/cases.rs"]
mod cases;
#[path = "parity/differences.rs"]
mod differences;
#[path = "parity/operations.rs"]
mod operations;
#[path = "parity/outcome.rs"]
mod outcome;
#[path = "parity/routes.rs"]
mod routes;

use std::collections::{BTreeMap, BTreeSet};

use axum::http::Method;
use cases::{Case, EVERY_FIELD, cases_of};
use common::{Variant, World};
use differences::{ALLOWED, Aspect, Difference, KNOWN};
use harness::{App, Req};
use operations::{Input, ONE_PATH_ONLY, Operation, operations};
use outcome::{Outcome, web_api_outcome, website_outcome};
use planner_business_contracts::error::{BusinessError, FieldCode, FieldError};
use planner_business_contracts::services::registry::IServices;
use planner_domain::enums::{ReleaseState, Role, SprintState};
use serde_json::Value;

/// The two outcomes of a case.
struct Compared {
    case: Case,
    website: Outcome,
    web_api: Outcome,
}

/// Every case of every operation, sent through both applications.
async fn compare_all() -> Vec<Compared> {
    let world = World::new(Variant::Typical);
    let mut compared = Vec::new();
    for operation in operations() {
        for case in cases_of(&operation) {
            let website = website_outcome(&world, &operation, &case).await;
            let web_api = web_api_outcome(&world, &operation, &case).await;
            compared.push(Compared {
                case,
                website,
                web_api,
            });
        }
    }
    compared
}

impl Compared {
    /// The aspects in which the two outcomes differ.
    fn differences(&self) -> Vec<Aspect> {
        Aspect::ALL
            .into_iter()
            .filter(|aspect| self.website.of(*aspect) != self.web_api.of(*aspect))
            .collect()
    }

    /// The operation, the input and both results in `aspect`.
    fn describe(&self, aspect: Aspect) -> String {
        format!(
            "{} | {}: {} | {}\n    WEBSITE  {}\n          -> {}\n    WEB API  {}\n          -> {}",
            self.case.operation,
            self.case.field,
            self.case.variant,
            aspect.title(),
            self.case.website,
            self.website.of(aspect),
            self.case.web_api,
            self.web_api.of(aspect),
        )
    }
}

/// Fails with `problems`, when there are any.
fn report(problems: &[String], what_to_do: &str) {
    assert!(
        problems.is_empty(),
        "{} problem(s). {what_to_do}\n\n{}\n",
        problems.len(),
        problems.join("\n\n")
    );
}

#[tokio::test]
async fn the_website_and_the_web_api_ask_the_business_layer_for_the_same() {
    let compared = compare_all().await;
    let entries: Vec<&Difference> = ALLOWED.iter().chain(KNOWN).collect();
    let mut problems = Vec::new();
    let mut differing = BTreeMap::<&str, usize>::new();

    for one in &compared {
        let found = one.differences();
        for aspect in Aspect::ALL {
            let declared: Vec<_> = entries
                .iter()
                .filter(|entry| entry.aspect == aspect && entry.covers(&one.case))
                .collect();
            match (found.contains(&aspect), declared.as_slice()) {
                (false, []) => {}
                (true, []) => problems.push(format!("NEW: {}", one.describe(aspect))),
                (_, [first, second, ..]) => problems.push(format!(
                    "DECLARED TWICE, by {} and {}: {}",
                    first.id,
                    second.id,
                    one.describe(aspect)
                )),
                (false, [entry]) => problems.push(format!(
                    "{} NO LONGER DIFFERS, take this case out of its entry: {}",
                    entry.id,
                    one.describe(aspect)
                )),
                (true, [entry])
                    if one.website.of(aspect).contains(entry.website)
                        && one.web_api.of(aspect).contains(entry.web_api) =>
                {
                    *differing.entry(entry.id).or_default() += 1;
                }
                (true, [entry]) => problems.push(format!(
                    "{} DIFFERS IN ANOTHER WAY than declared (WEBSITE `{}`, WEB API `{}`): {}",
                    entry.id,
                    entry.website,
                    entry.web_api,
                    one.describe(aspect)
                )),
            }
        }
    }
    // Alike in both is not enough: the operation is the first thing asked.
    for one in &compared {
        for (application, outcome) in [("WEBSITE", &one.website), ("WEB API", &one.web_api)] {
            let before = outcome.of(Aspect::Before);
            if before != "nothing" {
                problems.push(format!(
                    "ASKED FIRST by the {application}, which can refuse in another way than the \
                     operation: {before}\n    {}",
                    one.describe(Aspect::Before)
                ));
            }
        }
    }
    for entry in &entries {
        if entry.aspect == Aspect::Before {
            problems.push(format!(
                "{}: a read before an operation is no difference to accept",
                entry.id
            ));
        }
        problems.extend(entry.names_without_a_case(compared.iter().map(|one| &one.case)));
    }

    println!(
        "{} operations, {} cases; cases that differ as declared: {differing:?}",
        operations().len(),
        compared.len()
    );
    report(
        &problems,
        "Correct the handler so that both applications pass the input on as given. A difference \
         that the specification asks for goes to ALLOWED, with its requirement \
         (tests/parity/differences.rs).",
    );
}

/// The members whose `null` reaches the business layer as if they were not given: the tag columns of a
/// board, of which FR-PLT-038 says nothing, and the value that a start date-time was edited from,
/// which is no field of the Work Item.
const NULL_AS_ABSENT: [(&str, &str); 2] = [
    ("Edit a board", "tags"),
    ("Edit a Work Item", "starteddt_stored"),
];

/// FR-PLT-038: in a change, a member given as `null` is no member left out: the business layer gets the
/// one as it gets no other, and clears the field or refuses it.
#[tokio::test]
async fn a_null_in_a_change_reaches_the_business_layer() {
    let world = World::new(Variant::Typical);
    let mut problems = Vec::new();
    let mut tried = 0;
    for operation in operations() {
        let is_bulk = operation.name == "Edit several Work Items";
        if operation.method != "PATCH" && !is_bulk {
            continue;
        }
        let mut members: Vec<&str> = match &operation.input {
            Input::Fields(fields) => fields.iter().map(|field| field.json).collect(),
            _ => vec!["state", "assignee", "sprint", "release", "parent"],
        };
        if operation.name == "Edit a board" {
            members.push("base");
        }
        let asked = async |body: &str| {
            let case = cases::json_case(&operation, body);
            let outcome = web_api_outcome(&world, &operation, &case).await;
            outcome.of(Aspect::Operation).to_owned()
        };
        let nothing = asked("{}").await;
        for member in members {
            tried += 1;
            let given = asked(&format!("{{\"{member}\":null}}")).await;
            let is_told = given != nothing && given.starts_with("asks business (");
            if is_told == NULL_AS_ABSENT.contains(&(operation.name, member)) {
                problems.push(format!("{} | {member}: null\n    {given}", operation.name));
            }
        }
    }
    assert!(tried > 30, "{tried} members");
    report(
        &problems,
        "`null` and a member left out are the same for the business layer, which must tell them \
         apart: `Option<Option<_>>` with `present` in `planner_api_types::dto`, and in the input.",
    );
}

/// The ids that the rows of the list in `html` state, `#<id>`, to every reader.
fn row_ids(html: &str) -> BTreeSet<u64> {
    html.split("data-plan-row ")
        .skip(1)
        .map(|row| {
            let (_, id) = row
                .split_once("<span class=\"wi-row-item\">#")
                .expect("#id");
            let (id, _) = id.split_once('<').expect("the end of the id");
            id.parse().expect("an id")
        })
        .collect()
}

/// FR-SPR-038, FR-SPR-039, FR-REL-031, FR-TAG-022, FR-ACC-028: under the same filter the WEBSITE and
/// the WEB API give the same Sprints, Releases, tags and members, and the refusal of a wrong value
/// names the same field.
#[tokio::test]
async fn a_filtered_planning_list_is_the_same_in_both_applications() {
    let world = World::new(Variant::Typical);
    let search = Some("0".to_owned());
    let mut sprints = common::sprint_list(common::whole(vec![world.sprints.page.items[1].clone()]));
    sprints.state = Some(SprintState::Active);
    sprints.search.clone_from(&search);
    let mut releases =
        common::release_list(common::whole(vec![world.releases.page.items[1].clone()]));
    releases.state = Some(ReleaseState::Released);
    releases.search.clone_from(&search);
    let mut tags = common::tag_list(common::whole(vec![world.tags.page.items[1].clone()]));
    tags.tag_type = Some(tags.page.items[0].tag_type());
    tags.search.clone_from(&search);
    let mut members = common::member_list(common::whole(vec![world.members.page.items[1].clone()]));
    members.role = Some(Role::Member);
    members.search = search;
    let sprint = u64::from(sprints.page.items[0].sprint.id.get());
    let release = u64::from(releases.page.items[0].release.id.get());
    let tag = u64::from(tags.page.items[0].id.get());
    let member = u64::from(members.page.items[0].user.id.get());

    for (list, field, value, requirement, id) in [
        ("sprints", "state", "active", "FR-SPR-039", sprint),
        ("releases", "state", "released", "FR-REL-031", release),
        ("tags", "type", "scoped", "FR-TAG-022", tag),
        ("members", "role", "member", "FR-ACC-028", member),
    ] {
        let app = App::bare();
        harness::script_all(&app.services, &world);
        app.services
            .sprints()
            .list_sprints
            .set_default(Ok(sprints.clone()));
        app.services
            .releases()
            .list_releases
            .set_default(Ok(releases.clone()));
        app.services.tags().list_tags.set_default(Ok(tags.clone()));
        app.services
            .access()
            .list_members
            .set_default(Ok(members.clone()));
        let address = format!("/projects/demo/{list}?{field}={value}&search=0");
        let website = app.send(Req::get(&address).session()).await;
        assert_eq!(website.status, 200, "{address}: {}", website.text());
        let web_api = app
            .send(Req::get(&format!("/api/v1{address}")).bearer())
            .await;
        assert_eq!(web_api.status, 200, "{address}: {}", web_api.text());
        let answer = web_api.json();
        let ids: BTreeSet<u64> = answer["items"]
            .as_array()
            .expect("items")
            .iter()
            .map(|item| {
                // A member is designated by its user.
                let id = item.get("id").unwrap_or(&item["user"]["id"]);
                id.as_u64().expect("id")
            })
            .collect();
        assert_eq!(ids, BTreeSet::from([id]), "{address}");
        assert_eq!(row_ids(website.text()), ids, "{address}");
        assert_eq!(answer["total"], 1, "{address}");

        let refusal = move || {
            BusinessError::validation(
                "The value is not one of the list.",
                vec![FieldError::new(field, FieldCode::Malformed, requirement).with_value("Wrong")],
            )
        };
        app.services
            .sprints()
            .list_sprints
            .set_default_with(move || Err(refusal()));
        app.services
            .releases()
            .list_releases
            .set_default_with(move || Err(refusal()));
        app.services
            .tags()
            .list_tags
            .set_default_with(move || Err(refusal()));
        app.services
            .access()
            .list_members
            .set_default_with(move || Err(refusal()));
        let address = format!("/projects/demo/{list}?{field}=Wrong");
        let website = app.send(Req::get(&address).session()).await;
        let web_api = app
            .send(Req::get(&format!("/api/v1{address}")).bearer())
            .await;
        let refused = outcome::web_api_refusal(&web_api);
        assert_eq!(
            refused,
            format!("refused 400 VALIDATION_FAILED [{field} MALFORMED {requirement}]"),
            "{address}"
        );
        assert_eq!(outcome::website_refusal(&website), refused, "{address}");
    }
}

/// What `html` shows after each `start`, up to `end`, without its tags.
fn shown(html: &str, start: &str, end: &str) -> Vec<String> {
    html.split(start)
        .skip(1)
        .map(|part| {
            let (part, _) = part.split_once(end).expect("the end");
            part.split('<')
                .map(|text| text.split_once('>').map_or(text, |(_, text)| text))
                .collect()
        })
        .collect()
}

/// FR-PRJ-032, FR-KBN-085, FR-AUD-024: under the same filter the WEBSITE and the WEB API ask the business
/// layer for the same thing, show the same projects, boards and audit entries, in the same order, and
/// answer the same refusal.
#[tokio::test]
async fn the_lists_of_projects_boards_and_entries_are_the_same_in_both_applications() {
    let world = World::new(Variant::Typical);
    for (list, member, filter, refused_filter, refusal) in [
        (
            "/projects",
            "name",
            "search=e",
            "state=active",
            ("state", FieldCode::UnknownField, "FR-PRJ-032"),
        ),
        (
            "/projects/demo/boards",
            "name",
            "search=e",
            "tag=5",
            ("tag", FieldCode::UnknownField, "FR-KBN-085"),
        ),
        (
            "/projects/demo/audit",
            "id",
            "action=create&from=2026-11-01&to=2026-11-30&search=%23123",
            "from=2026-12-07&to=2026-12-01",
            ("to", FieldCode::EndBeforeStart, "FR-AUD-024"),
        ),
    ] {
        // The list of boards of the WEBSITE is at `all=1` (FR-KBN-061).
        let of_website = match list {
            "/projects/demo/boards" => format!("{list}?all=1&"),
            _ => format!("{list}?"),
        };
        let app = App::bare();
        harness::script_all(&app.services, &world);
        let mut projects = world.projects.clone();
        projects.search = Some("e".to_owned());
        let mut boards = world.boards.clone();
        boards.search = Some("e".to_owned());
        let mut entries = world.project_audit.clone();
        entries.action = Some(planner_domain::enums::AuditAction::Create);
        entries.from = Some(common::date(2026, 11, 1));
        entries.to = Some(common::date(2026, 11, 30));
        entries.search = Some("#123".to_owned());
        app.services
            .projects()
            .list_projects
            .set_default(Ok(projects));
        app.services.boards().list_boards.set_default(Ok(boards));
        app.services.audit().project_audit.set_default(Ok(entries));

        let address = format!("{of_website}{filter}");
        let website = app.send(Req::get(&address).session()).await;
        assert_eq!(website.status, 200, "{address}: {}", website.text());
        let web_api = app
            .send(Req::get(&format!("/api/v1{list}?{filter}")).bearer())
            .await;
        assert_eq!(web_api.status, 200, "{address}: {}", web_api.text());
        let given: Vec<String> = web_api.json()["items"]
            .as_array()
            .expect("items")
            .iter()
            .map(|item| match &item[member] {
                Value::String(text) => text.clone(),
                other => other.to_string(),
            })
            .collect();
        assert!(!given.is_empty(), "{address}");
        let rows = match member {
            "id" => shown(website.text(), "aria-labelledby=\"audit-row-", "-title"),
            _ => shown(website.text(), "data-card-title>", "</h2>"),
        };
        assert_eq!(rows, given, "{address}");

        let refusal = move || {
            let (field, code, requirement) = refusal;
            BusinessError::validation(
                "The filter is invalid.",
                vec![FieldError::new(field, code, requirement)],
            )
        };
        app.services
            .projects()
            .list_projects
            .set_default_with(move || Err(refusal()));
        app.services
            .boards()
            .list_boards
            .set_default_with(move || Err(refusal()));
        app.services
            .audit()
            .project_audit
            .set_default_with(move || Err(refusal()));
        let address = format!("{of_website}{refused_filter}");
        let website = app.send(Req::get(&address).session()).await;
        let asked = app.send(Req::get(&address).session().htmx()).await;
        let web_api = app
            .send(Req::get(&format!("/api/v1{list}?{refused_filter}")).bearer())
            .await;
        let refused = outcome::web_api_refusal(&web_api);
        assert!(
            refused.starts_with("refused 400 VALIDATION_FAILED ["),
            "{refused}"
        );
        assert_eq!(outcome::website_refusal(&website), refused, "{address}");
        assert_eq!(outcome::website_refusal(&asked), refused, "{address}, htmx");
    }
}

/// The case that sends every field fills every member of the business input, so that a member
/// added to it later cannot stay without cases.
#[tokio::test]
async fn every_member_of_the_input_has_a_field_in_the_table() {
    let world = World::new(Variant::Typical);
    let mut problems = Vec::new();
    for operation in operations() {
        if !matches!(operation.input, Input::Fields(_)) {
            continue;
        }
        let case = cases_of(&operation)
            .into_iter()
            .find(|case| case.field == EVERY_FIELD)
            .expect("a case with every field");
        for (application, outcome) in [
            ("WEBSITE", website_outcome(&world, &operation, &case).await),
            ("WEB API", web_api_outcome(&world, &operation, &case).await),
        ] {
            let mut input = outcome.of(Aspect::Operation).to_owned();
            for member in operation.left_empty {
                input = input.replace(member, "");
            }
            if input.contains(": None") || input.contains(": []") {
                problems.push(format!("{} | {application}: {input}", operation.name));
            }
        }
    }
    report(
        &problems,
        "A member of the business input is empty though every field of the table is sent: add the \
         field to the operation in tests/parity/operations.rs.",
    );
}

#[test]
fn every_route_of_both_applications_has_an_operation() {
    let website = routes::website();
    let web_api = routes::web_api();
    let operations = operations();
    let covered: BTreeSet<_> = operations
        .iter()
        .map(|operation| routes::key(operation.method, operation.route))
        .collect();
    let mut problems = Vec::new();

    assert_eq!(covered.len(), operations.len(), "one operation per route");
    for route in &covered {
        for (application, routes) in [("WEBSITE", &website), ("WEB API", &web_api)] {
            if !routes.contains(route) {
                problems.push(format!("the {application} has no route {route}"));
            }
        }
    }
    let mut one_path_only = BTreeSet::new();
    for only in ONE_PATH_ONLY {
        let (here, there) = if only.web_api {
            (&web_api, &website)
        } else {
            (&website, &web_api)
        };
        for (method, route) in only.routes {
            let route = routes::key(method, route);
            if !here.contains(&route) || there.contains(&route) {
                problems.push(format!(
                    "ONE_PATH_ONLY ({}): {route} is not a route of that application alone",
                    only.requirement
                ));
            }
            one_path_only.insert(route);
        }
    }
    for route in website.union(&web_api) {
        if covered.contains(route) || one_path_only.contains(route) {
            continue;
        }
        problems.push(if website.contains(route) && web_api.contains(route) {
            format!("{route} is offered by both applications and has no operation")
        } else {
            format!("{route} is offered by one application only and is not in ONE_PATH_ONLY")
        });
    }
    report(
        &problems,
        "Add the route to tests/parity/operations.rs: as an `Operation` when both applications \
         offer it, else in ONE_PATH_ONLY with the requirement that says so.",
    );
}

/// The routes read from the source are those the router answers: a request with a method that no
/// route takes is refused with the methods of that path in `Allow`.
#[tokio::test]
async fn the_routes_read_from_the_source_are_those_of_the_router() {
    let world = World::new(Variant::Typical);
    for (prefix, routes) in [("", routes::website()), ("/api/v1", routes::web_api())] {
        let mut methods = BTreeMap::<String, BTreeSet<String>>::new();
        for route in routes {
            methods.entry(route.path).or_default().insert(route.method);
        }
        for (path, methods) in methods {
            let app = App::bare();
            harness::script_all(&app.services, &world);
            let address = format!("{prefix}{}", path.replace("{}", "5"));
            let response = app
                .send(Req::new(Method::TRACE, &address).bearer().session())
                .await;
            let allowed: BTreeSet<String> = response
                .header("allow")
                .unwrap_or_else(|| panic!("{address}: {} without Allow", response.status))
                .split(',')
                .filter(|method| *method != "HEAD")
                .map(str::to_owned)
                .collect();
            assert_eq!(allowed, methods, "{address}: router (left), source (right)");
        }
    }
}

/// One command of the CLI and the request it sends (`parity/cli_requests.json`). The unit test
/// `cmd::parity_tests` of `planner-cli` proves that the command sends it; this file, that it is one
/// of the requests compared here.
struct CliRequest {
    /// The operation; none for a route that the WEBSITE does not have.
    operation: Option<String>,
    command: String,
    method: String,
    address: String,
    body: Option<Value>,
    /// The members of the body that the command does not offer, `why` saying why.
    left_out: Vec<String>,
}

impl CliRequest {
    /// Every row of the table.
    fn all() -> Vec<Self> {
        let rows: Vec<Value> = serde_json::from_str(include_str!("parity/cli_requests.json"))
            .expect("cli_requests.json");
        let text = |value: &Value| value.as_str().expect("a text").to_owned();
        let texts = |value: &Value| -> Vec<String> {
            value.as_array().into_iter().flatten().map(text).collect()
        };
        rows.iter()
            .map(|row| {
                assert_eq!(row["left_out"].is_null(), row["why"].is_null(), "{row}");
                Self {
                    operation: row["operation"].as_str().map(str::to_owned),
                    command: texts(&row["command"]).join(" "),
                    method: text(&row["method"]),
                    address: text(&row["address"]),
                    body: row.get("body").cloned(),
                    left_out: texts(&row["left_out"]),
                }
            })
            .collect()
    }

    /// Whether it is the WEB API request of `case`, but for the members left out.
    fn is(&self, case: &Case) -> bool {
        let parts = |address: &str| {
            let (path, query) = address.split_once('?').unwrap_or((address, ""));
            let mut query: Vec<String> = query.split('&').map(str::to_owned).collect();
            query.sort_unstable();
            (path.to_owned(), query)
        };
        let sent = &case.web_api;
        // An operation without input has no body in the table.
        let body = sent.body.as_deref().map(|body| {
            let mut body: Value = serde_json::from_str(body).expect("a JSON body");
            if let Some(members) = body.as_object_mut() {
                members.retain(|name, _| !self.left_out.contains(name));
            }
            body
        });
        sent.method == self.method
            && parts(&sent.address) == parts(&self.address)
            && body == self.body
    }
}

/// The commands of the CLI ask the WEB API for what this test compares with the WEBSITE.
#[test]
fn the_requests_of_the_cli_are_cases_of_the_table() {
    let requests = CliRequest::all();
    let mut problems = Vec::new();
    let one_path_only: BTreeSet<_> = ONE_PATH_ONLY
        .iter()
        .filter(|only| only.web_api)
        .flat_map(|only| only.routes)
        .map(|(method, route)| routes::key(method, route))
        .collect();
    for request in &requests {
        let command = &request.command;
        let Some(name) = &request.operation else {
            let route = request.address.trim_start_matches("/api/v1").split('/');
            let route: Vec<&str> = route
                .map(|part| match part {
                    "demo" => "{}",
                    id if id.parse::<u32>().is_ok() => "{}",
                    part => part,
                })
                .collect();
            if !one_path_only.contains(&routes::key(&request.method, &route.join("/"))) {
                problems.push(format!("{command}: no operation is given"));
            }
            continue;
        };
        let cases: Vec<Case> = operations()
            .iter()
            .filter(|operation| operation.name == name)
            .flat_map(cases_of)
            .collect();
        if !cases.iter().any(|case| request.is(case)) {
            problems.push(format!("{command}: its request is no case of `{name}`"));
        }
    }
    for operation in operations() {
        if !requests
            .iter()
            .any(|request| request.operation.as_deref() == Some(operation.name))
        {
            problems.push(format!("no command of the CLI for `{}`", operation.name));
        }
    }
    report(
        &problems,
        "Every operation of tests/parity/operations.rs has a command in \
         tests/parity/cli_requests.json, and its request is one of its cases.",
    );
}

/// The names tell the operations apart in `differences.rs`.
#[test]
fn operation_names_are_unique() {
    let operations: Vec<Operation> = operations();
    let names: BTreeSet<_> = operations.iter().map(|operation| operation.name).collect();
    assert_eq!(names.len(), operations.len());
}
