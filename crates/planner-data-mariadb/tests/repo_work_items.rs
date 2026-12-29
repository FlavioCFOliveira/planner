//! `WorkItemRepository` on the real storage (task #45; DA3, T2, LA16, LA19; BR-CLS-001,
//! FR-SPR-009, FR-REL-005, FR-WI-021).

#![allow(
    clippy::too_many_lines,
    reason = "each test is one storage scenario, read top to bottom"
)]

mod support_repo;

use planner_data::capabilities::{
    ICreateRepository, IDeleteRepository, IReadRepository, IUpdateRepository,
};
use planner_data::error::ForeignKeyKind;
use planner_data::page::{LockMode, Order, PageRequest};
use planner_data::query::{Condition, WorkItemQuery};
use planner_data::repositories::{
    AssignedTo, AssignedWorkItem, IWorkItemRepository, OutlineScope, WorkItemFilter,
    WorkItemOutline,
};
use planner_data_mariadb::repositories::project::WorkItemRepository;
use planner_data_mariadb::validation::{RULE_DATE_RANGE, RULE_LIMIT};
use planner_domain::entities::{NewWorkItem, ParentRef, WorkItem};
use planner_domain::enums::WorkItemKind;
use planner_domain::ids::{ReleaseId, SprintId, UserId, WorkItemId};
use planner_domain::values::{LongText, Title};
use support_repo::{
    Env, MEDIUMINT_MAX, assert_empty, assert_fk, assert_invalid, assert_other, create_release,
    create_sprint, create_work_item, database, date, dt_ms, new_work_item, root_rows,
    set_auto_increment,
};

#[allow(
    clippy::unnecessary_wraps,
    reason = "every caller passes it where an `Option<ParentRef>` is expected"
)]
fn parent(id: WorkItemId, kind: WorkItemKind) -> Option<ParentRef> {
    Some(ParentRef { id, kind })
}

fn ids(items: &[WorkItem]) -> Vec<WorkItemId> {
    items.iter().map(|w| w.id).collect()
}

fn page(offset: u64, limit: u16, order: Order) -> PageRequest {
    PageRequest {
        offset,
        limit,
        order,
    }
}

fn restore(
    id: WorkItemId,
    kind: WorkItemKind,
    parent: Option<ParentRef>,
    sprint: Option<SprintId>,
    release: Option<ReleaseId>,
) -> WorkItem {
    WorkItem::restore(
        id,
        kind,
        Title::new("t").expect("valid"),
        LongText::new("d").expect("valid"),
        parent,
        None,
        None,
        None,
        None,
        sprint,
        release,
        None,
    )
}

