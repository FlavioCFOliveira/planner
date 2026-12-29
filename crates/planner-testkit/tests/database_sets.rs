//! The database sets of the tests on the server of the development environment (testing.md T5).

use std::io::{BufRead as _, BufReader};
use std::process::{Child, Command, Stdio};

use planner_testkit::{DbSet, SetName, TestMariaDb};

/// Creates the project database `pets` of `set`, with one row, as a server would find it.
async fn with_project(set: &DbSet) {
    let mut admin = set.connect_admin().await;
    for sql in [
        "CREATE DATABASE planner_pets",
        "CREATE TABLE planner_pets.t (id INT PRIMARY KEY)",
        "INSERT INTO planner_pets.t VALUES (1)",
    ] {
        admin.execute(sql).await;
    }
    admin.close().await.expect("close the connection");
}

/// What a set with the project `pets` has on the server.
fn whole(name: &SetName) -> Vec<String> {
    let mut whole = vec![name.as_str().to_owned()];
    for suffix in ["admin", "migration", "pets", "provisioning", "runtime"] {
        whole.push(name.with(suffix));
    }
    whole
}

/// The development server has the version and the settings that the tests count on (operations.md O10).
#[tokio::test]
async fn mariadb_11_8_starts_with_required_settings() {
    let set = TestMariaDb::fresh_set().await;
    let mut conn = set.connect_admin().await;
    let version: String = conn.scalar("SELECT VERSION()").await;
    assert!(version.starts_with("11.8"), "unexpected version {version}");
    for (variable, expected) in [
        ("max_allowed_packet", 67_108_864),
        ("max_connections", 151),
        ("table_definition_cache", 8_000),
        ("innodb_snapshot_isolation", 1),
    ] {
        let sql = format!("SELECT CAST(@@GLOBAL.{variable} AS SIGNED)");
        assert_eq!(conn.scalar::<i64>(&sql).await, expected, "{variable}");
    }
    let mode: String = conn.scalar("SELECT @@GLOBAL.sql_mode").await;
    assert!(mode.contains("STRICT_TRANS_TABLES"), "{mode}");
    conn.close().await.expect("close connection");
}

/// Two sets are apart: neither account reaches the other's databases, and removing one leaves the other.
#[tokio::test]
async fn a_dropped_set_leaves_nothing_and_the_other_whole() {
    let (dropped, kept) = tokio::join!(TestMariaDb::fresh_set(), TestMariaDb::fresh_set());
    with_project(&dropped).await;
    with_project(&kept).await;
    let name = dropped.name.clone();
    assert_ne!(name, kept.name);
    assert_eq!(TestMariaDb::on_the_server(&name).await, whole(&name));

    let mut admin = kept.connect_admin().await;
    for database in [name.as_str(), &name.with("pets"), "mysql", "sys"] {
        let sql = format!("CREATE TABLE `{database}`.x (id INT)");
        let error = admin.try_execute(&sql).await.expect_err(&sql);
        assert!(error.to_string().contains("denied"), "{sql}: {error}");
    }

    drop(dropped);
    assert_eq!(
        TestMariaDb::on_the_server(&name).await,
        Vec::<String>::new()
    );
    let kept = &kept.name;
    assert_eq!(TestMariaDb::on_the_server(kept).await, whole(kept));
}

/// The safety net of the relay: past it, where the names of an installation go as they are written, no
/// account of a set has a privilege on anything outside the set, so the server refuses them. The statements
/// only read, or name what does not exist.
#[tokio::test]
async fn the_accounts_of_a_set_can_do_nothing_outside_it() {
    let set = TestMariaDb::fresh_set().await;
    with_project(&set).await;
    let of_the_set = |privilege: &str| SetName::of(privilege).as_ref() == Some(&set.name);
    for account in [&set.runtime, &set.provisioning, &set.migration, &set.admin] {
        let user = &account.user;
        for (database, privilege, _) in set.database_privileges(account).await {
            let name = database.strip_suffix(r"\_%").unwrap_or(&database);
            assert!(of_the_set(name), "{user}: {privilege} on {database}");
        }
        let mut conn = set.connect_past_the_relay(account).await;
        for sql in [
            "SELECT 1 FROM `planner`.`users` LIMIT 1",
            "SELECT 1 FROM `planner_mercado_fresco`.`work_items` LIMIT 1",
            "SELECT 1 FROM `planner_no_such_project`.`work_items` LIMIT 1",
            "DROP TABLE `planner`.`no_such_table`",
            "DROP TABLE `planner_no_such_project`.`no_such_table`",
            "USE `planner`",
            "USE `planner_mercado_fresco`",
        ] {
            let error = sqlx::raw_sql(sql).execute(&mut conn).await.expect_err(sql);
            assert!(
                error.to_string().contains("denied"),
                "{user}: {sql}: {error}"
            );
        }
        let visible: Vec<String> =
            sqlx::query_scalar("SELECT SCHEMA_NAME FROM information_schema.SCHEMATA")
                .fetch_all(&mut conn)
                .await
                .expect("the databases that the account sees");
        for database in visible {
            // `_admin` reads who holds a privilege in two tables of `mysql`.
            let own = of_the_set(&database) || database == "information_schema";
            assert!(
                own || (database == "mysql" && user == &set.admin.user),
                "{user} sees {database}"
            );
        }
        sqlx::Connection::close(conn).await.expect("close");
    }
}

