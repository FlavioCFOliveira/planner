//! Smoke test: the `planner` binary runs without a server (Linux, macOS and Windows).

use assert_cmd::Command;

#[test]
fn help_exits_zero() {
    Command::new(env!("CARGO_BIN_EXE_planner"))
        .arg("--help")
        .assert()
        .success();
}
