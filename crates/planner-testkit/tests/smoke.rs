//! Smoke test: the MariaDB 11.8 test container starts with the required settings (T5).

use planner_testkit::start_mariadb;
use sqlx::{Connection, MySqlConnection};

#[tokio::test]
async fn mariadb_11_8_starts_with_required_settings() {
    let db = start_mariadb().await;
    let mut conn = MySqlConnection::connect(&db.root_url())
        .await
        .expect("connect as root");

    let version: String = sqlx::query_scalar("SELECT VERSION()")
        .fetch_one(&mut conn)
        .await
        .expect("SELECT VERSION()");
    assert!(version.starts_with("11.8"), "unexpected version {version}");

    let packet: u64 = sqlx::query_scalar("SELECT @@max_allowed_packet")
        .fetch_one(&mut conn)
        .await
        .expect("SELECT @@max_allowed_packet");
    assert_eq!(packet, 67_108_864);

    conn.close().await.expect("close connection");
}
