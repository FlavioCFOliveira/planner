//! The `Maintenance` unit: the startup sequence steps 2–7, the recovery of interrupted project
//! sequences, the readiness check, and the periodic parts (layered-architecture.md, Business
//! units; architecture.md, Startup sequence, Periodic tasks, A10).
//!
//! The data layer executes the database-specific operations (`IInstanceGuard`,
//! `ISchemaMigrator`, `IProjectProvisioner`); this unit orders them, decides what each state
//! found means, stops at the first failure and writes the migration log (LA12;
//! database-schema.md, Schema versioning; operations.md, Migration log). No request drives
//! these operations, so none takes a `Caller` and none writes an audit entry.
//!
//! The migration log lines carry `target = "planner::migration"`; the message of each line is
//! its event name (`migration_plan`, `migration_started`, …) and every other item of
//! operations.md is a field. A field whose value is absent is omitted from the line.

use std::collections::HashSet;
use std::convert::Infallible;
use std::fmt::{self, Write as _};
use std::marker::PhantomData;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use planner_business_contracts::error::{BusinessError, Code, ErrorKind};
use planner_business_contracts::services::maintenance::IMaintenanceService;
use planner_data::backend::IDataBackend;
use planner_data::error::DataError;
use planner_data::guard::IInstanceGuard;
use planner_data::migrator::{
    CatalogueDescription, CatalogueKind, ISchemaMigrator, MigrationChecksum, MigrationDescription,
    MigrationKind, MigrationStepError, SchemaState, SchemaTarget, StepKind, VersionedSchema,
};
use planner_data::page::LockMode;
use planner_data::photo_store::{IPhotoStore, PhotoFileName};
use planner_data::provisioner::IProjectProvisioner;
use planner_data::repositories::ProjectFilter;
use planner_data::source::IDataSource;
use planner_domain::entities::{Project, REPLACED_REFRESH_RETENTION};
use planner_domain::enums::ProjectState;
use planner_domain::time::UtcDateTime;
use planner_domain::values::PhotoKey;
use time::PrimitiveDateTime;
use tokio::sync::Mutex;

use crate::internal::calls;
use crate::internal::clock::IClock;
use crate::internal::plumbing::central::projects;
use crate::internal::refusal::{from_op, internal};
use crate::internal::repositories::ICentralRepositories;
use crate::internal::tx_runner::{TxRunner, map_data_error};
use crate::internal::unit::all_pages;

/// The `tracing` target of the migration log (operations.md, Migration log).
pub const MIGRATION_LOG: &str = "planner::migration";

/// The running binary's version, the `app_version` of `migration_failed`.
const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// The bytes `schema_migrations.last_error` holds (`TEXT`; database-schema.md, History).
const LAST_ERROR_MAX_BYTES: usize = 65_535;

/// The fixed remediation of `migration_failed` (operations.md, Migration log).
const FAILED_REMEDIATION: &str = "the step is pending and the next start retries it; fix the \
    cause reported in db_message (privileges, data rejected by the step, server settings), then \
    restart";

/// The configured values the periodic parts use (operations.md, Configuration).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MaintenanceSettings {
    /// `PLANNER_SESSION_IDLE_TIMEOUT` (security.md SE2).
    pub session_idle_timeout: Duration,
    /// `PLANNER_SESSION_ABSOLUTE_TIMEOUT` (security.md SE2).
    pub session_absolute_timeout: Duration,
    /// `PLANNER_PHOTO_DELETE_DELAY` (architecture.md, Periodic tasks).
    pub photo_delete_delay: Duration,
}

/// The `Maintenance` unit (LA2 naming: `IMaintenanceService` / `MaintenanceService`), over the
/// data source `D`, the clock `C`, the central repositories `R`, the instance guard `G`, the
/// schema migrator `M`, the project provisioner `V` and the photo store `P`
/// (layered-architecture.md, Business units).
///
/// The instance lock acquired at step 2 is held by the unit for the process lifetime: dropping
/// the unit releases it.
pub struct MaintenanceService<B, D, C, R, G, M, V, P>
where
    B: IDataBackend,
    G: IInstanceGuard<B>,
{
    source: Arc<D>,
    clock: Arc<C>,
    central: Arc<R>,
    guard: Arc<G>,
    migrator: Arc<M>,
    provisioner: Arc<V>,
    photos: Arc<P>,
    settings: MaintenanceSettings,
    /// The instance lock, from step 2 on (A1, A10).
    lock: Mutex<Option<G::Lock>>,
    /// Set once the startup sequence has completed (P9).
    started: AtomicBool,
    backend: PhantomData<fn() -> B>,
}

