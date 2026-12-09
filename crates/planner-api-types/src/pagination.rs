//! Keyset pagination: the page parameters and the `{"items", "next"}` envelope (web-api.md W3,
//! Pagination).
//!
//! The parameters are parsed as integers and strings only. Their functional bounds (`limit`
//! default 50, maximum 200, `order` `asc` or `desc`) are business validation: a `limit` above
//! 200 is refused by the business layer with `VALIDATION_FAILED`, field `limit`, code
//! `OUT_OF_RANGE`, requirement W3, not here (LA10; layered-architecture.md R1). A value that does
//! not parse as an integer is refused by planner-web with 400 `INVALID_REQUEST`.

use serde::{Deserialize, Serialize};

/// The page parameters of a keyset list: `?after=<id>&limit=N&order=asc|desc`
/// (web-api.md W3, Pagination).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PageQuery {
    /// The id after which the page starts, exclusive; with `desc`, the page holds lower ids.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<u32>,
    /// The number of items asked for; absent means the default, 50.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
    /// `asc` (default) or `desc`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<String>,
}

/// The page parameters of the project listing: `?after=<name>&limit=N&order=asc|desc`, the
/// cursor being a project name (web-api.md Project listing). The name is passed through as
/// text; the business layer refuses one that is not a valid project name.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NamePageQuery {
    /// The project name after which the page starts, exclusive; with `desc`, the page holds
    /// the names before it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
    /// See [`PageQuery::limit`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
    /// See [`PageQuery::order`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<String>,
}

/// One keyset page: `{"items": [...], "next": <key or null>}` (web-api.md Pagination). The key
/// `N` is an id, except for the project listing, whose key is the project name (web-api.md
/// Project listing).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Page<T, N = u32> {
    /// The items of the page, in list order.
    pub items: Vec<T>,
    /// The last key of a full page; `null` on a shorter page.
    pub next: Option<N>,
}
