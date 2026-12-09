//! `device-id`: show.

use clap::Subcommand;
use serde_json::json;

use crate::cmd::Context;
use crate::exit::Exit;
use crate::output::{self, CliError};
use crate::schema::{Meta, Sends};

/// `planner device-id <verb>`.
#[derive(Debug, Subcommand)]
pub enum DeviceIdCommand {
    /// Print this device's DEVICE-ID, the one the consent page of `planner auth login` shows.
    Show,
}

/// The output and codes of each verb (`planner schema`).
pub const META: &[Meta] = &[Meta {
    verb: "show",
    output: "DeviceId",
    sends: Sends::Nothing,
    codes: &[],
    field_codes: &[],
}];

/// Runs a `device-id` command: prints `{"device_id": "…"}` (FR-AUTH-009).
pub fn run(command: &DeviceIdCommand, ctx: &Context) -> Result<Exit, CliError> {
    match command {
        DeviceIdCommand::Show => {
            output::print_json(&json!({ "device_id": ctx.device_id().as_str() }))
        }
    }
}