#[tokio::test]
async fn read_create_update_delete_filters_and_list_all() {
    let (env, p) = Env::project().await;
    let repo = WorkItemRepository::new(env.pool.clone());
    let sprint = create_sprint(&env, &p, "S").await;
    let release = create_release(&env, &p, "R").await;
    let create = |new: NewWorkItem| {
        let repo = repo.clone();
        let p = p.clone();
        async move { repo.create(None, &p, &new).await.expect("create") }
    };

    let epic = create(new_work_item(
        WorkItemKind::Epic,
        "epic",
        None,
        None,
        Some(release),
    ))
    .await;
    let feature = create(new_work_item(
        WorkItemKind::Feature,
        "feature",
        parent(epic, WorkItemKind::Epic),
        None,
        None,
    ))
    .await;
    let story = create(new_work_item(
        WorkItemKind::UserStory,
        "story",
        parent(feature, WorkItemKind::Feature),
        Some(sprint),
        Some(release),
    ))
    .await;
    let full = NewWorkItem::new(
        WorkItemKind::Task,
        Title::new(&"T".repeat(200)).expect("200 characters"),
        LongText::new("ação 日本").expect("valid"),
        parent(story, WorkItemKind::UserStory),
        Some(date(2026, 12, 1)),
        Some(date(2026, 12, 9)),
        Some(dt_ms(2026, 12, 1, (8, 30, 0), 0)),
        Some(sprint),
        None,
        None,
    )
    .expect("valid");
    let task = create(full.clone()).await;
    let issue = create(new_work_item(
        WorkItemKind::Issue,
        "issue",
        None,
        Some(sprint),
        None,
    ))
    .await;

    let got = repo
        .get(None, &p, &task)
        .await
        .expect("get")
        .expect("exists");
    assert_eq!(got.kind(), WorkItemKind::Task);
    assert_eq!(got.title.as_str(), "T".repeat(200));
    assert_eq!(got.desc.as_str(), "ação 日本");
    assert_eq!(got.parent(), parent(story, WorkItemKind::UserStory));
    assert_eq!(
        (got.planstart, got.planend, got.starteddt),
        (full.planstart(), full.planend(), full.starteddt())
    );
    assert_eq!(
        (got.closeddt(), got.sprint(), got.release()),
        (None, Some(sprint), None)
    );
    let missing = WorkItemId::new(9_999).expect("in range");
    assert!(repo.get(None, &p, &missing).await.expect("get").is_none());
    assert!(repo.exists(None, &p, &issue).await.expect("exists"));
    assert!(!repo.exists(None, &p, &missing).await.expect("exists"));

    // Foreign keys.
    assert_fk(
        repo.create(
            None,
            &p,
            &new_work_item(WorkItemKind::Task, "t", None, Some(SprintId::new(99)), None),
        )
        .await,
        "fk_work_items_sprint",
        ForeignKeyKind::Missing,
    );
    assert_fk(
        repo.create(
            None,
            &p,
            &new_work_item(
                WorkItemKind::Task,
                "t",
                None,
                None,
                Some(ReleaseId::new(99)),
            ),
        )
        .await,
        "fk_work_items_release",
        ForeignKeyKind::Missing,
    );
    // The composite parent key (id, kind) must exist: a wrong kind is a missing parent.
    assert_fk(
        repo.create(
            None,
            &p,
            &new_work_item(
                WorkItemKind::Task,
                "t",
                parent(feature, WorkItemKind::UserStory),
                None,
                None,
            ),
        )
        .await,
        "fk_work_items_parent",
        ForeignKeyKind::Missing,
    );

    // Update through the domain methods, then close and reopen.
    let mut changed = got.clone();
    changed.title = Title::new("renamed").expect("valid");
    changed.set_sprint(None).expect("sprint");
    changed.set_release(Some(release)).expect("release");
    changed
        .close(dt_ms(2026, 12, 10, (17, 0, 0), 0))
        .expect("close");
    assert!(repo.update(None, &p, &changed).await.expect("update"));
    assert!(
        repo.update(None, &p, &changed)
            .await
            .expect("unchanged update")
    );
    assert_eq!(
        repo.get(None, &p, &task).await.expect("get").as_ref(),
        Some(&changed)
    );
    let mut reopened = changed.clone();
    reopened.reopen().expect("reopen");
    assert!(repo.update(None, &p, &reopened).await.expect("reopen"));
    assert!(repo.update(None, &p, &changed).await.expect("close again"));
    assert!(
        !repo
            .update(
                None,
                &p,
                &restore(missing, WorkItemKind::Task, None, None, None)
            )
            .await
            .expect("update missing")
    );

    // Filters (task is closed, in the Release, no Sprint).
    let filtered = |filter: WorkItemFilter| {
        let repo = repo.clone();
        let p = p.clone();
        async move {
            ids(&repo
                .list(None, &p, &filter, &page(0, 50, Order::Asc))
                .await
                .expect("list")
                .items)
        }
    };
    // The view conditions (layered-architecture.md Work Item query), through `list_view`.
    let viewed = |conditions: Vec<Condition>| {
        let repo = repo.clone();
        let p = p.clone();
        async move {
            let query = WorkItemQuery {
                conditions,
                search: None,
            };
            ids(&repo
                .list_view(None, &p, &query, &page(0, 50, Order::Asc))
                .await
                .expect("list")
                .items)
        }
    };
    assert_eq!(
        filtered(WorkItemFilter {
            sprint: Some(sprint),
            ..WorkItemFilter::default()
        })
        .await,
        [story, issue]
    );
    assert_eq!(
        filtered(WorkItemFilter {
            release: Some(release),
            ..WorkItemFilter::default()
        })
        .await,
        [epic, story, task]
    );
    assert_eq!(
        viewed(vec![Condition::ReleaseIs(release), Condition::Open]).await,
        [epic, story]
    );
    assert_eq!(
        filtered(WorkItemFilter {
            parent: Some(story),
            ..WorkItemFilter::default()
        })
        .await,
        [task]
    );
    assert_eq!(
        viewed(vec![Condition::KindIn(vec![WorkItemKind::Issue])]).await,
        [issue]
    );
    assert_eq!(
        viewed(vec![Condition::Open]).await,
        [epic, feature, story, issue]
    );

    // Pages and list_all.
    let first = repo
        .list(
            None,
            &p,
            &WorkItemFilter::default(),
            &page(0, 2, Order::Asc),
        )
        .await
        .expect("page");
    assert_eq!((ids(&first.items), first.total), (vec![epic, feature], 5));
    let desc = repo
        .list(
            None,
            &p,
            &WorkItemFilter::default(),
            &page(3, 5, Order::Desc),
        )
        .await
        .expect("page");
    assert_eq!((ids(&desc.items), desc.total), (vec![feature, epic], 5));
    assert_invalid(
        repo.list(
            None,
            &p,
            &WorkItemFilter::default(),
            &page(0, 0, Order::Asc),
        )
        .await,
        "work_items",
        "limit",
        RULE_LIMIT,
    );
    assert_eq!(
        ids(&repo
            .list_all(None, &p, &WorkItemFilter::default())
            .await
            .expect("all")),
        [epic, feature, story, task, issue]
    );
    assert_eq!(
        ids(&repo
            .list_all(
                None,
                &p,
                &WorkItemFilter {
                    sprint: Some(sprint),
                    ..WorkItemFilter::default()
                }
            )
            .await
            .expect("all")),
        [story, issue]
    );

    // Delete: a parent with children is referenced; clearing the children's parent frees it.
    assert_fk(
        repo.delete(None, &p, &feature).await,
        "fk_work_items_parent",
        ForeignKeyKind::Referenced,
    );
    repo.clear_parent_of_children(None, &p, feature)
        .await
        .expect("clear parent");
    assert_eq!(
        repo.get(None, &p, &story)
            .await
            .expect("get")
            .expect("exists")
            .parent(),
        None
    );
    assert!(repo.delete(None, &p, &feature).await.expect("delete"));
    assert!(!repo.delete(None, &p, &feature).await.expect("delete again"));
}

