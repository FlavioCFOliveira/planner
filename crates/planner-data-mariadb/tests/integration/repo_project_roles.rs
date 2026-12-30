//! `ProjectRoleRepository` on the real storage (task #45; DA3, T2, LA16, LA19;
//! data-integrity-and-concurrency.md Permission check in writes).

#![allow(
    clippy::too_many_lines,
    reason = "each test is one storage scenario, read top to bottom"
)]

use crate::support_repo;

use std::time::Instant;

use planner_data::capabilities::{
    CentralScope, ICreateRepository, IDeleteRepository, IReadRepository, IUpdateRepository,
};
use planner_data::error::ForeignKeyKind;
use planner_data::page::{LockMode, Order, PageRequest};
use planner_data::query::NameSearch;
use planner_data::repositories::{
    IProjectRoleRepository, MemberCounts, MemberFilter, ProjectRoleFilter,
};
use planner_data_mariadb::repositories::central::{
    ProjectRepository, ProjectRoleRepository, UserRepository,
};
use planner_data_mariadb::validation::RULE_LIMIT;
use planner_domain::entities::{NewProject, NewProjectRole, NewUser, ProjectRole};
use planner_domain::enums::Role;
use planner_domain::ids::{ProjectId, ProjectRoleId, UserId};
use planner_domain::values::{IdpSubject, Name200, ProjectName};
use support_repo::{
    Env, assert_fk, assert_invalid, assert_lock_wait, assert_retryable, assert_unique,
};

const S: CentralScope = CentralScope;

/// The text that, with the id, orders a user without a name.
const PREFIX: &str = "User #";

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

