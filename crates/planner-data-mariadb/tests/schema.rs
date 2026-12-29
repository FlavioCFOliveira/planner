//! Schema integration tests (testing.md Integration tests › Schema; T2, T5).
//!
//! The central schema is built by `SchemaMigrator` from migration 1 and each project database by
//! `ProjectProvisioner`, on a `planner-testkit` database set (MariaDB 11.8). Then:
//!
//! * the catalogue DDL equals the `sql` blocks of `docs/technical-spec/database-schema.md`
//!   (normalised: comments, `IF NOT EXISTS`, database qualification and white space ignored);
//! * every named `CHECK`, `UNIQUE` and `FOREIGN KEY` of database-schema.md has one test showing
//!   the error code (and constraint name) that rejects its counter-example, including the
//!   cases of [S22], the D28 trailing-newline cases and BR-WI-015, BR-TAG-001, BR-TAG-002;
//! * D3 defaults, `DATETIME` under another session time zone (D6), `AUTO_INCREMENT` across a
//!   restart (D2), and `deviceid` only in `tokens` and the `audit_log` tables (BR-AUTH-003,
//!   BR-AUD-002).
//!
//! The central schema is built once per binary; central tests use values of their own. Each
//! project test provisions a database of its own, so tests do not share project rows.

use std::collections::BTreeSet;
use std::time::Duration;

use planner_data::migrator::{ISchemaMigrator, SchemaState, SchemaTarget};
use planner_data::provisioner::IProjectProvisioner;
use planner_data_mariadb::catalogue::{
    CENTRAL_CATALOGUE, PROJECT_CATALOGUE, PROJECT_PLACEHOLDER, Step, create_database_statement,
};
use planner_data_mariadb::config::{DbAccount, MariaDbConfig};
use planner_data_mariadb::migrator::SchemaMigrator;
use planner_data_mariadb::provisioner::ProjectProvisioner;
use planner_domain::values::ProjectName;
use planner_testkit::clock::now;
use planner_testkit::mariadb::{
    ACCOUNT_HOST, Account, DbSet, ROOT_PASSWORD, TestMariaDb, start_mariadb,
};
use sqlx::mysql::{MySqlConnection, MySqlDatabaseError};
use sqlx::{AssertSqlSafe, Connection as _};
use tokio::sync::OnceCell;

/// database-schema.md, read at compile time so that a spec change rebuilds this test.
const SCHEMA_DOC: &str = include_str!("../../../docs/technical-spec/database-schema.md");

/// `ER_DUP_ENTRY`.
const DUPLICATE: u16 = 1062;
/// `ER_ROW_IS_REFERENCED_2`: parent still referenced.
const REFERENCED: u16 = 1451;
/// `ER_NO_REFERENCED_ROW_2`: parent missing.
const NO_PARENT: u16 = 1452;
/// `ER_CONSTRAINT_FAILED`: a `CHECK` failed.
const CHECK_FAILED: u16 = 4025;
/// `ER_WARN_DATA_OUT_OF_RANGE`, an error in strict mode.
const OUT_OF_RANGE: u16 = 1264;

/// A 24-character CLI `deviceid` (FR-AUTH-023).
const DEVICE: &str = "AbCdEfGhIjKlMnOpQrStUv12";

/// Every named constraint of database-schema.md (`UNIQUE KEY` and `CONSTRAINT` names, both
/// databases), each with its own test below. `every_named_constraint_has_a_test` keeps this list
/// equal to the live schema and to the spec.
const TESTED: &[&str] = &[
    // central
    "ck_schema_version_single",
    "uq_users_idp_subject",
    "ck_users_idp_subject",
    "ck_users_displayname",
    "ck_users_is_admin",
    "ck_users_is_deactivated",
    "uq_projects_name",
    "ck_projects_name",
    "uq_project_roles",
    "fk_project_roles_project",
    "fk_project_roles_user",
    "uq_tokens_access_hash",
    "fk_tokens_user",
    "ck_tokens_deviceid",
    "ck_tokens_expiry",
    "ck_tokens_revoked",
    "ck_tokens_refreshed",
    "uq_refresh_credentials_hash",
    "fk_refresh_credentials_token",
    "ck_refresh_credentials_replaced",
    "fk_auth_codes_user",
    "fk_auth_codes_token",
    "ck_auth_codes_deviceid",
    "ck_auth_codes_challenge",
    "ck_auth_codes_port",
    "ck_auth_codes_expiry",
    "ck_auth_codes_used",
    "ck_auth_codes_token",
    "fk_sessions_user",
    "ck_sessions_seen",
    "ck_audit_log_changes",
    "ck_audit_log_deviceid",
    // project
    "ck_audit_checkpoint_single",
    "ck_audit_checkpoint_entries",
    "ck_project_settings_single",
    "ck_project_settings_description",
    "uq_sprints_name",
    "uq_sprints_one_active",
    "ck_sprints_name",
    "ck_sprints_goal",
    "ck_sprints_dates",
    "uq_releases_name",
    "ck_releases_name",
    "ck_releases_description",
    "uq_work_items_id_kind",
    "fk_work_items_parent",
    "fk_work_items_sprint",
    "fk_work_items_release",
    "ck_work_items_title",
    "ck_work_items_description",
    "ck_work_items_parent_pair",
    "ck_work_items_hierarchy",
    "ck_work_items_sprint_kind",
    "ck_work_items_release_kind",
    "fk_blockings_blocker",
    "fk_blockings_blocked",
    "ck_blockings_blocker_is_issue",
    "ck_blockings_not_self",
    "uq_tags_name_value",
    "ck_tags_name",
    "ck_tags_value",
    "ck_tags_description",
    "fk_work_item_tags_wi",
    "fk_work_item_tags_tag",
    "fk_comments_work_item",
    "ck_comments_text",
    "uq_boards_name",
    "ck_boards_name",
    "uq_board_columns_tag",
    "uq_board_columns_fixed",
    "fk_board_columns_board",
    "fk_board_columns_tag",
    "ck_board_columns_tag",
    "ck_board_columns_position",
    "ck_board_columns_wip",
    "fk_board_cards_column",
    "fk_board_cards_work_item",
];

// ---------------------------------------------------------------------------------------------
// Support
// ---------------------------------------------------------------------------------------------

/// The database set of this binary, with the central schema at the expected version. It keeps
/// the testkit lock for the life of the binary: every test here uses this one set.
static SET: OnceCell<DbSet> = OnceCell::const_new();

