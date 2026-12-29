//! The database sets of the tests, on the MariaDB server of the development environment (testing.md T5).
//!
//! * **The user's server.** The tests start no container: they use the server of `dev/compose.yaml`,
//!   which `dev/planner.env` names, beside the data of its user and the development server that runs on it.
//!   They never write to what they did not create, and change nothing of the server as a whole.
//! * **Names of their own.** Each [`DbSet`] has a central database, project databases and accounts named
//!   after its [`SetName`]. Nothing is dropped and no connection is ended unless [`SetName::of`] accepts its
//!   name. The root account is used only here, to create a set and to remove it; the tests administer their
//!   set with an account that has privileges on its databases alone ([`DbSet::admin`]).
//! * **In parallel.** Sets do not meet, so any number of tests and of processes run at once, up to the
//!   connections that the development server leaves (`slots.rs`).
//! * **Nothing left behind.** The drop of a set removes it. What a killed process left is removed by the
//!   next process that creates a set (`sweep`).

use std::collections::BTreeSet;
use std::collections::hash_map::RandomState;
use std::fmt::Write as _;
use std::hash::{BuildHasher, Hasher};
use std::io::Write as _;
use std::num::NonZeroU32;
use std::ops::{Deref, DerefMut};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sqlx::mysql::{MySqlConnectOptions, MySqlSslMode};
use sqlx::{AssertSqlSafe, ConnectOptions as _, Connection, MySqlConnection};
use tokio::sync::{Mutex, OnceCell};

use crate::dev_env::{DEV_ENV, dev_env};
use crate::set_name::SetName;
use crate::slots::{self, Slots};
use crate::tap::Tap;

/// Host part of the accounts of a set, as given to `deploy/sql/accounts.sql`: the server sees the
/// address of the container network, which is not fixed.
const ACCOUNT_HOST: &str = "%";

/// The operator script that creates the central database and the three accounts.
const ACCOUNTS_SQL: &str = include_str!("../../../deploy/sql/accounts.sql");

/// The account that marks a set as existing: created first and dropped last, so that a set that a
/// killed process left in part is still found.
const ADMIN: &str = "admin";

/// Every database of the server.
const DATABASES: &str = "SELECT SCHEMA_NAME FROM information_schema.SCHEMATA";

/// How long one connection of root may take.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// The development server, as root.
#[derive(Debug, Clone)]
struct Server {
    host: String,
    port: u16,
    root: MySqlConnectOptions,
}

/// The server that `DATABASE_URL` of `dev/planner.env` names.
fn server() -> &'static Server {
    static SERVER: OnceLock<Result<Server, String>> = OnceLock::new();
    SERVER
        .get_or_init(|| {
            let url = dev_env()?.get("DATABASE_URL")?;
            // Never the URL in the message: it holds a password.
            let invalid = || format!("DATABASE_URL of {DEV_ENV} is not a mysql:// URL");
            let mut url = reqwest::Url::parse(url).map_err(|_| invalid())?;
            // No default database: the one in the URL is the user's.
            url.set_path("");
            let root = MySqlConnectOptions::from_url(&url).map_err(|_| invalid())?;
            Ok(Server {
                host: root.get_host().to_owned(),
                port: root.get_port(),
                root: root.ssl_mode(MySqlSslMode::Disabled),
            })
        })
        .as_ref()
        .unwrap_or_else(|error| panic!("{error}"))
}

/// Connects as root.
async fn root() -> Result<MySqlConnection, String> {
    let server = server();
    let connect = tokio::time::timeout(CONNECT_TIMEOUT, server.root.connect());
    let error = match connect.await {
        Ok(Ok(conn)) => return Ok(conn),
        Ok(Err(error)) => error.to_string(),
        Err(_) => "no answer".to_owned(),
    };
    Err(format!(
        "no connection as root to the MariaDB of the development environment at {}:{}: {error}. The \
         tests use the server of dev/compose.yaml at the address of DATABASE_URL in {DEV_ENV}: start it \
         with `docker compose -f dev/compose.yaml up -d --wait` (CONTRIBUTING.md, Local environment)",
        server.host, server.port
    ))
}

/// The entry point to the database sets.
#[derive(Debug, Clone, Copy)]
pub struct TestMariaDb;