impl<B, D, C, R, G, M, V, P> fmt::Debug for MaintenanceService<B, D, C, R, G, M, V, P>
where
    B: IDataBackend,
    G: IInstanceGuard<B>,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MaintenanceService")
            .field("settings", &self.settings)
            .field("started", &self.started.load(Ordering::Acquire))
            .finish_non_exhaustive()
    }
}

impl<B, D, C, R, G, M, V, P> MaintenanceService<B, D, C, R, G, M, V, P>
where
    B: IDataBackend,
    G: IInstanceGuard<B>,
{
    /// The unit over its dependencies, each shared by the container (LA20), with the
    /// configured timeouts and delay of the periodic parts.
    #[must_use]
    #[expect(
        clippy::too_many_arguments,
        reason = "one argument per dependency of the unit, each built by the container (LA20)"
    )]
    pub fn new(
        source: Arc<D>,
        clock: Arc<C>,
        central: Arc<R>,
        guard: Arc<G>,
        migrator: Arc<M>,
        provisioner: Arc<V>,
        photos: Arc<P>,
        settings: MaintenanceSettings,
    ) -> Self {
        Self {
            source,
            clock,
            central,
            guard,
            migrator,
            provisioner,
            photos,
            settings,
            lock: Mutex::new(None),
            started: AtomicBool::new(false),
            backend: PhantomData,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Failures and log helpers
// ---------------------------------------------------------------------------------------------

/// The error that ends the startup. The cause is logged where it is detected, so the
/// migration log line stays the last line of the run (operations.md, Migration log).
fn startup_failure(detail: &str) -> BusinessError {
    BusinessError::new(ErrorKind::Internal, Code::Internal, detail)
}

/// A data-layer failure outside a migration step (inspection, bootstrap, migration start or
/// completion), logged at ERROR on the migration log target.
fn migration_data_failure(
    database: &str,
    operation: &'static str,
    error: &DataError,
) -> BusinessError {
    tracing::error!(
        target: MIGRATION_LOG,
        database,
        operation,
        error = %error,
        "migration could not proceed"
    );
    startup_failure("The schema migration could not proceed.")
}

/// A failure of the project provisioner during recovery, logged at ERROR.
fn recovery_failure(
    project: &Project,
    operation: &'static str,
    error: &DataError,
) -> BusinessError {
    tracing::error!(
        project = project.name().as_str(),
        state = project.state().as_db_str(),
        operation,
        error = %error,
        "project recovery failed"
    );
    startup_failure("The recovery of an interrupted project sequence failed.")
}

/// The name of the database `target`: `planner` or `planner_<project>`.
fn database_name(target: &SchemaTarget) -> String {
    match target {
        SchemaTarget::Central => "planner".to_owned(),
        SchemaTarget::Project(project) => format!("planner_{}", project.as_str()),
    }
}

/// The catalogue of the database `target`.
const fn catalogue_kind(target: &SchemaTarget) -> CatalogueKind {
    match target {
        SchemaTarget::Central => CatalogueKind::Central,
        SchemaTarget::Project(_) => CatalogueKind::Project,
    }
}

/// The 64 lowercase hexadecimal digits of a checksum (database-schema.md, Catalogue).
fn checksum_hex(checksum: &MigrationChecksum) -> String {
    let mut hex = String::with_capacity(64);
    for byte in checksum.0 {
        let _ = write!(hex, "{byte:02x}");
    }
    hex
}

/// The migrations of `list` as `number name app_version`, comma-separated.
fn migration_list(list: &[&MigrationDescription]) -> String {
    let mut text = String::new();
    for (i, m) in list.iter().enumerate() {
        if i > 0 {
            text.push_str(", ");
        }
        let _ = write!(text, "{} {} {}", m.number, m.name, m.app_version);
    }
    text
}

/// The milliseconds elapsed since `start`.
fn elapsed_ms(start: Instant) -> u64 {
    u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX)
}

/// `step_kind` as operations.md writes it.
const fn step_kind_name(kind: StepKind) -> &'static str {
    match kind {
        StepKind::Ddl => "ddl",
        StepKind::Grant => "grant",
        StepKind::Revoke => "revoke",
        StepKind::Dml => "dml",
    }
}

/// `transaction` of `migration_failed`: what became of the failing step's work
/// (operations.md, Migration log; D20).
const fn step_transaction(kind: StepKind) -> &'static str {
    match kind {
        StepKind::Dml => "rolled_back",
        StepKind::Ddl => "statement_reversed",
        StepKind::Grant | StepKind::Revoke => "not_transactional",
    }
}

