//! Concurrency race and retry tests on MariaDB 11.8 (task #122; testing.md › Integration tests,
//! Concurrency and Retry; data-integrity-and-concurrency.md L1–L7, L4).
//!
//! Each race runs two service calls of the real server concurrently ([`race_support::race`]),
//! 50 times, and asserts that every repetition ends with an outcome some serial order of the
//! two calls allows: one success and the refusal the other order gives, or two successes; never
//! `INTERNAL` (HTTP 500), `RETRY_EXHAUSTED` or `POOL_EXHAUSTED`, and the invariant the rule
//! protects holds afterwards. The retry tests hold row locks from a second runtime pool
//! ([`race_support::Direct`]) to force a lock wait timeout (1205), a deadlock (1213), four
//! consecutive conflicts (503 `RETRY_EXHAUSTED`) and pool exhaustion (503 `POOL_EXHAUSTED`).
//! Retries are counted from the `retries` field of the transaction runner's span
//! ([`race_support::TxCounts`]), and deadlocks from the server's `Innodb_deadlocks`
//! ([`race_support::innodb_deadlocks`]); each test prints one `RACE` or `RETRY` line with its counts
//! (`--nocapture`).
//!
//! The first-administrator login (FR-ACC-012) is not raced here: it needs an Identity Provider,
//! which the in-process harness does not have (`support` module documentation).

#[path = "../src/config.rs"]
#[allow(dead_code)]
mod config;
#[path = "../src/container.rs"]
#[allow(dead_code)]
mod container;
#[path = "../src/listener.rs"]
#[allow(dead_code)]
mod listener;
mod support;

mod race_support;

use std::num::NonZeroU32;
use std::time::{Duration, Instant};

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::BoardSummary;
use planner_business_contracts::dto::{
    BoardBase, BoardPatch, CardMoveInput, MemberPatch, NewBoardInput, NewColumnInput,
    NewMemberInput, NewReleaseInput, NewSprintInput, NewTagInput, NewWorkItemInput, PageInput,
    WorkItemListInput, WorkItemPatch,
};
use planner_business_contracts::error::{BusinessError, ErrorExtension, ErrorKind};
use planner_business_contracts::services::access::IAccessService;
use planner_business_contracts::services::boards::IBoardService;
use planner_business_contracts::services::identity::IIdentityService;
use planner_business_contracts::services::registry::IServices;
use planner_business_contracts::services::releases::IReleaseService;
use planner_business_contracts::services::sprints::ISprintService;
use planner_business_contracts::services::tags::ITagService;
use planner_business_contracts::services::work_items::IWorkItemService;
use planner_data::capabilities::{CentralScope, ICreateRepository, IReadRepository};
use planner_data::page::LockMode;
use planner_data_mariadb::repositories::central::{ProjectRepository, UserRepository};
use planner_data_mariadb::repositories::project::TagRepository;
use planner_domain::entities::{NewTag, WorkItem};
use planner_domain::enums::{BoardColumnKind, Role, SprintState};
use planner_domain::ids::{ProjectId, TagId, UserId};
use planner_domain::values::{ProjectName, TagName};
use race_support::{Counts, Direct, Tally, assert_no_failure, count_transactions, outcome, race};
use support::{Method, StatusCode, TestServer, TokenFixture};

/// The project of every test.
const P: &str = "conc";

/// Repetitions of each race (task #122).
const N: u32 = 50;

/// A server with the project [`P`], its owner, a token of the owner, and an
/// administrator session.
struct World {
    server: TestServer,
    owner: u32,
    owner_token: TokenFixture,
    owner_caller: Caller,
    admin: u32,
    admin_caller: Caller,
}

impl World {
    async fn start() -> Self {
        Self::start_with(|_| {}).await
    }

    async fn start_with(configure: impl FnOnce(&mut config::Config)) -> Self {
        count_transactions();
        let server = TestServer::start_with(configure).await;
        let admin = server.admin("admin-1").await;
        let owner = server.user("owner-1").await;
        let admin_session = server.session(admin).await;
        server.create_project(&admin_session, P, &[owner]).await;
        let owner_token = server.token(owner).await;
        let owner_caller = server.token_caller(&owner_token).await;
        let admin_caller = server.session_caller(&admin_session).await;
        Self {
            server,
            owner,
            owner_token,
            owner_caller,
            admin,
            admin_caller,
        }
    }

    fn project() -> ProjectName {
        ProjectName::new(P).expect("project name")
    }

    async fn project_id(&self) -> ProjectId {
        let mut fixtures = self.server.fixtures().await;
        let id = fixtures.project_id(P).await;
        fixtures.close().await;
        ProjectId::new(id)
    }

    /// Creates a Work Item of `kind` as `caller`.
    async fn create_wi(
        &self,
        caller: &Caller,
        kind: &str,
        title: &str,
        parent: Option<u32>,
    ) -> Result<WorkItem, BusinessError> {
        let input = NewWorkItemInput {
            kind: Some(kind.to_owned()),
            title: Some(title.to_owned()),
            desc: Some("Concurrency test item.".to_owned()),
            parent,
            ..NewWorkItemInput::default()
        };
        self.server
            .services()
            .work_items()
            .create_work_item(caller, P, &input)
            .await
            .map(|view| view.item)
    }

    /// Creates a task as the owner; panics when refused.
    async fn task(&self, title: &str) -> u32 {
        self.create_wi(&self.owner_caller, "task", title, None)
            .await
            .unwrap_or_else(|e| panic!("create {title}: {} {}", e.code().as_str(), e.detail()))
            .id
            .get()
    }

    async fn tag(&self, name: &str) -> u16 {
        let input = NewTagInput {
            name: Some(name.to_owned()),
            ..NewTagInput::default()
        };
        self.server
            .services()
            .tags()
            .create_tag(&self.owner_caller, P, &input)
            .await
            .unwrap_or_else(|e| panic!("create tag {name}: {}", e.detail()))
            .id
            .get()
    }

    async fn board(&self, name: &str, tags: &[u16]) -> BoardSummary {
        let input = NewBoardInput {
            name: Some(name.to_owned()),
            tags: tags.to_vec(),
        };
        self.server
            .services()
            .boards()
            .create_board(&self.owner_caller, P, &input)
            .await
            .unwrap_or_else(|e| panic!("create board {name}: {}", e.detail()))
    }

    async fn add_member(&self, user: u32, role: &str) {
        let input = NewMemberInput {
            user: Some(user),
            role: Some(role.to_owned()),
        };
        self.server
            .services()
            .access()
            .add_member(&self.admin_caller, P, &input)
            .await
            .unwrap_or_else(|e| panic!("add member {user}: {}", e.detail()));
    }

    async fn owners(&self) -> Vec<u32> {
        let members = self
            .server
            .services()
            .access()
            .list_members(&self.admin_caller, P, &PageInput::default())
            .await
            .expect("list members");
        members
            .items
            .iter()
            .filter(|m| m.role == Role::Owner)
            .map(|m| m.user.id.get())
            .collect()
    }

