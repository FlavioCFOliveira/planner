//! The data-layer reads and writes of rmp #223 on the real storage (testing.md Integration
//! tests: Work Item filter, Column counts and WIP limits, Reorder to an end; web-api.md Index
//! coverage; TOQ-056): every condition of the Work Item query on `list_view` and on a card page,
//! with pagination over filtered rows; the column counts with and without a query and their
//! access path; a tag column's WIP limit stored and refused off a tag column; a column
//! renumbered for a card moved to an end.

#![allow(
    clippy::too_many_lines,
    reason = "each test is one storage scenario, read top to bottom"
)]

mod support_repo;

use planner_data::capabilities::{ICreateRepository, IReadRepository, IUpdateRepository};
use planner_data::page::{Order, PageRequest};
use planner_data::query::{Condition, ReleaseState, Search, WorkItemQuery};
use planner_data::repositories::{IBoardCardRepository, IWorkItemRepository};
use planner_data_mariadb::repositories::project::{
    BoardCardRepository, BoardColumnRepository, BoardRepository, WorkItemRepository,
    WorkItemTagRepository,
};
use planner_domain::entities::{BoardColumn, NewBoard, ParentRef, WorkItemTag};
use planner_domain::enums::{BoardColumnKind, WorkItemKind};
use planner_domain::ids::{BoardColumnId, UserId, WorkItemId};
use planner_domain::values::{Name200, ProjectName, WipLimit};
use support_repo::{
    Env, assert_invalid, create_release, create_sprint, create_tag, create_work_item_with,
    database, new_work_item,
};

/// Runs `sql` as root (test set-up and plans only).
async fn root_rows(env: &Env, sql: &str) -> Vec<Vec<Option<String>>> {
    use sqlx::{Connection as _, Row as _};
    let url = format!(
        "mysql://root:{}@{}:{}",
        planner_testkit::mariadb::ROOT_PASSWORD,
        env.set.host,
        env.set.port
    );
    let mut conn = sqlx::MySqlConnection::connect(&url)
        .await
        .expect("connect as root");
    let rows = sqlx::raw_sql(sqlx::AssertSqlSafe(sql.to_owned()))
        .fetch_all(&mut conn)
        .await
        .unwrap_or_else(|e| panic!("{sql}: {e}"));
    let out = rows
        .iter()
        .map(|row| {
            (0..row.columns().len())
                .map(|i| {
                    row.try_get::<Option<String>, _>(i)
                        .ok()
                        .flatten()
                        .or_else(|| {
                            row.try_get::<Option<Vec<u8>>, _>(i)
                                .ok()
                                .flatten()
                                .map(|b| String::from_utf8_lossy(&b).into_owned())
                        })
                        .or_else(|| {
                            row.try_get::<Option<i64>, _>(i)
                                .ok()
                                .flatten()
                                .map(|n| n.to_string())
                        })
                })
                .collect()
        })
        .collect();
    conn.close().await.expect("close");
    out
}

/// The ids `query` keeps through `list_view`, one page of 200.
async fn kept(repo: &WorkItemRepository, p: &ProjectName, query: WorkItemQuery) -> Vec<u32> {
    repo.list_view(
        None,
        p,
        &query,
        &PageRequest {
            after: None,
            limit: 200,
            order: Order::Asc,
        },
    )
    .await
    .expect("list")
    .items
    .iter()
    .map(|w| w.id.get())
    .collect()
}

fn only(conditions: Vec<Condition>) -> WorkItemQuery {
    WorkItemQuery {
        conditions,
        search: None,
    }
}

/// A project of four Work Items: the story `P` and, under it, task 1 (user 7, `doing` and
/// `front`, Sprint 1, released Release 1) and task 2 (user 8, `doing`, Sprint 2, unreleased
/// Release 2); defect 3 has nothing.
struct Fixture {
    env: Env,
    p: ProjectName,
    ids: [u32; 4],
    tags: [planner_domain::ids::TagId; 3],
    sprints: [planner_domain::ids::SprintId; 2],
    releases: [planner_domain::ids::ReleaseId; 2],
}

