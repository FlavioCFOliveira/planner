//! `SchemaMigrator`: the MariaDB implementation of `ISchemaMigrator` (database-schema.md Schema
//! versioning; D15, D16, D20, D21, D22, D26, D27; LA12).
//!
//! The migrator inspects a database, bootstraps the central database and runs single catalogue
//! steps with their `schema_version` and `schema_migrations` writes. It decides no order, refuses
//! nothing and logs nothing: the Maintenance unit orders the calls, stops on the first failure and
//! writes the migration log (layered-architecture.md Placement: "data executes, Maintenance unit
//! orders the steps").
//!
//! Every statement here is runtime-checked (`sqlx::query`, `sqlx::raw_sql`), not a `query!` macro
//! (DA3): the same statements serve `planner` and every `planner_<project>`, whose name is chosen
//! at runtime, and the migrator is what creates the schema the offline query cache is prepared
//! against.

use std::error::Error;
use std::fmt;

use planner_data::error::DataError;
use planner_data::migrator::{
    CatalogueDescription, CatalogueKind, ISchemaMigrator, MigrationChecksum, MigrationDescription,
    MigrationHistoryRow, MigrationKind, MigrationStatus, MigrationStepError, SchemaState,
    SchemaTarget, StepKind, StepUndone, VersionedSchema,
};
use planner_domain::time::UtcDateTime;
use sqlx::mysql::{MySqlConnection, MySqlDatabaseError};
use sqlx::types::time::PrimitiveDateTime;
use sqlx::{AssertSqlSafe, Connection as _};
use tokio::sync::Mutex;

use crate::backend::MariaDb;
use crate::catalogue::{
    CENTRAL_CATALOGUE, CENTRAL_SCHEMA_VERSION, CatalogueMigration, PROJECT_CATALOGUE,
    PROJECT_SCHEMA_VERSION, RenderContext, Step,
};
use crate::config::MariaDbConfig;
use crate::error_map::map_error;
use crate::pool::{MigrationConnection, open_migration};
use crate::provisioner::is_missing_grant;
use crate::validation::{self, LengthUnit, TableRules, Value};

/// Name of the version table (D15).
const SCHEMA_VERSION_TABLE: &str = "schema_version";
/// Name of the history table (D21).
const SCHEMA_MIGRATIONS_TABLE: &str = "schema_migrations";

/// The schema migrator over one migration connection (DA1).
///
/// The connection is opened lazily, by the first operation that issues a statement, never at
/// construction: the Maintenance unit's first call comes at startup step 3, after the instance
/// guard of step 2, so an instance the guard refuses opens no migration connection
/// (architecture.md, Startup sequence). A failed open leaves the migrator unopened, and the next
/// operation tries again.
///
/// The connection is serialised by an async mutex: the trait takes `&self`, and the Maintenance
/// unit calls the operations one after the other. [`ISchemaMigrator::close`] takes it out and
/// closes it (architecture.md, Startup sequence, step 6); every later operation fails. A close
/// before any operation opens nothing and succeeds.
///
/// `run_step` on a migration or step that is not in the catalogue of the target issues no
/// statement and returns a [`MigrationStepError`] with an empty `statement`, no driver code and
/// no `step_kind` (a step that does not exist has no kind; the message says so).
#[derive(Debug)]
pub struct SchemaMigrator {
    connection: Mutex<Slot>,
    /// The migration account to connect as; its runtime account is named by the GRANT
    /// templates (`runtime.user`, `runtime_host`; D27).
    config: MariaDbConfig,
    central: CatalogueDescription,
    project: CatalogueDescription,
}

/// The state of the migration connection of a [`SchemaMigrator`].
#[derive(Debug)]
enum Slot {
    /// No operation has issued a statement yet: no connection is open.
    Unopened,
    /// The migration connection, open.
    Open(MigrationConnection),
    /// [`ISchemaMigrator::close`] ran: every later operation fails.
    Closed,
}

