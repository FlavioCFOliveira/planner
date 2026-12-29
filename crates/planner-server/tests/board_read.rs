//! The board read is set-based (testing.md › Integration tests, Board pages; business-outputs.md
//! › Board read, card page read; rmp #127, fix #207): a board of 3 columns × 50 cards, each card
//! with tags and one of 2 assignees (rmp #217, FR-KBN-033), is read with a statement count
//! independent of the number of cards (2 per page plus 1 per distinct assignee), on one pool
//! connection, and its output equals the per-card reads it replaced.
//!
//! The probe is MariaDB's general query log (`log_output = TABLE`): every statement of the
//! runtime account between the two switches, with its connection `thread_id` and its command
//! type (`Execute` for a prepared statement). The other reads whose statements are counted, those
//! of the Work Item list and of the Overview page, are here for that probe.

#![allow(
    clippy::too_many_lines,
    reason = "the scenario builds a board end to end, then reads it twice"
)]

#[path = "../src/config.rs"]
#[allow(dead_code)]
mod config;
#[path = "../src/container.rs"]
#[allow(dead_code)]
mod container;
#[path = "../src/listener.rs"]
#[allow(dead_code)]
mod listener;
mod rules_support;
mod support;

use std::collections::BTreeSet;

use planner_business_contracts::dto::{
    BoardReadInput, BoardView, NewBoardInput, NewSprintInput, NewTagInput, NewWorkItemInput,
    OverviewSprint, PageInput, ProjectOverview, UserInput, WorkItemListInput, WorkItemRowsView,
};
use planner_business_contracts::services::boards::IBoardService;
use planner_business_contracts::services::registry::IServices;
use planner_business_contracts::services::sprints::ISprintService;
use planner_business_contracts::services::tags::ITagService;
use planner_business_contracts::services::views::IViewService;
use planner_business_contracts::services::work_items::IWorkItemService;
use rules_support::{Actor, Env, PROJECT, days_from_today, new_wi};
use support::Method;

/// The statements the runtime account ran while `read` ran: (`thread_id`, `command_type`), in
/// log order.
async fn logged<F, Fut, T>(env: &Env, read: F) -> (T, Vec<(String, String)>)
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = T>,
{
    let mut root = env.server.root().await;
    root.execute("SET GLOBAL general_log = OFF").await;
    root.execute("SET GLOBAL log_output = 'TABLE'").await;
    root.execute("TRUNCATE TABLE mysql.general_log").await;
    root.execute("SET GLOBAL general_log = ON").await;
    let value = read().await;
    root.execute("SET GLOBAL general_log = OFF").await;
    let user = format!("{}[", env.server.db().runtime.user);
    let rows = root
        .rows(
            "SELECT CAST(thread_id AS CHAR), CAST(command_type AS CHAR), \
             CAST(user_host AS CHAR) FROM mysql.general_log ORDER BY event_time",
        )
        .await;
    root.execute("TRUNCATE TABLE mysql.general_log").await;
    root.close().await;
    let statements = rows
        .into_iter()
        .filter(|row| {
            row[2]
                .as_deref()
                .is_some_and(|host| host.starts_with(&user))
        })
        .map(|row| {
            (
                row[0].clone().unwrap_or_default(),
                row[1].clone().unwrap_or_default(),
            )
        })
        .collect();
    (value, statements)
}

/// The board read of `board` by the member, with the statements it ran.
async fn read(env: &Env, board: u16) -> (BoardView, Vec<(String, String)>) {
    logged(env, || async {
        env.services()
            .boards()
            .get_board(
                &env.member.caller,
                PROJECT,
                board,
                &BoardReadInput::default(),
            )
            .await
            .expect("board read")
    })
    .await
}

/// Prepared statements (`Execute`) of a log.
fn executes(statements: &[(String, String)]) -> usize {
    statements
        .iter()
        .filter(|(_, kind)| kind == "Execute")
        .count()
}

/// The connections a log used.
fn connections(statements: &[(String, String)]) -> BTreeSet<String> {
    statements
        .iter()
        .map(|(thread, _)| thread.clone())
        .collect()
}