    async fn card_violations(&self, direct: &Direct) -> race_support::CardViolations {
        direct.card_violations(&Self::project()).await
    }
}

/// The column of `board` of `kind`.
fn column(board: &BoardSummary, kind: BoardColumnKind) -> u16 {
    board
        .columns
        .iter()
        .find(|c| c.kind == kind)
        .map(|c| c.id.get())
        .expect("the column exists")
}

/// Asserts that `(a, b)` is one of `allowed`.
#[track_caller]
fn assert_one_of(name: &str, i: u32, pair: (&str, &str), allowed: &[(&str, &str)]) {
    assert!(
        allowed.contains(&pair),
        "{name} #{i}: outcome {pair:?} is not one a serial order allows ({allowed:?})"
    );
}

// --- races ------------------------------------------------------------------------------------

/// FR-ACC-014: two concurrent removals of the two owners of a project, by an administrator:
/// one succeeds, the other is refused with `ACC_LAST_OWNER`; one owner remains.
#[tokio::test(flavor = "multi_thread")]
async fn last_owner_removal_race() {
    let world = World::start().await;
    let second = world.server.user("owner-2").await;
    world.add_member(second, "owner").await;
    let access = world.server.services().access();
    let counts = Counts::start();
    let mut tally = Tally::default();
    for i in 0..N {
        let (a, b) = race(
            i,
            access.remove_member(&world.admin_caller, P, world.owner),
            access.remove_member(&world.admin_caller, P, second),
        )
        .await;
        assert_no_failure("remove the first owner", &a);
        assert_no_failure("remove the second owner", &b);
        let pair = (outcome(&a), outcome(&b));
        assert_one_of(
            "last owner",
            i,
            pair,
            &[("ok", "ACC_LAST_OWNER"), ("ACC_LAST_OWNER", "ok")],
        );
        tally.add(pair.0, pair.1);
        let owners = world.owners().await;
        assert_eq!(owners.len(), 1, "#{i}: one owner remains: {owners:?}");
        let removed = if a.is_ok() { world.owner } else { second };
        world.add_member(removed, "owner").await;
    }
    tally.report("last_owner_removal", counts.finish());
    world.server.stop().await;
}

/// FR-ACC-016: two administrators remove each other's administrator role concurrently: one
/// succeeds; the other is refused (`ACC_LAST_ADMIN`, or `FORBIDDEN` when the first removal
/// already took the caller's role); exactly one administrator remains.
#[tokio::test(flavor = "multi_thread")]
async fn last_admin_demotion_race() {
    let world = World::start().await;
    let second = world.server.admin("admin-2").await;
    let second_session = world.server.session(second).await;
    let second_caller = world.server.session_caller(&second_session).await;
    let access = world.server.services().access();
    let identity = world.server.services().identity();
    let counts = Counts::start();
    let mut tally = Tally::default();
    for i in 0..N {
        let (a, b) = race(
            i,
            access.remove_admin(&world.admin_caller, second),
            access.remove_admin(&second_caller, world.admin),
        )
        .await;
        assert_no_failure("first administrator removes the second", &a);
        assert_no_failure("second administrator removes the first", &b);
        let pair = (outcome(&a), outcome(&b));
        assert_one_of(
            "last admin",
            i,
            pair,
            &[
                ("ok", "ACC_LAST_ADMIN"),
                ("ok", "FORBIDDEN"),
                ("ACC_LAST_ADMIN", "ok"),
                ("FORBIDDEN", "ok"),
            ],
        );
        tally.add(pair.0, pair.1);
        let (remaining, remaining_caller, demoted) = if a.is_ok() {
            (world.admin, &world.admin_caller, second)
        } else {
            (second, &second_caller, world.admin)
        };
        let users = identity
            .list_users(remaining_caller, &PageInput::default())
            .await
            .expect("list users");
        let admins: Vec<u32> = users
            .items
            .iter()
            .filter(|u| u.is_admin && !u.is_deactivated)
            .map(|u| u.user.id.get())
            .collect();
        assert_eq!(
            admins,
            [remaining],
            "#{i}: exactly one administrator remains"
        );
        access
            .grant_admin(remaining_caller, demoted)
            .await
            .unwrap_or_else(|e| panic!("#{i}: grant back: {}", e.detail()));
    }
    tally.report("last_admin_demotion", counts.finish());
    world.server.stop().await;
}

/// FR-SPR-008 / BR-SPR-001: two planned Sprints activated concurrently: one becomes active, the
/// other is refused with `SPR_ALREADY_ACTIVE` carrying the active one's id as `active_sprint`
/// and stays planned (testing.md Concurrency; TOQ-055).
#[tokio::test(flavor = "multi_thread")]
async fn second_active_sprint_race() {
    let world = World::start().await;
    let sprints = world.server.services().sprints();
    let counts = Counts::start();
    let mut tally = Tally::default();
    for i in 0..N {
        let mut ids = [0_u16; 2];
        for (k, id) in ids.iter_mut().enumerate() {
            let input = NewSprintInput {
                name: Some(format!("s{i}-{k}")),
                goal: None,
                startdt: Some("2027-01-04".to_owned()),
                enddt: Some("2027-01-15".to_owned()),
            };
            *id = sprints
                .create_sprint(&world.owner_caller, P, &input)
                .await
                .unwrap_or_else(|e| panic!("create sprint: {}", e.detail()))
                .sprint
                .id
                .get();
        }
        let (a, b) = race(
            i,
            sprints.activate_sprint(&world.owner_caller, P, ids[0]),
            sprints.activate_sprint(&world.owner_caller, P, ids[1]),
        )
        .await;
        assert_no_failure("activate the first Sprint", &a);
        assert_no_failure("activate the second Sprint", &b);
        let pair = (outcome(&a), outcome(&b));
        assert_one_of(
            "second active sprint",
            i,
            pair,
            &[("ok", "SPR_ALREADY_ACTIVE"), ("SPR_ALREADY_ACTIVE", "ok")],
        );
        tally.add(pair.0, pair.1);
        let (active, planned) = if a.is_ok() {
            (ids[0], ids[1])
        } else {
            (ids[1], ids[0])
        };
        // FR-SPR-008 (TOQ-055): the refusal comes from the locking read, naming the winner,
        // never from the constraint safety net (which carries no `active_sprint`).
        let refused = if a.is_ok() { &b } else { &a };
        let refused = refused.as_ref().expect_err("one refused");
        assert_eq!(
            refused.extension(),
            Some(&ErrorExtension::ActiveSprint(u32::from(active))),
            "#{i}: {}",
            refused.detail()
        );
        let caller = &world.owner_caller;
        let state = |id| async move {
            sprints
                .get_sprint(caller, P, id)
                .await
                .expect("get sprint")
                .sprint
                .state()
        };
        assert_eq!(state(active).await, SprintState::Active, "#{i}");
        assert_eq!(state(planned).await, SprintState::Planned, "#{i}");
        sprints
            .close_sprint(&world.owner_caller, P, active)
            .await
            .unwrap_or_else(|e| panic!("#{i}: close: {}", e.detail()));
    }
    tally.report("second_active_sprint", counts.finish());
    world.server.stop().await;
}