/// `text` truncated to at most `max` bytes on a UTF-8 character boundary
/// (database-schema.md, History; U, 2026-11-30).
fn truncate_utf8(text: &str, max: usize) -> &str {
    &text[..text.floor_char_boundary(max)]
}

/// The summary stored in `schema_migrations.last_error`: code, SQLSTATE, message and step
/// (operations.md, Migration log), before truncation.
fn failure_summary(error: &MigrationStepError) -> String {
    let mut summary = format!("step {}", error.step);
    if let Some(code) = error.db_error_code {
        let _ = write!(summary, "; code {code}");
    }
    if let Some(sqlstate) = &error.sqlstate {
        let _ = write!(summary, "; SQLSTATE {sqlstate}");
    }
    let _ = write!(summary, "; {}", error.message);
    summary
}

/// The reason of a `migration_refused` line (operations.md, Migration log).
#[derive(Debug, Clone, Copy)]
enum RefusalReason {
    UnknownState,
    DatabaseNewer,
    ChecksumMismatch,
    EvolutionImpossible,
}

impl RefusalReason {
    const fn as_str(self) -> &'static str {
        match self {
            Self::UnknownState => "unknown_state",
            Self::DatabaseNewer => "database_newer",
            Self::ChecksumMismatch => "checksum_mismatch",
            Self::EvolutionImpossible => "evolution_impossible",
        }
    }
}

/// A refusal of the schema state found (database-schema.md, Detection; D22).
struct Refusal<'a> {
    database: &'a str,
    reason: RefusalReason,
    found_version: Option<u16>,
    expected_version: u16,
    migration: Option<u16>,
    checksums: Option<(&'a MigrationChecksum, &'a MigrationChecksum)>,
    remediation: &'static str,
}

impl<'a> Refusal<'a> {
    /// A refusal of `database` for `reason`, with no version, migration or checksum yet.
    const fn new(
        database: &'a str,
        expected_version: u16,
        reason: RefusalReason,
        remediation: &'static str,
    ) -> Self {
        Self {
            database,
            reason,
            found_version: None,
            expected_version,
            migration: None,
            checksums: None,
            remediation,
        }
    }

    /// Logs `migration_refused` and returns the error that ends the startup.
    fn refuse(self) -> BusinessError {
        let (catalogue_checksum, recorded_checksum) = match self.checksums {
            Some((catalogue, recorded)) => {
                (Some(checksum_hex(catalogue)), Some(checksum_hex(recorded)))
            }
            None => (None, None),
        };
        tracing::error!(
            target: MIGRATION_LOG,
            database = self.database,
            reason = self.reason.as_str(),
            found_version = self.found_version,
            expected_version = self.expected_version,
            migration = self.migration,
            catalogue_checksum = catalogue_checksum.as_deref(),
            recorded_checksum = recorded_checksum.as_deref(),
            remediation = self.remediation,
            "migration_refused"
        );
        startup_failure("The schema migration was refused.")
    }
}

/// Whether the catalogue passes its integrity check: numbers 1, 2, 3… without gaps and the
/// expected version equal to the last number (D23; database-schema.md, Catalogue).
fn catalogue_is_sound(catalogue: &CatalogueDescription) -> bool {
    catalogue
        .migrations
        .iter()
        .zip(1_u16..)
        .all(|(m, number)| m.number == number)
        && usize::from(catalogue.expected_version) == catalogue.migrations.len()
}

