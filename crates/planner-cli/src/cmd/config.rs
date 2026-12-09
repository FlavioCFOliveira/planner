//! `config`: set-server (cli.md, Configuration and credentials). A local command: it writes
//! the configuration file and calls no server. `set-token` is removed: the CLI accepts no
//! credential entered by hand (FR-AUTH-045); `planner auth login` stores the credentials.

use clap::{Args, Subcommand};
use serde_json::json;

use crate::client::check_server_url;
use crate::cmd::Context;
use crate::exit::Exit;
use crate::output::{self, CliError};
use crate::schema::{Meta, Sends};

/// `planner config <verb>`.
#[derive(Debug, Subcommand)]
pub enum ConfigCommand {
    /// Save the server URL: https, or http on `127.0.0.1`, `::1` or `localhost`.
    #[command(after_help = private_ca!())]
    SetServer(SetServerArgs),
}

/// `config set-server`.
#[derive(Debug, Args)]
pub struct SetServerArgs {
    /// Server URL, e.g. `https://planner.example.org`.
    url: String,
}

/// The output and codes of each verb (`planner schema`).
pub const META: &[Meta] = &[Meta {
    verb: "set-server",
    output: "ServerUrl",
    sends: Sends::Nothing,
    codes: &["INSECURE_URL"],
    field_codes: &[],
}];

/// Runs a `config` command.
pub fn run(command: ConfigCommand, ctx: &mut Context) -> Result<Exit, CliError> {
    match command {
        ConfigCommand::SetServer(a) => {
            let url = check_server_url(&a.url)?;
            ctx.store_mut().set_server_url(url.as_str().to_owned())?;
            output::print_json(&json!({ "server_url": url.as_str() }))
        }
    }
}
