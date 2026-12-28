//! Parity of the WEBSITE and the WEB API, level 2 (#296; CLAUDE.md, Layers: MANDATORY barriers;
//! FR-PLT-034 to FR-PLT-036).
//!
//! The same request is made through the WEBSITE to one project and through the WEB API to an equal
//! one, with the real router, the real business layer and MariaDB. Both must be accepted with the
//! same rows and audit entries stored, or refused under the same rule with the same data named.
//!
//! | File | Holds |
//! |------|-------|
//! | `parity/cases.rs` | the starting state and the table of cases: **add a new one here** |
//! | `parity/differences.rs` | the differences accepted: by requirement, or to be corrected |
//! | `parity/outcome.rs` | how a request is sent, and what it did |
//! | `parity/shown.rs` | what an accepted read shows: the records, the total and each field |
//! | `parity/projects.rs` | the two projects: their rows, compared and put back after each case |
//!
//! Level 1 (`planner-web/tests/parity.rs`) has every operation and every form of each field, over
//! fake services. This level has every shared write once, and what only the business layer decides:
//! the order of the refusals, the permissions, the states and the kinds. A write that both
//! applications offer and that no case makes with success fails the test, and so does a read. Of an
//! accepted read, the value of every field that both applications show is compared.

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

#[path = "parity/cases.rs"]
mod cases;
#[path = "parity/differences.rs"]
mod differences;
#[path = "parity/outcome.rs"]
mod outcome;
#[path = "parity/projects.rs"]
mod projects;
#[path = "parity/shown.rs"]
mod shown;
// The reader of the routes of level 1: a source file, no dependency between the crates.
#[path = "../../planner-web/tests/parity/routes.rs"]
mod routes;

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use cases::{Case, cases, unassignments};
use differences::{ALLOWED, Aspect, Difference, KNOWN};
use outcome::{Application, Clients, Outcome, compare_bulk, compare_data};
use projects::Projects;
use routes::Route;

/// The two outcomes of a case.
struct Compared {
    case: Case,
    website: Outcome,
    web_api: Outcome,
}

impl Compared {
    fn differs(&self, aspect: Aspect) -> bool {
        if aspect != Aspect::Expected {
            return self.website.of(aspect) != self.web_api.of(aspect);
        }
        let results = [&self.website, &self.web_api].map(|outcome| outcome.of(aspect));
        let as_expected = results.map(|result| result.contains(self.case.expect));
        // Where the two differ, one of them gives the expected result.
        if results[0] == results[1] {
            as_expected != [true, true]
        } else {
            as_expected == [false, false]
        }
    }

    /// Whether `entry` declares a difference of this case.
    fn declared_by(&self, entry: &Difference) -> bool {
        entry.cases.contains(&self.case.name)
    }

    /// The case and both results in `aspect`.
    fn describe(&self, aspect: Aspect) -> String {
        format!(
            "{} (as {:?}) | {}{}\n    WEBSITE  {}\n          -> {}\n    WEB API  {}\n          -> {}",
            self.case.name,
            self.case.who,
            aspect.title(),
            if aspect == Aspect::Expected {
                format!(", which is not `{}`", self.case.expect)
            } else {
                String::new()
            },
            self.case.website,
            told_beside(self.website.of(aspect), self.web_api.of(aspect)),
            self.case.web_api,
            told_beside(self.web_api.of(aspect), self.website.of(aspect)),
        )
    }
}

/// `result`; of a long one, the first line and those that `other` does not have.
fn told_beside(result: &str, other: &str) -> String {
    const LONG: usize = 20;
    if result.lines().count() <= LONG {
        return result.to_owned();
    }
    let others: BTreeSet<&str> = other.lines().collect();
    let mut lines: Vec<&str> = result.lines().take(1).collect();
    lines.extend(result.lines().skip(1).filter(|line| !others.contains(line)));
    lines.join("\n")
}

/// Makes every case through both applications, each from the same starting state.
async fn compare_all(clients: &Clients, projects: &mut Projects) -> Vec<Compared> {
    let mut compared = Vec::new();
    for case in cases() {
        for (who, step, body) in &case.first {
            for application in [Application::Website, Application::WebApi] {
                clients.prepare(application, *who, step, body).await;
            }
        }
        if let Some(wiid) = case.failing {
            projects.fail_updates_of(wiid).await;
        }
        let mut website = clients.outcome(projects, Application::Website, &case).await;
        let mut web_api = clients.outcome(projects, Application::WebApi, &case).await;
        if case.failing.is_some() {
            projects.stop_failing().await;
        }
        if case.is_said_once() {
            compare_data(&mut website, &mut web_api);
        }
        compare_bulk(&mut website, &mut web_api);
        projects.put_back().await;
        compared.push(Compared {
            case,
            website,
            web_api,
        });
    }
    compared
}

/// Makes the unassignments, which only the WEB API offers; returns how many there are and what is
/// wrong with them.
async fn unassign_all(clients: &Clients, projects: &mut Projects) -> (usize, Vec<String>) {
    let cases = unassignments();
    let mut problems = Vec::new();
    for case in &cases {
        let mut outcome = clients.outcome(projects, Application::WebApi, case).await;
        outcome.tell_bulk();
        projects.put_back().await;
        let result = outcome.of(Aspect::Expected);
        if !result.contains(case.expect) {
            problems.push(format!(
                "{} | not `{}`\n    WEB API  {}\n          -> {result}",
                case.name, case.expect, case.web_api
            ));
        }
        for defect in &outcome.defects {
            problems.push(format!("{} | WEB API: {defect}", case.name));
        }
    }
    (cases.len(), problems)
}

