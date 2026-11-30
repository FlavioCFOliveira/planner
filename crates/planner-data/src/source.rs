//! `IDataSource`: begins transactions and lends pooled connections.

use crate::backend::IDataBackend;
use crate::error::DataError;

/// The connection object the business layer uses to open transactions spanning any number of
/// repositories and both kinds of database (DA1).
///
/// Methods return `impl Future<Output = …> + Send` rather than being `async fn`, so that the
/// futures are `Send` and run on tokio's multi-threaded runtime (database-schema.md source S60).
pub trait IDataSource<B: IDataBackend>: Send + Sync {
    /// Begins a transaction on a pooled connection.
    fn begin(&self) -> impl Future<Output = Result<B::Tx<'static>, DataError>> + Send;

    /// Commits `tx` and returns its connection to the pool.
    fn commit(&self, tx: B::Tx<'static>) -> impl Future<Output = Result<(), DataError>> + Send;

    /// Rolls back `tx` and returns its connection to the pool.
    fn rollback(&self, tx: B::Tx<'static>) -> impl Future<Output = Result<(), DataError>> + Send;
}
