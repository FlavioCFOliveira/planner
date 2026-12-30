//! `UserRepository` on the real storage (task #45; DA3, T2, LA16, LA19; web-api.md User search).

#![allow(
    clippy::too_many_lines,
    reason = "each test is one storage scenario, read top to bottom"
)]

use crate::support_repo;

use planner_data::capabilities::{
    CentralScope, ICreateRepository, IReadRepository, IUpdateRepository,
};
use planner_data::page::{LockMode, Order, PageRequest};
use planner_data::query::NameSearch;
use planner_data::repositories::{
    IUserRepository, UserCounts, UserFilter, UserFound, UserListFilter, UserSearch,
};
use planner_data_mariadb::repositories::central::UserRepository;
use planner_data_mariadb::validation::{RULE_LIMIT, RULE_MAX_LENGTH};
use planner_domain::entities::{NewUser, User};
use planner_domain::enums::UserState;
use planner_domain::ids::UserId;
use planner_domain::values::{IdpSubject, Name200, PhotoKey};
use support_repo::{Env, assert_invalid, assert_other, assert_unique};

const S: CentralScope = CentralScope;

fn new_user(subject: &str, name: Option<&str>, email: Option<&str>, admin: bool) -> NewUser {
    NewUser::from_idp(
        IdpSubject::new(subject).expect("valid subject"),
        name,
        email,
        admin,
    )
}

fn page(offset: u64, limit: u16, order: Order) -> PageRequest {
    PageRequest {
        offset,
        limit,
        order,
    }
}

#[tokio::test]
async fn read_create_update_and_pages() {
    let env = Env::central().await;
    let repo = UserRepository::new(env.pool.clone());

    let a = repo
        .create(
            None,
            &S,
            &new_user("sub-a", Some("Ana"), Some("ana@x.pt"), true),
        )
        .await
        .expect("create a");
    let b = repo
        .create(None, &S, &new_user("sub-b", None, None, false))
        .await
        .expect("create b");
    let c = repo
        .create(None, &S, &new_user("sub-c", Some("Carla"), None, true))
        .await
        .expect("create c");
    assert!(a.get() < b.get() && b.get() < c.get());

    let got = repo
        .get(None, &S, &a)
        .await
        .expect("get")
        .expect("a exists");
    assert_eq!(got.idp().as_str(), "sub-a");
    assert_eq!(got.name(), Some("Ana"));
    assert_eq!(got.email(), Some("ana@x.pt"));
    assert!(got.is_admin());
    assert!(!got.is_deactivated());
    assert_eq!(got.displayname, None);
    assert_eq!(got.photo, None);
    let missing = UserId::new(c.get() + 100).expect("in range");
    assert!(repo.get(None, &S, &missing).await.expect("get").is_none());
    assert!(repo.exists(None, &S, &b).await.expect("exists"));
    assert!(!repo.exists(None, &S, &missing).await.expect("exists"));

    // Update every mutable column; an unchanged update still reports the row.
    let mut changed = got.clone();
    changed.displayname = Some(Name200::new("Ana S.").expect("valid"));
    changed.photo = Some(PhotoKey::new([7; 16]));
    changed.set_admin(false);
    changed.deactivate().expect("deactivate");
    assert!(repo.update(None, &S, &changed).await.expect("update"));
    assert!(
        repo.update(None, &S, &changed)
            .await
            .expect("unchanged update")
    );
    assert_eq!(
        repo.get(None, &S, &a).await.expect("get").as_ref(),
        Some(&changed)
    );
    let ghost = User::restore(
        missing,
        IdpSubject::new("ghost").expect("valid"),
        None,
        None,
        None,
        None,
        false,
        false,
    );
    assert!(!repo.update(None, &S, &ghost).await.expect("update missing"));

    // Pages, both orders.
    let first = repo
        .list(None, &S, &UserFilter {}, &page(0, 2, Order::Asc))
        .await
        .expect("page 1");
    assert_eq!(ids(&first.items), [a, b]);
    assert_eq!(first.total, 3);
    let second = repo
        .list(None, &S, &UserFilter {}, &page(2, 2, Order::Asc))
        .await
        .expect("page 2");
    assert_eq!(ids(&second.items), [c]);
    assert_eq!(second.total, 3);
    let desc = repo
        .list(None, &S, &UserFilter {}, &page(1, 5, Order::Desc))
        .await
        .expect("desc page");
    assert_eq!(ids(&desc.items), [b, a]);
    assert_eq!(desc.total, 3);
    assert_invalid(
        repo.list(None, &S, &UserFilter {}, &page(0, 0, Order::Asc))
            .await,
        "users",
        "limit",
        RULE_LIMIT,
    );

    // Specific reads.
    let found = repo
        .find_by_idp_subject(None, &IdpSubject::new("sub-c").expect("valid"))
        .await
        .expect("find")
        .expect("c found");
    assert_eq!(found.id, c);
    assert!(
        repo.find_by_idp_subject(None, &IdpSubject::new("SUB-C").expect("valid"))
            .await
            .expect("find")
            .is_none(),
        "the subject is an exact, case-sensitive key"
    );
    assert_eq!(
        repo.list_photo_keys(None).await.expect("photo keys"),
        [PhotoKey::new([7; 16])]
    );

    // Duplicate subject.
    assert_unique(
        repo.create(None, &S, &new_user("sub-b", None, None, false))
            .await,
        "uq_users_idp_subject",
    );
}

