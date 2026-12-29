//! The runtime pool and the driver-error mapping shared by every repository (task #45; DA4,
//! DA7, DA8; layered-architecture.md Errors: 1213/1020/1205 → `Retryable`, pool acquire timeout
//! → `PoolExhausted`); `IDataSource::ping` (task #180; P9). Codes a test cannot provoke are
//! unit-tested in `src/error_map.rs`.

mod support_repo;

use std::num::NonZeroU32;
use std::time::{Duration, Instant};

use planner_data::capabilities::{
    CentralScope, ICreateRepository, IReadRepository, IUpdateRepository,
};
use planner_data::error::DataError;
use planner_data::page::LockMode;
use planner_data::source::IDataSource;
use planner_data_mariadb::pool::{ACQUIRE_TIMEOUT, LOCK_WAIT_TIMEOUT_S, open_pool};
use planner_data_mariadb::repositories::central::UserRepository;
use planner_domain::entities::NewUser;
use planner_domain::ids::UserId;
use planner_domain::values::IdpSubject;
use support_repo::{Env, Tx, assert_retryable};

const S: CentralScope = CentralScope;

async fn user(repo: &UserRepository, subject: &str) -> UserId {
    repo.create(
        None,
        &S,
        &NewUser::from_idp(IdpSubject::new(subject).expect("valid"), None, None, false),
    )
    .await
    .expect("create user")
}

async fn session_settings(tx: &mut Tx) -> (String, u64, u64) {
    sqlx::query_as::<_, (String, u64, u64)>(
        "SELECT @@session.time_zone, @@session.innodb_lock_wait_timeout, CONNECTION_ID()",
    )
    .fetch_one(&mut **tx)
    .await
    .expect("read the session settings")
}

#[tokio::test]
async fn every_pool_session_has_the_required_settings() {
    let env = Env::central().await;
    // Four transactions held at once use four distinct pooled connections.
    let mut txs = Vec::new();
    for _ in 0..4 {
        txs.push(env.begin().await);
    }
    let mut connections = Vec::new();
    for tx in &mut txs {
        let (time_zone, lock_wait, connection) = session_settings(tx).await;
        assert_eq!(time_zone, "+00:00", "DA4");
        assert_eq!(lock_wait, u64::from(LOCK_WAIT_TIMEOUT_S), "DA8");
        assert_eq!(lock_wait, 5, "DA8");
        connections.push(connection);
    }
    connections.sort_unstable();
    connections.dedup();
    assert_eq!(connections.len(), 4, "distinct pool sessions");
    for tx in txs {
        env.rollback(tx).await;
    }
}

#[tokio::test]
async fn lock_wait_timeout_is_retryable() {
    let env = Env::central().await;
    let repo = UserRepository::new(env.pool.clone());
    let u = user(&repo, "u").await;

    let mut holder = env.begin().await;
    repo.get_locked(&mut holder, &S, &u, LockMode::Exclusive)
        .await
        .expect("lock");
    let mut waiter = env.begin().await;
    let started = Instant::now();
    assert_retryable(repo.get_locked(&mut waiter, &S, &u, LockMode::Shared).await);
    let elapsed = started.elapsed();
    assert!(
        elapsed >= Duration::from_secs(4) && elapsed < Duration::from_secs(15),
        "1205 after innodb_lock_wait_timeout = 5 s, waited {elapsed:?}"
    );
    env.rollback(waiter).await;
    env.rollback(holder).await;
}

#[tokio::test]
async fn deadlock_is_retryable() {
    let env = Env::central().await;
    let repo = UserRepository::new(env.pool.clone());
    let (u1, u2) = (user(&repo, "u1").await, user(&repo, "u2").await);

    let mut a = env.begin().await;
    let mut b = env.begin().await;
    repo.get_locked(&mut a, &S, &u1, LockMode::Exclusive)
        .await
        .expect("a locks u1");
    repo.get_locked(&mut b, &S, &u2, LockMode::Exclusive)
        .await
        .expect("b locks u2");
    // a waits for u2 while b asks for u1: InnoDB detects the cycle and rolls one back (1213).
    let (ra, rb) = tokio::join!(
        repo.get_locked(&mut a, &S, &u2, LockMode::Exclusive),
        async {
            tokio::time::sleep(Duration::from_millis(300)).await;
            repo.get_locked(&mut b, &S, &u1, LockMode::Exclusive).await
        }
    );
    let outcomes = [ra.map(|_| ()), rb.map(|_| ())];
    let victims = outcomes
        .iter()
        .filter(|r| matches!(r, Err(DataError::Retryable)))
        .count();
    let winners = outcomes.iter().filter(|r| r.is_ok()).count();
    assert_eq!(
        (victims, winners),
        (1, 1),
        "one victim, one winner: {outcomes:?}"
    );
    env.rollback(a).await;
    env.rollback(b).await;
}

