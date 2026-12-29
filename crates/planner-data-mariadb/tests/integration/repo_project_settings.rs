//! `ProjectSettingsRepository` on the real storage (task #45; DA3, T2, LA16, LA19).

use crate::support_repo;

use planner_data::capabilities::{IReadRepository, IUpdateRepository};
use planner_data::page::{LockMode, Order, PageRequest};
use planner_data::repositories::ProjectSettingsFilter;
use planner_data_mariadb::repositories::project::ProjectSettingsRepository;
use planner_data_mariadb::validation::RULE_LIMIT;
use planner_domain::entities::ProjectSettings;
use planner_domain::values::LongText;
use support_repo::{Env, assert_invalid, assert_other};

fn page(offset: u64, limit: u16) -> PageRequest {
    PageRequest {
        offset,
        limit,
        order: Order::Asc,
    }
}

#[tokio::test]
async fn read_update_and_the_single_row() {
    let (env, project) = Env::project().await;
    let repo = ProjectSettingsRepository::new(env.pool.clone());
    let filter = ProjectSettingsFilter::default();

    // The row provisioned with the project.
    assert_eq!(
        repo.get(None, &project, &()).await.expect("get"),
        Some(ProjectSettings { desc: None })
    );
    assert!(repo.exists(None, &project, &()).await.expect("exists"));

    // Update: multi-byte text round-trips exactly.
    let settings = ProjectSettings {
        desc: Some(LongText::new("Projeto ação — 日本").expect("valid")),
    };
    assert!(
        repo.update(None, &project, &settings)
            .await
            .expect("update")
    );
    assert!(
        repo.update(None, &project, &settings)
            .await
            .expect("unchanged update")
    );
    assert_eq!(
        repo.get(None, &project, &()).await.expect("get").as_ref(),
        Some(&settings)
    );
    assert!(
        repo.update(None, &project, &ProjectSettings { desc: None })
            .await
            .expect("clear")
    );

    // The one row, and an empty page beyond it.
    let first = repo
        .list(None, &project, &filter, &page(0, 1))
        .await
        .expect("page");
    assert_eq!((first.items.len(), first.total), (1, 1));
    let after = repo
        .list(None, &project, &filter, &page(1, 1))
        .await
        .expect("page");
    assert_eq!((after.items.len(), after.total), (0, 1));
    let wide = repo
        .list(None, &project, &filter, &page(0, 5))
        .await
        .expect("page");
    assert_eq!((wide.items.len(), wide.total), (1, 1));
    assert_invalid(
        repo.list(None, &project, &filter, &page(0, 0)).await,
        "project_settings",
        "limit",
        RULE_LIMIT,
    );
    let closed = ProjectSettingsRepository::new(env.closed_pool().await);
    assert_invalid(
        closed.list(None, &project, &filter, &page(0, 0)).await,
        "project_settings",
        "limit",
        RULE_LIMIT,
    );
    assert_other(closed.get(None, &project, &()).await);

    // The X lock on id 1 (FR-WI-023 serialisation point) and Some(tx).
    let mut tx = env.begin().await;
    assert!(
        repo.get_locked(&mut tx, &project, &(), LockMode::Exclusive)
            .await
            .expect("get locked")
            .is_some()
    );
    assert_eq!(
        repo.list_locked(&mut tx, &project, &filter, LockMode::Shared)
            .await
            .expect("list locked")
            .len(),
        1
    );
    assert!(
        repo.update(Some(&mut tx), &project, &settings)
            .await
            .expect("update in tx")
    );
    env.rollback(tx).await;
    assert_eq!(
        repo.get(None, &project, &()).await.expect("get"),
        Some(ProjectSettings { desc: None })
    );
}
