//! `planner`: the AI-agent-oriented CLI, client of the planner WEB API (`/api/v1`).
//!
//! Not layered (LA18); depends on `planner-api-types` only among planner crates.

#[cfg(windows)]
#[allow(unsafe_code)]
mod acl_windows;
mod client;
mod cmd;
mod config;
mod exit;
mod output;
mod schema;

use std::process::ExitCode;

use clap::Parser;
// Dependency edges of the crate graph (layered-architecture.md LA9), used from sprint 3 on.
use planner_api_types as _;

/// planner CLI: JSON-only client of the planner WEB API, designed for AI agents.
#[derive(Debug, Parser)]
#[command(name = "planner", version, about)]
struct Cli {}

fn main() -> ExitCode {
    let _cli = Cli::parse();
    ExitCode::SUCCESS
}
