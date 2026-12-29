//! `IDataSource`: begins transactions, lends pooled connections and checks that the pool
//! answers.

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

    /// Begins a transaction in which every statement reads the latest committed rows: a locking
    /// read locks the rows it finds and no gap between them, and a plain read has a snapshot of
    /// its own (READ COMMITTED; data-integrity-and-concurrency.md L10).
    fn begin_read_committed(
        &self,
    ) -> impl Future<Output = Result<B::Tx<'static>, DataError>> + Send;

    /// Commits `tx` and returns its connection to the pool.
    fn commit(&self, tx: B::Tx<'static>) -> impl Future<Output = Result<(), DataError>> + Send;

    /// Rolls back `tx` and returns its connection to the pool.
    fn rollback(&self, tx: B::Tx<'static>) -> impl Future<Output = Result<(), DataError>> + Send;

    /// Runs a light statement on a pooled connection and returns the connection to the pool;
    /// a failure, including no connection within the acquire timeout, is a [`DataError`]. Used
    /// by the Maintenance unit's readiness check (layered-architecture.md P9; operations.md
    /// Observability `/ready`).
    fn ping(&self) -> impl Future<Output = Result<(), DataError>> + Send;

    /// Closes the pool: waits for the connections in use to return, then closes every
    /// connection. Every later operation of the data layer on the pool fails.
    fn close(&self) -> impl Future<Output = ()> + Send;
}
