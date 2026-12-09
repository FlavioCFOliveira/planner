//! `ProjectProvisioner`: the MariaDB implementation of `IProjectProvisioner` (database-schema.md
//! Project creation, Privileges; data-integrity-and-concurrency.md Project provisioning and
//! deletion; LA12).
//!
//! It runs the DDL of one project database on a provisioning connection (DA1). Each operation
//! opens its own short-lived connection and closes it before returning, so no provisioning
//! connection is held between operations, or idle long enough for the server's `wait_timeout`
//! to drop it (database-schema.md Privileges: a connection is opened for each sequence and
//! closed after it). Every statement is idempotent, so a recovery may repeat any operation. The
//! sequences around it (the `projects` row, roles, audit entries, recovery) are business.

use planner_data::error::DataError;
use planner_data::migrator::SchemaTarget;
use planner_data::provisioner::IProjectProvisioner;
use planner_domain::time::UtcDateTime;
use planner_domain::values::ProjectName;
use sqlx::mysql::{MySqlConnection, MySqlDatabaseError};
use sqlx::{AssertSqlSafe, Connection as _};
use tokio::sync::Mutex;

use crate::backend::MariaDb;
use crate::catalogue::{
    PROJECT_CATALOGUE, PROJECT_SCHEMA_VERSION, REVOKE_MISSING_GRANT_ERROR, RenderContext, Step,
    create_database_statement, revoke_statements,
};
use crate::config::MariaDbConfig;
use crate::error_map::map_error;
use crate::migrator::{bookkeeping_tables, check_history_row, database_name};
use crate::pool::open_single;
use crate::validation::{self, Value};

/// The project provisioner of the provisioning account (DA1).
///
/// It holds no connection: every operation opens one, runs, and closes it. The operations are
/// serialised by an async mutex, so at most one provisioning connection is open at a time, the
/// one `max_connections` counts (database-schema.md Required server settings).
#[derive(Debug)]
pub struct ProjectProvisioner {
    config: MariaDbConfig,
    /// Serialises the operations: one provisioning connection at a time.
    serial: Mutex<()>,
}

impl ProjectProvisioner {
    /// A provisioner of the provisioning account of `config`, opening no connection. The GRANT
    /// and REVOKE statements name the runtime account of `config` (`runtime.user`,
    /// `runtime_host`; database-schema.md Privileges).
    #[must_use]
    pub fn new(config: &MariaDbConfig) -> Self {
        Self {
            config: config.clone(),
            serial: Mutex::new(()),
        }
    }

    /// Opens a provisioning connection, with the session settings of the pool.
    async fn connect(&self) -> Result<MySqlConnection, DataError> {
        open_single(&self.config, &self.config.provisioning).await
    }
}

/// Closes `conn` after an operation that returned `result`: on success the close is part of
/// the operation, and a failed close is its error; on failure the operation's error is kept and
/// the connection is dropped, which closes its socket.
async fn finish<T>(conn: MySqlConnection, result: Result<T, DataError>) -> Result<T, DataError> {
    match result {
        Ok(value) => {
            conn.close().await.map_err(map_error)?;
            Ok(value)
        }
        Err(error) => {
            drop(conn);
            Err(error)
        }
    }
}

impl IProjectProvisioner<MariaDb> for ProjectProvisioner {
    async fn create(&self, project: &ProjectName, at: UtcDateTime) -> Result<(), DataError> {
        let target = SchemaTarget::Project(project.clone());
        // The bookkeeping values are checked before the first statement (LA19), so a refusal
        // creates nothing and opens no connection.
        validation::check(
            &validation::project::SCHEMA_VERSION,
            "version",
            Value::Unsigned(PROJECT_SCHEMA_VERSION.into()),
        )?;
        validation::check(
            &validation::project::SCHEMA_VERSION,
            "applieddt",
            Value::DateTime(at.get()),
        )?;
        for migration in project_migrations() {
            check_history_row(
                &validation::project::SCHEMA_MIGRATIONS,
                migration,
                &migration.checksum_hex(),
                at,
            )?;
        }
        let context = RenderContext::new(
            &target,
            &self.config.runtime.user,
            &self.config.runtime_host,
        )
        .map_err(|error| DataError::Other(Box::new(error)))?;
        let _serial = self.serial.lock().await;
        let mut conn = self.connect().await?;
        let result = create_on(&mut conn, project, &target, &context, at).await;
        finish(conn, result).await
    }

    async fn revoke_grants(&self, project: &ProjectName) -> Result<(), DataError> {
        let statements = revoke_statements(
            project,
            &self.config.runtime.user,
            &self.config.runtime_host,
        )
        .map_err(|error| DataError::Other(Box::new(error)))?;
        let _serial = self.serial.lock().await;
        let mut conn = self.connect().await?;
        let result = revoke_on(&mut conn, &statements).await;
        finish(conn, result).await
    }

    async fn drop_database(&self, project: &ProjectName) -> Result<(), DataError> {
        let database = database_name(&SchemaTarget::Project(project.clone()));
        let _serial = self.serial.lock().await;
        let mut conn = self.connect().await?;
        let result = execute(&mut conn, &format!("DROP DATABASE IF EXISTS `{database}`")).await;
        finish(conn, result).await
    }
}