impl SchemaMigrator {
    /// A migrator of the migration account of `config`, opening no connection: the first
    /// operation that issues a statement opens it. The GRANT templates name the runtime account
    /// of `config` (`runtime.user`, `runtime_host`; D27).
    #[must_use]
    pub fn new(config: &MariaDbConfig) -> Self {
        Self {
            connection: Mutex::new(Slot::Unopened),
            config: config.clone(),
            central: describe(CENTRAL_CATALOGUE, CENTRAL_SCHEMA_VERSION),
            project: describe(PROJECT_CATALOGUE, PROJECT_SCHEMA_VERSION),
        }
    }
}

impl ISchemaMigrator<MariaDb> for SchemaMigrator {
    async fn inspect(&self, target: &SchemaTarget) -> Result<SchemaState, DataError> {
        let database = database_name(target);
        let mut guard = self.connection.lock().await;
        let conn = open(&mut guard, &self.config).await?;

        let exists: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM information_schema.SCHEMATA WHERE SCHEMA_NAME = ?",
        )
        .bind(&database)
        .fetch_one(&mut *conn)
        .await
        .map_err(map_error)?;
        if exists == 0 {
            return Ok(SchemaState::Absent);
        }

        let tables: Vec<String> = sqlx::query_scalar(
            "SELECT TABLE_NAME FROM information_schema.TABLES WHERE TABLE_SCHEMA = ?",
        )
        .bind(&database)
        .fetch_all(&mut *conn)
        .await
        .map_err(map_error)?;
        if tables.is_empty() {
            return Ok(SchemaState::Empty);
        }
        let has = |name: &str| tables.iter().any(|table| table == name);

        if has(SCHEMA_VERSION_TABLE) {
            let row: Option<(u16, u16, PrimitiveDateTime)> =
                sqlx::query_as(AssertSqlSafe(format!(
                    "SELECT version, step, applieddt FROM `{database}`.`schema_version` \
                     WHERE id = 1"
                )))
                .persistent(false)
                .fetch_optional(&mut *conn)
                .await
                .map_err(map_error)?;
            if let Some((version, step, applieddt)) = row {
                let history = if has(SCHEMA_MIGRATIONS_TABLE) {
                    read_history(conn, &database).await?
                } else {
                    Vec::new()
                };
                return Ok(SchemaState::Versioned(VersionedSchema {
                    version,
                    step,
                    applieddt: utc(applieddt, &database, "schema_version.applieddt")?,
                    history,
                }));
            }
        }

