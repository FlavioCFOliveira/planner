//! `InstanceGuard` against MariaDB 11.8 (testing.md Integration tests, Instance guard;
//! architecture.md A1, A10, Startup sequence step 2).
//!
//! Refusing to start and naming the second instance are the Maintenance unit's reaction to
//! `acquire` returning `None` (sprint 5); here the data-layer facts are checked.

mod schema_support;

use std::time::Duration;

use planner_data::error::DataError;
use planner_data::guard::IInstanceGuard;
use planner_data_mariadb::guard::{INSTANCE_LOCK_NAME, InstanceGuard, PROBE_INTERVAL};
use planner_testkit::mariadb::TestMariaDb;
use schema_support::{config, exec, root};
use sqlx::mysql::MySqlConnection;

/// The connection id holding the instance lock, `None` when it is free.
async fn holder(root: &mut MySqlConnection) -> Option<i64> {
    sqlx::query_scalar("SELECT CAST(IS_USED_LOCK(?) AS SIGNED)")
        .bind(INSTANCE_LOCK_NAME)
        .fetch_one(&mut *root)
        .await
        .expect("IS_USED_LOCK")
}

#[tokio::test]
async fn second_acquire_fails_while_the_first_lock_is_held_and_succeeds_after_drop() {
    let set = TestMariaDb::fresh_set().await;
    let mut root = root(&set).await;
    let config = config(&set);
    let first = InstanceGuard::new(config.clone());
    let second = InstanceGuard::new(config);

    let lock = first
        .acquire()
        .await
        .expect("first acquire")
        .expect("the lock is free");
    let held_by = holder(&mut root).await.expect("the lock is held");

    // Another instance, on its own connection, is refused; so is a repeat of the same guard.
    assert!(second.acquire().await.expect("second acquire").is_none());
    assert!(first.acquire().await.expect("repeat acquire").is_none());
    assert_eq!(holder(&mut root).await, Some(held_by), "the holder changed");

    // Dropping the lock closes its connection, which frees the lock.
    drop(lock);
    let mut freed = false;
    for _ in 0..50 {
        if holder(&mut root).await.is_none() {
            freed = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(freed, "the lock is still held after the drop");
    let lock = second
        .acquire()
        .await
        .expect("acquire after drop")
        .expect("the lock is free again");
    assert!(holder(&mut root).await.is_some());
    drop(lock);
}

#[tokio::test]
async fn lost_stays_pending_while_the_guard_connection_is_healthy() {
    let set = TestMariaDb::fresh_set().await;
    let guard = InstanceGuard::new(config(&set));
    let mut lock = guard
        .acquire()
        .await
        .expect("acquire")
        .expect("the lock is free");
    // At least one `DO 1` probe runs and succeeds within this window.
    let outcome = tokio::time::timeout(PROBE_INTERVAL * 2 + Duration::from_secs(1), {
        guard.lost(&mut lock)
    })
    .await;
    assert!(outcome.is_err(), "lost() resolved on a healthy connection");
}

#[tokio::test]
async fn killing_the_guard_connection_resolves_lost_and_frees_the_lock() {
    let set = TestMariaDb::fresh_set().await;
    let mut root = root(&set).await;
    let guard = InstanceGuard::new(config(&set));
    let mut lock = guard
        .acquire()
        .await
        .expect("acquire")
        .expect("the lock is free");
    let id = holder(&mut root).await.expect("the lock is held");

    exec(&mut root, &format!("KILL {id}")).await;
    // The next probe, at most one interval later, fails.
    let error = tokio::time::timeout(
        PROBE_INTERVAL + Duration::from_secs(5),
        guard.lost(&mut lock),
    )
    .await
    .expect("lost() resolves after the connection is killed");
    // A lost connection is a driver error, not a refusal of the data layer's own.
    assert!(matches!(error, DataError::Other(_)), "{error:?}");
    assert_eq!(holder(&mut root).await, None, "the lock survived the kill");

    drop(lock);
    let again = guard
        .acquire()
        .await
        .expect("acquire after the loss")
        .expect("the lock is free");
    drop(again);
}
