//! Limit and offset pagination on the real storage (testing.md Pagination tests, Data;
//! layered-architecture.md R1, R8; TOQ-057): the same cases for the `list` and `list_all` of
//! every repository, `list_view` and `list_active_of_user`; one snapshot for the interval and
//! its total; `list_all` beyond one page; and the access path of the unfiltered counts.

#![allow(
    clippy::too_many_lines,
    reason = "each test is one storage scenario, read top to bottom"
)]

use crate::support_repo;

use std::fmt::Debug;

use planner_data::capabilities::{CentralScope, IReadRepository};
use planner_data::error::DataError;
use planner_data::page::{Order, Page, PageRequest};
use planner_data::query::{Condition, WorkItemQuery};
use planner_data::repositories::{
    AuthCodeFilter, BlockingFilter, BoardCardFilter, BoardColumnFilter, BoardFilter,
    CentralAuditLogFilter, CommentFilter, ITokenRepository, IWorkItemRepository,
    ProjectAuditLogFilter, ProjectFilter, ProjectRoleFilter, RefreshCredentialFilter,
    ReleaseFilter, SessionFilter, SprintFilter, TagFilter, TokenFilter, UserFilter, WorkItemFilter,
    WorkItemTagFilter,
};
use planner_data_mariadb::backend::MariaDb;
use planner_data_mariadb::repositories::central::{
    AuthCodeRepository, CentralAuditLogRepository, ProjectRepository, ProjectRoleRepository,
    RefreshCredentialRepository, SessionRepository, TokenRepository, UserRepository,
};
use planner_data_mariadb::repositories::project::{
    BlockingRepository, BoardCardRepository, BoardColumnRepository, BoardRepository,
    CommentRepository, ProjectAuditLogRepository, ReleaseRepository, SprintRepository,
    TagRepository, WorkItemRepository, WorkItemTagRepository,
};
use planner_domain::entities::{Blocking, WorkItem, WorkItemTag};
use planner_domain::enums::ProjectState;
use planner_domain::ids::{BoardColumnId, BoardId, TagId, TokenId, UserId, WorkItemId};
use support_repo::{Env, assert_invalid, database, dt, root_rows};

const S: CentralScope = CentralScope;

const fn page(offset: u64, limit: u16, order: Order) -> PageRequest {
    PageRequest {
        offset,
        limit,
        order,
    }
}

/// Checks the intervals of a list of five elements, `all` in ascending key, read by `list`:
/// pages of 2 hold every element once with the total each time, an offset at the end and the
/// largest one bound as an unsigned 64-bit parameter (TOQ-057) give no element and the total,
/// in both orders.
async fn assert_intervals<T, F>(what: &str, all: &[T], list: impl Fn(PageRequest) -> F)
where
    T: Clone + PartialEq + Debug,
    F: Future<Output = Result<Page<T>, DataError>>,
{
    assert_eq!(all.len(), 5, "{what}");
    let reversed: Vec<T> = all.iter().rev().cloned().collect();
    for (order, all) in [(Order::Asc, all), (Order::Desc, &reversed)] {
        for (offset, expected) in [
            (0, &all[..2]),
            (2, &all[2..4]),
            (4, &all[4..]),
            (5, &[]),
            (u64::MAX, &[]),
        ] {
            let page = list(page(offset, 2, order))
                .await
                .unwrap_or_else(|e| panic!("{what} {order:?} offset {offset}: {e}"));
            assert_eq!(page.items, expected, "{what} {order:?} offset {offset}");
            assert_eq!(page.total, 5, "{what} {order:?} offset {offset}");
        }
    }
}

/// The R1 and R8 cases of one repository: `filter` keeps five rows of the table, `none` no row.
/// `closed` is the repository on a closed pool, so a refusal on it issued no statement.
async fn assert_lists<R, K>(
    table: &'static str,
    (repo, closed): (&R, &R),
    scope: &R::Scope,
    filter: &R::Filter,
    key: impl Fn(&R::Entity) -> K,
) where
    R: IReadRepository<MariaDb>,
    R::Entity: Clone + PartialEq + Debug,
    K: Ord + Debug,
{
    let all = repo.list_all(None, scope, filter).await.expect("list_all");
    let keys: Vec<K> = all.iter().map(&key).collect();
    assert!(keys.is_sorted(), "{table}: ascending key: {keys:?}");
    assert_intervals(table, &all, |request| async move {
        repo.list(None, scope, filter, &request).await
    })
    .await;
    assert_invalid(
        closed
            .list(None, scope, filter, &page(0, 0, Order::Asc))
            .await,
        table,
        "limit",
        planner_data_mariadb::validation::RULE_LIMIT,
    );
}