        let only_bookkeeping = tables
            .iter()
            .all(|table| table == SCHEMA_VERSION_TABLE || table == SCHEMA_MIGRATIONS_TABLE);
        Ok(if only_bookkeeping {
            SchemaState::BootstrapInProgress
        } else {
            SchemaState::Unversioned
        })
    }

    async fn bootstrap(&self, at: UtcDateTime) -> Result<(), DataError> {
        let database = database_name(&SchemaTarget::Central);
        let mut guard = self.connection.lock().await;
        let conn = open(&mut guard, &self.config).await?;
        // D26 order: both tables first, the row last, so "tables without a row" always means a
        // bootstrap in progress.
        for statement in bookkeeping_tables(&database) {
            sqlx::raw_sql(AssertSqlSafe(statement))
                .execute(&mut *conn)
                .await
                .map_err(map_error)?;
        }
        sqlx::query(AssertSqlSafe(format!(
            "INSERT INTO `{database}`.`schema_version` (id, version, step, applieddt) \
             VALUES (1, 0, 0, ?) ON DUPLICATE KEY UPDATE id = id"
        )))
        .persistent(false)
        .bind(at.get())
        .execute(&mut *conn)
        .await
        .map_err(map_error)?;
        Ok(())
    }

    fn database_name(&self, target: &SchemaTarget) -> String {
        database_name(target)
    }

    fn catalogue(&self, kind: CatalogueKind) -> &CatalogueDescription {
        match kind {
            CatalogueKind::Central => &self.central,
            CatalogueKind::Project => &self.project,
        }
    }

    async fn start_migration(
        &self,
        target: &SchemaTarget,
        migration: u16,
        at: UtcDateTime,
    ) -> Result<(), DataError> {
        let database = database_name(target);
        let entry = find_migration(target, migration).ok_or_else(|| unknown(target, migration))?;
        let checksum = entry.checksum_hex();
        check_history_row(history_rules(target), entry, &checksum, at)?;
        let mut guard = self.connection.lock().await;
        let mut tx = open(&mut guard, &self.config)
            .await?
            .begin()
            .await
            .map_err(map_error)?;
        sqlx::query(AssertSqlSafe(format!(
            "INSERT INTO `{database}`.`schema_migrations` \
             (version, name, app_version, checksum, kind, status, attempts, startdt) \
             VALUES (?, ?, ?, ?, 'migration', 'running', 1, ?) \
             ON DUPLICATE KEY UPDATE attempts = attempts + 1, status = 'running', \
             startdt = VALUES(startdt)"
        )))
        .persistent(false)
        .bind(entry.number)
        .bind(entry.name)
        .bind(entry.app_version)
        .bind(checksum)
        .bind(at.get())
        .execute(&mut *tx)
        .await
        .map_err(map_error)?;
        tx.commit().await.map_err(map_error)
    }

    async fn run_step(
        &self,
        target: &SchemaTarget,
        migration: u16,
        step: u16,
        at: UtcDateTime,
    ) -> Result<(), MigrationStepError> {
        // A step the catalogue does not declare is a defect of the caller, reported as a step
        // error rather than a panic; it has no kind and no statement.
        let undeclared = |message: String| {
            StepAt {
                target,
                migration,
                step,
                kind: None,
            }
            .error(String::new(), None, message)
        };
        let entry = find_migration(target, migration).ok_or_else(|| {
            undeclared(format!(
                "migration {migration} is not in the catalogue of {}",
                database_name(target)
            ))
        })?;
        let definition = entry.steps.get(usize::from(step)).ok_or_else(|| {
            undeclared(format!(
                "migration {migration} of {} has no step {step} (it has {})",
                database_name(target),
                entry.steps.len()
            ))
        })?;
        let at_step = StepAt {
            target,
            migration,
            step,
            kind: Some(definition.kind()),
        };
        let statements =
            RenderContext::new(target, &self.config.runtime.user, &self.config.runtime_host)
                .and_then(|context| definition.render(&context))
                .map_err(|error| {
                    at_step.error(definition.templates().join(";\n"), None, error.to_string())
                })?;

        let database = database_name(target);
        let mut guard = self.connection.lock().await;
        let conn = open(&mut guard, &self.config)
            .await
            .map_err(|error| at_step.error(String::new(), None, error.to_string()))?;
        match definition {
            Step::Ddl {
                guard: ddl_guard, ..
            } => {
                let run = match ddl_guard {
                    Some(ddl_guard) => {
                        let (first, second) = ddl_guard.names();
                        let found: i64 = sqlx::query_scalar(ddl_guard.count_query())
                            .bind(&database)
                            .bind(first)
                            .bind(second)
                            .fetch_one(&mut *conn)
                            .await
                            .map_err(|error| {
                                at_step.driver_error(ddl_guard.count_query(), &error)
                            })?;
                        found == 0
                    }
                    None => true,
                };
                if run {
                    execute_all(conn, &statements, &at_step).await?;
                }
                advance_step(conn, &database, &at_step, at).await
            }
            Step::Grant { .. } => {
                // A GRANT commits implicitly and is idempotent ([S13], D19): it runs before the
                // counter transaction, like an atomic DDL statement.
                execute_all(conn, &statements, &at_step).await?;
                advance_step(conn, &database, &at_step, at).await
            }
            Step::Revoke { .. } => {
                // Like a GRANT, it commits implicitly and runs before the counter update.
                execute_revokes(conn, &statements, &at_step).await?;
                advance_step(conn, &database, &at_step, at).await
            }
            Step::Dml { .. } => {
                // D20: the data statements and the counter commit together or not at all.
                let mut tx = conn
                    .begin()
                    .await
                    .map_err(|error| at_step.driver_error("BEGIN", &error))?;
                let result = async {
                    execute_all(&mut tx, &statements, &at_step).await?;
                    advance_step(&mut tx, &database, &at_step, at).await
                }
                .await;
                match result {
                    Ok(()) => tx
                        .commit()
                        .await
                        .map_err(|error| at_step.driver_error("COMMIT", &error)),
                    Err(step_error) => {
                        // The step error is what the caller reports; a failed rollback leaves
                        // nothing committed either, since the transaction never commits.
                        let _ = tx.rollback().await;
                        Err(step_error)
                    }
                }
            }
        }
    }

    async fn complete_migration(
        &self,
        target: &SchemaTarget,
        migration: u16,
        at: UtcDateTime,
    ) -> Result<(), DataError> {
        let database = database_name(target);
        let entry = find_migration(target, migration).ok_or_else(|| unknown(target, migration))?;
        let steps = step_count(entry);
        let mut guard = self.connection.lock().await;
        let mut tx = open(&mut guard, &self.config)
            .await?
            .begin()
            .await
            .map_err(map_error)?;
        let version = sqlx::query(AssertSqlSafe(format!(
            "UPDATE `{database}`.`schema_version` \
             SET version = version + 1, step = 0, applieddt = ? \
             WHERE id = 1 AND version = ? AND step = ?"
        )))
        .persistent(false)
        .bind(at.get())
        .bind(migration - 1)
        .bind(steps)
        .execute(&mut *tx)
        .await
        .map_err(map_error)?;
        if version.rows_affected() != 1 {
            return Err(DataError::Other(Box::new(StateMismatch {
                database,
                expected: format!("schema_version at version {} step {steps}", migration - 1),
            })));
        }
        let history = sqlx::query(AssertSqlSafe(format!(
            "UPDATE `{database}`.`schema_migrations` SET status = 'applied', finishdt = ? \
             WHERE version = ?"
        )))
        .persistent(false)
        .bind(at.get())
        .bind(migration)
        .execute(&mut *tx)
        .await
        .map_err(map_error)?;
        if history.rows_affected() != 1 {
            return Err(DataError::Other(Box::new(StateMismatch {
                database,
                expected: format!("a schema_migrations row for migration {migration}"),
            })));
        }
        tx.commit().await.map_err(map_error)
    }

    async fn record_failure(
        &self,
        target: &SchemaTarget,
        migration: u16,
        summary: &str,
    ) -> Result<(), DataError> {
        let database = database_name(target);
        let rules = history_rules(target);
        let summary = fitting(rules, "last_error", summary);
        validation::check(rules, "version", Value::Unsigned(migration.into()))?;
        validation::check(rules, "last_error", Value::Text(summary))?;
        let mut guard = self.connection.lock().await;
        // D21: a new transaction, after run_step rolled back its own.
        let mut tx = open(&mut guard, &self.config)
            .await?
            .begin()
            .await
            .map_err(map_error)?;
        let result = sqlx::query(AssertSqlSafe(format!(
            "UPDATE `{database}`.`schema_migrations` SET status = 'failed', last_error = ? \
             WHERE version = ?"
        )))
        .persistent(false)
        .bind(summary)
        .bind(migration)
        .execute(&mut *tx)
        .await
        .map_err(map_error)?;
        if result.rows_affected() == 0 {
            return Err(DataError::NotFound);
        }
        tx.commit().await.map_err(map_error)
    }

    async fn close(&self) -> Result<(), DataError> {
        // Taken out first: the migrator is closed even when the server does not acknowledge
        // the close, and dropping the connection releases it.
        // A close before any operation opens nothing.
        let slot = std::mem::replace(&mut *self.connection.lock().await, Slot::Closed);
        match slot {
            Slot::Open(connection) => connection.close().await,
            Slot::Unopened | Slot::Closed => Ok(()),
        }
    }
}