/// A refused deletion names the Work Item assigned meanwhile as `assigned_items`.
fn names_assigned<T>(deleted: &Result<T, BusinessError>, task: u32, i: u32) {
    if let Err(refused) = deleted {
        assert_eq!(
            refused.extension(),
            Some(&ErrorExtension::AssignedItems(vec![task])),
            "#{i}: {}",
            refused.detail()
        );
    }
}

/// FR-SPR-021 / FR-REL-016: the deletion of a Sprint (Release) raced with the assignment of a
/// Work Item to it: either the deletion succeeds and the assignment is refused
/// `REFERENCE_NOT_FOUND`, or the deletion is refused with `assigned_items` naming the Work Item
/// (testing.md Concurrency; data-integrity-and-concurrency.md, Rule enforcement).
#[tokio::test(flavor = "multi_thread")]
async fn sprint_and_release_deletion_vs_assignment_race() {
    let world = World::start().await;
    let services = world.server.services();
    let (sprints, releases, work_items) = (
        services.sprints(),
        services.releases(),
        services.work_items(),
    );
    let caller = &world.owner_caller;
    let counts = Counts::start();
    let mut tally = Tally::default();
    for i in 0..N {
        let sprint = sprints
            .create_sprint(
                caller,
                P,
                &NewSprintInput {
                    name: Some(format!("d{i}")),
                    goal: None,
                    startdt: Some("2027-01-04".to_owned()),
                    enddt: Some("2027-01-15".to_owned()),
                },
            )
            .await
            .expect("create sprint")
            .sprint
            .id
            .get();
        let release = releases
            .create_release(
                caller,
                P,
                &NewReleaseInput {
                    name: Some(format!("d{i}")),
                    desc: None,
                    plandt: None,
                    releaseddt: None,
                },
            )
            .await
            .expect("create release")
            .release
            .id
            .get();
        let task = world.task(&format!("assign-{i}")).await;
        let to_sprint = WorkItemPatch {
            sprint: Some(Some(sprint)),
            ..WorkItemPatch::default()
        };
        let (deleted, assigned) = race(
            i,
            sprints.delete_sprint(caller, P, sprint),
            work_items.update_work_item(caller, P, task, &to_sprint),
        )
        .await;
        assert_no_failure("delete the Sprint", &deleted);
        assert_no_failure("assign to the Sprint", &assigned);
        let pair = (outcome(&deleted), outcome(&assigned));
        assert_one_of(
            "sprint deletion vs assignment",
            i,
            pair,
            &[("ok", "REFERENCE_NOT_FOUND"), ("SPR_HAS_ITEMS", "ok")],
        );
        tally.add(pair.0, pair.1);
        names_assigned(&deleted, task, i);
        let to_release = WorkItemPatch {
            release: Some(Some(release)),
            ..WorkItemPatch::default()
        };
        let (deleted, assigned) = race(
            i,
            releases.delete_release(caller, P, release),
            work_items.update_work_item(caller, P, task, &to_release),
        )
        .await;
        assert_no_failure("delete the Release", &deleted);
        assert_no_failure("assign to the Release", &assigned);
        let pair = (outcome(&deleted), outcome(&assigned));
        assert_one_of(
            "release deletion vs assignment",
            i,
            pair,
            &[("ok", "REFERENCE_NOT_FOUND"), ("REL_HAS_ITEMS", "ok")],
        );
        tally.add(pair.0, pair.1);
        names_assigned(&deleted, task, i);
    }
    tally.report("deletion_vs_assignment", counts.finish());
    world.server.stop().await;
}

/// FR-ACC-025: two concurrent adds of one user to the project, with different roles: one
/// succeeds, the other is refused `ACC_ALREADY_MEMBER` naming the first's role as
/// `current_role`, which the user then holds (testing.md Concurrency).
#[tokio::test(flavor = "multi_thread")]
async fn two_adds_of_one_user_race() {
    let world = World::start().await;
    let access = world.server.services().access();
    let counts = Counts::start();
    let mut tally = Tally::default();
    let input = |user: u32, role: &str| NewMemberInput {
        user: Some(user),
        role: Some(role.to_owned()),
    };
    for i in 0..N {
        let user = world.server.user(&format!("joiner-{i}")).await;
        let (as_viewer, as_member) = (input(user, "viewer"), input(user, "member"));
        let (a, b) = race(
            i,
            access.add_member(&world.owner_caller, P, &as_viewer),
            access.add_member(&world.owner_caller, P, &as_member),
        )
        .await;
        assert_no_failure("add as viewer", &a);
        assert_no_failure("add as member", &b);
        let pair = (outcome(&a), outcome(&b));
        assert_one_of(
            "two adds of one user",
            i,
            pair,
            &[("ok", "ACC_ALREADY_MEMBER"), ("ACC_ALREADY_MEMBER", "ok")],
        );
        tally.add(pair.0, pair.1);
        let (held, refused) = match (&a, &b) {
            (Ok(_), Err(refused)) => (Role::Viewer, refused),
            (Err(refused), Ok(_)) => (Role::Member, refused),
            _ => unreachable!("checked above"),
        };
        assert_eq!(
            refused.extension(),
            Some(&ErrorExtension::CurrentRole(held)),
            "#{i}: {}",
            refused.detail()
        );
        let members = access
            .list_members(
                &world.owner_caller,
                P,
                &PageInput {
                    limit: Some("200".to_owned()),
                    ..PageInput::default()
                },
            )
            .await
            .expect("list members");
        let roles: Vec<Role> = members
            .items
            .iter()
            .filter(|m| m.user.id.get() == user)
            .map(|m| m.role)
            .collect();
        assert_eq!(roles, [held], "#{i}: one role, the first's");
    }
    tally.report("two_adds_of_one_user", counts.finish());
    world.server.stop().await;
}

