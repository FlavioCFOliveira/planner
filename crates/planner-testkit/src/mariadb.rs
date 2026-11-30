//! MariaDB 11.8 test container with the required server settings (testing.md T5,
//! `deploy/mariadb/planner.cnf`), and the fresh database set of testing.md › Integration tests.

use std::collections::hash_map::RandomState;
use std::fmt::Write as _;
use std::hash::{BuildHasher, Hasher};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use sqlx::{AssertSqlSafe, Connection, MySqlConnection};
use testcontainers::core::wait::LogWaitStrategy;
use testcontainers::core::{ContainerPort, WaitFor};
use testcontainers::runners::AsyncRunner;
use testcontainers::{ContainerAsync, GenericImage, ImageExt};
use tokio::sync::{Mutex, OnceCell, OwnedMutexGuard};

/// Root password of the test container.
pub const ROOT_PASSWORD: &str = "planner-test-root";

/// Host part given to `deploy/sql/accounts.sql` for the three accounts.
///
/// Clients on the Docker host reach the container through the Docker bridge, whose address the
/// engine assigns, so no fixed host can be named: the same reason as the development
/// environment (operations.md O10).
pub const ACCOUNT_HOST: &str = "%";

/// Label set on every container started by this crate, so leftover containers can be found
/// (`docker ps -a --filter label=planner-testkit`).
pub const CONTAINER_LABEL: &str = "planner-testkit";

/// User names of the three accounts (operations.md O9).
const RUNTIME_USER: &str = "planner_runtime";
const PROVISIONING_USER: &str = "planner_provisioning";
const MIGRATION_USER: &str = "planner_migration";

/// The operator script that creates `planner` (D3) and the three accounts (O9, O12).
const ACCOUNTS_SQL: &str = include_str!("../../../deploy/sql/accounts.sql");

/// Server options of `deploy/mariadb/planner.cnf`, passed as command arguments.
const SERVER_ARGS: [&str; 6] = [
    "--sql-mode=STRICT_TRANS_TABLES,ERROR_FOR_DIVISION_BY_ZERO,NO_AUTO_CREATE_USER,NO_ENGINE_SUBSTITUTION",
    "--max-allowed-packet=64M",
    "--innodb-snapshot-isolation=ON",
    "--max-connections=151",
    "--table-definition-cache=8000",
    "--table-open-cache=8000",
];

/// The container shared by every test of one test binary, and the lock that serialises its
/// users: the accounts are server-wide and `fresh_set` drops every `planner%` database, so two
/// tests cannot use one container at the same time.
struct Shared {
    db: TestMariaDb,
    lock: Arc<Mutex<()>>,
}

static SHARED: OnceCell<Shared> = OnceCell::const_new();

/// A running MariaDB 11.8 container. The container stops when this value is dropped.
pub struct TestMariaDb {
    container: ContainerAsync<GenericImage>,
    host: String,
    port: u16,
}

impl TestMariaDb {
    /// Host on which the container's port 3306 is published.
    #[must_use]
    pub fn host(&self) -> &str {
        &self.host
    }

    /// Host port mapped to the container's port 3306.
    #[must_use]
    pub fn port(&self) -> u16 {
        self.port
    }

    /// `mysql://` URL of the root account.
    #[must_use]
    pub fn root_url(&self) -> String {
        format!("mysql://root:{ROOT_PASSWORD}@{}:{}", self.host, self.port)
    }

    /// The underlying container.
    #[must_use]
    pub fn container(&self) -> &ContainerAsync<GenericImage> {
        &self.container
    }

    /// Returns a fresh database set on the container shared by this test binary.
    ///
    /// The first call of the binary starts the container ([`start_mariadb`]). Every call then,
    /// as root: drops every `planner%` database and the three accounts, and runs
    /// `deploy/sql/accounts.sql` with [`ACCOUNT_HOST`] and new random passwords, which creates
    /// `planner` with the D3 statement and the three accounts with their account-level grants.
    /// No table exists: data tests run the schema migrator themselves.
    ///
    /// The returned [`DbSet`] holds the container's lock until it is dropped, so tests of one
    /// binary that use the database run one at a time. The container is not removed when the
    /// binary exits (a static is never dropped); it carries the label [`CONTAINER_LABEL`].
    ///
    /// # Panics
    ///
    /// Panics when the container cannot start, a root connection fails, or a statement of the
    /// reset or of `accounts.sql` fails: test support fails the test loudly.
    pub async fn fresh_set() -> DbSet {
        let shared = SHARED
            .get_or_init(|| async {
                Shared {
                    db: start_mariadb().await,
                    lock: Arc::new(Mutex::new(())),
                }
            })
            .await;
        let guard = Arc::clone(&shared.lock).lock_owned().await;

        let set = DbSet {
            host: shared.db.host.clone(),
            port: shared.db.port,
            account_host: ACCOUNT_HOST.to_owned(),
            runtime: Account::new(RUNTIME_USER),
            provisioning: Account::new(PROVISIONING_USER),
            migration: Account::new(MIGRATION_USER),
            _guard: guard,
        };
        reset(&shared.db.root_url(), &set).await;
        set
    }
}