/// The open migration connection in `slot`, opened on `config` when no operation has opened it
/// yet; the error of a closed migrator, or the mapped driver error of a failed open (the slot
/// then stays unopened).
async fn open<'slot>(
    slot: &'slot mut Slot,
    config: &MariaDbConfig,
) -> Result<&'slot mut MySqlConnection, DataError> {
    if matches!(slot, Slot::Unopened) {
        *slot = Slot::Open(open_migration(config).await?);
    }
    match slot {
        Slot::Open(connection) => Ok(connection.inner_mut()),
        // `Unopened` was replaced above; only `Closed` reaches this arm.
        Slot::Unopened | Slot::Closed => Err(DataError::Other(Box::new(ConnectionClosed))),
    }
}

/// `text` cut on a character boundary to the bytes that `column` of `rules` holds
/// (database-schema.md D21).
fn fitting<'a>(rules: &'static TableRules, column: &str, text: &'a str) -> &'a str {
    match rules.column(column).and_then(|rule| rule.ty.max_length()) {
        Some((max, LengthUnit::Bytes)) => &text[..text.floor_char_boundary(max as usize)],
        _ => text,
    }
}

/// What a failed step of `kind` leaves behind (database-schema.md, Step kinds; D20): MariaDB
/// runs each DDL statement of the catalogue atomically and commits a GRANT or REVOKE at once.
const fn undone(kind: StepKind) -> StepUndone {
    match kind {
        StepKind::Dml => StepUndone::RolledBack,
        StepKind::Ddl => StepUndone::StatementReversed,
        StepKind::Grant | StepKind::Revoke => StepUndone::NotTransactional,
    }
}