#[tokio::test]
async fn snapshot_conflict_is_retryable() {
    let env = Env::central().await;
    let repo = UserRepository::new(env.pool.clone());
    let u = user(&repo, "u").await;

    // A consistent read opens the snapshot; a later committed change to the row makes a
    // locking read of it a snapshot-isolation conflict (innodb_snapshot_isolation, 1020).
    let mut tx = env.begin().await;
    let mut seen = repo
        .get(Some(&mut tx), &S, &u)
        .await
        .expect("consistent read")
        .expect("exists");
    let mut changed = seen.clone();
    changed.set_admin(true);
    assert!(
        repo.update(None, &S, &changed)
            .await
            .expect("autocommit update")
    );
    assert_retryable(repo.get_locked(&mut tx, &S, &u, LockMode::Exclusive).await);
    env.rollback(tx).await;
    seen.set_admin(true);
    assert_eq!(repo.get(None, &S, &u).await.expect("get"), Some(seen));
}

#[tokio::test]
async fn pool_acquire_timeout_is_pool_exhausted() {
    let env = Env::central_with_pool_max(NonZeroU32::new(1).expect("1 is not zero")).await;
    let repo = UserRepository::new(env.pool.clone());
    let u = user(&repo, "u").await;

    let tx = env.begin().await;
    let started = Instant::now();
    match repo.get(None, &S, &u).await {
        Err(DataError::PoolExhausted) => {}
        other => panic!("expected PoolExhausted, got {other:?}"),
    }
    assert!(
        started.elapsed() >= ACQUIRE_TIMEOUT.saturating_sub(Duration::from_millis(100)),
        "after the acquire timeout (DA7), waited {:?}",
        started.elapsed()
    );
    env.rollback(tx).await;
    assert!(repo.get(None, &S, &u).await.expect("get").is_some());
}

#[tokio::test]
async fn ping_succeeds_on_an_open_pool_and_returns_the_connection() {
    // One connection: a second ping and a transaction after it prove the connection went back
    // to the pool.
    let env = Env::central_with_pool_max(NonZeroU32::new(1).expect("1 is not zero")).await;
    env.source.ping().await.expect("ping an open pool");
    env.source
        .ping()
        .await
        .expect("ping again on the same connection");
    let tx = env.begin().await;
    env.rollback(tx).await;
}

#[tokio::test]
async fn ping_fails_after_close() {
    let env = Env::central().await;
    env.pool.close().await;
    match env.source.ping().await {
        Err(DataError::Other(_)) => {}
        other => panic!("expected a DataError::Other from a closed pool, got {other:?}"),
    }
}

/// L10: in a transaction of `begin_read_committed` a read sees what others committed since the first
/// one, a locking read of it is no snapshot conflict, and the next transaction of the connection is
/// again one of REPEATABLE READ.
#[tokio::test]
async fn l10_read_committed_reads_the_latest_rows_for_one_transaction() {
    let env = Env::central_with_pool_max(NonZeroU32::new(1).expect("1 is not zero")).await;
    let other = open_pool(&env.config).await.expect("a second pool");
    let repo = UserRepository::new(env.pool.clone());
    let elsewhere = UserRepository::new(other);
    let u = user(&repo, "u").await;
    let set_admin = async |admin| {
        let mut changed = elsewhere
            .get(None, &S, &u)
            .await
            .expect("read")
            .expect("exists");
        changed.set_admin(admin);
        assert!(elsewhere.update(None, &S, &changed).await.expect("update"));
    };

    let mut tx = env
        .source
        .begin_read_committed()
        .await
        .expect("begin read committed");
    let read = repo.get(Some(&mut tx), &S, &u).await.expect("read");
    assert!(!read.expect("exists").is_admin());
    set_admin(true).await;
    let read = repo.get(Some(&mut tx), &S, &u).await.expect("read");
    assert!(read.expect("exists").is_admin(), "the committed change");
    set_admin(false).await;
    let locked = repo
        .get_locked(&mut tx, &S, &u, LockMode::Exclusive)
        .await
        .expect("no snapshot conflict");
    assert!(!locked.expect("exists").is_admin());
    env.rollback(tx).await;

    // The pool has one connection, the same one.
    let mut tx = env.begin().await;
    repo.get(Some(&mut tx), &S, &u).await.expect("read");
    set_admin(true).await;
    let read = repo.get(Some(&mut tx), &S, &u).await.expect("read");
    assert!(!read.expect("exists").is_admin(), "the snapshot");
    assert_retryable(repo.get_locked(&mut tx, &S, &u, LockMode::Exclusive).await);
    env.rollback(tx).await;
}
