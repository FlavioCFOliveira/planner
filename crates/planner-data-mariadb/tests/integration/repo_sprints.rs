//! `SprintRepository` on the real storage (task #45; DA3, T2, LA16, LA19; FR-SPR-008).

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
use planner_data::repositories::{ISprintRepository, SprintCounts, SprintFilter};
use planner_data_mariadb::repositories::project::SprintRepository;
use planner_data_mariadb::validation::{RULE_DATE_RANGE, RULE_LIMIT};
use planner_domain::entities::{NewSprint, Sprint};
use planner_domain::enums::{SprintState, WorkItemKind};
use planner_domain::ids::SprintId;
use planner_domain::time::UtcDate;
use planner_domain::values::{LongText, Name200};
use support_repo::{
    Env, assert_fk, assert_invalid, assert_other, assert_unique, create_work_item_with, date,
    new_work_item,
};

fn new_sprint(name: &str, start: UtcDate, end: UtcDate) -> NewSprint {
    NewSprint::new(
        Name200::new(name).expect("valid"),
        Some(LongText::new("goal").expect("valid")),
        start,
        end,
    )
    .expect("valid sprint")
}

fn ids(sprints: &[Sprint]) -> Vec<SprintId> {
    sprints.iter().map(|s| s.id).collect()
}

fn page(offset: u64, limit: u16, order: Order) -> PageRequest {
    PageRequest {
        offset,
        limit,
        order,
    }
}

#[tokio::test]
async fn read_create_update_delete_and_specific_methods() {
    let (env, p) = Env::project().await;
    let repo = SprintRepository::new(env.pool.clone());
    let (d1, d2) = (date(2026, 12, 1), date(2026, 12, 14));

    let s1 = repo
        .create(None, &p, &new_sprint("Sprint 1", d1, d2))
        .await
        .expect("create");
    // Boundary: one-day Sprint (enddt = startdt).
    let s2 = repo
        .create(None, &p, &new_sprint("Sprint 2", d2, d2))
        .await
        .expect("create");
    let s3 = repo
        .create(None, &p, &new_sprint("Sprint 3", d1, d2))
        .await
        .expect("create");

    let got = repo.get(None, &p, &s1).await.expect("get").expect("exists");
    assert_eq!(got.name().as_str(), "Sprint 1");
    assert_eq!(got.goal().map(LongText::as_str), Some("goal"));
    assert_eq!((got.startdt(), got.enddt()), (d1, d2));
    assert_eq!(got.state(), SprintState::Planned);
    assert!(
        repo.get(None, &p, &SprintId::new(999))
            .await
            .expect("get")
            .is_none()
    );
    assert!(repo.exists(None, &p, &s2).await.expect("exists"));
    assert!(
        !repo
            .exists(None, &p, &SprintId::new(999))
            .await
            .expect("exists")
    );

    // Names are unique ignoring case and accents (utf8mb4_uca1400_nopad_ai_ci).
    assert_unique(
        repo.create(None, &p, &new_sprint("SPRÌNT 1", d1, d2)).await,
        "uq_sprints_name",
    );

    // No active Sprint, then one; a second active Sprint is refused by uq_sprints_one_active.
    assert!(repo.get_active(None, &p).await.expect("active").is_none());
    let mut active = got.clone();
    active.activate().expect("activate");
    active
        .set_goal(Some(LongText::new("new goal").expect("valid")))
        .expect("goal");
    assert!(repo.update(None, &p, &active).await.expect("update"));
    assert!(
        repo.update(None, &p, &active)
            .await
            .expect("unchanged update")
    );
    assert_eq!(
        repo.get_active(None, &p).await.expect("active").as_ref(),
        Some(&active)
    );
    let mut second = repo.get(None, &p, &s2).await.expect("get").expect("exists");
    second.activate().expect("activate");
    assert_unique(
        repo.update(None, &p, &second).await,
        "uq_sprints_one_active",
    );
    let ghost = Sprint::restore(
        SprintId::new(999),
        Name200::new("ghost").expect("valid"),
        None,
        d1,
        d2,
        SprintState::Planned,
    );
    assert!(!repo.update(None, &p, &ghost).await.expect("update missing"));

    // list_all and pages.
    assert_eq!(
        ids(&repo
            .list_all(None, &p, &SprintFilter::default())
            .await
            .expect("all")),
        [s1, s2, s3]
    );
    let first = repo
        .list(None, &p, &SprintFilter::default(), &page(0, 2, Order::Asc))
        .await
        .expect("page");
    assert_eq!((ids(&first.items), first.total), (vec![s1, s2], 3));
    let desc = repo
        .list(None, &p, &SprintFilter::default(), &page(1, 2, Order::Desc))
        .await
        .expect("page");
    assert_eq!((ids(&desc.items), desc.total), (vec![s2, s1], 3));
    assert_invalid(
        repo.list(None, &p, &SprintFilter::default(), &page(0, 0, Order::Asc))
            .await,
        "sprints",
        "limit",
        RULE_LIMIT,
    );

    // Delete: a Sprint with Work Items is still referenced (fk_work_items_sprint).
    create_work_item_with(
        &env,
        &p,
        &new_work_item(WorkItemKind::Task, "t", None, Some(s3), None),
    )
    .await;
    assert_fk(
        repo.delete(None, &p, &s3).await,
        "fk_work_items_sprint",
        ForeignKeyKind::Referenced,
    );
    assert!(repo.delete(None, &p, &s2).await.expect("delete"));
    assert!(!repo.delete(None, &p, &s2).await.expect("delete again"));
}

