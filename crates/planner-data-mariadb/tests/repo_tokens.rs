//! `TokenRepository` on the real storage (task #45; DA3, T2, LA16, LA19; FR-IDN-012).

#![allow(
    clippy::too_many_lines,
    reason = "each test is one storage scenario, read top to bottom"
)]

mod support_repo;

use planner_data::capabilities::{
    CentralScope, ICreateRepository, IReadRepository, IUpdateRepository,
};
use planner_data::error::ForeignKeyKind;
use planner_data::page::{LockMode, Order, PageRequest};
use planner_data::repositories::{ITokenRepository, TokenFilter};
use planner_data_mariadb::repositories::central::{TokenGrantRepository, TokenRepository};
use planner_data_mariadb::validation::{RULE_DATE_RANGE, RULE_LIMIT};
use planner_domain::entities::{NewToken, Token, TokenGrant};
use planner_domain::enums::TokenLevel;
use planner_domain::ids::{ProjectId, TokenId, UserId};
use planner_domain::time::UtcDateTime;
use planner_domain::values::{CliDeviceId, ExpiryDays, TokenSecretHash};
use support_repo::{
    Env, Tx, assert_fk, assert_invalid, assert_other, assert_unique, create_project, create_user,
    dt,
};

const S: CentralScope = CentralScope;

fn device() -> CliDeviceId {
    CliDeviceId::new("ABCDEFGHIJKLMNOPQRSTUVWX").expect("valid device id")
}

fn new_token(
    user: UserId,
    hash: u8,
    at: UtcDateTime,
    grants: &[(ProjectId, TokenLevel)],
) -> NewToken {
    NewToken::issue(
        user,
        TokenSecretHash::new([hash; 32]),
        device(),
        at,
        ExpiryDays::DEFAULT,
        grants
            .iter()
            .map(|&(project, level)| TokenGrant { project, level })
            .collect(),
    )
    .expect("valid token")
}

/// Creates the token row and its grants in one transaction, as the business layer does.
async fn issue(env: &Env, new: &NewToken) -> TokenId {
    let tokens = TokenRepository::new(env.pool.clone());
    let grants = TokenGrantRepository::new(env.pool.clone());
    let mut tx: Tx = env.begin().await;
    let id = tokens
        .create(Some(&mut tx), &S, new)
        .await
        .expect("create token");
    for grant in new.grants(id) {
        grants
            .create(Some(&mut tx), &S, &grant)
            .await
            .expect("create grant");
    }
    env.commit(tx).await;
    id
}

fn ids(tokens: &[Token]) -> Vec<TokenId> {
    tokens.iter().map(|t| t.id).collect()
}

fn page(after: Option<TokenId>, limit: u16, order: Order) -> PageRequest<TokenId> {
    PageRequest {
        after,
        limit,
        order,
    }
}