/// The versioned schema of `target` found in `state`, after the refusals of
/// database-schema.md, Detection: an unknown state, a catalogue that fails its integrity
/// check, a database newer than the binary, an applied migration whose checksum differs
/// (D22, D23, D26, D27).
fn versioned_schema(
    target: &SchemaTarget,
    database: &str,
    catalogue: &CatalogueDescription,
    state: SchemaState,
) -> Result<VersionedSchema, BusinessError> {
    let expected = catalogue.expected_version;
    let schema = match state {
        SchemaState::Versioned(schema) => schema,
        SchemaState::Absent if *target == SchemaTarget::Central => {
            return Err(Refusal::new(
                database,
                expected,
                RefusalReason::UnknownState,
                "the database planner does not exist: create it (operations.md Deployment \
                 step 2), then restart; the application never creates it",
            )
            .refuse());
        }
        SchemaState::Absent => {
            return Err(Refusal::new(
                database,
                expected,
                RefusalReason::UnknownState,
                "the database of an active project does not exist: restore it from the \
                 backup, then restart",
            )
            .refuse());
        }
        SchemaState::Empty | SchemaState::BootstrapInProgress | SchemaState::Unversioned => {
            return Err(Refusal::new(
                database,
                expected,
                RefusalReason::UnknownState,
                "the database has no schema_version row in a state the application can \
                 resume: restore it from the backup or repair it, then restart",
            )
            .refuse());
        }
    };

    if !catalogue_is_sound(catalogue) {
        return Err(Refusal {
            found_version: Some(schema.version),
            ..Refusal::new(
                database,
                expected,
                RefusalReason::EvolutionImpossible,
                "the binary's migration catalogue fails its integrity check: run a release \
                 whose catalogue is sound",
            )
        }
        .refuse());
    }
    if schema.version > expected {
        return Err(Refusal {
            found_version: Some(schema.version),
            ..Refusal::new(
                database,
                expected,
                RefusalReason::DatabaseNewer,
                "the database was migrated by a newer planner release: run that release or \
                 a later one",
            )
        }
        .refuse());
    }
    for row in schema
        .history
        .iter()
        .filter(|r| r.kind == MigrationKind::Migration)
    {
        let Some(described) = catalogue
            .migrations
            .iter()
            .find(|m| m.number == row.version)
        else {
            continue;
        };
        if described.checksum != row.checksum {
            return Err(Refusal {
                found_version: Some(schema.version),
                migration: Some(row.version),
                checksums: Some((&described.checksum, &row.checksum)),
                ..Refusal::new(
                    database,
                    expected,
                    RefusalReason::ChecksumMismatch,
                    "an applied migration differs from the one this binary carries: run the \
                     release that applied it, or restore the database from the backup",
                )
            }
            .refuse());
        }
    }
    Ok(schema)
}

/// The state of one migration run over every database (operations.md, Migration log).
#[derive(Debug)]
struct MigrationRun {
    /// Whether `migration_backup_assumed` was written (before the first applied migration).
    backup_logged: bool,
}

// ---------------------------------------------------------------------------------------------
// Startup steps 2–6
// ---------------------------------------------------------------------------------------------

