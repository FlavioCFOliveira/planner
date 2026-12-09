//! `user`: show, photo (FR-AUTH-027, FR-IDN-021, FR-IDN-027). Users are designated by their
//! user `id` (FR-IDN-026).

use std::path::PathBuf;

use clap::{Args, Subcommand};

use crate::client::ApiRequest;
use crate::cmd::Context;
use crate::cmd::designators;
use crate::exit::Exit;
use crate::output::CliError;
use crate::schema::{Meta, Sends};

/// `planner user <verb>`.
#[derive(Debug, Subcommand)]
pub enum UserCommand {
    /// Show a user: id and name to display (`planner auth status` shows your own user).
    Show(ShowArgs),
    /// Save a user's photo (WebP) to a file; prints its path.
    ///
    /// A user who has no photo is refused with the 404 `IDN_NO_PHOTO` (exit 5, FR-IDN-032) and
    /// no file is written; a user who does not exist is `NOT_FOUND`.
    Photo(PhotoArgs),
}

/// The help of the positional user of `user show`, named `user` like the option `--user` of
/// the membership verbs (cli.md, Usage failures).
const SHOW_USER_HELP: &str = "User id (digits only; an e-mail address is not accepted here, \
                              FR-IDN-026). Positional: `planner user show 35`, not `--user 35`.";

/// The help of the positional user of `user photo`, with its own example.
const PHOTO_USER_HELP: &str = "User id (digits only; an e-mail address is not accepted here, \
                               FR-IDN-026). Positional: `planner user photo 35 --out \
                               photo.webp`, not `--user 35`.";

/// `user show`.
#[derive(Debug, Args)]
pub struct ShowArgs {
    #[arg(value_name = "USER", value_parser = designators::user_id, help = SHOW_USER_HELP)]
    user: u32,
}

/// `user photo`.
#[derive(Debug, Args)]
pub struct PhotoArgs {
    #[arg(value_name = "USER", value_parser = designators::user_id, help = PHOTO_USER_HELP)]
    user: u32,
    /// File to write, created or replaced; not written unless the server returns the photo.
    #[arg(long, value_name = "PATH")]
    out: PathBuf,
}

/// The output and codes of each verb (`planner schema`).
pub const META: &[Meta] = &[
    Meta {
        verb: "show",
        output: "User",
        sends: Sends::Get,
        codes: &["NOT_FOUND"],
        field_codes: &[],
    },
    Meta {
        verb: "photo",
        output: "PhotoPath",
        sends: Sends::Get,
        codes: &["NOT_FOUND", "IDN_NO_PHOTO"],
        field_codes: &[],
    },
];

/// Runs a `user` command.
pub fn run(command: UserCommand, ctx: &Context) -> Result<Exit, CliError> {
    match command {
        UserCommand::Show(a) => ctx.call(&show_request(a.user)),
        UserCommand::Photo(a) => ctx.download(&photo_request(a.user), &a.out),
    }
}

/// `GET /users/{user}`.
fn show_request(user: u32) -> ApiRequest {
    ApiRequest::get(&["users", &user.to_string()])
}

/// `GET /users/{user}/photo`.
fn photo_request(user: u32) -> ApiRequest {
    ApiRequest::get(&["users", &user.to_string(), "photo"])
}

/// The request of a `user` command.
#[cfg(test)]
pub(super) fn request(command: UserCommand) -> ApiRequest {
    match command {
        UserCommand::Show(a) => show_request(a.user),
        UserCommand::Photo(a) => photo_request(a.user),
    }
}
