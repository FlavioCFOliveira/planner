//! `ProjectRepository` on the real storage (task #45; DA3, T2, LA16, LA19).

#![allow(
    clippy::too_many_lines,
    reason = "each test is one storage scenario, read top to bottom"
)]

mod support_repo;

use planner_data::capabilities::{
    CentralScope, ICreateRepository, IDeleteRepository, IReadRepository, IUpdateRepository,
};
use planner_data::page::{LockMode, Order, PageRequest};
use planner_data::repositories::{IProjectRepository, ProjectFilter};
use planner_data_mariadb::repositories::central::ProjectRepository;
use planner_data_mariadb::validation::RULE_LIMIT;
use planner_domain::entities::{NewProject, Project};
use planner_domain::enums::ProjectState;
use planner_domain::ids::ProjectId;
use planner_domain::values::ProjectName;
use support_repo::{Env, assert_invalid, assert_other, assert_unique};

const S: CentralScope = CentralScope;

fn name(s: &str) -> ProjectName {
    ProjectName::new(s).expect("valid project name")
}

fn ids(projects: &[Project]) -> Vec<ProjectId> {
    projects.iter().map(|p| p.id).collect()
}

fn page(after: Option<ProjectId>, limit: u16, order: Order) -> PageRequest<ProjectId> {
    PageRequest {
        after,
        limit,
        order,
    }
}

#[tokio::test]
async fn read_create_update_delete_and_pages() {
    let env = Env::central().await;
    let repo = ProjectRepository::new(env.pool.clone());

    let a = repo
        .create(None, &S, &NewProject::new(name("alpha")))
        .await
        .expect("create");
    // Boundary: the longest name the column holds (50 characters).
    let long = "z".repeat(50);
    let b = repo
        .create(None, &S, &NewProject::new(name(&long)))
        .await
        .expect("create 50-char name");
    let c = repo
        .create(None, &S, &NewProject::new(name("gamma_2")))
        .await
        .expect("create");

    let got = repo.get(None, &S, &a).await.expect("get").expect("exists");
    assert_eq!(got.name().as_str(), "alpha");
    assert_eq!(got.state(), ProjectState::Provisioning);
    assert_eq!(
        repo.get(None, &S, &b)
            .await
            .expect("get")
            .map(|p| p.name().as_str().to_owned()),
        Some(long)
    );
    assert!(repo.exists(None, &S, &c).await.expect("exists"));
    let missing = ProjectId::new(u16::MAX);
    assert!(!repo.exists(None, &S, &missing).await.expect("exists"));
    assert!(repo.get(None, &S, &missing).await.expect("get").is_none());

    // Duplicate name.
    assert_unique(
        repo.create(None, &S, &NewProject::new(name("alpha"))).await,
        "uq_projects_name",
    );

    // Update the state through the domain methods.
    let mut active = got.clone();
    active.activate().expect("activate");
    assert!(repo.update(None, &S, &active).await.expect("update"));
    assert!(
        repo.update(None, &S, &active)
            .await
            .expect("unchanged update")
    );
    let ghost = Project::restore(missing, name("ghost"), ProjectState::Active);
    assert!(!repo.update(None, &S, &ghost).await.expect("update missing"));

    // Specific reads.
    assert_eq!(
        repo.find_by_name(None, &name("alpha"))
            .await
            .expect("find")
            .as_ref(),
        Some(&active)
    );
    assert!(
        repo.find_by_name(None, &name("nope"))
            .await
            .expect("find")
            .is_none()
    );
    assert_eq!(
        ids(&repo
            .list_by_state(None, ProjectState::Provisioning)
            .await
            .expect("by state")),
        [b, c]
    );
    assert_eq!(
        ids(&repo
            .list_by_state(None, ProjectState::Active)
            .await
            .expect("by state")),
        [a]
    );
    assert_eq!(
        repo.list_by_state(None, ProjectState::Deleting)
            .await
            .expect("by state"),
        Vec::<Project>::new()
    );

    // Keyset pages with and without the state filter.
    let all = ProjectFilter::default();
    let first = repo
        .list(None, &S, &all, &page(None, 2, Order::Asc))
        .await
        .expect("page");
    assert_eq!((ids(&first.items), first.next), (vec![a, b], Some(b)));
    let rest = repo
        .list(None, &S, &all, &page(Some(b), 2, Order::Asc))
        .await
        .expect("page");
    assert_eq!((ids(&rest.items), rest.next), (vec![c], None));
    let desc = repo
        .list(None, &S, &all, &page(None, 3, Order::Desc))
        .await
        .expect("page");
    assert_eq!((ids(&desc.items), desc.next), (vec![c, b, a], Some(a)));
    let provisioning = ProjectFilter {
        state: Some(ProjectState::Provisioning),
    };
    let filtered = repo
        .list(None, &S, &provisioning, &page(None, 10, Order::Asc))
        .await
        .expect("filtered page");
    assert_eq!(ids(&filtered.items), [b, c]);
    assert_invalid(
        repo.list(None, &S, &all, &page(None, 0, Order::Asc)).await,
        "projects",
        "limit",
        RULE_LIMIT,
    );
    let closed = ProjectRepository::new(env.closed_pool().await);
    assert_invalid(
        closed
            .list(None, &S, &all, &page(None, 0, Order::Asc))
            .await,
        "projects",
        "limit",
        RULE_LIMIT,
    );
    assert_other(
        closed
            .list(None, &S, &all, &page(None, 1, Order::Asc))
            .await,
    );

    // Delete.
    assert!(repo.delete(None, &S, &c).await.expect("delete"));
    assert!(!repo.delete(None, &S, &c).await.expect("delete again"));
    assert!(!repo.exists(None, &S, &c).await.expect("exists"));
}

