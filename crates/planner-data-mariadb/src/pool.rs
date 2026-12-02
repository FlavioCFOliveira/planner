//! The runtime connection pool and the provisioning and migration connections (architecture.md
//! DA1…DA9).
//!
//! Every connection, pooled or not, runs with the same session settings: `time_zone = '+00:00'`
//! (the sqlx default, never overridden, DA4), `innodb_lock_wait_timeout = 5` (DA8) and a
//! 100-statement cache (DA6). No connection issues `USE` (DA2): every query names its database.
//! The types of this module wrap the sqlx ones so that no `sqlx` type appears in a public
//! signature (LA25).

use std::time::Duration;

use planner_data::error::DataError;
use sqlx::Connection;
use sqlx::mysql::{
    MySqlConnectOptions, MySqlConnection, MySqlPool, MySqlPoolOptions, MySqlSslMode,
};

use crate::config::{DbAccount, MariaDbConfig, SslMode};
use crate::error_map::map_error;

/// Pool acquire timeout (architecture.md DA7): past it, the request fails with
/// [`DataError::PoolExhausted`].
pub const ACQUIRE_TIMEOUT: Duration = Duration::from_secs(2);

/// The single literal of DA8, shared by [`LOCK_WAIT_TIMEOUT_S`] and the session statement.
macro_rules! lock_wait_timeout_s {
    () => {
        5
    };
}

/// `innodb_lock_wait_timeout` of every session, in seconds (architecture.md DA8,
/// database-schema.md Required server settings). Error 1205 is then retried under L4.
pub const LOCK_WAIT_TIMEOUT_S: u32 = lock_wait_timeout_s!();

/// Prepared-statement cache per connection (architecture.md DA6): the sqlx default, set
/// explicitly so that a change of that default cannot move it.
pub const STATEMENT_CACHE_CAPACITY: usize = 100;

/// The DA8 session statement, run on every new connection.
const SET_LOCK_WAIT_TIMEOUT: &str = concat!(
    "SET SESSION innodb_lock_wait_timeout = ",
    lock_wait_timeout_s!()
);

/// The runtime pool (architecture.md DA1): runtime account, serving both kinds of database, so a
/// transaction can span `planner` and `planner_<project>`.
///
/// Cloning is cheap and shares the same pool.
#[derive(Debug, Clone)]
pub struct RuntimePool {
    inner: MySqlPool,
}

impl RuntimePool {
    /// The sqlx pool, for the repositories and the data source of this crate.
    pub(crate) fn inner(&self) -> &MySqlPool {
        &self.inner
    }

    /// Begins a read-only transaction on a pooled connection, for an aggregate read with no
    /// caller transaction: its statements read one snapshot (REPEATABLE READ, the server
    /// default), so the parts of the aggregate are consistent with each other.
    ///
    /// # Errors
    ///
    /// The mapped driver error, including `PoolExhausted` (DA7).
    pub(crate) async fn begin_read_only(
        &self,
    ) -> Result<sqlx::Transaction<'static, sqlx::MySql>, DataError> {
        self.inner
            .begin_with("START TRANSACTION READ ONLY")
            .await
            .map_err(map_error)
    }

    /// Closes the pool: waits for the connections in use to return, then closes every
    /// connection.
    pub async fn close(&self) {
        self.inner.close().await;
    }
}

/// Opens the runtime pool from `config` (architecture.md DA1, DA4…DA9), with at most
/// `config.pool_max` connections, and opens its first connection to check that the server
/// answers.
///
/// # Errors
///
/// The mapped driver error when the first connection cannot be opened or its session settings
/// fail.
pub async fn open_pool(config: &MariaDbConfig) -> Result<RuntimePool, DataError> {
    let options = connect_options(config, &config.runtime);
    let inner = MySqlPoolOptions::new()
        .max_connections(config.pool_max.get())
        .acquire_timeout(ACQUIRE_TIMEOUT)
        .after_connect(|conn, _meta| Box::pin(async move { apply_session_settings(conn).await }))
        .connect_with(options)
        .await
        .map_err(map_error)?;
    Ok(RuntimePool { inner })
}

