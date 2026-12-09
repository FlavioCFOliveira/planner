//! `SessionRepository` on the real storage (task #45; DA3, T2, LA16, LA19; architecture.md
//! Periodic tasks).

#![allow(
    clippy::too_many_lines,
    reason = "each test is one storage scenario, read top to bottom"
)]

mod support_repo;

use planner_data::capabilities::{
    CentralScope, ICreateRepository, IDeleteRepository, IReadRepository, IUpdateRepository,
};
use planner_data::error::ForeignKeyKind;
use planner_data::page::{LockMode, Order, PageRequest};
use planner_data::repositories::{ISessionRepository, SessionFilter};
use planner_data_mariadb::repositories::central::SessionRepository;
use planner_data_mariadb::validation::{RULE_DATE_RANGE, RULE_LIMIT};
use planner_domain::entities::Session;
use planner_domain::ids::UserId;
use planner_domain::time::UtcDateTime;
use planner_domain::values::SessionIdHash;
use support_repo::{Env, assert_fk, assert_invalid, assert_other, assert_unique, create_user, dt};

const S: CentralScope = CentralScope;

fn hash(n: u8) -> SessionIdHash {
    SessionIdHash::new([n; 32])
}

fn session(n: u8, user: UserId, at: UtcDateTime) -> Session {
    Session::new(hash(n), user, [n.wrapping_add(100); 32], at)
}

fn keys(sessions: &[Session]) -> Vec<SessionIdHash> {
    sessions.iter().map(|s| *s.id_hash()).collect()
}

fn page(after: Option<SessionIdHash>, limit: u16, order: Order) -> PageRequest<SessionIdHash> {
    PageRequest {
        after,
        limit,
        order,
    }
}

#[tokio::test]
async fn read_create_update_delete_and_specific_methods() {
    let env = Env::central().await;
    let repo = SessionRepository::new(env.pool.clone());
    let (u1, u2) = (create_user(&env, "u1").await, create_user(&env, "u2").await);
    let at = dt(2026, 11, 30, 12, 0, 0);

    for (n, user) in [(1, u1), (2, u2), (3, u1)] {
        let created = repo
            .create(None, &S, &session(n, user, at))
            .await
            .expect("create");
        assert_eq!(created, hash(n));
    }
    assert_eq!(
        repo.get(None, &S, &hash(2)).await.expect("get"),
        Some(session(2, u2, at))
    );
    assert!(repo.get(None, &S, &hash(9)).await.expect("get").is_none());
    assert!(repo.exists(None, &S, &hash(3)).await.expect("exists"));
    assert!(!repo.exists(None, &S, &hash(9)).await.expect("exists"));

    // Constraints.
    assert_unique(repo.create(None, &S, &session(1, u2, at)).await, "PRIMARY");
    assert_fk(
        repo.create(
            None,
            &S,
            &session(4, UserId::new(99_999).expect("in range"), at),
        )
        .await,
        "fk_sessions_user",
        ForeignKeyKind::Missing,
    );

    // Update through the domain method, and touch.
    let mut touched = session(1, u1, at);
    touched.touch(dt(2026, 11, 30, 13, 0, 0)).expect("touch");
    assert!(repo.update(None, &S, &touched).await.expect("update"));
    assert!(
        repo.update(None, &S, &touched)
            .await
            .expect("unchanged update")
    );
    assert_eq!(
        repo.get(None, &S, &hash(1)).await.expect("get"),
        Some(touched)
    );
    assert!(
        !repo
            .update(None, &S, &session(9, u1, at))
            .await
            .expect("missing")
    );
    let later = dt(2026, 11, 30, 14, 0, 0);
    assert!(repo.touch(None, &hash(3), later).await.expect("touch"));
    assert!(
        repo.touch(None, &hash(3), later)
            .await
            .expect("touch unchanged")
    );
    assert!(
        !repo
            .touch(None, &hash(9), later)
            .await
            .expect("touch missing")
    );
    assert_eq!(
        repo.get(None, &S, &hash(3))
            .await
            .expect("get")
            .map(|s| s.lastseendt()),
        Some(later)
    );
    // G3 (task #163): `ck_sessions_seen` is guarded in the statement. A `lastseendt` earlier
    // than `createddt` matches no row: refused (false), nothing changed, no CheckViolation.
    assert!(
        !repo
            .touch(None, &hash(3), dt(2026, 11, 29, 0, 0, 0))
            .await
            .expect("touch before createddt")
    );
    assert_eq!(
        repo.get(None, &S, &hash(3))
            .await
            .expect("get")
            .map(|s| s.lastseendt()),
        Some(later)
    );
    // The boundary: `lastseendt` equal to `createddt` matches.
    assert!(
        repo.touch(None, &hash(3), at)
            .await
            .expect("touch at createddt")
    );
    assert_eq!(
        repo.get(None, &S, &hash(3))
            .await
            .expect("get")
            .map(|s| s.lastseendt()),
        Some(at)
    );
    assert!(
        repo.touch(None, &hash(3), later)
            .await
            .expect("touch again")
    );

    // Pages on the BINARY(32) key, filter by user.
    let first = repo
        .list(
            None,
            &S,
            &SessionFilter::default(),
            &page(None, 2, Order::Asc),
        )
        .await
        .expect("page");
    assert_eq!(
        (keys(&first.items), first.next),
        (vec![hash(1), hash(2)], Some(hash(2)))
    );
    let desc = repo
        .list(
            None,
            &S,
            &SessionFilter { user: Some(u1) },
            &page(Some(hash(3)), 2, Order::Desc),
        )
        .await
        .expect("page");
    assert_eq!((keys(&desc.items), desc.next), (vec![hash(1)], None));
    assert_invalid(
        repo.list(
            None,
            &S,
            &SessionFilter::default(),
            &page(None, 0, Order::Asc),
        )
        .await,
        "sessions",
        "limit",
        RULE_LIMIT,
    );

    // Deletes.
    assert!(repo.delete(None, &S, &hash(2)).await.expect("delete"));
    assert!(!repo.delete(None, &S, &hash(2)).await.expect("delete again"));
    assert_eq!(
        repo.delete_all_of_user(None, u1).await.expect("delete all"),
        2
    );
    assert_eq!(
        repo.delete_all_of_user(None, u1).await.expect("delete all"),
        0
    );
}

