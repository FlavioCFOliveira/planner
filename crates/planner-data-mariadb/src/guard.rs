//! `InstanceGuard`: the MariaDB implementation of `IInstanceGuard` (architecture.md A1, A10,
//! Startup sequence step 2).
//!
//! The lock is `GET_LOCK('planner.instance', 1)` on a dedicated runtime-account connection,
//! outside the pool. `GET_LOCK` needs no privilege, its names are server-wide, and the lock is
//! released when its connection terminates, normally or not [S25, S48]. The guard only reports
//! a loss; stopping the server is the Maintenance unit's reaction.

use std::time::Duration;

use planner_data::error::DataError;
use planner_data::guard::IInstanceGuard;
use sqlx::mysql::MySqlConnection;

use crate::backend::MariaDb;
use crate::config::MariaDbConfig;
use crate::error_map::map_error;
use crate::pool::open_single;

/// The server-wide name of the instance lock (architecture.md Startup sequence step 2).
pub const INSTANCE_LOCK_NAME: &str = "planner.instance";

/// Interval between two `DO 1` probes of the guard connection (architecture.md A10).
pub const PROBE_INTERVAL: Duration = Duration::from_secs(5);

/// The lock request: wait at most 1 s; 1 = acquired, 0 = timed out, NULL = error.
const GET_LOCK: &str = "SELECT GET_LOCK('planner.instance', 1)";

/// The probe of A10 [S68].
const PROBE: &str = "DO 1";

/// The instance guard: opens the guard connection with the runtime account of its
/// configuration.
#[derive(Debug, Clone)]
pub struct InstanceGuard {
    config: MariaDbConfig,
}

impl InstanceGuard {
    /// A guard that connects with the runtime account of `config` (`runtime`).
    #[must_use]
    pub fn new(config: MariaDbConfig) -> Self {
        Self { config }
    }
}

/// The held instance lock: the guard connection, kept open for the process lifetime. Dropping
/// it closes the connection, which releases the lock \[S25\].
#[derive(Debug)]
pub struct InstanceLock {
    connection: MySqlConnection,
}

impl IInstanceGuard<MariaDb> for InstanceGuard {
    type Lock = InstanceLock;

    async fn acquire(&self) -> Result<Option<InstanceLock>, DataError> {
        let mut connection = open_single(&self.config, &self.config.runtime).await?;
        let acquired: Option<i64> = sqlx::query_scalar(GET_LOCK)
            .fetch_one(&mut connection)
            .await
            .map_err(map_error)?;
        if acquired == Some(1) {
            Ok(Some(InstanceLock { connection }))
        } else {
            // 0 (timed out) or NULL: another instance holds the lock. The connection is dropped,
            // so nothing of this attempt stays on the server.
            Ok(None)
        }
    }

    /// Probes the guard connection with `DO 1` every [`PROBE_INTERVAL`] and completes with the
    /// error of the first failed probe (A10).
    ///
    /// Dropping the future between probes is harmless; dropping it during a probe may leave
    /// that probe's reply unread, which the driver drains before the next statement.
    async fn lost(&self, lock: &mut InstanceLock) -> DataError {
        loop {
            tokio::time::sleep(PROBE_INTERVAL).await;
            if let Err(error) = sqlx::raw_sql(PROBE).execute(&mut lock.connection).await {
                return map_error(error);
            }
        }
    }
}
