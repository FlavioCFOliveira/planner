//! Fake of `ISchemaMigrator`: the schema facts of each database, kept in a [`FakeData`].

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use planner_data::error::DataError;
use planner_data::migrator::{
    CatalogueDescription, CatalogueKind, ISchemaMigrator, MigrationHistoryRow, MigrationKind,
    MigrationStatus, MigrationStepError, SchemaState, SchemaTarget, VersionedSchema,
};
use planner_domain::time::UtcDateTime;

use super::state::State;
use super::{FakeBackend, FakeData, Faults, other};

/// The fake [`ISchemaMigrator`]. It runs no SQL: each call updates the schema facts that
/// [`ISchemaMigrator::inspect`] reports, as database-schema.md D20, D21 and D26 describe.
///
/// * `inspect` reports the state set by the other calls, by
///   [`FakeData::set_schema_state`] and by `create` of [`super::FakeProjectProvisioner`];
///   [`SchemaState::Absent`] for a project whose database does not exist. A new
///   [`FakeData`] reports [`SchemaState::Empty`] for the central database.
/// * `bootstrap` (central): adds the `schema_version` row `version = 0, step = 0`, `applieddt`
///   = `at`, when absent; a versioned database is left unchanged.
/// * `start_migration`, `run_step`, `complete_migration`, `record_failure` need a versioned
///   database and a migration of the target's catalogue; otherwise they fail with
///   `DataError::Other` (`run_step`: a [`MigrationStepError`] with that message).
///   `start_migration` inserts the history row (`kind = 'migration'`, `status = 'running'`,
///   `attempts` = 1, the catalogue's name, version and checksum) or, when it exists, sets
///   `attempts + 1`, `status = 'running'`, `startdt` = `at`. `run_step` sets
///   `step = step + 1` and `applieddt` = `at`. `complete_migration` sets
///   `version + 1`, `step = 0` and the row `status = 'applied'`, `finishdt` = `at`.
///   `record_failure` sets the row `status = 'failed'`, `last_error` = `summary`, whole.
/// * `close` marks the migration connection closed, shared by every clone
///   ([`FakeSchemaMigrator::is_closed`]); every later call other than `catalogue` and `close`
///   fails with `DataError::Other` (`run_step`: a [`MigrationStepError`] with that message).
#[derive(Debug, Clone)]
pub struct FakeSchemaMigrator {
    data: FakeData,
    central: CatalogueDescription,
    project: CatalogueDescription,
    faults: Faults,
    step_faults: Arc<Mutex<VecDeque<MigrationStepError>>>,
    closed: Arc<AtomicBool>,
}

impl FakeSchemaMigrator {
    /// A migrator working on `data` with the `central` and `project` catalogues.
    #[must_use]
    pub fn new(
        data: &FakeData,
        central: CatalogueDescription,
        project: CatalogueDescription,
    ) -> Self {
        Self {
            data: data.clone(),
            central,
            project,
            faults: Faults::default(),
            step_faults: Arc::default(),
            closed: Arc::default(),
        }
    }

    /// Queues `error`: the next call of this fake other than `run_step` returns it instead of
    /// running. Several queued errors are returned by successive calls.
    pub fn fail_next(&self, error: DataError) {
        self.faults.push(error);
    }

    /// Queues `error`: the next `run_step` returns it instead of running.
    pub fn fail_next_step(&self, error: MigrationStepError) {
        self.step_faults
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push_back(error);
    }

    /// Whether `close` has been called on this migrator or a clone of it.
    #[must_use]
    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }

    /// The error of a call after `close`.
    fn check_open(&self) -> Result<(), DataError> {
        if self.is_closed() {
            Err(other("the migration connection is closed"))
        } else {
            Ok(())
        }
    }

    fn catalogue_of(&self, target: &SchemaTarget) -> &CatalogueDescription {
        match target {
            SchemaTarget::Central => &self.central,
            SchemaTarget::Project(_) => &self.project,
        }
    }

    /// Runs `f` on the versioned schema of `target`, for migration `migration` of its
    /// catalogue.
    fn on_versioned<R>(
        &self,
        target: &SchemaTarget,
        migration: u16,
        f: impl FnOnce(
            &mut VersionedSchema,
            &planner_data::migrator::MigrationDescription,
        ) -> Result<R, DataError>,
    ) -> Result<R, DataError> {
        self.check_open()?;
        let description = self
            .catalogue_of(target)
            .migrations
            .iter()
            .find(|m| m.number == migration)
            .ok_or_else(|| other(format!("migration {migration} is not in the catalogue")))?;
        self.data
            .write(None, |state| match schema_mut(state, target)? {
                SchemaState::Versioned(schema) => f(schema, description),
                _ => Err(other("no schema_version row")),
            })
    }
}