/// What precedes the name of a project in the name of its database (DA2). The catalogue templates
/// carry the same name with a placeholder.
pub(crate) const PROJECT_DATABASE_PREFIX: &str = "planner_";

/// The database name of `target`: `planner` or `planner_<project>` (DA2). A project name is a
/// validated `ProjectName`, `[a-z][a-z0-9_]{0,49}`, so it is safe inside backquotes.
pub(crate) fn database_name(target: &SchemaTarget) -> String {
    match target {
        SchemaTarget::Central => "planner".to_owned(),
        SchemaTarget::Project(project) => format!("{PROJECT_DATABASE_PREFIX}{}", project.as_str()),
    }
}

/// `CREATE TABLE IF NOT EXISTS` of `schema_version` and `schema_migrations` in `database`, in
/// this order (database-schema.md Central database `planner`; D15, D21, D26). Shared by the
/// bootstrap and by project provisioning, since migration 1 does not create these tables.
pub(crate) fn bookkeeping_tables(database: &str) -> [String; 2] {
    [
        format!(
            "CREATE TABLE IF NOT EXISTS `{database}`.`schema_version` (
  id        TINYINT UNSIGNED  NOT NULL PRIMARY KEY,
  version   SMALLINT UNSIGNED NOT NULL,
  step      SMALLINT UNSIGNED NOT NULL DEFAULT 0,
  applieddt DATETIME          NOT NULL,
  CONSTRAINT ck_schema_version_single CHECK (id = 1)
) ENGINE=InnoDB"
        ),
        format!(
            "CREATE TABLE IF NOT EXISTS `{database}`.`schema_migrations` (
  version     SMALLINT UNSIGNED NOT NULL PRIMARY KEY,
  name        VARCHAR(100)      NOT NULL,
  app_version VARCHAR(32)       NOT NULL,
  checksum    CHAR(64)          NOT NULL,
  kind        ENUM('migration','baseline') NOT NULL,
  status      ENUM('running','applied','failed') NOT NULL,
  attempts    SMALLINT UNSIGNED NOT NULL DEFAULT 1,
  startdt     DATETIME          NOT NULL,
  finishdt    DATETIME          NULL,
  last_error  TEXT              NULL
) ENGINE=InnoDB"
        ),
    ]
}

/// The generated rules of `schema_migrations` in `target`'s database (LA19, CG6).
fn history_rules(target: &SchemaTarget) -> &'static TableRules {
    match target {
        SchemaTarget::Central => &validation::central::SCHEMA_MIGRATIONS,
        SchemaTarget::Project(_) => &validation::project::SCHEMA_MIGRATIONS,
    }
}

/// Checks the values of a `schema_migrations` row for `migration`, before any statement (LA19):
/// `version`, `name` (`VARCHAR(100)`), `app_version` (`VARCHAR(32)`), `checksum` (`CHAR(64)`)
/// and `startdt`. Shared with the baseline rows of project provisioning.
pub(crate) fn check_history_row(
    rules: &'static TableRules,
    migration: &CatalogueMigration,
    checksum: &str,
    startdt: UtcDateTime,
) -> Result<(), DataError> {
    validation::check_row(
        rules,
        &[
            ("version", Value::Unsigned(migration.number.into())),
            ("name", Value::Text(migration.name)),
            ("app_version", Value::Text(migration.app_version)),
            ("checksum", Value::Text(checksum)),
            ("startdt", Value::DateTime(startdt.get())),
        ],
    )
}