/// One database account: user name and password.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    /// User name.
    pub user: String,
    /// Password.
    pub password: String,
}

impl Account {
    fn new(user: &str) -> Self {
        Self {
            user: user.to_owned(),
            password: random_password(),
        }
    }
}

/// A fresh database set: where the server listens and the three accounts created by
/// `deploy/sql/accounts.sql`, as plain values (tests build the data layer's configuration from
/// them).
///
/// Holds the lock of the shared container: drop it at the end of the test.
#[derive(Debug)]
pub struct DbSet {
    /// Host on which the server listens.
    pub host: String,
    /// Port on which the server listens.
    pub port: u16,
    /// Host part of the three accounts, as given to `accounts.sql`
    /// (`PLANNER_DB_RUNTIME_HOST`).
    pub account_host: String,
    /// Runtime account (`PLANNER_DB_RUNTIME_USER`, `PLANNER_DB_RUNTIME_PASSWORD`).
    pub runtime: Account,
    /// Provisioning account (`PLANNER_DB_PROVISIONING_USER`, `PLANNER_DB_PROVISIONING_PASSWORD`).
    pub provisioning: Account,
    /// Migration account (`PLANNER_DB_MIGRATION_USER`, `PLANNER_DB_MIGRATION_PASSWORD`).
    pub migration: Account,
    _guard: OwnedMutexGuard<()>,
}

impl DbSet {
    /// `mysql://` URL of `account` on this server, with no default database.
    #[must_use]
    pub fn url(&self, account: &Account) -> String {
        format!(
            "mysql://{}:{}@{}:{}",
            account.user, account.password, self.host, self.port
        )
    }
}

/// Drops every `planner%` database and the three accounts, then runs `accounts.sql`.
async fn reset(root_url: &str, set: &DbSet) {
    let mut conn = MySqlConnection::connect(root_url)
        .await
        .expect("connect to the test container as root");

    let databases: Vec<String> = sqlx::query_scalar(
        "SELECT SCHEMA_NAME FROM information_schema.SCHEMATA WHERE SCHEMA_NAME LIKE 'planner%'",
    )
    .fetch_all(&mut conn)
    .await
    .expect("list planner% databases");
    for db in databases {
        let sql = format!("DROP DATABASE `{}`", db.replace('`', "``"));
        sqlx::raw_sql(AssertSqlSafe(sql))
            .execute(&mut conn)
            .await
            .unwrap_or_else(|e| panic!("drop database {db}: {e}"));
    }

    for account in [&set.runtime, &set.provisioning, &set.migration] {
        // The names are the constants above: no quote to escape.
        let sql = format!(
            "DROP USER IF EXISTS '{}'@'{}'",
            account.user, set.account_host
        );
        sqlx::raw_sql(AssertSqlSafe(sql))
            .execute(&mut conn)
            .await
            .unwrap_or_else(|e| panic!("drop user {}: {e}", account.user));
    }

    // The parameters of accounts.sql, as session user variables (its header).
    let params = [
        ("account_host", set.account_host.as_str()),
        ("runtime_user", set.runtime.user.as_str()),
        ("runtime_password", set.runtime.password.as_str()),
        ("provisioning_user", set.provisioning.user.as_str()),
        ("provisioning_password", set.provisioning.password.as_str()),
        ("migration_user", set.migration.user.as_str()),
        ("migration_password", set.migration.password.as_str()),
    ];
    for (name, value) in params {
        sqlx::query(AssertSqlSafe(format!("SET @{name} = ?")))
            .bind(value)
            .execute(&mut conn)
            .await
            .unwrap_or_else(|e| panic!("set @{name}: {e}"));
    }

    // Text protocol: PREPARE and BEGIN NOT ATOMIC are not allowed as prepared statements.
    for statement in split_script(ACCOUNTS_SQL) {
        sqlx::raw_sql(AssertSqlSafe(statement.clone()))
            .execute(&mut conn)
            .await
            .unwrap_or_else(|e| panic!("accounts.sql statement failed: {e}\n{statement}"));
    }

    conn.close().await.expect("close the root connection");
}

