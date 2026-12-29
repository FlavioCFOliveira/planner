//! `TokenRepository`, `RefreshCredentialRepository` and `AuthCodeRepository` on the real
//! storage (DA3, T2, LA16, LA19; D29; FR-IDN-012, FR-AUTH-044, FR-AUTH-048, FR-AUTH-052,
//! FR-AUTH-070).

#![allow(
    clippy::too_many_lines,
    reason = "each test is one storage scenario, read top to bottom"
)]

use crate::support_repo;

use planner_data::capabilities::{
    CentralScope, ICreateRepository, IDeleteRepository, IReadRepository, IUpdateRepository,
};
use planner_data::error::ForeignKeyKind;
use planner_data::page::{LockMode, Order, PageRequest};
use planner_data::repositories::{
    AuthCodeFilter, IAuthCodeRepository, IRefreshCredentialRepository, ITokenRepository,
    RefreshCredentialFilter, TokenFilter,
};
use planner_data_mariadb::repositories::central::{
    AuthCodeRepository, RefreshCredentialRepository, TokenRepository,
};
use planner_data_mariadb::validation::{RULE_DATE_RANGE, RULE_LIMIT};
use planner_domain::entities::{NewAuthCode, NewRefreshCredential, NewToken, Token};
use planner_domain::enums::TokenKind;
use planner_domain::ids::{TokenId, UserId};
use planner_domain::time::UtcDateTime;
use planner_domain::values::{CliDeviceId, CredentialHash, PkceChallenge, RedirectTarget};
use support_repo::{Env, assert_fk, assert_invalid, assert_other, assert_unique, create_user, dt};

const S: CentralScope = CentralScope;

fn device() -> CliDeviceId {
    CliDeviceId::new("ABCDEFGHIJKLMNOPQRSTUVWX").expect("valid device id")
}

fn other_device() -> CliDeviceId {
    CliDeviceId::new("abcdefghijklmnopqrstuvwx").expect("valid device id")
}

fn hash(n: u8) -> CredentialHash {
    CredentialHash::new([n; 32])
}

fn login(user: UserId, n: u8, at: UtcDateTime) -> NewToken {
    NewToken::login(user, device(), hash(n), at).expect("valid token")
}

fn ids(tokens: &[Token]) -> Vec<TokenId> {
    tokens.iter().map(|t| t.id).collect()
}

fn page(offset: u64, limit: u16, order: Order) -> PageRequest {
    PageRequest {
        offset,
        limit,
        order,
    }
}