/// What a set is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SetOptions {
    /// A server runs over it with a pool of 32 connections, as an installation does, instead of
    /// [`DbSet::pool_max`] for a set that few requests use at once.
    pub wide: bool,
}

impl TestMariaDb {
    /// A new set: an empty central database and the accounts of `deploy/sql/accounts.sql`. Waits until
    /// the server can take its connections.
    ///
    /// # Panics
    ///
    /// Panics when the development server does not answer or refuses a statement: test support fails
    /// the test loudly.
    pub async fn fresh_set() -> DbSet {
        Self::set_with(SetOptions::default()).await
    }

    /// A new set for `options`.
    ///
    /// # Panics
    ///
    /// As [`TestMariaDb::fresh_set`].
    pub async fn set_with(options: SetOptions) -> DbSet {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        static SWEPT: OnceCell<()> = OnceCell::const_new();
        // The pool, and 4 to 8 more: the instance guard, a migration or provisioning connection, and
        // those of the test itself.
        let (slots, pool_max) = if options.wide { (4, 32) } else { (1, 6) };
        let slots = Slots::take(slots).await;
        let mut conn = root().await.unwrap_or_else(|e| panic!("{e}"));
        SWEPT.get_or_init(sweep).await;
        // Unique in the process, and the process id tells it from those of others.
        let name = SetName::new(std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
        let server = server();
        let account = |suffix: &str| Account {
            user: name.with(suffix),
            password: random_password(),
        };
        // Every connection of the set goes through its relay, which gives the statements its names.
        let tap = Tap::start(name.clone(), server.host.clone(), server.port).await;
        let set = DbSet {
            host: "127.0.0.1".to_owned(),
            port: tap.port(),
            account_host: ACCOUNT_HOST.to_owned(),
            runtime: account("runtime"),
            provisioning: account("provisioning"),
            migration: account("migration"),
            admin: account(ADMIN),
            pool_max: NonZeroU32::new(pool_max).expect("not zero"),
            name,
            tap: Some(tap),
            _slots: slots,
        };
        create(&mut conn, &set)
            .await
            .unwrap_or_else(|e| panic!("create the database set {}: {e}", set.name));
        conn.close().await.expect("close the root connection");
        set
    }

    /// What the server has of the set `name`, sorted: its databases and its accounts.
    ///
    /// # Panics
    ///
    /// Panics when the server does not answer.
    pub async fn on_the_server(name: &SetName) -> Vec<String> {
        let read = async {
            let mut conn = root().await?;
            let mut found = names(&mut conn, "SELECT User FROM mysql.user").await?;
            found.extend(names(&mut conn, DATABASES).await?);
            conn.close().await.map_err(|e| e.to_string())?;
            Ok::<_, String>(found)
        };
        let mut found = read.await.unwrap_or_else(|e| panic!("{e}"));
        found.retain(|found| SetName::of(found).as_ref() == Some(name));
        found.sort();
        found
    }
}

/// One database account: user name and password.
#[derive(Clone, PartialEq, Eq)]
pub struct Account {
    /// User name.
    pub user: String,
    /// Password.
    pub password: String,
}

impl std::fmt::Debug for Account {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Account")
            .field("user", &self.user)
            .finish_non_exhaustive()
    }
}

/// A database set of one test: its names, its accounts and where the server listens. Its drop removes
/// its databases and accounts, so what uses it is dropped before.
#[derive(Debug)]
pub struct DbSet {
    /// Host of the relay ([`Tap`]), the only way of the set to the server.
    pub host: String,
    /// Port of the relay.
    pub port: u16,
    /// Host part of the accounts (`PLANNER_DB_RUNTIME_HOST`).
    pub account_host: String,
    /// Runtime account (`PLANNER_DB_RUNTIME_USER`, `PLANNER_DB_RUNTIME_PASSWORD`).
    pub runtime: Account,
    /// Provisioning account (`PLANNER_DB_PROVISIONING_USER`, `PLANNER_DB_PROVISIONING_PASSWORD`).
    pub provisioning: Account,
    /// Migration account (`PLANNER_DB_MIGRATION_USER`, `PLANNER_DB_MIGRATION_PASSWORD`).
    pub migration: Account,
    /// The account with every privilege on the databases of the set, and on no other: what a test does as
    /// an administrator. It also reads who holds which privilege, and the state of the server.
    pub admin: Account,
    /// The largest pool that a server over this set may have.
    pub pool_max: NonZeroU32,
    /// The names of the set.
    pub name: SetName,
    tap: Option<Tap>,
    _slots: Slots,
}

