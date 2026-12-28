//! The data-layer reads of rmp #206 / #207 on the real storage (testing.md Integration tests):
//! the Work Item query's kind, search and state conditions (FR-VIEW-037, FR-VIEW-041,
//! FR-VIEW-042) with the collation cases of TOQ-053 / TOQ-054; the locking reads of association sets (L8); the joined card page
//! and tag reads (business-outputs.md Board read); the inferred-source read (FR-KBN-029).

#![allow(
    clippy::too_many_lines,
    reason = "each test is one storage scenario, read top to bottom"
)]

mod support_repo;

use planner_data::capabilities::{ICreateRepository, IReadRepository, IUpdateRepository};
use planner_data::page::{LockMode, Order, PageRequest};
use planner_data::query::{Condition, Search, WorkItemQuery};
use planner_data::repositories::{
    IBlockingRepository, IBoardCardRepository, IWorkItemRepository, IWorkItemTagRepository,
};
use planner_data_mariadb::repositories::project::{
    BlockingRepository, BoardCardRepository, BoardColumnRepository, BoardRepository,
    WorkItemRepository, WorkItemTagRepository,
};
use planner_domain::entities::{Blocking, BoardCard, NewBoard, WorkItemTag};
use planner_domain::enums::WorkItemKind;
use planner_domain::ids::WorkItemId;
use planner_domain::values::Name200;
use support_repo::{
    Env, create_sprint, create_tag, create_work_item, create_work_item_with, dt_ms, new_work_item,
};

/// The ids of the Work Items `query` keeps, through `list_view` (one page).
async fn kept(
    repo: &WorkItemRepository,
    project: &planner_domain::values::ProjectName,
    query: WorkItemQuery,
) -> Vec<u32> {
    let page = repo
        .list_view(
            None,
            project,
            &query,
            &PageRequest {
                offset: 0,
                limit: 200,
                order: Order::Asc,
            },
        )
        .await
        .expect("list");
    page.items.iter().map(|w| w.id.get()).collect()
}

fn title(text: &str) -> WorkItemQuery {
    WorkItemQuery {
        conditions: Vec::new(),
        search: Some(Search::Title(text.to_owned())),
    }
}

fn only(conditions: Vec<Condition>) -> WorkItemQuery {
    WorkItemQuery {
        conditions,
        search: None,
    }
}

#[tokio::test]
async fn fr_view_031_the_title_filter_ignores_case_not_diacritics() {
    let (env, p) = Env::project().await;
    let repo = WorkItemRepository::new(env.pool.clone());
    let mut id = std::collections::BTreeMap::new();
    for text in [
        "Password reset",
        "PASSWORD RESET form",
        "Login page",
        "Versão 2",
        "Versao 2",
        "ＡＢＣ wide",
        "Straße plan",
        "100% done",
        "snake_case name",
        "bang! here",
        "plain text",
    ] {
        let wiid = create_work_item_with(
            &env,
            &p,
            &new_work_item(WorkItemKind::Task, text, None, None, None),
        )
        .await;
        id.insert(text, wiid.get());
    }
    // FR-VIEW-031 examples (TOQ-054: the collation matches them).
    assert_eq!(
        kept(&repo, &p, title("password reset")).await,
        [id["Password reset"], id["PASSWORD RESET form"]]
    );
    assert_eq!(kept(&repo, &p, title("versao")).await, [id["Versao 2"]]);
    assert_eq!(kept(&repo, &p, title("Versão")).await, [id["Versão 2"]]);
    // Accepted tertiary equality of the `_ci` collation (TOQ-053): full-width letters.
    assert_eq!(kept(&repo, &p, title("abc")).await, [id["ＡＢＣ wide"]]);
    // `ß` against `ss`, recorded as the collation answers it.
    assert_eq!(kept(&repo, &p, title("strasse")).await, Vec::<u32>::new());
    assert_eq!(kept(&repo, &p, title("STRASSE")).await, Vec::<u32>::new());
    assert_eq!(kept(&repo, &p, title("straße")).await, [id["Straße plan"]]);
    // `!`, `%` and `_` are matched literally (escaped with `!`).
    assert_eq!(kept(&repo, &p, title("%")).await, [id["100% done"]]);
    assert_eq!(kept(&repo, &p, title("_")).await, [id["snake_case name"]]);
    assert_eq!(kept(&repo, &p, title("!")).await, [id["bang! here"]]);
    assert_eq!(kept(&repo, &p, title("e_c")).await, [id["snake_case name"]]);
}

