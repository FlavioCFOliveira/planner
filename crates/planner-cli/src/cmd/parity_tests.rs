//! The place of the CLI in the parity test (testing.md, Parity test): each command of the shared
//! table sends the WEB API request that the table gives. `planner-web/tests/parity.rs` compares the
//! same requests with those of the WEBSITE, so that a command, a form and a JSON body with the same
//! input ask the business layer for the same thing (FR-PLT-034).
//!
//! **To add a command**: add its row to `planner-web/tests/parity/cli_requests.json`.

use std::collections::BTreeSet;

use reqwest::Url;
use serde_json::Value;

use super::testing::{parse, requests_of, target};

#[test]
fn every_command_sends_the_request_of_the_shared_table() {
    let rows: Vec<Value> = serde_json::from_str(include_str!(
        "../../../planner-web/tests/parity/cli_requests.json"
    ))
    .expect("cli_requests.json");
    let mut covered = BTreeSet::new();
    for row in &rows {
        let command: Vec<&str> = row["command"]
            .as_array()
            .expect("command")
            .iter()
            .map(|argument| argument.as_str().expect("a text"))
            .collect();
        let parsed = parse(&command).unwrap_or_else(|e| panic!("{command:?}: {e}"));
        let requests = requests_of(parsed);
        let [request] = requests.as_slice() else {
            panic!("{command:?}: {} requests", requests.len());
        };
        assert!(request.check_address().is_ok(), "{command:?}");
        assert_eq!(request.method().as_str(), row["method"], "{command:?}");
        assert_eq!(target(request), row["address"], "{command:?}");
        assert_eq!(request.body(), row.get("body"), "{command:?}");
        covered.insert(format!("{} {}", command[0], command[1]));
    }

    // Every command that sends an `/api/v1` request has a row.
    let sending: BTreeSet<String> = crate::schema::api_commands().into_iter().collect();
    assert_eq!(sending, covered);
}

/// Values that no rule of planner accepts everywhere: of another kind, out of range, with spaces, in
/// another case or form, with zeros before a number, and with each character that means something in an
/// address or that an address leaves out.
const ODD_VALUES: [&str; 17] = [
    "abc",
    "1.5",
    "-1",
    "+7",
    "99999999999999999999",
    " A b ",
    "DESC",
    "2026-12-07T10:11",
    "007",
    "a\tb",
    "bug\n",
    "..\n",
    "100%",
    "%2e%2e",
    "a/../b",
    "a?b=c&d",
    "a#b",
];

/// The arguments that the CLI uses itself: where it writes a file.
const LOCAL: [&str; 1] = ["--out"];

/// The option that takes JSON, which goes on as the JSON it is: a number as JSON writes it.
const JSON_OPTION: &str = "--base";

/// The JSON that `value` is.
fn as_json(value: &str) -> Value {
    serde_json::from_str(value).unwrap_or_default()
}

/// The places of the values in the arguments of `command`: after an option, or alone.
fn values_of(command: &[String]) -> Vec<usize> {
    (2..command.len())
        .filter(|&at| !command[at].starts_with("--") && !LOCAL.contains(&command[at - 1].as_str()))
        .collect()
}

/// The text of a `segment` of a path, read as a value of a query string, where a `+` is a space.
fn decoded(segment: &str) -> String {
    let segment = segment.replace('+', "%2B");
    let address =
        Url::parse(&format!("https://planner.test/?value={segment}")).expect("an address");
    let mut pairs = address.query_pairs();
    pairs.next().expect("the value").1.into_owned()
}

/// Whether `json` holds the text or the number `value`, written as it is.
fn holds(json: &Value, value: &str) -> bool {
    match json {
        Value::String(text) => text == value,
        Value::Number(number) => number.to_string() == value,
        Value::Array(values) => values.iter().any(|v| holds(v, value)),
        Value::Object(members) => members.values().any(|v| holds(v, value)),
        Value::Null | Value::Bool(_) => false,
    }
}

/// FR-PLT-034; layered-architecture.md LA18, LA36: the CLI refuses, corrects and drops no value.
/// Each option and each argument of the commands of the table is given every one of [`ODD_VALUES`],
/// once, and the request carries it as it was given. One in an address is one segment of it, so the
/// request goes nowhere else.
#[test]
fn every_value_goes_to_the_server_as_given() {
    let rows: Vec<Value> = serde_json::from_str(include_str!(
        "../../../planner-web/tests/parity/cli_requests.json"
    ))
    .expect("cli_requests.json");
    let mut problems = Vec::new();
    let mut tried = BTreeSet::new();
    for row in &rows {
        let command: Vec<String> =
            serde_json::from_value(row["command"].clone()).expect("a list of texts");
        for at in values_of(&command) {
            let before = command[at - 1].clone();
            let argument = if before.starts_with("--") {
                before.as_str()
            } else {
                "an argument"
            };
            if !tried.insert(format!("{} {} {argument}", command[0], command[1])) {
                continue;
            }
            for odd in ODD_VALUES {
                let mut command = command.clone();
                // `--option=value`: a value that starts with `-` is a value, not another option.
                if command[at - 1].starts_with("--") {
                    let option = command.remove(at - 1);
                    command[at - 1] = format!("{option}={odd}");
                } else {
                    odd.clone_into(&mut command[at]);
                }
                let arguments: Vec<&str> = command.iter().map(String::as_str).collect();
                let parsed = match parse(&arguments) {
                    Ok(parsed) => parsed,
                    Err(error) => {
                        problems.push(format!("{arguments:?} is refused: {error}"));
                        continue;
                    }
                };
                let requests = requests_of(parsed);
                let carried = requests.iter().any(|request| {
                    let address = Url::parse("https://planner.test")
                        .and_then(|base| base.join(&target(request)))
                        .expect("an address");
                    let in_path = address
                        .path_segments()
                        .into_iter()
                        .flatten()
                        .any(|segment| decoded(segment) == odd);
                    request.check_address().is_ok()
                        && (in_path
                            || address.query_pairs().any(|(_, value)| value == odd)
                            || request.body().is_some_and(|body| {
                                holds(body, odd)
                                    || argument == JSON_OPTION && body["base"] == as_json(odd)
                            }))
                });
                if !carried {
                    problems.push(format!("{arguments:?} does not send {odd:?}"));
                }
            }
        }
    }
    assert!(tried.len() > 100, "the options tried: {tried:?}");
    assert!(
        problems.is_empty(),
        "{} values changed or refused by the CLI:\n{}",
        problems.len(),
        problems.join("\n")
    );
}