#[tokio::test]
async fn locking_methods_and_transactions() {
    let (env, p) = Env::project().await;
    let repo = WorkItemRepository::new(env.pool.clone());
    let sprint = create_sprint(&env, &p, "S").await;
    let release = create_release(&env, &p, "R").await;
    let story = repo
        .create(
            None,
            &p,
            &new_work_item(
                WorkItemKind::UserStory,
                "s",
                None,
                Some(sprint),
                Some(release),
            ),
        )
        .await
        .expect("create");
    let mut children = Vec::new();
    for _ in 0..3 {
        children.push(
            repo.create(
                None,
                &p,
                &new_work_item(
                    WorkItemKind::Task,
                    "t",
                    parent(story, WorkItemKind::UserStory),
                    Some(sprint),
                    Some(release),
                ),
            )
            .await
            .expect("create"),
        );
    }
    // Close the middle child: the lock methods return open Work Items only.
    let mut closed_child = repo
        .get(None, &p, &children[1])
        .await
        .expect("get")
        .expect("exists");
    closed_child
        .close(dt_ms(2026, 12, 1, (0, 0, 0), 0))
        .expect("close");
    assert!(repo.update(None, &p, &closed_child).await.expect("update"));

    let mut tx = env.begin().await;
    assert_eq!(
        repo.lock_open_children(&mut tx, &p, story, LockMode::Shared)
            .await
            .expect("children"),
        [children[0], children[2]]
    );
    assert_eq!(
        repo.lock_open_of_sprint(&mut tx, &p, sprint, LockMode::Exclusive)
            .await
            .expect("of sprint"),
        [story, children[0], children[2]]
    );
    assert_eq!(
        repo.lock_open_of_release(&mut tx, &p, release, LockMode::Shared)
            .await
            .expect("of release"),
        [story, children[0], children[2]]
    );
    support_repo::assert_empty(
        &repo
            .lock_open_children(&mut tx, &p, children[0], LockMode::Exclusive)
            .await
            .expect("no children"),
    );
    assert_eq!(
        ids(&repo
            .list_locked(
                &mut tx,
                &p,
                &WorkItemFilter {
                    parent: Some(story),
                    ..WorkItemFilter::default()
                },
                LockMode::Exclusive
            )
            .await
            .expect("list locked")),
        children,
        "parent selects every child, open and closed"
    );
    assert!(
        repo.get_locked(&mut tx, &p, &story, LockMode::Exclusive)
            .await
            .expect("get locked")
            .is_some()
    );
    repo.clear_parent_of_children(Some(&mut tx), &p, story)
        .await
        .expect("clear in tx");
    support_repo::assert_empty(
        &repo
            .list_all(
                Some(&mut tx),
                &p,
                &WorkItemFilter {
                    parent: Some(story),
                    ..WorkItemFilter::default()
                },
            )
            .await
            .expect("all"),
    );
    env.rollback(tx).await;
    assert_eq!(
        ids(&repo
            .list_all(
                None,
                &p,
                &WorkItemFilter {
                    parent: Some(story),
                    ..WorkItemFilter::default()
                }
            )
            .await
            .expect("all")),
        children,
        "rolled back"
    );
}

