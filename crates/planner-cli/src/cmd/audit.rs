//! `audit`: list the project audit log (FR-AUD-010, FR-AUD-012, FR-AUD-017…021).

use clap::{Args, Subcommand};

use crate::client::ApiRequest;
use crate::cmd::Context;
use crate::cmd::args::{PageArgs, ProjectArg};
use crate::exit::Exit;
use crate::output::CliError;
use crate::schema::{Meta, Sends};

/// `planner audit <verb>`.
#[derive(Debug, Subcommand)]
pub enum AuditCommand {
    /// List the project's audit log entries by id (a page), each with its changes.
    ///
    /// Each entry carries changes: for a modify entry, one {field, before, after} per changed field (long texts: {field} only;
    /// a card's board column: {field: `board_column`, board, before, after} with column ids; a
    /// column's card order: {field: `card_order`, column}); null for create and delete, and for
    /// a modify entry recorded before changes were kept. createddt has milliseconds
    /// (FR-AUD-017…021).
    List(ListArgs),
}

/// `audit list`.
#[derive(Debug, Args)]
pub struct ListArgs {
    #[command(flatten)]
    project: ProjectArg,
    #[command(flatten)]
    page: PageArgs,
}

/// The output and codes of each verb (`planner schema`).
pub const META: &[Meta] = &[Meta {
    verb: "list",
    output: "Page<AuditEntry>",
    sends: Sends::Get,
    codes: &[],
    field_codes: &[],
}];

/// Runs an `audit` command.
pub fn run(command: AuditCommand, ctx: &Context) -> Result<Exit, CliError> {
    ctx.call(&request(command))
}

/// The request of an `audit` command.
pub(super) fn request(command: AuditCommand) -> ApiRequest {
    match command {
        AuditCommand::List(a) => {
            a.page
                .apply(ApiRequest::get(&["projects", &a.project.project, "audit"]))
        }
    }
}