#[tokio::test]
async fn transactions_and_locking_reads() {
    let env = Env::central().await;
    let repo = UserRepository::new(env.pool.clone());
    let admin = repo
        .create(None, &S, &new_user("admin", None, None, true))
        .await
        .expect("create");

    // Some(tx): visible inside the transaction only, gone after rollback.
    let mut tx = env.begin().await;
    let inner = repo
        .create(Some(&mut tx), &S, &new_user("inner", None, None, true))
        .await
        .expect("create in tx");
    assert!(
        repo.exists(Some(&mut tx), &S, &inner)
            .await
            .expect("exists")
    );
    assert!(!repo.exists(None, &S, &inner).await.expect("exists outside"));
    let locked = repo
        .lock_admins(&mut tx, LockMode::Exclusive)
        .await
        .expect("lock admins");
    assert_eq!(ids(&locked), [admin, inner]);
    assert_eq!(
        repo.get_locked(&mut tx, &S, &admin, LockMode::Shared)
            .await
            .expect("get locked")
            .map(|u| u.id),
        Some(admin)
    );
    assert_eq!(
        ids(&repo
            .list_locked(&mut tx, &S, &UserFilter {}, LockMode::Exclusive)
            .await
            .expect("list locked")),
        [admin, inner]
    );
    let page = repo
        .list(Some(&mut tx), &S, &UserFilter {}, &page(0, 10, Order::Asc))
        .await
        .expect("list in tx");
    assert_eq!(ids(&page.items), [admin, inner]);
    env.rollback(tx).await;
    assert!(!repo.exists(None, &S, &inner).await.expect("exists"));

    // Shared lock of the administrators; committed creation is visible.
    let mut tx = env.begin().await;
    assert_eq!(
        ids(&repo
            .lock_admins(&mut tx, LockMode::Shared)
            .await
            .expect("lock admins")),
        [admin]
    );
    env.commit(tx).await;
}

#[tokio::test]
async fn column_rules_are_checked_before_any_statement() {
    let env = Env::central().await;
    let repo = UserRepository::new(env.pool.clone());
    let id = repo
        .create(None, &S, &new_user("sub", None, None, false))
        .await
        .expect("create");
    let user = |name: &str, email: &str| {
        User::restore(
            id,
            IdpSubject::new("sub").expect("valid"),
            Some(name.to_owned()),
            Some(email.to_owned()),
            None,
            None,
            false,
            false,
        )
    };

    // Boundary: 64 characters (multi-byte) fit `VARCHAR(64)`.
    let max = "é".repeat(64);
    assert!(
        repo.update(None, &S, &user(&max, &max))
            .await
            .expect("64 chars")
    );
    let stored = repo.get(None, &S, &id).await.expect("get").expect("exists");
    assert_eq!(stored.name(), Some(max.as_str()));

    // Invalid: 65 characters.
    let long = "a".repeat(65);
    assert_invalid(
        repo.update(None, &S, &user(&long, "e")).await,
        "users",
        "name",
        RULE_MAX_LENGTH,
    );
    assert_invalid(
        repo.update(None, &S, &user("n", &long)).await,
        "users",
        "email",
        RULE_MAX_LENGTH,
    );

    // No statement is issued: on a closed pool the refusal is the same, while a valid call
    // fails on the pool.
    let closed = UserRepository::new(env.closed_pool().await);
    assert_invalid(
        closed.update(None, &S, &user(&long, "e")).await,
        "users",
        "name",
        RULE_MAX_LENGTH,
    );
    assert_invalid(
        closed
            .search_by_display_name(None, &search_of("ab", 0))
            .await,
        "users",
        "limit",
        RULE_LIMIT,
    );
    assert_invalid(
        closed
            .list(None, &S, &UserFilter {}, &page(0, 0, Order::Asc))
            .await,
        "users",
        "limit",
        RULE_LIMIT,
    );
    assert_other(closed.update(None, &S, &user("n", "e")).await);
}