#[tokio::test]
async fn delete_expired_and_transactions() {
    let env = Env::central().await;
    let repo = SessionRepository::new(env.pool.clone());
    let u = create_user(&env, "u").await;
    // 1: idle (last seen long ago); 2: too old (created long ago, seen recently); 3: fresh.
    let mut idle = session(1, u, dt(2026, 11, 1, 0, 0, 0));
    idle.touch(dt(2026, 11, 2, 0, 0, 0)).expect("touch");
    let mut old = session(2, u, dt(2026, 10, 1, 0, 0, 0));
    old.touch(dt(2026, 11, 29, 0, 0, 0)).expect("touch");
    let fresh = session(3, u, dt(2026, 11, 29, 0, 0, 0));
    for s in [&idle, &old, &fresh] {
        repo.create(None, &S, s).await.expect("create");
    }

    let idle_before = dt(2026, 11, 20, 0, 0, 0);
    let created_before = dt(2026, 11, 1, 0, 0, 0);
    let mut tx = env.begin().await;
    assert_eq!(
        keys(
            &repo
                .list_locked(
                    &mut tx,
                    &S,
                    &SessionFilter { user: Some(u) },
                    LockMode::Exclusive
                )
                .await
                .expect("list locked")
        ),
        [hash(1), hash(2), hash(3)]
    );
    assert!(
        repo.get_locked(&mut tx, &S, &hash(3), LockMode::Shared)
            .await
            .expect("get locked")
            .is_some()
    );
    assert_eq!(
        repo.delete_expired(Some(&mut tx), idle_before, created_before)
            .await
            .expect("delete expired"),
        2
    );
    env.rollback(tx).await;
    assert_eq!(
        repo.list(
            None,
            &S,
            &SessionFilter::default(),
            &page(None, 10, Order::Asc)
        )
        .await
        .expect("list")
        .items
        .len(),
        3,
        "rolled back"
    );

    assert_eq!(
        repo.delete_expired(None, idle_before, created_before)
            .await
            .expect("delete expired"),
        2
    );
    assert_eq!(
        repo.delete_expired(None, idle_before, created_before)
            .await
            .expect("delete expired again"),
        0
    );
    assert!(repo.exists(None, &S, &hash(3)).await.expect("fresh kept"));

    let mut tx = env.begin().await;
    assert!(
        repo.touch(Some(&mut tx), &hash(3), dt(2026, 11, 30, 0, 0, 0))
            .await
            .expect("touch")
    );
    assert_eq!(
        repo.delete_all_of_user(Some(&mut tx), u)
            .await
            .expect("delete all"),
        1
    );
    env.commit(tx).await;
    assert!(!repo.exists(None, &S, &hash(3)).await.expect("deleted"));
}