#[tokio::test]
async fn read_create_update_and_specific_methods() {
    let env = Env::central().await;
    let repo = TokenRepository::new(env.pool.clone());
    let (u1, u2) = (create_user(&env, "u1").await, create_user(&env, "u2").await);
    let at = dt(2026, 11, 30, 10, 0, 0);

    let t1 = repo.create(None, &S, &login(u1, 1, at)).await.expect("t1");
    let t2 = repo.create(None, &S, &login(u2, 2, at)).await.expect("t2");
    let setup = NewToken::setup(u1, other_device(), hash(3), at).expect("setup");
    let t3 = repo.create(None, &S, &setup).await.expect("t3");

    let got = repo.get(None, &S, &t1).await.expect("get").expect("exists");
    assert_eq!(
        (got.user(), got.kind(), got.access_hash(), got.deviceid()),
        (u1, TokenKind::Login, &hash(1), &device())
    );
    assert_eq!((got.issueddt(), got.refresheddt()), (at, at));
    assert_eq!(got.access_expiresdt(), dt(2026, 11, 30, 18, 0, 0));
    assert_eq!(got.expiresdt(), dt(2026, 12, 30, 10, 0, 0));
    assert!(!got.revoked());
    let got3 = repo.get(None, &S, &t3).await.expect("get").expect("exists");
    assert_eq!(got3.kind(), TokenKind::SetupToken);
    assert_eq!(got3.access_expiresdt(), got3.expiresdt());
    let missing = TokenId::new(t3.get() + 10).expect("in range");
    assert!(repo.get(None, &S, &missing).await.expect("get").is_none());
    assert!(repo.exists(None, &S, &t2).await.expect("exists"));
    assert_eq!(
        repo.find_by_access_hash(None, &hash(3))
            .await
            .expect("find")
            .map(|t| t.id),
        Some(t3)
    );
    assert!(
        repo.find_by_access_hash(None, &hash(9))
            .await
            .expect("find")
            .is_none()
    );

    // Constraints.
    assert_unique(
        repo.create(None, &S, &login(u2, 1, at)).await,
        "uq_tokens_access_hash",
    );
    assert_fk(
        repo.create(
            None,
            &S,
            &login(UserId::new(99_999).expect("in range"), 8, at),
        )
        .await,
        "fk_tokens_user",
        ForeignKeyKind::Missing,
    );

    // A refresh moves the access credential and the lifetimes (FR-AUTH-039, FR-AUTH-049).
    let mut refreshed = got.clone();
    let later = dt(2026, 12, 20, 9, 15, 0);
    refreshed.refresh(hash(4), later).expect("refresh");
    assert!(repo.update(None, &S, &refreshed).await.expect("update"));
    let stored = repo.get(None, &S, &t1).await.expect("get").expect("exists");
    assert_eq!(stored, refreshed);
    assert_eq!(stored.issueddt(), at);

    // The active tokens of a user at an instant (FR-AUTH-044): t1 and the setup token t3.
    let now = dt(2026, 12, 21, 0, 0, 0);
    let active = repo
        .list_active_of_user(None, u1, now, &page(0, 10, Order::Asc))
        .await
        .expect("active");
    assert_eq!((ids(&active.items), active.total), (vec![t1, t3], 2));
    let first = repo
        .list_active_of_user(None, u1, now, &page(0, 1, Order::Desc))
        .await
        .expect("active desc");
    assert_eq!((ids(&first.items), first.total), (vec![t3], 2));
    let rest = repo
        .list_active_of_user(None, u1, now, &page(1, 1, Order::Desc))
        .await
        .expect("active desc after");
    assert_eq!(ids(&rest.items), [t1]);
    // Past the 30 days after the refresh, only the setup token is active.
    let much_later = dt(2027, 1, 19, 9, 15, 0);
    let active = repo
        .list_active_of_user(None, u1, much_later, &page(0, 10, Order::Asc))
        .await
        .expect("active");
    assert_eq!(ids(&active.items), [t3]);
    assert_invalid(
        repo.list_active_of_user(None, u1, now, &page(0, 0, Order::Asc))
            .await,
        "tokens",
        "limit",
        RULE_LIMIT,
    );

    // Revoked tokens leave the active list.
    let mut revoked = stored.clone();
    revoked.revoke().expect("revoke");
    assert!(repo.update(None, &S, &revoked).await.expect("update"));
    let active = repo
        .list_active_of_user(None, u1, now, &page(0, 10, Order::Asc))
        .await
        .expect("active");
    assert_eq!(ids(&active.items), [t3]);

    // Plain pages by user.
    let all = repo
        .list(
            None,
            &S,
            &TokenFilter { user: Some(u1) },
            &page(0, 5, Order::Asc),
        )
        .await
        .expect("page");
    assert_eq!(ids(&all.items), [t1, t3]);
}

/// FR-AUTH-041: the page of the active tokens and its total need the condition in SQL, which
/// repeats `Token::is_active`. Both statements select exactly the tokens it calls active, at the
/// second before the expiry, at it and after it, revoked or not.
#[tokio::test]
async fn the_active_tokens_of_the_queries_are_those_of_the_domain() {
    let env = Env::central().await;
    let repo = TokenRepository::new(env.pool.clone());
    let user = create_user(&env, "u").await;
    let mut n = 0;
    for day in [1, 2, 3] {
        for revoked in [false, true] {
            n += 1;
            let id = repo
                .create(None, &S, &login(user, n, dt(2026, 11, day, 10, 0, 0)))
                .await
                .expect("create");
            if revoked {
                let mut token = repo.get(None, &S, &id).await.expect("get").expect("exists");
                token.revoke().expect("revoke");
                assert!(repo.update(None, &S, &token).await.expect("update"));
            }
        }
    }
    let all = repo
        .list_all(None, &S, &TokenFilter { user: Some(user) })
        .await
        .expect("all");
    assert_eq!(all.len(), 6);
    // A token of 2026-11-02 10:00:00 expires on 2026-12-02 at that time.
    for (second, active) in [(59, 2), (0, 1), (1, 1)] {
        let now = if second == 59 {
            dt(2026, 12, 2, 9, 59, 59)
        } else {
            dt(2026, 12, 2, 10, 0, second)
        };
        let of_domain: Vec<TokenId> = all
            .iter()
            .filter(|t| t.is_active(now))
            .map(|t| t.id)
            .collect();
        assert_eq!(of_domain.len(), active, "{now:?}");
        let listed = repo
            .list_active_of_user(None, user, now, &page(0, 10, Order::Asc))
            .await
            .expect("list");
        assert_eq!(ids(&listed.items), of_domain, "{now:?}");
        assert_eq!(usize::try_from(listed.total), Ok(active), "{now:?}");
        let mut tx = env.begin().await;
        let locked = repo
            .lock_active_logins_on_device(&mut tx, user, &device(), now)
            .await
            .expect("lock");
        assert_eq!(ids(&locked), of_domain, "{now:?}");
        env.rollback(tx).await;
    }
}

