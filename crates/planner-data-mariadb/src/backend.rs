//! `MariaDb`: the MariaDB implementation of `IDataBackend`, and `DataSource`, its `IDataSource`
//! over the runtime pool (LA3, DA1).

use planner_data::backend::IDataBackend;
use planner_data::error::DataError;
use planner_data::source::IDataSource;
use sqlx::{MySql, Transaction};

use crate::error_map::map_error;
use crate::pool::RuntimePool;

/// The MariaDB backend (LA3). Its transaction is the sqlx MySQL transaction, the only sqlx type
/// a public signature of this crate names (LA25).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct MariaDb;

impl IDataBackend for MariaDb {
    type Tx<'c> = Transaction<'c, MySql>;
}

/// Begins, commits and rolls back transactions on the runtime pool (DA1), and pings it (P9). A transaction may span
/// any number of repositories and both kinds of database.
#[derive(Debug, Clone)]
pub struct DataSource {
    pool: RuntimePool,
}

impl DataSource {
    /// A data source over `pool`.
    #[must_use]
    pub fn new(pool: RuntimePool) -> Self {
        Self { pool }
    }
}

impl IDataSource<MariaDb> for DataSource {
    async fn begin(&self) -> Result<Transaction<'static, MySql>, DataError> {
        self.pool.inner().begin().await.map_err(map_error)
    }

    async fn begin_read_committed(&self) -> Result<Transaction<'static, MySql>, DataError> {
        // One round trip: the level is that of the next transaction only, so the connection goes
        // back to the pool with the level of the session.
        self.pool
            .inner()
            .begin_with(
                "SET TRANSACTION ISOLATION LEVEL READ COMMITTED; START TRANSACTION READ WRITE",
            )
            .await
            .map_err(map_error)
    }

    async fn commit(&self, tx: Transaction<'static, MySql>) -> Result<(), DataError> {
        tx.commit().await.map_err(map_error)
    }

    async fn rollback(&self, tx: Transaction<'static, MySql>) -> Result<(), DataError> {
        tx.rollback().await.map_err(map_error)
    }

    /// `SELECT 1` on a connection of the runtime pool, which returns to the pool when the
    /// statement completes. It names no table, so it is a runtime-checked query (DA3 applies
    /// to central-database SQL). Driver errors are mapped as for every statement:
    /// `PoolExhausted` when no connection is acquired within the timeout (DA7).
    async fn ping(&self) -> Result<(), DataError> {
        sqlx::query("SELECT 1")
            .execute(self.pool.inner())
            .await
            .map(|_| ())
            .map_err(map_error)
    }

    async fn close(&self) {
        self.pool.close().await;
    }
}
