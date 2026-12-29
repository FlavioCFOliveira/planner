//! Row-to-domain helpers shared by the project repositories (LA8).
//!
//! A stored row already satisfies the schema, so a value the domain refuses on the way back
//! (an unknown `ENUM` literal, an id beyond its domain range, a text the value object refuses)
//! means the database drifted from the schema: it is reported as `DataError::Other`, never as
//! `InvalidInput`, which names a refused input (LA13, LA19).

use std::error::Error;

use planner_data::error::DataError;
use planner_data::page::{LockMode, Page};
use planner_data::query::NameSearch;
use planner_domain::time::{UtcDate, UtcDateTime, UtcDateTimeMs};
use sqlx::AssertSqlSafe;
use sqlx::mysql::MySqlRow;
use sqlx::types::time::{Date, PrimitiveDateTime};

use crate::pool::RuntimePool;

/// Runs `$query` with `$method` in the transaction `$tx` when it is `Some`, otherwise on a
/// pooled connection of `$pool` (LA4), and maps the driver error (LA13).
///
/// With `insert $table`, the statement is an `INSERT` into `$table`, whose exhausted
/// `AUTO_INCREMENT` counter maps to `IdSpaceExhausted` (D2).
macro_rules! run {
    ($query:expr, $method:ident, $tx:expr, $pool:expr) => {{
        let query = $query;
        match $tx {
            Some(tx) => query.$method(&mut **tx).await,
            None => query.$method($pool.inner()).await,
        }
        .map_err(crate::error_map::map_error)
    }};
    ($query:expr, $method:ident, $tx:expr, $pool:expr, insert $table:expr) => {{
        let query = $query;
        match $tx {
            Some(tx) => query.$method(&mut **tx).await,
            None => query.$method($pool.inner()).await,
        }
        .map_err(|error| crate::error_map::map_insert_error($table, error))
    }};
}
pub(super) use run;

/// The `DataError` of a stored value the domain cannot represent.
pub(super) fn corrupt(source: impl Error + Send + Sync + 'static) -> DataError {
    DataError::Other(Box::new(source))
}

/// The `DataError` of a stored `ENUM` (or `ENUM` pair) literal no domain variant matches.
pub(super) fn unknown_literal(table: &str, column: &str, literal: &str) -> DataError {
    DataError::Other(format!("{table}.{column}: unknown stored value '{literal}'").into())
}

/// The `DataError` of a stored row whose columns disagree, which a `CHECK` forbids.
pub(super) fn inconsistent(table: &str, detail: &str) -> DataError {
    DataError::Other(format!("{table}: inconsistent stored row: {detail}").into())
}

/// A stored `DATE` as a domain date.
pub(super) const fn date(value: Date) -> UtcDate {
    UtcDate::new(value)
}

/// A stored `DATETIME` as a domain date-time. `DATETIME` without a fraction holds whole
/// seconds (database-schema.md D6).
pub(super) fn datetime(table: &str, value: PrimitiveDateTime) -> Result<UtcDateTime, DataError> {
    UtcDateTime::from_whole_seconds(value)
        .ok_or_else(|| inconsistent(table, "DATETIME with a fractional second"))
}

/// A stored `DATETIME(3)` as a domain date-time with milliseconds (database-schema.md D30).
pub(super) fn datetime_ms(
    table: &str,
    value: PrimitiveDateTime,
) -> Result<UtcDateTimeMs, DataError> {
    UtcDateTimeMs::from_millis(value)
        .ok_or_else(|| inconsistent(table, "DATETIME(3) with a digit below the millisecond"))
}

/// The SQL suffix of a locking read in `mode` (L1).
pub(super) const fn lock_clause(mode: LockMode) -> &'static str {
    match mode {
        LockMode::Exclusive => "FOR UPDATE",
        LockMode::Shared => "LOCK IN SHARE MODE",
    }
}

/// The `LIKE` pattern of `search` (FR-VIEW-041), when it searches the names.
pub(super) fn name_pattern<I>(search: Option<&NameSearch<I>>) -> Option<String> {
    match search {
        Some(NameSearch::Name(text)) => Some(crate::like_pattern(text)),
        Some(NameSearch::Id(_) | NameSearch::Nothing) | None => None,
    }
}

/// `page` with its items converted by `entity`, the total unchanged.
pub(super) fn page<R, E>(
    page: Page<R>,
    entity: impl Fn(R) -> Result<E, DataError>,
) -> Result<Page<E>, DataError> {
    Ok(Page {
        items: page
            .items
            .into_iter()
            .map(entity)
            .collect::<Result<_, _>>()?,
        total: page.total,
    })
}

/// Ids per statement of [`rows_by_ids`], far below the 65,535 placeholders of one prepared
/// statement.
const IDS_PER_STATEMENT: usize = 1_000;

/// The rows `select` (`SELECT … FROM …`, one table, no condition) gives for `ids`, by primary
/// key: each existing row once, in ascending id. No statement for no id.
pub(super) async fn rows_by_ids<R>(
    mut tx: Option<&mut Tx<'_>>,
    pool: &RuntimePool,
    select: &str,
    mut ids: Vec<u32>,
) -> Result<Vec<R>, DataError>
where
    R: for<'r> sqlx::FromRow<'r, MySqlRow> + Send + Unpin,
{
    ids.sort_unstable();
    ids.dedup();
    let mut rows = Vec::with_capacity(ids.len());
    for chunk in ids.chunks(IDS_PER_STATEMENT) {
        let marks = vec!["?"; chunk.len()].join(", ");
        let mut query = sqlx::query_as::<_, R>(AssertSqlSafe(format!(
            "{select} WHERE `id` IN ({marks}) ORDER BY `id`"
        )));
        for id in chunk {
            query = query.bind(*id);
        }
        rows.extend(run!(query, fetch_all, tx.as_deref_mut(), pool)?);
    }
    Ok(rows)
}

/// The transaction of the backend, named through the trait so that its lifetime binds as in
/// the capability-trait declarations (a lifetime inside a projection is early-bound).
pub(super) type Tx<'c> = <crate::backend::MariaDb as planner_data::backend::IDataBackend>::Tx<'c>;