#[tokio::test]
async fn locking_reads_and_revoke_all_of_user() {
    let env = Env::central().await;
    let repo = TokenRepository::new(env.pool.clone());
    let (u1, u2) = (create_user(&env, "u1").await, create_user(&env, "u2").await);
    let at = dt(2026, 11, 30, 10, 0, 0);
    let t1 = repo.create(None, &S, &login(u1, 1, at)).await.expect("t1");
    let t2 = repo.create(None, &S, &login(u1, 2, at)).await.expect("t2");
    let t3 = repo.create(None, &S, &login(u2, 3, at)).await.expect("t3");
    let setup = NewToken::setup(u1, device(), hash(4), at).expect("setup");
    let t4 = repo.create(None, &S, &setup).await.expect("t4");
    let elsewhere = NewToken::login(u1, other_device(), hash(5), at).expect("elsewhere");
    let t5 = repo.create(None, &S, &elsewhere).await.expect("t5");
    // t2 is already revoked: it is not returned.
    let mut revoked = repo.get(None, &S, &t2).await.expect("get").expect("exists");
    revoked.revoke().expect("revoke");
    assert!(repo.update(None, &S, &revoked).await.expect("update"));

    let now = dt(2026, 12, 1, 0, 0, 0);
    let mut tx = env.begin().await;
    // FR-AUTH-048: the active `login` tokens of u1 on the device; never the setup token.
    let logins = repo
        .lock_active_logins_on_device(&mut tx, u1, &device(), now)
        .await
        .expect("lock logins");
    assert_eq!(ids(&logins), [t1]);
    assert_eq!(
        repo.get_locked(&mut tx, &S, &t3, LockMode::Shared)
            .await
            .expect("get locked")
            .map(|t| t.id),
        Some(t3)
    );
    assert_eq!(
        repo.revoke_all_of_user(&mut tx, u1)
            .await
            .expect("revoke all"),
        [(t1, device()), (t4, device()), (t5, other_device())]
    );
    assert_eq!(
        repo.revoke_all_of_user(&mut tx, u1)
            .await
            .expect("revoke all again"),
        []
    );
    env.rollback(tx).await;
    assert!(
        !repo
            .get(None, &S, &t1)
            .await
            .expect("get")
            .expect("exists")
            .revoked(),
        "rolled back"
    );
}

#[tokio::test]
async fn column_and_row_rules_are_checked_before_any_statement() {
    let env = Env::central().await;
    let repo = TokenRepository::new(env.pool.clone());
    let closed = TokenRepository::new(env.closed_pool().await);
    let u = create_user(&env, "u").await;

    let early = login(u, 2, dt(999, 12, 1, 0, 0, 0));
    assert_invalid(
        repo.create(None, &S, &early).await,
        "tokens",
        "access_expiresdt",
        RULE_DATE_RANGE,
    );
    assert_invalid(
        closed.create(None, &S, &early).await,
        "tokens",
        "access_expiresdt",
        RULE_DATE_RANGE,
    );
    let at = dt(2026, 1, 1, 0, 0, 0);
    let id = repo
        .create(None, &S, &login(u, 1, at))
        .await
        .expect("create");
    // `refresheddt` before `issueddt`: the row rule ck_tokens_refreshed.
    let backwards = Token::restore(
        id,
        u,
        TokenKind::Login,
        device(),
        hash(1),
        dt(2026, 1, 1, 8, 0, 0),
        at,
        dt(2025, 12, 31, 0, 0, 0),
        dt(2026, 1, 31, 0, 0, 0),
        false,
    );
    assert_invalid(
        repo.update(None, &S, &backwards).await,
        "tokens",
        "refresheddt",
        "ck_tokens_refreshed",
    );
    // Expiry not after issue: ck_tokens_expiry.
    let expired = Token::restore(
        id,
        u,
        TokenKind::Login,
        device(),
        hash(1),
        at,
        at,
        at,
        at,
        false,
    );
    assert_invalid(
        closed.update(None, &S, &expired).await,
        "tokens",
        "expiresdt",
        "ck_tokens_expiry",
    );
    assert_other(closed.find_by_access_hash(None, &hash(1)).await);
}

