//! `schema`: prints the JSON description of every command (C3). Needs no configuration, no
//! server and no credentials, so it does not load the [`Context`](super::Context).

use crate::exit::Exit;
use crate::output::{self, CliError};

/// Prints the `planner schema` document.
pub fn run() -> Result<Exit, CliError> {
    output::print_json(&crate::schema::document())
}
