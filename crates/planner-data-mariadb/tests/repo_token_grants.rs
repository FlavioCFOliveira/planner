//! `TokenGrantRepository` on the real storage (task #45; DA3, T2, LA16, LA19; FR-AUD-014).

#![allow(
    clippy::too_many_lines,
    reason = "each test is one storage scenario, read top to bottom"
)]

mod support_repo;

use planner_data::capabilities::{CentralScope, ICreateRepository, IReadRepository};
use planner_data::error::ForeignKeyKind;
use planner_data::page::{LockMode, Order, PageRequest};
use planner_data::repositories::{ITokenGrantRepository, TokenGrantFilter};
use planner_data_mariadb::repositories::central::{TokenGrantRepository, TokenRepository};
use planner_data_mariadb::validation::RULE_LIMIT;
use planner_domain::entities::{NewToken, TokenGrant, TokenGrantKey};
use planner_domain::enums::TokenLevel;
use planner_domain::ids::{ProjectId, TokenId, UserId};
use planner_domain::values::{CliDeviceId, ExpiryDays, TokenSecretHash};
use support_repo::{
    Env, assert_fk, assert_invalid, assert_other, assert_unique, create_project, create_user, dt,
};

const S: CentralScope = CentralScope;

fn new_token(user: UserId, hash: u8, grants: &[(ProjectId, TokenLevel)]) -> NewToken {
    NewToken::issue(
        user,
        TokenSecretHash::new([hash; 32]),
        CliDeviceId::new("ABCDEFGHIJKLMNOPQRSTUVWX").expect("valid"),
        dt(2026, 11, 30, 10, 0, 0),
        ExpiryDays::DEFAULT,
        grants
            .iter()
            .map(|&(project, level)| TokenGrant { project, level })
            .collect(),
    )
    .expect("valid token")
}

fn key(token: TokenId, project: ProjectId) -> TokenGrantKey {
    TokenGrantKey { token, project }
}

fn page(after: Option<TokenGrantKey>, limit: u16, order: Order) -> PageRequest<TokenGrantKey> {
    PageRequest {
        after,
        limit,
        order,
    }
}