#[tokio::test]
async fn column_and_row_rules_are_checked_before_any_statement() {
    let (env, p) = Env::project().await;
    let repo = WorkItemRepository::new(env.pool.clone());
    let closed = WorkItemRepository::new(env.closed_pool().await);
    let sprint = create_sprint(&env, &p, "S").await;
    let release = create_release(&env, &p, "R").await;
    let epic = repo
        .create(
            None,
            &p,
            &new_work_item(WorkItemKind::Epic, "e", None, None, None),
        )
        .await
        .expect("create");
    let task = repo
        .create(
            None,
            &p,
            &new_work_item(WorkItemKind::Task, "t", None, None, None),
        )
        .await
        .expect("create");

    // DATE / DATETIME boundaries.
    let mut bounds = repo
        .get(None, &p, &task)
        .await
        .expect("get")
        .expect("exists");
    bounds.planstart = Some(date(1000, 1, 1));
    bounds.planend = Some(date(9999, 12, 31));
    bounds.starteddt = Some(dt_ms(1000, 1, 1, (0, 0, 0), 0));
    bounds
        .close(dt_ms(9999, 12, 31, (23, 59, 59), 0))
        .expect("close");
    assert!(repo.update(None, &p, &bounds).await.expect("bounds"));
    assert_eq!(
        repo.get(None, &p, &task).await.expect("get").as_ref(),
        Some(&bounds)
    );

    // Rows the domain constructors refuse but `restore` builds: the row rules refuse them.
    let epic_in_sprint = restore(epic, WorkItemKind::Epic, None, Some(sprint), None);
    let issue_in_release = restore(task, WorkItemKind::Issue, None, None, Some(release));
    let wrong_parent = restore(
        task,
        WorkItemKind::Task,
        parent(epic, WorkItemKind::Epic),
        None,
        None,
    );
    let mut early = repo
        .get(None, &p, &task)
        .await
        .expect("get")
        .expect("exists");
    early.planstart = Some(date(999, 12, 31));
    let mut early_start = repo
        .get(None, &p, &task)
        .await
        .expect("get")
        .expect("exists");
    early_start.starteddt = Some(dt_ms(999, 1, 1, (0, 0, 0), 0));
    for r in [&repo, &closed] {
        assert_invalid(
            r.update(None, &p, &epic_in_sprint).await,
            "work_items",
            "sprint_id",
            "ck_work_items_sprint_kind",
        );
        assert_invalid(
            r.update(None, &p, &issue_in_release).await,
            "work_items",
            "release_id",
            "ck_work_items_release_kind",
        );
        assert_invalid(
            r.update(None, &p, &wrong_parent).await,
            "work_items",
            "parent_kind",
            "ck_work_items_hierarchy",
        );
        assert_invalid(
            r.update(None, &p, &early).await,
            "work_items",
            "planstart",
            RULE_DATE_RANGE,
        );
        assert_invalid(
            r.update(None, &p, &early_start).await,
            "work_items",
            "starteddt",
            RULE_DATE_RANGE,
        );
    }
    assert_other(closed.get(None, &p, &task).await);
}

