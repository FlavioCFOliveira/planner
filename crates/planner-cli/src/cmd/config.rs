//! `config`: set-server, set-token (cli.md, Configuration and credentials). Local commands:
//! they write the configuration file and call no server.

use std::io::{self, Read};

use clap::{Args, Subcommand};
use serde_json::json;

use crate::client::check_server_url;
use crate::cmd::Context;
use crate::config::Secret;
use crate::exit::Exit;
use crate::output::{self, CliError, ErrorCode};
use crate::schema::Meta;

/// `planner config <verb>`.
#[derive(Debug, Subcommand)]
pub enum ConfigCommand {
    /// Save the server URL: https, or http on `127.0.0.1`, `::1` or `localhost`.
    SetServer(SetServerArgs),
    /// Save the token, read from stdin (never an argument), e.g. `printf %s "$T" | planner config set-token`.
    SetToken,
}

/// `config set-server`.
#[derive(Debug, Args)]
pub struct SetServerArgs {
    /// Server URL, e.g. `https://planner.example.org`.
    url: String,
}

/// The output and codes of each verb (`planner schema`).
pub const META: &[Meta] = &[
    Meta {
        verb: "set-server",
        output: "ServerUrl",
        codes: &[],
    },
    Meta {
        verb: "set-token",
        output: "{}",
        codes: &[],
    },
];

/// Runs a `config` command.
pub fn run(command: ConfigCommand, ctx: &mut Context) -> Result<Exit, CliError> {
    match command {
        ConfigCommand::SetServer(a) => {
            let url = check_server_url(&a.url)?;
            ctx.store_mut().set_server_url(url.as_str().to_owned())?;
            output::print_json(&json!({ "server_url": url.as_str() }))
        }
        ConfigCommand::SetToken => {
            let token = read_token()?;
            ctx.store_mut().set_token(&token)?;
            output::print_json(&json!({}))
        }
    }
}

/// The token from stdin, surrounding whitespace removed, registered for redaction.
///
/// Errors: stdin unreadable (exit 8, `IO_ERROR`); empty, or not printable ASCII without spaces
/// as an HTTP `Authorization` value requires (exit 2, `USAGE`).
fn read_token() -> Result<Secret, CliError> {
    let mut raw = String::new();
    io::stdin()
        .lock()
        .read_to_string(&mut raw)
        .map_err(|e| CliError::new(ErrorCode::IoError, format!("cannot read stdin: {e}")))?;
    let token = raw.trim();
    output::register_secret(token);
    if token.is_empty() {
        return Err(CliError::new(
            ErrorCode::Usage,
            "no token on stdin; pipe the token into `planner config set-token`",
        ));
    }
    if !token.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(CliError::new(
            ErrorCode::Usage,
            "the token must be printable ASCII without spaces",
        ));
    }
    Ok(Secret::new(token.to_owned()))
}