#[tokio::test]
async fn read_create_and_specific_methods() {
    let env = Env::central().await;
    let tokens = TokenRepository::new(env.pool.clone());
    let repo = TokenGrantRepository::new(env.pool.clone());
    let u = create_user(&env, "u").await;
    let (p1, p2, p3) = (
        create_project(&env, "p1").await,
        create_project(&env, "p2").await,
        create_project(&env, "p3").await,
    );

    let n1 = new_token(
        u,
        1,
        &[
            (p3, TokenLevel::Read),
            (p1, TokenLevel::ReadWrite),
            (p2, TokenLevel::Read),
        ],
    );
    let n2 = new_token(u, 2, &[(p2, TokenLevel::ReadWrite)]);
    let t1 = tokens.create(None, &S, &n1).await.expect("create token");
    let t2 = tokens.create(None, &S, &n2).await.expect("create token");
    for grant in n1.grants(t1).iter().chain(n2.grants(t2).iter()) {
        let created = repo.create(None, &S, grant).await.expect("create grant");
        assert_eq!(created, key(grant.token(), grant.project()));
    }

    assert_eq!(
        repo.get(None, &S, &key(t1, p1)).await.expect("get"),
        Some(TokenGrant {
            project: p1,
            level: TokenLevel::ReadWrite
        })
    );
    assert!(
        repo.get(None, &S, &key(t2, p1))
            .await
            .expect("get")
            .is_none()
    );
    assert!(repo.exists(None, &S, &key(t2, p2)).await.expect("exists"));
    assert!(!repo.exists(None, &S, &key(t2, p3)).await.expect("exists"));

    // Constraints: duplicate key, missing token, missing project.
    assert_unique(repo.create(None, &S, &n2.grants(t2)[0]).await, "PRIMARY");
    assert_fk(
        repo.create(
            None,
            &S,
            &n2.grants(TokenId::new(9_999).expect("in range"))[0],
        )
        .await,
        "fk_token_grants_token",
        ForeignKeyKind::Missing,
    );
    let orphan = new_token(u, 3, &[(ProjectId::new(999), TokenLevel::Read)]);
    assert_fk(
        repo.create(None, &S, &orphan.grants(t2)[0]).await,
        "fk_token_grants_project",
        ForeignKeyKind::Missing,
    );

    // Specific reads.
    assert_eq!(
        repo.list_by_token(None, t1)
            .await
            .expect("by token")
            .iter()
            .map(|g| g.project)
            .collect::<Vec<_>>(),
        [p1, p2, p3]
    );
    assert_eq!(
        repo.list_tokens_on_project(None, p2)
            .await
            .expect("on project"),
        [t1, t2]
    );
    assert_eq!(
        repo.list_tokens_on_project(None, ProjectId::new(999))
            .await
            .expect("on project"),
        Vec::<TokenId>::new()
    );

    // Keyset pages on the composite key, within the required token filter.
    let filter = TokenGrantFilter { token: t1 };
    let first = repo
        .list(None, &S, &filter, &page(None, 2, Order::Asc))
        .await
        .expect("page");
    assert_eq!(
        first.items.iter().map(|g| g.project).collect::<Vec<_>>(),
        [p1, p2]
    );
    assert_eq!(first.next, Some(key(t1, p2)));
    let rest = repo
        .list(None, &S, &filter, &page(first.next, 2, Order::Asc))
        .await
        .expect("page");
    assert_eq!(
        (
            rest.items.iter().map(|g| g.project).collect::<Vec<_>>(),
            rest.next
        ),
        (vec![p3], None)
    );
    let desc = repo
        .list(None, &S, &filter, &page(Some(key(t1, p3)), 5, Order::Desc))
        .await
        .expect("page");
    assert_eq!(
        desc.items.iter().map(|g| g.project).collect::<Vec<_>>(),
        [p2, p1]
    );
    assert_invalid(
        repo.list(None, &S, &filter, &page(None, 0, Order::Asc))
            .await,
        "token_grants",
        "limit",
        RULE_LIMIT,
    );
    let closed = TokenGrantRepository::new(env.closed_pool().await);
    assert_invalid(
        closed
            .list(None, &S, &filter, &page(None, 0, Order::Asc))
            .await,
        "token_grants",
        "limit",
        RULE_LIMIT,
    );
    assert_other(
        closed
            .list(None, &S, &filter, &page(None, 1, Order::Asc))
            .await,
    );

    // Locking reads and Some(tx).
    let mut tx = env.begin().await;
    assert!(
        repo.get_locked(&mut tx, &S, &key(t1, p3), LockMode::Exclusive)
            .await
            .expect("get locked")
            .is_some()
    );
    assert_eq!(
        repo.list_locked(
            &mut tx,
            &S,
            &TokenGrantFilter { token: t2 },
            LockMode::Shared
        )
        .await
        .expect("list locked"),
        [TokenGrant {
            project: p2,
            level: TokenLevel::ReadWrite
        }]
    );
    let n3 = new_token(u, 4, &[(p3, TokenLevel::Read)]);
    let t3 = tokens
        .create(Some(&mut tx), &S, &n3)
        .await
        .expect("create token in tx");
    repo.create(Some(&mut tx), &S, &n3.grants(t3)[0])
        .await
        .expect("create grant in tx");
    assert_eq!(
        repo.list_tokens_on_project(Some(&mut tx), p3)
            .await
            .expect("on project"),
        [t1, t3]
    );
    assert_eq!(
        repo.list_by_token(Some(&mut tx), t3)
            .await
            .expect("by token")
            .len(),
        1
    );
    env.rollback(tx).await;
    assert_eq!(
        repo.list_tokens_on_project(None, p3)
            .await
            .expect("on project"),
        [t1]
    );
}

/// Token ids above 255 round-trip (regression test of the FINDING of task #45).
#[tokio::test]
async fn mediumint_ids_above_255_round_trip() {
    let env = Env::central().await;
    let tokens = TokenRepository::new(env.pool.clone());
    let repo = TokenGrantRepository::new(env.pool.clone());
    support_repo::set_auto_increment(&env, "planner", "tokens", support_repo::MEDIUMINT_MAX).await;
    let u = create_user(&env, "u").await;
    let p = create_project(&env, "p").await;
    let new = new_token(u, 1, &[(p, TokenLevel::ReadWrite)]);
    let t = tokens.create(None, &S, &new).await.expect("create token");
    assert_eq!(t.get(), support_repo::MEDIUMINT_MAX);
    repo.create(None, &S, &new.grants(t)[0])
        .await
        .expect("create grant");
    let grant = TokenGrant {
        project: p,
        level: TokenLevel::ReadWrite,
    };
    assert_eq!(
        repo.get(None, &S, &key(t, p)).await.expect("get"),
        Some(grant)
    );
    assert_eq!(
        repo.list_by_token(None, t).await.expect("by token"),
        [grant]
    );
    assert_eq!(
        repo.list_tokens_on_project(None, p)
            .await
            .expect("on project"),
        [t]
    );
    let page = repo
        .list(
            None,
            &S,
            &TokenGrantFilter { token: t },
            &page(None, 1, Order::Asc),
        )
        .await
        .expect("list");
    assert_eq!((page.items, page.next), (vec![grant], Some(key(t, p))));
}
