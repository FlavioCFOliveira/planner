//! `ISchemaMigrator`: resumable schema migrations (LA12).
//!
//! The migrator executes; the Maintenance unit decides the order of databases and migrations,
//! refuses unknown or newer states, stops on the first failure and writes the migration log
//! (database-schema.md Schema versioning; operations.md Migration log).

use std::error::Error;
use std::fmt;

use planner_domain::time::UtcDateTime;
use planner_domain::values::ProjectName;

use crate::backend::IDataBackend;
use crate::error::DataError;

/// A database the migrator works on.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum SchemaTarget {
    /// The central database; central catalogue.
    Central,
    /// The database of a project; project catalogue.
    Project(ProjectName),
}

/// One of the two embedded catalogues (database-schema.md Catalogue).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CatalogueKind {
    /// The central catalogue (`CENTRAL_SCHEMA_VERSION`, D23).
    Central,
    /// The project catalogue (`PROJECT_SCHEMA_VERSION`, D23).
    Project,
}

/// SHA-256 of a migration's step template text (D27).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MigrationChecksum(pub [u8; 32]);

/// What the binary declares about one catalogue migration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationDescription {
    /// Migration number: 1, 2, 3… without gaps.
    pub number: u16,
    /// Catalogue name, e.g. `add_board_limits`.
    pub name: &'static str,
    /// Application version (`SemVer`) of the release that introduced it.
    pub app_version: &'static str,
    /// Number of steps.
    pub steps: u16,
    /// Checksum of its step templates (D27).
    pub checksum: MigrationChecksum,
}

/// What the binary declares about one catalogue (D23).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogueDescription {
    /// The schema version the binary expects.
    pub expected_version: u16,
    /// The migrations in ascending number.
    pub migrations: Vec<MigrationDescription>,
}

/// `schema_migrations.kind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MigrationKind {
    /// Applied step by step by the migrator; checksum-compared.
    Migration,
    /// Built at this version by project provisioning; not checksum-compared.
    Baseline,
}

/// `schema_migrations.status`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MigrationStatus {
    /// Started, not finished.
    Running,
    /// Completed.
    Applied,
    /// The last attempt failed.
    Failed,
}

/// One `schema_migrations` row (D21).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationHistoryRow {
    /// `version`, the migration number.
    pub version: u16,
    /// `name`.
    pub name: String,
    /// `app_version`.
    pub app_version: String,
    /// `checksum`.
    pub checksum: MigrationChecksum,
    /// `kind`.
    pub kind: MigrationKind,
    /// `status`.
    pub status: MigrationStatus,
    /// `attempts`.
    pub attempts: u16,
    /// `startdt`.
    pub startdt: UtcDateTime,
    /// `finishdt`.
    pub finishdt: Option<UtcDateTime>,
    /// `last_error`.
    pub last_error: Option<String>,
}

/// The `schema_version` row and the history of a versioned database.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VersionedSchema {
    /// `version`: last migration fully applied.
    pub version: u16,
    /// `step`: steps of migration `version + 1` applied.
    pub step: u16,
    /// `applieddt`.
    pub applieddt: UtcDateTime,
    /// Every `schema_migrations` row, in ascending version.
    pub history: Vec<MigrationHistoryRow>,
}

/// The facts found by [`ISchemaMigrator::inspect`] (database-schema.md Detection).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SchemaState {
    /// No table.
    Empty,
    /// The only tables are `schema_version` and/or `schema_migrations`, and `schema_version`
    /// has no row (D26).
    BootstrapInProgress,
    /// Other tables are present and no `schema_version` row exists.
    Unversioned,
    /// A `schema_version` row exists.
    Versioned(VersionedSchema),
    /// The project database does not exist (database-schema.md Detection).
    Absent,
}

/// Kind of a migration step (D20).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StepKind {
    /// One atomic DDL statement.
    Ddl,
    /// One `GRANT` statement.
    Grant,
    /// One `REVOKE` statement; a grant already gone (MariaDB error 1147) counts as success.
    Revoke,
    /// Data statements in one transaction.
    Dml,
}

/// What became of the work of a failed step (D20).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StepUndone {
    /// The step ran in a transaction, which was rolled back.
    RolledBack,
    /// The failing statement is atomic: the database reversed it.
    StatementReversed,
    /// The step is not transactional: what it did before the failure stays, and running it
    /// again does no harm.
    NotTransactional,
}