/// Runs each statement of `sql` as root (set-up).
async fn seed(env: &Env, sql: &[&str]) {
    for statement in sql {
        root_rows(env, statement).await;
    }
}

#[tokio::test]
async fn r1_r8_every_central_list_pages_by_offset_with_its_total() {
    let env = Env::central().await;
    let closed = env.closed_pool().await;
    macro_rules! repos {
        ($name:ident) => {
            (&$name::new(env.pool.clone()), &$name::new(closed.clone()))
        };
    }
    // No row: total 0 without a count.
    let empty = UserRepository::new(env.pool.clone())
        .list(None, &S, &UserFilter {}, &page(0, 2, Order::Asc))
        .await
        .expect("empty list");
    assert_eq!((empty.items.len(), empty.total), (0, 0));

    // Five users; five rows of user 1 and two of user 2 in each table of a user's rows; five
    // active projects of seven; project 1 with five roles.
    seed(
        &env,
        &[
            "INSERT INTO planner.users (id, idp_subject) SELECT seq, CONCAT('s', seq) FROM planner.seq_1_to_5",
            "INSERT INTO planner.projects (id, name, state) \
             SELECT seq, CONCAT('p', seq), IF(seq IN (2, 4), 'deleting', 'active') FROM planner.seq_1_to_7",
            "INSERT INTO planner.project_roles (project_id, user_id, role) \
             SELECT 1 + (seq > 5), IF(seq > 5, seq - 5, seq), 'viewer' FROM planner.seq_1_to_7",
            "INSERT INTO planner.tokens (id, user_id, kind, access_hash, access_expiresdt, deviceid, issueddt, refresheddt, expiresdt) \
             SELECT seq, 1 + (seq IN (2, 5)), 'login', UNHEX(SHA2(seq, 256)), '2026-12-01 01:00:00', REPEAT('a', 24), \
                    '2026-12-01', '2026-12-01', '2026-12-31' FROM planner.seq_1_to_7",
            "INSERT INTO planner.refresh_credentials (token_id, secret_hash, issueddt) \
             SELECT 1 + (seq IN (2, 5)), UNHEX(SHA2(seq, 256)), '2026-12-01' FROM planner.seq_1_to_7",
            "INSERT INTO planner.auth_codes (code_hash, user_id, kind, deviceid, code_challenge, createddt, expiresdt) \
             SELECT UNHEX(SHA2(seq, 256)), 1 + (seq IN (2, 5)), 'login', REPEAT('a', 24), REPEAT('c', 43), \
                    '2026-12-01', '2026-12-02' FROM planner.seq_1_to_7",
            "INSERT INTO planner.sessions (id_hash, user_id, csrf_token, createddt, lastseendt) \
             SELECT UNHEX(SHA2(seq, 256)), 1 + (seq IN (2, 5)), UNHEX(SHA2(seq, 256)), '2026-12-01', '2026-12-01' \
             FROM planner.seq_1_to_7",
            "INSERT INTO planner.audit_log (createddt, user_id, deviceid, action, entity, entityid) \
             SELECT '2026-12-01', 1, 'GUI', 'create', 'project', seq FROM planner.seq_1_to_5",
        ],
    )
    .await;
    let user = UserId::new(1).expect("id");

    assert_lists("users", repos!(UserRepository), &S, &UserFilter {}, |u| {
        u.id
    })
    .await;
    let active = ProjectFilter {
        state: Some(ProjectState::Active),
    };
    assert_lists("projects", repos!(ProjectRepository), &S, &active, |p| p.id).await;
    let of_project = ProjectRoleFilter {
        project: Some(planner_domain::ids::ProjectId::new(1)),
        user: None,
    };
    assert_lists(
        "project_roles",
        repos!(ProjectRoleRepository),
        &S,
        &of_project,
        |r| r.id,
    )
    .await;
    let of_user = TokenFilter { user: Some(user) };
    assert_lists("tokens", repos!(TokenRepository), &S, &of_user, |t| t.id).await;
    let of_token = RefreshCredentialFilter {
        token: Some(TokenId::new(1).expect("id")),
    };
    assert_lists(
        "refresh_credentials",
        repos!(RefreshCredentialRepository),
        &S,
        &of_token,
        |r| r.id,
    )
    .await;
    assert_lists(
        "auth_codes",
        repos!(AuthCodeRepository),
        &S,
        &AuthCodeFilter { user: Some(user) },
        |c| *c.code_hash().as_bytes(),
    )
    .await;
    assert_lists(
        "sessions",
        repos!(SessionRepository),
        &S,
        &SessionFilter { user: Some(user) },
        |s| *s.id_hash().as_bytes(),
    )
    .await;
    assert_lists(
        "audit_log",
        repos!(CentralAuditLogRepository),
        &S,
        &CentralAuditLogFilter {},
        |e| e.id,
    )
    .await;

    // The active tokens of a user (R1, specific paged method): the five of user 1.
    let (tokens, closed_tokens) = repos!(TokenRepository);
    let now = dt(2026, 12, 21, 0, 0, 0);
    let all = tokens.list_all(None, &S, &of_user).await.expect("tokens");
    assert_intervals("list_active_of_user", &all, |request| async move {
        tokens.list_active_of_user(None, user, now, &request).await
    })
    .await;
    assert_invalid(
        closed_tokens
            .list_active_of_user(None, user, now, &page(0, 0, Order::Asc))
            .await,
        "tokens",
        "limit",
        planner_data_mariadb::validation::RULE_LIMIT,
    );
}