/// FR-SPR-007: two concurrent closes of one active Sprint: one closes it, the other is refused
/// with `SPR_INVALID_TRANSITION`.
#[tokio::test(flavor = "multi_thread")]
async fn two_closes_of_a_sprint_race() {
    let world = World::start().await;
    let sprints = world.server.services().sprints();
    let counts = Counts::start();
    let mut tally = Tally::default();
    for i in 0..N {
        let input = NewSprintInput {
            name: Some(format!("c{i}")),
            goal: None,
            startdt: Some("2027-01-04".to_owned()),
            enddt: Some("2027-01-15".to_owned()),
        };
        let id = sprints
            .create_sprint(&world.owner_caller, P, &input)
            .await
            .expect("create sprint")
            .sprint
            .id
            .get();
        sprints
            .activate_sprint(&world.owner_caller, P, id)
            .await
            .expect("activate sprint");
        let (a, b) = race(
            i,
            sprints.close_sprint(&world.owner_caller, P, id),
            sprints.close_sprint(&world.owner_caller, P, id),
        )
        .await;
        assert_no_failure("first close", &a);
        assert_no_failure("second close", &b);
        let pair = (outcome(&a), outcome(&b));
        assert_one_of(
            "two closes",
            i,
            pair,
            &[
                ("ok", "SPR_INVALID_TRANSITION"),
                ("SPR_INVALID_TRANSITION", "ok"),
            ],
        );
        tally.add(pair.0, pair.1);
        let state = sprints
            .get_sprint(&world.owner_caller, P, id)
            .await
            .expect("get sprint")
            .sprint
            .state();
        assert_eq!(state, SprintState::Closed, "#{i}");
    }
    tally.report("two_closes_of_a_sprint", counts.finish());
    world.server.stop().await;
}

/// FR-WI-023: the links x→y and y→x added concurrently: one is added, the other is refused
/// with `WI_BLOCKING_CYCLE`; exactly one link exists.
#[tokio::test(flavor = "multi_thread")]
async fn reverse_blocking_links_race() {
    let world = World::start().await;
    let items = world.server.services().work_items();
    let counts = Counts::start();
    let mut tally = Tally::default();
    let mut wrong = Vec::new();
    for i in 0..N {
        let x = world
            .create_wi(&world.owner_caller, "issue", &format!("x{i}"), None)
            .await
            .expect("create x")
            .id
            .get();
        let y = world
            .create_wi(&world.owner_caller, "issue", &format!("y{i}"), None)
            .await
            .expect("create y")
            .id
            .get();
        let (a, b) = race(
            i,
            items.add_blocking(&world.owner_caller, P, x, y),
            items.add_blocking(&world.owner_caller, P, y, x),
        )
        .await;
        assert_no_failure("x blocks y", &a);
        assert_no_failure("y blocks x", &b);
        let pair = (outcome(&a), outcome(&b));
        tally.add(pair.0, pair.1);
        let detail = items
            .get_work_item(&world.owner_caller, P, x)
            .await
            .expect("get x");
        let blocks = detail.blocks.iter().filter(|id| id.get() == y).count();
        let blocked = detail.blocked_by.iter().filter(|id| id.get() == y).count();
        let serial = matches!(
            pair,
            ("ok", "WI_BLOCKING_CYCLE") | ("WI_BLOCKING_CYCLE", "ok")
        ) && blocks + blocked == 1
            && (blocks == 1) == a.is_ok();
        if !serial {
            wrong.push(format!(
                "#{i}: outcome {pair:?}, x blocks y: {blocks}, y blocks x: {blocked}"
            ));
        }
    }
    let line = tally.report("reverse_blocking_links", counts.finish());
    assert!(
        wrong.is_empty(),
        "{} of {N} repetitions end in a state no serial order allows ({line}): {wrong:#?}",
        wrong.len()
    );
    world.server.stop().await;
}

/// BR-CLS-001 / FR-CLS-002: a parent closed while a child is created under it: either the
/// close wins and the create is refused with `CLS_PARENT_CLOSED`, or the create wins and the
/// close is refused with `CLS_OPEN_CHILDREN`; a closed parent never has an open child.
#[tokio::test(flavor = "multi_thread")]
async fn close_vs_child_create_race() {
    let world = World::start().await;
    let items = world.server.services().work_items();
    let counts = Counts::start();
    let mut tally = Tally::default();
    for i in 0..N {
        let parent = world
            .create_wi(&world.owner_caller, "userstory", &format!("story{i}"), None)
            .await
            .expect("create the parent")
            .id
            .get();
        let (a, b) = race(
            i,
            items.close_work_item(&world.owner_caller, P, parent),
            world.create_wi(
                &world.owner_caller,
                "task",
                &format!("child{i}"),
                Some(parent),
            ),
        )
        .await;
        assert_no_failure("close the parent", &a);
        assert_no_failure("create the child", &b);
        let pair = (outcome(&a), outcome(&b));
        assert_one_of(
            "close vs child create",
            i,
            pair,
            &[("ok", "CLS_PARENT_CLOSED"), ("CLS_OPEN_CHILDREN", "ok")],
        );
        tally.add(pair.0, pair.1);
        let closed = items
            .get_work_item(&world.owner_caller, P, parent)
            .await
            .expect("get the parent")
            .item
            .closeddt()
            .is_some();
        let children = items
            .list_work_items(
                &world.owner_caller,
                P,
                &WorkItemListInput {
                    filter: planner_business_contracts::dto::FilterInput {
                        pairs: vec![("parent".to_owned(), parent.to_string())],
                    },
                    ..WorkItemListInput::default()
                },
            )
            .await
            .expect("list the children")
            .page
            .items
            .len();
        assert_eq!(closed, a.is_ok(), "#{i}");
        assert_eq!(children, usize::from(b.is_ok()), "#{i}");
    }
    tally.report("close_vs_child_create", counts.finish());
    world.server.stop().await;
}

/// FR-KBN-021: four Work Items created concurrently all enter the `open` column of every board,
/// each at its own position; the cards match the board contents.
#[tokio::test(flavor = "multi_thread")]
async fn card_append_in_one_column_race() {
    let world = World::start().await;
    let direct = Direct::open(&world.server).await;
    let t = world.tag("wip").await;
    world.board("main", &[t]).await;
    world.board("second", &[]).await;
    let counts = Counts::start();
    let mut tally = Tally::default();
    let mut shared = Vec::new();
    for i in 0..N {
        let c = &world.owner_caller;
        let titles = [0, 1, 2, 3].map(|k| format!("append{i}-{k}"));
        let (a, b) = race(
            i,
            async {
                tokio::join!(
                    world.create_wi(c, "task", &titles[0], None),
                    world.create_wi(c, "task", &titles[1], None)
                )
            },
            async {
                tokio::join!(
                    world.create_wi(c, "task", &titles[2], None),
                    world.create_wi(c, "task", &titles[3], None)
                )
            },
        )
        .await;
        for result in [&a.0, &a.1, &b.0, &b.1] {
            assert_no_failure("create", result);
            assert!(result.is_ok(), "#{i}: every create succeeds");
        }
        tally.add("ok,ok", "ok,ok");
        let violations = world.card_violations(&direct).await;
        assert!(violations.contents.is_empty(), "#{i}: {violations:#?}");
        if !violations.positions.is_empty() {
            shared.push(format!("#{i}: {:?}", violations.positions));
        }
    }
    let line = tally.report("card_append_in_one_column", counts.finish());
    assert!(
        shared.is_empty(),
        "{} of {N} repetitions leave cards sharing a position ({line}): {shared:#?}",
        shared.len()
    );
    direct.close().await;
    world.server.stop().await;
}