impl<B, D, C, R, G, M, V, P> MaintenanceService<B, D, C, R, G, M, V, P>
where
    B: IDataBackend,
    D: IDataSource<B>,
    C: IClock,
    R: ICentralRepositories<B>,
    G: IInstanceGuard<B>,
    M: ISchemaMigrator<B>,
    V: IProjectProvisioner<B>,
    P: IPhotoStore,
{
    /// Steps 2–6 of the startup sequence: the instance guard, the central migration, the
    /// recovery, the project migrations, the version check and the close of the migration
    /// connection (architecture.md, Startup sequence). The first failure ends the sequence
    /// (D22).
    async fn startup_steps(&self) -> Result<(), BusinessError> {
        self.acquire_guard().await?;
        let started = Instant::now();
        let mut run = MigrationRun {
            backup_logged: false,
        };
        // Step 3: the central database, before any read of `projects` (D26).
        self.migrate(&SchemaTarget::Central, &mut run).await?;
        // Step 4: no half-created or half-dropped project database is migrated.
        self.recover().await?;
        // Step 5: every project database, ascending `projects.id`; the first failure stops.
        let projects = self.projects_in(ProjectState::Active).await?;
        let mut targets = vec![SchemaTarget::Central];
        targets.extend(
            projects
                .iter()
                .map(|p| SchemaTarget::Project(p.name().clone())),
        );
        for target in &targets[1..] {
            self.migrate(target, &mut run).await?;
        }
        // Step 6: the only schema check of the process lifetime (D23, D24), then the migration
        // connection is closed. The check reads `schema_version` through the migrator, the only
        // reader of that table (LA6), so it runs on the migration connection before the close.
        let checked = self.check_versions(&targets, started).await;
        self.close_migration().await;
        checked
    }

    /// Step 6: closes the migration connection; no later operation of the process uses it
    /// (architecture.md, Startup sequence; database-schema.md, Privileges).
    ///
    /// A close the server does not acknowledge is logged and does not stop the startup: the
    /// migrator is closed all the same and the connection released (`ISchemaMigrator::close`).
    async fn close_migration(&self) {
        if let Err(error) = self.migrator.close().await {
            tracing::warn!(
                target: MIGRATION_LOG,
                error = %error,
                "the migration connection was not closed cleanly; it is released"
            );
        }
    }

    /// Step 2: acquires the instance lock and keeps it (A1). Refused when another instance
    /// holds it.
    async fn acquire_guard(&self) -> Result<(), BusinessError> {
        let mut held = self.lock.lock().await;
        if held.is_some() {
            return Ok(());
        }
        match self.guard.acquire().await {
            Ok(Some(lock)) => {
                *held = Some(lock);
                Ok(())
            }
            Ok(None) => {
                tracing::error!(
                    "the instance lock is held by another planner server: a second instance \
                     runs against this database instance (A1)"
                );
                Err(startup_failure(
                    "Another planner server instance holds the instance lock.",
                ))
            }
            Err(error) => {
                tracing::error!(error = %error, "the instance lock could not be acquired");
                Err(startup_failure("The instance lock could not be acquired."))
            }
        }
    }

    /// The facts of `target`.
    async fn inspect(
        &self,
        target: &SchemaTarget,
        database: &str,
    ) -> Result<SchemaState, BusinessError> {
        self.migrator
            .inspect(target)
            .await
            .map_err(|e| migration_data_failure(database, "inspect", &e))
    }

    /// Brings `target` to the expected version of its catalogue, or refuses its state
    /// (database-schema.md, Detection; D16, D20–D23, D26).
    async fn migrate(
        &self,
        target: &SchemaTarget,
        run: &mut MigrationRun,
    ) -> Result<(), BusinessError> {
        let database = database_name(target);
        let catalogue = self.migrator.catalogue(catalogue_kind(target));
        let expected = catalogue.expected_version;

        let mut state = self.inspect(target, &database).await?;
        if *target == SchemaTarget::Central
            && matches!(state, SchemaState::Empty | SchemaState::BootstrapInProgress)
        {
            // Initial setup or a bootstrap in progress: bootstrap idempotently, then migrate
            // from version 0 (D26).
            self.migrator
                .bootstrap(self.clock.now().to_whole_seconds())
                .await
                .map_err(|e| migration_data_failure(&database, "bootstrap", &e))?;
            state = self.inspect(target, &database).await?;
        }
        let schema = versioned_schema(target, &database, catalogue, state)?;

        let pending: Vec<&MigrationDescription> = catalogue
            .migrations
            .iter()
            .filter(|m| m.number > schema.version)
            .collect();
        tracing::info!(
            target: MIGRATION_LOG,
            database,
            version = schema.version,
            step = schema.step,
            expected_version = expected,
            pending = migration_list(&pending),
            "migration_plan"
        );
        if schema.step > 0 && schema.version == expected {
            // Migration `version + 1` is in progress but absent from the catalogue.
            return Err(Refusal {
                found_version: Some(schema.version),
                migration: Some(schema.version.saturating_add(1)),
                ..Refusal::new(
                    &database,
                    expected,
                    RefusalReason::EvolutionImpossible,
                    "a migration in progress is not in this binary's catalogue: run the release \
                     that started it",
                )
            }
            .refuse());
        }
        if pending.is_empty() {
            return Ok(());
        }
        if !run.backup_logged {
            tracing::warn!(
                target: MIGRATION_LOG,
                database,
                migrations = migration_list(&pending),
                detail = "the operator is assumed to have taken a backup before this start (D25)",
                "migration_backup_assumed"
            );
            run.backup_logged = true;
        }
        for migration in pending {
            self.apply(target, &database, &schema, expected, migration)
                .await?;
        }
        Ok(())
    }

    /// Applies `migration` to `target`, resuming at the recorded step when it is migration
    /// `version + 1` (D20, D21).
    async fn apply(
        &self,
        target: &SchemaTarget,
        database: &str,
        schema: &VersionedSchema,
        expected: u16,
        migration: &MigrationDescription,
    ) -> Result<(), BusinessError> {
        let first_step = if migration.number == schema.version.saturating_add(1) {
            schema.step
        } else {
            0
        };
        let attempt = schema
            .history
            .iter()
            .find(|r| r.version == migration.number)
            .map_or(1, |r| r.attempts.saturating_add(1));
        let started = Instant::now();
        self.migrator
            .start_migration(
                target,
                migration.number,
                self.clock.now().to_whole_seconds(),
            )
            .await
            .map_err(|e| migration_data_failure(database, "start_migration", &e))?;
        tracing::info!(
            target: MIGRATION_LOG,
            database,
            migration = migration.number,
            migration_name = migration.name,
            app_version = migration.app_version,
            attempt,
            "migration_started"
        );
        for step in first_step..migration.steps {
            let step_started = Instant::now();
            if let Err(error) = self
                .migrator
                .run_step(
                    target,
                    migration.number,
                    step,
                    self.clock.now().to_whole_seconds(),
                )
                .await
            {
                return Err(self
                    .step_failed(
                        target,
                        database,
                        schema.version,
                        expected,
                        migration,
                        &error,
                    )
                    .await);
            }
            tracing::debug!(
                target: MIGRATION_LOG,
                database,
                migration = migration.number,
                step,
                steps_total = migration.steps,
                duration_ms = elapsed_ms(step_started),
                "migration_step"
            );
        }
        self.migrator
            .complete_migration(
                target,
                migration.number,
                self.clock.now().to_whole_seconds(),
            )
            .await
            .map_err(|e| migration_data_failure(database, "complete_migration", &e))?;
        tracing::info!(
            target: MIGRATION_LOG,
            database,
            migration = migration.number,
            migration_name = migration.name,
            app_version = migration.app_version,
            attempt,
            duration_ms = elapsed_ms(started),
            "migration_applied"
        );
        Ok(())
    }

    /// Records a failed step in `schema_migrations` (summary truncated to the column) and
    /// writes `migration_failed`, the last line of the run (D21, D22).
    async fn step_failed(
        &self,
        target: &SchemaTarget,
        database: &str,
        from_version: u16,
        expected: u16,
        migration: &MigrationDescription,
        error: &MigrationStepError,
    ) -> BusinessError {
        let summary = failure_summary(error);
        if let Err(record) = self
            .migrator
            .record_failure(
                target,
                migration.number,
                truncate_utf8(&summary, LAST_ERROR_MAX_BYTES),
            )
            .await
        {
            // Only the log records the failure (database-schema.md, History).
            tracing::warn!(
                target: MIGRATION_LOG,
                database,
                migration = migration.number,
                error = %record,
                "the migration failure could not be recorded in schema_migrations"
            );
        }
        // D20: the database is left at the last completed step of this migration.
        let state_left = format!(
            "version {}, step {}",
            migration.number.saturating_sub(1),
            error.step
        );
        tracing::error!(
            target: MIGRATION_LOG,
            database,
            app_version = APP_VERSION,
            from_version,
            target_version = expected,
            migration = migration.number,
            migration_name = migration.name,
            migration_app_version = migration.app_version,
            step = error.step,
            steps_total = migration.steps,
            step_kind = error.step_kind.map(step_kind_name),
            statement = error.statement.as_str(),
            db_error_code = error.db_error_code,
            sqlstate = error.sqlstate.as_deref(),
            db_message = error.message.as_str(),
            transaction = error.step_kind.map(step_transaction),
            state_left,
            remediation = FAILED_REMEDIATION,
            summary = summary.as_str(),
            "migration_failed"
        );
        startup_failure("A schema migration step failed.")
    }

    /// Step 6: every database is at the expected version of its catalogue (D23); then
    /// `schema_check_complete`.
    async fn check_versions(
        &self,
        targets: &[SchemaTarget],
        started: Instant,
    ) -> Result<(), BusinessError> {
        let mut versions = String::new();
        for target in targets {
            let database = database_name(target);
            let expected = self
                .migrator
                .catalogue(catalogue_kind(target))
                .expected_version;
            let found = match self.inspect(target, &database).await? {
                SchemaState::Versioned(schema) if schema.step == 0 => Some(schema.version),
                _ => None,
            };
            if found != Some(expected) {
                tracing::error!(
                    target: MIGRATION_LOG,
                    database,
                    found_version = found,
                    expected_version = expected,
                    "a database is not at the expected schema version after the migrations"
                );
                return Err(startup_failure(
                    "A database is not at the expected schema version.",
                ));
            }
            if !versions.is_empty() {
                versions.push_str(", ");
            }
            let _ = write!(versions, "{database} {expected}");
        }
        tracing::info!(
            target: MIGRATION_LOG,
            databases = versions,
            central_expected_version = self.migrator.catalogue(CatalogueKind::Central).expected_version,
            project_expected_version = self.migrator.catalogue(CatalogueKind::Project).expected_version,
            duration_ms = elapsed_ms(started),
            "schema_check_complete"
        );
        Ok(())
    }

    /// Every project in `state`, in ascending id.
    async fn projects_in(&self, state: ProjectState) -> Result<Vec<Project>, BusinessError> {
        let repository = self.central.projects();
        let filter = ProjectFilter { state: Some(state) };
        all_pages(|request| {
            let filter = &filter;
            async move { projects::list::<B, R::Projects>(repository, None, filter, &request).await }
        })
        .await
        .map_err(from_op)
    }

    /// Step 4: every project left in `provisioning` is rolled back and every project left in
    /// `deleting` is completed from deletion step 2: grants revoked, database dropped if it
    /// exists, row deleted; no audit entry (data-integrity-and-concurrency.md, Project
    /// provisioning and deletion). One instance runs at a time (A1), so each belongs to a
    /// crashed sequence.
    async fn recover(&self) -> Result<(), BusinessError> {
        for state in [ProjectState::Provisioning, ProjectState::Deleting] {
            for project in self.projects_in(state).await? {
                self.recover_project(&project).await?;
            }
        }
        Ok(())
    }

    /// The recovery of one project; every step is idempotent, so a crash here is resumed by
    /// the next start (D16).
    async fn recover_project(&self, project: &Project) -> Result<(), BusinessError> {
        let name = project.name();
        tracing::warn!(
            project = name.as_str(),
            state = project.state().as_db_str(),
            "recovering a project left by an interrupted sequence"
        );
        self.provisioner
            .revoke_grants(name)
            .await
            .map_err(|e| recovery_failure(project, "revoke_grants", &e))?;
        self.provisioner
            .drop_database(name)
            .await
            .map_err(|e| recovery_failure(project, "drop_database", &e))?;
        let central = &*self.central;
        let id = project.id;
        let state = project.state();
        TxRunner::<B, D>::new(&*self.source)
            .run(|mut tx| async move {
                let result = async {
                    let locked = projects::get_locked::<B, R::Projects>(
                        central.projects(),
                        &mut tx,
                        &id,
                        LockMode::Exclusive,
                    )
                    .await?;
                    if locked.is_some_and(|p| p.state() == state) {
                        projects::delete::<B, R::Projects>(central.projects(), &mut tx, &id)
                            .await?;
                    }
                    Ok(())
                }
                .await;
                (tx, result)
            })
            .await?;
        tracing::info!(
            project = name.as_str(),
            state = state.as_db_str(),
            "project recovered"
        );
        Ok(())
    }
}

