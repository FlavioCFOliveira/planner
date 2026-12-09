//! `WorkItemTagRepository` on the real storage (task #45; DA3, T2, LA16, LA19).

#![allow(
    clippy::too_many_lines,
    reason = "each test is one storage scenario, read top to bottom"
)]

mod support_repo;

use planner_data::capabilities::{ICreateRepository, IDeleteRepository, IReadRepository};
use planner_data::error::ForeignKeyKind;
use planner_data::page::{LockMode, Order, PageRequest};
use planner_data::repositories::{IWorkItemTagRepository, WorkItemTagFilter};
use planner_data_mariadb::repositories::project::{TagRepository, WorkItemTagRepository};
use planner_data_mariadb::validation::RULE_LIMIT;
use planner_domain::entities::{WorkItemTag, WorkItemTagKey};
use planner_domain::enums::WorkItemKind;
use planner_domain::ids::{TagId, WorkItemId};
use support_repo::{
    Env, MEDIUMINT_MAX, assert_fk, assert_invalid, assert_other, assert_unique, create_tag,
    create_work_item, database, set_auto_increment,
};

fn key(wiid: WorkItemId, tag: TagId) -> WorkItemTagKey {
    WorkItemTagKey { wiid, tag }
}

fn keys(items: &[WorkItemTag]) -> Vec<WorkItemTagKey> {
    items.iter().map(WorkItemTag::key).collect()
}

fn page(after: Option<WorkItemTagKey>, limit: u16, order: Order) -> PageRequest<WorkItemTagKey> {
    PageRequest {
        after,
        limit,
        order,
    }
}