#[tokio::test]
async fn mediumint_ids_above_255_round_trip() {
    let (env, p) = Env::project().await;
    let repo = WorkItemRepository::new(env.pool.clone());
    set_auto_increment(&env, &database(&p), "work_items", MEDIUMINT_MAX - 1).await;
    let story = repo
        .create(
            None,
            &p,
            &new_work_item(WorkItemKind::UserStory, "s", None, None, None),
        )
        .await
        .expect("create");
    let task = repo
        .create(
            None,
            &p,
            &new_work_item(
                WorkItemKind::Task,
                "t",
                parent(story, WorkItemKind::UserStory),
                None,
                None,
            ),
        )
        .await
        .expect("create");
    assert_eq!(
        (story.get(), task.get()),
        (MEDIUMINT_MAX - 1, MEDIUMINT_MAX)
    );
    let got = repo
        .get(None, &p, &task)
        .await
        .expect("get")
        .expect("exists");
    assert_eq!(got.parent(), parent(story, WorkItemKind::UserStory));
    let page = repo
        .list(
            None,
            &p,
            &WorkItemFilter::default(),
            &page(0, 1, Order::Asc),
        )
        .await
        .expect("list");
    assert_eq!(ids(&page.items), [story]);
    let mut tx = env.begin().await;
    assert_eq!(
        repo.lock_open_children(&mut tx, &p, story, LockMode::Shared)
            .await
            .expect("children"),
        [task]
    );
    env.rollback(tx).await;
}

/// The outline the business layer asks for: no Issue, no title of a closed Work Item.
const TREE: OutlineScope<'static> = OutlineScope {
    without: &[WorkItemKind::Issue],
    closed_titles: false,
};

/// `list_outline` (layered-architecture.md Work Item outline; testing.md Work Item outline):
/// every Work Item of the scope in ascending id, `closed` and `parent` as stored, the titles the
/// scope asks for; ids above 255 (MEDIUMINT).
#[tokio::test]
async fn list_outline_reads_the_kinds_and_the_titles_of_its_scope() {
    let (env, p) = Env::project().await;
    let repo = WorkItemRepository::new(env.pool.clone());
    set_auto_increment(&env, &database(&p), "work_items", 300).await;
    let create = |new: NewWorkItem| {
        let repo = repo.clone();
        let p = p.clone();
        async move { repo.create(None, &p, &new).await.expect("create") }
    };
    let close = |id: WorkItemId| {
        let repo = repo.clone();
        let p = p.clone();
        async move {
            let mut item = repo.get(None, &p, &id).await.expect("get").expect("exists");
            item.close(dt_ms(2026, 12, 3, (10, 0, 0), 0))
                .expect("close");
            assert!(repo.update(None, &p, &item).await.expect("update"));
        }
    };
    assert_eq!(
        repo.list_outline(None, &p, TREE).await.expect("empty"),
        Vec::<WorkItemOutline>::new()
    );
    let epic = create(new_work_item(WorkItemKind::Epic, "epic", None, None, None)).await;
    let issue = create(new_work_item(
        WorkItemKind::Issue,
        "issue",
        None,
        None,
        None,
    ))
    .await;
    let feature = create(new_work_item(
        WorkItemKind::Feature,
        "feature",
        parent(epic, WorkItemKind::Epic),
        None,
        None,
    ))
    .await;
    let story = create(new_work_item(
        WorkItemKind::UserStory,
        "story",
        parent(feature, WorkItemKind::Feature),
        None,
        None,
    ))
    .await;
    let done = create(new_work_item(
        WorkItemKind::Task,
        "done",
        parent(story, WorkItemKind::UserStory),
        None,
        None,
    ))
    .await;
    let spike = create(new_work_item(
        WorkItemKind::Spike,
        "spike",
        None,
        None,
        None,
    ))
    .await;
    close(done).await;
    assert!(issue.get() > 255 && epic.get() >= 300);

    let outline = |id, kind, parent: Option<WorkItemId>, title: Option<&str>| WorkItemOutline {
        id,
        kind,
        parent,
        closed: title.is_none(),
        title: title.map(|t| Title::new(t).expect("title")),
    };
    let expected = vec![
        outline(epic, WorkItemKind::Epic, None, Some("epic")),
        outline(feature, WorkItemKind::Feature, Some(epic), Some("feature")),
        outline(story, WorkItemKind::UserStory, Some(feature), Some("story")),
        outline(done, WorkItemKind::Task, Some(story), None),
        outline(spike, WorkItemKind::Spike, None, Some("spike")),
    ];
    assert_eq!(
        repo.list_outline(None, &p, TREE).await.expect("outline"),
        expected
    );
    // Inside a transaction, the same rows.
    let mut tx = env.begin().await;
    assert_eq!(
        repo.list_outline(Some(&mut tx), &p, TREE)
            .await
            .expect("in tx"),
        expected
    );
    env.rollback(tx).await;

    // Another scope: every kind, and the titles of closed Work Items.
    let everything = repo
        .list_outline(
            None,
            &p,
            OutlineScope {
                without: &[],
                closed_titles: true,
            },
        )
        .await
        .expect("outline");
    let titles: Vec<_> = everything
        .iter()
        .map(|row| (row.id, row.title.as_ref().map(Title::as_str)))
        .collect();
    assert_eq!(
        titles,
        [
            (epic, Some("epic")),
            (issue, Some("issue")),
            (feature, Some("feature")),
            (story, Some("story")),
            (done, Some("done")),
            (spike, Some("spike")),
        ]
    );
}