impl DbSet {
    /// The central database: `planner` in an installation.
    #[must_use]
    pub fn central(&self) -> &str {
        self.name.as_str()
    }

    /// What precedes the name of a project in that of its database: `planner_` in an installation.
    #[must_use]
    pub fn project_prefix(&self) -> String {
        self.name.with("")
    }

    /// The relay of the set.
    ///
    /// # Panics
    ///
    /// Never: a set has its relay until it is dropped.
    #[must_use]
    pub fn tap(&self) -> &Tap {
        self.tap.as_ref().expect("the relay of the set")
    }

    /// Connects as `account`, with `database` as the default one, or none.
    ///
    /// # Panics
    ///
    /// Panics when the connection is refused.
    pub async fn connect(&self, account: &Account, database: Option<&str>) -> Conn {
        let mut options = MySqlConnectOptions::new()
            .host(&self.host)
            .port(self.port)
            .username(&account.user)
            .password(&account.password)
            .ssl_mode(MySqlSslMode::Disabled);
        if let Some(database) = database {
            options = options.database(&self.name.sql(database));
        }
        let inner = options
            .connect()
            .await
            .unwrap_or_else(|e| panic!("connect as {}: {e}", account.user));
        Conn {
            inner,
            name: self.name.clone(),
        }
    }

    /// Connects as `account` to the server itself, past the relay: what is sent goes as it is written. For
    /// the proof that the accounts of a set can do nothing outside it.
    ///
    /// # Panics
    ///
    /// Panics when the connection is refused.
    pub async fn connect_past_the_relay(&self, account: &Account) -> MySqlConnection {
        let server = server();
        MySqlConnectOptions::new()
            .host(&server.host)
            .port(server.port)
            .username(&account.user)
            .password(&account.password)
            .ssl_mode(MySqlSslMode::Disabled)
            .connect()
            .await
            .unwrap_or_else(|e| panic!("connect as {}: {e}", account.user))
    }

    /// Connects as [`DbSet::admin`].
    ///
    /// # Panics
    ///
    /// As [`DbSet::connect`].
    pub async fn connect_admin(&self) -> Conn {
        self.connect(&self.admin, None).await
    }

    /// Creates one more account of the set, `<name>_<suffix>`, with no privilege. It goes with the set.
    ///
    /// # Panics
    ///
    /// Panics when the server refuses the statement.
    pub async fn create_account(&self, suffix: &str) -> Account {
        let account = Account {
            user: self.name.with(suffix),
            password: random_password(),
        };
        let mut conn = root().await.unwrap_or_else(|e| panic!("{e}"));
        run(&mut conn, &create_user(&account))
            .await
            .unwrap_or_else(|e| panic!("{e}"));
        conn.close().await.expect("close the root connection");
        account
    }

    /// Ends the connections of `account`, one of the set, as a restart of the server would.
    ///
    /// # Panics
    ///
    /// Panics when the account is not of the set, or the server refuses the statement.
    pub async fn end_connections(&self, account: &Account) {
        assert_eq!(SetName::of(&account.user).as_ref(), Some(&self.name));
        let mut conn = root().await.unwrap_or_else(|e| panic!("{e}"));
        run(&mut conn, &kill_user(&account.user))
            .await
            .unwrap_or_else(|e| panic!("{e}"));
        conn.close().await.expect("close the root connection");
    }

    /// The privileges of `account` on whole databases, as (database, privilege, `YES` when it may grant
    /// it), sorted. Only root reads those of another account.
    ///
    /// # Panics
    ///
    /// Panics when the account is not of the set, or the read fails.
    pub async fn database_privileges(&self, account: &Account) -> Vec<(String, String, String)> {
        assert_eq!(SetName::of(&account.user).as_ref(), Some(&self.name));
        let mut conn = root().await.unwrap_or_else(|e| panic!("{e}"));
        let mut rows: Vec<(String, String, String)> = sqlx::query_as(
            "SELECT TABLE_SCHEMA, PRIVILEGE_TYPE, IS_GRANTABLE \
             FROM information_schema.SCHEMA_PRIVILEGES WHERE GRANTEE = ?",
        )
        .bind(format!("'{}'@'{ACCOUNT_HOST}'", account.user))
        .fetch_all(&mut conn)
        .await
        .expect("read SCHEMA_PRIVILEGES");
        conn.close().await.expect("close the root connection");
        rows.sort();
        rows
    }
}