/// Splits a `mariadb` client script into statements, as the client does for this script:
/// whole-line `--` comments are skipped, `DELIMITER x` changes the delimiter, and a statement
/// ends at a line that ends with the delimiter.
///
/// # Panics
///
/// Panics when the script ends inside a statement.
fn split_script(script: &str) -> Vec<String> {
    let mut statements = Vec::new();
    let mut delimiter = ";".to_owned();
    let mut current = String::new();
    for line in script.lines() {
        let trimmed = line.trim();
        if current.is_empty() && (trimmed.is_empty() || trimmed.starts_with("--")) {
            continue;
        }
        if let Some(new) = trimmed.strip_prefix("DELIMITER ") {
            new.trim().clone_into(&mut delimiter);
            continue;
        }
        if let Some(head) = line.trim_end().strip_suffix(delimiter.as_str()) {
            current.push_str(head);
            let statement = current.trim();
            if !statement.is_empty() {
                statements.push(statement.to_owned());
            }
            current.clear();
        } else {
            current.push_str(line);
            current.push('\n');
        }
    }
    assert!(
        current.trim().is_empty(),
        "script ends inside a statement: {current}"
    );
    statements
}

/// A 32-character hexadecimal password, unpredictable enough for a test account.
///
/// Each `RandomState` draws fresh keys; the clock separates calls on one thread.
fn random_password() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let mut password = String::with_capacity(32);
    for i in 0u8..2 {
        let mut hasher = RandomState::new().build_hasher();
        hasher.write_u128(nanos);
        hasher.write_u8(i);
        write!(password, "{:016x}", hasher.finish()).expect("write to a String");
    }
    password
}

/// Starts a MariaDB 11.8 container configured with the required server settings.
///
/// The entrypoint prints `ready for connections` once for its temporary initialisation server
/// and once for the final server, so readiness waits for the second occurrence.
///
/// # Panics
///
/// Panics when the container engine is unavailable or the container does not become ready:
/// test support fails the test loudly.
pub async fn start_mariadb() -> TestMariaDb {
    let container = GenericImage::new("mariadb", "11.8")
        .with_exposed_port(ContainerPort::Tcp(3306))
        .with_wait_for(WaitFor::log(
            LogWaitStrategy::stderr("ready for connections").with_times(2),
        ))
        .with_env_var("MARIADB_ROOT_PASSWORD", ROOT_PASSWORD)
        .with_label(CONTAINER_LABEL, "mariadb")
        .with_cmd(SERVER_ARGS)
        .start()
        .await
        .expect("start the MariaDB 11.8 test container");
    let host = container
        .get_host()
        .await
        .expect("container host")
        .to_string();
    let port = container
        .get_host_port_ipv4(3306)
        .await
        .expect("container port 3306");
    TestMariaDb {
        container,
        host,
        port,
    }
}

#[cfg(test)]
mod tests {
    use super::{ACCOUNTS_SQL, random_password, split_script};

    #[test]
    fn accounts_sql_splits_into_its_statements() {
        let statements = split_script(ACCOUNTS_SQL);
        assert!(statements[0].starts_with("BEGIN NOT ATOMIC"));
        assert!(statements[0].ends_with("END"));
        assert!(statements[1].starts_with("CREATE DATABASE IF NOT EXISTS planner"));
        assert_eq!(
            statements.last().map(String::as_str),
            Some("SET @sql = NULL")
        );
        // Check block, CREATE DATABASE, 6 × (SET, PREPARE, EXECUTE, DEALLOCATE), final SET.
        assert_eq!(statements.len(), 2 + 6 * 4 + 1);
        assert!(statements.iter().all(|s| !s.contains("DELIMITER")));
    }

    #[test]
    fn split_handles_delimiter_and_comments() {
        let script = "-- c;\nDELIMITER //\nBEGIN NOT ATOMIC\n  SELECT 1;\nEND\n//\nDELIMITER ;\nSELECT\n  2;\n";
        assert_eq!(
            split_script(script),
            ["BEGIN NOT ATOMIC\n  SELECT 1;\nEND", "SELECT\n  2"]
        );
    }

    #[test]
    fn passwords_differ() {
        let a = random_password();
        let b = random_password();
        assert_eq!(a.len(), 32);
        assert_ne!(a, b);
    }
}
