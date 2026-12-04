//! `audit`: list the project audit log (FR-AUD-010, FR-AUD-012).

use clap::{Args, Subcommand};

use crate::client::ApiRequest;
use crate::cmd::Context;
use crate::cmd::args::{PageArgs, ProjectArg};
use crate::exit::Exit;
use crate::output::CliError;
use crate::schema::Meta;

/// `planner audit <verb>`.
#[derive(Debug, Subcommand)]
pub enum AuditCommand {
    /// List the project's audit log entries by id (a page).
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
    codes: &[],
}];

/// Runs an `audit` command.
pub fn run(command: AuditCommand, ctx: &Context) -> Result<Exit, CliError> {
    let request = match command {
        AuditCommand::List(a) => {
            a.page
                .apply(ApiRequest::get(&["projects", &a.project.project, "audit"]))
        }
    };
    ctx.call(&request)
}