/// The search the business layer makes: active users only, a nameless one ordered as `User #<id>`.
fn search_of(term: &str, limit: u16) -> UserSearch<'_> {
    UserSearch {
        term,
        active_only: true,
        nameless_prefix: "User #",
        limit,
    }
}

/// A user found, with `name` and without a `displayname`.
fn named(id: UserId, name: Option<&str>) -> UserFound {
    UserFound {
        id,
        name: name.map(str::to_owned),
        displayname: None,
    }
}

/// Creates an active user with `name` and `displayname`.
async fn searchable(
    repo: &UserRepository,
    subject: &str,
    name: Option<&str>,
    displayname: Option<&str>,
    email: Option<&str>,
) -> UserId {
    let id = repo
        .create(None, &S, &new_user(subject, name, email, false))
        .await
        .expect("create");
    if let Some(display) = displayname {
        let mut user = repo.get(None, &S, &id).await.expect("get").expect("exists");
        user.displayname = Some(Name200::new(display).expect("valid"));
        assert!(repo.update(None, &S, &user).await.expect("update"));
    }
    id
}

#[tokio::test]
async fn user_search_follows_web_api_user_search() {
    let env = Env::central().await;
    let repo = UserRepository::new(env.pool.clone());

    let versao = searchable(&repo, "s1", Some("Versão"), None, None).await;
    let ana = searchable(&repo, "s2", Some("ANA SILVA"), None, None).await;
    let a_b = searchable(&repo, "s3", Some("a_b"), None, None).await;
    let axb = searchable(&repo, "s4", Some("axb"), None, None).await;
    let jose = searchable(&repo, "s5", Some("jr"), Some("José Ribeiro"), None).await;
    let wide = searchable(&repo, "s6", Some("Ｊｏｓé"), None, None).await;
    let strasse = searchable(&repo, "s7", None, Some("Straße"), None).await;
    let percent = searchable(&repo, "s8", Some("100% Pedro"), None, None).await;
    let bang = searchable(&repo, "s9", Some("Rui!Sousa"), None, None).await;
    let mail_only = searchable(&repo, "s10", None, None, Some("ghost@corp.pt")).await;
    let gone = searchable(&repo, "s11", Some("Versão Antiga"), None, None).await;
    let mut deactivated = repo
        .get(None, &S, &gone)
        .await
        .expect("get")
        .expect("exists");
    deactivated.deactivate().expect("deactivate");
    assert!(repo.update(None, &S, &deactivated).await.expect("update"));

    let search = |term: &'static str| {
        let repo = repo.clone();
        async move {
            repo.search_by_display_name(None, &search_of(term, 20))
                .await
                .expect("search")
                .into_iter()
                .map(|found| found.id)
                .collect::<Vec<_>>()
        }
    };

    // The [S58] cases.
    assert_eq!(
        search("versao").await,
        [versao],
        "accents ignored, deactivated absent"
    );
    assert_eq!(search("ana s").await, [ana], "case ignored");
    assert_eq!(search("_").await, [a_b], "`_` is a literal, not a wildcard");
    assert!(!search("_").await.contains(&axb));
    // "Ｊｏｓé" sorts before "José Ribeiro" (PAD SPACE: the shorter value is padded).
    assert_eq!(
        search("jose").await,
        [wide, jose],
        "accents and full width ignored"
    );
    assert_eq!(search("ribe").await, [jose]);
    assert_eq!(search("strasse").await, Vec::<UserId>::new(), "ß is not ss");
    assert_eq!(search("ße").await, [strasse]);
    assert_eq!(search("%").await, [percent], "`%` is a literal");
    assert_eq!(search("!").await, [bang], "`!` is a literal");
    assert_eq!(search("CORP").await, [mail_only], "email is searched");

    // Who may be found and how a nameless user is ordered are the caller's.
    let everyone = repo
        .search_by_display_name(
            None,
            &UserSearch {
                active_only: false,
                ..search_of("versao", 20)
            },
        )
        .await
        .expect("search");
    assert_eq!(everyone.len(), 2, "the deactivated user too: {everyone:?}");

    // Both names as stored: the business layer chooses the one to display (FR-IDN-021).
    let found = |id, name: Option<&str>, displayname: Option<&str>| UserFound {
        id,
        name: name.map(str::to_owned),
        displayname: displayname.map(str::to_owned),
    };
    let rows = repo
        .search_by_display_name(None, &search_of("jose", 20))
        .await
        .expect("search");
    assert_eq!(
        rows,
        [
            found(wide, Some("Ｊｏｓé"), None),
            found(jose, Some("jr"), Some("José Ribeiro"))
        ]
    );
    assert_eq!(
        repo.search_by_display_name(None, &search_of("ghost", 20))
            .await
            .expect("search"),
        [found(mail_only, None, None)]
    );
}

