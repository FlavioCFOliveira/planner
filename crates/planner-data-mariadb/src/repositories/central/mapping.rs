//! Conversions shared by the central repositories: stored values to domain values (LA8), and
//! page requests and pages between domain keys and row keys (R1).

use std::error::Error;
use std::fmt;

use planner_data::error::DataError;
use planner_data::page::{Page, PageRequest};
use planner_domain::time::{UtcDateTime, UtcDateTimeMs};
use sqlx::types::time::PrimitiveDateTime;

/// A stored value that its domain type refuses.
///
/// Every value was validated when it was written (LA19), so this means schema drift or a write
/// that bypassed the repositories. It is reported as `DataError::Other`, which the business layer
/// maps to `INTERNAL` (LA22).
#[derive(Debug)]
pub(super) struct StoredValueError {
    table: &'static str,
    column: &'static str,
    source: Option<Box<dyn Error + Send + Sync>>,
}

impl fmt::Display for StoredValueError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "stored value of {}.{} is not a valid domain value",
            self.table, self.column
        )
    }
}

impl Error for StoredValueError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        self.source
            .as_deref()
            .map(|source| source as &(dyn Error + 'static))
    }
}

/// The `DataError` of a stored value of `table.column` that its domain type refuses.
pub(super) fn refused(table: &'static str, column: &'static str) -> DataError {
    DataError::Other(Box::new(StoredValueError {
        table,
        column,
        source: None,
    }))
}

/// The domain value a fallible constructor built from a stored value of `table.column`.
pub(super) fn stored<T, E>(
    table: &'static str,
    column: &'static str,
    result: Result<T, E>,
) -> Result<T, DataError>
where
    E: Error + Send + Sync + 'static,
{
    result.map_err(|error| {
        DataError::Other(Box::new(StoredValueError {
            table,
            column,
            source: Some(Box::new(error)),
        }))
    })
}

/// The domain value a lookup (an `ENUM` literal) found for a stored value of `table.column`.
pub(super) fn known<T>(
    table: &'static str,
    column: &'static str,
    value: Option<T>,
) -> Result<T, DataError> {
    value.ok_or_else(|| refused(table, column))
}

/// A stored `DATETIME` of `table.column` as a UTC date-time. The connection runs with
/// `time_zone = '+00:00'` and the columns hold whole seconds (D6).
pub(super) fn datetime(
    table: &'static str,
    column: &'static str,
    value: PrimitiveDateTime,
) -> Result<UtcDateTime, DataError> {
    known(table, column, UtcDateTime::from_whole_seconds(value))
}

/// A stored `DATETIME(3)` of `table.column` as a UTC date-time with milliseconds (D30). The
/// column holds no digit below the millisecond.
pub(super) fn datetime_ms(
    table: &'static str,
    column: &'static str,
    value: PrimitiveDateTime,
) -> Result<UtcDateTimeMs, DataError> {
    known(table, column, UtcDateTimeMs::from_millis(value))
}

/// A stored boolean `TINYINT` of `table.column` (D12: `0` or `1`).
pub(super) fn flag(
    table: &'static str,
    column: &'static str,
    value: u8,
) -> Result<bool, DataError> {
    match value {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(refused(table, column)),
    }
}

/// A stored `BINARY(N)` of `table.column` as an array.
pub(super) fn bytes<const N: usize>(
    table: &'static str,
    column: &'static str,
    value: &[u8],
) -> Result<[u8; N], DataError> {
    stored(table, column, <[u8; N]>::try_from(value))
}

/// `page` with its cursor converted to a row key by `key`.
pub(super) fn request<I, K>(page: &PageRequest<I>, key: impl Fn(&I) -> K) -> PageRequest<K> {
    PageRequest {
        after: page.after.as_ref().map(key),
        limit: page.limit,
        order: page.order,
    }
}

/// A page of rows as a page of entities: each row through `item`, the `next` key through `key`.
pub(super) fn page<R, K, T, I>(
    rows: Page<R, K>,
    item: impl FnMut(R) -> Result<T, DataError>,
    key: impl FnOnce(K) -> Result<I, DataError>,
) -> Result<Page<T, I>, DataError> {
    Ok(Page {
        items: rows.items.into_iter().map(item).collect::<Result<_, _>>()?,
        next: rows.next.map(key).transpose()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use planner_data::page::Order;

    #[test]
    fn flag_accepts_only_zero_and_one() {
        assert!(matches!(flag("users", "is_admin", 0), Ok(false)));
        assert!(matches!(flag("users", "is_admin", 1), Ok(true)));
        assert!(matches!(
            flag("users", "is_admin", 2),
            Err(DataError::Other(_))
        ));
    }

    #[test]
    fn bytes_requires_the_exact_length() {
        assert!(matches!(bytes::<2>("t", "c", &[1, 2]), Ok([1, 2])));
        assert!(matches!(
            bytes::<2>("t", "c", &[1, 2, 3]),
            Err(DataError::Other(_))
        ));
    }

    #[test]
    fn page_maps_items_and_next() {
        let rows = Page {
            items: vec![1_u32, 2],
            next: Some(2_u32),
        };
        let mapped = page(rows, |r| Ok(r * 10), |k| Ok(k + 1));
        assert!(matches!(mapped, Ok(Page { ref items, next: Some(3) }) if items == &[10, 20]));
        let request = request(
            &PageRequest {
                after: Some(5_u32),
                limit: 7,
                order: Order::Desc,
            },
            |k| u64::from(*k),
        );
        assert_eq!(request.after, Some(5));
        assert_eq!(request.limit, 7);
        assert_eq!(request.order, Order::Desc);
    }
}
