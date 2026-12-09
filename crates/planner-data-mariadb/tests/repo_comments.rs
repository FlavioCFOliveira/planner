//! `CommentRepository` on the real storage (task #45; DA3, T2, LA16, LA19).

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
use planner_data::repositories::CommentFilter;
use planner_data_mariadb::repositories::project::{CommentRepository, WorkItemRepository};
use planner_data_mariadb::validation::{RULE_DATE_RANGE, RULE_LIMIT};
use planner_domain::entities::{Comment, NewComment};
use planner_domain::enums::{CommentKind, WorkItemKind};
use planner_domain::ids::{CommentId, UserId, WorkItemId};
use planner_domain::time::UtcDateTime;
use planner_domain::values::LongText;
use support_repo::{
    Env, MEDIUMINT_MAX, assert_fk, assert_invalid, assert_other, create_work_item, database, dt,
    set_auto_increment,
};

fn new_comment(wiid: WorkItemId, kind: CommentKind, text: &str, at: UtcDateTime) -> NewComment {
    NewComment::new(
        wiid,
        kind,
        LongText::new(text).expect("valid"),
        UserId::new(7).expect("in range"),
        at,
    )
}

fn ids(comments: &[Comment]) -> Vec<CommentId> {
    comments.iter().map(|c| c.id).collect()
}

fn page(after: Option<CommentId>, limit: u16, order: Order) -> PageRequest<CommentId> {
    PageRequest {
        after,
        limit,
        order,
    }
}

#[tokio::test]
async fn read_create_update_delete_and_filter() {
    let (env, p) = Env::project().await;
    let repo = CommentRepository::new(env.pool.clone());
    let w1 = create_work_item(&env, &p, WorkItemKind::Task).await;
    let w2 = create_work_item(&env, &p, WorkItemKind::Task).await;
    let at = dt(2026, 11, 30, 15, 0, 0);

    let c1 = repo
        .create(
            None,
            &p,
            &new_comment(w1, CommentKind::FollowUp, "first", at),
        )
        .await
        .expect("create");
    let c2 = repo
        .create(None, &p, &new_comment(w2, CommentKind::Note, "other", at))
        .await
        .expect("create");
    let c3 = repo
        .create(
            None,
            &p,
            &new_comment(w1, CommentKind::Debt, "ação 日本", at),
        )
        .await
        .expect("create");

    let got = repo.get(None, &p, &c1).await.expect("get").expect("exists");
    assert_eq!(got.wiid(), w1);
    assert_eq!(got.kind(), CommentKind::FollowUp);
    assert_eq!(got.text().as_str(), "first");
    assert_eq!(got.author(), UserId::new(7).expect("in range"));
    assert_eq!((got.createddt(), got.editeddt()), (at, None));
    assert!(
        repo.get(None, &p, &CommentId::new(999))
            .await
            .expect("get")
            .is_none()
    );
    assert!(repo.exists(None, &p, &c2).await.expect("exists"));
    assert!(
        !repo
            .exists(None, &p, &CommentId::new(999))
            .await
            .expect("exists")
    );
    assert_fk(
        repo.create(
            None,
            &p,
            &new_comment(
                WorkItemId::new(9_999).expect("in range"),
                CommentKind::Note,
                "x",
                at,
            ),
        )
        .await,
        "fk_comments_work_item",
        ForeignKeyKind::Missing,
    );

    // Edit through the domain method.
    let mut edited = got.clone();
    edited.edit(
        LongText::new("edited").expect("valid"),
        dt(2026, 11, 30, 16, 0, 0),
    );
    assert!(repo.update(None, &p, &edited).await.expect("update"));
    assert!(
        repo.update(None, &p, &edited)
            .await
            .expect("unchanged update")
    );
    assert_eq!(
        repo.get(None, &p, &c1).await.expect("get").as_ref(),
        Some(&edited)
    );
    let ghost = Comment::restore(
        CommentId::new(999),
        w1,
        CommentKind::Note,
        LongText::new("g").expect("valid"),
        UserId::new(7).expect("in range"),
        at,
        None,
    );
    assert!(!repo.update(None, &p, &ghost).await.expect("update missing"));

    // Pages and the work-item filter.
    let all = CommentFilter::default();
    let first = repo
        .list(None, &p, &all, &page(None, 2, Order::Asc))
        .await
        .expect("page");
    assert_eq!((ids(&first.items), first.next), (vec![c1, c2], Some(c2)));
    let desc = repo
        .list(None, &p, &all, &page(None, 5, Order::Desc))
        .await
        .expect("page");
    assert_eq!((ids(&desc.items), desc.next), (vec![c3, c2, c1], None));
    let of_w1 = repo
        .list(
            None,
            &p,
            &CommentFilter {
                work_item: Some(w1),
            },
            &page(Some(c1), 5, Order::Asc),
        )
        .await
        .expect("page");
    assert_eq!(ids(&of_w1.items), [c3]);
    assert_invalid(
        repo.list(None, &p, &all, &page(None, 0, Order::Asc)).await,
        "comments",
        "limit",
        RULE_LIMIT,
    );

    // Locking reads and Some(tx).
    let mut tx = env.begin().await;
    assert_eq!(
        ids(&repo
            .list_locked(
                &mut tx,
                &p,
                &CommentFilter {
                    work_item: Some(w1)
                },
                LockMode::Exclusive
            )
            .await
            .expect("list locked")),
        [c1, c3]
    );
    assert!(
        repo.get_locked(&mut tx, &p, &c2, LockMode::Shared)
            .await
            .expect("get locked")
            .is_some()
    );
    let c4 = repo
        .create(
            Some(&mut tx),
            &p,
            &new_comment(w2, CommentKind::Risk, "tx", at),
        )
        .await
        .expect("create in tx");
    assert!(
        repo.exists(Some(&mut tx), &p, &c4)
            .await
            .expect("exists in tx")
    );
    env.rollback(tx).await;
    assert!(!repo.exists(None, &p, &c4).await.expect("rolled back"));

    // Delete; deleting the Work Item cascades to its comments.
    assert!(repo.delete(None, &p, &c3).await.expect("delete"));
    assert!(!repo.delete(None, &p, &c3).await.expect("delete again"));
    assert!(
        WorkItemRepository::new(env.pool.clone())
            .delete(None, &p, &w2)
            .await
            .expect("delete work item")
    );
    assert!(!repo.exists(None, &p, &c2).await.expect("cascaded"));
}