/// Removes the set. A test that failed must not lose its message to a second panic, so an error is
/// only written; what is left goes with the next sweep.
impl Drop for DbSet {
    fn drop(&mut self) {
        // The relay first: its connections end with the accounts below.
        self.tap = None;
        let name = self.name.clone();
        // The runtime of the test cannot wait for this inside a drop.
        let removed = std::thread::spawn(move || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| e.to_string())?
                .block_on(async {
                    let mut conn = root().await?;
                    remove(&mut conn, &name).await?;
                    conn.close().await.map_err(|e| e.to_string())
                })
        })
        .join();
        let error = match removed {
            Ok(Ok(())) => return,
            Ok(Err(error)) => error,
            Err(_) => "the thread panicked".to_owned(),
        };
        let _ = writeln!(
            std::io::stderr(),
            "planner-testkit: the database set {} is not removed: {error}",
            self.name
        );
    }
}

/// A connection of a set. The SQL given to its methods has the names of an installation, `planner` and
/// `planner_<project>`; so has what they return ([`SetName`]). A statement run on the inner connection
/// goes as it is written.
#[derive(Debug)]
pub struct Conn {
    inner: MySqlConnection,
    name: SetName,
}

impl Deref for Conn {
    type Target = MySqlConnection;

    fn deref(&self) -> &MySqlConnection {
        &self.inner
    }
}

impl DerefMut for Conn {
    fn deref_mut(&mut self) -> &mut MySqlConnection {
        &mut self.inner
    }
}

impl Conn {
    /// `text` with the names of the set.
    #[must_use]
    pub fn sql(&self, text: &str) -> String {
        self.name.sql(text)
    }

    /// `text`, an answer of the server, with the names of an installation.
    #[must_use]
    pub fn installed(&self, text: &str) -> String {
        self.name.installed(text)
    }

    /// Runs `sql` as text; returns the number of rows it affected.
    ///
    /// # Errors
    ///
    /// The error of the server.
    pub async fn try_execute(&mut self, sql: &str) -> Result<u64, sqlx::Error> {
        let sql = self.sql(sql);
        sqlx::raw_sql(AssertSqlSafe(sql))
            .execute(&mut self.inner)
            .await
            .map(|done| done.rows_affected())
    }

    /// Runs `sql` as text; returns the number of rows it affected.
    ///
    /// # Panics
    ///
    /// Panics when the statement fails.
    pub async fn execute(&mut self, sql: &str) -> u64 {
        self.try_execute(sql)
            .await
            .unwrap_or_else(|e| panic!("{sql}: {e}"))
    }

    /// The one value of `sql`.
    ///
    /// # Panics
    ///
    /// Panics when the statement fails, gives no row or a value of another type.
    pub async fn scalar<T>(&mut self, sql: &str) -> T
    where
        T: Send + Unpin + for<'r> sqlx::Decode<'r, sqlx::MySql> + sqlx::Type<sqlx::MySql>,
    {
        let statement = self.sql(sql);
        sqlx::query_scalar(AssertSqlSafe(statement))
            .fetch_one(&mut self.inner)
            .await
            .unwrap_or_else(|e| panic!("{sql}: {e}"))
    }

    /// Whether a transaction of an account of the set waits for a row lock. Read from the report of the
    /// engine, which is made anew each time: `information_schema.INNODB_TRX` is a copy that the server renews
    /// only after 100 ms without a read, by any connection.
    ///
    /// # Panics
    ///
    /// Panics when the read fails.
    pub async fn waits_for_a_lock(&mut self) -> bool {
        let report = self.innodb_status().await;
        let report = report.split("\n---TRANSACTION ").skip(1);
        let account = format!(" {}_", self.name);
        report
            .into_iter()
            .any(|transaction| transaction.contains("LOCK WAIT") && transaction.contains(&account))
    }

