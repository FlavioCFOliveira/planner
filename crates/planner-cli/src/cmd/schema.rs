//! `schema`: prints the JSON description of every command (C3), or of one command group or
//! one command (FR-CLI-009…012). Needs no configuration, no server and no credentials, so it
//! does not load the [`Context`](super::Context).

use clap::Args;

use crate::exit::Exit;
use crate::output::{self, CliError};

/// `planner schema [<group> [<subcommand>]]`.
#[derive(Debug, Args)]
pub struct SchemaArgs {
    /// Command group to describe alone, e.g. `wi` (the first word after `planner`).
    #[arg(value_name = "GROUP")]
    pub group: Option<String>,
    /// Subcommand of GROUP to describe alone, e.g. `create` for `planner wi create`.
    #[arg(value_name = "SUBCOMMAND", requires = "group")]
    pub subcommand: Option<String>,
}

/// Prints the `planner schema` document, whole or reduced to the selected commands.
///
/// Errors: a command group, or a subcommand of it, that does not exist (exit 2, `USAGE`; the
/// `detail` lists the valid names, FR-CLI-012).
pub fn run(args: &SchemaArgs) -> Result<Exit, CliError> {
    let document = crate::schema::select(args.group.as_deref(), args.subcommand.as_deref())?;
    output::print_json(&document)
}