/// UC-KBN-001: one card moved from `open` to two different columns concurrently: one move
/// succeeds, the other finds the card gone from `open` (`VALIDATION_FAILED`, `NOT_IN_COLUMN` on
/// `from`, FR-KBN-031, W19); the cards match the Work Item's tags.
#[tokio::test(flavor = "multi_thread")]
async fn two_card_moves_race() {
    let world = World::start().await;
    let direct = Direct::open(&world.server).await;
    let t1 = world.tag("doing").await;
    let t2 = world.tag("review").await;
    let board = world.board("flow", &[t1, t2]).await;
    let open = column(&board, BoardColumnKind::Open);
    let to1 = column(&board, BoardColumnKind::Tag(TagId::new(t1)));
    let to2 = column(&board, BoardColumnKind::Tag(TagId::new(t2)));
    let boards = world.server.services().boards();
    let counts = Counts::start();
    let mut tally = Tally::default();
    for i in 0..N {
        let wiid = world.task(&format!("card{i}")).await;
        let mv = |to: u16| CardMoveInput {
            wiid: Some(wiid),
            from: Some(open),
            to: Some(to),
            ..Default::default()
        };
        let (m1, m2) = (mv(to1), mv(to2));
        let (a, b) = race(
            i,
            boards.move_card(&world.owner_caller, P, board.id.get(), &m1),
            boards.move_card(&world.owner_caller, P, board.id.get(), &m2),
        )
        .await;
        assert_no_failure("move to the first column", &a);
        assert_no_failure("move to the second column", &b);
        let pair = (outcome(&a), outcome(&b));
        assert_one_of(
            "two card moves",
            i,
            pair,
            &[("ok", "VALIDATION_FAILED"), ("VALIDATION_FAILED", "ok")],
        );
        let refused = if a.is_ok() { &b } else { &a };
        let refused = refused.as_ref().expect_err("one refused");
        assert_eq!(refused.errors().len(), 1, "#{i}: {refused}");
        assert_eq!(
            (
                refused.errors()[0].field.as_ref(),
                refused.errors()[0].requirement
            ),
            ("from", "FR-KBN-031"),
            "#{i}"
        );
        assert_eq!(refused.errors()[0].work_items, Some(vec![wiid]), "#{i}");
        tally.add(pair.0, pair.1);
        let violations = world.card_violations(&direct).await;
        assert!(violations.is_empty(), "#{i}: {violations:#?}");
    }
    tally.report("two_card_moves", counts.finish());
    direct.close().await;
    world.server.stop().await;
}

/// FR-KBN-070: a `Create list` and a `Remove list` of one board at once both apply, whatever
/// the order, and the third column stays; the cards match the board contents. FR-KBN-068: of
/// two saves of forms opened on the same configuration, one applies and the other is refused.
#[tokio::test(flavor = "multi_thread")]
async fn board_column_changes_race() {
    let world = World::start().await;
    let direct = Direct::open(&world.server).await;
    let kept = world.tag("kept").await;
    let (mut on, mut off) = (world.tag("a").await, world.tag("b").await);
    let mut board = world.board("flow", &[on, kept]).await;
    let id = board.id.get();
    let wiid = world.task("card").await;
    world
        .server
        .services()
        .work_items()
        .apply_tag(&world.owner_caller, P, wiid, on)
        .await
        .expect("apply tag");
    let boards = world.server.services().boards();
    let owner = &world.owner_caller;
    let counts = Counts::start();
    let mut tally = Tally::default();
    for i in 0..N {
        let add = NewColumnInput { tag: Some(off) };
        let leaving = column(&board, BoardColumnKind::Tag(TagId::new(on)));
        let (a, b) = race(
            i,
            boards.add_column(owner, P, id, &add),
            boards.remove_column(owner, P, id, leaving),
        )
        .await;
        assert_no_failure("Create list", &a);
        assert_no_failure("Remove list", &b);
        let pair = (outcome(&a), outcome(&b));
        assert_one_of("one column each", i, pair, &[("ok", "ok")]);
        tally.add(pair.0, pair.1);
        board = boards
            .board_summary(owner, P, id)
            .await
            .expect("read board");
        let kinds: Vec<BoardColumnKind> = board.columns.iter().map(|c| c.kind).collect();
        assert_eq!(
            kinds,
            [
                BoardColumnKind::Open,
                BoardColumnKind::Tag(TagId::new(kept)),
                BoardColumnKind::Tag(TagId::new(off)),
                BoardColumnKind::Closed,
            ],
            "#{i}"
        );
        let violations = world.card_violations(&direct).await;
        assert!(violations.is_empty(), "#{i}: {violations:#?}");
        std::mem::swap(&mut on, &mut off);

        let base = BoardBase {
            name: board.name.as_str().to_owned(),
            tags: vec![kept, on],
        };
        let save = |name: &str| BoardPatch {
            name: Some(format!("{name}{i}")),
            tags: Some(vec![kept, on]),
            base: Some(base.clone()),
        };
        let (first, second) = (save("first"), save("second"));
        let (a, b) = race(
            i,
            boards.update_board(owner, P, id, &first),
            boards.update_board(owner, P, id, &second),
        )
        .await;
        assert_no_failure("first save", &a);
        assert_no_failure("second save", &b);
        assert_one_of(
            "two saves",
            i,
            (outcome(&a), outcome(&b)),
            &[("ok", "KBN_BOARD_CHANGED"), ("KBN_BOARD_CHANGED", "ok")],
        );
    }
    tally.report("board_column_changes", counts.finish());
    direct.close().await;
    world.server.stop().await;
}

/// FR-TAG-006, FR-KBN-004…006: a tag applied twice concurrently (one success, one
/// `TAG_ALREADY_APPLIED`), then removed twice concurrently (one success, one `NOT_FOUND`); the
/// cards follow the tags.
#[tokio::test(flavor = "multi_thread")]
async fn tag_apply_and_remove_race() {
    let world = World::start().await;
    let direct = Direct::open(&world.server).await;
    let t = world.tag("blocked").await;
    world.board("tags", &[t]).await;
    let items = world.server.services().work_items();
    let counts = Counts::start();
    let mut tally = Tally::default();
    for i in 0..N {
        let wiid = world.task(&format!("tagged{i}")).await;
        let (a, b) = race(
            i,
            items.apply_tag(&world.owner_caller, P, wiid, t),
            items.apply_tag(&world.owner_caller, P, wiid, t),
        )
        .await;
        assert_no_failure("apply", &a);
        assert_no_failure("apply", &b);
        let pair = (outcome(&a), outcome(&b));
        assert_one_of(
            "two applies",
            i,
            pair,
            &[("ok", "TAG_ALREADY_APPLIED"), ("TAG_ALREADY_APPLIED", "ok")],
        );
        tally.add(pair.0, pair.1);
        let violations = world.card_violations(&direct).await;
        assert!(violations.is_empty(), "#{i} after apply: {violations:#?}");

        let (a, b) = race(
            i,
            items.remove_tag(&world.owner_caller, P, wiid, t),
            items.remove_tag(&world.owner_caller, P, wiid, t),
        )
        .await;
        assert_no_failure("remove", &a);
        assert_no_failure("remove", &b);
        let pair = (outcome(&a), outcome(&b));
        assert_one_of(
            "two removals",
            i,
            pair,
            &[("ok", "NOT_FOUND"), ("NOT_FOUND", "ok")],
        );
        tally.add(pair.0, pair.1);
        let violations = world.card_violations(&direct).await;
        assert!(violations.is_empty(), "#{i} after remove: {violations:#?}");
    }
    tally.report("tag_apply_and_remove", counts.finish());
    direct.close().await;
    world.server.stop().await;
}