    /// The last deadlock that the server found, of any set: for the message of a failed assertion.
    ///
    /// # Panics
    ///
    /// Panics when the read fails.
    pub async fn latest_deadlock(&mut self) -> String {
        let status = self.innodb_status().await;
        status
            .split_once("LATEST DETECTED DEADLOCK")
            .and_then(|(_, report)| report.split("\nTRANSACTIONS\n").next())
            .map_or_else(String::new, |report| self.installed(report))
    }

    async fn innodb_status(&mut self) -> String {
        let (_, _, status): (String, String, String) = sqlx::query_as("SHOW ENGINE INNODB STATUS")
            .fetch_one(&mut self.inner)
            .await
            .expect("the status of the engine");
        status
    }

    /// The connection alone.
    pub(crate) fn into_inner(self) -> MySqlConnection {
        self.inner
    }

    /// Closes the connection.
    ///
    /// # Errors
    ///
    /// The error of the driver.
    pub async fn close(self) -> Result<(), sqlx::Error> {
        self.inner.close().await
    }
}

// --- as root ------------------------------------------------------------------------------------
//
// The statements below are the only ones that root runs. Every name in them is a `SetName` or was
// accepted by it.

async fn run(conn: &mut MySqlConnection, sql: &str) -> Result<(), String> {
    sqlx::raw_sql(AssertSqlSafe(sql))
        .execute(conn)
        .await
        .map(|_| ())
        // The statement may hold a password: its first two words only.
        .map_err(|e| {
            let words: Vec<&str> = sql.split_whitespace().take(2).collect();
            format!("{} …: {e}", words.join(" "))
        })
}

fn create_user(account: &Account) -> String {
    let Account { user, password } = account;
    assert!(SetName::of(user).is_some(), "{user} is not of a set");
    format!("CREATE USER '{user}'@'{ACCOUNT_HOST}' IDENTIFIED BY '{password}'")
}

fn drop_user(user: &str) -> String {
    assert!(SetName::of(user).is_some(), "{user} is not of a set");
    format!("DROP USER IF EXISTS '{user}'@'{ACCOUNT_HOST}'")
}

fn drop_database(database: &str) -> String {
    assert!(
        SetName::of(database).is_some(),
        "{database} is not of a set"
    );
    format!("DROP DATABASE IF EXISTS `{database}`")
}

fn kill_user(user: &str) -> String {
    assert!(SetName::of(user).is_some(), "{user} is not of a set");
    format!("KILL CONNECTION USER '{user}'")
}

/// Creates the accounts and the central database of `set`.
async fn create(conn: &mut MySqlConnection, set: &DbSet) -> Result<(), String> {
    run(conn, &create_user(&set.admin)).await?;
    for statement in accounts_script(set) {
        run(conn, &statement).await?;
    }
    let (admin, name) = (&set.admin.user, &set.name);
    for grant in [
        format!("ALL PRIVILEGES ON `{name}`.* TO '{admin}'@'{ACCOUNT_HOST}' WITH GRANT OPTION"),
        format!("ALL PRIVILEGES ON `{name}\\_%`.* TO '{admin}'@'{ACCOUNT_HOST}' WITH GRANT OPTION"),
        // To read, of the whole server: its connections, the state of its engine, and who holds a
        // privilege on a table or a column.
        format!("PROCESS ON *.* TO '{admin}'@'{ACCOUNT_HOST}'"),
        format!("SELECT ON mysql.tables_priv TO '{admin}'@'{ACCOUNT_HOST}'"),
        format!("SELECT ON mysql.columns_priv TO '{admin}'@'{ACCOUNT_HOST}'"),
    ] {
        run(conn, &format!("GRANT {grant}")).await?;
    }
    Ok(())
}

