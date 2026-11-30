//! Smoke test: the `planner-server` binary runs (bootstrap, sprint 2).

use assert_cmd::Command;

#[test]
fn version_exits_zero() {
    Command::new(env!("CARGO_BIN_EXE_planner-server"))
        .arg("--version")
        .assert()
        .success();
}