/// Token and user ids above 255 round-trip (sqlx decodes `MEDIUMINT` through `u8` unless the
/// column is cast).
#[tokio::test]
async fn mediumint_ids_above_255_round_trip() {
    let env = Env::central().await;
    let repo = TokenRepository::new(env.pool.clone());
    support_repo::set_auto_increment(&env, "planner", "users", 300).await;
    support_repo::set_auto_increment(&env, "planner", "tokens", support_repo::MEDIUMINT_MAX - 1)
        .await;
    let u = create_user(&env, "big").await;
    let at = dt(2026, 11, 30, 10, 0, 0);
    let t1 = repo.create(None, &S, &login(u, 1, at)).await.expect("t1");
    let t2 = repo.create(None, &S, &login(u, 2, at)).await.expect("t2");
    assert_eq!(
        (u.get(), t1.get(), t2.get()),
        (
            300,
            support_repo::MEDIUMINT_MAX - 1,
            support_repo::MEDIUMINT_MAX
        )
    );
    assert_eq!(
        repo.find_by_access_hash(None, &hash(2))
            .await
            .expect("find")
            .map(|t| (t.id, t.user())),
        Some((t2, u))
    );
    let now = dt(2026, 12, 1, 0, 0, 0);
    let active = repo
        .list_active_of_user(None, u, now, &page(0, 5, Order::Asc))
        .await
        .expect("active");
    assert_eq!(ids(&active.items), [t1, t2]);
    let mut tx = env.begin().await;
    assert_eq!(
        ids(&repo
            .lock_active_logins_on_device(&mut tx, u, &device(), now)
            .await
            .expect("lock")),
        [t1, t2]
    );
    assert_eq!(
        repo.revoke_all_of_user(&mut tx, u)
            .await
            .expect("revoke all"),
        [(t1, device()), (t2, device())]
    );
    env.commit(tx).await;
    let result = repo.create(None, &S, &login(u, 3, at)).await;
    assert!(
        matches!(
            result,
            Err(planner_data::error::DataError::IdSpaceExhausted { table: "tokens" })
        ),
        "{result:?}"
    );
}

#[tokio::test]
async fn refresh_credentials_are_found_replaced_and_purged() {
    let env = Env::central().await;
    let tokens = TokenRepository::new(env.pool.clone());
    let repo = RefreshCredentialRepository::new(env.pool.clone());
    let u = create_user(&env, "u").await;
    let at = dt(2026, 11, 1, 10, 0, 0);
    let token = tokens
        .create(None, &S, &login(u, 1, at))
        .await
        .expect("token");
    let first = repo
        .create(None, &S, &NewRefreshCredential::new(token, hash(10), at))
        .await
        .expect("first");
    let later = dt(2026, 11, 20, 10, 0, 0);
    let second = repo
        .create(None, &S, &NewRefreshCredential::new(token, hash(11), later))
        .await
        .expect("second");
    let mut found = repo
        .find_by_secret_hash(None, &hash(10))
        .await
        .expect("find")
        .expect("exists");
    assert_eq!(
        (found.id, found.token(), found.issueddt(), found.replaced()),
        (first, token, at, false)
    );
    found.replace().expect("replace");
    assert!(repo.update(None, &S, &found).await.expect("update"));
    assert!(
        repo.get(None, &S, &first)
            .await
            .expect("get")
            .expect("exists")
            .replaced()
    );
    assert_unique(
        repo.create(None, &S, &NewRefreshCredential::new(token, hash(11), at))
            .await,
        "uq_refresh_credentials_hash",
    );
    assert_fk(
        repo.create(
            None,
            &S,
            &NewRefreshCredential::new(TokenId::new(9_999).expect("in range"), hash(12), at),
        )
        .await,
        "fk_refresh_credentials_token",
        ForeignKeyKind::Missing,
    );
    let listed = repo
        .list(
            None,
            &S,
            &RefreshCredentialFilter { token: Some(token) },
            &PageRequest {
                offset: 0,
                limit: 10,
                order: Order::Asc,
            },
        )
        .await
        .expect("list");
    assert_eq!(listed.items.len(), 2);
    // FR-AUTH-070: replaced rows issued 30 days ago or more go; the current one stays.
    assert_eq!(
        repo.delete_replaced_until(None, dt(2026, 11, 1, 9, 59, 59))
            .await
            .expect("purge"),
        0,
        "issued after the bound"
    );
    assert_eq!(
        repo.delete_replaced_until(None, dt(2026, 11, 1, 10, 0, 0))
            .await
            .expect("purge"),
        1,
        "issued exactly at the bound: 30 days old"
    );
    assert!(
        repo.find_by_secret_hash(None, &hash(10))
            .await
            .expect("find")
            .is_none()
    );
    assert!(repo.exists(None, &S, &second).await.expect("exists"));
    assert!(repo.delete(None, &S, &second).await.expect("delete"));
}

