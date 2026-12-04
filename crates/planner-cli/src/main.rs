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

use clap::{ColorChoice, Parser};
// Dependency edges of the crate graph (layered-architecture.md LA9), used from sprint 3 on.
use planner_api_types as _;

use crate::exit::Exit;

/// planner CLI: JSON-only client of the planner WEB API, designed for AI agents.
#[derive(Debug, Parser)]
#[command(
    name = "planner",
    version,
    about,
    after_help = "Run `planner schema` for every command, argument, output shape and error code \
                  as one JSON document.",
    color = ColorChoice::Never
)]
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