/// Builds the runtime pool from `config` as [`open_pool`] does, without opening a connection:
/// the pool opens its first connection when the first statement acquires one.
///
/// The dependency-injection container builds every repository over this pool before the
/// startup sequence runs, while no pool connection may be opened before the instance guard and
/// the central migration succeed (layered-architecture.md, Dependency-injection container,
/// Order; architecture.md, Startup sequence, step 4).
///
/// # Panics
///
/// When called outside a Tokio runtime: the pool starts its maintenance task.
#[must_use]
pub fn lazy_pool(config: &MariaDbConfig) -> RuntimePool {
    let options = connect_options(config, &config.runtime);
    let inner = MySqlPoolOptions::new()
        .max_connections(config.pool_max.get())
        .acquire_timeout(ACQUIRE_TIMEOUT)
        .after_connect(|conn, _meta| Box::pin(async move { apply_session_settings(conn).await }))
        .connect_lazy_with(options);
    RuntimePool { inner }
}

/// A short-lived connection of the migration account (architecture.md DA1), outside the pool.
#[derive(Debug)]
pub struct MigrationConnection {
    inner: MySqlConnection,
}

impl MigrationConnection {
    /// The sqlx connection, for the migrator of this crate.
    pub(crate) fn inner_mut(&mut self) -> &mut MySqlConnection {
        &mut self.inner
    }

    /// Closes the connection gracefully.
    ///
    /// # Errors
    ///
    /// The mapped driver error when the server does not acknowledge the close.
    pub async fn close(self) -> Result<(), DataError> {
        self.inner.close().await.map_err(map_error)
    }
}

/// A short-lived connection of the provisioning account (architecture.md DA1), outside the pool.
#[derive(Debug)]
pub struct ProvisioningConnection {
    inner: MySqlConnection,
}

impl ProvisioningConnection {
    /// The sqlx connection, for the provisioner of this crate.
    pub(crate) fn inner_mut(&mut self) -> &mut MySqlConnection {
        &mut self.inner
    }

    /// Closes the connection gracefully.
    ///
    /// # Errors
    ///
    /// The mapped driver error when the server does not acknowledge the close.
    pub async fn close(self) -> Result<(), DataError> {
        self.inner.close().await.map_err(map_error)
    }
}

/// Opens one migration-account connection with the session settings of the pool (DA1).
///
/// # Errors
///
/// The mapped driver error when the connection cannot be opened or its session settings fail.
pub async fn open_migration(config: &MariaDbConfig) -> Result<MigrationConnection, DataError> {
    let inner = open_single(config, &config.migration).await?;
    Ok(MigrationConnection { inner })
}

/// Opens one provisioning-account connection with the session settings of the pool (DA1).
///
/// # Errors
///
/// The mapped driver error when the connection cannot be opened or its session settings fail.
pub async fn open_provisioning(
    config: &MariaDbConfig,
) -> Result<ProvisioningConnection, DataError> {
    let inner = open_single(config, &config.provisioning).await?;
    Ok(ProvisioningConnection { inner })
}

/// Opens one connection of `account`, outside the pool, with the session settings.
pub(crate) async fn open_single(
    config: &MariaDbConfig,
    account: &DbAccount,
) -> Result<MySqlConnection, DataError> {
    let options = connect_options(config, account);
    let mut conn = MySqlConnection::connect_with(&options)
        .await
        .map_err(map_error)?;
    apply_session_settings(&mut conn).await.map_err(map_error)?;
    Ok(conn)
}

/// The connect options of `account`: address, credentials, TLS (DA9) and statement cache (DA6).
/// No default database (DA2), and `timezone` keeps the sqlx default `+00:00` (DA4).
fn connect_options(config: &MariaDbConfig, account: &DbAccount) -> MySqlConnectOptions {
    let options = MySqlConnectOptions::new()
        .host(&config.host)
        .port(config.port)
        .username(&account.user)
        .password(&account.password)
        .ssl_mode(ssl_mode(config.ssl_mode))
        .statement_cache_capacity(STATEMENT_CACHE_CAPACITY);
    match &config.ssl_ca {
        Some(ca) => options.ssl_ca(ca),
        None => options,
    }
}

/// The sqlx TLS mode of `mode`.
fn ssl_mode(mode: SslMode) -> MySqlSslMode {
    match mode {
        SslMode::Disabled => MySqlSslMode::Disabled,
        SslMode::Preferred => MySqlSslMode::Preferred,
        SslMode::Required => MySqlSslMode::Required,
        SslMode::VerifyCa => MySqlSslMode::VerifyCa,
        SslMode::VerifyIdentity => MySqlSslMode::VerifyIdentity,
    }
}

/// Runs the DA8 session statement on a new connection (text protocol, so it takes no slot of the
/// statement cache).
async fn apply_session_settings(conn: &mut MySqlConnection) -> Result<(), sqlx::Error> {
    sqlx::raw_sql(SET_LOCK_WAIT_TIMEOUT)
        .execute(&mut *conn)
        .await?;
    Ok(())
}
