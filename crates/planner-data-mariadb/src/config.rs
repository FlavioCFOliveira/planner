//! `MariaDbConfig`: the `PLANNER_DB_*` values as plain values (LA25).
//!
//! `Container` in `planner-server` reads the configuration (operations.md Configuration) and
//! builds this type; this crate turns it into the runtime pool and the provisioning and migration
//! connections ([`crate::pool`]). No `sqlx` type appears here.

use std::fmt;
use std::num::NonZeroU32;
use std::path::PathBuf;

use crate::pool::LOCK_WAIT_TIMEOUT_S;

/// Default MariaDB port (`PLANNER_DB_PORT`).
pub const DEFAULT_PORT: u16 = 3306;

/// Default pool maximum (`PLANNER_DB_POOL_MAX`, architecture.md DA5).
pub const DEFAULT_POOL_MAX: NonZeroU32 = NonZeroU32::new(32).expect("32 is not zero");

/// TLS mode of the connections to MariaDB (`PLANNER_DB_SSL_MODE`, architecture.md DA9).
///
/// The variants are sqlx's modes, held by this crate so that no `sqlx` type crosses the
/// data-layer boundary (LA25).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SslMode {
    /// `disabled`: no TLS. The default (DA9).
    #[default]
    Disabled,
    /// `preferred`: TLS when the server offers it.
    Preferred,
    /// `required`: TLS, without certificate verification.
    Required,
    /// `verify_ca`: TLS, the server certificate verified against the CA.
    VerifyCa,
    /// `verify_identity`: TLS, the server certificate and host name verified.
    VerifyIdentity,
}

/// The credentials of one MariaDB account (database-schema.md D17).
///
/// `Debug` never prints the password.
#[derive(Clone, PartialEq, Eq)]
pub struct DbAccount {
    /// Account user name.
    pub user: String,
    /// Account password (secret).
    pub password: String,
}

impl fmt::Debug for DbAccount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DbAccount")
            .field("user", &self.user)
            .field("password", &"<redacted>")
            .finish()
    }
}

/// The configurable database values of operations.md Configuration (`PLANNER_DB_*`), as plain
/// values (LA25), and one that no operator sets, the lock wait timeout.
///
/// The other fixed values (acquire timeout DA7, statement cache DA6) are constants of
/// [`crate::pool`], not configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MariaDbConfig {
    /// MariaDB host (`PLANNER_DB_HOST`).
    pub host: String,
    /// MariaDB port (`PLANNER_DB_PORT`, default [`DEFAULT_PORT`]).
    pub port: u16,
    /// Runtime account (`PLANNER_DB_RUNTIME_USER`, `PLANNER_DB_RUNTIME_PASSWORD`): the pool and
    /// the instance guard.
    pub runtime: DbAccount,
    /// Host part of the runtime account as created by the operator (`PLANNER_DB_RUNTIME_HOST`),
    /// named by the GRANT and REVOKE templates (database-schema.md Privileges, D27).
    pub runtime_host: String,
    /// Provisioning account (`PLANNER_DB_PROVISIONING_USER`, `PLANNER_DB_PROVISIONING_PASSWORD`).
    pub provisioning: DbAccount,
    /// Migration account (`PLANNER_DB_MIGRATION_USER`, `PLANNER_DB_MIGRATION_PASSWORD`).
    pub migration: DbAccount,
    /// Pool maximum (`PLANNER_DB_POOL_MAX`, default [`DEFAULT_POOL_MAX`], DA5).
    pub pool_max: NonZeroU32,
    /// TLS mode (`PLANNER_DB_SSL_MODE`, default [`SslMode::Disabled`], DA9).
    pub ssl_mode: SslMode,
    /// CA certificate file for `verify_ca` / `verify_identity` (`PLANNER_DB_SSL_CA`).
    pub ssl_ca: Option<PathBuf>,
    /// `innodb_lock_wait_timeout` of every session, in seconds (DA8). Not a setting of the server: it
    /// is always [`LOCK_WAIT_TIMEOUT_S`] there, and only a test that waits for it sets a shorter one.
    pub lock_wait_timeout_s: NonZeroU32,
}

impl MariaDbConfig {
    /// A configuration with the required values and the defaults of operations.md for the
    /// others: port [`DEFAULT_PORT`], pool maximum [`DEFAULT_POOL_MAX`], TLS disabled, no CA
    /// file, and the lock wait timeout of DA8, [`LOCK_WAIT_TIMEOUT_S`].
    #[must_use]
    pub fn new(
        host: impl Into<String>,
        runtime: DbAccount,
        runtime_host: impl Into<String>,
        provisioning: DbAccount,
        migration: DbAccount,
    ) -> Self {
        Self {
            host: host.into(),
            port: DEFAULT_PORT,
            runtime,
            runtime_host: runtime_host.into(),
            provisioning,
            migration,
            pool_max: DEFAULT_POOL_MAX,
            ssl_mode: SslMode::Disabled,
            ssl_ca: None,
            lock_wait_timeout_s: LOCK_WAIT_TIMEOUT_S,
        }
    }
}