/// `accounts.sql` with the parameters of `set` and its names.
///
/// # Panics
///
/// Panics when a statement would name the databases of an installation.
fn accounts_script(set: &DbSet) -> Vec<String> {
    // The parameters of accounts.sql, as session user variables (its header).
    let mut statements: Vec<String> = [
        ("account_host", set.account_host.as_str()),
        ("runtime_user", &set.runtime.user),
        ("runtime_password", &set.runtime.password),
        ("provisioning_user", &set.provisioning.user),
        ("provisioning_password", &set.provisioning.password),
        ("migration_user", &set.migration.user),
        ("migration_password", &set.migration.password),
    ]
    .iter()
    .map(|(name, value)| format!("SET @{name} = '{value}'"))
    .collect();
    statements.extend(
        split_script(ACCOUNTS_SQL)
            .iter()
            .map(|statement| set.name.sql(statement)),
    );
    for statement in &statements {
        assert!(!statement.contains("planner"), "{statement}");
    }
    statements
}

/// Removes the set `name`: ends its connections, then drops its databases and its accounts, the one
/// that marks it last.
async fn remove(conn: &mut MySqlConnection, name: &SetName) -> Result<(), String> {
    // Longer than any statement of a test holds a table; not the 24 hours of the server's default.
    run(conn, "SET SESSION lock_wait_timeout = 60").await?;
    let of_set = |found: Vec<String>| {
        found
            .into_iter()
            .filter(|found| SetName::of(found).as_ref() == Some(name))
            .collect::<Vec<_>>()
    };
    let mut users = of_set(names(conn, "SELECT User FROM mysql.user").await?);
    for user in &users {
        run(conn, &kill_user(user)).await?;
    }
    for database in of_set(names(conn, DATABASES).await?) {
        run(conn, &drop_database(&database)).await?;
    }
    let marker = name.with(ADMIN);
    users.sort_by_key(|user| *user == marker);
    for user in users {
        run(conn, &drop_user(&user)).await?;
    }
    Ok(())
}

/// The names that `sql` gives.
async fn names(conn: &mut MySqlConnection, sql: &'static str) -> Result<Vec<String>, String> {
    sqlx::query_scalar(sql)
        .fetch_all(conn)
        .await
        .map_err(|e| format!("{sql}: {e}"))
}

/// Removes the sets that ended processes left, and those of an earlier process with the id of this one.
///
/// Called once, before the process creates its first set. The lock keeps a new process, which may take the
/// id of one just seen as ended, from creating a set until this is done.
async fn sweep() {
    static ONE: Mutex<()> = Mutex::const_new(());
    let _one = ONE.lock().await;
    let _lock = slots::lock("sweep").await;
    let swept = async {
        let mut conn = root().await?;
        let users = names(&mut conn, "SELECT User FROM mysql.user").await?;
        for set in left_behind(&users, process_exists) {
            remove(&mut conn, &set).await?;
        }
        conn.close().await.map_err(|e| e.to_string())
    };
    if let Err(error) = swept.await {
        panic!("remove the database sets of ended processes: {error}");
    }
}