async fn fixture() -> Fixture {
    let (env, p) = Env::project().await;
    let tags = [
        create_tag(&env, &p, "doing").await,
        create_tag(&env, &p, "front").await,
        create_tag(&env, &p, "back").await,
    ];
    let sprints = [
        create_sprint(&env, &p, "S1").await,
        create_sprint(&env, &p, "S2").await,
    ];
    let releases = [
        create_release(&env, &p, "R1").await,
        create_release(&env, &p, "R2").await,
    ];
    root_rows(
        &env,
        &format!(
            "UPDATE {}.releases SET releaseddt = '2026-12-01' WHERE id = {}",
            database(&p),
            releases[0].get()
        ),
    )
    .await;
    let story = create_work_item_with(
        &env,
        &p,
        &new_work_item(WorkItemKind::UserStory, "P", None, None, None),
    )
    .await;
    let parent = Some(ParentRef {
        id: story,
        kind: WorkItemKind::UserStory,
    });
    let task = |title: &str, sprint, release, assignee: u32| {
        planner_domain::entities::NewWorkItem::new(
            WorkItemKind::Task,
            planner_domain::values::Title::new(title).expect("title"),
            planner_domain::values::LongText::new("d").expect("desc"),
            parent,
            None,
            None,
            None,
            Some(sprint),
            Some(release),
            Some(UserId::new(assignee).expect("user")),
        )
        .expect("work item")
    };
    let one = create_work_item_with(&env, &p, &task("One", sprints[0], releases[0], 7)).await;
    let two = create_work_item_with(&env, &p, &task("Two", sprints[1], releases[1], 8)).await;
    let three = create_work_item_with(
        &env,
        &p,
        &new_work_item(WorkItemKind::Defect, "Three", None, None, None),
    )
    .await;
    let wit = WorkItemTagRepository::new(env.pool.clone());
    for (w, t) in [(one, tags[0]), (one, tags[1]), (two, tags[0])] {
        wit.create(None, &p, &WorkItemTag::new(w, t))
            .await
            .expect("tag");
    }
    Fixture {
        env,
        p,
        ids: [story.get(), one.get(), two.get(), three.get()],
        tags,
        sprints,
        releases,
    }
}

