//! Creates or drops the reference project database whose schema `make tpl-context` dumps to
//! `.tpl/context/project.json` (architecture.md Code generation CG3).
//!
//! Usage: `setup_reference_project create <project>` or `setup_reference_project drop
//! <project>`, where `<project>` is the reference project name, a constant of the make target.
//!
//! * `create` first removes any database left by an earlier run (`drop`, below), then builds
//!   `planner_<project>` at the expected version of the project catalogue through
//!   `IProjectProvisioner::create`, so the dump always reflects the current catalogue.
//! * `drop` revokes the runtime account's grants on the project database and drops it
//!   (`IProjectProvisioner::revoke_grants`, `drop_database`): table grants survive
//!   `DROP DATABASE` (database-schema.md Privileges). Both steps are idempotent.
//!
//! No `projects` row is written: the database exists only to be dumped.
//!
//! Environment: as `setup_central_schema` (`DATABASE_URL`, an account with the privileges of the
//! provisioning account, for example root; `PLANNER_DB_RUNTIME_USER`, `PLANNER_DB_RUNTIME_HOST`).
//!
//! Development tooling only: the server provisions projects through the business layer.

mod support;

use std::env;
use std::error::Error;

use planner_data::provisioner::IProjectProvisioner;
use planner_data_mariadb::pool::open_provisioning;
use planner_data_mariadb::provisioner::ProjectProvisioner;
use planner_domain::time::UtcDateTime;
use planner_domain::values::ProjectName;

/// The usage line printed on a malformed invocation.
const USAGE: &str = "usage: setup_reference_project create|drop <project>";

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = env::args().skip(1).collect();
    let [action, project] = args.as_slice() else {
        return Err(USAGE.into());
    };
    let project = ProjectName::new(project)
        .map_err(|error| format!("invalid reference project name {project:?}: {error}"))?;
    let create = match action.as_str() {
        "create" => true,
        "drop" => false,
        _ => return Err(USAGE.into()),
    };

    let config = support::config_from_env()?;
    let provisioner = ProjectProvisioner::new(open_provisioning(&config).await?, &config);
    let result = run(&provisioner, &project, create).await;
    provisioner.close().await?;
    result
}

/// Drops the project database of `project`, then, when `create`, builds it afresh.
async fn run(
    provisioner: &ProjectProvisioner,
    project: &ProjectName,
    create: bool,
) -> Result<(), Box<dyn Error>> {
    let name = project.as_str();
    provisioner.revoke_grants(project).await?;
    provisioner.drop_database(project).await?;
    if create {
        provisioner.create(project, UtcDateTime::now()).await?;
        println!("planner: reference project database planner_{name} created");
    } else {
        println!("planner: reference project database planner_{name} dropped");
    }
    Ok(())
}