/// The failure of a migration step, with what the `migration_failed` log needs from the data
/// layer (operations.md Migration log).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationStepError {
    /// The database.
    pub database: SchemaTarget,
    /// The migration number.
    pub migration: u16,
    /// The 0-based index of the failing step.
    pub step: u16,
    /// The kind of the failing step; `None` when the step is not in the catalogue (operations.md
    /// Migration log: `step_kind` is then omitted).
    pub step_kind: Option<StepKind>,
    /// What became of the step's work; `None` when `step_kind` is.
    pub undone: Option<StepUndone>,
    /// The SQL text of the failing statement.
    pub statement: String,
    /// The driver error code, when the database returned one.
    pub db_error_code: Option<u16>,
    /// The SQLSTATE, when the database returned one.
    pub sqlstate: Option<String>,
    /// The error message.
    pub message: String,
}

impl fmt::Display for MigrationStepError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "migration {} step {} failed on ",
            self.migration, self.step
        )?;
        match &self.database {
            SchemaTarget::Central => f.write_str("the central database")?,
            SchemaTarget::Project(project) => {
                write!(f, "the database of project {}", project.as_str())?;
            }
        }
        write!(f, ": {}", self.message)
    }
}

impl Error for MigrationStepError {}

/// The schema migrator, run on the migration connection, not the pool (DA1). The catalogues are
/// SQL of the storage product, so they live in its implementation crate.
pub trait ISchemaMigrator<B: IDataBackend>: Send + Sync {
    /// The facts of `target`: empty, bootstrap in progress, unversioned, its `version`, `step`
    /// and history with checksums, or absent (a project database that does not exist).
    fn inspect(
        &self,
        target: &SchemaTarget,
    ) -> impl Future<Output = Result<SchemaState, DataError>> + Send;

    /// Bootstraps the central database (D26), idempotently: `CREATE TABLE IF NOT EXISTS` of
    /// `schema_version` and `schema_migrations`, then the row `id = 1, version = 0, step = 0`
    /// if absent, with `applieddt` = `at`.
    fn bootstrap(&self, at: UtcDateTime) -> impl Future<Output = Result<(), DataError>> + Send;

    /// The name of the database `target`, for the log.
    fn database_name(&self, target: &SchemaTarget) -> String;

    /// What the binary declares about the catalogue `kind` (D23).
    fn catalogue(&self, kind: CatalogueKind) -> &CatalogueDescription;

    /// Records the start of `migration` (D21): inserts its `schema_migrations` row with
    /// `status = 'running'`, or on a resumed attempt sets `attempts + 1`, `status = 'running'`
    /// and `startdt` = `at`.
    fn start_migration(
        &self,
        target: &SchemaTarget,
        migration: u16,
        at: UtcDateTime,
    ) -> impl Future<Output = Result<(), DataError>> + Send;

    /// Runs step `step` (0-based) of `migration` in its transaction, then sets
    /// `step = step + 1` and `applieddt` = `at` (D20).
    fn run_step(
        &self,
        target: &SchemaTarget,
        migration: u16,
        step: u16,
        at: UtcDateTime,
    ) -> impl Future<Output = Result<(), MigrationStepError>> + Send;

    /// Completes `migration` in one transaction: `version = version + 1, step = 0`, and its
    /// `schema_migrations` row `status = 'applied'`, `finishdt` = `at`.
    fn complete_migration(
        &self,
        target: &SchemaTarget,
        migration: u16,
        at: UtcDateTime,
    ) -> impl Future<Output = Result<(), DataError>> + Send;

    /// Records the failure of `migration` (D21): `status = 'failed'` and `last_error` =
    /// `summary`, cut on a character boundary to what the storage holds.
    fn record_failure(
        &self,
        target: &SchemaTarget,
        migration: u16,
        summary: &str,
    ) -> impl Future<Output = Result<(), DataError>> + Send;

    /// Closes the migration connection (architecture.md, Startup sequence, step 6). Every later
    /// call that needs the connection fails: with a `DataError`, or for `run_step` with a
    /// [`MigrationStepError`] that names no statement. Closing a closed migrator succeeds.
    ///
    /// # Errors
    ///
    /// The driver error when the server does not acknowledge the close; the connection is
    /// released all the same and the migrator is closed.
    fn close(&self) -> impl Future<Output = Result<(), DataError>> + Send;
}