#[tokio::test]
async fn read_create_update_and_specific_methods() {
    let env = Env::central().await;
    let repo = TokenRepository::new(env.pool.clone());
    let (u1, u2) = (create_user(&env, "u1").await, create_user(&env, "u2").await);
    let (p1, p2) = (
        create_project(&env, "p1").await,
        create_project(&env, "p2").await,
    );
    let at = dt(2026, 11, 30, 10, 0, 0);

    let t1 = issue(
        &env,
        &new_token(
            u1,
            1,
            at,
            &[(p2, TokenLevel::Read), (p1, TokenLevel::ReadWrite)],
        ),
    )
    .await;
    let t2 = issue(&env, &new_token(u2, 2, at, &[(p1, TokenLevel::Read)])).await;
    let t3 = issue(&env, &new_token(u1, 3, at, &[(p2, TokenLevel::ReadWrite)])).await;

    // The aggregate is read with its grants, in ascending project id.
    let got = repo.get(None, &S, &t1).await.expect("get").expect("exists");
    assert_eq!(got.user(), u1);
    assert_eq!(got.secret_hash(), &TokenSecretHash::new([1; 32]));
    assert_eq!(got.deviceid(), &device());
    assert_eq!(got.issueddt(), at);
    assert_eq!(got.expiresdt(), dt(2026, 12, 30, 10, 0, 0));
    assert!(!got.revoked());
    assert_eq!(
        got.grants(),
        [
            TokenGrant {
                project: p1,
                level: TokenLevel::ReadWrite
            },
            TokenGrant {
                project: p2,
                level: TokenLevel::Read
            }
        ]
    );
    let missing = TokenId::new(t3.get() + 10).expect("in range");
    assert!(repo.get(None, &S, &missing).await.expect("get").is_none());
    assert!(repo.exists(None, &S, &t2).await.expect("exists"));
    assert!(!repo.exists(None, &S, &missing).await.expect("exists"));
    assert_eq!(
        repo.find_by_secret_hash(None, &TokenSecretHash::new([3; 32]))
            .await
            .expect("find")
            .map(|t| (t.id, t.grants().len())),
        Some((t3, 1))
    );
    assert!(
        repo.find_by_secret_hash(None, &TokenSecretHash::new([9; 32]))
            .await
            .expect("find")
            .is_none()
    );

    // Constraints.
    assert_unique(
        repo.create(None, &S, &new_token(u2, 1, at, &[(p1, TokenLevel::Read)]))
            .await,
        "uq_tokens_secret_hash",
    );
    assert_fk(
        repo.create(
            None,
            &S,
            &new_token(
                UserId::new(99_999).expect("in range"),
                8,
                at,
                &[(p1, TokenLevel::Read)],
            ),
        )
        .await,
        "fk_tokens_user",
        ForeignKeyKind::Missing,
    );

    // Update after revoke.
    let mut revoked = got.clone();
    revoked.revoke().expect("revoke");
    assert!(repo.update(None, &S, &revoked).await.expect("update"));
    assert!(
        repo.update(None, &S, &revoked)
            .await
            .expect("unchanged update")
    );
    assert!(
        repo.get(None, &S, &t1)
            .await
            .expect("get")
            .expect("exists")
            .revoked()
    );

    // Pages, each token with its grants; filter by user.
    let first = repo
        .list(
            None,
            &S,
            &TokenFilter::default(),
            &page(None, 2, Order::Asc),
        )
        .await
        .expect("page");
    assert_eq!((ids(&first.items), first.next), (vec![t1, t2], Some(t2)));
    assert_eq!(first.items[0].grants().len(), 2);
    assert_eq!(first.items[1].grants().len(), 1);
    let desc = repo
        .list(
            None,
            &S,
            &TokenFilter { user: Some(u1) },
            &page(None, 2, Order::Desc),
        )
        .await
        .expect("page");
    assert_eq!((ids(&desc.items), desc.next), (vec![t3, t1], Some(t1)));
    let after = repo
        .list(
            None,
            &S,
            &TokenFilter { user: Some(u1) },
            &page(Some(t1), 2, Order::Desc),
        )
        .await
        .expect("page");
    assert_eq!((ids(&after.items), after.next), (vec![], None));
    assert_invalid(
        repo.list(
            None,
            &S,
            &TokenFilter::default(),
            &page(None, 0, Order::Asc),
        )
        .await,
        "tokens",
        "limit",
        RULE_LIMIT,
    );
}

