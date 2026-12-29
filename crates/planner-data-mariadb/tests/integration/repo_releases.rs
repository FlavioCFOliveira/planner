//! `ReleaseRepository` on the real storage (task #45; DA3, T2, LA16, LA19).

#![allow(
    clippy::too_many_lines,
    reason = "each test is one storage scenario, read top to bottom"
)]

use crate::support_repo;

use planner_data::capabilities::{
    ICreateRepository, IDeleteRepository, IReadRepository, IUpdateRepository,
};
use planner_data::error::ForeignKeyKind;
use planner_data::page::{LockMode, Order, PageRequest};
use planner_data::query::NameSearch;
use planner_data::repositories::{IReleaseRepository, ReleaseCounts, ReleaseFilter};
use planner_data_mariadb::repositories::project::ReleaseRepository;
use planner_data_mariadb::validation::{RULE_DATE_RANGE, RULE_LIMIT};
use planner_domain::entities::{NewRelease, Release};
use planner_domain::enums::{ReleaseState, WorkItemKind};
use planner_domain::ids::ReleaseId;
use planner_domain::time::UtcDate;
use planner_domain::values::{LongText, Name200};
use support_repo::{
    Env, assert_fk, assert_invalid, assert_other, assert_unique, create_work_item_with, date,
    new_work_item,
};

fn new_release(name: &str, plandt: Option<UtcDate>) -> NewRelease {
    NewRelease::new(
        Name200::new(name).expect("valid"),
        Some(LongText::new("notes").expect("valid")),
        plandt,
    )
}

fn ids(releases: &[Release]) -> Vec<ReleaseId> {
    releases.iter().map(|r| r.id).collect()
}

fn page(offset: u64, limit: u16, order: Order) -> PageRequest {
    PageRequest {
        offset,
        limit,
        order,
    }
}

#[tokio::test]
async fn read_create_update_delete_and_list_all() {
    let (env, p) = Env::project().await;
    let repo = ReleaseRepository::new(env.pool.clone());

    let r1 = repo
        .create(None, &p, &new_release("1.0", Some(date(2026, 12, 24))))
        .await
        .expect("create");
    let r2 = repo
        .create(None, &p, &new_release("2.0", None))
        .await
        .expect("create");
    let r3 = repo
        .create(None, &p, &new_release("3.0", None))
        .await
        .expect("create");

    let got = repo.get(None, &p, &r1).await.expect("get").expect("exists");
    assert_eq!(got.name().as_str(), "1.0");
    assert_eq!(got.desc().map(LongText::as_str), Some("notes"));
    assert_eq!(got.plandt(), Some(date(2026, 12, 24)));
    assert_eq!(got.releaseddt(), None);
    assert!(
        repo.get(None, &p, &ReleaseId::new(999))
            .await
            .expect("get")
            .is_none()
    );
    assert!(repo.exists(None, &p, &r2).await.expect("exists"));
    assert!(
        !repo
            .exists(None, &p, &ReleaseId::new(999))
            .await
            .expect("exists")
    );
    assert_unique(
        repo.create(None, &p, &new_release("1.0", None)).await,
        "uq_releases_name",
    );

    // Update through the domain methods.
    let mut released = got.clone();
    released.set_desc(None).expect("desc");
    released.release(date(2026, 12, 20)).expect("release");
    assert!(repo.update(None, &p, &released).await.expect("update"));
    assert!(
        repo.update(None, &p, &released)
            .await
            .expect("unchanged update")
    );
    assert_eq!(
        repo.get(None, &p, &r1).await.expect("get").as_ref(),
        Some(&released)
    );
    let ghost = Release::restore(
        ReleaseId::new(999),
        Name200::new("ghost").expect("valid"),
        None,
        None,
        None,
    );
    assert!(!repo.update(None, &p, &ghost).await.expect("update missing"));

    // list_all and pages.
    assert_eq!(
        ids(&repo
            .list_all(None, &p, &ReleaseFilter::default())
            .await
            .expect("all")),
        [r1, r2, r3]
    );
    let first = repo
        .list(
            None,
            &p,
            &ReleaseFilter::default(),
            &page(0, 2, Order::Desc),
        )
        .await
        .expect("page");
    assert_eq!((ids(&first.items), first.total), (vec![r3, r2], 3));
    let rest = repo
        .list(
            None,
            &p,
            &ReleaseFilter::default(),
            &page(2, 2, Order::Desc),
        )
        .await
        .expect("page");
    assert_eq!((ids(&rest.items), rest.total), (vec![r1], 3));
    assert_invalid(
        repo.list(None, &p, &ReleaseFilter::default(), &page(0, 0, Order::Asc))
            .await,
        "releases",
        "limit",
        RULE_LIMIT,
    );

    // Delete: still referenced by a Work Item (fk_work_items_release).
    create_work_item_with(
        &env,
        &p,
        &new_work_item(WorkItemKind::Epic, "e", None, None, Some(r3)),
    )
    .await;
    assert_fk(
        repo.delete(None, &p, &r3).await,
        "fk_work_items_release",
        ForeignKeyKind::Referenced,
    );
    assert!(repo.delete(None, &p, &r2).await.expect("delete"));
    assert!(!repo.delete(None, &p, &r2).await.expect("delete again"));
}

