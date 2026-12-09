//! `ProjectRoleRepository` on the real storage (task #45; DA3, T2, LA16, LA19;
//! data-integrity-and-concurrency.md Permission check in writes).

#![allow(
    clippy::too_many_lines,
    reason = "each test is one storage scenario, read top to bottom"
)]

mod support_repo;

use std::time::{Duration, Instant};

use planner_data::capabilities::{
    CentralScope, ICreateRepository, IDeleteRepository, IReadRepository, IUpdateRepository,
};
use planner_data::error::ForeignKeyKind;
use planner_data::page::{LockMode, Order, PageRequest};
use planner_data::repositories::{IProjectRoleRepository, ProjectRoleFilter};
use planner_data_mariadb::repositories::central::{
    ProjectRepository, ProjectRoleRepository, UserRepository,
};
use planner_data_mariadb::validation::RULE_LIMIT;
use planner_domain::entities::{NewProject, NewProjectRole, NewUser, ProjectRole};
use planner_domain::enums::Role;
use planner_domain::ids::{ProjectId, ProjectRoleId, UserId};
use planner_domain::values::{IdpSubject, ProjectName};
use support_repo::{Env, assert_fk, assert_invalid, assert_retryable, assert_unique};

const S: CentralScope = CentralScope;

async fn user(env: &Env, subject: &str) -> UserId {
    UserRepository::new(env.pool.clone())
        .create(
            None,
            &S,
            &NewUser::from_idp(IdpSubject::new(subject).expect("valid"), None, None, false),
        )
        .await
        .expect("create user")
}

async fn project(env: &Env, name: &str) -> ProjectId {
    ProjectRepository::new(env.pool.clone())
        .create(
            None,
            &S,
            &NewProject::new(ProjectName::new(name).expect("valid")),
        )
        .await
        .expect("create project")
}

fn ids(roles: &[ProjectRole]) -> Vec<ProjectRoleId> {
    roles.iter().map(|r| r.id).collect()
}

fn page(after: Option<ProjectRoleId>, limit: u16) -> PageRequest<ProjectRoleId> {
    PageRequest {
        after,
        limit,
        order: Order::Asc,
    }
}

