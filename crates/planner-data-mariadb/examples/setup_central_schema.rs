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

use std::env;
use std::error::Error;

use planner_data::migrator::{CatalogueKind, ISchemaMigrator, SchemaState, SchemaTarget};
use planner_data_mariadb::config::{DEFAULT_PORT, DbAccount, MariaDbConfig};
use planner_data_mariadb::migrator::SchemaMigrator;
use planner_data_mariadb::pool::open_migration;
use planner_domain::time::UtcDateTime;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn Error>> {
    let url = required("DATABASE_URL")?;
    let runtime_user = required("PLANNER_DB_RUNTIME_USER")?;
    let runtime_host = required("PLANNER_DB_RUNTIME_HOST")?;
    let target = DatabaseUrl::parse(&url)?;

    // Only the migration connection is opened; the runtime account is used for its name in the
    // GRANT steps, and the provisioning account is not used.
    let account = DbAccount {
        user: target.user,
        password: target.password,
    };
    let runtime = DbAccount {
        user: runtime_user,
        password: String::new(),
    };
    let mut config =
        MariaDbConfig::new(target.host, runtime, runtime_host, account.clone(), account);
    config.port = target.port;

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

/// The value of the environment variable `name`.
fn required(name: &str) -> Result<String, Box<dyn Error>> {
    env::var(name).map_err(|_| format!("{name} is required").into())
}

/// The parts of `DATABASE_URL` the migration connection needs.
struct DatabaseUrl {
    host: String,
    port: u16,
    user: String,
    password: String,
}

impl DatabaseUrl {
    /// Parses `mysql://<user>[:<password>]@<host>[:<port>][/<database>][?<options>]` (also
    /// `mariadb://`); the user and password are percent-decoded, the database and options are
    /// ignored (every catalogue statement names its database, DA2).
    fn parse(url: &str) -> Result<Self, Box<dyn Error>> {
        let invalid =
            || "DATABASE_URL is not mysql://user:password@host[:port]/database".to_owned();
        let rest = url
            .strip_prefix("mysql://")
            .or_else(|| url.strip_prefix("mariadb://"))
            .ok_or_else(invalid)?;
        let authority = rest.split(['/', '?']).next().unwrap_or_default();
        let (userinfo, hostport) = authority.rsplit_once('@').ok_or_else(invalid)?;
        let (user, password) = userinfo.split_once(':').unwrap_or((userinfo, ""));
        let (host, port) = match hostport.strip_prefix('[') {
            Some(bracketed) => {
                let (host, after) = bracketed.split_once(']').ok_or_else(invalid)?;
                (host, after.strip_prefix(':'))
            }
            None => match hostport.rsplit_once(':') {
                Some((host, port)) => (host, Some(port)),
                None => (hostport, None),
            },
        };
        if host.is_empty() || user.is_empty() {
            return Err(invalid().into());
        }
        let port = match port {
            Some(port) => port.parse().map_err(|_| invalid())?,
            None => DEFAULT_PORT,
        };
        Ok(Self {
            host: host.to_owned(),
            port,
            user: percent_decode(user).ok_or_else(invalid)?,
            password: percent_decode(password).ok_or_else(invalid)?,
        })
    }
}

/// `text` with every `%XX` replaced by its byte; `None` when an escape is malformed or the
/// result is not UTF-8.
fn percent_decode(text: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((&first, tail)) = rest.split_first() {
        if first == b'%' {
            let [high, low, ..] = tail else {
                return None;
            };
            let digit = |byte: u8| char::from(byte).to_digit(16);
            let value = digit(*high)? * 16 + digit(*low)?;
            bytes.push(u8::try_from(value).ok()?);
            rest = &tail[2..];
        } else {
            bytes.push(first);
            rest = tail;
        }
    }
    String::from_utf8(bytes).ok()
}