/// `list_assigned` (layered-architecture.md Assigned Work Items; FR-SPR-030…033, FR-REL-027):
/// every Work Item of the Sprint or the Release, open and closed, in ascending id, more than any
/// page holds, with the assignee as stored; none of another target; empty for an unknown one.
#[tokio::test]
async fn list_assigned_reads_every_row_of_a_sprint_or_a_release() {
    let (env, p) = Env::project().await;
    let repo = WorkItemRepository::new(env.pool.clone());
    let sprint = create_sprint(&env, &p, "S").await;
    let release = create_release(&env, &p, "R").await;
    let targets = [AssignedTo::Sprint(sprint), AssignedTo::Release(release)];
    for to in targets {
        assert_eq!(
            repo.list_assigned(None, &p, to).await.expect("empty"),
            Vec::<AssignedWorkItem>::new()
        );
    }
    let user = UserId::new(MEDIUMINT_MAX).expect("user id");
    let create = |kind, title: &str, to: Option<AssignedTo>, assignee: Option<UserId>| {
        let new = NewWorkItem::new(
            kind,
            Title::new(title).expect("title"),
            LongText::new("d").expect("text"),
            None,
            None,
            None,
            None,
            to.and_then(|to| match to {
                AssignedTo::Sprint(id) => Some(id),
                AssignedTo::Release(_) => None,
            }),
            to.and_then(|to| match to {
                AssignedTo::Sprint(_) => None,
                AssignedTo::Release(id) => Some(id),
            }),
            assignee,
        )
        .expect("valid");
        let (repo, p) = (repo.clone(), p.clone());
        async move { repo.create(None, &p, &new).await.expect("create") }
    };
    create(WorkItemKind::Task, "none", None, None).await;
    let mut expected = Vec::new();
    for to in targets {
        let open = create(WorkItemKind::UserStory, "open", Some(to), Some(user)).await;
        let closed = create(WorkItemKind::Defect, "closed", Some(to), None).await;
        let mut item = repo
            .get(None, &p, &closed)
            .await
            .expect("get")
            .expect("exists");
        item.close(dt_ms(2026, 12, 3, (10, 0, 0), 0))
            .expect("close");
        assert!(repo.update(None, &p, &item).await.expect("update"));
        let last = create(WorkItemKind::Task, "last", Some(to), None).await;
        let row = |id, kind, title: &str, closed, assignee| AssignedWorkItem {
            id,
            kind,
            title: Title::new(title).expect("title"),
            closed,
            assignee,
        };
        expected.push([
            row(open, WorkItemKind::UserStory, "open", false, Some(user)),
            row(closed, WorkItemKind::Defect, "closed", true, None),
            row(last, WorkItemKind::Task, "last", false, None),
        ]);
    }
    for (to, want) in targets.into_iter().zip(&expected) {
        assert_eq!(
            repo.list_assigned(None, &p, to).await.expect("assigned"),
            *want
        );
        // Inside a transaction, the same rows.
        let mut tx = env.begin().await;
        assert_eq!(
            repo.list_assigned(Some(&mut tx), &p, to)
                .await
                .expect("in tx"),
            *want
        );
        env.rollback(tx).await;
    }
    for unknown in [
        AssignedTo::Sprint(SprintId::new(u16::MAX)),
        AssignedTo::Release(ReleaseId::new(u16::MAX)),
    ] {
        assert_eq!(
            repo.list_assigned(None, &p, unknown)
                .await
                .expect("unknown"),
            Vec::<AssignedWorkItem>::new()
        );
    }

    // 300 of 5,000 more rows in each target: read whole, through the target's index.
    let db = database(&p);
    root_rows(
        &env,
        &format!(
            "INSERT INTO {db}.work_items (kind, title, description, sprint_id, release_id) \
             SELECT 'task', CONCAT('bulk ', seq), 'd', IF(seq <= 300, {}, NULL), \
             IF(seq > 4700, {}, NULL) FROM {db}.seq_1_to_5000",
            sprint.get(),
            release.get()
        ),
    )
    .await;
    root_rows(&env, &format!("ANALYZE TABLE {db}.work_items")).await;
    for (to, column, index, id) in [
        (
            targets[0],
            "sprint_id",
            "ix_work_items_sprint",
            sprint.get(),
        ),
        (
            targets[1],
            "release_id",
            "ix_work_items_release",
            release.get(),
        ),
    ] {
        let rows = repo.list_assigned(None, &p, to).await.expect("bulk");
        assert_eq!(rows.len(), 303, "{column}");
        assert!(rows.is_sorted_by_key(|row| row.id), "{column}");
        // EXPLAIN columns: id, select_type, table, type, possible_keys, key, key_len, ref, rows,
        // Extra.
        let plan = root_rows(
            &env,
            &format!(
                "EXPLAIN SELECT `id`, `kind`, `title`, `closeddt` IS NOT NULL AS `closed`, \
                 `assignee_id` FROM {db}.`work_items` WHERE `{column}` = {id} ORDER BY `id`"
            ),
        )
        .await;
        println!("list_assigned by {column}: {plan:?}");
        assert_eq!(plan.len(), 1, "{plan:?}");
        assert_eq!(plan[0][5].as_deref(), Some(index), "{plan:?}");
    }
}

