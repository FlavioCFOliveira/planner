//! Generation of `planner schema` from the clap definition (C3).
//!
//! Each noun module declares, for each of its verbs, the output shape and the problem codes
//! specific to it ([`Meta`]); the arguments come from the clap definition itself.

/// What a command declares for `planner schema` beyond its clap definition.
#[derive(Debug, Clone, Copy)]
pub struct Meta {
    /// The verb (last element of the command path).
    pub verb: &'static str,
    /// The output shape on success: a name of the schema's `shapes` table, `Page<Shape>` for
    /// `{"items": [Shape], "next": …}`, or `{}`.
    pub output: &'static str,
    /// The problem `code` values specific to this command, beyond the common ones.
    pub codes: &'static [&'static str],
}