/// The catalogue migrations of `target`'s kind.
fn catalogue_of(target: &SchemaTarget) -> &'static [CatalogueMigration] {
    match target {
        SchemaTarget::Central => CENTRAL_CATALOGUE,
        SchemaTarget::Project(_) => PROJECT_CATALOGUE,
    }
}

/// Migration `number` of `target`'s catalogue.
fn find_migration(target: &SchemaTarget, number: u16) -> Option<&'static CatalogueMigration> {
    catalogue_of(target)
        .iter()
        .find(|migration| migration.number == number)
}

/// The number of steps of `migration`.
pub(crate) fn step_count(migration: &CatalogueMigration) -> u16 {
    u16::try_from(migration.steps.len())
        .expect("a catalogue migration has at most u16::MAX steps (schema_version.step)")
}

/// The [`CatalogueDescription`] of `migrations` (D23).
fn describe(migrations: &[CatalogueMigration], expected_version: u16) -> CatalogueDescription {
    CatalogueDescription {
        expected_version,
        migrations: migrations
            .iter()
            .map(|migration| MigrationDescription {
                number: migration.number,
                name: migration.name,
                app_version: migration.app_version,
                steps: step_count(migration),
                checksum: migration.checksum(),
            })
            .collect(),
    }
}

/// The step being run, for its error.
#[derive(Clone, Copy)]
struct StepAt<'a> {
    target: &'a SchemaTarget,
    migration: u16,
    step: u16,
    /// `None` for a step that is not in the catalogue.
    kind: Option<StepKind>,
}

impl StepAt<'_> {
    /// A step error on `statement`.
    fn error(
        &self,
        statement: String,
        codes: Option<(u16, Option<String>)>,
        message: String,
    ) -> MigrationStepError {
        let (db_error_code, sqlstate) = match codes {
            Some((code, sqlstate)) => (Some(code), sqlstate),
            None => (None, None),
        };
        MigrationStepError {
            database: self.target.clone(),
            migration: self.migration,
            step: self.step,
            step_kind: self.kind,
            undone: self.kind.map(undone),
            statement,
            db_error_code,
            sqlstate,
            message,
        }
    }

    /// A step error from the driver error of `statement`, with the MariaDB error number,
    /// SQLSTATE and message when the server returned them ([S26]).
    fn driver_error(&self, statement: &str, error: &sqlx::Error) -> MigrationStepError {
        let server = match error {
            sqlx::Error::Database(db) => db.try_downcast_ref::<MySqlDatabaseError>(),
            _ => None,
        };
        match server {
            Some(mysql) => self.error(
                statement.to_owned(),
                Some((mysql.number(), mysql.code().map(str::to_owned))),
                mysql.message().to_owned(),
            ),
            None => self.error(statement.to_owned(), None, error.to_string()),
        }
    }
}

/// Runs the REVOKE `statements` of a REVOKE step in order on `conn`. MariaDB error 1147 (the
/// grant is already gone, as on a re-run after a crash) counts as success; any other error
/// fails the step (database-schema.md, Step kinds).
async fn execute_revokes(
    conn: &mut MySqlConnection,
    statements: &[String],
    at_step: &StepAt<'_>,
) -> Result<(), MigrationStepError> {
    for statement in statements {
        match sqlx::raw_sql(AssertSqlSafe(statement.as_str()))
            .execute(&mut *conn)
            .await
        {
            Ok(_) => {}
            Err(error) if is_missing_grant(&error) => {}
            Err(error) => return Err(at_step.driver_error(statement, &error)),
        }
    }
    Ok(())
}

