//! `IDataBackend`: the backend trait with its associated types (LA3).

/// A storage product, named by one type per implementation crate (e.g. `MariaDb` in
/// `planner-data-mariadb`).
///
/// Repositories, the data source and the other data-layer interfaces are generic over a backend
/// (static dispatch, LA3), so the compiler checks that a repository and a transaction belong to
/// the same backend while the transaction type stays concrete in each implementation.
pub trait IDataBackend: Send + Sync + 'static {
    /// A transaction on one connection. It may span any number of repositories and both kinds of
    /// database (DA1).
    type Tx<'c>: Send;
}
