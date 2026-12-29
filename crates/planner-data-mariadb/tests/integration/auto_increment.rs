//! `AUTO_INCREMENT` ids are never given twice (D2; testing.md Integration tests › Schema).
//!
//! D2 also counts on the counters to survive a restart of the server, which is the own work of `InnoDB`
//! since `MariaDB` 10.2.4. That is not tested: the server of the tests is the user's, and no test restarts it.

use crate::schema_support;

use planner_testkit::mariadb::{Conn, DbSet, TestMariaDb};
use schema_support::{config, exec, migrator, project, provisioner, setup_central};
use sqlx::AssertSqlSafe;

use planner_data::migrator::ISchemaMigrator as _;
use planner_data::provisioner::IProjectProvisioner as _;
use planner_testkit::clock::now;

/// A connection of the migration account to `planner`.
async fn central(set: &DbSet) -> Conn {
    set.connect(&set.migration, Some("planner")).await
}

/// Runs an `INSERT` and returns its `AUTO_INCREMENT` id.
async fn insert(conn: &mut Conn, sql: &str) -> u64 {
    let statement = conn.sql(sql);
    sqlx::query(AssertSqlSafe(statement))
        .execute(&mut **conn)
        .await
        .unwrap_or_else(|error| panic!("{sql}: {error}"))
        .last_insert_id()
}

async fn user(conn: &mut Conn, subject: &str) -> u64 {
    insert(
        conn,
        &format!("INSERT INTO users (idp_subject) VALUES ('{subject}')"),
    )
    .await
}

/// D2: a deleted highest id is never reused, not even by another connection once every one that wrote the
/// deleted row is gone.
#[tokio::test]
async fn auto_increment_never_reuses_the_id_of_a_deleted_row() {
    const WORK_ITEM: &str = "INSERT INTO planner_counters.work_items (kind, title, description) \
                             VALUES ('task', 't', 'd')";
    let set = TestMariaDb::fresh_set().await;
    let config = config(&set);
    let migrator = migrator(&config);
    setup_central(&migrator).await;
    migrator.close().await.expect("close the migrator");
    provisioner(&config)
        .create(&project("counters"), now())
        .await
        .expect("provision the project");

    let mut conn = central(&set).await;
    for subject in ["r1", "r2", "r3"] {
        user(&mut conn, subject).await;
    }
    exec(&mut conn, "DELETE FROM users WHERE idp_subject = 'r3'").await;
    for _ in 0..3 {
        insert(&mut conn, WORK_ITEM).await;
    }
    exec(
        &mut conn,
        "DELETE FROM planner_counters.work_items WHERE id = 3",
    )
    .await;
    set.end_connections(&set.migration).await;
    assert!(
        conn.try_execute("DO 1").await.is_err(),
        "the connection has ended"
    );

    let mut conn = central(&set).await;
    assert_eq!(user(&mut conn, "r4").await, 4, "users");
    let id = insert(&mut conn, WORK_ITEM).await;
    assert_eq!(id, 4, "work_items");
}