/// Runs `statements` in order on `conn` (text protocol: each catalogue statement runs once).
async fn execute_all(
    conn: &mut MySqlConnection,
    statements: &[String],
    at_step: &StepAt<'_>,
) -> Result<(), MigrationStepError> {
    for statement in statements {
        sqlx::raw_sql(AssertSqlSafe(statement.as_str()))
            .execute(&mut *conn)
            .await
            .map_err(|error| at_step.driver_error(statement, &error))?;
    }
    Ok(())
}

/// `step = step + 1, applieddt` (D20), only while `schema_version` is at the step being run, so
/// a step is never counted twice. Outside a DML step it runs as its own transaction
/// (autocommit).
async fn advance_step(
    conn: &mut MySqlConnection,
    database: &str,
    at_step: &StepAt<'_>,
    at: UtcDateTime,
) -> Result<(), MigrationStepError> {
    let statement = format!(
        "UPDATE `{database}`.`schema_version` SET step = step + 1, applieddt = ? \
         WHERE id = 1 AND version = ? AND step = ?"
    );
    let result = sqlx::query(AssertSqlSafe(statement.as_str()))
        .persistent(false)
        .bind(at.get())
        .bind(at_step.migration - 1)
        .bind(at_step.step)
        .execute(&mut *conn)
        .await
        .map_err(|error| at_step.driver_error(&statement, &error))?;
    if result.rows_affected() == 1 {
        Ok(())
    } else {
        Err(at_step.error(
            statement,
            None,
            format!(
                "schema_version is not at version {} step {}",
                at_step.migration - 1,
                at_step.step
            ),
        ))
    }
}

/// Every `schema_migrations` row of `database`, in ascending version.
async fn read_history(
    conn: &mut MySqlConnection,
    database: &str,
) -> Result<Vec<MigrationHistoryRow>, DataError> {
    type Row = (
        u16,
        String,
        String,
        String,
        String,
        String,
        u16,
        PrimitiveDateTime,
        Option<PrimitiveDateTime>,
        Option<String>,
    );
    let rows: Vec<Row> = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT version, name, app_version, checksum, kind, status, attempts, startdt, \
         finishdt, last_error FROM `{database}`.`schema_migrations` ORDER BY version"
    )))
    .persistent(false)
    .fetch_all(&mut *conn)
    .await
    .map_err(map_error)?;
    rows.into_iter()
        .map(
            |(
                version,
                name,
                app_version,
                checksum,
                kind,
                status,
                attempts,
                startdt,
                finishdt,
                last_error,
            )| {
                Ok(MigrationHistoryRow {
                    version,
                    checksum: parse_checksum(&checksum)
                        .ok_or_else(|| corrupt(database, "schema_migrations.checksum"))?,
                    kind: match kind.as_str() {
                        "migration" => MigrationKind::Migration,
                        "baseline" => MigrationKind::Baseline,
                        _ => return Err(corrupt(database, "schema_migrations.kind")),
                    },
                    status: match status.as_str() {
                        "running" => MigrationStatus::Running,
                        "applied" => MigrationStatus::Applied,
                        "failed" => MigrationStatus::Failed,
                        _ => return Err(corrupt(database, "schema_migrations.status")),
                    },
                    attempts,
                    startdt: utc(startdt, database, "schema_migrations.startdt")?,
                    finishdt: finishdt
                        .map(|value| utc(value, database, "schema_migrations.finishdt"))
                        .transpose()?,
                    name,
                    app_version,
                    last_error,
                })
            },
        )
        .collect()
}

/// The 32 bytes of a 64-digit hexadecimal checksum.
fn parse_checksum(hex: &str) -> Option<MigrationChecksum> {
    let digits = hex.as_bytes();
    if digits.len() != 64 {
        return None;
    }
    let mut bytes = [0_u8; 32];
    for (byte, pair) in bytes.iter_mut().zip(digits.as_chunks::<2>().0) {
        let high = char::from(pair[0]).to_digit(16)?;
        let low = char::from(pair[1]).to_digit(16)?;
        *byte = u8::try_from(high * 16 + low).ok()?;
    }
    Some(MigrationChecksum(bytes))
}

/// A `DATETIME` read on a `time_zone = '+00:00'` connection as a [`UtcDateTime`] (D6).
fn utc(
    value: PrimitiveDateTime,
    database: &str,
    column: &'static str,
) -> Result<UtcDateTime, DataError> {
    UtcDateTime::from_whole_seconds(value).ok_or_else(|| corrupt(database, column))
}

