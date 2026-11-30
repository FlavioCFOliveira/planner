//! `ProjectProvisioner`: the MariaDB implementation of `IProjectProvisioner` (database-schema.md
//! Project creation, Privileges; data-integrity-and-concurrency.md Project provisioning and
//! deletion; LA12).
//!
//! It runs the DDL of one project database on the provisioning connection (DA1). Every statement
//! is idempotent, so a recovery may repeat any operation. The sequences around it (the
//! `projects` row, roles, audit entries, recovery) are business.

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
use crate::pool::ProvisioningConnection;
use crate::validation::{self, Value};

/// The project provisioner over one provisioning connection (DA1).
///
/// The connection is serialised by an async mutex: the trait takes `&self`.
#[derive(Debug)]
pub struct ProjectProvisioner {
    connection: Mutex<ProvisioningConnection>,
    runtime_user: String,
    runtime_host: String,
}

impl ProjectProvisioner {
    /// A provisioner on `connection`. The GRANT and REVOKE statements name the runtime account
    /// of `config` (`runtime.user`, `runtime_host`; database-schema.md Privileges).
    #[must_use]
    pub fn new(connection: ProvisioningConnection, config: &MariaDbConfig) -> Self {
        Self {
            connection: Mutex::new(connection),
            runtime_user: config.runtime.user.clone(),
            runtime_host: config.runtime_host.clone(),
        }
    }

    /// Closes the provisioning connection at the end of a sequence (database-schema.md
    /// Privileges: one connection per sequence).
    ///
    /// # Errors
    ///
    /// The mapped driver error when the server does not acknowledge the close.
    pub async fn close(self) -> Result<(), DataError> {
        self.connection.into_inner().close().await
    }
}

impl IProjectProvisioner<MariaDb> for ProjectProvisioner {
    async fn create(&self, project: &ProjectName, at: UtcDateTime) -> Result<(), DataError> {
        let target = SchemaTarget::Project(project.clone());
        let database = database_name(&target);
        let migrations = PROJECT_CATALOGUE
            .iter()
            .filter(|migration| migration.number <= PROJECT_SCHEMA_VERSION);
        // The bookkeeping values are checked before the first statement (LA19), so a refusal
        // creates nothing.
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
        for migration in migrations.clone() {
            check_history_row(
                &validation::project::SCHEMA_MIGRATIONS,
                migration,
                &migration.checksum_hex(),
                at,
            )?;
        }
        let context = RenderContext::new(&target, &self.runtime_user, &self.runtime_host)
            .map_err(|error| DataError::Other(Box::new(error)))?;
        let mut guard = self.connection.lock().await;
        let conn = guard.inner_mut();

        execute(conn, &create_database_statement(project)).await?;
        // Migration 1 creates every table except these two (database-schema.md Catalogue).
        for statement in bookkeeping_tables(&database) {
            execute(conn, &statement).await?;
        }

        // The schema of the expected version, built from the catalogue steps (Project creation):
        // tables, the `project_settings` row and the runtime grants.
        for migration in migrations.clone() {
            for step in migration.steps {
                let statements = step
                    .render(&context)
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
        for migration in migrations {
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

    async fn revoke_grants(&self, project: &ProjectName) -> Result<(), DataError> {
        let statements = revoke_statements(project, &self.runtime_user, &self.runtime_host)
            .map_err(|error| DataError::Other(Box::new(error)))?;
        let mut guard = self.connection.lock().await;
        let conn = guard.inner_mut();
        for statement in &statements {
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

    async fn drop_database(&self, project: &ProjectName) -> Result<(), DataError> {
        let database = database_name(&SchemaTarget::Project(project.clone()));
        let mut guard = self.connection.lock().await;
        execute(
            guard.inner_mut(),
            &format!("DROP DATABASE IF EXISTS `{database}`"),
        )
        .await
    }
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
fn is_missing_grant(error: &sqlx::Error) -> bool {
    match error {
        sqlx::Error::Database(db) => db
            .try_downcast_ref::<MySqlDatabaseError>()
            .is_some_and(|mysql| mysql.number() == REVOKE_MISSING_GRANT_ERROR),
        _ => false,
    }
}