/// FR-VIEW-037, FR-VIEW-039, FR-VIEW-040, FR-VIEW-041 (web-api.md Work Item filter, Semantics):
/// each condition of the query on `list_view`: `!=` satisfied by an empty field, two tag
/// conditions together, the release state of a Work Item with no Release, `Never`, the id
/// search, and pagination over the filtered rows.
#[tokio::test]
async fn fr_view_037_041_every_condition_of_the_query() {
    let f = fixture().await;
    let repo = WorkItemRepository::new(f.env.pool.clone());
    let [p_, one, two, three] = f.ids;
    let [doing, front, back] = f.tags;
    let user = |n| UserId::new(n).expect("user");
    let parent = WorkItemId::new(p_).expect("id");
    let cases: Vec<(&str, Vec<Condition>, Vec<u32>)> = vec![
        (
            "assignee = 7",
            vec![Condition::AssigneeIs(user(7))],
            vec![one],
        ),
        (
            "assignee || 7 8",
            vec![Condition::AssigneeIn(vec![user(7), user(8)])],
            vec![one, two],
        ),
        (
            "assignee != 7",
            vec![Condition::AssigneeNotIn(vec![user(7)])],
            vec![p_, two, three],
        ),
        (
            "assignee None",
            vec![Condition::AssigneeNone],
            vec![p_, three],
        ),
        ("assignee Any", vec![Condition::AssigneeAny], vec![one, two]),
        (
            "tag = doing, tag = front",
            vec![Condition::TagHas(doing), Condition::TagHas(front)],
            vec![one],
        ),
        (
            "tag || front back",
            vec![Condition::TagAnyOf(vec![front, back])],
            vec![one],
        ),
        (
            "tag != front",
            vec![Condition::TagNoneOf(vec![front])],
            vec![p_, two, three],
        ),
        ("tag None", vec![Condition::TagNone], vec![p_, three]),
        ("tag Any", vec![Condition::TagAny], vec![one, two]),
        (
            "sprint = 1",
            vec![Condition::SprintIs(f.sprints[0])],
            vec![one],
        ),
        (
            "sprint != 1",
            vec![Condition::SprintNot(f.sprints[0])],
            vec![p_, two, three],
        ),
        ("sprint None", vec![Condition::SprintNone], vec![p_, three]),
        ("sprint Any", vec![Condition::SprintAny], vec![one, two]),
        (
            "release = 1",
            vec![Condition::ReleaseIs(f.releases[0])],
            vec![one],
        ),
        (
            "release != 1",
            vec![Condition::ReleaseNot(f.releases[0])],
            vec![p_, two, three],
        ),
        (
            "release None",
            vec![Condition::ReleaseNone],
            vec![p_, three],
        ),
        ("release Any", vec![Condition::ReleaseAny], vec![one, two]),
        (
            "release = Released",
            vec![Condition::ReleaseStateIs(ReleaseState::Released)],
            vec![one],
        ),
        (
            "release = Unreleased",
            vec![Condition::ReleaseStateIs(ReleaseState::Unreleased)],
            vec![two],
        ),
        (
            "release != Released",
            vec![Condition::ReleaseStateNot(ReleaseState::Released)],
            vec![p_, two, three],
        ),
        (
            "release != Unreleased",
            vec![Condition::ReleaseStateNot(ReleaseState::Unreleased)],
            vec![p_, one, three],
        ),
        (
            "kind != task",
            vec![Condition::KindNotIn(vec![WorkItemKind::Task])],
            vec![p_, three],
        ),
        (
            "parent = P",
            vec![Condition::ParentIs(parent)],
            vec![one, two],
        ),
        (
            "parent != P",
            vec![Condition::ParentNot(parent)],
            vec![p_, three],
        ),
        ("parent None", vec![Condition::ParentNone], vec![p_, three]),
        ("parent Any", vec![Condition::ParentAny], vec![one, two]),
        ("Never", vec![Condition::Never], vec![]),
        (
            "assignee = 7, sprint = 1, open",
            vec![
                Condition::AssigneeIs(user(7)),
                Condition::SprintIs(f.sprints[0]),
                Condition::Open,
            ],
            vec![one],
        ),
    ];
    for (what, conditions, want) in cases {
        assert_eq!(kept(&repo, &f.p, only(conditions)).await, want, "{what}");
    }
    let by_id = WorkItemQuery {
        conditions: Vec::new(),
        search: Some(Search::Id(WorkItemId::new(two).expect("id"))),
    };
    assert_eq!(kept(&repo, &f.p, by_id).await, [two]);
    // Pagination over the filtered rows: `next` on a full page, the next page after it.
    let page = |after: Option<u32>| PageRequest {
        after: after.map(|a| WorkItemId::new(a).expect("id")),
        limit: 1,
        order: Order::Asc,
    };
    let any = only(vec![Condition::AssigneeAny]);
    let first = repo
        .list_view(None, &f.p, &any, &page(None))
        .await
        .expect("page");
    assert_eq!(
        (
            first.items.iter().map(|w| w.id.get()).collect::<Vec<_>>(),
            first.next.map(WorkItemId::get)
        ),
        (vec![one], Some(one))
    );
    let second = repo
        .list_view(None, &f.p, &any, &page(Some(one)))
        .await
        .expect("page");
    assert_eq!(
        second.items.iter().map(|w| w.id.get()).collect::<Vec<_>>(),
        [two]
    );
}

