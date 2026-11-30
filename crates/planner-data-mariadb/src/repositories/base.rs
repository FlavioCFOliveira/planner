//! The transversal parts of the repositories, generated at build time by tpl from the committed
//! schema dumps (architecture.md Code generation CG5, CG6), one module per table:
//!
//! * `Row`, the row as read, and `Key`, its primary key (`Row::key`); `RowRef<'a>`, the row to
//!   write, and for a table with an `AUTO_INCREMENT` key `NewRef<'a>`, the same without the key
//!   (DM3). The row structs are private to this crate (LA8): each repository maps them to and
//!   from the domain types by hand.
//! * `validate` on `RowRef` / `NewRef`: the LA19 checks of the whole row ([`crate::validation`]).
//! * For a table with a repository (`.tpl/templates/_model.jinja`), its `Filter` (R2) and the
//!   capability operations its Caps allow: `get`, `exists`, `list` (keyset, R1), `get_locked`,
//!   `list_locked` (R5), `create`, `update` of the mutable columns (R6, LA27), `delete`. Each
//!   takes `tx: Option<&mut Transaction>` and a pool (LA4), or the transaction for a locking
//!   read; `create` and `update` validate before any statement (R7); driver errors are mapped
//!   by [`crate::error_map`] (LA13). Central SQL uses the `query!` family (DA3) and project SQL
//!   the runtime `query` functions on `` `planner_<project>`.`<table>` `` (DA2, DA3).
//!
//! Specific methods (R4) and the row-to-domain mapping are written by hand in each
//! `<Table>Repository`.

use planner_data::error::DataError;
use planner_domain::values::ProjectName;

/// Bases of the tables of the central database `planner`. Left out under the cfg
/// `planner_no_central_sql` of the schema tooling (build.rs).
#[cfg(not(planner_no_central_sql))]
#[allow(
    dead_code,
    reason = "used by the repositories (tasks #32–#34); `schema_version` and `schema_migrations` \
              rows exist for validation only (LA6)"
)]
pub(crate) mod central {
    include!(concat!(env!("OUT_DIR"), "/tpl/central/base.rs"));
}

/// Bases of the tables of a project database `planner_<project>`.
#[allow(
    dead_code,
    reason = "used by the repositories (tasks #34–#39); `schema_version` and `schema_migrations` \
              rows exist for validation only (LA6)"
)]
pub(crate) mod project {
    include!(concat!(env!("OUT_DIR"), "/tpl/project/base.rs"));
}

/// The qualified name of the database of `project`, `` `planner_<project>` `` (DA2). The name
/// is a validated `ProjectName` (`^[a-z][a-z0-9_]{0,49}$`), so it is safe inside backquotes.
pub(crate) fn project_database(project: &ProjectName) -> String {
    format!("`planner_{}`", project.as_str())
}

/// The `AUTO_INCREMENT` id an `INSERT` returned, in the type of its column.
///
/// # Errors
///
/// `DataError::Other` when the id does not fit the column type, which the server never
/// returns for that column.
pub(crate) fn inserted_id<T: TryFrom<u64, Error = std::num::TryFromIntError>>(
    id: u64,
) -> Result<T, DataError> {
    T::try_from(id).map_err(|e| DataError::Other(Box::new(e)))
}