/// The Work Items of a set of ids: each existing one once, whole, in ascending id.
#[tokio::test]
async fn list_by_ids_gives_the_existing_rows_in_id_order() {
    let (env, p) = Env::project().await;
    let repo = WorkItemRepository::new(env.pool.clone());
    let first = create_work_item(&env, &p, WorkItemKind::Issue).await;
    let second = create_work_item(&env, &p, WorkItemKind::Task).await;
    let gone = WorkItemId::new(second.get() + 1).expect("in range");
    let found = repo
        .list_by_ids(None, &p, &[second, gone, first, second])
        .await
        .expect("by ids");
    let mut expected = Vec::new();
    for id in [first, second] {
        expected.push(repo.get(None, &p, &id).await.expect("get").expect("exists"));
    }
    assert_eq!(found, expected);
    let none = repo.list_by_ids(None, &p, &[]).await.expect("no id");
    assert_empty(&none);
}

/// The Gantt chart reads the Work Items with a date, of the filter given, and nothing else of them;
/// `count_view` gives the total of `list_view`, whatever the page.
#[tokio::test]
async fn list_dated_and_count_view() {
    let (env, p) = Env::project().await;
    let repo = WorkItemRepository::new(env.pool.clone());
    let sprint = create_sprint(&env, &p, "S").await;
    let mut ids = Vec::new();
    for n in 0..6_u32 {
        let id = create_work_item(&env, &p, WorkItemKind::Task).await;
        let mut item = repo.get(None, &p, &id).await.expect("get").expect("exists");
        match n {
            0 => item.planstart = Some(date(2026, 1, 2)),
            1 => item.planend = Some(date(2026, 1, 3)),
            2 => item.starteddt = Some(dt_ms(2026, 1, 4, (1, 2, 3), 456)),
            3 => item
                .close(dt_ms(2026, 1, 5, (1, 2, 3), 789))
                .expect("close"),
            _ => {}
        }
        if n % 2 == 0 {
            item.set_sprint(Some(sprint)).expect("assign");
        }
        assert!(repo.update(None, &p, &item).await.expect("update"));
        ids.push(id);
    }
    let dated = async |filter: WorkItemFilter| {
        repo.list_dated(None, &p, &filter)
            .await
            .expect("the dated Work Items")
    };
    let all = dated(WorkItemFilter::default()).await;
    assert_eq!(all.iter().map(|w| w.id).collect::<Vec<_>>(), ids[..4]);
    for row in &all {
        let item = repo
            .get(None, &p, &row.id)
            .await
            .expect("get")
            .expect("exists");
        assert_eq!(
            (
                &row.title,
                row.planstart,
                row.planend,
                row.starteddt,
                row.closeddt
            ),
            (
                &item.title,
                item.planstart,
                item.planend,
                item.starteddt,
                item.closeddt()
            )
        );
    }
    let of_sprint = dated(WorkItemFilter {
        sprint: Some(sprint),
        ..WorkItemFilter::default()
    })
    .await;
    assert_eq!(
        of_sprint.iter().map(|w| w.id).collect::<Vec<_>>(),
        [ids[0], ids[2]]
    );

    for (conditions, want) in [
        (vec![], 6),
        (vec![Condition::Open], 5),
        (vec![Condition::Closed], 1),
        (
            vec![Condition::Open, Condition::KindIn(vec![WorkItemKind::Task])],
            5,
        ),
        (
            vec![
                Condition::Closed,
                Condition::KindIn(vec![WorkItemKind::Epic]),
            ],
            0,
        ),
        (vec![Condition::Closed, Condition::SprintIs(sprint)], 0),
    ] {
        let query = WorkItemQuery {
            conditions,
            search: None,
        };
        let count = repo.count_view(None, &p, &query).await.expect("count");
        assert_eq!(count, want, "{query:?}");
    }
    let empty_list = WorkItemQuery {
        conditions: vec![Condition::KindIn(Vec::new())],
        search: None,
    };
    assert!(repo.count_view(None, &p, &empty_list).await.is_err());
}