#[tokio::test]
async fn fr_view_030_032_033_kinds_state_and_their_combination() {
    let (env, p) = Env::project().await;
    let repo = WorkItemRepository::new(env.pool.clone());
    let s1 = create_sprint(&env, &p, "S1").await;
    let s2 = create_sprint(&env, &p, "S2").await;
    let make = |kind, text: &'static str, sprint| new_work_item(kind, text, None, sprint, None);
    let feature = create_work_item_with(&env, &p, &make(WorkItemKind::Feature, "F", None)).await;
    let story = create_work_item_with(&env, &p, &make(WorkItemKind::UserStory, "US", None)).await;
    let t7 =
        create_work_item_with(&env, &p, &make(WorkItemKind::Task, "Reset email", Some(s1))).await;
    let t8 =
        create_work_item_with(&env, &p, &make(WorkItemKind::Task, "Reset email", Some(s1))).await;
    let d9 = create_work_item_with(
        &env,
        &p,
        &make(WorkItemKind::Defect, "Reset email", Some(s1)),
    )
    .await;
    let t10 =
        create_work_item_with(&env, &p, &make(WorkItemKind::Task, "Reset email", Some(s2))).await;
    let mut closed = repo.get_locked_free(&p, t8).await;
    closed
        .close(dt_ms(2026, 12, 7, (10, 15, 30), 120))
        .expect("close");
    assert!(repo.update(None, &p, &closed).await.expect("update"));

    let kinds = |kinds: Vec<WorkItemKind>| only(vec![Condition::KindIn(kinds)]);
    assert_eq!(
        kept(
            &repo,
            &p,
            kinds(vec![WorkItemKind::UserStory, WorkItemKind::Defect])
        )
        .await,
        [story.get(), d9.get()]
    );
    assert_eq!(
        kept(&repo, &p, kinds(vec![WorkItemKind::Feature])).await,
        [feature.get()]
    );
    assert_eq!(
        kept(&repo, &p, only(vec![Condition::Closed])).await,
        [t8.get()]
    );
    assert!(
        !kept(&repo, &p, only(vec![Condition::Open]))
            .await
            .contains(&t8.get())
    );
    // FR-VIEW-033 acceptance criterion: S1, task, `reset`, open → #7 only.
    assert_eq!(
        kept(
            &repo,
            &p,
            WorkItemQuery {
                conditions: vec![
                    Condition::SprintIs(s1),
                    Condition::KindIn(vec![WorkItemKind::Task]),
                    Condition::Open,
                ],
                search: Some(Search::Title("reset".to_owned())),
            }
        )
        .await,
        [t7.get()]
    );
    // Pagination runs over the filtered rows, by id.
    let first = repo
        .list_view(
            None,
            &p,
            &title("reset"),
            &PageRequest {
                offset: 0,
                limit: 2,
                order: Order::Asc,
            },
        )
        .await
        .expect("page");
    assert_eq!(
        first.items.iter().map(|w| w.id).collect::<Vec<_>>(),
        [t7, t8]
    );
    assert_eq!(first.total, 4);
    let rest = repo
        .list_view(
            None,
            &p,
            &title("reset"),
            &PageRequest {
                offset: 2,
                limit: 2,
                order: Order::Asc,
            },
        )
        .await
        .expect("page");
    assert_eq!(
        rest.items.iter().map(|w| w.id).collect::<Vec<_>>(),
        [d9, t10]
    );
}

/// Reads a Work Item by id without a lock (helper of the tests above).
trait GetFree {
    async fn get_locked_free(
        &self,
        project: &planner_domain::values::ProjectName,
        id: WorkItemId,
    ) -> planner_domain::entities::WorkItem;
}

impl GetFree for WorkItemRepository {
    async fn get_locked_free(
        &self,
        project: &planner_domain::values::ProjectName,
        id: WorkItemId,
    ) -> planner_domain::entities::WorkItem {
        self.get(None, project, &id)
            .await
            .expect("get")
            .expect("exists")
    }
}

#[tokio::test]
async fn l8_tag_and_link_sets_are_read_whole_and_joined_tags_carry_their_rows() {
    let (env, p) = Env::project().await;
    let tags = WorkItemTagRepository::new(env.pool.clone());
    let links = BlockingRepository::new(env.pool.clone());
    let w1 = create_work_item(&env, &p, WorkItemKind::Task).await;
    let w2 = create_work_item(&env, &p, WorkItemKind::Task).await;
    let w3 = create_work_item(&env, &p, WorkItemKind::Task).await;
    let issue = create_work_item(&env, &p, WorkItemKind::Issue).await;
    let issue2 = create_work_item(&env, &p, WorkItemKind::Issue).await;
    let (a, b) = (
        create_tag(&env, &p, "a").await,
        create_tag(&env, &p, "b").await,
    );
    for (w, t) in [(w2, b), (w1, a), (w1, b)] {
        tags.create(None, &p, &WorkItemTag::new(w, t))
            .await
            .expect("tag");
    }
    let mut tx = env.begin().await;
    let sets = tags
        .lock_tags_of_work_items(&mut tx, &p, &[w2, w1, w3], LockMode::Shared)
        .await
        .expect("lock tags");
    env.commit(tx).await;
    assert_eq!(
        sets.iter().map(|t| (t.wiid(), t.tag())).collect::<Vec<_>>(),
        [(w1, a), (w1, b), (w2, b)]
    );
    let joined = tags
        .list_tags_of_work_items(None, &p, &[w1, w2, w3])
        .await
        .expect("joined");
    assert_eq!(
        joined
            .iter()
            .map(|(w, t)| (*w, t.id, t.name.as_str().to_owned()))
            .collect::<Vec<_>>(),
        [
            (w1, a, "a".to_owned()),
            (w1, b, "b".to_owned()),
            (w2, b, "b".to_owned())
        ]
    );
    assert_eq!(
        tags.list_tags_of_work_items(None, &p, &[])
            .await
            .expect("none"),
        []
    );

    for (blocker, blocked) in [(issue, w1), (issue, w2), (issue2, issue)] {
        let blocker_kind = WorkItemKind::Issue;
        links
            .create(
                None,
                &p,
                &Blocking::new((blocker, blocker_kind), blocked).expect("link"),
            )
            .await
            .expect("create link");
    }
    let mut tx = env.begin().await;
    let of_issue = links
        .lock_links_of(&mut tx, &p, issue, LockMode::Exclusive)
        .await
        .expect("links");
    env.rollback(tx).await;
    assert_eq!(
        of_issue
            .iter()
            .map(|l| (l.blocker(), l.blocked()))
            .collect::<Vec<_>>(),
        [(issue, w1), (issue, w2), (issue2, issue)],
        "both directions, ascending key"
    );
}