fn page(offset: u64, limit: u16) -> PageRequest {
    PageRequest {
        offset,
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
        .list(None, &S, &ProjectRoleFilter::default(), &page(0, 3))
        .await
        .expect("page");
    assert_eq!((ids(&first.items), first.total), (vec![r1, r2, r3], 4));
    let rest = repo
        .list(None, &S, &ProjectRoleFilter::default(), &page(3, 3))
        .await
        .expect("page");
    assert_eq!((ids(&rest.items), rest.total), (vec![r4], 4));
    let by_user = repo
        .list(
            None,
            &S,
            &ProjectRoleFilter {
                project: None,
                user: Some(u1),
            },
            &page(0, 10),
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
            &page(0, 10),
        )
        .await
        .expect("page");
    assert_eq!(ids(&by_both.items), [r4]);
    assert_invalid(
        repo.list(None, &S, &ProjectRoleFilter::default(), &page(0, 0))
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
    let env = Env::central_with_short_lock_wait().await;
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
    // fails after `innodb_lock_wait_timeout` (DA8) with 1205 → Retryable.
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
    assert_lock_wait("the insert in the gap", started.elapsed());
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
            .list(None, &S, &ProjectRoleFilter::default(), &page(0, 5))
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

/// BR-ACC-004, FR-ACC-028: the members of one project by role and free text, over the name to display
/// and the `email` without letter case and accents; `%`, `_` and `!` are plain text; the order is that
/// of the names; the counts by role follow the same filter.
#[tokio::test]
async fn the_member_filter_selects_pages_and_counts() {
    let env = Env::central().await;
    let repo = ProjectRoleRepository::new(env.pool.clone());
    let users = UserRepository::new(env.pool.clone());
    let person = async |sub: &str, name: Option<&str>, email: Option<&str>| {
        let subject = IdpSubject::new(sub).expect("valid");
        let new = NewUser::from_idp(subject, name, email, false);
        users.create(None, &S, &new).await.expect("create user")
    };
    let ana = person("a", Some("Maria Costa"), Some("ana@example.com")).await;
    let mut row = users
        .get(None, &S, &ana)
        .await
        .expect("get")
        .expect("exists");
    row.displayname = Some(Name200::new("ana").expect("valid"));
    assert!(users.update(None, &S, &row).await.expect("displayname"));
    let jose = person("j", Some("José 50%"), None).await;
    let nameless = person("n", None, Some("x_1!@example.com")).await;
    let other = person("o", Some("José"), Some("o@example.com")).await;
    let (p, elsewhere) = (project(&env, "p").await, project(&env, "q").await);
    let new = |project, user, role| NewProjectRole::new(project, user, role);
    for role in [
        new(p, jose, Role::Owner),
        new(elsewhere, other, Role::Owner),
        new(p, ana, Role::Member),
        new(p, nameless, Role::Viewer),
    ] {
        repo.create(None, &S, &role).await.expect("create role");
    }
    let every = MemberFilter {
        project: p,
        role: None,
        search: None,
    };
    let with_role = |role| MemberFilter {
        role: Some(role),
        ..every.clone()
    };
    let by = |search| MemberFilter {
        search: Some(search),
        ..every.clone()
    };
    let text = |text: &str| by(NameSearch::Name(text.to_owned()));
    let members =
        |roles: &[ProjectRole]| -> Vec<UserId> { roles.iter().map(ProjectRole::user).collect() };
    for (filter, expected, counts) in [
        (every.clone(), vec![ana, jose, nameless], [1, 1, 1]),
        (with_role(Role::Owner), vec![jose], [1, 0, 0]),
        (with_role(Role::Member), vec![ana], [0, 1, 0]),
        (with_role(Role::Viewer), vec![nameless], [0, 0, 1]),
        (text("JOSE"), vec![jose], [1, 0, 0]),
        (text("Ána"), vec![ana], [0, 1, 0]),
        (text("EXAMPLE"), vec![ana, nameless], [0, 1, 1]),
        (text("costa"), vec![], [0, 0, 0]),
        (text("User #"), vec![], [0, 0, 0]),
        (text("%"), vec![jose], [1, 0, 0]),
        (text("_"), vec![nameless], [0, 0, 1]),
        (text("!"), vec![nameless], [0, 0, 1]),
        (by(NameSearch::Id(nameless)), vec![nameless], [0, 0, 1]),
        (by(NameSearch::Id(other)), vec![], [0, 0, 0]),
        (by(NameSearch::Nothing), vec![], [0, 0, 0]),
        (
            MemberFilter {
                role: Some(Role::Viewer),
                ..text("example")
            },
            vec![nameless],
            [0, 0, 1],
        ),
    ] {
        let total = u32::try_from(expected.len()).expect("small");
        let first = repo
            .list_members(None, &filter, PREFIX, &page(0, 1))
            .await
            .expect("first page");
        assert_eq!(
            (members(&first.items), first.total),
            (expected.iter().copied().take(1).collect(), total),
            "{filter:?}"
        );
        let beyond = repo
            .list_members(None, &filter, PREFIX, &page(50, 10))
            .await
            .expect("beyond the end");
        assert_eq!((beyond.items.len(), beyond.total), (0, total), "{filter:?}");
        let newest = PageRequest {
            order: Order::Desc,
            ..page(0, 10)
        };
        let mut tx = env.begin().await;
        let last = repo
            .list_members(Some(&mut tx), &filter, PREFIX, &newest)
            .await
            .expect("from Z to A");
        assert_eq!(
            (members(&last.items), last.total),
            (expected.iter().copied().rev().collect(), total),
            "{filter:?}"
        );
        let [owner, member, viewer] = counts;
        assert_eq!(
            repo.count_members(Some(&mut tx), &filter)
                .await
                .expect("counts"),
            MemberCounts {
                owner,
                member,
                viewer
            },
            "{filter:?}"
        );
        env.rollback(tx).await;
    }
    assert_invalid(
        repo.list_members(None, &every, PREFIX, &page(0, 0)).await,
        "project_roles",
        "limit",
        RULE_LIMIT,
    );
}

/// FR-ACC-028: the pages of the members by name to display, as MariaDB compares it: letter case and
/// accents ignored, the `displayname` before the `name`, `User #<id>` without either, equal names by
/// user id; the pages of `desc` are the exact reverse, so none repeats or skips a member.
#[tokio::test]
async fn the_members_are_paged_by_name() {
    let env = Env::central().await;
    let repo = ProjectRoleRepository::new(env.pool.clone());
    let users = UserRepository::new(env.pool.clone());
    let p = project(&env, "p").await;
    let mut ids = Vec::new();
    for (at, name, display) in [
        (0, Some("bruno"), None),
        (1, Some("ana"), None),
        (2, None, None),
        (3, Some("Ána"), None),
        (4, Some("Aaron"), Some("ANA")),
        (5, Some("Usma"), None),
        (6, Some("álvaro"), None),
        (7, Some("usado"), None),
        (8, Some("Ângela"), None),
        (9, Some("usfa"), None),
    ] {
        let subject = IdpSubject::new(format!("m{at}").as_str()).expect("valid");
        let new = NewUser::from_idp(subject, name, None, false);
        let id = users.create(None, &S, &new).await.expect("create user");
        if let Some(display) = display {
            let mut row = users
                .get(None, &S, &id)
                .await
                .expect("get")
                .expect("exists");
            row.displayname = Some(Name200::new(display).expect("valid"));
            assert!(users.update(None, &S, &row).await.expect("displayname"));
        }
        ids.push(id);
    }
    for id in ids.iter().rev() {
        let role = NewProjectRole::new(p, *id, Role::Member);
        repo.create(None, &S, &role).await.expect("create role");
    }
    // álvaro; ana, Ána and ANA by id; Ângela; bruno; usado; User #<id>; usfa; Usma.
    let mut want: Vec<UserId> = [6, 1, 3, 4, 8, 0, 7, 2, 9, 5].map(|at| ids[at]).into();
    let filter = MemberFilter {
        project: p,
        role: None,
        search: None,
    };
    for order in [Order::Asc, Order::Desc] {
        let mut seen = Vec::new();
        for offset in [0, 3, 6, 9] {
            let request = PageRequest {
                order,
                ..page(offset, 3)
            };
            let found = repo
                .list_members(None, &filter, PREFIX, &request)
                .await
                .expect("a page");
            assert_eq!(found.total, 10, "{order:?} {offset}");
            seen.extend(found.items.iter().map(ProjectRole::user));
        }
        assert_eq!(seen, want, "{order:?}");
        want.reverse();
    }
}

/// FR-PRJ-024: the number of members and the owners of the projects given, and of no other.
#[tokio::test]
async fn fr_prj_024_members_are_counted_and_owners_listed_by_project() {
    let env = Env::central().await;
    let repo = ProjectRoleRepository::new(env.pool.clone());
    let mut projects = Vec::new();
    for name in ["a", "b", "c", "d"] {
        projects.push(project(&env, name).await);
    }
    let mut users = Vec::new();
    for subject in ["u1", "u2", "u3"] {
        users.push(user(&env, subject).await);
    }
    for (project, user, role) in [
        (0, 2, Role::Owner),
        (0, 0, Role::Owner),
        (0, 1, Role::Viewer),
        (1, 1, Role::Member),
        (3, 1, Role::Owner),
    ] {
        let role = NewProjectRole::new(projects[project], users[user], role);
        repo.create(None, &S, &role).await.expect("create role");
    }
    let mut counts = repo
        .count_members_of(None, &projects[..3])
        .await
        .expect("counts");
    counts.sort_unstable();
    assert_eq!(counts, [(projects[0], 3), (projects[1], 1)]);
    let mut owners = repo
        .list_owners_of(None, &projects[..3])
        .await
        .expect("owners");
    owners.sort_unstable();
    assert_eq!(owners, [(projects[0], users[0]), (projects[0], users[2])]);
    assert_eq!(repo.count_members_of(None, &[]).await.expect("none"), []);
    assert_eq!(repo.list_owners_of(None, &[]).await.expect("none"), []);
}