#[tokio::test]
async fn transactions_and_locking_reads() {
    let env = Env::central().await;
    let repo = ProjectRepository::new(env.pool.clone());
    let a = repo
        .create(None, &S, &NewProject::new(name("alpha")))
        .await
        .expect("create");

    let mut tx = env.begin().await;
    let b = repo
        .create(Some(&mut tx), &S, &NewProject::new(name("beta")))
        .await
        .expect("create in tx");
    assert!(
        repo.get(Some(&mut tx), &S, &b)
            .await
            .expect("get")
            .is_some()
    );
    assert!(repo.get(None, &S, &b).await.expect("get outside").is_none());
    assert_eq!(
        repo.get_locked(&mut tx, &S, &a, LockMode::Exclusive)
            .await
            .expect("get locked")
            .map(|p| p.id),
        Some(a)
    );
    assert_eq!(
        ids(&repo
            .list_locked(&mut tx, &S, &ProjectFilter::default(), LockMode::Shared)
            .await
            .expect("list locked")),
        [a, b]
    );
    assert_eq!(
        repo.find_by_name(Some(&mut tx), &name("beta"))
            .await
            .expect("find")
            .map(|p| p.id),
        Some(b)
    );
    assert_eq!(
        ids(&repo
            .list_by_state(Some(&mut tx), ProjectState::Provisioning)
            .await
            .expect("by state")),
        [a, b]
    );
    assert!(
        repo.delete(Some(&mut tx), &S, &a)
            .await
            .expect("delete in tx")
    );
    env.rollback(tx).await;
    assert!(repo.exists(None, &S, &a).await.expect("a kept"));
    assert!(!repo.exists(None, &S, &b).await.expect("b rolled back"));

    let mut tx = env.begin().await;
    let b = repo
        .create(Some(&mut tx), &S, &NewProject::new(name("beta")))
        .await
        .expect("create in tx");
    env.commit(tx).await;
    assert!(repo.exists(None, &S, &b).await.expect("b committed"));
}