#[tokio::test]
async fn column_rules_and_full_range_ids() {
    let (env, p) = Env::project().await;
    let repo = CommentRepository::new(env.pool.clone());
    let closed = CommentRepository::new(env.closed_pool().await);
    let w = create_work_item(&env, &p, WorkItemKind::Task).await;

    // DATETIME bounds.
    let low = repo
        .create(
            None,
            &p,
            &new_comment(w, CommentKind::Note, "low", dt(1000, 1, 1, 0, 0, 0)),
        )
        .await
        .expect("lower bound");
    let mut high = repo
        .get(None, &p, &low)
        .await
        .expect("get")
        .expect("exists");
    high.edit(
        LongText::new("high").expect("valid"),
        dt(9999, 12, 31, 23, 59, 59),
    );
    assert!(repo.update(None, &p, &high).await.expect("upper bound"));

    let early = new_comment(w, CommentKind::Note, "early", dt(999, 12, 31, 23, 59, 59));
    let mut early_edit = high.clone();
    early_edit.edit(LongText::new("e").expect("valid"), dt(999, 1, 1, 0, 0, 0));
    for r in [&repo, &closed] {
        assert_invalid(
            r.create(None, &p, &early).await,
            "comments",
            "createddt",
            RULE_DATE_RANGE,
        );
        assert_invalid(
            r.update(None, &p, &early_edit).await,
            "comments",
            "editeddt",
            RULE_DATE_RANGE,
        );
    }
    assert_other(closed.get(None, &p, &low).await);

    // `comments.id` is INT UNSIGNED (the full u32), `author_id` MEDIUMINT UNSIGNED.
    set_auto_increment(&env, &database(&p), "comments", u32::MAX).await;
    let new = NewComment::new(
        w,
        CommentKind::Blocker,
        LongText::new("max").expect("valid"),
        UserId::new(MEDIUMINT_MAX).expect("in range"),
        dt(2026, 1, 1, 0, 0, 0),
    );
    let max = repo.create(None, &p, &new).await.expect("create");
    assert_eq!(max, CommentId::new(u32::MAX));
    let stored = repo
        .get(None, &p, &max)
        .await
        .expect("get")
        .expect("exists");
    assert_eq!(
        stored.author(),
        UserId::new(MEDIUMINT_MAX).expect("in range")
    );
    let last = repo
        .list(
            None,
            &p,
            &CommentFilter::default(),
            &page(Some(low), 5, Order::Asc),
        )
        .await
        .expect("page");
    assert_eq!(ids(&last.items), [max]);
}