/// The sets that `users` mark ([`ADMIN`]) and whose process no longer runs, or is this one, which has
/// created none yet.
fn left_behind(users: &[String], runs: impl Fn(u32) -> bool) -> BTreeSet<SetName> {
    users
        .iter()
        .filter_map(|user| SetName::of(user).filter(|set| *user == set.with(ADMIN)))
        .filter(|set| set.pid() == std::process::id() || !runs(set.pid()))
        .collect()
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

/// Whether a process with id `pid` exists on this host.
#[cfg(target_os = "linux")]
fn process_exists(pid: u32) -> bool {
    std::path::Path::new(&format!("/proc/{pid}")).exists()
}

/// Whether a process with id `pid` may exist on this host. There is no `/proc` here: `ps -p`
/// lists any user's process and fails when none has the id. Its failure counts as "no such
/// process" only when the same command sees this very process: a `ps` that cannot be run, or
/// that may not see other processes, proves nothing, and the databases of a live
/// process must not be dropped.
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
    use super::*;

    /// A set that exists nowhere: its slots are none, and its drop is not run.
    fn set() -> std::mem::ManuallyDrop<DbSet> {
        let name = SetName::new(1, 2);
        let account = |suffix: &str| Account {
            user: name.with(suffix),
            password: random_password(),
        };
        std::mem::ManuallyDrop::new(DbSet {
            host: String::new(),
            port: 0,
            account_host: ACCOUNT_HOST.to_owned(),
            runtime: account("runtime"),
            provisioning: account("provisioning"),
            migration: account("migration"),
            admin: account(ADMIN),
            pool_max: NonZeroU32::MIN,
            name,
            tap: None,
            _slots: Slots::none(),
        })
    }

    /// What must never be in a statement that root runs to remove something.
    const OF_THE_USER: [&str; 12] = [
        "planner",
        "planner_mercado_fresco",
        "planner_runtime",
        "planner_provisioning",
        "planner_migration",
        "mysql",
        "information_schema",
        "performance_schema",
        "sys",
        "root",
        "mariadb.sys",
        "pt1x0`; DROP DATABASE planner; --",
    ];

    #[test]
    fn root_refuses_to_remove_what_is_not_of_a_set() {
        for name in OF_THE_USER {
            for statement in [drop_database, drop_user, kill_user] {
                assert!(
                    std::panic::catch_unwind(|| statement(name)).is_err(),
                    "{name}"
                );
            }
            let account = Account {
                user: name.to_owned(),
                password: String::new(),
            };
            assert!(std::panic::catch_unwind(|| create_user(&account)).is_err());
        }
        assert_eq!(
            drop_database("pt1x0_a"),
            "DROP DATABASE IF EXISTS `pt1x0_a`"
        );
        assert_eq!(
            drop_user("pt1x0_admin"),
            "DROP USER IF EXISTS 'pt1x0_admin'@'%'"
        );
        assert_eq!(
            kill_user("pt1x0_admin"),
            "KILL CONNECTION USER 'pt1x0_admin'"
        );
    }

    #[test]
    fn accounts_sql_names_the_set_and_nothing_of_an_installation() {
        let statements = accounts_script(&set());
        assert!(
            statements
                .contains(&"CREATE DATABASE IF NOT EXISTS pt1x2 CHARACTER SET utf8mb4 COLLATE utf8mb4_nopad_bin".to_owned()),
            "{statements:#?}"
        );
        let grants = |on: &str| {
            statements
                .iter()
                .filter(|sql| sql.contains("GRANT CREATE, ALTER") && sql.contains(on))
                .count()
        };
        assert_eq!((grants("ON `pt1x2`.*"), grants(r"ON `pt1x2\_%`.*")), (1, 2));
        assert!(statements.iter().all(|sql| !sql.contains("planner")));
    }

    #[test]
    fn a_sweep_takes_the_sets_of_ended_processes_only() {
        let own = std::process::id();
        let users: Vec<String> = [
            "pt1x0_admin",
            "pt1x1_admin",
            "pt2x0_admin",
            // Without its mark a set is not swept, whatever has its name.
            "pt1x2_runtime",
            "pt1x3",
        ]
        .into_iter()
        .chain(OF_THE_USER)
        .map(str::to_owned)
        .chain([format!("pt{own:x}x0_admin")])
        .collect();
        let swept = left_behind(&users, |pid| pid == 2 || pid == own);
        let own = SetName::new(own, 0);
        let expected = [SetName::new(1, 0), SetName::new(1, 1), own];
        assert_eq!(swept, BTreeSet::from(expected));
        assert_eq!(left_behind(&users, |_| true).len(), 1, "every one runs");
    }

    #[test]
    fn this_process_exists_and_an_impossible_one_does_not() {
        assert!(process_exists(std::process::id()));
        // Above the Linux pid_max limit (2^22): no such process.
        #[cfg(unix)]
        assert!(!process_exists(u32::MAX));
    }

    /// Another process: its sets are kept while it runs, and a leftover once it has ended.
    #[cfg(unix)]
    #[test]
    fn a_running_process_keeps_its_sets_and_an_ended_one_does_not() {
        let mut owner = std::process::Command::new("sleep")
            .arg("600")
            .spawn()
            .expect("spawn the owner");
        let users = [SetName::new(owner.id(), 0).with(ADMIN)];
        let while_running = left_behind(&users, process_exists);
        owner.kill().expect("end the owner");
        owner.wait().expect("reap the owner");
        assert_eq!(while_running, BTreeSet::new());
        assert_eq!(left_behind(&users, process_exists).len(), 1);
    }

    #[test]
    fn a_password_is_not_in_a_debug_text() {
        let set = set();
        let text = format!("{:?} {:?}", set.runtime, *set);
        assert!(!text.contains(&set.runtime.password), "{text}");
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
