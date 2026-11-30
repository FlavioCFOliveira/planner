//! `IProjectProvisioner`: project database DDL (LA12).

use planner_domain::time::UtcDateTime;
use planner_domain::values::ProjectName;

use crate::backend::IDataBackend;
use crate::error::DataError;

/// The DDL of a project database `planner_<project>`, run on the provisioning connection, not
/// the pool (DA1). Every operation is idempotent, so a recovery may repeat it. The sequences that
/// call these operations are business (LA12; data-integrity-and-concurrency.md Project
/// provisioning and deletion).
pub trait IProjectProvisioner<B: IDataBackend>: Send + Sync {
    /// Creates the project database at the expected version of the project catalogue: its
    /// tables, the `schema_version` row (`version` = expected, `step` = 0), one baseline
    /// `schema_migrations` row per catalogue migration, the `project_settings` row (id 1) and
    /// the runtime account's table-level grants (database-schema.md Project creation). `at` is
    /// the UTC date-time written to `applieddt`, `startdt` and `finishdt`.
    fn create(
        &self,
        project: &ProjectName,
        at: UtcDateTime,
    ) -> impl Future<Output = Result<(), DataError>> + Send;

    /// Revokes the runtime account's grants on the project database (database-schema.md
    /// Privileges).
    fn revoke_grants(
        &self,
        project: &ProjectName,
    ) -> impl Future<Output = Result<(), DataError>> + Send;

    /// `DROP DATABASE IF EXISTS` of the project database.
    fn drop_database(
        &self,
        project: &ProjectName,
    ) -> impl Future<Output = Result<(), DataError>> + Send;
}