#[tokio::test]
async fn transactions_locking_reads_and_column_rules() {
    let (env, p) = Env::project().await;
    let repo = ReleaseRepository::new(env.pool.clone());
    let closed = ReleaseRepository::new(env.closed_pool().await);
    let r1 = repo
        .create(None, &p, &new_release("1.0", None))
        .await
        .expect("create");

    let mut tx = env.begin().await;
    let r2 = repo
        .create(Some(&mut tx), &p, &new_release("2.0", None))
        .await
        .expect("create in tx");
    assert!(
        repo.get_locked(&mut tx, &p, &r2, LockMode::Exclusive)
            .await
            .expect("lock")
            .is_some()
    );
    assert_eq!(
        ids(&repo
            .list_locked(&mut tx, &p, &ReleaseFilter::default(), LockMode::Shared)
            .await
            .expect("list locked")),
        [r1, r2]
    );
    assert_eq!(
        ids(&repo
            .list_all(Some(&mut tx), &p, &ReleaseFilter::default())
            .await
            .expect("all")),
        [r1, r2]
    );
    env.rollback(tx).await;
    assert_eq!(
        ids(&repo
            .list_all(None, &p, &ReleaseFilter::default())
            .await
            .expect("all")),
        [r1]
    );

    // DATE range: boundaries accepted, year 999 refused before any statement.
    repo.create(None, &p, &new_release("low", Some(date(1000, 1, 1))))
        .await
        .expect("lower bound");
    repo.create(None, &p, &new_release("high", Some(date(9999, 12, 31))))
        .await
        .expect("upper bound");
    let early = new_release("early", Some(date(999, 12, 31)));
    let mut late = repo.get(None, &p, &r1).await.expect("get").expect("exists");
    late.release(date(999, 1, 1))
        .expect("domain accepts any date");
    for r in [&repo, &closed] {
        assert_invalid(
            r.create(None, &p, &early).await,
            "releases",
            "plandt",
            RULE_DATE_RANGE,
        );
        assert_invalid(
            r.update(None, &p, &late).await,
            "releases",
            "releaseddt",
            RULE_DATE_RANGE,
        );
    }
    assert_other(closed.get(None, &p, &r1).await);
}

/// The free text `text`, over the names.
fn named(text: &str) -> ReleaseFilter {
    ReleaseFilter {
        search: Some(NameSearch::Name(text.to_owned())),
        ..ReleaseFilter::default()
    }
}

/// BR-REL-003: the state and the free text, alone and together, on every read of the list; letter
/// case is ignored, accents are not, although the names are unique without them; `%`, `_` and `!`
/// are plain text; the counts by state follow the same filter.
#[tokio::test]
async fn the_filter_selects_pages_and_counts() {
    let (env, p) = Env::project().await;
    let repo = ReleaseRepository::new(env.pool.clone());
    assert_eq!(
        repo.count_by_state(None, &p, &ReleaseFilter::default())
            .await
            .expect("empty"),
        ReleaseCounts::default()
    );
    let mut all = Vec::new();
    for name in ["Versão 1", "Alpha 50%", "alpha_2", "Beta!"] {
        let new = new_release(name, None);
        all.push(repo.create(None, &p, &new).await.expect("create"));
    }
    let [versao, percent, underscore, beta] = all[..] else {
        panic!("four rows")
    };
    let mut released = repo
        .get(None, &p, &percent)
        .await
        .expect("get")
        .expect("exists");
    released.release(date(2026, 12, 20)).expect("release");
    assert!(repo.update(None, &p, &released).await.expect("update"));
    let in_state = |state| ReleaseFilter {
        state: Some(state),
        ..ReleaseFilter::default()
    };
    let by = |search| ReleaseFilter {
        search: Some(search),
        ..ReleaseFilter::default()
    };
    for (filter, expected, counts) in [
        (ReleaseFilter::default(), all.clone(), (3, 1)),
        (
            in_state(ReleaseState::Unreleased),
            vec![versao, underscore, beta],
            (3, 0),
        ),
        (in_state(ReleaseState::Released), vec![percent], (0, 1)),
        (named("VERSÃO"), vec![versao], (1, 0)),
        (named("versao"), vec![], (0, 0)),
        (named("ALPHA"), vec![percent, underscore], (1, 1)),
        (named("%"), vec![percent], (0, 1)),
        (named("_"), vec![underscore], (1, 0)),
        (named("!"), vec![beta], (1, 0)),
        (by(NameSearch::Id(beta)), vec![beta], (1, 0)),
        (by(NameSearch::Id(ReleaseId::new(999))), vec![], (0, 0)),
        (by(NameSearch::Nothing), vec![], (0, 0)),
        (
            ReleaseFilter {
                state: Some(ReleaseState::Released),
                ..named("alpha")
            },
            vec![percent],
            (0, 1),
        ),
    ] {
        assert_eq!(
            ids(&repo.list_all(None, &p, &filter).await.expect("all")),
            expected,
            "{filter:?}"
        );
        let total = u32::try_from(expected.len()).expect("small");
        let first = repo
            .list(None, &p, &filter, &page(0, 1, Order::Asc))
            .await
            .expect("first page");
        assert_eq!(
            (ids(&first.items), first.total),
            (expected.iter().copied().take(1).collect(), total),
            "{filter:?}"
        );
        let newest = repo
            .list(None, &p, &filter, &page(0, 50, Order::Desc))
            .await
            .expect("newest first");
        assert_eq!(
            (ids(&newest.items), newest.total),
            (expected.iter().copied().rev().collect(), total),
            "{filter:?}"
        );
        let mut tx = env.begin().await;
        assert_eq!(
            ids(&repo
                .list_locked(&mut tx, &p, &filter, LockMode::Shared)
                .await
                .expect("locked")),
            expected,
            "{filter:?}"
        );
        assert_eq!(
            repo.count_by_state(Some(&mut tx), &p, &filter)
                .await
                .expect("counts"),
            ReleaseCounts {
                unreleased: counts.0,
                released: counts.1,
            },
            "{filter:?}"
        );
        env.rollback(tx).await;
    }
}