async fn tag(env: &Env, name: &str) -> u16 {
    env.services()
        .tags()
        .create_tag(
            &env.member.caller,
            PROJECT,
            &NewTagInput {
                name: Some(name.to_owned()),
                ..NewTagInput::default()
            },
        )
        .await
        .unwrap_or_else(|e| panic!("create tag {name}: {e}"))
        .id
        .get()
}

/// Adds one card to each of the three columns: an open Work Item with `label` only, one with
/// `doing` and `label` assigned to the member, and a closed one with `label`; the other two
/// assigned to the owner (2 distinct assignees, FR-KBN-033).
async fn add_cards(env: &Env, (doing, label): (u16, u16)) {
    let work_items = env.services().work_items();
    for state in 0..3 {
        let assignee = if state == 1 {
            env.member.id
        } else {
            env.owner.id
        };
        let id = env
            .create(
                &env.member.caller,
                &NewWorkItemInput {
                    assignee: Some(UserInput::from(assignee)),
                    ..new_wi("task", None)
                },
            )
            .await
            .expect("create an assigned task");
        work_items
            .apply_tag(&env.member.caller, PROJECT, id, &label.to_string())
            .await
            .expect("label");
        match state {
            1 => {
                work_items
                    .apply_tag(&env.member.caller, PROJECT, id, &doing.to_string())
                    .await
                    .expect("doing");
            }
            2 => {
                env.close(id).await.expect("close");
            }
            _ => {}
        }
    }
}

/// The board "Main" of three columns (open, tag `doing`, closed), with the tags (`doing`,
/// `label`) its cards carry; no card yet.
async fn board(env: &Env) -> (u16, (u16, u16)) {
    let doing = tag(env, "doing").await;
    let label = tag(env, "label").await;
    let board = env
        .services()
        .boards()
        .create_board(
            &env.owner.caller,
            PROJECT,
            &NewBoardInput {
                name: Some("Main".to_owned()),
                tags: vec![doing.to_string()],
            },
        )
        .await
        .expect("board")
        .id
        .get();
    (board, (doing, label))
}

#[tokio::test]
async fn nfr_perf_003_the_board_read_costs_the_same_statements_for_1_or_50_cards_per_column() {
    let env = Env::start().await;
    let (board, tags) = board(&env).await;
    add_cards(&env, tags).await;
    let (small_view, small) = read(&env, board).await;
    assert!(
        small_view.columns.iter().all(|c| c.cards.items.len() == 1),
        "one card per column"
    );

    for _ in 1..50 {
        add_cards(&env, tags).await;
    }
    let (view, large) = read(&env, board).await;
    assert_eq!(
        view.columns
            .iter()
            .map(|c| c.cards.items.len())
            .collect::<Vec<_>>(),
        [50, 50, 50],
        "3 columns × 50 cards (the first page of each)"
    );
    println!(
        "board read statements: {} prepared statements for 3 × 1 cards, {} for 3 × 50 cards \
         ({} log rows, {} connection(s))",
        executes(&small),
        executes(&large),
        large.len(),
        connections(&large).len()
    );
    assert_eq!(
        executes(&large),
        executes(&small),
        "the statement count does not grow with the card count: {large:?}"
    );
    // testing.md Board pages (rmp #223): four statements per card page (the page, its tags,
    // its open blockers, its child progress; FR-KBN-040), one per distinct assignee (2), the
    // tag of the tag column, per request the column counts, the Sprints and the Releases
    // (FR-KBN-035, FR-KBN-040) and the switcher's board scan (FR-KBN-053), and the six
    // statements of the board itself and the read permission, as before rmp #223. No filter:
    // no resolution read.
    assert!(executes(&large) <= 4 * 3 + 2 + 1 + 3 + 1 + 6, "{large:?}");
    assert_eq!(
        connections(&large).len(),
        1,
        "one pool connection: {large:?}"
    );

    // The output equals the per-card reads it replaced: each card is its Work Item with every
    // tag it carries (FR-KBN-005, FR-KBN-019).
    for column in &view.columns {
        for card in &column.cards.items {
            let detail = env.get(card.item.id.get()).await;
            assert_eq!(card.item, detail.item);
            assert!(card.assignee.is_some(), "every card is assigned");
            assert_eq!(card.assignee, detail.assignee, "FR-KBN-033");
            let ids = |tags: &[planner_domain::entities::Tag]| {
                tags.iter().map(|t| t.id).collect::<Vec<_>>()
            };
            assert_eq!(ids(&card.tags), ids(&detail.tags));
        }
    }

    // A following card page is set-based too, on one connection.
    let open = view.columns[0].id.get();
    let (page, statements) = logged(&env, || async {
        env.services()
            .boards()
            .column_cards(
                &env.member.caller,
                PROJECT,
                board,
                open,
                &planner_business_contracts::dto::CardPageInput {
                    offset: Some("25".to_owned()),
                    limit: Some("25".to_owned()),
                    ..Default::default()
                },
            )
            .await
            .expect("card page")
    })
    .await;
    let page = page.page;
    assert_eq!((page.items.len(), page.total), (25, 50));
    assert_eq!(page.items[..], view.columns[0].cards.items[25..]);
    assert_eq!(connections(&statements).len(), 1, "{statements:?}");
    env.stop().await;
}