#[tokio::test]
async fn user_search_orders_by_display_then_id_and_honours_the_limit() {
    let env = Env::central().await;
    let repo = UserRepository::new(env.pool.clone());

    // Ties on the name to display are broken by ascending id; the order ignores case and
    // accents; a user with no name to display sorts as `User #<id>` (FR-ACC-020, FR-IDN-030).
    let zeta = searchable(&repo, "o1", Some("Zeta Team"), None, None).await;
    let beta2 = searchable(&repo, "o2", Some("beta team"), None, None).await;
    let alpha = searchable(&repo, "o3", Some("x"), Some("Álpha Team"), None).await;
    let beta1 = searchable(&repo, "o4", Some("Beta Team"), None, None).await;
    let nameless = searchable(&repo, "o5", None, None, Some("team@x.pt")).await;
    let ordered: Vec<UserId> = repo
        .search_by_display_name(None, &search_of("team", 21))
        .await
        .expect("search")
        .into_iter()
        .map(|found| found.id)
        .collect();
    assert_eq!(ordered, [alpha, beta2, beta1, nameless, zeta]);
    let first = repo
        .search_by_display_name(
            None,
            &UserSearch {
                nameless_prefix: "A nameless user ",
                ..search_of("team", 1)
            },
        )
        .await
        .expect("search");
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].id, nameless, "ordered by the text given");

    // The caller's limit: 25 matches, LIMIT 21 gives 21 rows (business keeps 20 + `more`).
    for i in 0..20 {
        searchable(
            &repo,
            &format!("m{i}"),
            Some(&format!("member team {i:02}")),
            None,
            None,
        )
        .await;
    }
    let limited = repo
        .search_by_display_name(None, &search_of("team", 21))
        .await
        .expect("search");
    assert_eq!(limited.len(), 21);
    assert_eq!(
        repo.search_by_display_name(None, &search_of("team", 1))
            .await
            .expect("search")
            .len(),
        1
    );
    assert_invalid(
        repo.search_by_display_name(None, &search_of("team", 0))
            .await,
        "users",
        "limit",
        RULE_LIMIT,
    );
}

