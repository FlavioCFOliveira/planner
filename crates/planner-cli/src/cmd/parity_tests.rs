//! The place of the CLI in the parity test (testing.md, Parity test): each command of the shared
//! table sends the WEB API request that the table gives. `planner-web/tests/parity.rs` compares the
//! same requests with those of the WEBSITE, so that a command, a form and a JSON body with the same
//! input ask the business layer for the same thing (FR-PLT-034).
//!
//! **To add a command**: add its row to `planner-web/tests/parity/cli_requests.json`.

use std::collections::BTreeSet;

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
