//! `user`: show, photo (FR-AUTH-027, FR-IDN-021, FR-IDN-027). Users are designated by their
//! user `id` (FR-IDN-026).

use std::path::PathBuf;

use clap::{Args, Subcommand};

use crate::client::ApiRequest;
use crate::cmd::Context;
use crate::exit::Exit;
use crate::output::CliError;
use crate::schema::Meta;

/// `planner user <verb>`.
#[derive(Debug, Subcommand)]
pub enum UserCommand {
    /// Show a user: id and name to display.
    Show(ShowArgs),
    /// Save a user's photo (WebP) to a file; prints its path.
    Photo(PhotoArgs),
}

/// `user show`.
#[derive(Debug, Args)]
pub struct ShowArgs {
    /// User id.
    id: u32,
}

/// `user photo`.
#[derive(Debug, Args)]
pub struct PhotoArgs {
    /// User id.
    id: u32,
    /// File to write, created or replaced; not written unless the server returns the photo.
    #[arg(long, value_name = "PATH")]
    out: PathBuf,
}

/// The output and codes of each verb (`planner schema`).
pub const META: &[Meta] = &[
    Meta {
        verb: "show",
        output: "User",
        codes: &[],
    },
    Meta {
        verb: "photo",
        output: "PhotoPath",
        codes: &[],
    },
];

/// Runs a `user` command.
pub fn run(command: UserCommand, ctx: &Context) -> Result<Exit, CliError> {
    match command {
        UserCommand::Show(a) => ctx.call(&ApiRequest::get(&["users", &a.id.to_string()])),
        UserCommand::Photo(a) => ctx.download(
            &ApiRequest::get(&["users", &a.id.to_string(), "photo"]),
            &a.out,
        ),
    }
}