#[tokio::test]
async fn r1_r8_every_project_list_pages_by_offset_with_its_total() {
    let (env, p) = Env::project().await;
    let closed = env.closed_pool().await;
    let db = database(&p);
    macro_rules! repos {
        ($name:ident) => {
            (&$name::new(env.pool.clone()), &$name::new(closed.clone()))
        };
    }
    // Work Items 1–7 are Tasks, five of them of Sprint 1, and 8–14 Issues. Every other table
    // holds five rows its filter keeps, and two it does not where it has a filter.
    let sql = [
        "INSERT INTO @.sprints (id, name, startdt, enddt) SELECT seq, CONCAT('s', seq), '2026-12-01', '2026-12-31' FROM @.seq_1_to_5",
        "INSERT INTO @.releases (id, name) SELECT seq, CONCAT('r', seq) FROM @.seq_1_to_5",
        "INSERT INTO @.tags (id, name) SELECT seq, CONCAT('t', seq) FROM @.seq_1_to_5",
        "INSERT INTO @.work_items (id, kind, title, description, sprint_id) \
         SELECT seq, IF(seq > 7, 'issue', 'task'), 't', 'd', IF(seq IN (2, 5) OR seq > 7, NULL, 1) FROM @.seq_1_to_14",
        "INSERT INTO @.blockings (blocker_id, blocked_id) SELECT seq, 1 + (seq > 12) FROM @.seq_8_to_14",
        "INSERT INTO @.work_item_tags (work_item_id, tag_id) SELECT seq, 1 + (seq > 5) FROM @.seq_1_to_7",
        "INSERT INTO @.comments (work_item_id, kind, text, author_id, createddt) \
         SELECT 1 + (seq IN (2, 5)), 'NOTE', 'x', 1, '2026-12-01' FROM @.seq_1_to_7",
        "INSERT INTO @.boards (id, name) SELECT seq, CONCAT('b', seq) FROM @.seq_1_to_5",
        "INSERT INTO @.board_columns (board_id, kind) SELECT seq, 'open' FROM @.seq_1_to_5",
        "INSERT INTO @.board_columns (board_id, kind) SELECT seq, 'closed' FROM @.seq_1_to_5",
        "INSERT INTO @.board_columns (board_id, kind, tag_id, position) SELECT 1, 'tag', seq, seq FROM @.seq_1_to_3",
        "INSERT INTO @.board_cards (column_id, work_item_id, position) \
         SELECT 1 + (seq > 5), seq, 10 - seq FROM @.seq_1_to_7",
        "INSERT INTO @.audit_log (createddt, user_id, deviceid, action, entity, entityid) \
         SELECT '2026-12-01', 1, 'GUI', 'create', 'tag', seq FROM @.seq_1_to_5",
    ]
    .map(|statement| statement.replace('@', &db));
    // The five boards' open columns take the first five ids, which the cards name.
    seed(&env, &sql.each_ref().map(String::as_str)).await;
    let wi = |id: u32| Some(WorkItemId::new(id).expect("id"));

    assert_lists(
        "sprints",
        repos!(SprintRepository),
        &p,
        &SprintFilter::default(),
        |s| s.id,
    )
    .await;
    assert_lists(
        "releases",
        repos!(ReleaseRepository),
        &p,
        &ReleaseFilter::default(),
        |r| r.id,
    )
    .await;
    assert_lists(
        "tags",
        repos!(TagRepository),
        &p,
        &TagFilter::default(),
        |t| t.id,
    )
    .await;
    let of_sprint = WorkItemFilter {
        sprint: Some(planner_domain::ids::SprintId::new(1)),
        ..WorkItemFilter::default()
    };
    assert_lists(
        "work_items",
        repos!(WorkItemRepository),
        &p,
        &of_sprint,
        |w| w.id,
    )
    .await;
    assert_lists(
        "blockings",
        repos!(BlockingRepository),
        &p,
        &BlockingFilter { involving: wi(1) },
        |b: &Blocking| (b.blocker(), b.blocked()),
    )
    .await;
    assert_lists(
        "work_item_tags",
        repos!(WorkItemTagRepository),
        &p,
        &WorkItemTagFilter {
            wiid: None,
            tag: Some(TagId::new(1)),
        },
        |t: &WorkItemTag| (t.key().wiid, t.key().tag),
    )
    .await;
    assert_lists(
        "comments",
        repos!(CommentRepository),
        &p,
        &CommentFilter { work_item: wi(1) },
        |c| c.id,
    )
    .await;
    assert_lists(
        "boards",
        repos!(BoardRepository),
        &p,
        &BoardFilter {},
        |b| b.id,
    )
    .await;
    assert_lists(
        "board_columns",
        repos!(BoardColumnRepository),
        &p,
        &BoardColumnFilter {
            board: Some(BoardId::new(1)),
        },
        |c| c.id,
    )
    .await;
    assert_lists(
        "board_cards",
        repos!(BoardCardRepository),
        &p,
        &BoardCardFilter {
            column: Some(BoardColumnId::new(1)),
            wiid: None,
        },
        |c| (c.column(), c.wiid()),
    )
    .await;
    assert_lists(
        "audit_log",
        repos!(ProjectAuditLogRepository),
        &p,
        &ProjectAuditLogFilter {},
        |e| e.id,
    )
    .await;

    // The filtered Work Item list (R1, specific paged method).
    let (items, closed_items) = repos!(WorkItemRepository);
    let query = WorkItemQuery {
        conditions: vec![Condition::SprintIs(planner_domain::ids::SprintId::new(1))],
        search: None,
    };
    let all: Vec<WorkItem> = items.list_all(None, &p, &of_sprint).await.expect("items");
    let (project, conditions) = (&p, &query);
    assert_intervals("list_view", &all, |request| async move {
        items.list_view(None, project, conditions, &request).await
    })
    .await;
    assert_invalid(
        closed_items
            .list_view(None, &p, &query, &page(0, 0, Order::Asc))
            .await,
        "work_items",
        "limit",
        planner_data_mariadb::validation::RULE_LIMIT,
    );
}