/// The project catalogue migrations up to the expected version.
fn project_migrations()
-> impl Iterator<Item = &'static crate::catalogue::CatalogueMigration> + Clone {
    PROJECT_CATALOGUE
        .iter()
        .filter(|migration| migration.number <= PROJECT_SCHEMA_VERSION)
}

/// The statements of [`IProjectProvisioner::create`] on `conn`.
async fn create_on(
    conn: &mut MySqlConnection,
    project: &ProjectName,
    target: &SchemaTarget,
    context: &RenderContext<'_>,
    at: UtcDateTime,
) -> Result<(), DataError> {
    let database = database_name(target);
    execute(conn, &create_database_statement(project)).await?;
    // Migration 1 creates every table except these two (database-schema.md Catalogue).
    for statement in bookkeeping_tables(&database) {
        execute(conn, &statement).await?;
    }

    // The schema of the expected version, built from the catalogue steps (Project creation):
    // tables, the `project_settings` row and the runtime grants.
    for migration in project_migrations() {
        for step in migration.steps {
            let statements = step
                .render(context)
                .map_err(|error| DataError::Other(Box::new(error)))?;
            match step {
                Step::Ddl { guard, .. } => {
                    let run = match guard {
                        Some(guard) => {
                            let (first, second) = guard.names();
                            let found: i64 = sqlx::query_scalar(guard.count_query())
                                .bind(&database)
                                .bind(first)
                                .bind(second)
                                .fetch_one(&mut *conn)
                                .await
                                .map_err(map_error)?;
                            found == 0
                        }
                        None => true,
                    };
                    if run {
                        execute_all(conn, &statements).await?;
                    }
                }
                Step::Grant { .. } => execute_all(conn, &statements).await?,
                Step::Revoke { .. } => revoke_on(conn, &statements).await?,
                Step::Dml { .. } => {
                    let mut tx = conn.begin().await.map_err(map_error)?;
                    execute_all(&mut tx, &statements).await?;
                    tx.commit().await.map_err(map_error)?;
                }
            }
        }
    }

    // `schema_version` at the expected version and one baseline row per migration (D21),
    // committed together. Both inserts keep an existing row, so a repeat changes nothing.
    let mut tx = conn.begin().await.map_err(map_error)?;
    sqlx::query(AssertSqlSafe(format!(
        "INSERT INTO `{database}`.`schema_version` (id, version, step, applieddt) \
         VALUES (1, ?, 0, ?) ON DUPLICATE KEY UPDATE id = id"
    )))
    .persistent(false)
    .bind(PROJECT_SCHEMA_VERSION)
    .bind(at.get())
    .execute(&mut *tx)
    .await
    .map_err(map_error)?;
    for migration in project_migrations() {
        sqlx::query(AssertSqlSafe(format!(
            "INSERT INTO `{database}`.`schema_migrations` \
             (version, name, app_version, checksum, kind, status, attempts, startdt, \
             finishdt) \
             VALUES (?, ?, ?, ?, 'baseline', 'applied', 1, ?, ?) \
             ON DUPLICATE KEY UPDATE version = version"
        )))
        .persistent(false)
        .bind(migration.number)
        .bind(migration.name)
        .bind(migration.app_version)
        .bind(migration.checksum_hex())
        .bind(at.get())
        .bind(at.get())
        .execute(&mut *tx)
        .await
        .map_err(map_error)?;
    }
    tx.commit().await.map_err(map_error)
}

/// The REVOKE `statements` of [`IProjectProvisioner::revoke_grants`] on `conn`.
async fn revoke_on(conn: &mut MySqlConnection, statements: &[String]) -> Result<(), DataError> {
    for statement in statements {
        match sqlx::raw_sql(AssertSqlSafe(statement.as_str()))
            .execute(&mut *conn)
            .await
        {
            Ok(_) => {}
            // No grant left on that table: already revoked, so revoking is idempotent.
            Err(error) if is_missing_grant(&error) => {}
            Err(error) => return Err(map_error(error)),
        }
    }
    Ok(())
}

/// Runs one statement on `conn` (text protocol: provisioning statements are not reused).
async fn execute(conn: &mut MySqlConnection, statement: &str) -> Result<(), DataError> {
    sqlx::raw_sql(AssertSqlSafe(statement))
        .execute(&mut *conn)
        .await
        .map_err(map_error)?;
    Ok(())
}

/// Runs `statements` in order on `conn`.
async fn execute_all(conn: &mut MySqlConnection, statements: &[String]) -> Result<(), DataError> {
    for statement in statements {
        execute(conn, statement).await?;
    }
    Ok(())
}

/// Whether `error` is [`REVOKE_MISSING_GRANT_ERROR`].
pub(crate) fn is_missing_grant(error: &sqlx::Error) -> bool {
    match error {
        sqlx::Error::Database(db) => db
            .try_downcast_ref::<MySqlDatabaseError>()
            .is_some_and(|mysql| mysql.number() == REVOKE_MISSING_GRANT_ERROR),
        _ => false,
    }
}