#[tokio::test]
async fn read_create_update_delete_and_specific_methods() {
    let env = Env::central().await;
    let repo = ProjectRoleRepository::new(env.pool.clone());
    let (u1, u2, u3) = (
        user(&env, "u1").await,
        user(&env, "u2").await,
        user(&env, "u3").await,
    );
    let (p1, p2) = (project(&env, "p1").await, project(&env, "p2").await);

    let r1 = repo
        .create(None, &S, &NewProjectRole::new(p1, u1, Role::Owner))
        .await
        .expect("create");
    let r2 = repo
        .create(None, &S, &NewProjectRole::new(p1, u2, Role::Member))
        .await
        .expect("create");
    let r3 = repo
        .create(None, &S, &NewProjectRole::new(p2, u1, Role::Owner))
        .await
        .expect("create");
    let r4 = repo
        .create(None, &S, &NewProjectRole::new(p1, u3, Role::Owner))
        .await
        .expect("create");

    let got = repo.get(None, &S, &r2).await.expect("get").expect("exists");
    assert_eq!(
        (got.project(), got.user(), got.role),
        (p1, u2, Role::Member)
    );
    let missing = ProjectRoleId::new(r4.get() + 50).expect("in range");
    assert!(repo.get(None, &S, &missing).await.expect("get").is_none());
    assert!(repo.exists(None, &S, &r3).await.expect("exists"));
    assert!(!repo.exists(None, &S, &missing).await.expect("exists"));

    // Constraints.
    assert_unique(
        repo.create(None, &S, &NewProjectRole::new(p1, u1, Role::Viewer))
            .await,
        "uq_project_roles",
    );
    assert_fk(
        repo.create(
            None,
            &S,
            &NewProjectRole::new(ProjectId::new(999), u1, Role::Viewer),
        )
        .await,
        "fk_project_roles_project",
        ForeignKeyKind::Missing,
    );
    assert_fk(
        repo.create(
            None,
            &S,
            &NewProjectRole::new(p2, UserId::new(99_999).expect("in range"), Role::Viewer),
        )
        .await,
        "fk_project_roles_user",
        ForeignKeyKind::Missing,
    );

    // Update.
    let mut promoted = got;
    promoted.role = Role::Owner;
    assert!(repo.update(None, &S, &promoted).await.expect("update"));
    assert!(
        repo.update(None, &S, &promoted)
            .await
            .expect("unchanged update")
    );
    assert_eq!(
        repo.get(None, &S, &r2).await.expect("get").as_ref(),
        Some(&promoted)
    );
    let ghost = ProjectRole::restore(missing, p1, u1, Role::Viewer);
    assert!(!repo.update(None, &S, &ghost).await.expect("update missing"));

    // Specific reads.
    assert_eq!(
        repo.find_by_project_user(None, p2, u1)
            .await
            .expect("find")
            .map(|r| r.id),
        Some(r3)
    );
    assert!(
        repo.find_by_project_user(None, p2, u2)
            .await
            .expect("find")
            .is_none()
    );
    assert_eq!(
        repo.list_owners(None, p1).await.expect("owners"),
        [u1, u2, u3]
    );
    assert_eq!(repo.list_owners(None, p2).await.expect("owners"), [u1]);
    assert_eq!(
        repo.list_owned_projects(None, u1).await.expect("owned"),
        [p1, p2]
    );
    assert_eq!(
        repo.list_owned_projects(None, UserId::new(99_999).expect("in range"))
            .await
            .expect("owned"),
        Vec::<ProjectId>::new()
    );

    // Pages and filters.
    let first = repo
        .list(None, &S, &ProjectRoleFilter::default(), &page(None, 3))
        .await
        .expect("page");
    assert_eq!(
        (ids(&first.items), first.next),
        (vec![r1, r2, r3], Some(r3))
    );
    let rest = repo
        .list(None, &S, &ProjectRoleFilter::default(), &page(Some(r3), 3))
        .await
        .expect("page");
    assert_eq!((ids(&rest.items), rest.next), (vec![r4], None));
    let by_user = repo
        .list(
            None,
            &S,
            &ProjectRoleFilter {
                project: None,
                user: Some(u1),
            },
            &page(None, 10),
        )
        .await
        .expect("page");
    assert_eq!(ids(&by_user.items), [r1, r3]);
    let by_both = repo
        .list(
            None,
            &S,
            &ProjectRoleFilter {
                project: Some(p1),
                user: Some(u3),
            },
            &page(None, 10),
        )
        .await
        .expect("page");
    assert_eq!(ids(&by_both.items), [r4]);
    assert_invalid(
        repo.list(None, &S, &ProjectRoleFilter::default(), &page(None, 0))
            .await,
        "project_roles",
        "limit",
        RULE_LIMIT,
    );

    // Deletes.
    assert!(repo.delete(None, &S, &r4).await.expect("delete"));
    assert!(!repo.delete(None, &S, &r4).await.expect("delete again"));
    assert_eq!(
        repo.delete_all_of_user(None, u1).await.expect("delete all"),
        2
    );
    assert_eq!(
        repo.delete_all_of_user(None, u1).await.expect("delete all"),
        0
    );
    assert!(!repo.exists(None, &S, &r1).await.expect("exists"));
    assert!(repo.exists(None, &S, &r2).await.expect("exists"));

    // Deleting a project cascades to its roles (fk_project_roles_project ON DELETE CASCADE).
    assert!(
        ProjectRepository::new(env.pool.clone())
            .delete(None, &S, &p1)
            .await
            .expect("delete project")
    );
    assert!(!repo.exists(None, &S, &r2).await.expect("cascaded"));
}