/// The schema facts of `target`.
fn schema_mut<'s>(
    state: &'s mut State,
    target: &SchemaTarget,
) -> Result<&'s mut SchemaState, DataError> {
    match target {
        SchemaTarget::Central => Ok(&mut state.central_schema),
        SchemaTarget::Project(project) => state
            .projects
            .get_mut(project.as_str())
            .map(|db| &mut db.schema)
            .ok_or_else(|| other(format!("unknown database planner_{}", project.as_str()))),
    }
}

/// The history row of `migration`.
fn row_mut(
    schema: &mut VersionedSchema,
    migration: u16,
) -> Result<&mut MigrationHistoryRow, DataError> {
    schema
        .history
        .iter_mut()
        .find(|r| r.version == migration)
        .ok_or_else(|| {
            other(format!(
                "no schema_migrations row for migration {migration}"
            ))
        })
}

impl ISchemaMigrator<FakeBackend> for FakeSchemaMigrator {
    async fn inspect(&self, target: &SchemaTarget) -> Result<SchemaState, DataError> {
        self.faults.check()?;
        self.check_open()?;
        self.data.read(None, |state| {
            Ok(match target {
                SchemaTarget::Central => state.central_schema.clone(),
                SchemaTarget::Project(project) => state
                    .projects
                    .get(project.as_str())
                    .map_or(SchemaState::Absent, |db| db.schema.clone()),
            })
        })
    }

    async fn bootstrap(&self, at: UtcDateTime) -> Result<(), DataError> {
        self.faults.check()?;
        self.check_open()?;
        self.data.write(None, |state| {
            if !matches!(state.central_schema, SchemaState::Versioned(_)) {
                state.central_schema = SchemaState::Versioned(VersionedSchema {
                    version: 0,
                    step: 0,
                    applieddt: at,
                    history: Vec::new(),
                });
            }
            Ok(())
        })
    }

    fn database_name(&self, target: &SchemaTarget) -> String {
        match target {
            SchemaTarget::Central => "planner".to_owned(),
            SchemaTarget::Project(project) => format!("planner_{}", project.as_str()),
        }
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
        self.faults.check()?;
        self.on_versioned(target, migration, |schema, description| {
            if let Some(row) = schema.history.iter_mut().find(|r| r.version == migration) {
                row.attempts = row.attempts.saturating_add(1);
                row.status = MigrationStatus::Running;
                row.startdt = at;
            } else {
                schema.history.push(MigrationHistoryRow {
                    version: migration,
                    name: description.name.to_owned(),
                    app_version: description.app_version.to_owned(),
                    checksum: description.checksum,
                    kind: MigrationKind::Migration,
                    status: MigrationStatus::Running,
                    attempts: 1,
                    startdt: at,
                    finishdt: None,
                    last_error: None,
                });
                schema.history.sort_by_key(|r| r.version);
            }
            Ok(())
        })
    }

    async fn run_step(
        &self,
        target: &SchemaTarget,
        migration: u16,
        step: u16,
        at: UtcDateTime,
    ) -> Result<(), MigrationStepError> {
        if let Some(error) = self
            .step_faults
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pop_front()
        {
            return Err(error);
        }
        self.on_versioned(target, migration, |schema, _| {
            schema.step = step.saturating_add(1);
            schema.applieddt = at;
            Ok(())
        })
        .map_err(|e| MigrationStepError {
            database: target.clone(),
            migration,
            step,
            // The fake holds no step definitions, so it reports no kind.
            step_kind: None,
            undone: None,
            statement: String::new(),
            db_error_code: None,
            sqlstate: None,
            message: e.to_string(),
        })
    }

    async fn complete_migration(
        &self,
        target: &SchemaTarget,
        migration: u16,
        at: UtcDateTime,
    ) -> Result<(), DataError> {
        self.faults.check()?;
        self.on_versioned(target, migration, |schema, _| {
            let row = row_mut(schema, migration)?;
            row.status = MigrationStatus::Applied;
            row.finishdt = Some(at);
            schema.version = schema.version.saturating_add(1);
            schema.step = 0;
            Ok(())
        })
    }

    async fn record_failure(
        &self,
        target: &SchemaTarget,
        migration: u16,
        summary: &str,
    ) -> Result<(), DataError> {
        self.faults.check()?;
        self.on_versioned(target, migration, |schema, _| {
            let row = row_mut(schema, migration)?;
            row.status = MigrationStatus::Failed;
            row.last_error = Some(summary.to_owned());
            Ok(())
        })
    }

    async fn close(&self) -> Result<(), DataError> {
        self.faults.check()?;
        // Release: a reader that sees the flag also sees every call made before the close.
        self.closed.store(true, Ordering::Release);
        Ok(())
    }
}