/// A user with neither `displayname` nor `name` sorts as `User #<id>`, ties with a user named
/// `user #<that id>` by ascending id, and is returned with no name to display (FR-ACC-020
/// acceptance criterion, FR-IDN-030, FR-IDN-031; web-api.md User search, [S89]).
#[tokio::test]
async fn user_search_orders_a_nameless_user_as_user_hash_id() {
    let env = Env::central().await;
    let repo = UserRepository::new(env.pool.clone());

    let zita = searchable(&repo, "n1", Some("Zita"), None, Some("zita@s89.pt")).await;
    let vasco = searchable(&repo, "n2", Some("Vasco"), None, Some("vasco@s89.pt")).await;
    let nameless = searchable(&repo, "n3", None, None, Some("ghost@s89.pt")).await;
    let homonym_name = format!("user #{}", nameless.get());
    let homonym = searchable(
        &repo,
        "n4",
        Some(&homonym_name),
        None,
        Some("homonym@s89.pt"),
    )
    .await;
    assert!(
        homonym > nameless,
        "the homonym is created after the nameless user"
    );

    let rows = repo
        .search_by_display_name(None, &search_of("s89", 21))
        .await
        .expect("search");
    assert_eq!(
        rows,
        [
            named(nameless, None),
            named(homonym, Some(&homonym_name)),
            named(vasco, Some("Vasco")),
            named(zita, Some("Zita")),
        ],
        "nameless before the tie of the same text, ties by id, display stays None"
    );
}

fn ids(users: &[User]) -> Vec<UserId> {
    users.iter().map(|u| u.id).collect()
}

/// Ids above 255, up to the `MEDIUMINT UNSIGNED` maximum, round-trip through every read
/// (regression test of the FINDING of task #45).
#[tokio::test]
async fn mediumint_ids_above_255_round_trip() {
    let env = Env::central().await;
    let repo = UserRepository::new(env.pool.clone());
    support_repo::set_auto_increment(&env, "planner", "users", support_repo::MEDIUMINT_MAX - 1)
        .await;
    let a = repo
        .create(None, &S, &new_user("big-a", Some("Big A"), None, true))
        .await
        .expect("create");
    let b = repo
        .create(None, &S, &new_user("big-b", Some("Big B"), None, true))
        .await
        .expect("create");
    assert_eq!(
        (a.get(), b.get()),
        (support_repo::MEDIUMINT_MAX - 1, support_repo::MEDIUMINT_MAX)
    );
    let got = repo.get(None, &S, &b).await.expect("get").expect("exists");
    assert_eq!(got.id, b);
    assert!(repo.update(None, &S, &got).await.expect("update"));
    let page = repo
        .list(None, &S, &UserFilter {}, &page(1, 5, Order::Asc))
        .await
        .expect("list");
    assert_eq!(ids(&page.items), [b]);
    assert_eq!(
        repo.find_by_idp_subject(None, &IdpSubject::new("big-a").expect("valid"))
            .await
            .expect("find")
            .map(|u| u.id),
        Some(a)
    );
    let mut tx = env.begin().await;
    assert_eq!(
        ids(&repo
            .lock_admins(&mut tx, LockMode::Shared)
            .await
            .expect("lock admins")),
        [a, b]
    );
    assert_eq!(
        repo.get_locked(&mut tx, &S, &a, LockMode::Exclusive)
            .await
            .expect("get locked")
            .map(|u| u.id),
        Some(a)
    );
    env.rollback(tx).await;
    assert_eq!(
        repo.search_by_display_name(None, &search_of("big", 5))
            .await
            .expect("search"),
        [named(a, Some("Big A")), named(b, Some("Big B"))]
    );
}

/// The users that one answer names, in one statement: each once, in ascending id, the unknown ones
/// left out, and no statement for nobody.
#[tokio::test]
async fn list_by_ids_reads_each_user_once() {
    let env = Env::central().await;
    let repo = UserRepository::new(env.pool.clone());
    let mut users = Vec::new();
    for n in 0..60 {
        let new = new_user(
            &format!("many-{n}"),
            Some(&format!("User {n}")),
            None,
            false,
        );
        users.push(repo.create(None, &S, &new).await.expect("create"));
    }
    let unknown = UserId::new(support_repo::MEDIUMINT_MAX).expect("id");
    let wanted: Vec<UserId> = users
        .iter()
        .rev()
        .chain([&unknown, &users[0]])
        .copied()
        .collect();
    let found = repo.list_by_ids(None, &wanted).await.expect("read");
    assert_eq!(found.iter().map(|u| u.id).collect::<Vec<_>>(), users);
    assert_eq!(
        Some(&found[7]),
        repo.get(None, &S, &users[7]).await.expect("get").as_ref()
    );
    let closed = UserRepository::new(env.closed_pool().await);
    assert_eq!(closed.list_by_ids(None, &[]).await.expect("nobody"), []);
}

