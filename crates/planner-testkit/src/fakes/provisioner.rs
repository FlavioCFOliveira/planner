//! Fake of `IProjectProvisioner`: creates, revokes and drops project databases in a
//! [`FakeData`].

use planner_data::error::DataError;
use planner_data::migrator::{
    CatalogueDescription, MigrationHistoryRow, MigrationKind, MigrationStatus, SchemaState,
    VersionedSchema,
};
use planner_data::provisioner::IProjectProvisioner;
use planner_domain::entities::ProjectSettings;
use planner_domain::time::UtcDateTime;
use planner_domain::values::ProjectName;

use super::state::ProjectDb;
use super::{FakeBackend, FakeData, Faults};

/// The fake [`IProjectProvisioner`] (database-schema.md Project creation, Privileges).
///
/// * `create` makes the project database at the expected version of the project catalogue it
///   was built with: `version` = expected, `step` = 0, `applieddt` = `at`, one baseline history
///   row per catalogue migration (`kind = 'baseline'`, `status = 'applied'`, `attempts` = 1,
///   `startdt` = `finishdt` = `at`), the `project_settings` row with no description, and the
///   runtime grants. On an existing database it only restores the runtime grants (idempotent).
/// * `revoke_grants` removes the runtime grants: the project repositories then fail on that
///   database, as the server refuses the runtime account.
/// * `drop_database` removes the database, if any.
#[derive(Debug, Clone)]
pub struct FakeProjectProvisioner {
    data: FakeData,
    catalogue: CatalogueDescription,
    faults: Faults,
}

impl FakeProjectProvisioner {
    /// A provisioner working on `data` that builds databases at the version of `catalogue`
    /// (the project catalogue).
    #[must_use]
    pub fn new(data: &FakeData, catalogue: CatalogueDescription) -> Self {
        Self {
            data: data.clone(),
            catalogue,
            faults: Faults::default(),
        }
    }

    /// Queues `error`: the next call of this fake (any method) returns it instead of running.
    /// Several queued errors are returned by successive calls.
    pub fn fail_next(&self, error: DataError) {
        self.faults.push(error);
    }
}

impl IProjectProvisioner<FakeBackend> for FakeProjectProvisioner {
    async fn create(&self, project: &ProjectName, at: UtcDateTime) -> Result<(), DataError> {
        self.faults.check()?;
        self.data.write(None, |state| {
            if let Some(db) = state.projects.get_mut(project.as_str()) {
                db.grants = true;
                return Ok(());
            }
            let history = self
                .catalogue
                .migrations
                .iter()
                .map(|m| MigrationHistoryRow {
                    version: m.number,
                    name: m.name.to_owned(),
                    app_version: m.app_version.to_owned(),
                    checksum: m.checksum,
                    kind: MigrationKind::Baseline,
                    status: MigrationStatus::Applied,
                    attempts: 1,
                    startdt: at,
                    finishdt: Some(at),
                    last_error: None,
                })
                .collect();
            let mut db = ProjectDb::new(SchemaState::Versioned(VersionedSchema {
                version: self.catalogue.expected_version,
                step: 0,
                applieddt: at,
                history,
            }));
            db.settings = Some(ProjectSettings { desc: None });
            state.projects.insert(project.as_str().to_owned(), db);
            Ok(())
        })
    }

    async fn revoke_grants(&self, project: &ProjectName) -> Result<(), DataError> {
        self.faults.check()?;
        self.data.write(None, |state| {
            if let Some(db) = state.projects.get_mut(project.as_str()) {
                db.grants = false;
            }
            Ok(())
        })
    }

    async fn drop_database(&self, project: &ProjectName) -> Result<(), DataError> {
        self.faults.check()?;
        self.data.write(None, |state| {
            state.projects.remove(project.as_str());
            Ok(())
        })
    }
}