// ---------------------------------------------------------------------------------------------
// Periodic parts (architecture.md, Periodic tasks)
// ---------------------------------------------------------------------------------------------

/// `now` minus `duration`, in whole seconds; the earliest date-time when the difference is not
/// representable (no row or file is that old, so nothing passes the limit).
fn before(now: UtcDateTime, duration: Duration) -> UtcDateTime {
    i64::try_from(duration.as_secs())
        .ok()
        .and_then(|seconds| now.get().checked_sub(time::Duration::seconds(seconds)))
        .and_then(UtcDateTime::from_whole_seconds)
        .or_else(|| UtcDateTime::from_whole_seconds(PrimitiveDateTime::MIN))
        .unwrap_or(now)
}

/// The key of a photo directory file name: `<key>` or `<key>.tmp`.
const fn photo_key(name: &PhotoFileName) -> &PhotoKey {
    match name {
        PhotoFileName::Photo(key) | PhotoFileName::Temporary(key) => key,
    }
}

impl<B, D, C, R, G, M, V, P> MaintenanceService<B, D, C, R, G, M, V, P>
where
    B: IDataBackend,
    D: IDataSource<B>,
    C: IClock,
    R: ICentralRepositories<B>,
    G: IInstanceGuard<B>,
    M: ISchemaMigrator<B>,
    V: IProjectProvisioner<B>,
    P: IPhotoStore,
{
    /// The session purge: one `DELETE` of the sessions whose `lastseendt` is older than the
    /// idle timeout or whose `createddt` is older than the absolute timeout (security.md SE2).
    /// Idempotent.
    async fn purge(&self) -> Result<(), BusinessError> {
        let instant = self.clock.now();
        let now = instant.to_whole_seconds();
        let idle_before = before(now, self.settings.session_idle_timeout);
        let created_before = before(now, self.settings.session_absolute_timeout);
        let deleted = calls::delete_expired_sessions::<B, R::Sessions>(
            self.central.sessions(),
            idle_before,
            created_before,
        )
        .await
        .map_err(from_op)?;
        tracing::info!(deleted, "session purge completed");
        Ok(())
    }

    /// The login code and refresh credential purge: one `DELETE` of the login codes whose
    /// `expiresdt` has passed and one of the replaced refresh credentials issued 30 days ago
    /// or more (architecture.md, Periodic tasks; FR-AUTH-052, FR-AUTH-070). Idempotent.
    async fn purge_login(&self) -> Result<(), BusinessError> {
        let instant = self.clock.now();
        let now = instant.to_whole_seconds();
        let codes = calls::delete_expired_codes::<B, R::AuthCodes>(self.central.auth_codes(), now)
            .await
            .map_err(from_op)?;
        let issued_before = now
            .get()
            .checked_sub(REPLACED_REFRESH_RETENTION)
            .and_then(UtcDateTime::from_whole_seconds)
            .unwrap_or(now);
        let credentials = calls::delete_replaced_refresh::<B, R::RefreshCredentials>(
            self.central.refresh_credentials(),
            issued_before,
        )
        .await
        .map_err(from_op)?;
        tracing::info!(
            codes,
            credentials,
            "login code and refresh credential purge completed"
        );
        Ok(())
    }

    /// The photo sweep: deletes every `<key>` or `<key>.tmp` file whose key is not a current
    /// `users.photo_key` and whose modification time is older than
    /// `PLANNER_PHOTO_DELETE_DELAY`; a file with another name is never listed, so never
    /// touched. The keys are read with a plain read, so no transaction holds locks during the
    /// file calls (L6). Idempotent: a failed deletion is logged, the sweep goes on and the next
    /// run retries it.
    async fn sweep(&self) -> Result<(), BusinessError> {
        let keys: HashSet<PhotoKey> = calls::photo_keys::<B, R::Users>(self.central.users())
            .await
            .map_err(from_op)?
            .into_iter()
            .collect();
        let cutoff = before(
            self.clock.now().to_whole_seconds(),
            self.settings.photo_delete_delay,
        );
        let files = self
            .photos
            .list()
            .await
            .map_err(|e| map_data_error(e, None))?;
        let (mut deleted, mut absent) = (0_u64, 0_u64);
        let mut failure = None;
        for file in files
            .iter()
            .filter(|f| !keys.contains(photo_key(&f.name)) && f.modified < cutoff)
        {
            match self.photos.delete(&file.name).await {
                Ok(true) => deleted += 1,
                // Already gone: nothing left to do.
                Ok(false) => absent += 1,
                Err(error) => {
                    tracing::error!(error = %error, "the photo sweep could not delete a file");
                    failure.get_or_insert(error);
                }
            }
        }
        tracing::info!(
            listed = files.len(),
            deleted,
            absent,
            failed = failure.is_some(),
            "photo sweep completed"
        );
        failure.map_or(Ok(()), |error| Err(map_data_error(error, None)))
    }
}

