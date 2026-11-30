//! The LA19 validation rules against the live schema (testing.md Layer tests › Data;
//! architecture.md Code generation CG4, CG6, CG9).
//!
//! The column rules of `planner_data_mariadb::validation` are generated from the committed schema
//! dumps, and the CI dump check (`make tpl-context-check`, CG4) proves those dumps equal the
//! schema the catalogues build; together they replace a column-by-column comparison of the rules
//! with `information_schema` (testing.md). What this test still proves against a schema built by
//! `SchemaMigrator` (central) and `ProjectProvisioner` (project) on MariaDB 11.8:
//!
//! * every table has one `TableRules` and every `TableRules` a table;
//! * every `CHECK` of `information_schema.CHECK_CONSTRAINTS` is enforced by exactly one named
//!   rule, matched by constraint name across the generated column checks and the hand-written
//!   row checks (`row_checks`, CG9), and every named rule is a live `CHECK`;
//! * a generated column check has the clause shape its `CheckKind` stands for.

use std::collections::{BTreeMap, BTreeSet};

use planner_data::migrator::{ISchemaMigrator, SchemaTarget};
use planner_data::provisioner::IProjectProvisioner;
use planner_data_mariadb::catalogue::CENTRAL_CATALOGUE;
use planner_data_mariadb::config::{DbAccount, MariaDbConfig};
use planner_data_mariadb::migrator::SchemaMigrator;
use planner_data_mariadb::pool::{open_migration, open_provisioning};
use planner_data_mariadb::provisioner::ProjectProvisioner;
use planner_data_mariadb::validation::{CENTRAL_TABLES, CheckKind, PROJECT_TABLES, TableRules};
use planner_domain::time::UtcDateTime;
use planner_domain::values::ProjectName;
use planner_testkit::mariadb::{Account, DbSet, TestMariaDb};
use sqlx::mysql::MySqlConnection;
use sqlx::{AssertSqlSafe, Connection as _};
use tokio::sync::OnceCell;

/// The provisioned project database.
const PROJECT_DATABASE: &str = "planner_validation";

/// The database set of this binary: `planner` migrated to the expected version and
/// `planner_validation` provisioned. It keeps the testkit lock for the life of the binary.
static SET: OnceCell<DbSet> = OnceCell::const_new();

async fn set() -> &'static DbSet {
    SET.get_or_init(|| async {
        let set = TestMariaDb::fresh_set().await;
        let config = config(&set);
        migrate_central(&config).await;
        provision(&config).await;
        set
    })
    .await
}

fn account(account: &Account) -> DbAccount {
    DbAccount {
        user: account.user.clone(),
        password: account.password.clone(),
    }
}

/// The data-layer configuration of `set` (LA25).
fn config(set: &DbSet) -> MariaDbConfig {
    let mut config = MariaDbConfig::new(
        set.host.clone(),
        account(&set.runtime),
        set.account_host.clone(),
        account(&set.provisioning),
        account(&set.migration),
    );
    config.port = set.port;
    config
}

/// Brings the empty `planner` to the expected version through `SchemaMigrator` (D26).
async fn migrate_central(config: &MariaDbConfig) {
    let migrator = SchemaMigrator::new(
        open_migration(config).await.expect("migration connection"),
        config,
    );
    let central = SchemaTarget::Central;
    migrator
        .bootstrap(UtcDateTime::now())
        .await
        .expect("bootstrap");
    for migration in CENTRAL_CATALOGUE {
        let steps = u16::try_from(migration.steps.len()).expect("step count");
        migrator
            .start_migration(&central, migration.number, UtcDateTime::now())
            .await
            .expect("start migration");
        for step in 0..steps {
            migrator
                .run_step(&central, migration.number, step, UtcDateTime::now())
                .await
                .unwrap_or_else(|error| {
                    panic!("migration {} step {step}: {error}", migration.number)
                });
        }
        migrator
            .complete_migration(&central, migration.number, UtcDateTime::now())
            .await
            .expect("complete migration");
    }
    migrator.close().await.expect("close migrator");
}

/// Builds `planner_validation` through `ProjectProvisioner`.
async fn provision(config: &MariaDbConfig) {
    let project = ProjectName::new("validation").expect("valid project name");
    let provisioner = ProjectProvisioner::new(
        open_provisioning(config)
            .await
            .expect("provisioning connection"),
        config,
    );
    provisioner
        .create(&project, UtcDateTime::now())
        .await
        .expect("provision the project");
    provisioner.close().await.expect("close provisioner");
}

