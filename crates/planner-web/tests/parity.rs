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
    for entry in &entries {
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

/// The names tell the operations apart in `differences.rs`.
#[test]
fn operation_names_are_unique() {
    let operations: Vec<Operation> = operations();
    let names: BTreeSet<_> = operations.iter().map(|operation| operation.name).collect();
    assert_eq!(names.len(), operations.len());
}
