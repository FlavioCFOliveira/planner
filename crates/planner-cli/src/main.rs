//! `planner`: the AI-agent-oriented CLI, client of the planner WEB API (`/api/v1`).
//!
//! Not layered (LA18); depends on `planner-api-types` only among planner crates.
// The internal API (client, context, output) is consumed by the WEB API command layer
// (`cmd/<noun>.rs`), written after it: the expectation fails, and is removed, once every item
// is used.
#![expect(
    dead_code,
    reason = "internal API ahead of the noun/verb command layer"
)]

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

use clap::{ColorChoice, Parser};
// Dependency edges of the crate graph (layered-architecture.md LA9), used from sprint 3 on.
use planner_api_types as _;

use crate::exit::Exit;

/// planner CLI: JSON-only client of the planner WEB API, designed for AI agents.
#[derive(Debug, Parser)]
#[command(name = "planner", version, about, color = ColorChoice::Never)]
struct Cli {
    #[command(subcommand)]
    command: cmd::Command,
}

fn main() -> ExitCode {
    run().into()
}

/// Parses the command line and runs the command; every failure goes through `output`.
fn run() -> Exit {
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(e) => return output::emit_clap_error(&e),
    };
    cmd::run(cli.command).unwrap_or_else(|e| output::emit_error(&e))
}
