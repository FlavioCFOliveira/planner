//! Loads the central schema into the database of `DATABASE_URL`, for the offline query checks
//! of DA3 (`cargo sqlx prepare`), locally and in CI (`make sqlx-schema`).
//!
//! It runs the `SchemaMigrator` bootstrap (D26) and every step of `CENTRAL_CATALOGUE` up to
//! `CENTRAL_SCHEMA_VERSION`, resuming where a previous run stopped; on a database already at the
//! expected version it changes nothing. The GRANT steps name the runtime account
//! `'<PLANNER_DB_RUNTIME_USER>'@'<PLANNER_DB_RUNTIME_HOST>'`, which must exist
//! (`deploy/sql/accounts.sql`, O9, D19).
//!
//! Environment:
//!
//! * `DATABASE_URL`: `mysql://<user>:<password>@<host>[:<port>]/<database>`, an account with the
//!   privileges of the migration account (database-schema.md Privileges), for example root;
//! * `PLANNER_DB_RUNTIME_USER`, `PLANNER_DB_RUNTIME_HOST`: the runtime account.
//!
//! Development tooling only: the server runs the same steps through the Maintenance unit.

mod support;

use std::error::Error;

use planner_data::migrator::{CatalogueKind, ISchemaMigrator, SchemaState, SchemaTarget};
use planner_data_mariadb::migrator::SchemaMigrator;
use planner_data_mariadb::pool::open_migration;
use planner_domain::time::UtcDateTime;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn Error>> {
    // Only the migration connection is opened; the runtime account is used for its name in the
    // GRANT steps, and the provisioning account is not used.
    let config = support::config_from_env()?;
    let migrator = SchemaMigrator::new(open_migration(&config).await?, &config);
    let result = migrate_central(&migrator).await;
    migrator.close().await?;
    result
}

/// Brings `planner` to `CENTRAL_SCHEMA_VERSION`, resuming at the recorded step.
async fn migrate_central(migrator: &SchemaMigrator) -> Result<(), Box<dyn Error>> {
    let central = SchemaTarget::Central;
    let (mut version, mut step) = match migrator.inspect(&central).await? {
        SchemaState::Empty | SchemaState::BootstrapInProgress => {
            migrator.bootstrap(UtcDateTime::now()).await?;
            (0, 0)
        }
        SchemaState::Versioned(found) => (found.version, found.step),
        state @ (SchemaState::Unversioned | SchemaState::Absent) => {
            return Err(format!("planner: refused, unknown state {state:?} (D22)").into());
        }
    };

    let catalogue = migrator.catalogue(CatalogueKind::Central);
    if version > catalogue.expected_version {
        return Err(format!(
            "planner: refused, version {version} is newer than {} (D22)",
            catalogue.expected_version
        )
        .into());
    }
    let pending = catalogue
        .migrations
        .iter()
        .filter(move |migration| migration.number > version);
    for migration in pending {
        migrator
            .start_migration(&central, migration.number, UtcDateTime::now())
            .await?;
        for index in step..migration.steps {
            if let Err(error) = migrator
                .run_step(&central, migration.number, index, UtcDateTime::now())
                .await
            {
                migrator
                    .record_failure(&central, migration.number, &error.to_string())
                    .await?;
                return Err(error.into());
            }
        }
        migrator
            .complete_migration(&central, migration.number, UtcDateTime::now())
            .await?;
        println!(
            "planner: migration {} ({}) applied",
            migration.number, migration.name
        );
        version = migration.number;
        step = 0;
    }
    println!("planner: central schema at version {version}");
    Ok(())
}