#[tokio::test]
async fn locking_reads_and_the_gap_lock_of_a_missing_role() {
    let env = Env::central().await;
    let repo = ProjectRoleRepository::new(env.pool.clone());
    let (u1, u2) = (user(&env, "u1").await, user(&env, "u2").await);
    let p = project(&env, "p").await;
    let r1 = repo
        .create(None, &S, &NewProjectRole::new(p, u1, Role::Owner))
        .await
        .expect("create");

    let mut tx = env.begin().await;
    assert_eq!(
        repo.lock_by_project_user(&mut tx, p, u1, LockMode::Shared)
            .await
            .expect("lock")
            .map(|r| r.id),
        Some(r1)
    );
    assert_eq!(
        repo.get_locked(&mut tx, &S, &r1, LockMode::Exclusive)
            .await
            .expect("get locked")
            .map(|r| r.id),
        Some(r1)
    );
    assert_eq!(
        ids(&repo
            .list_locked(
                &mut tx,
                &S,
                &ProjectRoleFilter {
                    project: Some(p),
                    user: None
                },
                LockMode::Shared
            )
            .await
            .expect("list locked")),
        [r1]
    );
    // A missing pair is locked as a gap: a concurrent insert of it waits for the lock and
    // fails after `innodb_lock_wait_timeout` (5 s, DA8) with 1205 → Retryable.
    assert!(
        repo.lock_by_project_user(&mut tx, p, u2, LockMode::Exclusive)
            .await
            .expect("lock missing")
            .is_none()
    );
    let started = Instant::now();
    assert_retryable(
        repo.create(None, &S, &NewProjectRole::new(p, u2, Role::Member))
            .await,
    );
    assert!(
        started.elapsed() >= Duration::from_secs(4),
        "the insert waited for the gap lock ({:?})",
        started.elapsed()
    );
    env.rollback(tx).await;

    // Without the lock the same insert succeeds.
    let r2 = repo
        .create(None, &S, &NewProjectRole::new(p, u2, Role::Member))
        .await
        .expect("create after rollback");
    let mut tx = env.begin().await;
    assert_eq!(
        repo.find_by_project_user(Some(&mut tx), p, u2)
            .await
            .expect("find in tx")
            .map(|r| r.id),
        Some(r2)
    );
    assert_eq!(
        repo.list_owners(Some(&mut tx), p).await.expect("owners"),
        [u1]
    );
    assert_eq!(
        repo.list_owned_projects(Some(&mut tx), u1)
            .await
            .expect("owned"),
        [p]
    );
    assert_eq!(
        repo.delete_all_of_user(Some(&mut tx), u2)
            .await
            .expect("delete all in tx"),
        1
    );
    env.rollback(tx).await;
    assert!(repo.exists(None, &S, &r2).await.expect("rolled back"));
}

/// Role and user ids above 255 round-trip (regression test of the FINDING of task #45).
#[tokio::test]
async fn mediumint_ids_above_255_round_trip() {
    let env = Env::central().await;
    let repo = ProjectRoleRepository::new(env.pool.clone());
    support_repo::set_auto_increment(&env, "planner", "users", 70_000).await;
    support_repo::set_auto_increment(
        &env,
        "planner",
        "project_roles",
        support_repo::MEDIUMINT_MAX,
    )
    .await;
    let u = user(&env, "big").await;
    let p = project(&env, "p").await;
    let r = repo
        .create(None, &S, &NewProjectRole::new(p, u, Role::Owner))
        .await
        .expect("create");
    assert_eq!((u.get(), r.get()), (70_000, support_repo::MEDIUMINT_MAX));
    let got = repo.get(None, &S, &r).await.expect("get").expect("exists");
    assert_eq!((got.id, got.user()), (r, u));
    assert!(repo.update(None, &S, &got).await.expect("update"));
    assert_eq!(
        ids(&repo
            .list(None, &S, &ProjectRoleFilter::default(), &page(None, 5))
            .await
            .expect("list")
            .items),
        [r]
    );
    assert_eq!(
        repo.find_by_project_user(None, p, u)
            .await
            .expect("find")
            .map(|r| r.id),
        Some(r)
    );
    assert_eq!(repo.list_owners(None, p).await.expect("owners"), [u]);
    assert_eq!(repo.list_owned_projects(None, u).await.expect("owned"), [p]);
    let mut tx = env.begin().await;
    assert_eq!(
        repo.lock_by_project_user(&mut tx, p, u, LockMode::Exclusive)
            .await
            .expect("lock")
            .map(|r| r.id),
        Some(r)
    );
    env.rollback(tx).await;
}