#[tokio::test]
async fn card_page_joins_work_items_and_an_offset_at_the_end_gives_an_empty_page() {
    let (env, p) = Env::project().await;
    let cards = BoardCardRepository::new(env.pool.clone());
    let w: Vec<WorkItemId> = {
        let mut v = Vec::new();
        for _ in 0..3 {
            v.push(create_work_item(&env, &p, WorkItemKind::Task).await);
        }
        v
    };
    // One board with its `open` and `closed` columns; the cards are added by hand (the
    // business layer maintains them).
    let new = NewBoard::new(Name200::new("B").expect("valid"), []).expect("valid");
    let board = BoardRepository::new(env.pool.clone())
        .create(None, &p, &new)
        .await
        .expect("create board");
    let column_repo = BoardColumnRepository::new(env.pool.clone());
    let mut column_ids = Vec::new();
    for column in new.columns(board) {
        column_ids.push(column_repo.create(None, &p, &column).await.expect("column"));
    }
    let (open, closed) = (column_ids[0], column_ids[1]);
    cards.append(None, &p, open, 1, &w).await.expect("append");
    let all = WorkItemQuery::default();
    let first = cards.page(None, &p, open, &all, 0, 3).await.expect("page");
    assert_eq!(
        first
            .iter()
            .map(|(c, item)| (c.wiid(), item.id, item.kind()))
            .collect::<Vec<_>>(),
        w.iter()
            .map(|id| (*id, *id, WorkItemKind::Task))
            .collect::<Vec<_>>()
    );
    let after_last = cards
        .page(None, &p, open, &all, 3, 3)
        .await
        .expect("page after the last card");
    assert_eq!(after_last, []);

    // Backwards from a card, itself first; two cards of one position go by id; the query leaves
    // cards out, the first one included.
    cards
        .update(None, &p, &BoardCard::new(open, w[2], 2))
        .await
        .expect("the same position as w[1]");
    for (at, position, query, want) in [
        (w[2], 2, all.clone(), vec![w[2], w[1]]),
        (w[1], 2, all.clone(), vec![w[1], w[0]]),
        (w[0], 1, all.clone(), vec![w[0]]),
        (
            w[2],
            2,
            WorkItemQuery {
                search: Some(Search::Id(w[0])),
                ..WorkItemQuery::default()
            },
            vec![w[0]],
        ),
    ] {
        let card = BoardCard::new(open, at, position);
        let found = cards
            .page_up_to(None, &p, &card, &query, 2)
            .await
            .expect("page up to a card");
        let ids: Vec<WorkItemId> = found.iter().map(|(card, _)| card.wiid()).collect();
        assert_eq!(ids, want, "{at:?} {query:?}");
        assert!(found.iter().all(|(card, item)| card.wiid() == item.id));
    }
    assert!(
        cards
            .page_up_to(None, &p, &BoardCard::new(open, w[0], 1), &all, 0)
            .await
            .is_err(),
        "no page of 0 (LA19)"
    );

    // Inferred source (FR-KBN-029): the columns among the board's holding the card.
    let mut tx = env.begin().await;
    let holding = cards
        .lock_columns_of_work_item(&mut tx, &p, w[1], &[open, closed], LockMode::Exclusive)
        .await
        .expect("columns of card");
    env.rollback(tx).await;
    assert_eq!(holding, [open]);
    cards
        .create(None, &p, &BoardCard::new(closed, w[1], 1))
        .await
        .expect("second card");
    let mut tx = env.begin().await;
    let holding = cards
        .lock_columns_of_work_item(&mut tx, &p, w[1], &[open, closed], LockMode::Exclusive)
        .await
        .expect("columns of card");
    env.rollback(tx).await;
    assert_eq!(holding, [open, closed]);
}
