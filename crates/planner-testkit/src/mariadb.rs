//! MariaDB 11.8 test container with the required server settings (testing.md T5,
//! `deploy/mariadb/planner.cnf`), and the fresh database set of testing.md › Integration tests.

use std::collections::HashMap;
use std::collections::hash_map::RandomState;
use std::fmt::Write as _;
use std::hash::{BuildHasher, Hasher};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use sqlx::{AssertSqlSafe, Connection, MySqlConnection};
use testcontainers::bollard::errors::Error as DockerError;
use testcontainers::bollard::query_parameters::{
    ListContainersOptionsBuilder, RemoveContainerOptionsBuilder,
};
use testcontainers::core::client::docker_client_instance;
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

/// Value of [`CONTAINER_LABEL`] on the MariaDB containers.
const CONTAINER_LABEL_VALUE: &str = "mariadb";

/// Label holding the id of the test process that started the container, so a later test
/// process can tell a leftover container from one in use ([`start_mariadb`]).
pub const PID_LABEL: &str = "planner-testkit-pid";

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
    /// binary exits (a static is never dropped): the next [`start_mariadb`] of any test process
    /// removes it.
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
/// First removes the leftover containers of earlier test processes: those labelled
/// [`CONTAINER_LABEL`]`=mariadb` whose [`PID_LABEL`] names a process that no longer exists, or
/// that carry no [`PID_LABEL`] (started before the label existed). The new container carries
/// both labels, with the id of this process.
///
/// The entrypoint prints `ready for connections` once for its temporary initialisation server
/// and once for the final server, so readiness waits for the second occurrence.
///
/// # Panics
///
/// Panics when the container engine is unavailable, a leftover container cannot be removed, or
/// the container does not become ready: test support fails the test loudly.
pub async fn start_mariadb() -> TestMariaDb {
    remove_stale_containers().await;
    let container = GenericImage::new("mariadb", "11.8")
        .with_exposed_port(ContainerPort::Tcp(3306))
        .with_wait_for(WaitFor::log(
            LogWaitStrategy::stderr("ready for connections").with_times(2),
        ))
        .with_env_var("MARIADB_ROOT_PASSWORD", ROOT_PASSWORD)
        .with_label(CONTAINER_LABEL, CONTAINER_LABEL_VALUE)
        .with_label(PID_LABEL, std::process::id().to_string())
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

/// Removes the containers labelled [`CONTAINER_LABEL`]`=mariadb` whose owning test process no
/// longer exists (see [`start_mariadb`]).
///
/// # Panics
///
/// Panics when the containers cannot be listed or a removal fails for a reason other than the
/// container being already gone or being removed (another test process reaping it at the same
/// time).
async fn remove_stale_containers() {
    let docker = docker_client_instance()
        .await
        .expect("connect to the container engine");
    let filters = HashMap::from([(
        "label",
        vec![format!("{CONTAINER_LABEL}={CONTAINER_LABEL_VALUE}")],
    )]);
    let options = ListContainersOptionsBuilder::new()
        .all(true)
        .filters(&filters)
        .build();
    let containers = docker
        .list_containers(Some(options))
        .await
        .expect("list the planner-testkit containers");

    for container in containers {
        let Some(id) = container.id else { continue };
        let owner = container
            .labels
            .as_ref()
            .and_then(|labels| labels.get(PID_LABEL))
            .map(String::as_str);
        if !is_stale(owner) {
            continue;
        }
        let options = RemoveContainerOptionsBuilder::new()
            .force(true)
            .v(true)
            .build();
        match docker.remove_container(&id, Some(options)).await {
            // 404: already removed; 409: removal already in progress.
            Ok(())
            | Err(DockerError::DockerResponseServerError {
                status_code: 404 | 409,
                ..
            }) => {}
            Err(e) => panic!("remove the stale test container {id}: {e}"),
        }
    }
}

/// Whether a container whose [`PID_LABEL`] is `owner` is a leftover: no label, a value that is
/// not a process id, or a process that no longer exists. This process is never stale.
pub(crate) fn is_stale(owner: Option<&str>) -> bool {
    match owner.map(str::parse::<u32>) {
        Some(Ok(pid)) => pid != std::process::id() && !process_exists(pid),
        None | Some(Err(_)) => true,
    }
}

/// Whether a process with id `pid` exists on this host.
#[cfg(target_os = "linux")]
fn process_exists(pid: u32) -> bool {
    std::path::Path::new(&format!("/proc/{pid}")).exists()
}

/// Whether a process with id `pid` may exist on this host. There is no `/proc` here: `ps -p`
/// lists any user's process and fails when none has the id. Its failure counts as "no such
/// process" only when the same command sees this very process: a `ps` that cannot be run, or
/// that may not see other processes, proves nothing, and the container of a live owner must not
/// be removed.
#[cfg(all(unix, not(target_os = "linux")))]
fn process_exists(pid: u32) -> bool {
    ps_sees(pid) || !ps_sees(std::process::id())
}

/// Whether `ps -p <pid>` runs and finds the process.
#[cfg(all(unix, not(target_os = "linux")))]
fn ps_sees(pid: u32) -> bool {
    std::process::Command::new("/bin/ps")
        .args(["-p", &pid.to_string()])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Without a portable check, every owner is taken to exist: nothing is removed.
#[cfg(not(unix))]
fn process_exists(_pid: u32) -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::{ACCOUNTS_SQL, is_stale, random_password, split_script};

    #[test]
    fn stale_owner_detection() {
        assert!(is_stale(None));
        assert!(is_stale(Some("not-a-pid")));
        assert!(!is_stale(Some(&std::process::id().to_string())));
        // Above the Linux pid_max limit (2^22): no such process.
        #[cfg(unix)]
        assert!(is_stale(Some("4294967295")));
    }

    /// The owner is another process: kept while it runs, a leftover once it has ended.
    #[cfg(unix)]
    #[test]
    fn a_running_owner_is_not_stale_and_an_ended_one_is() {
        let mut owner = std::process::Command::new("sleep")
            .arg("600")
            .spawn()
            .expect("spawn the owner");
        let pid = owner.id().to_string();
        let while_running = is_stale(Some(&pid));
        owner.kill().expect("end the owner");
        owner.wait().expect("reap the owner");
        assert!(!while_running, "a running owner keeps its container");
        assert!(is_stale(Some(&pid)), "an ended owner's container is stale");
    }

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
        // Check block, CREATE DATABASE, 8 × (SET, PREPARE, EXECUTE, DEALLOCATE): 3 CREATE USER,
        // 3 GRANT, 2 REVOKE INDEX; final SET.
        assert_eq!(statements.len(), 2 + 8 * 4 + 1);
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
