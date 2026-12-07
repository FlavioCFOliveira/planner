//! The data-layer reads of rmp #206 / #207 on the real storage (testing.md Integration tests):
//! the Work Item list filters `kinds`, `title`, `state` (FR-VIEW-028…033) with the collation
//! cases of TOQ-053 / TOQ-054; the locking reads of association sets (L8); the joined card page
//! and tag reads (business-outputs.md Board read); the inferred-source read (FR-KBN-029).

#![allow(
    clippy::too_many_lines,
    reason = "each test is one storage scenario, read top to bottom"
)]

mod support_repo;

use planner_data::capabilities::{ICreateRepository, IReadRepository, IUpdateRepository};
use planner_data::page::{LockMode, Order, PageRequest};
use planner_data::repositories::{
    BoardCardFilter, IBlockingRepository, IBoardCardRepository, IWorkItemRepository,
    IWorkItemTagRepository, WorkItemFilter, WorkItemState,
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

/// The ids of the Work Items `filter` keeps, through `list` (one page) and `list_all`, which
/// must agree.
async fn kept(
    repo: &WorkItemRepository,
    project: &planner_domain::values::ProjectName,
    filter: WorkItemFilter,
) -> Vec<u32> {
    let page = repo
        .list(
            None,
            project,
            &filter,
            &PageRequest {
                after: None,
                limit: 200,
                order: Order::Asc,
            },
        )
        .await
        .expect("list");
    let all = repo.list_all(None, project, &filter).await.expect("all");
    let ids: Vec<u32> = page.items.iter().map(|w| w.id.get()).collect();
    assert_eq!(ids, all.iter().map(|w| w.id.get()).collect::<Vec<_>>());
    ids
}

fn title(text: &str) -> WorkItemFilter {
    WorkItemFilter {
        title: Some(text.to_owned()),
        ..WorkItemFilter::default()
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

    let kinds = |kinds: Vec<WorkItemKind>| WorkItemFilter {
        kinds,
        ..WorkItemFilter::default()
    };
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
    let state = |state| WorkItemFilter {
        state: Some(state),
        ..WorkItemFilter::default()
    };
    assert_eq!(
        kept(&repo, &p, state(WorkItemState::Closed)).await,
        [t8.get()]
    );
    assert!(
        !kept(&repo, &p, state(WorkItemState::Open))
            .await
            .contains(&t8.get())
    );
    // FR-VIEW-033 acceptance criterion: S1, task, `reset`, open → #7 only.
    assert_eq!(
        kept(
            &repo,
            &p,
            WorkItemFilter {
                sprint: Some(s1),
                kinds: vec![WorkItemKind::Task],
                title: Some("reset".to_owned()),
                state: Some(WorkItemState::Open),
                ..WorkItemFilter::default()
            }
        )
        .await,
        [t7.get()]
    );
    // Pagination runs over the filtered rows, by id.
    let first = repo
        .list(
            None,
            &p,
            &title("reset"),
            &PageRequest {
                after: None,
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
    let rest = repo
        .list(
            None,
            &p,
            &title("reset"),
            &PageRequest {
                after: first.next,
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
async fn card_page_joins_work_items_and_a_cursor_at_the_end_gives_an_empty_page() {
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
    let all = BoardCardFilter::default();
    let first = cards
        .page_after(None, &p, open, &all, None, 3)
        .await
        .expect("page");
    assert_eq!(
        first
            .items
            .iter()
            .map(|(c, item)| (c.wiid(), item.id, item.kind()))
            .collect::<Vec<_>>(),
        w.iter()
            .map(|id| (*id, *id, WorkItemKind::Task))
            .collect::<Vec<_>>()
    );
    assert_eq!(first.next, Some(w[2]));
    // The cursor card exists and has no following card: an empty page, not a stale cursor.
    let after_last = cards
        .page_after(None, &p, open, &all, Some(w[2]), 3)
        .await
        .expect("page after the last card");
    assert_eq!(after_last.items, []);
    assert_eq!(after_last.next, None);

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