/// The product's own words, through the relay, reach the databases of the set.
#[tokio::test]
async fn the_names_of_an_installation_reach_the_set() {
    let set = TestMariaDb::fresh_set().await;
    with_project(&set).await;
    let mut conn = set.connect_admin().await;
    // The inner connection sends the text as it is; only the relay changes it.
    let conn: &mut sqlx::MySqlConnection = &mut conn;
    let one: i32 = sqlx::query_scalar("SELECT id FROM `planner_pets`.`t` WHERE id = ?")
        .bind(1)
        .fetch_one(&mut *conn)
        .await
        .expect("a prepared statement");
    assert_eq!(one, 1);
    let tables: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM information_schema.TABLES WHERE TABLE_SCHEMA = ? AND TABLE_NAME = ?",
    )
    .bind("planner_pets")
    .bind("t")
    .fetch_one(&mut *conn)
    .await
    .expect("a name as a value");
    assert_eq!(tables, 1);
    // A value is data, and comes back as it went.
    let value: String = sqlx::query_scalar("SELECT CONCAT(?, '')")
        .bind("planner_pets")
        .fetch_one(&mut *conn)
        .await
        .expect("a value");
    assert_eq!(value, "planner_pets");
    let error = sqlx::raw_sql("SELECT 1 FROM `planner_pets`.`absent`")
        .execute(&mut *conn)
        .await
        .expect_err("no such table");
    assert!(error.to_string().contains("planner_pets.absent"), "{error}");
}

/// The relay's own question about a session waits for the answers that a client expects, and takes none of
/// them: here the client asks at the same time, as a pool that pings a connection given back to it.
#[tokio::test]
async fn the_status_of_a_session_takes_no_answer_of_its_client() {
    let set = TestMariaDb::fresh_set().await;
    let mut conn = set.connect(&set.runtime, None).await;
    let conn: &mut sqlx::MySqlConnection = &mut conn;
    let talk = async {
        for i in 0..300_i32 {
            let echo: i32 = sqlx::query_scalar("SELECT ?")
                .bind(i)
                .fetch_one(&mut *conn)
                .await
                .expect("an answer");
            assert_eq!(echo, i);
            sqlx::Connection::ping(&mut *conn).await.expect("a ping");
        }
    };
    let ask = async {
        for _ in 0..300 {
            set.tap()
                .session_status(&set.runtime.user, "Questions")
                .await;
        }
    };
    tokio::time::timeout(std::time::Duration::from_secs(30), async {
        tokio::join!(talk, ask)
    })
    .await
    .expect("neither waits for an answer that the other took");
}

/// Says which part the process plays in the test below; absent in the process of the tests.
const ROLE: &str = "PLANNER_TESTKIT_ROLE";

/// Runs the test below again in a process of its own, as `role`.
fn process(role: &str) -> Child {
    Command::new(std::env::current_exe().expect("this executable"))
        .args(["--exact", "a_killed_process_leaves_its_set_to_the_next_one"])
        .arg("--nocapture")
        .env(ROLE, role)
        .stdout(Stdio::piped())
        .spawn()
        .expect("start the process")
}

#[tokio::test]
async fn a_killed_process_leaves_its_set_to_the_next_one() {
    match std::env::var(ROLE).as_deref() {
        Ok("killed") => {
            let set = TestMariaDb::fresh_set().await;
            with_project(&set).await;
            println!("\nset {}", set.name);
            // The other process kills this one; the limit is for when that one is itself killed.
            tokio::time::sleep(std::time::Duration::from_mins(1)).await;
            return;
        }
        Ok(_) => {
            drop(TestMariaDb::fresh_set().await);
            return;
        }
        Err(_) => {}
    }
    let own = TestMariaDb::fresh_set().await;
    with_project(&own).await;

    let mut killed = process("killed");
    let left = BufReader::new(killed.stdout.take().expect("piped"))
        .lines()
        .map_while(Result::ok)
        .find_map(|line| line.strip_prefix("set ").and_then(SetName::of))
        .expect("the process names its set");
    killed.kill().expect("kill the process");
    killed.wait().expect("the process has ended");
    assert_eq!(TestMariaDb::on_the_server(&left).await, whole(&left));

    // `kill -9` ended the owner: the first set of any later process removes what it left.
    let next = process("next").wait_with_output().expect("the next one");
    assert!(next.status.success(), "{}", next.status);
    assert_eq!(
        TestMariaDb::on_the_server(&left).await,
        Vec::<String>::new()
    );
    assert_eq!(
        TestMariaDb::on_the_server(&own.name).await,
        whole(&own.name)
    );
}