/// FR-KBN-034, FR-KBN-035 (web-api.md Board column pages, Index coverage; TOQ-056): the
/// column counts count every card, with and without a query, a column without a matching
/// card absent; a card page applies the query; the unfiltered count reads an index only.
#[tokio::test]
async fn fr_kbn_034_035_column_counts_and_card_pages_under_a_query() {
    let f = fixture().await;
    let [p_, one, two, three] = f.ids;
    let new = NewBoard::new(Name200::new("B").expect("name"), [f.tags[0]]).expect("board");
    let board = BoardRepository::new(f.env.pool.clone())
        .create(None, &f.p, &new)
        .await
        .expect("board");
    let columns_repo = BoardColumnRepository::new(f.env.pool.clone());
    let mut columns = Vec::new();
    for column in new.columns(board) {
        columns.push(
            columns_repo
                .create(None, &f.p, &column)
                .await
                .expect("column"),
        );
    }
    let [open, doing, closed]: [BoardColumnId; 3] = columns.try_into().expect("three columns");
    let cards = BoardCardRepository::new(f.env.pool.clone());
    let w = |id: u32| WorkItemId::new(id).expect("id");
    cards
        .append(None, &f.p, open, 1, &[w(p_), w(three)])
        .await
        .expect("append");
    cards
        .append(None, &f.p, doing, 1, &[w(one), w(two)])
        .await
        .expect("append");
    let all = [open, doing, closed];
    assert_eq!(
        cards
            .count_by_column(None, &f.p, &all, None)
            .await
            .expect("count"),
        [(open, 2), (doing, 2)]
    );
    let seven = only(vec![Condition::AssigneeIs(UserId::new(7).expect("user"))]);
    assert_eq!(
        cards
            .count_by_column(None, &f.p, &all, Some(&seven))
            .await
            .expect("count"),
        [(doing, 1)]
    );
    assert_eq!(
        cards
            .count_by_column(None, &f.p, &all, Some(&only(vec![Condition::Never])))
            .await
            .expect("count"),
        []
    );
    assert_eq!(
        cards
            .count_by_column(None, &f.p, &[], None)
            .await
            .expect("count"),
        []
    );
    let page = cards
        .page_after(
            None,
            &f.p,
            doing,
            &only(vec![Condition::AssigneeIs(UserId::new(8).expect("user"))]),
            None,
            50,
        )
        .await
        .expect("page");
    assert_eq!(
        page.items
            .iter()
            .map(|(_, w)| w.id.get())
            .collect::<Vec<_>>(),
        [two]
    );

    // TOQ-056: the plan of the unfiltered count on a column of 600 cards. The counted rows come
    // from an index alone ("Using index"), never from the table rows.
    let db = database(&f.p);
    root_rows(
        &f.env,
        &format!(
            "INSERT INTO {db}.work_items (kind, title, description) \
             SELECT 'task', CONCAT('bulk ', seq), 'd' FROM {db}.seq_1_to_600"
        ),
    )
    .await;
    root_rows(
        &f.env,
        &format!(
            "INSERT INTO {db}.board_cards (column_id, work_item_id, position) \
             SELECT {}, id, id + 10 FROM {db}.work_items WHERE title LIKE 'bulk %'",
            open.get()
        ),
    )
    .await;
    root_rows(&f.env, &format!("ANALYZE TABLE {db}.board_cards")).await;
    let plan = root_rows(
        &f.env,
        &format!(
            "EXPLAIN SELECT t.`column_id`, CAST(COUNT(*) AS UNSIGNED) FROM {db}.`board_cards` AS t \
             WHERE t.`column_id` IN ({}, {}, {}) GROUP BY t.`column_id` ORDER BY t.`column_id`",
            open.get(),
            doing.get(),
            closed.get()
        ),
    )
    .await;
    // EXPLAIN columns: id, select_type, table, type, possible_keys, key, key_len, ref, rows,
    // Extra.
    assert_eq!(plan.len(), 1, "{plan:?}");
    let key = plan[0][5].clone().unwrap_or_default();
    let extra = plan[0][9].clone().unwrap_or_default();
    println!("TOQ-056 unfiltered count plan: key={key} extra={extra} ({plan:?})");
    assert!(
        key == "ix_board_cards_order" || key == "PRIMARY",
        "an index on column_id: {plan:?}"
    );
    assert!(extra.contains("Using index"), "index only: {plan:?}");
    assert_eq!(
        cards
            .count_by_column(None, &f.p, &all, None)
            .await
            .expect("count"),
        [(open, 602), (doing, 2)]
    );
}