fn unknown(target: &SchemaTarget, migration: u16) -> DataError {
    DataError::Other(Box::new(UnknownMigration {
        database: database_name(target),
        migration,
    }))
}

fn corrupt(database: &str, column: &'static str) -> DataError {
    DataError::Other(Box::new(CorruptHistory {
        database: database.to_owned(),
        column,
    }))
}

/// A migration number that is not in the catalogue of the target.
#[derive(Debug)]
struct UnknownMigration {
    database: String,
    migration: u16,
}

impl fmt::Display for UnknownMigration {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "migration {} is not in the catalogue of {}",
            self.migration, self.database
        )
    }
}

impl Error for UnknownMigration {}

/// A bookkeeping value that the schema allows but the migrator cannot read.
#[derive(Debug)]
struct CorruptHistory {
    database: String,
    column: &'static str,
}

impl fmt::Display for CorruptHistory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "unreadable value in {}.{}", self.database, self.column)
    }
}

impl Error for CorruptHistory {}

/// The bookkeeping rows are not in the state the operation requires.
#[derive(Debug)]
struct StateMismatch {
    database: String,
    expected: String,
}

impl fmt::Display for StateMismatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: expected {}", self.database, self.expected)
    }
}

impl Error for StateMismatch {}

/// An operation called after [`ISchemaMigrator::close`].
#[derive(Debug)]
struct ConnectionClosed;

impl fmt::Display for ConnectionClosed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the migration connection is closed")
    }
}

impl Error for ConnectionClosed {}

#[cfg(test)]
mod tests {
    use planner_testkit::clock::now;

    use super::*;
    use crate::validation::RULE_MAX_LENGTH;

    fn refused_column(result: Result<(), DataError>) -> Option<(&'static str, &'static str)> {
        match result.err()? {
            DataError::InvalidInput { column, rule, .. } => Some((column, rule)),
            _ => None,
        }
    }

    #[test]
    fn history_rows_are_checked_against_the_column_lengths() {
        let at = now();
        let valid = &CENTRAL_CATALOGUE[0];
        for rules in [
            &validation::central::SCHEMA_MIGRATIONS,
            &validation::project::SCHEMA_MIGRATIONS,
        ] {
            assert!(check_history_row(rules, valid, &valid.checksum_hex(), at).is_ok());
            let long_name = CatalogueMigration {
                name: "n".repeat(101).leak(),
                ..*valid
            };
            assert_eq!(
                refused_column(check_history_row(
                    rules,
                    &long_name,
                    &valid.checksum_hex(),
                    at
                )),
                Some(("name", RULE_MAX_LENGTH))
            );
            let long_version = CatalogueMigration {
                app_version: "1".repeat(33).leak(),
                ..*valid
            };
            assert_eq!(
                refused_column(check_history_row(
                    rules,
                    &long_version,
                    &valid.checksum_hex(),
                    at
                )),
                Some(("app_version", RULE_MAX_LENGTH))
            );
            assert_eq!(
                refused_column(check_history_row(rules, valid, &"0".repeat(65), at)),
                Some(("checksum", RULE_MAX_LENGTH))
            );
        }
    }

    #[test]
    fn last_error_holds_at_most_the_text_length() {
        let rules = &validation::central::SCHEMA_MIGRATIONS;
        // TEXT: at most 65,535 bytes (database-schema.md D21).
        let fits = "x".repeat(65_535);
        assert!(validation::check(rules, "last_error", Value::Text(&fits)).is_ok());
        let over = "x".repeat(65_536);
        assert_eq!(
            refused_column(validation::check(rules, "last_error", Value::Text(&over))),
            Some(("last_error", RULE_MAX_LENGTH))
        );
        // A longer summary is cut to them, never inside a character.
        assert_eq!(fitting(rules, "last_error", &over), fits);
        assert_eq!(fitting(rules, "last_error", &fits), fits);
        assert_eq!(
            fitting(rules, "last_error", &"é".repeat(32_768)).len(),
            65_534
        );
    }
}