/// R1, one snapshot: inside one transaction, a row another connection commits between two
/// reads changes neither the items nor the total; a new read sees both.
#[tokio::test]
async fn r1_a_transaction_reads_the_items_and_the_total_of_one_snapshot() {
    let (env, p) = Env::project().await;
    let db = database(&p);
    let insert = format!(
        "INSERT INTO {db}.work_items (kind, title, description) SELECT 'task', 't', 'd' FROM {db}.seq_1_to_3"
    );
    root_rows(&env, &insert).await;
    let repo = WorkItemRepository::new(env.pool.clone());
    let filter = WorkItemFilter::default();
    let query = WorkItemQuery::default();
    // A full page, so that each read issues its count.
    let request = page(0, 2, Order::Desc);

    let mut tx = env.begin().await;
    let list = repo
        .list(Some(&mut tx), &p, &filter, &request)
        .await
        .expect("list");
    let view = repo
        .list_view(Some(&mut tx), &p, &query, &request)
        .await
        .expect("list_view");
    assert_eq!((list.total, view.total), (3, 3));
    root_rows(&env, &insert).await;
    assert_eq!(
        repo.list(Some(&mut tx), &p, &filter, &request)
            .await
            .expect("list again"),
        list
    );
    assert_eq!(
        repo.list_view(Some(&mut tx), &p, &query, &request)
            .await
            .expect("list_view again"),
        view
    );
    env.rollback(tx).await;

    let after = repo
        .list(None, &p, &filter, &request)
        .await
        .expect("new snapshot");
    assert_eq!(after.total, 6);
    assert_ne!(after.items, list.items);
}