/// What a card move adds on the WEBSITE is one read of the card's places, whose cost depends on
/// neither the number of cards nor of columns that do not hold the card, on one connection: a move
/// is a simple operation (NFR-PERF-004) and does not read the board again.
#[tokio::test]
async fn nfr_perf_004_the_places_of_a_card_cost_the_same_statements_for_1_or_50_cards() {
    let env = Env::start().await;
    let (board, tags) = board(&env).await;
    add_cards(&env, tags).await;
    let (view, _) = read(&env, board).await;
    let card = view.columns[1].cards.items[0].item.id.get();
    let places = async || {
        logged(&env, || async {
            env.services()
                .boards()
                .card_places(
                    &env.member.caller,
                    PROJECT,
                    board,
                    card,
                    &planner_business_contracts::dto::FilterInput::default(),
                )
                .await
                .expect("card places")
        })
        .await
    };
    let (few, small) = places().await;
    for _ in 1..50 {
        add_cards(&env, tags).await;
    }
    let (many, large) = places().await;
    assert_eq!(few.columns[1].count, 1);
    assert_eq!(many.columns[1].count, 50);
    assert_eq!(few.card, many.card);
    assert_eq!(executes(&large), executes(&small), "{large:?}");
    println!("card places statements: {}", executes(&large));
    // The read permission and the board (6 at most, as the board read), the counts, the cards of
    // the Work Item, the place in the one column that holds it, the Sprints, the Releases, the
    // child progress, the tags, the open blockers and the assignee.
    assert!(executes(&large) <= 6 + 1 + 1 + 1 + 2 + 3 + 1, "{large:?}");
    assert_eq!(connections(&large).len(), 1, "{large:?}");
    env.stop().await;
}

/// The first page, of `limit` rows, of the WEBSITE's Work Item list by the member, with the
/// statements it ran.
async fn read_rows(env: &Env, limit: usize) -> (WorkItemRowsView, Vec<(String, String)>) {
    let input = WorkItemListInput {
        page: PageInput {
            limit: Some(limit.to_string()),
            ..PageInput::default()
        },
        ..WorkItemListInput::default()
    };
    logged(env, || async {
        env.services()
            .work_items()
            .list_work_item_rows(&env.member.caller, PROJECT, &input)
            .await
            .expect("list rows")
    })
    .await
}

/// The Work Item list of the WEBSITE is set-based (NFR-PERF-003, FR-VIEW-049): a page of 50
/// rows costs the statements of a page of 3, every row with one tag and the same assignee, on
/// one pool connection. Both pages are full, so that both need the count of their total
/// (layered-architecture.md R1), which a shorter page does not.
#[tokio::test]
async fn nfr_perf_003_the_list_rows_cost_the_same_statements_for_3_or_50_rows() {
    let env = Env::start().await;
    let label = tag(&env, "label").await;
    let add = async |count: usize| {
        for _ in 0..count {
            env.create(
                &env.member.caller,
                &NewWorkItemInput {
                    assignee: Some(UserInput::from(env.member.id)),
                    tags: vec![u32::from(label).to_string()],
                    ..new_wi("task", None)
                },
            )
            .await
            .expect("create an assigned task");
        }
    };
    add(3).await;
    let (few, small) = read_rows(&env, 3).await;
    add(47).await;
    let (full, large) = read_rows(&env, 50).await;
    for (view, rows) in [(&few, 3), (&full, 50)] {
        assert_eq!(view.page.items.len(), rows);
        assert_eq!((view.open, view.closed), (view.page.total, 0));
        for row in &view.page.items {
            assert!(row.assignee.is_some(), "every row is assigned");
            assert_eq!(row.tags.len(), 1, "every row has its tag");
        }
    }
    assert_eq!(
        executes(&large),
        executes(&small),
        "the statement count does not grow with the row count: {large:?}"
    );
    // The read permission of a session (3), the page and its total (2), the count of the open
    // ones (2), the Sprints, the tags, the open blockers, and the one distinct assignee. No
    // filter: no resolution read.
    assert!(executes(&large) <= 3 + 2 + 2 + 3 + 1, "{large:?}");
    assert_eq!(
        connections(&large).len(),
        1,
        "one pool connection: {large:?}"
    );
    env.stop().await;
}