#[tokio::test]
async fn column_and_row_rules_are_checked_before_any_statement() {
    let env = Env::central().await;
    let repo = SessionRepository::new(env.pool.clone());
    let closed = SessionRepository::new(env.closed_pool().await);
    let u = create_user(&env, "u").await;

    // Boundaries of the DATETIME range.
    let low = session(1, u, dt(1000, 1, 1, 0, 0, 0));
    repo.create(None, &S, &low).await.expect("lower bound");
    let mut high = low.clone();
    high.touch(dt(9999, 12, 31, 23, 59, 59)).expect("touch");
    assert!(repo.update(None, &S, &high).await.expect("upper bound"));

    // Out of range.
    let early = session(2, u, dt(999, 12, 31, 23, 59, 59));
    for r in [&repo, &closed] {
        assert_invalid(
            r.create(None, &S, &early).await,
            "sessions",
            "createddt",
            RULE_DATE_RANGE,
        );
        assert_invalid(
            r.touch(None, &hash(1), dt(999, 1, 1, 0, 0, 0)).await,
            "sessions",
            "lastseendt",
            RULE_DATE_RANGE,
        );
        assert_invalid(
            r.delete_expired(None, dt(999, 1, 1, 0, 0, 0), dt(2026, 1, 1, 0, 0, 0))
                .await,
            "sessions",
            "lastseendt",
            RULE_DATE_RANGE,
        );
        assert_invalid(
            r.delete_expired(None, dt(2026, 1, 1, 0, 0, 0), dt(999, 1, 1, 0, 0, 0))
                .await,
            "sessions",
            "createddt",
            RULE_DATE_RANGE,
        );
    }
    // The row rule ck_sessions_seen on a whole row.
    let backwards = Session::restore(
        hash(1),
        u,
        [0; 32],
        dt(2026, 1, 2, 0, 0, 0),
        dt(2026, 1, 1, 0, 0, 0),
    );
    for r in [&repo, &closed] {
        assert_invalid(
            r.update(None, &S, &backwards).await,
            "sessions",
            "lastseendt",
            "ck_sessions_seen",
        );
        assert_invalid(
            r.create(None, &S, &backwards).await,
            "sessions",
            "lastseendt",
            "ck_sessions_seen",
        );
    }
    assert_other(closed.touch(None, &hash(1), dt(2026, 1, 1, 0, 0, 0)).await);
}

/// User ids above 255 round-trip (regression test of the FINDING of task #45).
#[tokio::test]
async fn mediumint_user_ids_above_255_round_trip() {
    let env = Env::central().await;
    let repo = SessionRepository::new(env.pool.clone());
    support_repo::set_auto_increment(&env, "planner", "users", support_repo::MEDIUMINT_MAX).await;
    let u = create_user(&env, "big").await;
    assert_eq!(u.get(), support_repo::MEDIUMINT_MAX);
    let s = session(1, u, dt(2026, 11, 30, 0, 0, 0));
    repo.create(None, &S, &s).await.expect("create");
    assert_eq!(
        repo.get(None, &S, &hash(1)).await.expect("get"),
        Some(s.clone())
    );
    let page = repo
        .list(
            None,
            &S,
            &SessionFilter { user: Some(u) },
            &page(None, 5, Order::Asc),
        )
        .await
        .expect("list");
    assert_eq!(page.items, [s]);
    let mut tx = env.begin().await;
    assert_eq!(
        repo.get_locked(&mut tx, &S, &hash(1), LockMode::Shared)
            .await
            .expect("get locked")
            .map(|s| s.user()),
        Some(u)
    );
    env.rollback(tx).await;
    assert_eq!(
        repo.delete_all_of_user(None, u).await.expect("delete all"),
        1
    );
}
