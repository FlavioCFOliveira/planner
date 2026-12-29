//! `PageRequest` and `Page`: limit and offset pagination (R1).

/// Lock mode of a locking read (L1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LockMode {
    /// Shared lock: `LOCK IN SHARE MODE` (S).
    Shared,
    /// Exclusive lock: `FOR UPDATE` (X).
    Exclusive,
}

/// Direction of a list (web-api.md Pagination).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Order {
    /// Ascending keys.
    Asc,
    /// Descending keys.
    Desc,
}

/// A page request (R1): at most `limit` items after skipping `offset`, in `order`.
///
/// `limit` = 0 is refused by the data layer (LA19); every `offset` is valid. The functional
/// bounds, the default and the maximum, are business validation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageRequest {
    /// Number of items skipped from the start of the list, after its filter and in its order.
    pub offset: u64,
    /// Maximum number of items returned.
    pub limit: u16,
    /// Direction.
    pub order: Order,
}

/// One page of a list (R1). `items` and `total` come from one snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page<T> {
    /// The items, in the requested order; empty when `offset` is at or beyond `total`.
    pub items: Vec<T>,
    /// Number of items of the whole list under its filter, whatever `offset` and `limit`.
    pub total: u32,
}