/// D35 (rmp #304): the total of the open Work Items is read from `ix_work_items_state` at every request,
/// not only at the first of a connection. Without the index named, the second execution of the two
/// statements of the list reads the whole table.
#[tokio::test]
async fn the_open_total_keeps_its_index_when_the_list_is_read_again() {
    let (env, p) = Env::project().await;
    let repo = WorkItemRepository::new(env.pool.clone());
    // Enough rows for a scan to be the cheaper way once the index does not cover the count.
    let mut tx = env.begin().await;
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "INSERT INTO `planner_{}`.`work_items` (`kind`, `title`, `description`) \
         WITH RECURSIVE n (i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 900) \
         SELECT 'task', 'T', REPEAT('d', 200) FROM n",
        p.as_str()
    )))
    .execute(&mut *tx)
    .await
    .expect("insert");
    for conditions in [
        vec![Condition::Open],
        vec![
            Condition::Open,
            Condition::KindIn(vec![WorkItemKind::Task, WorkItemKind::Epic]),
        ],
    ] {
        let query = WorkItemQuery {
            conditions,
            search: None,
        };
        let page = PageRequest {
            limit: 2,
            offset: 0,
            order: Order::Asc,
        };
        for execution in 0..3 {
            let before = rows_scanned(&mut tx).await;
            let read = repo.list_view(Some(&mut tx), &p, &query, &page).await;
            assert_eq!(read.expect("list").total, 900);
            // Reading the status scans a few rows itself, the same number each time.
            let after = rows_scanned(&mut tx).await;
            let own = rows_scanned(&mut tx).await - after;
            assert_eq!(after - before, own, "execution {execution}: {query:?}");
        }
    }
    env.rollback(tx).await;
}

/// The rows this session has read by scanning tables.
async fn rows_scanned(tx: &mut support_repo::Tx) -> u64 {
    let (_, rows): (String, String) =
        sqlx::query_as("SHOW SESSION STATUS LIKE 'Handler_read_rnd_next'")
            .fetch_one(&mut **tx)
            .await
            .expect("read the status");
    rows.parse().expect("a number")
}