/// The blocks of the Overview page of `actor`, with the statements their read ran.
async fn read_overview(env: &Env, actor: &Actor) -> (ProjectOverview, Vec<(String, String)>) {
    logged(env, || async {
        env.services()
            .views()
            .project_overview(&actor.caller, PROJECT)
            .await
            .expect("project overview")
    })
    .await
}

/// The Overview page (FR-VIEW-106; business-outputs.md, Build of the overview): 14 statements with
/// every block full, whatever the number of Work Items, on one connection; fewer for a block
/// without rows. The page itself is served to each role, with My work for whom has it.
#[tokio::test]
async fn nfr_perf_003_the_overview_costs_the_same_statements_whatever_the_work() {
    let env = Env::start().await;
    // Nothing in the project: the permission (3), the Sprints, the counts of the Work Items, the
    // blocked ones, My work and the Issues (a short page needs no count of its total).
    let (view, empty) = read_overview(&env, &env.member).await;
    assert_eq!(
        view.my_work.map(|work| (work.total, work.unassigned)),
        Some((0, None))
    );
    assert_eq!(view.sprint, OverviewSprint::None);
    assert_eq!(view.totals.open.total, 0);
    assert_eq!(executes(&empty), 3 + 1 + 1 + 1 + 1 + 1, "{empty:?}");

    let label = tag(&env, "label").await;
    let sprints = env.services().sprints();
    let sprint = sprints
        .create_sprint(
            &env.member.caller,
            PROJECT,
            &NewSprintInput {
                name: Some("S1".to_owned()),
                startdt: Some(days_from_today(-7)),
                enddt: Some(days_from_today(7)),
                ..NewSprintInput::default()
            },
        )
        .await
        .expect("create a Sprint")
        .sprint
        .id
        .get();
    sprints
        .activate_sprint(&env.member.caller, PROJECT, sprint)
        .await
        .expect("activate the Sprint");
    // Each round: 5 Issues, of two assignees, and 2 Tasks of the member in the Sprint, one overdue.
    let add = async |rounds: usize| {
        for _ in 0..rounds {
            for n in 0..5 {
                let assignee = if n % 2 == 0 { &env.owner } else { &env.member };
                let input = NewWorkItemInput {
                    assignee: Some(UserInput::from(assignee.id)),
                    ..new_wi("issue", None)
                };
                env.create(&env.member.caller, &input).await.expect("Issue");
            }
            for planend in [None, Some(days_from_today(-1))] {
                let input = NewWorkItemInput {
                    assignee: Some(UserInput::from(env.member.id)),
                    tags: vec![u32::from(label).to_string()],
                    sprint: Some(sprint.to_string()),
                    planend,
                    ..new_wi("task", None)
                };
                env.create(&env.member.caller, &input).await.expect("Task");
            }
        }
    };
    add(1).await;
    let (few, small) = read_overview(&env, &env.member).await;
    add(20).await;
    let (many, large) = read_overview(&env, &env.member).await;
    for (view, rounds) in [(few, 1_u32), (many, 21)] {
        let work = view.my_work.expect("My work");
        assert_eq!((work.total, work.overdue), (4 * rounds, rounds));
        assert_eq!(work.rows.len(), if rounds == 1 { 4 } else { 10 });
        assert!(work.rows[0].overdue, "the overdue ones first");
        assert_eq!(
            (view.issues.items.len(), view.issues.total),
            (5, 5 * rounds)
        );
        let OverviewSprint::Active(active) = view.sprint else {
            panic!("the Sprint is active");
        };
        assert_eq!(
            (active.unstarted, active.ongoing, active.completed),
            (0, 2 * rounds, 0)
        );
        let totals = view.totals;
        assert_eq!(
            (totals.open.total, totals.ongoing, totals.backlog.total),
            (7 * rounds, 7 * rounds, 5 * rounds)
        );
    }
    println!(
        "overview statements: {} empty, {} full, {} with 21 times the work",
        executes(&empty),
        executes(&small),
        executes(&large)
    );
    // The permission (3), the Sprints, the counts of the Work Items, the blocked ones, My work (5),
    // and the Issues with their total and their assignees (3).
    assert_eq!(executes(&small), 3 + 1 + 1 + 1 + 5 + 3, "{small:?}");
    assert_eq!(
        executes(&large),
        executes(&small),
        "the statement count does not grow with the work: {large:?}"
    );
    for statements in [&empty, &small, &large] {
        assert_eq!(connections(statements).len(), 1, "{statements:?}");
    }

    // The page, by role: only the member and the owner may be assigned Work Items (FR-VIEW-110).
    env.create(&env.member.caller, &new_wi("task", None))
        .await
        .expect("a Task without an assignee");
    let (of_viewer, _) = read_overview(&env, &env.viewer).await;
    assert_eq!(of_viewer.my_work, None);
    let client = env.server.client();
    for (actor, my_work) in [
        (&env.member, true),
        (&env.owner, true),
        (&env.viewer, false),
        (&env.admin, false),
    ] {
        let answer = client
            .web(Method::GET, &format!("/projects/{PROJECT}"), &actor.session)
            .send()
            .await
            .expect("the WEBSITE");
        assert_eq!(answer.status().as_u16(), 200);
        let html = answer.text().await.expect("a body");
        assert_eq!(html.contains("id=\"my-work\""), my_work, "{}", actor.id);
        for block in ["totals", "current-sprint", "open-issues"] {
            assert!(html.contains(&format!("id=\"{block}\"")), "{block}");
        }
    }
    env.stop().await;
}