/// What is wrong with `one` in `aspect`, given the differences declared.
fn problem(one: &Compared, aspect: Aspect, entries: &[&'static Difference]) -> Option<String> {
    let declared: Vec<_> = entries
        .iter()
        .filter(|entry| entry.aspect == aspect && one.declared_by(entry))
        .collect();
    let described = || one.describe(aspect);
    match (one.differs(aspect), declared.as_slice()) {
        (false, []) => None,
        (true, []) => Some(format!("NEW: {}", described())),
        (_, [first, second, ..]) => Some(format!(
            "DECLARED TWICE, by {} and {}: {}",
            first.id,
            second.id,
            described()
        )),
        (false, [entry]) => Some(format!(
            "{} NO LONGER DIFFERS, take this case out of its entry: {}",
            entry.id,
            described()
        )),
        (true, [entry]) => (!one.website.of(aspect).contains(entry.website)
            || !one.web_api.of(aspect).contains(entry.web_api))
        .then(|| {
            format!(
                "{} DIFFERS IN ANOTHER WAY than declared (WEBSITE `{}`, WEB API `{}`): {}",
                entry.id,
                entry.website,
                entry.web_api,
                described()
            )
        }),
    }
}

/// Whether `request`, of a case, goes to `route`.
fn goes_to(request: &cases::Request, route: &Route) -> bool {
    let address = request.address("p");
    let path = address.split('?').next().unwrap_or(&address);
    let mut segments = path.split('/');
    let mut parts = route.path.split('/');
    request.method == route.method
        && parts
            .by_ref()
            .all(|part| segments.next().is_some_and(|s| part == "{}" || part == s))
        && segments.next().is_none()
}

/// Every write that both applications offer has a case that is accepted and changes rows.
#[test]
fn every_shared_write_has_an_accepted_case() {
    let web_api = routes::web_api();
    let shared: Vec<Route> = routes::website()
        .into_iter()
        .filter(|route| route.method != "GET" && web_api.contains(route))
        .collect();
    assert!(shared.len() > 30, "the shared writes: {shared:?}");
    let cases = cases();
    let without: Vec<String> = shared
        .iter()
        .filter(|route| {
            !cases
                .iter()
                .any(|case| case.expect.ends_with(cases::CHANGES) && goes_to(&case.web_api, route))
        })
        .map(ToString::to_string)
        .collect();
    assert!(
        without.is_empty(),
        "no accepted case for:\n  {}\nAdd one with `CHANGES` to tests/parity/cases.rs.",
        without.join("\n  ")
    );
}

/// The reads that both applications offer and that no case of `compared` makes with success.
fn reads_without_a_case(compared: &[Compared]) -> Vec<String> {
    let web_api = routes::web_api();
    routes::website()
        .into_iter()
        .filter(|route| route.method == "GET" && web_api.contains(route))
        .filter(|route| {
            !compared.iter().any(|one| {
                one.case.shown.is_some()
                    && one.website.code.is_empty()
                    && one.web_api.code.is_empty()
                    && goes_to(&one.case.web_api, route)
            })
        })
        .map(|route| format!("no accepted case for {route}: add one to tests/parity/cases.rs"))
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_website_and_the_web_api_give_the_same_result_and_the_same_refusal() {
    let start = Instant::now();
    let env = rules_support::Env::start().await;
    let clients = Clients::new(&env).await;
    cases::starting_state(&clients).await;
    let mut projects = Projects::new(&env).await;
    let ready = start.elapsed();
    let first_case = Instant::now();
    let compared = compare_all(&clients, &mut projects).await;
    let (web_api_only, mut problems) = unassign_all(&clients, &mut projects).await;
    let taken = first_case.elapsed();
    projects.close().await;
    env.stop().await;

    let entries: Vec<&'static Difference> = ALLOWED.iter().chain(KNOWN).collect();
    let mut differing = BTreeMap::<&str, usize>::new();
    for one in &compared {
        problems.extend(
            Aspect::ALL
                .into_iter()
                .filter_map(|aspect| problem(one, aspect, &entries)),
        );
        problems.extend(
            [(&one.website, "WEBSITE"), (&one.web_api, "WEB API")]
                .into_iter()
                .flat_map(|(outcome, application)| {
                    outcome
                        .defects
                        .iter()
                        .map(move |defect| format!("{} | {application}: {defect}", one.case.name))
                }),
        );
        for entry in entries.iter().filter(|entry| one.declared_by(entry)) {
            *differing.entry(entry.id).or_default() += 1;
        }
    }

    problems.extend(reads_without_a_case(&compared));

    let names: BTreeSet<&str> = compared.iter().map(|one| one.case.name).collect();
    assert_eq!(names.len(), compared.len(), "each case has its own name");
    for entry in &entries {
        for name in entry.cases.iter().filter(|name| !names.contains(*name)) {
            problems.push(format!("{}: there is no case `{name}`", entry.id));
        }
    }

    println!(
        "{} cases, and {web_api_only} of the WEB API only, in {:.1} s, after {:.1} s to start; declared differences: {differing:?}",
        compared.len(),
        taken.as_secs_f32(),
        ready.as_secs_f32(),
    );
    assert!(
        problems.is_empty(),
        "{} problem(s). Both applications pass the input on as given, and the business layer \
         decides. A difference that FR-PLT-035 names goes to ALLOWED \
         (tests/parity/differences.rs).\n\n{}\n",
        problems.len(),
        problems.join("\n\n")
    );
}