/// Permission check in writes (FR-AUTH-008, NFR-SEC-001): a member's role removed while the
/// member writes with a token: the write succeeds (it came first) or is refused with
/// `FORBIDDEN` naming no role and `member` (the removal came first: FR-ACC-024, W18); the
/// removal always succeeds.
#[tokio::test(flavor = "multi_thread")]
async fn role_removal_vs_write_race() {
    let world = World::start().await;
    let member = world.server.user("member-1").await;
    world.add_member(member, "member").await;
    let token = world.server.token(member).await;
    let member_caller = world.server.token_caller(&token).await;
    let access = world.server.services().access();
    let counts = Counts::start();
    let mut tally = Tally::default();
    for i in 0..N {
        let (a, b) = race(
            i,
            access.remove_member(&world.admin_caller, P, member),
            world.create_wi(&member_caller, "task", &format!("w{i}"), None),
        )
        .await;
        assert_no_failure("remove the member", &a);
        assert_no_failure("write", &b);
        let pair = (outcome(&a), outcome(&b));
        assert_one_of(
            "role removal vs write",
            i,
            pair,
            &[("ok", "ok"), ("ok", "FORBIDDEN")],
        );
        if let Err(refused) = &b {
            assert_eq!(
                refused.extension(),
                Some(&ErrorExtension::RoleRefusal {
                    caller_role: None,
                    required_role: planner_domain::enums::Role::Member,
                }),
                "#{i}: {refused}"
            );
        }
        tally.add(pair.0, pair.1);
        world.add_member(member, "member").await;
    }
    tally.report("role_removal_vs_write", counts.finish());
    world.server.stop().await;
}

/// Permission check in writes (FR-IDN-014, U 2026-12-02): a user deactivated while writing with
/// their token: the deactivation succeeds; the write succeeds (it came first) or is refused
/// (the deactivation came first). The deactivation also revokes the token, so the refused
/// write meets a deactivated user and a revoked token: credential checks come before user
/// checks, so it is refused 401 `TOKEN_REVOKED` (user decision 2026-12-02, DECISION on #122).
#[tokio::test(flavor = "multi_thread")]
async fn deactivation_vs_write_with_token_race() {
    let world = World::start().await;
    let identity = world.server.services().identity();
    let counts = Counts::start();
    let mut tally = Tally::default();
    for i in 0..N {
        let user = world.server.user(&format!("writer-{i}")).await;
        world.add_member(user, "member").await;
        let token = world.server.token(user).await;
        let caller = world.server.token_caller(&token).await;
        let (a, b) = race(
            i,
            identity.deactivate_user(&world.admin_caller, user),
            world.create_wi(&caller, "task", &format!("d{i}"), None),
        )
        .await;
        assert_no_failure("deactivate", &a);
        assert_no_failure("write", &b);
        let pair = (outcome(&a), outcome(&b));
        assert_one_of(
            "deactivation vs write",
            i,
            pair,
            &[("ok", "ok"), ("ok", "TOKEN_REVOKED")],
        );
        if let Err(error) = &b {
            assert_eq!(error.kind(), ErrorKind::Unauthenticated, "#{i}: 401");
        }
        tally.add(pair.0, pair.1);
    }
    tally.report("deactivation_vs_write_with_token", counts.finish());
    world.server.stop().await;
}

/// The owners of `project`, read by the administrator.
async fn owners_of(world: &World, project: &str) -> Vec<u32> {
    world
        .server
        .services()
        .access()
        .list_members(&world.admin_caller, project, &PageInput::default())
        .await
        .expect("list members")
        .items
        .iter()
        .filter(|m| m.role == Role::Owner)
        .map(|m| m.user.id.get())
        .collect()
}

/// FR-IDN-018, L7 (task #189): a user, one of two owners of [`P`], is deactivated while the
/// owner of a second project makes them owner there and then demotes themself to member. The
/// deactivation re-reads the user's owned projects under its locks, so in every serial order
/// both projects keep an owner: the deactivation came first (the grant is refused with
/// `ACC_USER_DEACTIVATED`), came between the grant and the demotion (the demotion is refused
/// with `ACC_LAST_OWNER`), or came last (refused with `ACC_LAST_OWNER`).
#[tokio::test(flavor = "multi_thread")]
async fn deactivation_vs_ownership_of_a_second_project_race() {
    const Q: &str = "conc2";
    let world = World::start().await;
    let other = world.server.user("owner-q").await;
    let admin_session = world.server.session(world.admin).await;
    world
        .server
        .create_project(&admin_session, Q, &[other])
        .await;
    let other_session = world.server.session(other).await;
    let other_caller = world.server.session_caller(&other_session).await;
    let identity = world.server.services().identity();
    let access = world.server.services().access();
    let role = |name: &str| MemberPatch {
        role: Some(name.to_owned()),
    };
    let counts = Counts::start();
    let mut tally = Tally::default();
    for i in 0..N {
        let user = world.server.user(&format!("leaver-{i}")).await;
        world.add_member(user, "owner").await;
        let grant = NewMemberInput {
            user: Some(user),
            role: Some("owner".to_owned()),
        };
        let (a, (added, demoted)) = race(
            i,
            identity.deactivate_user(&world.admin_caller, user),
            async {
                let added = access.add_member(&other_caller, Q, &grant).await;
                let demoted = match added {
                    Ok(_) => Some(
                        access
                            .update_member(&other_caller, Q, other, &role("member"))
                            .await,
                    ),
                    Err(_) => None,
                };
                (added, demoted)
            },
        )
        .await;
        assert_no_failure("deactivate", &a);
        assert_no_failure("grant", &added);
        let demotion = demoted.as_ref().map_or("-", |d| {
            assert_no_failure("demote", d);
            outcome(d)
        });
        let b = format!("{} + {demotion}", outcome(&added));
        assert!(
            [
                ("ok", "ACC_USER_DEACTIVATED + -"),
                ("ok", "ok + ACC_LAST_OWNER"),
                ("ACC_LAST_OWNER", "ok + ok"),
            ]
            .contains(&(outcome(&a), b.as_str())),
            "#{i}: outcome ({}, {b}) is not one a serial order allows",
            outcome(&a)
        );
        tally.add(outcome(&a), &b);
        let owners_p = world.owners().await;
        let owners_q = owners_of(&world, Q).await;
        assert!(!owners_p.is_empty(), "#{i}: {P} keeps an owner");
        assert!(!owners_q.is_empty(), "#{i}: {Q} keeps an owner");
        // Back to `other` as the only owner of Q.
        if !owners_q.contains(&other) {
            access
                .update_member(&world.admin_caller, Q, other, &role("owner"))
                .await
                .unwrap_or_else(|e| panic!("#{i}: restore the owner: {}", e.detail()));
        }
        if a.is_err() {
            access
                .remove_member(&world.admin_caller, Q, user)
                .await
                .unwrap_or_else(|e| panic!("#{i}: remove the user: {}", e.detail()));
        }
    }
    tally.report("deactivation_vs_ownership", counts.finish());
    world.server.stop().await;
}