impl<B, D, C, R, G, M, V, P> IMaintenanceService for MaintenanceService<B, D, C, R, G, M, V, P>
where
    B: IDataBackend,
    D: IDataSource<B>,
    C: IClock,
    R: ICentralRepositories<B>,
    G: IInstanceGuard<B>,
    M: ISchemaMigrator<B>,
    V: IProjectProvisioner<B>,
    P: IPhotoStore,
{
    async fn startup(&self) -> Result<(), BusinessError> {
        self.startup_steps().await?;
        // Step 7: the periodic parts, once.
        self.purge().await?;
        self.purge_login().await?;
        self.sweep().await?;
        // Release pairs with the Acquire load of `readiness`.
        self.started.store(true, Ordering::Release);
        Ok(())
    }

    async fn instance_guard_lost(&self) -> Result<Infallible, BusinessError> {
        // The lock's mutex stays held while waiting: this is awaited after the startup.
        let mut held = self.lock.lock().await;
        let Some(lock) = held.as_mut() else {
            return Err(internal(
                "the instance guard loss was awaited before the lock was acquired",
            ));
        };
        let error = self.guard.lost(lock).await;
        tracing::error!(
            error = %error,
            "the instance lock is lost: the server stops (A10)"
        );
        Err(startup_failure("The instance lock is lost."))
    }

    async fn purge_sessions(&self) -> Result<(), BusinessError> {
        self.purge().await
    }

    async fn purge_login_credentials(&self) -> Result<(), BusinessError> {
        self.purge_login().await
    }

    async fn sweep_photos(&self) -> Result<(), BusinessError> {
        self.sweep().await
    }

    async fn readiness(&self) -> Result<bool, BusinessError> {
        // Acquire pairs with the Release store that marks the startup completed.
        if !self.started.load(Ordering::Acquire) {
            return Ok(false);
        }
        self.source
            .ping()
            .await
            .map_err(|e| map_data_error(e, None))?;
        Ok(true)
    }
}
