//! `device-id`: show.

use clap::Subcommand;
use serde_json::json;

use crate::cmd::Context;
use crate::exit::Exit;
use crate::output::{self, CliError};

/// `planner device-id <verb>`.
#[derive(Debug, Subcommand)]
pub enum DeviceIdCommand {
    /// Print this device's DEVICE-ID, to supply when issuing a token on the WEBSITE.
    Show,
}

/// Runs a `device-id` command: prints `{"device_id": "…"}` (FR-AUTH-009).
pub fn run(command: &DeviceIdCommand, ctx: &Context) -> Result<Exit, CliError> {
    match command {
        DeviceIdCommand::Show => {
            output::print_json(&json!({ "device_id": ctx.device_id().as_str() }))
        }
    }
}
