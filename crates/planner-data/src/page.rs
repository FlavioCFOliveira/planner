//! `PageRequest` and `Page`: cursor pagination (R1).

/// Lock mode of a locking read (L1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LockMode {
    /// Shared lock: `LOCK IN SHARE MODE` (S).
    Shared,
    /// Exclusive lock: `FOR UPDATE` (X).
    Exclusive,
}

/// Direction of a keyset page (web-api.md Pagination).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Order {
    /// Ascending keys; `after` returns keys greater than it.
    Asc,
    /// Descending keys; `after` returns keys lower than it.
    Desc,
}

/// A keyset page request (R1): at most `limit` items after `after`, in `order`.
///
/// `limit` = 0 is refused by the data layer (LA19). The functional bounds (default 50, maximum
/// 200) are business validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageRequest<K> {
    /// Exclusive cursor: the key of the last item of the previous page; `None` for the first page.
    pub after: Option<K>,
    /// Maximum number of items returned.
    pub limit: u16,
    /// Direction.
    pub order: Order,
}

/// One page of a keyset list (R1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page<T, K> {
    /// The items, in the requested order.
    pub items: Vec<T>,
    /// The key of the last item of a full page; `None` on a shorter page (web-api.md
    /// Pagination).
    pub next: Option<K>,
}