/// The assignee `PATCH` of Work Item `wi` as `caller` (FR-WI-028).
async fn assign_to(
    world: &World,
    caller: &Caller,
    wi: u32,
    user: u32,
) -> Result<planner_business_contracts::dto::WorkItemDetail, BusinessError> {
    world
        .server
        .services()
        .work_items()
        .update_work_item(
            caller,
            P,
            wi,
            &WorkItemPatch {
                assignee: Some(Some(user)),
                ..WorkItemPatch::default()
            },
        )
        .await
}

/// The assignee id of Work Item `wi`, read by the owner.
async fn assignee_of(world: &World, wi: u32) -> Option<u32> {
    world
        .server
        .services()
        .work_items()
        .get_work_item(&world.owner_caller, P, wi)
        .await
        .expect("read the Work Item")
        .assignee
        .map(|a| a.id.get())
}

/// FR-WI-030, FR-WI-033 (testing.md › Work Item assignee, concurrency; rmp #217): a member is
/// removed from the project while the owner assigns a Work Item to them. The eligibility is
/// checked under an S lock of the role row and the removal takes X on the `projects` row the
/// permission check holds S, so the assignment either came first (both succeed and the
/// assignee stays, FR-WI-033) or came after the removal (refused `WI_ASSIGNEE_INELIGIBLE` and
/// the Work Item unassigned).
#[tokio::test(flavor = "multi_thread")]
async fn assignment_vs_assignee_removal_race() {
    let world = World::start().await;
    let member = world.server.user("member-1").await;
    world.add_member(member, "member").await;
    let wi = world.task("assigned").await;
    let access = world.server.services().access();
    let counts = Counts::start();
    let mut tally = Tally::default();
    for i in 0..N {
        let (a, b) = race(
            i,
            access.remove_member(&world.admin_caller, P, member),
            assign_to(&world, &world.owner_caller, wi, member),
        )
        .await;
        assert_no_failure("remove the member", &a);
        assert_no_failure("assign", &b);
        let pair = (outcome(&a), outcome(&b));
        assert_one_of(
            "assignee removal vs assignment",
            i,
            pair,
            &[("ok", "ok"), ("ok", "WI_ASSIGNEE_INELIGIBLE")],
        );
        let want = b.is_ok().then_some(member);
        assert_eq!(assignee_of(&world, wi).await, want, "#{i}");
        tally.add(pair.0, pair.1);
        // Back to the start: unassigned, the user a member again.
        world
            .server
            .services()
            .work_items()
            .update_work_item(
                &world.owner_caller,
                P,
                wi,
                &WorkItemPatch {
                    assignee: Some(None),
                    ..WorkItemPatch::default()
                },
            )
            .await
            .expect("unassign");
        world.add_member(member, "member").await;
    }
    tally.report("assignment_vs_assignee_removal", counts.finish());
    world.server.stop().await;
}

/// FR-WI-030, FR-IDN-033 (testing.md › Work Item assignee, concurrency; rmp #217): a member is
/// deactivated while the owner assigns a Work Item to them. The eligibility check holds S on
/// the user's `users` row, which the deactivation locks X, so the assignment came first (both
/// succeed and the deactivated user stays the assignee, FR-WI-033) or after (refused
/// `WI_ASSIGNEE_INELIGIBLE`).
#[tokio::test(flavor = "multi_thread")]
async fn assignment_vs_assignee_deactivation_race() {
    let world = World::start().await;
    let identity = world.server.services().identity();
    let counts = Counts::start();
    let mut tally = Tally::default();
    for i in 0..N {
        let user = world.server.user(&format!("assignee-{i}")).await;
        world.add_member(user, "member").await;
        let wi = world.task(&format!("a{i}")).await;
        let (a, b) = race(
            i,
            identity.deactivate_user(&world.admin_caller, user),
            assign_to(&world, &world.owner_caller, wi, user),
        )
        .await;
        assert_no_failure("deactivate", &a);
        assert_no_failure("assign", &b);
        let pair = (outcome(&a), outcome(&b));
        assert_one_of(
            "assignee deactivation vs assignment",
            i,
            pair,
            &[("ok", "ok"), ("ok", "WI_ASSIGNEE_INELIGIBLE")],
        );
        let want = b.is_ok().then_some(user);
        assert_eq!(assignee_of(&world, wi).await, want, "#{i}");
        tally.add(pair.0, pair.1);
    }
    tally.report("assignment_vs_assignee_deactivation", counts.finish());
    world.server.stop().await;
}

// --- retry ------------------------------------------------------------------------------------

/// Holds X on the project's `projects` row in a transaction of `direct`.
async fn lock_project(world: &World, direct: &Direct) -> race_support::Tx {
    let mut tx = direct.begin().await;
    ProjectRepository::new(direct.pool())
        .get_locked(
            &mut tx,
            &CentralScope,
            &world.project_id().await,
            LockMode::Exclusive,
        )
        .await
        .expect("lock the project row")
        .expect("the project row exists");
    tx
}

