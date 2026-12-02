//! Support shared by the schema, privilege, migrator and provisioner integration tests of this
//! crate: configuration from a `planner-testkit` database set, direct account connections, the
//! migrator steps a test drives, and an `information_schema` dump for schema comparisons.
//!
//! Each test binary uses only part of this module.
#![allow(dead_code)]

use planner_data::migrator::{CatalogueKind, ISchemaMigrator, SchemaTarget};
use planner_data_mariadb::config::{DbAccount, MariaDbConfig};
use planner_data_mariadb::migrator::SchemaMigrator;
use planner_data_mariadb::pool::open_migration;
use planner_data_mariadb::provisioner::ProjectProvisioner;
use planner_domain::time::UtcDateTime;
use planner_domain::values::ProjectName;
use planner_testkit::mariadb::{Account, DbSet, ROOT_PASSWORD};
use sqlx::mysql::{MySqlConnection, MySqlDatabaseError};
use sqlx::{AssertSqlSafe, Connection as _};

/// MariaDB `ER_TABLEACCESS_DENIED_ERROR`: a command denied on a table.
pub const TABLE_ACCESS_DENIED: u16 = 1142;

/// The data layer configuration of `set` (LA25).
pub fn config(set: &DbSet) -> MariaDbConfig {
    let account = |account: &Account| DbAccount {
        user: account.user.clone(),
        password: account.password.clone(),
    };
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

/// A plain connection of `account`, outside the data layer.
pub async fn connect(set: &DbSet, account: &Account) -> MySqlConnection {
    MySqlConnection::connect(&set.url(account))
        .await
        .unwrap_or_else(|error| panic!("connect as {}: {error}", account.user))
}

/// A root connection to the server of `set`.
pub async fn root(set: &DbSet) -> MySqlConnection {
    let url = format!("mysql://root:{ROOT_PASSWORD}@{}:{}", set.host, set.port);
    MySqlConnection::connect(&url)
        .await
        .expect("connect as root")
}

/// The number of server sessions of `user`, from `information_schema.PROCESSLIST`, once it
/// has settled: a closed connection's session leaves the list shortly after the client's
/// `COM_QUIT`, so the count is polled until it is 0, for at most 5 s.
pub async fn sessions_of(root: &mut MySqlConnection, user: &str) -> i64 {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        let count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM information_schema.PROCESSLIST WHERE USER = ?",
        )
        .bind(user)
        .fetch_one(&mut *root)
        .await
        .expect("count PROCESSLIST sessions");
        if count == 0 || std::time::Instant::now() >= deadline {
            return count;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
}

/// Runs `sql` on `conn` (text protocol), panicking on error.
pub async fn exec(conn: &mut MySqlConnection, sql: &str) {
    sqlx::raw_sql(AssertSqlSafe(sql))
        .execute(&mut *conn)
        .await
        .unwrap_or_else(|error| panic!("{sql}: {error}"));
}

/// Runs `sql` on `conn` and returns the MariaDB error number of its failure, `None` when it
/// succeeds.
pub async fn try_exec(conn: &mut MySqlConnection, sql: &str) -> Option<u16> {
    match sqlx::raw_sql(AssertSqlSafe(sql)).execute(&mut *conn).await {
        Ok(_) => None,
        Err(error) => Some(
            error_number(&error).unwrap_or_else(|| panic!("{sql}: not a server error: {error}")),
        ),
    }
}

/// The MariaDB error number of a server error.
pub fn error_number(error: &sqlx::Error) -> Option<u16> {
    match error {
        sqlx::Error::Database(db) => db
            .try_downcast_ref::<MySqlDatabaseError>()
            .map(MySqlDatabaseError::number),
        _ => None,
    }
}

/// A single `i64` value of `sql`.
pub async fn scalar(conn: &mut MySqlConnection, sql: &str) -> i64 {
    sqlx::query_scalar(AssertSqlSafe(sql))
        .fetch_one(&mut *conn)
        .await
        .unwrap_or_else(|error| panic!("{sql}: {error}"))
}

/// A validated project name.
pub fn project(name: &str) -> ProjectName {
    ProjectName::new(name).expect("valid project name")
}

/// A schema migrator on a new migration connection.
pub async fn migrator(config: &MariaDbConfig) -> SchemaMigrator {
    let connection = open_migration(config)
        .await
        .expect("open the migration connection");
    SchemaMigrator::new(connection, config)
}

/// A project provisioner of the provisioning account; it opens one connection per operation.
pub fn provisioner(config: &MariaDbConfig) -> ProjectProvisioner {
    ProjectProvisioner::new(config)
}

/// The catalogue kind of `target`.
pub fn kind_of(target: &SchemaTarget) -> CatalogueKind {
    match target {
        SchemaTarget::Central => CatalogueKind::Central,
        SchemaTarget::Project(_) => CatalogueKind::Project,
    }
}

/// The number of steps of migration `number` of `target`'s catalogue.
pub fn steps_of(migrator: &SchemaMigrator, target: &SchemaTarget, number: u16) -> u16 {
    migrator
        .catalogue(kind_of(target))
        .migrations
        .iter()
        .find(|migration| migration.number == number)
        .expect("migration in the catalogue")
        .steps
}

/// Starts migration `number` and runs its steps `from..to`, without completing it.
pub async fn run_steps(
    migrator: &SchemaMigrator,
    target: &SchemaTarget,
    number: u16,
    from: u16,
    to: u16,
) {
    migrator
        .start_migration(target, number, UtcDateTime::now())
        .await
        .expect("start_migration");
    for step in from..to {
        migrator
            .run_step(target, number, step, UtcDateTime::now())
            .await
            .unwrap_or_else(|error| panic!("run_step {number}/{step}: {error}"));
    }
}

/// Starts migration `number`, runs its steps from `from` to the end and completes it.
pub async fn finish_migration(
    migrator: &SchemaMigrator,
    target: &SchemaTarget,
    number: u16,
    from: u16,
) {
    let steps = steps_of(migrator, target, number);
    run_steps(migrator, target, number, from, steps).await;
    migrator
        .complete_migration(target, number, UtcDateTime::now())
        .await
        .expect("complete_migration");
}

/// Applies every migration of `target`'s catalogue after `version`, from the start.
pub async fn migrate_from(migrator: &SchemaMigrator, target: &SchemaTarget, version: u16) {
    let expected = migrator.catalogue(kind_of(target)).expected_version;
    for number in version + 1..=expected {
        finish_migration(migrator, target, number, 0).await;
    }
}

/// The initial setup of the empty central database (D26): bootstrap, then migrations 1 …
/// expected.
pub async fn setup_central(migrator: &SchemaMigrator) {
    migrator
        .bootstrap(UtcDateTime::now())
        .await
        .expect("bootstrap");
    migrate_from(migrator, &SchemaTarget::Central, 0).await;
}

/// Creates the project database `planner_<name>` at version 0, ready for project migration 1,
/// as the migration account: the database with the D3 defaults, the two bookkeeping tables
/// copied from the bootstrapped central database, and the row `version = 0, step = 0`.
pub async fn project_at_version_zero(migration: &mut MySqlConnection, name: &str) {
    let database = format!("planner_{name}");
    exec(
        migration,
        &planner_data_mariadb::catalogue::create_database_statement(&project(name)),
    )
    .await;
    for table in ["schema_version", "schema_migrations"] {
        exec(
            migration,
            &format!("CREATE TABLE IF NOT EXISTS `{database}`.`{table}` LIKE `planner`.`{table}`"),
        )
        .await;
    }
    exec(
        migration,
        &format!(
            "INSERT INTO `{database}`.`schema_version` (id, version, step, applieddt) \
             VALUES (1, 0, 0, UTC_TIMESTAMP())"
        ),
    )
    .await;
}

/// The structure of `database` as `information_schema` reports it, plus the table grants of
/// `runtime_user`, one line per fact in a fixed order. The database's own name is replaced by
/// `<self>`, so two project databases compare equal when their structures are.
pub async fn schema_dump(
    root: &mut MySqlConnection,
    database: &str,
    runtime_user: &str,
) -> Vec<String> {
    const QUERIES: [(&str, &str); 8] = [
        (
            "schema",
            "SELECT CONCAT_WS('|', DEFAULT_CHARACTER_SET_NAME, DEFAULT_COLLATION_NAME) \
             FROM information_schema.SCHEMATA WHERE SCHEMA_NAME = ?",
        ),
        (
            "table",
            "SELECT CONCAT_WS('|', TABLE_NAME, TABLE_TYPE, IFNULL(ENGINE, 'NULL'), \
             IFNULL(TABLE_COLLATION, 'NULL')) \
             FROM information_schema.TABLES WHERE TABLE_SCHEMA = ? ORDER BY TABLE_NAME",
        ),
        (
            "column",
            "SELECT CONCAT_WS('|', TABLE_NAME, ORDINAL_POSITION, COLUMN_NAME, COLUMN_TYPE, \
             IS_NULLABLE, IFNULL(COLUMN_DEFAULT, 'NULL'), IFNULL(CHARACTER_SET_NAME, 'NULL'), \
             IFNULL(COLLATION_NAME, 'NULL'), EXTRA) \
             FROM information_schema.COLUMNS WHERE TABLE_SCHEMA = ? \
             ORDER BY TABLE_NAME, ORDINAL_POSITION",
        ),
        (
            "index",
            "SELECT CONCAT_WS('|', TABLE_NAME, INDEX_NAME, SEQ_IN_INDEX, COLUMN_NAME, NON_UNIQUE, \
             IFNULL(SUB_PART, 'NULL'), INDEX_TYPE) \
             FROM information_schema.STATISTICS WHERE TABLE_SCHEMA = ? \
             ORDER BY TABLE_NAME, INDEX_NAME, SEQ_IN_INDEX",
        ),
        (
            "constraint",
            "SELECT CONCAT_WS('|', TABLE_NAME, CONSTRAINT_NAME, CONSTRAINT_TYPE) \
             FROM information_schema.TABLE_CONSTRAINTS WHERE CONSTRAINT_SCHEMA = ? \
             ORDER BY TABLE_NAME, CONSTRAINT_NAME, CONSTRAINT_TYPE",
        ),
        (
            "check",
            "SELECT CONCAT_WS('|', TABLE_NAME, CONSTRAINT_NAME, CHECK_CLAUSE) \
             FROM information_schema.CHECK_CONSTRAINTS WHERE CONSTRAINT_SCHEMA = ? \
             ORDER BY TABLE_NAME, CONSTRAINT_NAME",
        ),
        (
            "foreign_key",
            "SELECT CONCAT_WS('|', TABLE_NAME, CONSTRAINT_NAME, REFERENCED_TABLE_NAME, \
             UPDATE_RULE, DELETE_RULE) \
             FROM information_schema.REFERENTIAL_CONSTRAINTS WHERE CONSTRAINT_SCHEMA = ? \
             ORDER BY TABLE_NAME, CONSTRAINT_NAME",
        ),
        (
            "key_column",
            "SELECT CONCAT_WS('|', TABLE_NAME, CONSTRAINT_NAME, ORDINAL_POSITION, COLUMN_NAME, \
             IFNULL(REFERENCED_TABLE_SCHEMA, 'NULL'), IFNULL(REFERENCED_TABLE_NAME, 'NULL'), \
             IFNULL(REFERENCED_COLUMN_NAME, 'NULL')) \
             FROM information_schema.KEY_COLUMN_USAGE WHERE CONSTRAINT_SCHEMA = ? \
             ORDER BY TABLE_NAME, CONSTRAINT_NAME, ORDINAL_POSITION",
        ),
    ];
    let mut dump = Vec::new();
    for (label, query) in QUERIES {
        let rows: Vec<String> = sqlx::query_scalar(query)
            .bind(database)
            .fetch_all(&mut *root)
            .await
            .unwrap_or_else(|error| panic!("dump {label} of {database}: {error}"));
        dump.extend(rows.into_iter().map(|row| format!("{label}|{row}")));
    }
    for grant in table_grants(root, database, runtime_user).await {
        dump.push(format!("grant|{grant}"));
    }
    let own = format!("|{database}|");
    dump.into_iter()
        .map(|line| line.replace(&own, "|<self>|"))
        .collect()
}

/// The table grants of `user` on `database` (`mysql.tables_priv`), as
/// `table|host|privileges|column privileges`, ordered by table.
pub async fn table_grants(root: &mut MySqlConnection, database: &str, user: &str) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT CONCAT_WS('|', Table_name, Host, Table_priv, Column_priv) \
         FROM mysql.tables_priv WHERE Db = ? AND User = ? ORDER BY Table_name",
    )
    .bind(database)
    .bind(user)
    .fetch_all(&mut *root)
    .await
    .unwrap_or_else(|error| panic!("table grants on {database}: {error}"))
}

/// The number of `mysql.tables_priv` rows of `database`, any account.
pub async fn table_grant_rows(root: &mut MySqlConnection, database: &str) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM mysql.tables_priv WHERE Db = ?")
        .bind(database)
        .fetch_one(&mut *root)
        .await
        .expect("count tables_priv rows")
}