/// FR-PLT-024, FR-PLT-039, NFR-PERF-003: of 1,200 Work Items, the first 100 without a limit and 1,000
/// at most, on both interfaces, the same ones. The largest page costs the statements of a page of 3 and
/// no on-disk temporary table. The times and the sizes are printed, not bounded: no requirement sets a
/// target (NFR-PERF-004).
#[tokio::test(flavor = "multi_thread")]
async fn nfr_perf_003_a_page_of_1000_rows() {
    let env = Env::start().await;
    let label = tag(&env, "label").await;
    let mut ids = Vec::with_capacity(1_200);
    for _ in 0..1_200 {
        let input = NewWorkItemInput {
            assignee: Some(UserInput::from(env.member.id)),
            tags: vec![u32::from(label).to_string()],
            ..new_wi("task", None)
        };
        let id = env
            .create(&env.member.caller, &input)
            .await
            .expect("create");
        ids.push(id);
    }
    let (few, small) = read_rows(&env, 3).await;
    let (full, large) = read_rows(&env, 1_000).await;
    assert_eq!((few.page.items.len(), few.page.total), (3, 1_200));
    let shown: Vec<u32> = full.page.items.iter().map(|r| r.item.id.get()).collect();
    assert_eq!(shown, ids[..1_000]);
    assert!(
        full.page
            .items
            .iter()
            .all(|row| row.tags.len() == 1 && row.assignee.is_some())
    );
    assert_eq!(executes(&large), executes(&small), "{}", executes(&large));

    let before = disk_temporary_tables(&env).await;
    let input = |limit: usize| WorkItemListInput {
        page: PageInput {
            limit: Some(limit.to_string()),
            ..PageInput::default()
        },
        ..WorkItemListInput::default()
    };
    for limit in [100, 999, 1_000] {
        let start = std::time::Instant::now();
        env.services()
            .work_items()
            .list_work_item_rows(&env.member.caller, PROJECT, &input(limit))
            .await
            .expect("list rows");
        println!("business, {limit} rows: {:?}", start.elapsed());
    }
    assert_eq!(disk_temporary_tables(&env).await - before, 0);

    let client = env.server.client();
    let token = env.token(env.member.id).await;
    let path = format!("/projects/{PROJECT}/workitems");
    for (query, count) in [("", 100), ("?limit=1000", 1_000)] {
        let start = std::time::Instant::now();
        let answer = client
            .api(Method::GET, &format!("/api/v1{path}{query}"), &token)
            .send()
            .await
            .expect("the WEB API");
        assert_eq!(answer.status().as_u16(), 200);
        let body = answer.text().await.expect("a body");
        println!(
            "WEB API, {count}: {:?}, {} bytes",
            start.elapsed(),
            body.len()
        );
        let body: serde_json::Value = serde_json::from_str(&body).expect("JSON");
        assert_eq!(
            (&body["total"], &body["limit"]),
            (&1_200.into(), &count.into())
        );
        let of_api: Vec<u64> = body["items"]
            .as_array()
            .expect("items")
            .iter()
            .map(|item| item["id"].as_u64().expect("an id"))
            .collect();
        assert_eq!(of_api.len(), count);

        let start = std::time::Instant::now();
        let answer = client
            .web(Method::GET, &format!("{path}{query}"), &env.member.session)
            .send()
            .await
            .expect("the WEBSITE");
        assert_eq!(answer.status().as_u16(), 200);
        let html = answer.text().await.expect("a body");
        println!(
            "WEBSITE, {count}: {:?}, {} bytes",
            start.elapsed(),
            html.len()
        );
        let of_website: Vec<u64> = html
            .split("<li class=\"wi-row\" data-wiid=\"")
            .skip(1)
            .map(|row| {
                let id = row.split('"').next().expect("the end of the id");
                id.parse().expect("an id")
            })
            .collect();
        assert_eq!(of_website, of_api);
    }
    let refused = client
        .api(Method::GET, &format!("/api/v1{path}?limit=1001"), &token)
        .send()
        .await
        .expect("the WEB API");
    assert_eq!(refused.status().as_u16(), 400);
    env.stop().await;
}