/// L4: a write waiting on a row held X past `innodb_lock_wait_timeout` (5 s) gets 1205, is
/// rolled back and retried, and succeeds once the lock is released.
#[tokio::test(flavor = "multi_thread")]
async fn lock_wait_timeout_is_retried_to_success() {
    let world = World::start().await;
    let direct = Direct::open(&world.server).await;
    let tx = lock_project(&world, &direct).await;
    let counts = Counts::start();
    let started = Instant::now();
    let (result, ()) = tokio::join!(world.task_result("after-1205"), async {
        tokio::time::sleep(Duration::from_millis(6_500)).await;
        direct.rollback(tx).await;
    });
    let elapsed = started.elapsed();
    let counts = counts.finish();
    eprintln!(
        "RETRY 1205: outcome={}, elapsed={elapsed:?}, {counts:?}",
        outcome(&result)
    );
    assert!(
        result.is_ok(),
        "the write succeeds after the retry: {:?}",
        result.err()
    );
    assert!(
        elapsed >= Duration::from_secs(5),
        "it waited for the timeout: {elapsed:?}"
    );
    assert_eq!(counts.tx.retries, 1, "one retry: {counts:?}");
    if let Some(deadlocks) = counts.deadlocks {
        assert_eq!(deadlocks, 0, "a timeout, not a deadlock: {counts:?}");
    }
    direct.close().await;
    world.server.stop().await;
}

/// L4: a deadlock (1213) between a write and a transaction that holds X on the acting user's
/// row and then asks for X on the project row: `InnoDB` rolls back the write (the smaller
/// transaction), which is retried and succeeds, well before any lock wait timeout.
#[tokio::test(flavor = "multi_thread")]
async fn deadlock_is_retried_to_success() {
    let world = World::start().await;
    let direct = Direct::open(&world.server).await;
    let project = World::project();
    let mut tx = direct.begin().await;
    // Rows inserted make this transaction the larger one, so the write is the deadlock victim.
    let tags = TagRepository::new(direct.pool());
    for k in 0..30 {
        let name = TagName::new(&format!("heavy{k}")).expect("tag name");
        tags.create(
            Some(&mut tx),
            &project,
            &NewTag::new(name, None, None, None),
        )
        .await
        .expect("insert a tag");
    }
    UserRepository::new(direct.pool())
        .get_locked(
            &mut tx,
            &CentralScope,
            &UserId::new(world.owner).expect("user id"),
            LockMode::Exclusive,
        )
        .await
        .expect("lock the owner's row")
        .expect("the owner exists");
    let project_id = world.project_id().await;
    let counts = Counts::start();
    let started = Instant::now();
    let (result, holder) = tokio::join!(world.task_result("after-1213"), async {
        // The write takes S on the project row, then waits for S on the owner's row.
        tokio::time::sleep(Duration::from_millis(500)).await;
        let locked = ProjectRepository::new(direct.pool())
            .get_locked(&mut tx, &CentralScope, &project_id, LockMode::Exclusive)
            .await;
        direct.rollback(tx).await;
        locked
    });
    let elapsed = started.elapsed();
    let counts = counts.finish();
    eprintln!(
        "RETRY 1213: outcome={}, elapsed={elapsed:?}, {counts:?}",
        outcome(&result)
    );
    assert!(
        matches!(holder, Ok(Some(_))),
        "the larger transaction survives the deadlock: {holder:?}"
    );
    assert!(
        result.is_ok(),
        "the write succeeds after the retry: {:?}",
        result.err()
    );
    assert!(
        elapsed < Duration::from_secs(5),
        "no lock wait timeout: {elapsed:?}"
    );
    assert_eq!(counts.tx.retries, 1, "one retry: {counts:?}");
    if let Some(deadlocks) = counts.deadlocks {
        assert_eq!(
            deadlocks, 1,
            "the conflict is a deadlock (1213): {counts:?}"
        );
    }
    direct.close().await;
    world.server.stop().await;
}

/// L4, web-api.md Errors: four consecutive conflicts (1205 at each attempt) end in HTTP 503
/// `RETRY_EXHAUSTED` after 3 retries.
#[tokio::test(flavor = "multi_thread")]
async fn four_conflicts_end_in_retry_exhausted() {
    let world = World::start().await;
    let direct = Direct::open(&world.server).await;
    let tx = lock_project(&world, &direct).await;
    let counts = Counts::start();
    let started = Instant::now();
    let response = post_task(&world, "never").await;
    let elapsed = started.elapsed();
    direct.rollback(tx).await;
    let counts = counts.finish();
    let status = response.status();
    let body: serde_json::Value = response.json().await.expect("problem details");
    eprintln!("RETRY exhausted: status={status}, body={body}, elapsed={elapsed:?}, {counts:?}");
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body["code"], "RETRY_EXHAUSTED");
    assert_eq!(counts.tx.retries, 3, "three retries: {counts:?}");
    assert!(
        elapsed >= Duration::from_secs(20),
        "four timeouts: {elapsed:?}"
    );
    direct.close().await;
    world.server.stop().await;
}

/// DA7, web-api.md Errors: with a pool of one connection held by a request waiting on a lock,
/// a second request waits 2 s for a connection and ends in HTTP 503 `POOL_EXHAUSTED`; the
/// first succeeds once the lock is released.
#[tokio::test(flavor = "multi_thread")]
async fn held_pool_ends_in_pool_exhausted() {
    let world = World::start_with(|config| {
        config.db.pool_max = NonZeroU32::new(1).expect("1 is not zero");
    })
    .await;
    let direct = Direct::open(&world.server).await;
    let tx = lock_project(&world, &direct).await;
    let first = {
        let client = world.server.client();
        let token = world.owner_token.clone();
        tokio::spawn(async move { post_task_with(&client, &token, "holder").await })
    };
    tokio::time::sleep(Duration::from_millis(1_000)).await;
    let started = Instant::now();
    let second = post_task(&world, "waiter").await;
    let elapsed = started.elapsed();
    direct.rollback(tx).await;
    let first = first.await.expect("the first request task");
    let status = second.status();
    let body: serde_json::Value = second.json().await.expect("problem details");
    eprintln!(
        "RETRY pool: second status={status}, body={body}, elapsed={elapsed:?}; first status={}",
        first.status()
    );
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body["code"], "POOL_EXHAUSTED");
    assert!(
        elapsed >= Duration::from_secs(2) && elapsed < Duration::from_secs(4),
        "the acquire timeout is 2 s: {elapsed:?}"
    );
    assert_eq!(
        first.status(),
        StatusCode::CREATED,
        "the first request succeeds"
    );
    direct.close().await;
    world.server.stop().await;
}

impl World {
    /// Creates a task as the owner and returns the result.
    async fn task_result(&self, title: &str) -> Result<WorkItem, BusinessError> {
        self.create_wi(&self.owner_caller, "task", title, None)
            .await
    }
}

/// `POST /api/v1/projects/{P}/workitems` with the owner's token.
async fn post_task(world: &World, title: &str) -> support::Response {
    post_task_with(&world.server.client(), &world.owner_token, title).await
}

async fn post_task_with(
    client: &support::TestClient,
    token: &TokenFixture,
    title: &str,
) -> support::Response {
    client
        .api(
            Method::POST,
            &format!("/api/v1/projects/{P}/workitems"),
            token,
        )
        .json(&serde_json::json!({
            "kind": "task",
            "title": title,
            "desc": "Concurrency test item.",
        }))
        .send()
        .await
        .expect("POST workitems")
}