/// R8: every row in one call, beyond the largest page.
#[tokio::test]
async fn r8_list_all_returns_every_row_beyond_one_page() {
    let (env, p) = Env::project().await;
    let db = database(&p);
    root_rows(
        &env,
        &format!("INSERT INTO {db}.tags (name) SELECT CONCAT('t', seq) FROM {db}.seq_1_to_450"),
    )
    .await;
    let tags = TagRepository::new(env.pool.clone())
        .list_all(None, &p, &TagFilter::default())
        .await
        .expect("list_all");
    assert_eq!(tags.len(), 450);
    assert!(tags.is_sorted_by(|a, b| a.id < b.id));
}

/// TOQ-057: the unfiltered counts of `audit_log` (project and central) and `work_items` read a
/// secondary index only, never the whole rows.
#[tokio::test]
async fn toq_057_the_unfiltered_counts_read_a_secondary_index() {
    let (env, p) = Env::project().await;
    let db = database(&p);
    seed(
        &env,
        &[
            &format!(
                "INSERT INTO {db}.work_items (kind, title, description) \
                 SELECT 'task', CONCAT('t', seq), REPEAT('d', 500) FROM {db}.seq_1_to_5000"
            ),
            &format!(
                "INSERT INTO {db}.audit_log (createddt, user_id, deviceid, action, entity, entityid) \
                 SELECT '2026-12-01', 1, 'GUI', 'create', 'tag', seq FROM {db}.seq_1_to_5000"
            ),
            "INSERT INTO planner.audit_log (createddt, user_id, deviceid, action, entity, entityid) \
             SELECT '2026-12-01', 1, 'GUI', 'create', 'project', seq FROM planner.seq_1_to_5000",
        ],
    )
    .await;
    for table in [
        // The project log is not counted whole any more (D34).
        format!("{db}.`work_items`"),
        "`planner`.`audit_log`".to_owned(),
    ] {
        root_rows(&env, &format!("ANALYZE TABLE {table}")).await;
        let mut plans = vec![format!(
            "EXPLAIN SELECT CAST(COUNT(*) AS UNSIGNED) FROM {table} AS t"
        )];
        if table.contains("work_items") {
            // The statement of `list_view` with an empty query.
            plans.push(format!(
                "EXPLAIN SELECT CAST(COUNT(*) AS UNSIGNED) FROM {table} AS w WHERE TRUE"
            ));
        }
        for explain in plans {
            let plan = root_rows(&env, &explain).await;
            println!("TOQ-057 {explain}: {plan:?}");
            // EXPLAIN columns: id, select_type, table, type, possible_keys, key, key_len, ref,
            // rows, Extra.
            assert_eq!(plan.len(), 1, "{plan:?}");
            let key = plan[0][5].clone().unwrap_or_default();
            assert!(!key.is_empty() && key != "PRIMARY", "secondary: {plan:?}");
            let extra = plan[0][9].clone().unwrap_or_default();
            assert!(extra.contains("Using index"), "index only: {plan:?}");
        }
    }
}