/// FR-KBN-036, D33: a tag column's WIP limit is stored and read back, cleared to NULL; on
/// `open` or `closed` it is refused by `ck_board_columns_wip` before any statement.
#[tokio::test]
async fn fr_kbn_036_the_wip_limit_is_stored_on_tag_columns_only() {
    let (env, p) = Env::project().await;
    let tag = create_tag(&env, &p, "doing").await;
    let new = NewBoard::new(Name200::new("B").expect("name"), [tag]).expect("board");
    let board = BoardRepository::new(env.pool.clone())
        .create(None, &p, &new)
        .await
        .expect("board");
    let repo = BoardColumnRepository::new(env.pool.clone());
    let mut ids = Vec::new();
    for column in new.columns(board) {
        ids.push(repo.create(None, &p, &column).await.expect("column"));
    }
    let stored = repo
        .get(None, &p, &ids[1])
        .await
        .expect("get")
        .expect("column");
    assert_eq!(stored.wip_limit(), None, "no limit until one is set");
    for limit in [Some(65_535), Some(1), None] {
        let column = BoardColumn::restore(
            ids[1],
            board,
            BoardColumnKind::Tag(tag),
            stored.position(),
            limit.map(|l| WipLimit::new(l).expect("limit")),
        );
        assert!(repo.update(None, &p, &column).await.expect("update"));
        let read = repo
            .get(None, &p, &ids[1])
            .await
            .expect("get")
            .expect("column");
        assert_eq!(read.wip_limit().map(WipLimit::get), limit);
    }
    let closed_pool = BoardColumnRepository::new(env.closed_pool().await);
    for (id, kind) in [
        (ids[0], BoardColumnKind::Open),
        (ids[2], BoardColumnKind::Closed),
    ] {
        let column = BoardColumn::restore(
            id,
            board,
            kind,
            None,
            Some(WipLimit::new(3).expect("limit")),
        );
        for r in [&repo, &closed_pool] {
            assert_invalid(
                r.update(None, &p, &column).await,
                "board_columns",
                "wip_limit",
                "ck_board_columns_wip",
            );
        }
    }
}

/// FR-KBN-043: a card moved to the end or the start of its column is the column renumbered
/// `1…n` in the new order, every other card keeping its relative place.
#[tokio::test]
async fn fr_kbn_043_a_column_renumbered_for_a_card_moved_to_an_end() {
    let f = fixture().await;
    let new = NewBoard::new(
        Name200::new("B").expect("name"),
        Vec::<planner_domain::ids::TagId>::new(),
    )
    .expect("board");
    let board = BoardRepository::new(f.env.pool.clone())
        .create(None, &f.p, &new)
        .await
        .expect("board");
    let columns_repo = BoardColumnRepository::new(f.env.pool.clone());
    let open = columns_repo
        .create(None, &f.p, &new.columns(board)[0])
        .await
        .expect("column");
    let cards = BoardCardRepository::new(f.env.pool.clone());
    let w: Vec<WorkItemId> = f
        .ids
        .iter()
        .map(|id| WorkItemId::new(*id).expect("id"))
        .collect();
    // Positions with gaps, as moves leave them.
    cards
        .append(None, &f.p, open, 10, &w)
        .await
        .expect("append");
    let order = async || -> Vec<(u32, u32)> {
        let page = cards
            .page_after(None, &f.p, open, &WorkItemQuery::default(), None, 50)
            .await
            .expect("page");
        page.items
            .iter()
            .map(|(c, w)| (w.id.get(), c.position()))
            .collect()
    };
    // The second card to the end, then the third to the start.
    cards
        .renumber(None, &f.p, open, &[w[0], w[2], w[3], w[1]])
        .await
        .expect("renumber");
    assert_eq!(
        order().await,
        [(f.ids[0], 1), (f.ids[2], 2), (f.ids[3], 3), (f.ids[1], 4)]
    );
    cards
        .renumber(None, &f.p, open, &[w[3], w[0], w[2], w[1]])
        .await
        .expect("renumber");
    assert_eq!(
        order().await,
        [(f.ids[3], 1), (f.ids[0], 2), (f.ids[2], 3), (f.ids[1], 4)]
    );
}
