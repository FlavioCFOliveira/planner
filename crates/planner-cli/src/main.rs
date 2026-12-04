//! `planner`: the AI-agent-oriented CLI, client of the planner WEB API (`/api/v1`).
//!
//! The logic lives in the `planner_cli` library; this binary only maps its outcome to the
//! process exit code.

use std::process::ExitCode;

fn main() -> ExitCode {
    planner_cli::run().into()
}
