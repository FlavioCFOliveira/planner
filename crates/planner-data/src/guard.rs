//! `IInstanceGuard`: single server instance per database instance (A1).

use crate::backend::IDataBackend;
use crate::error::DataError;

/// The instance lock: one server process per database instance (A1; architecture.md Startup
/// sequence step 2). It runs on a dedicated runtime-account connection, outside the pool, held
/// for the process lifetime.
pub trait IInstanceGuard<B: IDataBackend>: Send + Sync {
    /// The held lock. Dropping it closes the guard connection and releases the lock.
    type Lock: Send + 'static;

    /// Acquires the instance lock. `None` when it is not acquired, that is held by another
    /// instance (the lock request timed out or returned NULL).
    fn acquire(&self) -> impl Future<Output = Result<Option<Self::Lock>, DataError>> + Send;

    /// Completes when `lock` is lost, with the error that revealed the loss: the guard
    /// connection is probed with `DO 1` every 5 s, and an error on it means the lock is lost
    /// (A10). The Maintenance unit then stops the server.
    fn lost(&self, lock: &mut Self::Lock) -> impl Future<Output = DataError> + Send;
}