async fn set() -> &'static DbSet {
    SET.get_or_init(|| async {
        let set = TestMariaDb::fresh_set().await;
        migrate_central(&config(&set)).await;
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

/// Brings `planner` from empty to the expected version through `SchemaMigrator` (D26).
async fn migrate_central(config: &MariaDbConfig) {
    let migrator = SchemaMigrator::new(config);
    let central = SchemaTarget::Central;
    let state = migrator.inspect(&central).await.expect("inspect planner");
    assert!(
        matches!(state, SchemaState::Empty),
        "fresh planner: {state:?}"
    );
    migrator.bootstrap(now()).await.expect("bootstrap");
    for migration in CENTRAL_CATALOGUE {
        let steps = u16::try_from(migration.steps.len()).expect("step count");
        migrator
            .start_migration(&central, migration.number, now())
            .await
            .expect("start migration");
        for step in 0..steps {
            migrator
                .run_step(&central, migration.number, step, now())
                .await
                .unwrap_or_else(|error| {
                    panic!("migration {} step {step}: {error}", migration.number)
                });
        }
        migrator
            .complete_migration(&central, migration.number, now())
            .await
            .expect("complete migration");
    }
    migrator.close().await.expect("close migrator");
}

/// Builds `planner_<name>` through `ProjectProvisioner` (Project creation).
async fn provision(config: &MariaDbConfig, name: &str) {
    let project = ProjectName::new(name).expect("valid project name");
    let provisioner = ProjectProvisioner::new(config);
    provisioner
        .create(&project, now())
        .await
        .unwrap_or_else(|error| panic!("provision {name}: {error}"));
}

/// A connection of the migration account (it may write every table, including the bookkeeping
/// tables) with `database` as default database and the session time zone of D6.
async fn connect(set: &DbSet, database: &str) -> MySqlConnection {
    let url = format!("{}/{database}", set.url(&set.migration));
    let mut conn = MySqlConnection::connect(&url)
        .await
        .unwrap_or_else(|error| panic!("connect to {database}: {error}"));
    exec(&mut conn, "SET time_zone = '+00:00'").await;
    conn
}

/// A connection to the central database.
async fn central() -> MySqlConnection {
    connect(set().await, "planner").await
}

/// A connection to a new project database `planner_<name>`, built by the provisioner.
async fn project(name: &str) -> MySqlConnection {
    let set = set().await;
    provision(&config(set), name).await;
    connect(set, &format!("planner_{name}")).await
}

/// Runs `sql`, panicking on error.
async fn exec(conn: &mut MySqlConnection, sql: &str) {
    sqlx::raw_sql(AssertSqlSafe(sql))
        .execute(&mut *conn)
        .await
        .unwrap_or_else(|error| panic!("{sql}: {error}"));
}

/// Runs an `INSERT` and returns its `AUTO_INCREMENT` id.
async fn insert(conn: &mut MySqlConnection, sql: &str) -> u64 {
    sqlx::query(AssertSqlSafe(sql))
        .execute(&mut *conn)
        .await
        .unwrap_or_else(|error| panic!("{sql}: {error}"))
        .last_insert_id()
}

/// One text value of `sql`.
async fn text(conn: &mut MySqlConnection, sql: &str) -> String {
    sqlx::query_scalar(AssertSqlSafe(sql))
        .fetch_one(&mut *conn)
        .await
        .unwrap_or_else(|error| panic!("{sql}: {error}"))
}

/// Pairs of text values of `sql`.
async fn pairs(conn: &mut MySqlConnection, sql: &str) -> Vec<(String, String)> {
    sqlx::query_as(AssertSqlSafe(sql))
        .fetch_all(&mut *conn)
        .await
        .unwrap_or_else(|error| panic!("{sql}: {error}"))
}

/// Runs `sql`, which must fail with server error `number` and a message containing `fragment`.
async fn refused(conn: &mut MySqlConnection, sql: &str, number: u16, fragment: &str) {
    let Err(error) = sqlx::raw_sql(AssertSqlSafe(sql)).execute(&mut *conn).await else {
        panic!("accepted, expected error {number}: {sql}");
    };
    let server = error
        .as_database_error()
        .and_then(|db| db.try_downcast_ref::<MySqlDatabaseError>())
        .unwrap_or_else(|| panic!("{sql}: not a server error: {error}"));
    assert_eq!(server.number(), number, "{sql}: {}", server.message());
    assert!(
        server.message().contains(fragment),
        "{sql}: message {:?} does not name {fragment:?}",
        server.message()
    );
}

/// `sql` is refused by the `UNIQUE` key `key` (1062).
async fn duplicate(conn: &mut MySqlConnection, sql: &str, key: &str) {
    refused(conn, sql, DUPLICATE, &format!("for key '{key}'")).await;
}

/// `sql` is refused by the `CHECK` `name` (4025).
async fn check(conn: &mut MySqlConnection, sql: &str, name: &str) {
    refused(conn, sql, CHECK_FAILED, &format!("CONSTRAINT `{name}`")).await;
}

/// `sql` is refused by the foreign key `name` because the parent is missing (1452).
async fn no_parent(conn: &mut MySqlConnection, sql: &str, name: &str) {
    refused(conn, sql, NO_PARENT, &format!("CONSTRAINT `{name}`")).await;
}

/// `sql` is refused by the foreign key `name` because a child still references the row (1451).
async fn referenced(conn: &mut MySqlConnection, sql: &str, name: &str) {
    refused(conn, sql, REFERENCED, &format!("CONSTRAINT `{name}`")).await;
}

/// A new central user with `IdP` subject `subject`; returns its id.
async fn user(conn: &mut MySqlConnection, subject: &str) -> u64 {
    insert(
        conn,
        &format!("INSERT INTO users (idp_subject) VALUES ('{subject}')"),
    )
    .await
}

/// A new central project named `name`; returns its id.
async fn central_project(conn: &mut MySqlConnection, name: &str) -> u64 {
    insert(
        conn,
        &format!("INSERT INTO projects (name, state) VALUES ('{name}', 'active')"),
    )
    .await
}

/// The `INSERT` of a `login` token of `user_id` whose access hash is SHA-256 of `seed`, with
/// `deviceid` (SQL text), `issueddt`, `refresheddt` and `expiresdt`.
fn token_sql(
    user_id: u64,
    seed: &str,
    device: &str,
    issued: &str,
    refreshed: &str,
    expires: &str,
) -> String {
    format!(
        "INSERT INTO tokens (user_id, kind, access_hash, access_expiresdt, deviceid, issueddt, \
         refresheddt, expiresdt) VALUES ({user_id}, 'login', UNHEX(SHA2('{seed}', 256)), \
         '{refreshed}', {device}, '{issued}', '{refreshed}', '{expires}')"
    )
}

/// A new valid token of `user_id` whose access hash is SHA-256 of `seed`; returns its id.
async fn token(conn: &mut MySqlConnection, user_id: u64, seed: &str) -> u64 {
    insert(
        conn,
        &token_sql(
            user_id,
            seed,
            &format!("'{DEVICE}'"),
            "2026-01-01 00:00:00",
            "2026-01-01 00:00:00",
            "2026-02-01 00:00:00",
        ),
    )
    .await
}

/// The `INSERT` of a login code of `user_id` whose hash is SHA-256 of `seed`; `rest` gives,
/// as SQL text, `deviceid`, `code_challenge`, `redirect_port`, `expiresdt`, `used` and
/// `token_id`.
fn code_sql(user_id: u64, seed: &str, rest: [&str; 6]) -> String {
    let [device, challenge, port, expires, used, token] = rest;
    format!(
        "INSERT INTO auth_codes (code_hash, user_id, kind, deviceid, code_challenge, \
         redirect_port, createddt, expiresdt, used, token_id) VALUES (UNHEX(SHA2('{seed}', 256)), \
         {user_id}, 'login', {device}, {challenge}, {port}, '2026-01-01 00:00:00', {expires}, \
         {used}, {token})"
    )
}

/// A valid `code_challenge`, as SQL text.
const CHALLENGE: &str = "'E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM'";

/// The `rest` of [`code_sql`] for a valid unused code.
fn valid_code() -> [String; 6] {
    [
        format!("'{DEVICE}'"),
        CHALLENGE.to_owned(),
        "NULL".to_owned(),
        "'2026-01-01 00:10:00'".to_owned(),
        "0".to_owned(),
        "NULL".to_owned(),
    ]
}

/// [`code_sql`] with `valid_code` where `change` replaces element `index`.
fn code_with(user_id: u64, seed: &str, index: usize, change: &str) -> String {
    let mut rest = valid_code();
    change.clone_into(&mut rest[index]);
    let refs: [&str; 6] = std::array::from_fn(|i| rest[i].as_str());
    code_sql(user_id, seed, refs)
}

/// Inserts a Work Item with explicit `id` and `kind`.
async fn work_item(conn: &mut MySqlConnection, id: u32, kind: &str) {
    exec(
        conn,
        &format!(
            "INSERT INTO work_items (id, kind, title, description) VALUES ({id}, '{kind}', 't', 'd')"
        ),
    )
    .await;
}

/// The `INSERT` of a Work Item `id` of `kind` with parent `(parent_id, parent_kind)`.
fn child(id: u32, kind: &str, parent_id: u32, parent_kind: &str) -> String {
    format!(
        "INSERT INTO work_items (id, kind, title, description, parent_id, parent_kind) \
         VALUES ({id}, '{kind}', 't', 'd', {parent_id}, '{parent_kind}')"
    )
}

/// `text` followed by a newline, as an ASCII SQL expression (D28 cases).
fn with_newline(text: &str) -> String {
    format!("CONCAT('{text}', CHAR(10 USING ascii))")
}

// ---------------------------------------------------------------------------------------------
// Catalogue against database-schema.md
// ---------------------------------------------------------------------------------------------

/// The `sql` block that follows `heading` in database-schema.md.
fn sql_block(heading: &str) -> &'static str {
    let start = SCHEMA_DOC
        .find(heading)
        .unwrap_or_else(|| panic!("heading {heading:?} in database-schema.md"));
    let rest = &SCHEMA_DOC[start..];
    let open = rest.find("```sql\n").expect("sql block") + "```sql\n".len();
    let len = rest[open..].find("```").expect("end of sql block");
    &rest[open..open + len]
}

/// `sql` without comments, `IF NOT EXISTS`, database qualification and backquotes, with white
/// space collapsed and none next to parentheses and commas.
fn normalise(sql: &str) -> String {
    let uncommented: String = sql
        .lines()
        .map(|line| line.split_once("--").map_or(line, |(code, _)| code))
        .collect::<Vec<_>>()
        .join(" ");
    let unqualified = uncommented
        .replace("IF NOT EXISTS", "")
        .replace("`planner`.", "")
        .replace(&format!("`planner_{PROJECT_PLACEHOLDER}`."), "")
        .replace('`', "");
    let mut out = String::with_capacity(unqualified.len());
    for word in unqualified.split_whitespace() {
        let joins = out.ends_with(['(', ',']) || word.starts_with([')', ',', '(']);
        if !out.is_empty() && !joins {
            out.push(' ');
        }
        out.push_str(word);
    }
    out.replace(" (", "(")
}

/// The table name of a normalised `CREATE TABLE` statement.
fn table_name(statement: &str) -> Option<&str> {
    let rest = statement.strip_prefix("CREATE TABLE ")?;
    rest.split('(').next().map(str::trim)
}

/// `(table, normalised statement)` of every `CREATE TABLE` of `block`, in order.
fn doc_tables(block: &str) -> Vec<(String, String)> {
    block
        .split(';')
        .map(normalise)
        .filter_map(|statement| {
            table_name(&statement).map(|table| (table.to_owned(), statement.clone()))
        })
        .collect()
}

/// The table a normalised `ALTER TABLE` or `DROP TABLE IF EXISTS` statement changes.
fn changed_table(statement: &str) -> Option<&str> {
    let rest = statement
        .strip_prefix("ALTER TABLE ")
        .or_else(|| statement.strip_prefix("DROP TABLE IF EXISTS "))?;
    rest.split_whitespace().next()
}

/// `(table, normalised statement)` of every `CREATE TABLE` step of `catalogue`'s migrations
/// whose table no later step alters or drops, in order; `ALTER TABLE` and `DROP TABLE` are the
/// only other DDL steps.
fn catalogue_tables(
    catalogue: &[planner_data_mariadb::catalogue::CatalogueMigration],
) -> Vec<(String, String)> {
    let statements: Vec<String> = catalogue
        .iter()
        .flat_map(|migration| migration.steps.iter())
        .filter_map(|step| match step {
            Step::Ddl { statement, .. } => Some(normalise(statement)),
            Step::Grant { .. } | Step::Revoke { .. } | Step::Dml { .. } => None,
        })
        .collect();
    statements
        .iter()
        .enumerate()
        .filter_map(|(i, statement)| {
            let Some(table) = table_name(statement) else {
                assert!(
                    changed_table(statement).is_some(),
                    "neither CREATE, ALTER nor DROP TABLE: {statement}"
                );
                return None;
            };
            let changed_later = statements[i + 1..]
                .iter()
                .any(|later| changed_table(later) == Some(table));
            (!changed_later).then(|| (table.to_owned(), statement.clone()))
        })
        .collect()
}

/// Asserts that every `CREATE TABLE` of the catalogue whose table no later migration changes has
/// the spec's DDL, apart from the bookkeeping tables `bookkeeping`, which the migrator creates
/// (D26). With `ordered`, the tables are also the spec's, in its order.
fn assert_catalogue_matches(
    heading: &str,
    catalogue: &[planner_data_mariadb::catalogue::CatalogueMigration],
    bookkeeping: &[&str],
    ordered: bool,
) {
    let doc: Vec<_> = doc_tables(sql_block(heading))
        .into_iter()
        .filter(|(table, _)| !bookkeeping.contains(&table.as_str()))
        .collect();
    let code = catalogue_tables(catalogue);
    if ordered {
        let names = |tables: &[(String, String)]| -> Vec<String> {
            tables.iter().map(|(table, _)| table.clone()).collect()
        };
        assert_eq!(names(&code), names(&doc), "{heading}: tables and order");
    }
    for (table, code) in &code {
        let Some((_, doc)) = doc.iter().find(|(name, _)| name == table) else {
            panic!("{heading}: {table} is not in the spec");
        };
        assert_eq!(code, doc, "{heading}: DDL of {table}");
    }
}

/// The `CREATE TABLE` steps of the central catalogue whose table migration 2 leaves alone, and
/// those of migration 2, are the spec's text (database-schema.md, Central migration 2: the DDL
/// of the central block is the schema after migration 2). The tables migration 2 alters are
/// checked against the migrated database by `central_schema_after_migration_2_equals_the_spec`.
#[tokio::test]
async fn central_catalogue_ddl_equals_the_spec() {
    assert_catalogue_matches(
        "## Central database `planner`",
        CENTRAL_CATALOGUE,
        &["schema_version", "schema_migrations"],
        false,
    );
}

/// D29: the central database the catalogue builds (migration 1, then migration 2) has the
/// tables of the spec's central block, each with the `SHOW CREATE TABLE` the spec's DDL gives
/// in a scratch database (the `AUTO_INCREMENT` counter aside).
#[tokio::test]
async fn central_schema_after_migration_2_equals_the_spec() {
    let mut conn = project("centralsrc").await;
    exec(
        &mut conn,
        "CREATE DATABASE planner_centralref CHARACTER SET utf8mb4 COLLATE utf8mb4_nopad_bin",
    )
    .await;
    exec(&mut conn, "USE planner_centralref").await;
    let block = sql_block("## Central database `planner`");
    let mut spec_tables = Vec::new();
    for statement in block.split(';') {
        if let Some(table) = table_name(&normalise(statement)) {
            spec_tables.push(table.to_owned());
            exec(&mut conn, statement).await;
        }
    }
    let live: BTreeSet<String> = pairs(
        &mut conn,
        "SELECT TABLE_NAME, '' FROM information_schema.TABLES WHERE TABLE_SCHEMA = 'planner'",
    )
    .await
    .into_iter()
    .map(|(table, _)| table)
    .collect();
    let spec: BTreeSet<String> = spec_tables.iter().cloned().collect();
    assert_eq!(live, spec, "the central tables");
    let without_counter = |ddl: String| -> String {
        ddl.split(' ')
            .filter(|word| !word.starts_with("AUTO_INCREMENT="))
            .collect::<Vec<_>>()
            .join(" ")
    };
    for table in &spec_tables {
        let show = |database: &str| format!("SHOW CREATE TABLE {database}.{table}");
        let expected: Vec<(String, String)> = pairs(&mut conn, &show("planner_centralref"))
            .await
            .into_iter()
            .map(|(name, ddl)| (name, without_counter(ddl)))
            .collect();
        let actual: Vec<(String, String)> = pairs(&mut conn, &show("planner"))
            .await
            .into_iter()
            .map(|(name, ddl)| (name, without_counter(ddl)))
            .collect();
        assert_eq!(actual, expected, "planner.{table}");
    }
    exec(&mut conn, "DROP DATABASE planner_centralref").await;
}

#[tokio::test]
async fn project_catalogue_ddl_equals_the_spec() {
    // The tables project migration 2 alters (`work_items`, `audit_log`) are checked against a
    // provisioned database by `project_schema_after_migration_2_equals_the_spec`.
    assert_catalogue_matches(
        "## Project database `planner_<project>`",
        PROJECT_CATALOGUE,
        &["schema_version"],
        false,
    );
    let doc = sql_block("## Project database `planner_<project>`")
        .split(';')
        .map(normalise)
        .find(|statement| statement.starts_with("CREATE DATABASE"))
        .expect("CREATE DATABASE in the project block");
    let project = ProjectName::new("p").expect("valid project name");
    let code =
        normalise(&create_database_statement(&project)).replace("planner_p", "planner_<project>");
    assert_eq!(code, doc, "CREATE DATABASE of a project (D3)");
}

/// D30, D31: a project database built by provisioning (migration 1, then migration 2) has the
/// tables of the spec's project block, each with the `SHOW CREATE TABLE` the spec's DDL gives in
/// a scratch database (the `AUTO_INCREMENT` counter aside): the spec's DDL is the schema after
/// migration 2 (database-schema.md, Project migration 2).
#[tokio::test]
async fn project_schema_after_migration_2_equals_the_spec() {
    let mut conn = project("projsrc").await;
    exec(
        &mut conn,
        "CREATE DATABASE planner_projref CHARACTER SET utf8mb4 COLLATE utf8mb4_nopad_bin",
    )
    .await;
    exec(&mut conn, "USE planner_projref").await;
    let block = sql_block("## Project database `planner_<project>`");
    let mut spec_tables = Vec::new();
    for statement in block.split(';') {
        if let Some(table) = table_name(&normalise(statement)) {
            spec_tables.push(table.to_owned());
            exec(&mut conn, statement).await;
        }
    }
    let live: BTreeSet<String> = pairs(
        &mut conn,
        "SELECT TABLE_NAME, '' FROM information_schema.TABLES WHERE TABLE_SCHEMA = 'planner_projsrc' \
         AND TABLE_NAME <> 'schema_migrations'",
    )
    .await
    .into_iter()
    .map(|(table, _)| table)
    .collect();
    let spec: BTreeSet<String> = spec_tables.iter().cloned().collect();
    assert_eq!(live, spec, "the project tables");
    let without_counter = |ddl: String| -> String {
        ddl.split(' ')
            .filter(|word| !word.starts_with("AUTO_INCREMENT="))
            .collect::<Vec<_>>()
            .join(" ")
    };
    for table in &spec_tables {
        let show = |database: &str| format!("SHOW CREATE TABLE {database}.{table}");
        let expected: Vec<(String, String)> = pairs(&mut conn, &show("planner_projref"))
            .await
            .into_iter()
            .map(|(name, ddl)| {
                (
                    name,
                    without_counter(ddl).replace("planner_projref", "<self>"),
                )
            })
            .collect();
        let actual: Vec<(String, String)> = pairs(&mut conn, &show("planner_projsrc"))
            .await
            .into_iter()
            .map(|(name, ddl)| {
                (
                    name,
                    without_counter(ddl).replace("planner_projsrc", "<self>"),
                )
            })
            .collect();
        assert_eq!(actual, expected, "planner_projsrc.{table}");
    }
    exec(&mut conn, "DROP DATABASE planner_projref").await;
}

/// The bookkeeping tables the migrator creates (D26) are those of the spec: the spec's DDL run in
/// a scratch database gives the same `SHOW CREATE TABLE` as the central and project tables.
#[tokio::test]
async fn bookkeeping_tables_equal_the_spec() {
    let mut conn = project("bookkeeping").await;
    exec(
        &mut conn,
        "CREATE DATABASE planner_docref CHARACTER SET utf8mb4 COLLATE utf8mb4_nopad_bin",
    )
    .await;
    exec(&mut conn, "USE planner_docref").await;
    let block = sql_block("## Central database `planner`");
    for statement in block.split(';').filter(|statement| {
        let normalised = normalise(statement);
        matches!(
            table_name(&normalised),
            Some("schema_version" | "schema_migrations")
        )
    }) {
        exec(&mut conn, statement).await;
    }
    for table in ["schema_version", "schema_migrations"] {
        let show = |database: &str| format!("SHOW CREATE TABLE {database}.{table}");
        let spec: Vec<(String, String)> = pairs(&mut conn, &show("planner_docref")).await;
        for database in ["planner", "planner_bookkeeping"] {
            let live = pairs(&mut conn, &show(database)).await;
            assert_eq!(live, spec, "{database}.{table}");
        }
    }
    exec(&mut conn, "DROP DATABASE planner_docref").await;
}

/// Constraint names declared in `block` (`CONSTRAINT x`, `UNIQUE KEY x`).
fn doc_constraint_names(block: &str) -> BTreeSet<String> {
    let words: Vec<&str> = block.split_whitespace().collect();
    words
        .windows(2)
        .filter(|pair| matches!(pair[0], "CONSTRAINT" | "KEY"))
        .filter(|pair| {
            ["uq_", "ck_", "fk_"]
                .iter()
                .any(|prefix| pair[1].starts_with(prefix))
        })
        .map(|pair| pair[1].to_owned())
        .collect()
}

#[tokio::test]
async fn every_named_constraint_has_a_test() {
    let mut conn = project("names").await;
    let live: BTreeSet<String> = pairs(
        &mut conn,
        "SELECT DISTINCT CONSTRAINT_NAME, '' FROM information_schema.TABLE_CONSTRAINTS \
         WHERE CONSTRAINT_SCHEMA IN ('planner', 'planner_names') \
         AND CONSTRAINT_NAME <> 'PRIMARY'",
    )
    .await
    .into_iter()
    .map(|(name, _)| name)
    .collect();
    let mut spec = doc_constraint_names(sql_block("## Central database `planner`"));
    spec.extend(doc_constraint_names(sql_block(
        "## Project database `planner_<project>`",
    )));
    let tested: BTreeSet<String> = TESTED.iter().map(|&name| name.to_owned()).collect();
    assert_eq!(tested.len(), TESTED.len(), "TESTED has no duplicate");
    assert_eq!(live, spec, "live constraints against database-schema.md");
    assert_eq!(tested, live, "TESTED against the live constraints");
}

// ---------------------------------------------------------------------------------------------
// Database-wide properties
// ---------------------------------------------------------------------------------------------

/// D3: each database defaults to `utf8mb4` / `utf8mb4_nopad_bin`, and every table is `InnoDB`
/// with that collation.
#[tokio::test]
async fn databases_and_tables_use_the_d3_defaults() {
    let mut conn = project("collation").await;
    let databases = pairs(
        &mut conn,
        "SELECT DEFAULT_CHARACTER_SET_NAME, DEFAULT_COLLATION_NAME FROM information_schema.SCHEMATA \
         WHERE SCHEMA_NAME IN ('planner', 'planner_collation')",
    )
    .await;
    assert_eq!(databases.len(), 2);
    for database in databases {
        assert_eq!(
            database,
            ("utf8mb4".to_owned(), "utf8mb4_nopad_bin".to_owned())
        );
    }
    let tables = pairs(
        &mut conn,
        "SELECT CONCAT(TABLE_SCHEMA, '.', TABLE_NAME), CONCAT(ENGINE, ' ', TABLE_COLLATION) \
         FROM information_schema.TABLES WHERE TABLE_SCHEMA IN ('planner', 'planner_collation')",
    )
    .await;
    assert_eq!(tables.len(), 10 + 15, "10 central and 15 project tables");
    for (table, engine) in tables {
        assert_eq!(engine, "InnoDB utf8mb4_nopad_bin", "{table}");
    }
}

/// BR-AUTH-003, BR-AUD-002: `deviceid` is stored only in `tokens`, in `auth_codes` (the
/// device a login code is bound to, D29) and in the two `audit_log` tables.
#[tokio::test]
async fn deviceid_is_only_in_tokens_codes_and_audit_log() {
    let mut conn = project("device").await;
    let columns: Vec<String> = pairs(
        &mut conn,
        "SELECT CONCAT(TABLE_SCHEMA, '.', TABLE_NAME), '' FROM information_schema.COLUMNS \
         WHERE COLUMN_NAME = 'deviceid' AND TABLE_SCHEMA IN ('planner', 'planner_device') \
         ORDER BY 1",
    )
    .await
    .into_iter()
    .map(|(table, _)| table)
    .collect();
    assert_eq!(
        columns,
        [
            "planner.audit_log",
            "planner.auth_codes",
            "planner.tokens",
            "planner_device.audit_log"
        ]
    );
}

/// D6 [S22]: a `DATETIME` written at `+00:00` reads back unchanged at `+05:00`.
#[tokio::test]
async fn datetime_is_not_shifted_by_the_session_time_zone() {
    let mut conn = project("timezone").await;
    work_item(&mut conn, 1, "task").await;
    exec(
        &mut conn,
        "INSERT INTO comments (work_item_id, kind, text, author_id, createddt) \
         VALUES (1, 'NOTE', 'x', 1, '2026-01-01 12:00:00')",
    )
    .await;
    exec(&mut conn, "SET time_zone = '+05:00'").await;
    let read = text(
        &mut conn,
        "SELECT DATE_FORMAT(createddt, '%Y-%m-%d %H:%i:%s') FROM comments",
    )
    .await;
    assert_eq!(read, "2026-01-01 12:00:00");
}

/// D2 [S22]: `AUTO_INCREMENT` counters survive a server restart, so a deleted highest id is never
/// reused. Runs on a container of its own, which it restarts.
#[tokio::test]
async fn auto_increment_survives_a_restart() {
    let db = start_mariadb().await;
    let root = DbAccount {
        user: "root".to_owned(),
        password: ROOT_PASSWORD.to_owned(),
    };
    let runtime = DbAccount {
        user: "planner_runtime".to_owned(),
        password: "runtime".to_owned(),
    };
    let mut config = MariaDbConfig::new(db.host(), runtime, ACCOUNT_HOST, root.clone(), root);
    config.port = db.port();
    let root_url = |port: u16| format!("mysql://root:{ROOT_PASSWORD}@{}:{port}", db.host());

    let mut conn = MySqlConnection::connect(&root_url(db.port()))
        .await
        .expect("root connection");
    exec(
        &mut conn,
        "CREATE DATABASE planner CHARACTER SET utf8mb4 COLLATE utf8mb4_nopad_bin",
    )
    .await;
    exec(
        &mut conn,
        "CREATE USER 'planner_runtime'@'%' IDENTIFIED BY 'runtime'",
    )
    .await;
    migrate_central(&config).await;
    provision(&config, "restart").await;
    exec(&mut conn, "USE planner").await;
    for subject in ["r1", "r2", "r3"] {
        user(&mut conn, subject).await;
    }
    exec(&mut conn, "DELETE FROM users WHERE idp_subject = 'r3'").await;
    for _ in 0..3 {
        exec(
            &mut conn,
            "INSERT INTO planner_restart.work_items (kind, title, description) \
             VALUES ('task', 't', 'd')",
        )
        .await;
    }
    exec(
        &mut conn,
        "DELETE FROM planner_restart.work_items WHERE id = 3",
    )
    .await;
    conn.close().await.expect("close before the restart");

    db.container()
        .stop_with_timeout(Some(60))
        .await
        .expect("stop the container");
    db.container().start().await.expect("restart the container");
    let port = db
        .container()
        .get_host_port_ipv4(3306)
        .await
        .expect("port after the restart");
    let mut conn = reconnect(&format!("{}/planner", root_url(port))).await;

    assert_eq!(
        user(&mut conn, "r4").await,
        4,
        "users counter after the restart"
    );
    let id = insert(
        &mut conn,
        "INSERT INTO planner_restart.work_items (kind, title, description) \
         VALUES ('task', 't', 'd')",
    )
    .await;
    assert_eq!(id, 4, "work_items counter after the restart");
}

/// Connects to `url`, retrying while the restarted server starts (at most two minutes).
async fn reconnect(url: &str) -> MySqlConnection {
    for _ in 0..240 {
        if let Ok(conn) = MySqlConnection::connect(url).await {
            return conn;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    panic!("the restarted server does not accept connections");
}

// ---------------------------------------------------------------------------------------------
// Central database: one test per named constraint
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn ck_schema_version_single_central() {
    let mut conn = central().await;
    check(
        &mut conn,
        "INSERT INTO schema_version (id, version, applieddt) VALUES (2, 0, '2026-01-01 00:00:00')",
        "ck_schema_version_single",
    )
    .await;
}

#[tokio::test]
async fn uq_users_idp_subject() {
    let mut conn = central().await;
    user(&mut conn, "uq-users-a").await;
    duplicate(
        &mut conn,
        "INSERT INTO users (idp_subject) VALUES ('uq-users-a')",
        "uq_users_idp_subject",
    )
    .await;
}

#[tokio::test]
async fn ck_users_idp_subject() {
    let mut conn = central().await;
    user(&mut conn, "ck users ~ a").await;
    let insert = |value: &str| format!("INSERT INTO users (idp_subject) VALUES ({value})");
    for value in [
        "''".to_owned(),
        "' ck-users-b'".to_owned(),
        "'ck-users-c '".to_owned(),
        "CONCAT('ck-users', CHAR(9 USING ascii), 'd')".to_owned(),
        with_newline("ck-users-e"),
    ] {
        check(&mut conn, &insert(&value), "ck_users_idp_subject").await;
    }
}

#[tokio::test]
async fn ck_users_displayname() {
    let mut conn = central().await;
    exec(
        &mut conn,
        "INSERT INTO users (idp_subject, displayname) VALUES ('ck-dn-a', NULL), ('ck-dn-b', 'B')",
    )
    .await;
    check(
        &mut conn,
        "INSERT INTO users (idp_subject, displayname) VALUES ('ck-dn-c', '')",
        "ck_users_displayname",
    )
    .await;
}

#[tokio::test]
async fn ck_users_is_admin() {
    let mut conn = central().await;
    exec(
        &mut conn,
        "INSERT INTO users (idp_subject, is_admin) VALUES ('ck-adm-a', 0), ('ck-adm-b', 1)",
    )
    .await;
    check(
        &mut conn,
        "INSERT INTO users (idp_subject, is_admin) VALUES ('ck-adm-c', 2)",
        "ck_users_is_admin",
    )
    .await;
}

#[tokio::test]
async fn ck_users_is_deactivated() {
    let mut conn = central().await;
    exec(
        &mut conn,
        "INSERT INTO users (idp_subject, is_deactivated) VALUES ('ck-dea-a', 0), ('ck-dea-b', 1)",
    )
    .await;
    check(
        &mut conn,
        "INSERT INTO users (idp_subject, is_deactivated) VALUES ('ck-dea-c', 2)",
        "ck_users_is_deactivated",
    )
    .await;
}

#[tokio::test]
async fn uq_projects_name() {
    let mut conn = central().await;
    central_project(&mut conn, "uq_projects").await;
    duplicate(
        &mut conn,
        "INSERT INTO projects (name, state) VALUES ('uq_projects', 'provisioning')",
        "uq_projects_name",
    )
    .await;
}

#[tokio::test]
async fn ck_projects_name() {
    let mut conn = central().await;
    central_project(&mut conn, "ck_projects_9").await;
    let insert =
        |value: &str| format!("INSERT INTO projects (name, state) VALUES ({value}, 'active')");
    for value in [
        "''".to_owned(),
        "'Ck_projects'".to_owned(),
        "'9ck_projects'".to_owned(),
        "'ck-projects'".to_owned(),
        // D28: `$` would accept a trailing newline.
        with_newline("ck_projects_nl"),
    ] {
        check(&mut conn, &insert(&value), "ck_projects_name").await;
    }
}

#[tokio::test]
async fn uq_project_roles() {
    let mut conn = central().await;
    let project = central_project(&mut conn, "uq_roles").await;
    let user = user(&mut conn, "uq-roles").await;
    let sql = format!(
        "INSERT INTO project_roles (project_id, user_id, role) VALUES ({project}, {user}, 'owner')"
    );
    exec(&mut conn, &sql).await;
    duplicate(
        &mut conn,
        &sql.replace("'owner'", "'viewer'"),
        "uq_project_roles",
    )
    .await;
}

#[tokio::test]
async fn fk_project_roles_project() {
    let mut conn = central().await;
    let user = user(&mut conn, "fk-roles-project").await;
    no_parent(
        &mut conn,
        &format!(
            "INSERT INTO project_roles (project_id, user_id, role) VALUES (65535, {user}, 'member')"
        ),
        "fk_project_roles_project",
    )
    .await;
}

#[tokio::test]
async fn fk_project_roles_user() {
    let mut conn = central().await;
    let project = central_project(&mut conn, "fk_roles_user").await;
    no_parent(
        &mut conn,
        &format!(
            "INSERT INTO project_roles (project_id, user_id, role) \
             VALUES ({project}, 16777215, 'member')"
        ),
        "fk_project_roles_user",
    )
    .await;
    let user = user(&mut conn, "fk-roles-user").await;
    exec(
        &mut conn,
        &format!(
            "INSERT INTO project_roles (project_id, user_id, role) VALUES ({project}, {user}, 'member')"
        ),
    )
    .await;
    referenced(
        &mut conn,
        &format!("DELETE FROM users WHERE id = {user}"),
        "fk_project_roles_user",
    )
    .await;
}

#[tokio::test]
async fn uq_tokens_access_hash() {
    let mut conn = central().await;
    let user = user(&mut conn, "uq-tokens").await;
    token(&mut conn, user, "uq-tokens").await;
    duplicate(
        &mut conn,
        &token_sql(
            user,
            "uq-tokens",
            &format!("'{DEVICE}'"),
            "2026-01-01 00:00:00",
            "2026-01-01 00:00:00",
            "2026-02-01 00:00:00",
        ),
        "uq_tokens_access_hash",
    )
    .await;
}

#[tokio::test]
async fn fk_tokens_user() {
    let mut conn = central().await;
    no_parent(
        &mut conn,
        &token_sql(
            16_777_215,
            "fk-tokens-a",
            &format!("'{DEVICE}'"),
            "2026-01-01 00:00:00",
            "2026-01-01 00:00:00",
            "2026-02-01 00:00:00",
        ),
        "fk_tokens_user",
    )
    .await;
    let user = user(&mut conn, "fk-tokens").await;
    token(&mut conn, user, "fk-tokens-b").await;
    referenced(
        &mut conn,
        &format!("DELETE FROM users WHERE id = {user}"),
        "fk_tokens_user",
    )
    .await;
}

#[tokio::test]
async fn ck_tokens_deviceid() {
    let mut conn = central().await;
    let user = user(&mut conn, "ck-tokens-device").await;
    token(&mut conn, user, "ck-tokens-device").await;
    for (seed, device) in [
        ("d1", "'AbCdEfGhIjKlMnOpQrStUv1'".to_owned()),
        ("d2", "'AbCdEfGhIjKlMnOpQrStUv-2'".to_owned()),
        ("d3", "'GUI'".to_owned()),
        ("d4", with_newline("AbCdEfGhIjKlMnOpQrStUv1")),
    ] {
        let sql = token_sql(
            user,
            seed,
            &device,
            "2026-01-01 00:00:00",
            "2026-01-01 00:00:00",
            "2026-02-01 00:00:00",
        );
        check(&mut conn, &sql, "ck_tokens_deviceid").await;
    }
}

#[tokio::test]
async fn ck_tokens_expiry() {
    let mut conn = central().await;
    let user = user(&mut conn, "ck-tokens-expiry").await;
    for (seed, expires) in [("e1", "2026-01-01 00:00:00"), ("e2", "2025-12-31 23:59:59")] {
        let sql = token_sql(
            user,
            seed,
            &format!("'{DEVICE}'"),
            "2026-01-01 00:00:00",
            "2026-01-01 00:00:00",
            expires,
        );
        check(&mut conn, &sql, "ck_tokens_expiry").await;
    }
}

#[tokio::test]
async fn ck_tokens_revoked() {
    let mut conn = central().await;
    let user = user(&mut conn, "ck-tokens-revoked").await;
    let token = token(&mut conn, user, "ck-tokens-revoked").await;
    exec(
        &mut conn,
        &format!("UPDATE tokens SET revoked = 1 WHERE id = {token}"),
    )
    .await;
    check(
        &mut conn,
        &format!("UPDATE tokens SET revoked = 2 WHERE id = {token}"),
        "ck_tokens_revoked",
    )
    .await;
}

#[tokio::test]
async fn ck_tokens_refreshed() {
    let mut conn = central().await;
    let user = user(&mut conn, "ck-tokens-refreshed").await;
    let sql = token_sql(
        user,
        "r1",
        &format!("'{DEVICE}'"),
        "2026-01-01 00:00:00",
        "2025-12-31 23:59:59",
        "2026-02-01 00:00:00",
    );
    check(&mut conn, &sql, "ck_tokens_refreshed").await;
}

#[tokio::test]
async fn uq_refresh_credentials_hash() {
    let mut conn = central().await;
    let user = user(&mut conn, "uq-refresh").await;
    let token = token(&mut conn, user, "uq-refresh").await;
    let sql = format!(
        "INSERT INTO refresh_credentials (token_id, secret_hash, issueddt) \
         VALUES ({token}, UNHEX(SHA2('uq-refresh', 256)), '2026-01-01 00:00:00')"
    );
    exec(&mut conn, &sql).await;
    duplicate(&mut conn, &sql, "uq_refresh_credentials_hash").await;
}

#[tokio::test]
async fn fk_refresh_credentials_token() {
    let mut conn = central().await;
    no_parent(
        &mut conn,
        "INSERT INTO refresh_credentials (token_id, secret_hash, issueddt) \
         VALUES (16777215, UNHEX(SHA2('fk-refresh-a', 256)), '2026-01-01 00:00:00')",
        "fk_refresh_credentials_token",
    )
    .await;
    let user = user(&mut conn, "fk-refresh").await;
    let token = token(&mut conn, user, "fk-refresh").await;
    exec(
        &mut conn,
        &format!(
            "INSERT INTO refresh_credentials (token_id, secret_hash, issueddt) \
             VALUES ({token}, UNHEX(SHA2('fk-refresh-b', 256)), '2026-01-01 00:00:00')"
        ),
    )
    .await;
    referenced(
        &mut conn,
        &format!("DELETE FROM tokens WHERE id = {token}"),
        "fk_refresh_credentials_token",
    )
    .await;
}

#[tokio::test]
async fn ck_refresh_credentials_replaced() {
    let mut conn = central().await;
    let user = user(&mut conn, "ck-refresh").await;
    let token = token(&mut conn, user, "ck-refresh").await;
    check(
        &mut conn,
        &format!(
            "INSERT INTO refresh_credentials (token_id, secret_hash, issueddt, replaced) \
             VALUES ({token}, UNHEX(SHA2('ck-refresh', 256)), '2026-01-01 00:00:00', 2)"
        ),
        "ck_refresh_credentials_replaced",
    )
    .await;
}

#[tokio::test]
async fn fk_auth_codes_user() {
    let mut conn = central().await;
    no_parent(
        &mut conn,
        &code_with(16_777_215, "fk-codes-a", 0, &format!("'{DEVICE}'")),
        "fk_auth_codes_user",
    )
    .await;
    let user = user(&mut conn, "fk-codes").await;
    exec(
        &mut conn,
        &code_with(user, "fk-codes-b", 0, &format!("'{DEVICE}'")),
    )
    .await;
    referenced(
        &mut conn,
        &format!("DELETE FROM users WHERE id = {user}"),
        "fk_auth_codes_user",
    )
    .await;
}

#[tokio::test]
async fn fk_auth_codes_token() {
    let mut conn = central().await;
    let user = user(&mut conn, "fk-codes-token").await;
    let mut rest = valid_code();
    "1".clone_into(&mut rest[4]);
    "16777215".clone_into(&mut rest[5]);
    let refs: [&str; 6] = std::array::from_fn(|i| rest[i].as_str());
    no_parent(
        &mut conn,
        &code_sql(user, "fk-codes-token-a", refs),
        "fk_auth_codes_token",
    )
    .await;
    let token = token(&mut conn, user, "fk-codes-token").await;
    rest[5] = token.to_string();
    let refs: [&str; 6] = std::array::from_fn(|i| rest[i].as_str());
    exec(&mut conn, &code_sql(user, "fk-codes-token-b", refs)).await;
    referenced(
        &mut conn,
        &format!("DELETE FROM tokens WHERE id = {token}"),
        "fk_auth_codes_token",
    )
    .await;
}

#[tokio::test]
async fn ck_auth_codes_deviceid() {
    let mut conn = central().await;
    let user = user(&mut conn, "ck-codes-device").await;
    for (seed, device) in [
        ("d1", "'GUI'".to_owned()),
        ("d2", "'AbCdEfGhIjKlMnOpQrStUv-2'".to_owned()),
        ("d3", with_newline("AbCdEfGhIjKlMnOpQrStUv1")),
    ] {
        check(
            &mut conn,
            &code_with(user, seed, 0, &device),
            "ck_auth_codes_deviceid",
        )
        .await;
    }
}

#[tokio::test]
async fn ck_auth_codes_challenge() {
    let mut conn = central().await;
    let user = user(&mut conn, "ck-codes-challenge").await;
    for (seed, challenge) in [
        (
            "c1",
            "'E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-c+'".to_owned(),
        ),
        (
            "c2",
            "'E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-c'".to_owned(),
        ),
        (
            "c3",
            with_newline("E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-c"),
        ),
    ] {
        check(
            &mut conn,
            &code_with(user, seed, 1, &challenge),
            "ck_auth_codes_challenge",
        )
        .await;
    }
}

#[tokio::test]
async fn ck_auth_codes_port() {
    let mut conn = central().await;
    let user = user(&mut conn, "ck-codes-port").await;
    exec(&mut conn, &code_with(user, "p1", 2, "65535")).await;
    check(
        &mut conn,
        &code_with(user, "p2", 2, "0"),
        "ck_auth_codes_port",
    )
    .await;
}

#[tokio::test]
async fn ck_auth_codes_expiry() {
    let mut conn = central().await;
    let user = user(&mut conn, "ck-codes-expiry").await;
    check(
        &mut conn,
        &code_with(user, "x1", 3, "'2026-01-01 00:00:00'"),
        "ck_auth_codes_expiry",
    )
    .await;
}

#[tokio::test]
async fn ck_auth_codes_used() {
    let mut conn = central().await;
    let user = user(&mut conn, "ck-codes-used").await;
    check(
        &mut conn,
        &code_with(user, "u1", 4, "2"),
        "ck_auth_codes_used",
    )
    .await;
}

#[tokio::test]
async fn ck_auth_codes_token() {
    let mut conn = central().await;
    let user = user(&mut conn, "ck-codes-token").await;
    // Used without a token; unused with a token.
    check(
        &mut conn,
        &code_with(user, "t1", 4, "1"),
        "ck_auth_codes_token",
    )
    .await;
    let token = token(&mut conn, user, "ck-codes-token").await;
    check(
        &mut conn,
        &code_with(user, "t2", 5, &token.to_string()),
        "ck_auth_codes_token",
    )
    .await;
}

/// A `sessions` row for `user_id` with id hash SHA-256 of `seed`.
fn session(user_id: u64, seed: &str, created: &str, last_seen: &str) -> String {
    format!(
        "INSERT INTO sessions (id_hash, user_id, csrf_token, createddt, lastseendt) \
         VALUES (UNHEX(SHA2('{seed}', 256)), {user_id}, UNHEX(SHA2('csrf', 256)), \
         '{created}', '{last_seen}')"
    )
}

#[tokio::test]
async fn fk_sessions_user() {
    let mut conn = central().await;
    no_parent(
        &mut conn,
        &session(
            16_777_215,
            "fk-sessions-a",
            "2026-01-01 00:00:00",
            "2026-01-01 00:00:00",
        ),
        "fk_sessions_user",
    )
    .await;
    let user = user(&mut conn, "fk-sessions").await;
    exec(
        &mut conn,
        &session(
            user,
            "fk-sessions-b",
            "2026-01-01 00:00:00",
            "2026-01-01 00:00:00",
        ),
    )
    .await;
    referenced(
        &mut conn,
        &format!("DELETE FROM users WHERE id = {user}"),
        "fk_sessions_user",
    )
    .await;
}

#[tokio::test]
async fn ck_sessions_seen() {
    let mut conn = central().await;
    let user = user(&mut conn, "ck-sessions").await;
    exec(
        &mut conn,
        &session(
            user,
            "ck-sessions-a",
            "2026-01-01 00:00:00",
            "2026-01-01 00:00:00",
        ),
    )
    .await;
    check(
        &mut conn,
        &session(
            user,
            "ck-sessions-b",
            "2026-01-01 00:00:00",
            "2025-12-31 23:59:59",
        ),
        "ck_sessions_seen",
    )
    .await;
}

/// The `audit_log` `INSERT` of `deviceid` expression `device` with `entity` (both databases).
fn audit(entity: &str, device: &str) -> String {
    format!(
        "INSERT INTO audit_log (createddt, user_id, deviceid, action, entity, entityid) \
         VALUES ('2026-01-01 00:00:00', 1, {device}, 'create', '{entity}', 1)"
    )
}

/// `ck_audit_log_deviceid` on the `audit_log` of `conn`'s database.
async fn assert_audit_deviceid(conn: &mut MySqlConnection, entity: &str) {
    exec(conn, &audit(entity, "'GUI'")).await;
    exec(conn, &audit(entity, &format!("'{DEVICE}'"))).await;
    for device in [
        "''".to_owned(),
        "'gui'".to_owned(),
        "'AbCdEfGhIjKlMnOpQrStUv1'".to_owned(),
        "'AbCdEfGhIjKlMnOpQrStUv_2'".to_owned(),
        with_newline("AbCdEfGhIjKlMnOpQrStUv1"),
    ] {
        check(conn, &audit(entity, &device), "ck_audit_log_deviceid").await;
    }
}

#[tokio::test]
async fn ck_audit_log_deviceid_central() {
    assert_audit_deviceid(&mut central().await, "user").await;
}

/// `ck_audit_log_changes` (D31) on the `audit_log` of `conn`'s database: NULL and a JSON array
/// pass, text that is not JSON is refused.
async fn assert_audit_changes(conn: &mut MySqlConnection, entity: &str) {
    let insert = |changes: &str| {
        format!(
            "INSERT INTO audit_log (createddt, user_id, deviceid, action, entity, entityid, \
             changes) VALUES ('2026-01-01 00:00:00.250', 1, 'GUI', 'modify', '{entity}', 1, \
             {changes})"
        )
    };
    exec(conn, &insert("NULL")).await;
    exec(conn, &insert(r#"'[{"field":"desc"}]'"#)).await;
    for changes in ["''", "'['", "'{\"field\"'", "'not json'"] {
        check(conn, &insert(changes), "ck_audit_log_changes").await;
    }
}

#[tokio::test]
async fn ck_audit_log_changes_central() {
    assert_audit_changes(&mut central().await, "user").await;
}

#[tokio::test]
async fn ck_audit_log_changes_project() {
    assert_audit_changes(&mut project("ck_audit_changes").await, "workitem").await;
}

// ---------------------------------------------------------------------------------------------
// Project database: one test per named constraint
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn ck_schema_version_single_project() {
    let mut conn = project("ck_schema_version").await;
    check(
        &mut conn,
        "INSERT INTO schema_version (id, version, applieddt) VALUES (2, 0, '2026-01-01 00:00:00')",
        "ck_schema_version_single",
    )
    .await;
}

#[tokio::test]
async fn ck_audit_checkpoint_single() {
    let mut conn = project("ck_checkpoint_single").await;
    check(
        &mut conn,
        "INSERT INTO audit_checkpoint (id, upto_id, entries) VALUES (2, 0, 0)",
        "ck_audit_checkpoint_single",
    )
    .await;
}

#[tokio::test]
async fn ck_audit_checkpoint_entries() {
    let mut conn = project("ck_checkpoint_entries").await;
    check(
        &mut conn,
        "UPDATE audit_checkpoint SET upto_id = 4, entries = 5 WHERE id = 1",
        "ck_audit_checkpoint_entries",
    )
    .await;
}

#[tokio::test]
async fn ck_project_settings_single() {
    let mut conn = project("ck_settings_single").await;
    check(
        &mut conn,
        "INSERT INTO project_settings (id) VALUES (2)",
        "ck_project_settings_single",
    )
    .await;
}

#[tokio::test]
async fn ck_project_settings_description() {
    let mut conn = project("ck_settings_desc").await;
    exec(
        &mut conn,
        "UPDATE project_settings SET description = 'd' WHERE id = 1",
    )
    .await;
    check(
        &mut conn,
        "UPDATE project_settings SET description = '' WHERE id = 1",
        "ck_project_settings_description",
    )
    .await;
}

/// The `INSERT` of a Sprint `name` in `state`, from `start` to `end`.
fn sprint(name: &str, state: &str, start: &str, end: &str) -> String {
    format!(
        "INSERT INTO sprints (name, startdt, enddt, state) \
         VALUES ('{name}', '{start}', '{end}', '{state}')"
    )
}

/// [S22], D5: `s1` and `S1` collide.
#[tokio::test]
async fn uq_sprints_name() {
    let mut conn = project("uq_sprints_name").await;
    exec(
        &mut conn,
        &sprint("s1", "planned", "2026-01-01", "2026-01-14"),
    )
    .await;
    duplicate(
        &mut conn,
        &sprint("S1", "planned", "2026-01-01", "2026-01-14"),
        "uq_sprints_name",
    )
    .await;
}

/// [S22], BR-SPR-001: a second active Sprint is refused; planned and closed ones coexist.
#[tokio::test]
async fn uq_sprints_one_active() {
    let mut conn = project("uq_sprints_active").await;
    for (name, state) in [
        ("a", "active"),
        ("p1", "planned"),
        ("p2", "planned"),
        ("c1", "closed"),
        ("c2", "closed"),
    ] {
        exec(&mut conn, &sprint(name, state, "2026-01-01", "2026-01-14")).await;
    }
    duplicate(
        &mut conn,
        &sprint("b", "active", "2026-01-01", "2026-01-14"),
        "uq_sprints_one_active",
    )
    .await;
    duplicate(
        &mut conn,
        "UPDATE sprints SET state = 'active' WHERE name = 'p1'",
        "uq_sprints_one_active",
    )
    .await;
}

#[tokio::test]
async fn ck_sprints_name() {
    let mut conn = project("ck_sprints_name").await;
    check(
        &mut conn,
        &sprint("", "planned", "2026-01-01", "2026-01-14"),
        "ck_sprints_name",
    )
    .await;
}

#[tokio::test]
async fn ck_sprints_goal() {
    let mut conn = project("ck_sprints_goal").await;
    exec(
        &mut conn,
        &sprint("s", "planned", "2026-01-01", "2026-01-14"),
    )
    .await;
    exec(&mut conn, "UPDATE sprints SET goal = 'g'").await;
    check(&mut conn, "UPDATE sprints SET goal = ''", "ck_sprints_goal").await;
}

#[tokio::test]
async fn ck_sprints_dates() {
    let mut conn = project("ck_sprints_dates").await;
    exec(
        &mut conn,
        &sprint("same", "planned", "2026-01-01", "2026-01-01"),
    )
    .await;
    check(
        &mut conn,
        &sprint("back", "planned", "2026-01-02", "2026-01-01"),
        "ck_sprints_dates",
    )
    .await;
}

/// [S22], D5: `Versao` and `Versão` collide.
#[tokio::test]
async fn uq_releases_name() {
    let mut conn = project("uq_releases_name").await;
    exec(&mut conn, "INSERT INTO releases (name) VALUES ('Versao')").await;
    duplicate(
        &mut conn,
        "INSERT INTO releases (name) VALUES ('Versão')",
        "uq_releases_name",
    )
    .await;
}

#[tokio::test]
async fn ck_releases_name() {
    let mut conn = project("ck_releases_name").await;
    check(
        &mut conn,
        "INSERT INTO releases (name) VALUES ('')",
        "ck_releases_name",
    )
    .await;
}

#[tokio::test]
async fn ck_releases_description() {
    let mut conn = project("ck_releases_desc").await;
    exec(
        &mut conn,
        "INSERT INTO releases (name, description) VALUES ('r1', NULL), ('r2', 'd')",
    )
    .await;
    check(
        &mut conn,
        "INSERT INTO releases (name, description) VALUES ('r3', '')",
        "ck_releases_description",
    )
    .await;
}

/// `uq_work_items_id_kind` is the target of the composite parent and blocker foreign keys. As a
/// superset of the primary key it can never be broken alone: a duplicate `(id, kind)` is first a
/// duplicate `id`. The test proves its columns, and that the key it makes the composite FKs
/// check is the real `(id, kind)`.
#[tokio::test]
async fn uq_work_items_id_kind() {
    let mut conn = project("uq_work_items").await;
    let columns = text(
        &mut conn,
        "SELECT GROUP_CONCAT(COLUMN_NAME ORDER BY SEQ_IN_INDEX) FROM information_schema.STATISTICS \
         WHERE TABLE_SCHEMA = 'planner_uq_work_items' AND TABLE_NAME = 'work_items' \
         AND INDEX_NAME = 'uq_work_items_id_kind' AND NON_UNIQUE = 0",
    )
    .await;
    assert_eq!(columns, "id,kind");
    work_item(&mut conn, 1, "epic").await;
    refused(
        &mut conn,
        "INSERT INTO work_items (id, kind, title, description) VALUES (1, 'epic', 't', 'd')",
        DUPLICATE,
        "for key '",
    )
    .await;
    // (1, 'feature') is not a key of work_items, so it is no valid parent reference.
    no_parent(
        &mut conn,
        &child(2, "userstory", 1, "feature"),
        "fk_work_items_parent",
    )
    .await;
}

#[tokio::test]
async fn fk_work_items_parent() {
    let mut conn = project("fk_wi_parent").await;
    no_parent(
        &mut conn,
        &child(1, "feature", 99, "epic"),
        "fk_work_items_parent",
    )
    .await;
    work_item(&mut conn, 1, "userstory").await;
    // The hierarchy allows a task under a defect, but item 1 is a user story (parent_kind
    // always equals the parent's real kind).
    no_parent(
        &mut conn,
        &child(2, "task", 1, "defect"),
        "fk_work_items_parent",
    )
    .await;
    exec(&mut conn, &child(2, "task", 1, "userstory")).await;
    referenced(
        &mut conn,
        "DELETE FROM work_items WHERE id = 1",
        "fk_work_items_parent",
    )
    .await;
    // ON UPDATE RESTRICT: no kind change while children exist.
    referenced(
        &mut conn,
        "UPDATE work_items SET kind = 'defect' WHERE id = 1",
        "fk_work_items_parent",
    )
    .await;
}

#[tokio::test]
async fn fk_work_items_sprint() {
    let mut conn = project("fk_wi_sprint").await;
    no_parent(
        &mut conn,
        "INSERT INTO work_items (kind, title, description, sprint_id) VALUES ('task', 't', 'd', 9)",
        "fk_work_items_sprint",
    )
    .await;
    exec(
        &mut conn,
        &sprint("s", "planned", "2026-01-01", "2026-01-14"),
    )
    .await;
    exec(
        &mut conn,
        "INSERT INTO work_items (kind, title, description, sprint_id) VALUES ('task', 't', 'd', 1)",
    )
    .await;
    referenced(
        &mut conn,
        "DELETE FROM sprints WHERE id = 1",
        "fk_work_items_sprint",
    )
    .await;
}

#[tokio::test]
async fn fk_work_items_release() {
    let mut conn = project("fk_wi_release").await;
    no_parent(
        &mut conn,
        "INSERT INTO work_items (kind, title, description, release_id) VALUES ('task', 't', 'd', 9)",
        "fk_work_items_release",
    )
    .await;
    exec(&mut conn, "INSERT INTO releases (id, name) VALUES (1, 'r')").await;
    exec(
        &mut conn,
        "INSERT INTO work_items (kind, title, description, release_id) VALUES ('task', 't', 'd', 1)",
    )
    .await;
    referenced(
        &mut conn,
        "DELETE FROM releases WHERE id = 1",
        "fk_work_items_release",
    )
    .await;
}

#[tokio::test]
async fn ck_work_items_title() {
    let mut conn = project("ck_wi_title").await;
    check(
        &mut conn,
        "INSERT INTO work_items (kind, title, description) VALUES ('task', '', 'd')",
        "ck_work_items_title",
    )
    .await;
}

#[tokio::test]
async fn ck_work_items_description() {
    let mut conn = project("ck_wi_description").await;
    check(
        &mut conn,
        "INSERT INTO work_items (kind, title, description) VALUES ('task', 't', '')",
        "ck_work_items_description",
    )
    .await;
}

#[tokio::test]
async fn ck_work_items_parent_pair() {
    let mut conn = project("ck_wi_parent_pair").await;
    work_item(&mut conn, 1, "epic").await;
    for (parent_id, parent_kind) in [("1", "NULL"), ("NULL", "'epic'")] {
        check(
            &mut conn,
            &format!(
                "INSERT INTO work_items (kind, title, description, parent_id, parent_kind) \
                 VALUES ('feature', 't', 'd', {parent_id}, {parent_kind})"
            ),
            "ck_work_items_parent_pair",
        )
        .await;
    }
}

/// [S22]: a task under an epic is refused (BR-WI-014).
#[tokio::test]
async fn ck_work_items_hierarchy() {
    let mut conn = project("ck_wi_hierarchy").await;
    work_item(&mut conn, 1, "epic").await;
    check(
        &mut conn,
        &child(2, "task", 1, "epic"),
        "ck_work_items_hierarchy",
    )
    .await;
}

/// BR-WI-014, BR-WI-015, BR-WI-016: of the 64 (kind, parent kind) pairs only the 6 of strictly
/// decreasing rank are accepted, so neither a self-parent nor a cycle can be built.
#[tokio::test]
async fn work_item_hierarchy_is_a_strict_tree() {
    const KINDS: [&str; 8] = [
        "epic",
        "feature",
        "userstory",
        "task",
        "defect",
        "refactoring",
        "spike",
        "issue",
    ];
    const ALLOWED: [(&str, &str); 6] = [
        ("feature", "epic"),
        ("userstory", "feature"),
        ("task", "userstory"),
        ("task", "defect"),
        ("task", "refactoring"),
        ("task", "spike"),
    ];
    let mut conn = project("wi_tree").await;
    for (index, kind) in (1..).zip(KINDS) {
        work_item(&mut conn, index, kind).await;
    }
    let mut id = 100;
    for (parent_id, parent_kind) in (1..).zip(KINDS) {
        for kind in KINDS {
            id += 1;
            let sql = child(id, kind, parent_id, parent_kind);
            if ALLOWED.contains(&(kind, parent_kind)) {
                exec(&mut conn, &sql).await;
            } else {
                check(&mut conn, &sql, "ck_work_items_hierarchy").await;
            }
        }
    }
    // Self-parent: an item cannot name itself, whatever its kind.
    for (index, kind) in (1..).zip(KINDS) {
        check(
            &mut conn,
            &format!(
                "UPDATE work_items SET parent_id = {index}, parent_kind = '{kind}' WHERE id = {index}"
            ),
            "ck_work_items_hierarchy",
        )
        .await;
    }
    // Cycle: epic 1 <- feature 2 is allowed; putting epic 1 under feature 2 is refused.
    exec(
        &mut conn,
        "UPDATE work_items SET parent_id = 1, parent_kind = 'epic' WHERE id = 2",
    )
    .await;
    check(
        &mut conn,
        "UPDATE work_items SET parent_id = 2, parent_kind = 'feature' WHERE id = 1",
        "ck_work_items_hierarchy",
    )
    .await;
}

#[tokio::test]
async fn ck_work_items_sprint_kind() {
    let mut conn = project("ck_wi_sprint_kind").await;
    exec(
        &mut conn,
        &sprint("s", "planned", "2026-01-01", "2026-01-14"),
    )
    .await;
    let insert = |kind: &str| {
        format!(
            "INSERT INTO work_items (kind, title, description, sprint_id) VALUES ('{kind}', 't', 'd', 1)"
        )
    };
    exec(&mut conn, &insert("task")).await;
    exec(&mut conn, &insert("issue")).await;
    for kind in ["epic", "feature"] {
        check(&mut conn, &insert(kind), "ck_work_items_sprint_kind").await;
    }
}

#[tokio::test]
async fn ck_work_items_release_kind() {
    let mut conn = project("ck_wi_release_kind").await;
    exec(&mut conn, "INSERT INTO releases (id, name) VALUES (1, 'r')").await;
    let insert = |kind: &str| {
        format!(
            "INSERT INTO work_items (kind, title, description, release_id) VALUES ('{kind}', 't', 'd', 1)"
        )
    };
    exec(&mut conn, &insert("epic")).await;
    check(&mut conn, &insert("issue"), "ck_work_items_release_kind").await;
}

/// [S22]: a blocker that is not an issue is refused by the composite FK (`blocker_kind` defaults
/// to `issue`).
#[tokio::test]
async fn fk_blockings_blocker() {
    let mut conn = project("fk_blockings_blocker").await;
    work_item(&mut conn, 1, "task").await;
    work_item(&mut conn, 2, "issue").await;
    work_item(&mut conn, 3, "task").await;
    exec(
        &mut conn,
        "INSERT INTO blockings (blocker_id, blocked_id) VALUES (2, 3)",
    )
    .await;
    no_parent(
        &mut conn,
        "INSERT INTO blockings (blocker_id, blocked_id) VALUES (1, 3)",
        "fk_blockings_blocker",
    )
    .await;
    no_parent(
        &mut conn,
        "INSERT INTO blockings (blocker_id, blocked_id) VALUES (99, 3)",
        "fk_blockings_blocker",
    )
    .await;
}

#[tokio::test]
async fn fk_blockings_blocked() {
    let mut conn = project("fk_blockings_blocked").await;
    work_item(&mut conn, 1, "issue").await;
    no_parent(
        &mut conn,
        "INSERT INTO blockings (blocker_id, blocked_id) VALUES (1, 99)",
        "fk_blockings_blocked",
    )
    .await;
}

#[tokio::test]
async fn ck_blockings_blocker_is_issue() {
    let mut conn = project("ck_blocker_issue").await;
    work_item(&mut conn, 1, "task").await;
    work_item(&mut conn, 2, "task").await;
    check(
        &mut conn,
        "INSERT INTO blockings (blocker_id, blocker_kind, blocked_id) VALUES (1, 'task', 2)",
        "ck_blockings_blocker_is_issue",
    )
    .await;
}

/// [S22]: an issue cannot block itself.
#[tokio::test]
async fn ck_blockings_not_self() {
    let mut conn = project("ck_blockings_self").await;
    work_item(&mut conn, 1, "issue").await;
    check(
        &mut conn,
        "INSERT INTO blockings (blocker_id, blocked_id) VALUES (1, 1)",
        "ck_blockings_not_self",
    )
    .await;
}

/// The `INSERT` of tag `name` with value expression `value`.
fn tag(name: &str, value: &str) -> String {
    format!("INSERT INTO tags (name, value) VALUES ('{name}', {value})")
}

/// [S22], BR-TAG-002: a second simple `frontend` tag is refused.
#[tokio::test]
async fn uq_tags_name_value() {
    let mut conn = project("uq_tags").await;
    exec(&mut conn, &tag("frontend", "''")).await;
    duplicate(&mut conn, &tag("frontend", "''"), "uq_tags_name_value").await;
    duplicate(
        &mut conn,
        "INSERT INTO tags (name) VALUES ('frontend')",
        "uq_tags_name_value",
    )
    .await;
}

/// BR-TAG-002: `prioridade`, `prioridade::1-critica` and `prioridade::2-alta` coexist; a second
/// `prioridade::1-critica` is refused.
#[tokio::test]
async fn tags_with_one_name_and_distinct_values_coexist() {
    let mut conn = project("tags_coexist").await;
    exec(&mut conn, &tag("prioridade", "''")).await;
    exec(&mut conn, &tag("prioridade", "'1-critica'")).await;
    exec(&mut conn, &tag("prioridade", "'2-alta'")).await;
    duplicate(
        &mut conn,
        &tag("prioridade", "'1-critica'"),
        "uq_tags_name_value",
    )
    .await;
}

#[tokio::test]
async fn ck_tags_name() {
    let mut conn = project("ck_tags_name").await;
    exec(&mut conn, &tag("a_-9", "''")).await;
    for name in [
        "''".to_owned(),
        "'Frontend'".to_owned(),
        "'front end'".to_owned(),
        "'a:b'".to_owned(),
        with_newline("frontend"),
    ] {
        check(
            &mut conn,
            &format!("INSERT INTO tags (name) VALUES ({name})"),
            "ck_tags_name",
        )
        .await;
    }
}

#[tokio::test]
async fn ck_tags_value() {
    let mut conn = project("ck_tags_value").await;
    exec(&mut conn, &tag("t", "'v_-9'")).await;
    for value in [
        "'Alta'".to_owned(),
        "' '".to_owned(),
        "'a:b'".to_owned(),
        with_newline("alta"),
    ] {
        check(&mut conn, &tag("t", &value), "ck_tags_value").await;
    }
}

#[tokio::test]
async fn ck_tags_description() {
    let mut conn = project("ck_tags_desc").await;
    exec(
        &mut conn,
        "INSERT INTO tags (name, description) VALUES ('a', NULL), ('b', 'd')",
    )
    .await;
    check(
        &mut conn,
        "INSERT INTO tags (name, description) VALUES ('c', '')",
        "ck_tags_description",
    )
    .await;
}

/// [S22], FR-TAG-015: `color` holds exactly 0–0xFFFFFF; one more is refused with 1264.
#[tokio::test]
async fn tag_color_out_of_range_is_refused() {
    let mut conn = project("tags_color").await;
    exec(
        &mut conn,
        "INSERT INTO tags (name, color) VALUES ('black', 0), ('white', 16777215)",
    )
    .await;
    refused(
        &mut conn,
        "INSERT INTO tags (name, color) VALUES ('over', 16777216)",
        OUT_OF_RANGE,
        "'color'",
    )
    .await;
}

#[tokio::test]
async fn fk_work_item_tags_wi() {
    let mut conn = project("fk_wit_wi").await;
    exec(&mut conn, "INSERT INTO tags (id, name) VALUES (1, 't')").await;
    no_parent(
        &mut conn,
        "INSERT INTO work_item_tags (work_item_id, tag_id) VALUES (99, 1)",
        "fk_work_item_tags_wi",
    )
    .await;
}

#[tokio::test]
async fn fk_work_item_tags_tag() {
    let mut conn = project("fk_wit_tag").await;
    work_item(&mut conn, 1, "task").await;
    no_parent(
        &mut conn,
        "INSERT INTO work_item_tags (work_item_id, tag_id) VALUES (1, 99)",
        "fk_work_item_tags_tag",
    )
    .await;
}

/// BR-TAG-001: the primary key refuses the same tag twice on one Work Item.
#[tokio::test]
async fn same_tag_twice_on_a_work_item_is_refused() {
    let mut conn = project("wit_pk").await;
    work_item(&mut conn, 1, "task").await;
    exec(&mut conn, "INSERT INTO tags (id, name) VALUES (1, 't')").await;
    let sql = "INSERT INTO work_item_tags (work_item_id, tag_id) VALUES (1, 1)";
    exec(&mut conn, sql).await;
    duplicate(&mut conn, sql, "PRIMARY").await;
}

#[tokio::test]
async fn fk_comments_work_item() {
    let mut conn = project("fk_comments").await;
    no_parent(
        &mut conn,
        "INSERT INTO comments (work_item_id, kind, text, author_id, createddt) \
         VALUES (99, 'NOTE', 'x', 1, '2026-01-01 00:00:00')",
        "fk_comments_work_item",
    )
    .await;
}

#[tokio::test]
async fn ck_comments_text() {
    let mut conn = project("ck_comments_text").await;
    work_item(&mut conn, 1, "task").await;
    check(
        &mut conn,
        "INSERT INTO comments (work_item_id, kind, text, author_id, createddt) \
         VALUES (1, 'NOTE', '', 1, '2026-01-01 00:00:00')",
        "ck_comments_text",
    )
    .await;
}

/// D5: board names ignore letter case and diacritics.
#[tokio::test]
async fn uq_boards_name() {
    let mut conn = project("uq_boards").await;
    exec(&mut conn, "INSERT INTO boards (name) VALUES ('Quadro')").await;
    duplicate(
        &mut conn,
        "INSERT INTO boards (name) VALUES ('quadró')",
        "uq_boards_name",
    )
    .await;
}

#[tokio::test]
async fn ck_boards_name() {
    let mut conn = project("ck_boards_name").await;
    check(
        &mut conn,
        "INSERT INTO boards (name) VALUES ('')",
        "ck_boards_name",
    )
    .await;
}

/// A project with board 1 and tags 1 and 2.
async fn board_project(name: &str) -> MySqlConnection {
    let mut conn = project(name).await;
    exec(&mut conn, "INSERT INTO boards (id, name) VALUES (1, 'b')").await;
    exec(
        &mut conn,
        "INSERT INTO tags (id, name) VALUES (1, 't1'), (2, 't2')",
    )
    .await;
    conn
}

/// The `INSERT` of a column of board 1.
fn column(kind: &str, tag_id: &str, position: &str) -> String {
    format!(
        "INSERT INTO board_columns (board_id, kind, tag_id, position) \
         VALUES (1, '{kind}', {tag_id}, {position})"
    )
}

#[tokio::test]
async fn uq_board_columns_tag() {
    let mut conn = board_project("uq_columns_tag").await;
    exec(&mut conn, &column("tag", "1", "1")).await;
    duplicate(&mut conn, &column("tag", "1", "2"), "uq_board_columns_tag").await;
}

#[tokio::test]
async fn uq_board_columns_fixed() {
    let mut conn = board_project("uq_columns_fixed").await;
    exec(&mut conn, &column("open", "NULL", "NULL")).await;
    exec(&mut conn, &column("closed", "NULL", "NULL")).await;
    exec(&mut conn, &column("tag", "1", "1")).await;
    exec(&mut conn, &column("tag", "2", "2")).await;
    duplicate(
        &mut conn,
        &column("open", "NULL", "NULL"),
        "uq_board_columns_fixed",
    )
    .await;
    duplicate(
        &mut conn,
        &column("closed", "NULL", "NULL"),
        "uq_board_columns_fixed",
    )
    .await;
}

#[tokio::test]
async fn fk_board_columns_board() {
    let mut conn = project("fk_columns_board").await;
    no_parent(
        &mut conn,
        "INSERT INTO board_columns (board_id, kind) VALUES (99, 'open')",
        "fk_board_columns_board",
    )
    .await;
}

#[tokio::test]
async fn fk_board_columns_tag() {
    let mut conn = board_project("fk_columns_tag").await;
    no_parent(&mut conn, &column("tag", "99", "1"), "fk_board_columns_tag").await;
}

#[tokio::test]
async fn ck_board_columns_tag() {
    let mut conn = board_project("ck_columns_tag").await;
    check(
        &mut conn,
        &column("tag", "NULL", "1"),
        "ck_board_columns_tag",
    )
    .await;
    check(
        &mut conn,
        &column("open", "1", "NULL"),
        "ck_board_columns_tag",
    )
    .await;
}

#[tokio::test]
async fn ck_board_columns_position() {
    let mut conn = board_project("ck_columns_position").await;
    check(
        &mut conn,
        &column("tag", "1", "NULL"),
        "ck_board_columns_position",
    )
    .await;
    check(
        &mut conn,
        &column("closed", "NULL", "1"),
        "ck_board_columns_position",
    )
    .await;
}

/// D33, FR-KBN-036: a WIP limit only on a tag column, and at least 1; NULL everywhere and a
/// limit of 1 or 65,535 on a tag column accepted.
#[tokio::test]
async fn ck_board_columns_wip() {
    let mut conn = board_project("ck_columns_wip").await;
    let with_limit = |kind: &str, tag_id: &str, position: &str, limit: &str| {
        format!(
            "INSERT INTO board_columns (board_id, kind, tag_id, position, wip_limit) \
             VALUES (1, '{kind}', {tag_id}, {position}, {limit})"
        )
    };
    check(
        &mut conn,
        &with_limit("open", "NULL", "NULL", "3"),
        "ck_board_columns_wip",
    )
    .await;
    check(
        &mut conn,
        &with_limit("closed", "NULL", "NULL", "3"),
        "ck_board_columns_wip",
    )
    .await;
    check(
        &mut conn,
        &with_limit("tag", "1", "1", "0"),
        "ck_board_columns_wip",
    )
    .await;
    exec(&mut conn, &with_limit("open", "NULL", "NULL", "NULL")).await;
    exec(&mut conn, &with_limit("tag", "1", "1", "1")).await;
    exec(&mut conn, &with_limit("tag", "2", "2", "65535")).await;
}

#[tokio::test]
async fn fk_board_cards_column() {
    let mut conn = project("fk_cards_column").await;
    work_item(&mut conn, 1, "task").await;
    no_parent(
        &mut conn,
        "INSERT INTO board_cards (column_id, work_item_id, position) VALUES (99, 1, 1)",
        "fk_board_cards_column",
    )
    .await;
}

#[tokio::test]
async fn fk_board_cards_work_item() {
    let mut conn = board_project("fk_cards_wi").await;
    exec(&mut conn, &column("open", "NULL", "NULL")).await;
    no_parent(
        &mut conn,
        "INSERT INTO board_cards (column_id, work_item_id, position) VALUES (1, 99, 1)",
        "fk_board_cards_work_item",
    )
    .await;
}

#[tokio::test]
async fn ck_audit_log_deviceid_project() {
    assert_audit_deviceid(&mut project("ck_audit_device").await, "workitem").await;
}
