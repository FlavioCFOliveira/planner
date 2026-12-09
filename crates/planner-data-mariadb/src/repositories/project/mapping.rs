//! Row-to-domain helpers shared by the project repositories (LA8).
//!
//! A stored row already satisfies the schema, so a value the domain refuses on the way back
//! (an unknown `ENUM` literal, an id beyond its domain range, a text the value object refuses)
//! means the database drifted from the schema: it is reported as `DataError::Other`, never as
//! `InvalidInput`, which names a refused input (LA13, LA19).

use std::error::Error;

use planner_data::error::DataError;
use planner_data::page::{LockMode, Page, PageRequest};
use planner_domain::time::{UtcDate, UtcDateTime, UtcDateTimeMs};
use sqlx::types::time::{Date, PrimitiveDateTime};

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

/// `page` with its cursor converted by `key`.
pub(super) fn page_request<I, K>(page: &PageRequest<I>, key: impl Fn(&I) -> K) -> PageRequest<K> {
    PageRequest {
        after: page.after.as_ref().map(key),
        limit: page.limit,
        order: page.order,
    }
}

/// `page` with its items converted by `entity` and its cursor by `id`.
pub(super) fn page<R, K, E, I>(
    page: Page<R, K>,
    entity: impl Fn(R) -> Result<E, DataError>,
    id: impl Fn(K) -> Result<I, DataError>,
) -> Result<Page<E, I>, DataError> {
    Ok(Page {
        items: page
            .items
            .into_iter()
            .map(entity)
            .collect::<Result<_, _>>()?,
        next: page.next.map(id).transpose()?,
    })
}

/// The transaction of the backend, named through the trait so that its lifetime binds as in
/// the capability-trait declarations (a lifetime inside a projection is early-bound).
pub(super) type Tx<'c> = <crate::backend::MariaDb as planner_data::backend::IDataBackend>::Tx<'c>;
