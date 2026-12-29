//! Pagination by limit and offset, the one standard form of every paged list: the page
//! parameters and the `{"items", "total", "limit", "offset"}` envelope (web-api.md W3,
//! Pagination; FR-PLT-023 to FR-PLT-026).
//!
//! The parameters are carried as the text given. Parsing them and applying their bounds
//! (`limit` 1 to 1000, default 100, or 50 for the cards of a board column; `offset` at least 0, default 0; `order` `asc` or `desc`) is
//! business validation: a refused value is `VALIDATION_FAILED` with the value as given, not a
//! deserialisation failure (LA10). An unknown parameter, `after` included, or a repeated one
//! does not deserialise, and planner-web refuses it with 400 `INVALID_REQUEST`.

use serde::{Deserialize, Serialize};

/// The page parameters of a paged list: `?limit=N&offset=N&order=asc|desc` (web-api.md W3,
/// Pagination). The reads that take the Work Item filter have open-ended keys and take
/// `limit` and `offset` as raw query pairs instead.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PageQuery {
    /// The greatest number of items to return, as given; absent means the default, 100.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<String>,
    /// The number of items to skip from the start of the list, as given; absent means 0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<String>,
    /// `asc` (default) or `desc`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<String>,
}

/// One interval of a paged list: `{"items": [...], "total": n, "limit": n, "offset": n}`
/// (web-api.md Pagination; FR-PLT-025). The list has `total` / `limit` pages, rounded up; more
/// items follow while `offset` + `limit` < `total`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Page<T> {
    /// The items of the interval, in list order; empty when `offset` is at or beyond `total`.
    pub items: Vec<T>,
    /// The number of elements of the whole list, under its filter and as far as the caller may
    /// consult them, whatever the interval.
    pub total: u32,
    /// The limit applied, the default included.
    pub limit: u16,
    /// The offset applied, the default included.
    pub offset: u64,
}