#[tokio::test]
async fn locking_reads_and_revoke_all_of_user() {
    let env = Env::central().await;
    let repo = TokenRepository::new(env.pool.clone());
    let (u1, u2) = (create_user(&env, "u1").await, create_user(&env, "u2").await);
    let p = create_project(&env, "p").await;
    let at = dt(2026, 11, 30, 10, 0, 0);
    let t1 = issue(&env, &new_token(u1, 1, at, &[(p, TokenLevel::Read)])).await;
    let t2 = issue(&env, &new_token(u1, 2, at, &[(p, TokenLevel::Read)])).await;
    let t3 = issue(&env, &new_token(u2, 3, at, &[(p, TokenLevel::Read)])).await;
    let t4 = issue(&env, &new_token(u1, 4, at, &[(p, TokenLevel::Read)])).await;
    // t2 is already revoked: it is not returned.
    let mut revoked = repo.get(None, &S, &t2).await.expect("get").expect("exists");
    revoked.revoke().expect("revoke");
    assert!(repo.update(None, &S, &revoked).await.expect("update"));

    let mut tx = env.begin().await;
    assert_eq!(
        repo.get_locked(&mut tx, &S, &t3, LockMode::Shared)
            .await
            .expect("get locked")
            .map(|t| (t.id, t.grants().len())),
        Some((t3, 1))
    );
    let locked = repo
        .list_locked(
            &mut tx,
            &S,
            &TokenFilter { user: Some(u1) },
            LockMode::Exclusive,
        )
        .await
        .expect("list locked");
    assert_eq!(ids(&locked), [t1, t2, t4]);
    assert!(locked.iter().all(|t| t.grants().len() == 1));
    assert_eq!(
        repo.revoke_all_of_user(&mut tx, u1)
            .await
            .expect("revoke all"),
        [t1, t4]
    );
    assert_eq!(
        repo.revoke_all_of_user(&mut tx, u1)
            .await
            .expect("revoke all again"),
        Vec::<TokenId>::new()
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

    let mut tx = env.begin().await;
    assert_eq!(
        repo.revoke_all_of_user(&mut tx, u1)
            .await
            .expect("revoke all"),
        [t1, t4]
    );
    env.commit(tx).await;
    let all = repo
        .list(
            None,
            &S,
            &TokenFilter::default(),
            &page(None, 10, Order::Asc),
        )
        .await
        .expect("list");
    assert_eq!(
        all.items
            .iter()
            .map(|t| (t.id, t.revoked()))
            .collect::<Vec<_>>(),
        [(t1, true), (t2, true), (t3, false), (t4, true)]
    );
}

#[tokio::test]
async fn column_and_row_rules_are_checked_before_any_statement() {
    let env = Env::central().await;
    let repo = TokenRepository::new(env.pool.clone());
    let closed = TokenRepository::new(env.closed_pool().await);
    let u = create_user(&env, "u").await;
    let p = create_project(&env, "p").await;

    // Boundaries of the DATETIME range.
    let low = issue(
        &env,
        &new_token(u, 1, dt(1000, 1, 1, 0, 0, 0), &[(p, TokenLevel::Read)]),
    )
    .await;
    let low_token = repo
        .get(None, &S, &low)
        .await
        .expect("get")
        .expect("exists");
    assert_eq!(low_token.issueddt(), dt(1000, 1, 1, 0, 0, 0));
    let high = Token::restore(
        low,
        u,
        TokenSecretHash::new([1; 32]),
        device(),
        dt(9999, 12, 31, 23, 59, 58),
        dt(9999, 12, 31, 23, 59, 59),
        false,
        Vec::new(),
    );
    assert!(
        repo.update(None, &S, &high)
            .await
            .expect("upper bound and 1 s expiry")
    );

    // Year 999 is outside the DATETIME range.
    let early = new_token(u, 2, dt(999, 12, 1, 0, 0, 0), &[(p, TokenLevel::Read)]);
    assert_invalid(
        repo.create(None, &S, &early).await,
        "tokens",
        "issueddt",
        RULE_DATE_RANGE,
    );
    assert_invalid(
        closed.create(None, &S, &early).await,
        "tokens",
        "issueddt",
        RULE_DATE_RANGE,
    );
    // Expiry not after issue: the row rule ck_tokens_expiry.
    let at = dt(2026, 1, 1, 0, 0, 0);
    let expired = Token::restore(
        low,
        u,
        TokenSecretHash::new([1; 32]),
        device(),
        at,
        at,
        false,
        Vec::new(),
    );
    assert_invalid(
        repo.update(None, &S, &expired).await,
        "tokens",
        "expiresdt",
        "ck_tokens_expiry",
    );
    assert_invalid(
        closed.update(None, &S, &expired).await,
        "tokens",
        "expiresdt",
        "ck_tokens_expiry",
    );
    assert_other(closed.update(None, &S, &high).await);
}

/// Token and user ids above 255 round-trip (regression test of the FINDING of task #45).
#[tokio::test]
async fn mediumint_ids_above_255_round_trip() {
    let env = Env::central().await;
    let repo = TokenRepository::new(env.pool.clone());
    support_repo::set_auto_increment(&env, "planner", "users", 300).await;
    support_repo::set_auto_increment(&env, "planner", "tokens", support_repo::MEDIUMINT_MAX - 1)
        .await;
    let u = create_user(&env, "big").await;
    let p = create_project(&env, "p").await;
    let at = dt(2026, 11, 30, 10, 0, 0);
    let t1 = issue(&env, &new_token(u, 1, at, &[(p, TokenLevel::Read)])).await;
    let t2 = issue(&env, &new_token(u, 2, at, &[(p, TokenLevel::Read)])).await;
    assert_eq!(
        (u.get(), t1.get(), t2.get()),
        (
            300,
            support_repo::MEDIUMINT_MAX - 1,
            support_repo::MEDIUMINT_MAX
        )
    );
    let got = repo.get(None, &S, &t2).await.expect("get").expect("exists");
    assert_eq!((got.id, got.user(), got.grants().len()), (t2, u, 1));
    assert_eq!(
        repo.find_by_secret_hash(None, &TokenSecretHash::new([1; 32]))
            .await
            .expect("find")
            .map(|t| t.id),
        Some(t1)
    );
    let page = repo
        .list(
            None,
            &S,
            &TokenFilter { user: Some(u) },
            &page(None, 5, Order::Asc),
        )
        .await
        .expect("list");
    assert_eq!(ids(&page.items), [t1, t2]);
    assert!(page.items.iter().all(|t| t.grants().len() == 1));
    let mut tx = env.begin().await;
    assert_eq!(
        ids(&repo
            .list_locked(&mut tx, &S, &TokenFilter::default(), LockMode::Shared)
            .await
            .expect("list locked")),
        [t1, t2]
    );
    assert_eq!(
        repo.revoke_all_of_user(&mut tx, u)
            .await
            .expect("revoke all"),
        [t1, t2]
    );
    env.commit(tx).await;
}

#[tokio::test]
async fn aggregate_reads_without_a_transaction_end_their_read_only_transaction() {
    // NC5 (task #163): `get`, `list` and `find_by_secret_hash` with `tx = None` read the token and its grants in one
    // read-only transaction. It must end before the connection goes back to the pool: with a
    // single pooled connection, a later autocommit write runs on that same connection.
    let env = Env::central_with_pool_max(std::num::NonZeroU32::MIN).await;
    let repo = TokenRepository::new(env.pool.clone());
    let u = create_user(&env, "u").await;
    let p = create_project(&env, "p").await;
    let at = dt(2026, 11, 30, 10, 0, 0);
    let t1 = issue(&env, &new_token(u, 1, at, &[(p, TokenLevel::Read)])).await;

    let got = repo.get(None, &S, &t1).await.expect("get").expect("exists");
    assert_eq!(got.grants().len(), 1);
    assert!(
        repo.get(None, &S, &TokenId::new(9_999).expect("in range"))
            .await
            .expect("get missing")
            .is_none()
    );
    let listed = repo
        .list(
            None,
            &S,
            &TokenFilter::default(),
            &page(None, 5, Order::Asc),
        )
        .await
        .expect("list");
    assert_eq!(ids(&listed.items), [t1]);
    assert_eq!(listed.items[0].grants().len(), 1);

    let found = repo
        .find_by_secret_hash(None, &TokenSecretHash::new([1; 32]))
        .await
        .expect("find")
        .expect("exists");
    assert_eq!((found.id, found.grants().len()), (t1, 1));
    assert!(
        repo.find_by_secret_hash(None, &TokenSecretHash::new([9; 32]))
            .await
            .expect("find missing")
            .is_none()
    );

    let t2 = repo
        .create(None, &S, &new_token(u, 2, at, &[(p, TokenLevel::Read)]))
        .await
        .expect("autocommit write after the read-only reads");
    assert!(repo.get(None, &S, &t2).await.expect("get").is_some());
}

#[tokio::test]
async fn exhausted_id_space_names_the_table() {
    // G1 (task #163): error 167 on the insert is `IdSpaceExhausted { table: "tokens" }`.
    let env = Env::central().await;
    let repo = TokenRepository::new(env.pool.clone());
    let u = create_user(&env, "u").await;
    let p = create_project(&env, "p").await;
    support_repo::set_auto_increment(&env, "planner", "tokens", support_repo::MEDIUMINT_MAX).await;
    let at = dt(2026, 11, 30, 10, 0, 0);
    let last = repo
        .create(None, &S, &new_token(u, 1, at, &[(p, TokenLevel::Read)]))
        .await
        .expect("last id");
    assert_eq!(last.get(), support_repo::MEDIUMINT_MAX);
    let result = repo
        .create(None, &S, &new_token(u, 2, at, &[(p, TokenLevel::Read)]))
        .await;
    assert!(
        matches!(
            result,
            Err(planner_data::error::DataError::IdSpaceExhausted { table: "tokens" })
        ),
        "{result:?}"
    );
}
