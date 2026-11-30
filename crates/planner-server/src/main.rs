//! `planner-server`: the planner server binary (presentation layer).
//!
//! Configuration is read from `PLANNER_*` environment variables (operations.md, O5); the only
//! command-line flags are `--help` and `--version`.

mod config;
mod container;
mod listener;
mod scheduler;

use std::process::ExitCode;

use clap::Parser;
// Dependency edges of the crate graph (layered-architecture.md LA9), used from sprint 3 on.
use planner_api_types as _;
use planner_business as _;
use planner_business_contracts as _;
use planner_data as _;
use planner_data_fs as _;
use planner_data_mariadb as _;
use planner_domain as _;
use planner_web as _;

/// planner server: WEB API (`/api/v1`) and WEBSITE. Configured through `PLANNER_*` environment
/// variables.
#[derive(Debug, Parser)]
#[command(name = "planner-server", version, about)]
struct Args {}

fn main() -> ExitCode {
    let _args = Args::parse();
    ExitCode::SUCCESS
}
