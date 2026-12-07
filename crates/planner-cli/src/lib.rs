//! `planner`: the AI-agent-oriented CLI, client of the planner WEB API (`/api/v1`).
//!
//! Not layered (LA18); depends on `planner-api-types` only among planner crates.
//!
//! The crate is a library with a thin binary (`src/main.rs`), so that the local logic is unit
//! tested with `cargo test -p planner-cli --lib` and the end-to-end tests can walk the parser
//! ([`command`]). The library is not a public API: only the binary and the tests use it.

#[cfg(windows)]
#[allow(unsafe_code)]
mod acl_windows;
mod client;
mod cmd;
mod config;
pub mod exit;
mod login;
mod output;
mod schema;
mod utc;

use clap::{ColorChoice, CommandFactory, Parser};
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
                  as one JSON document. Log in once with `planner auth login`.",
    color = ColorChoice::Never
)]
struct Cli {
    #[command(subcommand)]
    command: cmd::Command,
}

/// Parses the process command line and runs the command; every failure goes through
/// `output`. Returns the exit code (cli.md, Exit codes).
#[must_use]
pub fn run() -> Exit {
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(e) => return output::emit_clap_error(&e),
    };
    cmd::run(cli.command).unwrap_or_else(|e| output::emit_error(&e))
}

/// The clap definition of the command line, the one `run` parses and `planner schema`
/// describes.
#[must_use]
pub fn command() -> clap::Command {
    Cli::command()
}