/// The board read of `board` by the member, without the general query log probe of `read`,
/// whose own statements (`TRUNCATE`, the sorted read of `mysql.general_log`) would run inside
/// the measured window.
async fn plain_read(env: &Env, board: u16) -> BoardView {
    env.services()
        .boards()
        .get_board(
            &env.member.caller,
            PROJECT,
            board,
            &BoardReadInput::default(),
        )
        .await
        .expect("board read")
}

/// The server-wide count of on-disk temporary tables (`Created_tmp_disk_tables`). Reading it
/// creates an in-memory temporary table only, so the probe does not move it.
async fn disk_temporary_tables(env: &Env) -> i64 {
    let mut root = env.server.root().await;
    let count = root
        .count(
            "SELECT CAST(VARIABLE_VALUE AS SIGNED) FROM information_schema.GLOBAL_STATUS \
             WHERE VARIABLE_NAME = 'CREATED_TMP_DISK_TABLES'",
        )
        .await;
    root.close().await;
    count
}

/// The board read creates no on-disk temporary table, for 1 or 50 cards per column (rmp #211):
/// the tags query of each card page was planned from `tags`, sorted through a temporary table,
/// and its `MEDIUMTEXT` description put that table on disk, 3 per read of a 3-column board.
#[tokio::test]
async fn nfr_perf_003_the_board_read_creates_no_on_disk_temporary_table() {
    let env = Env::start().await;
    let (board, tags) = board(&env).await;
    add_cards(&env, tags).await;
    let before = disk_temporary_tables(&env).await;
    let small = plain_read(&env, board).await;
    let small_delta = disk_temporary_tables(&env).await - before;

    for _ in 1..50 {
        add_cards(&env, tags).await;
    }
    let before = disk_temporary_tables(&env).await;
    let large = plain_read(&env, board).await;
    let large_delta = disk_temporary_tables(&env).await - before;
    println!(
        "on-disk temporary tables per board read: {small_delta} for 3 × 1 cards, \
         {large_delta} for 3 × 50 cards"
    );
    assert!(small.columns.iter().all(|c| c.cards.items.len() == 1));
    assert!(large.columns.iter().all(|c| c.cards.items.len() == 50));
    assert_eq!(small_delta, 0, "3 × 1 cards");
    assert_eq!(large_delta, 0, "3 × 50 cards");
    env.stop().await;
}