#[tokio::test]
async fn read_create_delete_and_specific_methods() {
    let (env, p) = Env::project().await;
    let repo = WorkItemTagRepository::new(env.pool.clone());
    let w1 = create_work_item(&env, &p, WorkItemKind::Task).await;
    let w2 = create_work_item(&env, &p, WorkItemKind::Task).await;
    let (t1, t2) = (
        create_tag(&env, &p, "a").await,
        create_tag(&env, &p, "b").await,
    );

    for (w, t) in [(w2, t1), (w1, t2), (w1, t1)] {
        assert_eq!(
            repo.create(None, &p, &WorkItemTag::new(w, t))
                .await
                .expect("create"),
            key(w, t)
        );
    }
    assert_eq!(
        repo.get(None, &p, &key(w1, t2)).await.expect("get"),
        Some(WorkItemTag::new(w1, t2))
    );
    assert!(
        repo.get(None, &p, &key(w2, t2))
            .await
            .expect("get")
            .is_none()
    );
    assert!(repo.exists(None, &p, &key(w2, t1)).await.expect("exists"));
    assert!(!repo.exists(None, &p, &key(w2, t2)).await.expect("exists"));

    // Constraints.
    assert_unique(
        repo.create(None, &p, &WorkItemTag::new(w1, t1)).await,
        "PRIMARY",
    );
    assert_fk(
        repo.create(None, &p, &WorkItemTag::new(w1, TagId::new(999)))
            .await,
        "fk_work_item_tags_tag",
        ForeignKeyKind::Missing,
    );
    assert_fk(
        repo.create(
            None,
            &p,
            &WorkItemTag::new(WorkItemId::new(9_999).expect("in range"), t1),
        )
        .await,
        "fk_work_item_tags_wi",
        ForeignKeyKind::Missing,
    );

    // Specific reads, ascending.
    assert_eq!(
        repo.list_work_items_of_tag(None, &p, t1)
            .await
            .expect("of tag"),
        [w1, w2]
    );
    assert_eq!(
        repo.list_tags_of_work_item(None, &p, w1)
            .await
            .expect("of wi"),
        [t1, t2]
    );
    support_repo::assert_empty(
        &repo
            .list_tags_of_work_item(None, &p, WorkItemId::new(9_999).expect("in range"))
            .await
            .expect("of wi"),
    );

    // Pages on the composite key, filters.
    let all = WorkItemTagFilter::default();
    let first = repo
        .list(None, &p, &all, &page(None, 2, Order::Asc))
        .await
        .expect("page");
    assert_eq!(
        (keys(&first.items), first.next),
        (vec![key(w1, t1), key(w1, t2)], Some(key(w1, t2)))
    );
    let rest = repo
        .list(None, &p, &all, &page(first.next, 2, Order::Asc))
        .await
        .expect("page");
    assert_eq!((keys(&rest.items), rest.next), (vec![key(w2, t1)], None));
    let desc = repo
        .list(None, &p, &all, &page(Some(key(w2, t1)), 5, Order::Desc))
        .await
        .expect("page");
    assert_eq!(keys(&desc.items), [key(w1, t2), key(w1, t1)]);
    let of_tag = repo
        .list(
            None,
            &p,
            &WorkItemTagFilter {
                wiid: None,
                tag: Some(t1),
            },
            &page(None, 5, Order::Asc),
        )
        .await
        .expect("page");
    assert_eq!(keys(&of_tag.items), [key(w1, t1), key(w2, t1)]);
    let closed = WorkItemTagRepository::new(env.closed_pool().await);
    for r in [&repo, &closed] {
        assert_invalid(
            r.list(None, &p, &all, &page(None, 0, Order::Asc)).await,
            "work_item_tags",
            "limit",
            RULE_LIMIT,
        );
    }
    assert_other(closed.exists(None, &p, &key(w1, t1)).await);

    // Locking reads and Some(tx).
    let mut tx = env.begin().await;
    assert_eq!(
        keys(
            &repo
                .list_locked(
                    &mut tx,
                    &p,
                    &WorkItemTagFilter {
                        wiid: Some(w1),
                        tag: None
                    },
                    LockMode::Exclusive
                )
                .await
                .expect("list locked")
        ),
        [key(w1, t1), key(w1, t2)]
    );
    assert!(
        repo.get_locked(&mut tx, &p, &key(w2, t1), LockMode::Shared)
            .await
            .expect("get locked")
            .is_some()
    );
    repo.create(Some(&mut tx), &p, &WorkItemTag::new(w2, t2))
        .await
        .expect("create in tx");
    assert_eq!(
        repo.list_work_items_of_tag(Some(&mut tx), &p, t2)
            .await
            .expect("of tag"),
        [w1, w2]
    );
    env.rollback(tx).await;
    assert_eq!(
        repo.list_work_items_of_tag(None, &p, t2)
            .await
            .expect("of tag"),
        [w1]
    );

    // Delete; deleting a tag cascades to its assignments.
    assert!(repo.delete(None, &p, &key(w2, t1)).await.expect("delete"));
    assert!(
        !repo
            .delete(None, &p, &key(w2, t1))
            .await
            .expect("delete again")
    );
    assert!(
        TagRepository::new(env.pool.clone())
            .delete(None, &p, &t1)
            .await
            .expect("delete tag")
    );
    assert_eq!(
        repo.list_tags_of_work_item(None, &p, w1)
            .await
            .expect("of wi"),
        [t2]
    );
}

#[tokio::test]
async fn work_item_ids_above_255_round_trip() {
    let (env, p) = Env::project().await;
    let repo = WorkItemTagRepository::new(env.pool.clone());
    set_auto_increment(&env, &database(&p), "work_items", MEDIUMINT_MAX).await;
    let w = create_work_item(&env, &p, WorkItemKind::Task).await;
    assert_eq!(w.get(), MEDIUMINT_MAX);
    let t = create_tag(&env, &p, "a").await;
    repo.create(None, &p, &WorkItemTag::new(w, t))
        .await
        .expect("create");
    assert_eq!(
        repo.get(None, &p, &key(w, t)).await.expect("get"),
        Some(WorkItemTag::new(w, t))
    );
    assert_eq!(
        repo.list_work_items_of_tag(None, &p, t)
            .await
            .expect("of tag"),
        [w]
    );
    let page = repo
        .list(
            None,
            &p,
            &WorkItemTagFilter::default(),
            &page(None, 1, Order::Asc),
        )
        .await
        .expect("page");
    assert_eq!(page.next, Some(key(w, t)));
}
