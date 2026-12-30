//! The transversal parts of the repositories, generated at build time by tpl from the committed
//! schema dumps (architecture.md Code generation CG5, CG6), one module per table:
//!
//! * `Row`, the row as read, and `Key`, its primary key; `RowRef<'a>`, the row to write,
//!   and for a table with an `AUTO_INCREMENT` key `NewRef<'a>`, the same without the key
//!   (DM3). The row structs are private to this crate (LA8): each repository maps them to and
//!   from the domain types by hand.
//! * `validate` on `RowRef` / `NewRef`: the LA19 checks of the whole row ([`crate::validation`]).
//! * For a table with a repository (`.tpl/templates/_model.jinja`), its `Filter` (R2) and the
//!   capability operations its Caps allow: `get`, `exists`, `list` (R1), `list_all` (R8),
//!   `get_locked`, `list_locked` (R5), `list_by_<n>` and `count_by_<n>` where the model asks for
//!   them, `create`, `update` of the mutable columns (R6, LA27), `delete`. Each takes
//!   `tx: Option<&mut Transaction>` and a pool (LA4), or the transaction for a locking read; `create` and `update` validate before any statement (R7); driver errors are mapped
//!   by [`crate::error_map`] (LA13). Central SQL uses the `query!` family (DA3) and project SQL
//!   the runtime `query` functions on `` `planner_<project>`.`<table>` `` (DA2, DA3).
//!
//! Specific methods (R4) and the row-to-domain mapping are written by hand in each
//! `<Table>Repository`.

use planner_data::error::DataError;
use planner_data::page::PageRequest;
use planner_data::query::NameSearch;
use planner_domain::values::ProjectName;

use crate::migrator::PROJECT_DATABASE_PREFIX;

/// Evaluates `$read`, an expression of type `Result<_, DataError>` in the transaction `$conn`:
/// the caller's `$tx` when it is `Some`, otherwise one read-only transaction of `$pool`, so that
/// the statements of `$read` see one snapshot (layered-architecture.md R1). For the body of a
/// function returning that type.
macro_rules! in_snapshot {
    ($tx:expr, $pool:expr, |$conn:ident| $read:expr) => {
        match $tx {
            Some($conn) => $read,
            None => {
                let mut snapshot = $pool.begin_read_only().await?;
                let $conn = &mut snapshot;
                let read = $read?;
                snapshot
                    .commit()
                    .await
                    .map_err(crate::error_map::map_error)?;
                Ok(read)
            }
        }
    };
}
pub(crate) use in_snapshot;

/// The total of a list that the interval read already gives (layered-architecture.md R1): an
/// interval of `read` items shorter than `limit` ends the list, unless it is empty beyond the
/// first position, which says only that the list is not longer than `offset`. `None` when the
/// rows must be counted.
pub(crate) fn known_total(page: &PageRequest, read: usize) -> Option<u64> {
    let ends = read < usize::from(page.limit) && (read > 0 || page.offset == 0);
    ends.then(|| {
        page.offset
            .saturating_add(u64::try_from(read).unwrap_or(u64::MAX))
    })
}

/// The number of rows of a list, as a `Page` carries it.
///
/// # Errors
///
/// `DataError::Other` beyond `u32`, which no table reaches: every id is at most `INT UNSIGNED`.
pub(crate) fn total(count: u64) -> Result<u32, DataError> {
    u32::try_from(count).map_err(|e| DataError::Other(Box::new(e)))
}

/// The `LIKE` pattern of `search` (FR-VIEW-041), when it searches a text.
pub(crate) fn name_pattern<I>(search: Option<&NameSearch<I>>) -> Option<String> {
    match search {
        Some(NameSearch::Name(text)) => Some(crate::like_pattern(text)),
        Some(NameSearch::Id(_) | NameSearch::Nothing) | None => None,
    }
}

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
    format!("`{PROJECT_DATABASE_PREFIX}{}`", project.as_str())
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

#[cfg(test)]
mod tests {
    use planner_data::page::Order;

    use super::*;

    #[test]
    fn r1_a_short_interval_gives_the_total_without_a_count() {
        let known = |offset, limit, read| {
            known_total(
                &PageRequest {
                    offset,
                    limit,
                    order: Order::Asc,
                },
                read,
            )
        };
        assert_eq!(known(0, 2, 0), Some(0));
        assert_eq!(known(0, 2, 1), Some(1));
        assert_eq!(known(4, 2, 1), Some(5));
        // A full interval, or an empty one beyond the first position, says nothing.
        assert_eq!(known(0, 2, 2), None);
        assert_eq!(known(5, 2, 0), None);
        assert_eq!(known(u64::MAX, 2, 0), None);
    }
}