#[tokio::test]
async fn transactions_locking_reads_and_column_rules() {
    let (env, p) = Env::project().await;
    let repo = SprintRepository::new(env.pool.clone());
    let closed = SprintRepository::new(env.closed_pool().await);
    let s1 = repo
        .create(
            None,
            &p,
            &new_sprint("S1", date(2026, 1, 1), date(2026, 1, 2)),
        )
        .await
        .expect("create");

    let mut tx = env.begin().await;
    let s2 = repo
        .create(
            Some(&mut tx),
            &p,
            &new_sprint("S2", date(2026, 1, 1), date(2026, 1, 2)),
        )
        .await
        .expect("create in tx");
    assert!(
        repo.get_locked(&mut tx, &p, &s1, LockMode::Exclusive)
            .await
            .expect("lock")
            .is_some()
    );
    assert_eq!(
        ids(&repo
            .list_locked(&mut tx, &p, &SprintFilter::default(), LockMode::Shared)
            .await
            .expect("list locked")),
        [s1, s2]
    );
    assert_eq!(
        ids(&repo
            .list_all(Some(&mut tx), &p, &SprintFilter::default())
            .await
            .expect("all")),
        [s1, s2]
    );
    assert!(
        repo.get_active(Some(&mut tx), &p)
            .await
            .expect("active")
            .is_none()
    );
    env.rollback(tx).await;
    assert_eq!(
        ids(&repo
            .list_all(None, &p, &SprintFilter::default())
            .await
            .expect("all")),
        [s1]
    );

    // DATE range boundaries.
    let wide = new_sprint("Wide", date(1000, 1, 1), date(9999, 12, 31));
    let w = repo
        .create(None, &p, &wide)
        .await
        .expect("date range bounds");
    let stored = repo.get(None, &p, &w).await.expect("get").expect("exists");
    assert_eq!(
        (stored.startdt(), stored.enddt()),
        (date(1000, 1, 1), date(9999, 12, 31))
    );

    // Invalid: year 999 and enddt < startdt (row rule ck_sprints_dates).
    let early = new_sprint("Early", date(999, 12, 31), date(2026, 1, 1));
    let backwards = Sprint::restore(
        s1,
        Name200::new("S1").expect("valid"),
        None,
        date(2026, 1, 2),
        date(2026, 1, 1),
        SprintState::Planned,
    );
    for r in [&repo, &closed] {
        assert_invalid(
            r.create(None, &p, &early).await,
            "sprints",
            "startdt",
            RULE_DATE_RANGE,
        );
        assert_invalid(
            r.update(None, &p, &backwards).await,
            "sprints",
            "enddt",
            "ck_sprints_dates",
        );
    }
    assert_other(closed.get(None, &p, &s1).await);
}

/// The free text `text`, over the names.
fn named(text: &str) -> SprintFilter {
    SprintFilter {
        search: Some(NameSearch::Name(text.to_owned())),
        ..SprintFilter::default()
    }
}

/// BR-SPR-004: the state and the free text, alone and together, on every read of the list; letter
/// case is ignored, accents are not, although the names are unique without them; `%`, `_` and `!`
/// are plain text; the counts by state follow the same filter.
#[tokio::test]
async fn the_filter_selects_pages_and_counts() {
    let (env, p) = Env::project().await;
    let repo = SprintRepository::new(env.pool.clone());
    assert_eq!(
        repo.count_by_state(None, &p, &SprintFilter::default())
            .await
            .expect("empty"),
        SprintCounts::default()
    );
    let mut all = Vec::new();
    for name in ["Versão 1", "Alpha 50%", "alpha_2", "Beta!"] {
        let new = new_sprint(name, date(2026, 12, 1), date(2026, 12, 14));
        all.push(repo.create(None, &p, &new).await.expect("create"));
    }
    let [versao, percent, underscore, beta] = all[..] else {
        panic!("four rows")
    };
    for (id, close) in [(versao, true), (percent, false)] {
        let mut sprint = repo.get(None, &p, &id).await.expect("get").expect("exists");
        sprint.activate().expect("activate");
        if close {
            sprint.close().expect("close");
        }
        assert!(repo.update(None, &p, &sprint).await.expect("update"));
    }
    let in_state = |state| SprintFilter {
        state: Some(state),
        ..SprintFilter::default()
    };
    let by = |search| SprintFilter {
        search: Some(search),
        ..SprintFilter::default()
    };
    for (filter, expected, counts) in [
        (SprintFilter::default(), all.clone(), (2, 1, 1)),
        (
            in_state(SprintState::Planned),
            vec![underscore, beta],
            (2, 0, 0),
        ),
        (in_state(SprintState::Active), vec![percent], (0, 1, 0)),
        (in_state(SprintState::Closed), vec![versao], (0, 0, 1)),
        (named("VERSÃO"), vec![versao], (0, 0, 1)),
        (named("versao"), vec![], (0, 0, 0)),
        (named("ALPHA"), vec![percent, underscore], (1, 1, 0)),
        (named("%"), vec![percent], (0, 1, 0)),
        (named("_"), vec![underscore], (1, 0, 0)),
        (named("!"), vec![beta], (1, 0, 0)),
        (by(NameSearch::Id(beta)), vec![beta], (1, 0, 0)),
        (by(NameSearch::Id(SprintId::new(999))), vec![], (0, 0, 0)),
        (by(NameSearch::Nothing), vec![], (0, 0, 0)),
        (
            SprintFilter {
                state: Some(SprintState::Active),
                ..named("alpha")
            },
            vec![percent],
            (0, 1, 0),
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
            SprintCounts {
                planned: counts.0,
                active: counts.1,
                closed: counts.2,
            },
            "{filter:?}"
        );
        env.rollback(tx).await;
    }
}