#[tokio::test]
async fn login_codes_are_created_redeemed_and_purged() {
    let env = Env::central().await;
    let tokens = TokenRepository::new(env.pool.clone());
    let repo = AuthCodeRepository::new(env.pool.clone());
    let u = create_user(&env, "u").await;
    let at = dt(2026, 12, 4, 10, 0, 0);
    let challenge =
        PkceChallenge::new("E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM").expect("challenge");
    let loopback = RedirectTarget::from_port(Some(65_535)).expect("port");
    let new = NewAuthCode::new(
        hash(20),
        u,
        TokenKind::SetupToken,
        device(),
        challenge.clone(),
        loopback,
        at,
    )
    .expect("code");
    assert_eq!(repo.create(None, &S, &new).await.expect("create"), hash(20));
    assert_unique(repo.create(None, &S, &new).await, "PRIMARY");
    let pasted = NewAuthCode::new(
        hash(21),
        u,
        TokenKind::Login,
        device(),
        challenge,
        RedirectTarget::PastedCode,
        at,
    )
    .expect("code");
    repo.create(None, &S, &pasted).await.expect("create");

    let mut tx = env.begin().await;
    let mut code = repo
        .get_locked(&mut tx, &S, &hash(20), LockMode::Exclusive)
        .await
        .expect("get locked")
        .expect("exists");
    assert_eq!(
        (code.kind(), code.redirect(), code.used(), code.token()),
        (TokenKind::SetupToken, loopback, false, None)
    );
    assert_eq!(code.expiresdt(), dt(2026, 12, 4, 10, 10, 0));
    let token = tokens
        .create(
            Some(&mut tx),
            &S,
            &NewToken::setup(u, device(), hash(1), at).expect("token"),
        )
        .await
        .expect("token");
    code.redeem(dt(2026, 12, 4, 10, 9, 0)).expect("redeem");
    code.record_token(token).expect("record");
    assert!(repo.update(Some(&mut tx), &S, &code).await.expect("update"));
    env.commit(tx).await;
    let stored = repo
        .get(None, &S, &hash(20))
        .await
        .expect("get")
        .expect("exists");
    assert_eq!((stored.used(), stored.token()), (true, Some(token)));
    assert_eq!(
        repo.get(None, &S, &hash(21))
            .await
            .expect("get")
            .expect("exists")
            .redirect(),
        RedirectTarget::PastedCode
    );
    let listed = repo
        .list(
            None,
            &S,
            &AuthCodeFilter { user: Some(u) },
            &PageRequest {
                offset: 0,
                limit: 10,
                order: Order::Asc,
            },
        )
        .await
        .expect("list");
    assert_eq!(listed.items.len(), 2);
    // FR-AUTH-052: the purge deletes the codes whose expiry has passed.
    assert_eq!(repo.delete_expired(None, at).await.expect("purge"), 0);
    assert_eq!(
        repo.delete_expired(None, dt(2026, 12, 4, 10, 10, 0))
            .await
            .expect("purge"),
        2
    );
    assert!(!repo.exists(None, &S, &hash(20)).await.expect("exists"));
}