/// BR-IDN-002, FR-IDN-035, BR-AUD-003: the users by name to display as MariaDB compares it, both
/// ways and in pages, filtered by state, by text in the name or in the `email` and by id; the
/// counts by state; and the ids of the users found by the name alone, for the audit logs.
#[tokio::test]
async fn br_idn_002_users_are_listed_filtered_and_counted() {
    const PREFIX: &str = "User #";
    let env = Env::central().await;
    let repo = UserRepository::new(env.pool.clone());
    let mut ids = Vec::new();
    for (at, name, display, email, deactivated) in [
        (0, Some("bruno"), None, Some("b@example.com"), false),
        (1, Some("Maria"), Some("José Ribeiro"), None, true),
        (2, None, None, Some("jose@example.com"), false),
        (3, Some("Ána"), None, None, false),
        (4, Some("ana"), None, None, true),
        (5, Some("50%_x"), None, None, false),
    ] {
        let new = new_user(&format!("u{at}"), name, email, false);
        let id = repo.create(None, &S, &new).await.expect("create");
        let mut row = repo.get(None, &S, &id).await.expect("get").expect("exists");
        row.displayname = display.map(|text| Name200::new(text).expect("valid"));
        if deactivated {
            row.deactivate().expect("deactivate");
        }
        if display.is_some() || deactivated {
            assert!(repo.update(None, &S, &row).await.expect("update"));
        }
        ids.push(id);
    }
    let text = |text: &str| Some(NameSearch::Name(text.to_owned()));
    let (active, deactivated) = (Some(UserState::Active), Some(UserState::Deactivated));
    // 50%_x; Ána and ana by id; bruno; José Ribeiro; User #<id>.
    for (state, search, found, counts) in [
        (None, None, &[5, 3, 4, 0, 1, 2][..], (4, 2)),
        (active, None, &[5, 3, 0, 2], (4, 0)),
        (deactivated, None, &[4, 1], (0, 2)),
        // The name shown and the `email`, letter case and accents ignored.
        (None, text("JOSE"), &[1, 2], (1, 1)),
        (deactivated, text("jose"), &[1], (0, 1)),
        (None, text("ANA"), &[3, 4], (1, 1)),
        // The name behind the `displayname` is not shown.
        (None, text("maria"), &[], (0, 0)),
        (None, text("%"), &[5], (1, 0)),
        (None, text("_"), &[5], (1, 0)),
        (None, Some(NameSearch::Id(ids[4])), &[4], (0, 1)),
        (active, Some(NameSearch::Id(ids[4])), &[], (0, 0)),
        (None, Some(NameSearch::Nothing), &[], (0, 0)),
    ] {
        let filter = UserListFilter { state, search };
        let mut expected: Vec<UserId> = found.iter().map(|at| ids[*at]).collect();
        for order in [Order::Asc, Order::Desc] {
            let mut seen = Vec::new();
            for offset in [0, 4, 8] {
                let part = repo
                    .list_by_display_name(None, &filter, PREFIX, &page(offset, 4, order))
                    .await
                    .expect("page");
                assert_eq!(part.total as usize, expected.len(), "{filter:?}");
                seen.extend(part.items.iter().map(|user| user.id));
            }
            assert_eq!(seen, expected, "{filter:?} {order:?}");
            expected.reverse();
        }
        let (active, deactivated) = counts;
        assert_eq!(
            repo.count_by_state(None, &filter).await.expect("counts"),
            UserCounts {
                active,
                deactivated
            },
            "{filter:?}"
        );
    }
    for (text, found) in [
        ("JOSE", &[1][..]),
        ("an", &[3, 4]),
        ("example", &[]),
        ("maria", &[]),
        ("User", &[]),
        ("%", &[5]),
    ] {
        let mut named = repo.ids_by_display_name(None, text).await.expect("ids");
        named.sort_unstable();
        let expected: Vec<UserId> = found.iter().map(|at| ids[*at]).collect();
        assert_eq!(named, expected, "{text}");
    }
    assert_invalid(
        repo.list_by_display_name(
            None,
            &UserListFilter::default(),
            PREFIX,
            &page(0, 0, Order::Asc),
        )
        .await,
        "users",
        "limit",
        RULE_LIMIT,
    );
}
