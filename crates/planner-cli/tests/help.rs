//! Smoke test: the `planner` binary runs without a server (Linux, macOS and Windows).

use assert_cmd::Command;

#[test]
fn help_exits_zero() {
    Command::new(env!("CARGO_BIN_EXE_planner"))
        .arg("--help")
        .assert()
        .success();
}

/// cli.md C15: an unknown `wi list --kind` or `--state`, and a bulk command without `--wi`, are
/// refused before any request: one `USAGE` problem on stderr naming the value, exit 2, nothing
/// on stdout. No server URL is configured, so a request would fail differently.
#[test]
fn invalid_list_filters_and_missing_wi_are_usage_errors() {
    for (args, named) in [
        (
            &["wi", "list", "--project", "p1", "--kind", "story"][..],
            "'story'",
        ),
        (
            &["wi", "list", "--project", "p1", "--state", "done"],
            "'done'",
        ),
        (&["sprint", "assign", "--project", "p1", "4"], "--wi"),
        (&["release", "unassign", "--project", "p1", "4"], "--wi"),
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_planner"))
            .args(args)
            .env_remove("PLANNER_SERVER_URL")
            .env_remove("PLANNER_TOKEN")
            .output()
            .expect("run planner");
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert_eq!(String::from_utf8_lossy(&out.stdout), "", "{args:?}");
        let problem: serde_json::Value = serde_json::from_slice(&out.stderr)
            .unwrap_or_else(|e| panic!("{args:?}: {e}: {}", String::from_utf8_lossy(&out.stderr)));
        assert_eq!(problem["code"], "USAGE", "{args:?}");
        assert!(
            problem["detail"]
                .as_str()
                .unwrap_or_default()
                .contains(named),
            "{args:?}: {problem}"
        );
    }
}