/// A migration-account connection, which may read `information_schema` of both databases.
async fn connect() -> MySqlConnection {
    let set = set().await;
    MySqlConnection::connect(&set.url(&set.migration))
        .await
        .expect("connect")
}

/// The table names of `database`.
async fn live_tables(conn: &mut MySqlConnection, database: &str) -> BTreeSet<String> {
    sqlx::query_scalar(AssertSqlSafe(
        "SELECT TABLE_NAME FROM information_schema.TABLES WHERE TABLE_SCHEMA = ?",
    ))
    .bind(database)
    .fetch_all(&mut *conn)
    .await
    .expect("read information_schema.TABLES")
    .into_iter()
    .collect()
}

/// `(table, constraint) -> clause` of every `CHECK` of `database`.
async fn live_checks(
    conn: &mut MySqlConnection,
    database: &str,
) -> BTreeMap<(String, String), String> {
    let rows: Vec<(String, String, String)> = sqlx::query_as(AssertSqlSafe(
        "SELECT TABLE_NAME, CONSTRAINT_NAME, CHECK_CLAUSE FROM information_schema.CHECK_CONSTRAINTS \
         WHERE CONSTRAINT_SCHEMA = ?",
    ))
    .bind(database)
    .fetch_all(&mut *conn)
    .await
    .expect("read information_schema.CHECK_CONSTRAINTS");
    rows.into_iter()
        .map(|(table, name, clause)| ((table, name), clause))
        .collect()
}

/// `(table, constraint)` of every named `CHECK` rule of `tables`: the generated column checks and
/// the hand-written row checks. Panics when a table names one constraint twice.
fn rule_checks(tables: &[&TableRules]) -> BTreeSet<(String, String)> {
    let mut checks = BTreeSet::new();
    for rules in tables {
        let names = rules
            .columns
            .iter()
            .filter_map(|column| column.check.map(|check| check.constraint))
            .chain(rules.row_checks.iter().copied());
        for name in names {
            assert!(
                checks.insert((rules.table.to_owned(), name.to_owned())),
                "{}: rule {name} listed twice",
                rules.table
            );
        }
    }
    checks
}

/// `clause` in lower case without backquotes and white space, as MariaDB stores it normalised.
fn compact(clause: &str) -> String {
    clause
        .chars()
        .filter(|c| *c != '`' && !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect()
}

/// The compact clause of a generated `kind` check on `column` (CG9 shapes).
fn shape(kind: CheckKind, column: &str) -> String {
    match kind {
        CheckKind::NotEmpty => format!("{column}<>''"),
        CheckKind::NullOrNotEmpty => format!("{column}isnullor{column}<>''"),
        CheckKind::Boolean => format!("{column}in(0,1)"),
    }
}

/// Every table of `database` has rules and every rule a table; every live `CHECK` is one named
/// rule and every named rule a live `CHECK`; generated column checks have their clause shape.
async fn assert_rules_mirror(database: &str, tables: &[&TableRules]) {
    let mut conn = connect().await;

    let live = live_tables(&mut conn, database).await;
    let ruled: BTreeSet<String> = tables.iter().map(|rules| rules.table.to_owned()).collect();
    assert_eq!(
        ruled.len(),
        tables.len(),
        "{database}: one TableRules per table"
    );
    assert_eq!(
        ruled, live,
        "{database}: tables with rules against live tables"
    );

    let checks = live_checks(&mut conn, database).await;
    let named = rule_checks(tables);
    let live_names: BTreeSet<(String, String)> = checks.keys().cloned().collect();
    let missing: Vec<_> = live_names.difference(&named).collect();
    let stale: Vec<_> = named.difference(&live_names).collect();
    assert!(
        missing.is_empty() && stale.is_empty(),
        "{database}: CHECKs without a rule {missing:?}; rules without a CHECK {stale:?}"
    );

    for rules in tables {
        for column in rules.columns {
            let Some(check) = column.check else { continue };
            let key = (rules.table.to_owned(), check.constraint.to_owned());
            assert_eq!(
                compact(&checks[&key]),
                shape(check.kind, column.name),
                "{database}.{}: clause of {} against {:?}",
                rules.table,
                check.constraint,
                check.kind
            );
        }
    }
}

#[tokio::test]
async fn central_rules_mirror_the_live_checks() {
    assert_rules_mirror("planner", CENTRAL_TABLES).await;
}

#[tokio::test]
async fn project_rules_mirror_the_live_checks() {
    assert_rules_mirror(PROJECT_DATABASE, PROJECT_TABLES).await;
}
