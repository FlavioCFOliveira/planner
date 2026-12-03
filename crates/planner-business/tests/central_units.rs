//! Tests of the central units of planner-business (task #177): Projects, Access, Identity and
//! Authentication, over the planner-testkit fakes, the controlled clock, a fake
//! `IIdentityProvider` and a recording `IPhotoStore` (LA16, LA24; testing.md › Layer tests:
//! Business; acceptance criteria of multi-project.md, actors-and-roles.md,
//! users-and-identity.md, cli-authentication.md).

mod support;

use std::time::Duration;

use planner_business::internal::identity_provider::IdpError;
use planner_business::internal::secrets::{base64url, sha256};
use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{
    LoginCallbackInput, MemberPatch, NewMemberInput, NewProjectInput, PageInput, PhotoInput,
    ProfilePatch, ProjectSettingsPatch, ProjectSwitcher, ReadableProject, TokenGrantInput,
    TokenIssueInput,
};
use planner_business_contracts::error::{Code, ErrorKind, FieldCode};
use planner_business_contracts::services::access::IAccessService as _;
use planner_business_contracts::services::authentication::IAuthenticationService as _;
use planner_business_contracts::services::identity::IIdentityService as _;
use planner_business_contracts::services::projects::IProjectService as _;
use planner_data::capabilities::{CentralScope, IReadRepository, IUpdateRepository};
use planner_data::error::DataError;
use planner_data::page::{Order, PageRequest};
use planner_data::photo_store::{IPhotoStore as _, PhotoFileName};
use planner_data::repositories::{
    IProjectRepository as _, IProjectRoleRepository as _, IUserRepository, ProjectRoleFilter,
    SessionFilter, TokenFilter,
};
use planner_domain::enums::{
    AuditAction, PlatformAuditEntity, ProjectAuditEntity, Role, TokenLevel,
};
use planner_domain::ids::{ProjectId, UserId};
use planner_domain::values::{DeviceId, IdpSubject, PhotoKey, ProjectName};
use support::*;

// =============================================================================================
// Helpers
// =============================================================================================

async fn roles_of_project(w: &World, project: ProjectId) -> Vec<(UserId, Role)> {
    let page = w
        .roles
        .list(
            None,
            &CentralScope,
            &ProjectRoleFilter {
                project: Some(project),
                user: None,
            },
            &PageRequest {
                after: None,
                limit: 200,
                order: Order::Asc,
            },
        )
        .await
        .expect("list roles");
    page.items.iter().map(|r| (r.user(), r.role)).collect()
}

async fn roles_of_user(w: &World, user: UserId) -> usize {
    w.roles
        .list(
            None,
            &CentralScope,
            &ProjectRoleFilter {
                project: None,
                user: Some(user),
            },
            &PageRequest {
                after: None,
                limit: 200,
                order: Order::Asc,
            },
        )
        .await
        .expect("list roles")
        .items
        .len()
}

async fn sessions_of(w: &World, user: UserId) -> usize {
    w.sessions
        .list(
            None,
            &CentralScope,
            &SessionFilter { user: Some(user) },
            &PageRequest {
                after: None,
                limit: 200,
                order: Order::Asc,
            },
        )
        .await
        .expect("list sessions")
        .items
        .len()
}

async fn tokens_of(w: &World, user: UserId) -> Vec<planner_domain::entities::Token> {
    w.tokens
        .list(
            None,
            &CentralScope,
            &TokenFilter { user: Some(user) },
            &PageRequest {
                after: None,
                limit: 200,
                order: Order::Asc,
            },
        )
        .await
        .expect("list tokens")
        .items
}

fn new_project(name: &str, owners: Vec<u32>) -> NewProjectInput {
    NewProjectInput {
        name: Some(name.to_owned()),
        owners,
    }
}

fn member_input(user: u32, role: &str) -> NewMemberInput {
    NewMemberInput {
        user: Some(user),
        role: Some(role.to_owned()),
    }
}

// =============================================================================================
// Projects (multi-project.md; FR-PRJ-*, FR-ACC-015/018/022, FR-AUD-013/014/015)
// =============================================================================================

#[tokio::test]
async fn fr_prj_005_create_project_activates_it_with_owner_roles_and_central_entries() {
    let w = World::new();
    let admin = w.user("admin", true).await;
    let a = w.user("ann", false).await;
    let b = w.user("bob", false).await;
    w.clock.set(at("2026-06-15T09:30:00"));
    let created = w
        .projects_unit()
        .create_project(
            &session(admin),
            &new_project("beta", vec![b.get(), a.get()]),
        )
        .await
        .expect("create");
    assert_eq!(created.name.as_str(), "beta");
    assert_eq!(created.role, None, "the admin is not an owner");
    let project = w
        .projects
        .find_by_name(None, &ProjectName::new("beta").expect("name"))
        .await
        .expect("find")
        .expect("project");
    assert_eq!(project.state(), planner_domain::enums::ProjectState::Active);
    let mut roles = roles_of_project(&w, project.id).await;
    roles.sort_by_key(|(user, _)| *user);
    assert_eq!(roles, vec![(a, Role::Owner), (b, Role::Owner)]);
    // The project database exists (provisioned) with its settings row.
    let settings = w
        .projects_unit()
        .get_settings(&session(admin), "beta")
        .await
        .expect("settings");
    assert_eq!(settings.desc, None);
    // Central entries: create project, create role per owner (FR-AUD-014), one createddt.
    let log = w.central_log().await;
    assert_eq!(log.len(), 3);
    assert_entry(
        &log[0],
        AuditAction::Create,
        PlatformAuditEntity::Project,
        u32::from(project.id.get()),
        admin,
    );
    assert!(
        log[1..]
            .iter()
            .all(|e| e.action() == AuditAction::Create && e.entity() == PlatformAuditEntity::Role)
    );
    assert!(
        log.iter()
            .all(|e| e.createddt() == at("2026-06-15T09:30:00") && e.deviceid() == &DeviceId::Gui)
    );
}

#[tokio::test]
async fn fr_acc_018_create_project_with_owner_without_profile_refused_acc_no_profile() {
    let w = World::new();
    let admin = w.user("admin", true).await;
    let unit = w.projects_unit();
    assert_rule(
        unit.create_project(&session(admin), &new_project("beta", vec![999]))
            .await,
        Code::AccNoProfile,
        "FR-ACC-018",
    );
    // An id beyond the users id range has no profile either.
    assert_rule(
        unit.create_project(&session(admin), &new_project("beta", vec![16_777_216]))
            .await,
        Code::AccNoProfile,
        "FR-ACC-018",
    );
    // Nothing was reserved: the name is still free.
    unit.create_project(&session(admin), &new_project("beta", vec![admin.get()]))
        .await
        .expect("name still free");
}

#[tokio::test]
async fn fr_acc_015_create_project_owners_required_and_not_repeated() {
    let w = World::new();
    let admin = w.user("admin", true).await;
    let unit = w.projects_unit();
    let e = assert_field(
        unit.create_project(&session(admin), &new_project("beta", vec![]))
            .await,
        "owners",
        FieldCode::Required,
    );
    assert_eq!(e.errors()[0].requirement, "FR-ACC-015");
    assert_field(
        unit.create_project(
            &session(admin),
            &new_project("beta", vec![admin.get(), admin.get()]),
        )
        .await,
        "owners",
        FieldCode::Repeated,
    );
    assert_field(
        unit.create_project(&session(admin), &new_project("Bad Name", vec![admin.get()]))
            .await,
        "name",
        FieldCode::Malformed,
    );
}

#[tokio::test]
async fn fr_acc_022_create_project_with_deactivated_owner_refused() {
    let w = World::new();
    let admin = w.user("admin", true).await;
    let gone = w.user("gone", false).await;
    w.deactivate(gone).await;
    assert_rule(
        w.projects_unit()
            .create_project(&session(admin), &new_project("beta", vec![gone.get()]))
            .await,
        Code::AccUserDeactivated,
        "FR-ACC-022",
    );
}

#[tokio::test]
async fn fr_prj_006_duplicate_project_name_refused() {
    let p = Proj::new().await;
    assert_code(
        p.w.projects_unit()
            .create_project(&p.admin_c(), &new_project("alpha", vec![p.owner.get()]))
            .await,
        Code::Duplicate,
    );
}

#[tokio::test]
async fn fr_acc_007_fr_auth_017_create_project_admin_session_only() {
    let p = Proj::new().await;
    let unit = p.w.projects_unit();
    let input = new_project("beta", vec![p.owner.get()]);
    assert_code(
        unit.create_project(&p.owner_c(), &input).await,
        Code::Forbidden,
    );
    let token = p.token_c(p.admin, TokenLevel::ReadWrite).await;
    assert_code(unit.create_project(&token, &input).await, Code::Forbidden);
    assert_code(unit.new_project_form(&token).await, Code::Forbidden);
    assert!(unit.new_project_form(&p.admin_c()).await.is_ok());
}

#[tokio::test]
async fn provisioning_failure_leaves_the_project_in_provisioning_for_recovery() {
    let w = World::new();
    let admin = w.user("admin", true).await;
    w.provisioner
        .fail_next(DataError::Other("disk full".into()));
    assert_code(
        w.projects_unit()
            .create_project(&session(admin), &new_project("beta", vec![admin.get()]))
            .await,
        Code::Internal,
    );
    let project = w
        .projects
        .find_by_name(None, &ProjectName::new("beta").expect("name"))
        .await
        .expect("find")
        .expect("reserved row");
    assert_eq!(
        project.state(),
        planner_domain::enums::ProjectState::Provisioning
    );
    assert_empty(&w.central_log().await);
}

#[tokio::test]
async fn fr_prj_009_delete_project_entries_cascade_and_database_drop_fr_aud_013() {
    let p = Proj::new().await;
    let tok =
        p.w.token(p.member, "dev1", 30, vec![grant(p.id, TokenLevel::Read)])
            .await;
    let roles = roles_of_project(&p.w, p.id).await.len();
    p.w.projects_unit()
        .delete_project(&p.admin_c(), p.name)
        .await
        .expect("delete");
    assert_eq!(p.w.project_state(p.id).await, None, "row deleted (step 3)");
    assert!(
        roles_of_project(&p.w, p.id).await.is_empty(),
        "roles cascade"
    );
    let log = p.w.central_log().await;
    assert_entry(
        &log[0],
        AuditAction::Delete,
        PlatformAuditEntity::Project,
        u32::from(p.id.get()),
        p.admin,
    );
    let role_entries = log
        .iter()
        .filter(|e| e.action() == AuditAction::Delete && e.entity() == PlatformAuditEntity::Role)
        .count();
    assert_eq!(role_entries, roles);
    let token_entries: Vec<_> = log
        .iter()
        .filter(|e| e.entity() == PlatformAuditEntity::Token)
        .collect();
    assert_eq!(token_entries.len(), 1);
    assert_entry(
        token_entries[0],
        AuditAction::Modify,
        PlatformAuditEntity::Token,
        tok.get(),
        p.admin,
    );
    // The project database is gone: a project read is now NOT_FOUND.
    assert_code(
        p.w.projects_unit().get_settings(&p.admin_c(), p.name).await,
        Code::NotFound,
    );
}

#[tokio::test]
async fn fr_prj_009_delete_project_refusals() {
    let p = Proj::new().await;
    let unit = p.w.projects_unit();
    assert_code(
        unit.delete_project(&p.owner_c(), p.name).await,
        Code::Forbidden,
    );
    assert_code(
        unit.delete_project(&p.admin_c(), "nope").await,
        Code::NotFound,
    );
    assert_code(
        unit.delete_project(&p.admin_c(), "Bad Name").await,
        Code::NotFound,
    );
}

#[tokio::test]
async fn fr_aud_015_desc_edit_audited_in_the_project_log_only() {
    let p = Proj::new().await;
    let unit = p.w.projects_unit();
    let patch = ProjectSettingsPatch {
        desc: Some(Some("A description".into())),
    };
    let settings = unit
        .update_settings(&p.owner_c(), p.name, &patch)
        .await
        .expect("update");
    assert_eq!(
        settings
            .desc
            .as_ref()
            .map(planner_domain::values::LongText::as_str),
        Some("A description")
    );
    let log = p.log().await;
    assert_eq!(log.len(), 1);
    assert_entry(
        &log[0],
        AuditAction::Modify,
        ProjectAuditEntity::Project,
        u32::from(p.id.get()),
        p.owner,
    );
    assert!(
        p.w.central_log().await.is_empty(),
        "nothing in the central log"
    );
    // A patch without `desc` writes nothing.
    unit.update_settings(&p.owner_c(), p.name, &ProjectSettingsPatch { desc: None })
        .await
        .expect("no-op");
    assert_eq!(p.log().await.len(), 1);
    // Clearing (FR-PLT-006).
    let cleared = unit
        .update_settings(
            &p.admin_c(),
            p.name,
            &ProjectSettingsPatch { desc: Some(None) },
        )
        .await
        .expect("clear");
    assert_eq!(cleared.desc, None);
}

#[tokio::test]
async fn fr_prj_010_settings_change_needs_the_owner_rights_and_read_write() {
    let p = Proj::new().await;
    let unit = p.w.projects_unit();
    let patch = ProjectSettingsPatch {
        desc: Some(Some("x".into())),
    };
    assert_code(
        unit.update_settings(&p.member_c(), p.name, &patch).await,
        Code::Forbidden,
    );
    assert_code(
        unit.update_settings(&p.viewer_c(), p.name, &patch).await,
        Code::Forbidden,
    );
    assert_code(
        unit.update_settings(&p.outsider_c(), p.name, &patch).await,
        Code::NotFound,
    );
    let read = p.token_c(p.owner, TokenLevel::Read).await;
    assert_code(
        unit.update_settings(&read, p.name, &patch).await,
        Code::Forbidden,
    );
    let ctx = unit
        .settings_context(&p.owner_c(), p.name)
        .await
        .expect("owner");
    assert!(ctx.can_manage_settings && ctx.can_write);
    let ctx = unit
        .project_context(&p.viewer_c(), p.name)
        .await
        .expect("viewer");
    assert!(!ctx.can_write && !ctx.can_manage_settings);
    assert_eq!(ctx.role, Some(Role::Viewer));
    assert_code(
        unit.write_context(&p.viewer_c(), p.name).await,
        Code::Forbidden,
    );
}

#[tokio::test]
async fn fr_prj_001_project_list_is_filtered_by_effective_permission() {
    let p = Proj::new().await;
    let other = p.w.project("gamma").await;
    p.w.role(other, p.member, Role::Viewer).await;
    let unit = p.w.projects_unit();
    let names = |r: planner_business_contracts::dto::ResultPage<_, _>| {
        r.items
            .into_iter()
            .map(|i: planner_business_contracts::dto::ReadableProject| i.name.as_str().to_owned())
            .collect::<Vec<_>>()
    };
    let page = PageInput::default();
    assert_empty(&names(
        unit.list_projects(&p.outsider_c(), &page)
            .await
            .expect("list"),
    ));
    assert_eq!(
        names(unit.list_projects(&p.admin_c(), &page).await.expect("list")),
        vec!["alpha", "gamma"]
    );
    assert_eq!(
        names(
            unit.list_projects(&p.member_c(), &page)
                .await
                .expect("list")
        ),
        vec!["alpha", "gamma"]
    );
    // A token sees only its granted projects (FR-AUTH-008).
    let token = p.token_c(p.member, TokenLevel::Read).await;
    assert_eq!(
        names(unit.list_projects(&token, &page).await.expect("list")),
        vec!["alpha"]
    );
}

fn project_names<K>(
    page: &planner_business_contracts::dto::ResultPage<ReadableProject, K>,
) -> Vec<&str> {
    page.items.iter().map(|p| p.name.as_str()).collect()
}

fn switcher_names(switcher: &ProjectSwitcher) -> Vec<&str> {
    switcher.projects.iter().map(|p| p.name.as_str()).collect()
}

fn name_page(after: Option<&str>, limit: Option<u32>, order: Option<&str>) -> PageInput<String> {
    PageInput {
        after: after.map(str::to_owned),
        limit,
        order: order.map(str::to_owned),
    }
}

/// Projects `web_app`, `web2`, `api` and `web`, created in that order, besides `alpha`.
async fn four_projects(p: &Proj) -> [ProjectId; 4] {
    let mut ids = [p.id; 4];
    for (slot, name) in ids.iter_mut().zip(["web_app", "web2", "api", "web"]) {
        *slot = p.w.project(name).await;
    }
    ids
}

#[tokio::test]
async fn fr_prj_011_the_project_switcher_lists_by_name() {
    let p = Proj::new().await;
    let ids = four_projects(&p).await;
    let unit = p.w.projects_unit();
    // An administrator gets every project, by code point (UC-PRJ-001 acceptance criteria).
    let admin = unit
        .project_switcher(&p.admin_c(), None)
        .await
        .expect("switcher");
    assert_eq!(
        switcher_names(&admin),
        ["alpha", "api", "web", "web2", "web_app"]
    );
    assert!(admin.projects.iter().all(|p| p.role.is_none()));
    // A viewer of one project gets only that one.
    let viewer = unit
        .project_switcher(&p.viewer_c(), None)
        .await
        .expect("switcher");
    assert_eq!(switcher_names(&viewer), ["alpha"]);
    assert_eq!(viewer.projects[0].role, Some(Role::Viewer));
    // A member of `web` and `api` besides `alpha`, created after them, in name order.
    p.w.role(ids[3], p.member, Role::Owner).await;
    p.w.role(ids[2], p.member, Role::Viewer).await;
    let member = unit
        .project_switcher(&p.member_c(), None)
        .await
        .expect("switcher");
    assert_eq!(switcher_names(&member), ["alpha", "api", "web"]);
    // No role and not an administrator: an empty list and no current project.
    let outsider = unit
        .project_switcher(&p.outsider_c(), Some("alpha"))
        .await
        .expect("switcher");
    assert_eq!(
        outsider,
        ProjectSwitcher {
            projects: Vec::new(),
            current: None
        }
    );
}

#[tokio::test]
async fn fr_prj_016_the_current_project_falls_back_to_the_first() {
    let p = Proj::new().await;
    let ids = four_projects(&p).await;
    let unit = p.w.projects_unit();
    p.w.role(ids[2], p.member, Role::Member).await; // api
    p.w.role(ids[3], p.member, Role::Member).await; // web
    let current = |remembered: Option<&'static str>| {
        let unit = &unit;
        let caller = p.member_c();
        async move {
            unit.project_switcher(&caller, remembered)
                .await
                .expect("switcher")
                .current
                .map(|name| name.as_str().to_owned())
        }
    };
    // The remembered project when it is in the list.
    assert_eq!(current(Some("web")).await.as_deref(), Some("web"));
    // Absent, malformed (not FR-PRJ-005), or naming a project outside the list: the first.
    let long: &'static str = Box::leak("a".repeat(51).into_boxed_str());
    for remembered in [
        None,
        Some("9x"),
        Some("Web"),
        Some(long),
        Some(""),
        Some("web2"),
    ] {
        assert_eq!(
            current(remembered).await.as_deref(),
            Some("alpha"),
            "{remembered:?}"
        );
    }
    // The remembered project deleted: the first of what remains.
    unit.delete_project(&p.admin_c(), "alpha")
        .await
        .expect("delete");
    assert_eq!(current(Some("alpha")).await.as_deref(), Some("api"));
    // The role in the remembered project removed: the first of what remains.
    let access = p.w.access();
    access
        .remove_member(&p.admin_c(), "api", p.member.get())
        .await
        .expect("remove role");
    assert_eq!(current(Some("api")).await.as_deref(), Some("web"));
}

#[tokio::test]
async fn fr_prj_023_the_project_switcher_refuses_a_token() {
    let p = Proj::new().await;
    let unit = p.w.projects_unit();
    let token = p.token_c(p.member, TokenLevel::Read).await;
    assert_code(unit.project_switcher(&token, None).await, Code::Forbidden);
}

#[tokio::test]
async fn fr_prj_011_list_projects_pages_by_name() {
    let p = Proj::new().await;
    four_projects(&p).await;
    let unit = p.w.projects_unit();
    let admin = p.admin_c();
    let list = |page: PageInput<String>| {
        let unit = &unit;
        let admin = admin.clone();
        async move { unit.list_projects(&admin, &page).await }
    };
    let all = list(PageInput::default()).await.expect("list");
    assert_eq!(
        project_names(&all),
        ["alpha", "api", "web", "web2", "web_app"]
    );
    assert_eq!(all.next, None);
    // `next` is the last name of a full page; `after` gives the names after it.
    let first = list(name_page(None, Some(2), None)).await.expect("list");
    assert_eq!(project_names(&first), ["alpha", "api"]);
    assert_eq!(first.next.as_ref().map(ProjectName::as_str), Some("api"));
    let second = list(name_page(Some("api"), Some(2), None))
        .await
        .expect("list");
    assert_eq!(project_names(&second), ["web", "web2"]);
    let third = list(name_page(Some("web2"), Some(2), None))
        .await
        .expect("list");
    assert_eq!(project_names(&third), ["web_app"]);
    assert_eq!(third.next, None);
    // With `desc`, the names before it, in reverse.
    let desc = list(name_page(Some("web"), None, Some("desc")))
        .await
        .expect("list");
    assert_eq!(project_names(&desc), ["api", "alpha"]);
    let desc_all = list(name_page(None, Some(3), Some("desc")))
        .await
        .expect("list");
    assert_eq!(project_names(&desc_all), ["web_app", "web2", "web"]);
    assert_eq!(desc_all.next.as_ref().map(ProjectName::as_str), Some("web"));
    // An `after` naming no project still pages.
    let gap = list(name_page(Some("b"), None, None)).await.expect("list");
    assert_eq!(project_names(&gap), ["web", "web2", "web_app"]);
    // A malformed `after` is refused (W3).
    for after in ["9x", "A", &"a".repeat(51)] {
        assert_field(
            list(name_page(Some(after), None, None)).await,
            "after",
            FieldCode::Malformed,
        );
    }
}

#[tokio::test]
async fn fr_auth_008_a_token_lists_its_granted_projects_by_name() {
    let p = Proj::new().await;
    let ids = four_projects(&p).await;
    let unit = p.w.projects_unit();
    // A role in `web`, `api` and `alpha`; grants on `web` and `api` only (FR-PRJ-011
    // acceptance criterion: `api`, then `web`, and not the third project).
    p.w.role(ids[3], p.member, Role::Member).await;
    p.w.role(ids[2], p.member, Role::Member).await;
    let grants = vec![
        grant(ids[3], TokenLevel::Read),
        grant(ids[2], TokenLevel::Read),
    ];
    let id = p.w.token(p.member, "dev-1", 30, grants.clone()).await;
    let token = token_caller(p.member, id, grants, "dev-1");
    let page = unit
        .list_projects(&token, &PageInput::default())
        .await
        .expect("list");
    assert_eq!(project_names(&page), ["api", "web"]);
}

// =============================================================================================
// Access (actors-and-roles.md; FR-ACC-002, 009, 013, 014, 016, 018…022)
// =============================================================================================

#[tokio::test]
async fn fr_acc_009_add_member_creates_the_role_and_its_entry() {
    let p = Proj::new().await;
    let newbie = p.w.user("newbie", false).await;
    let m =
        p.w.access()
            .add_member(&p.owner_c(), p.name, &member_input(newbie.get(), "member"))
            .await
            .expect("add");
    assert_eq!((m.user.id, m.role), (newbie, Role::Member));
    let log = p.w.central_log().await;
    assert_eq!(log.len(), 1);
    assert_eq!(
        (log[0].action(), log[0].entity(), log[0].user()),
        (AuditAction::Create, PlatformAuditEntity::Role, p.owner)
    );
}

#[tokio::test]
async fn fr_acc_002_add_member_refusals() {
    let p = Proj::new().await;
    let access = p.w.access();
    assert_rule(
        access
            .add_member(
                &p.owner_c(),
                p.name,
                &member_input(p.member.get(), "viewer"),
            )
            .await,
        Code::AccAlreadyMember,
        "FR-ACC-002",
    );
    assert_rule(
        access
            .add_member(&p.owner_c(), p.name, &member_input(999, "viewer"))
            .await,
        Code::AccNoProfile,
        "FR-ACC-018",
    );
    let gone = p.w.user("gone", false).await;
    p.w.deactivate(gone).await;
    assert_rule(
        access
            .add_member(&p.owner_c(), p.name, &member_input(gone.get(), "viewer"))
            .await,
        Code::AccUserDeactivated,
        "FR-ACC-022",
    );
    assert_field(
        access
            .add_member(
                &p.owner_c(),
                p.name,
                &member_input(p.outsider.get(), "admin"),
            )
            .await,
        "role",
        FieldCode::Malformed,
    );
    // Membership is the owner's (FR-ACC-008).
    assert_code(
        access
            .add_member(
                &p.member_c(),
                p.name,
                &member_input(p.outsider.get(), "viewer"),
            )
            .await,
        Code::Forbidden,
    );
    assert_empty(&p.w.central_log().await);
}

#[tokio::test]
async fn fr_acc_009_role_change_in_place_and_unchanged_role_writes_nothing() {
    let p = Proj::new().await;
    let access = p.w.access();
    let before =
        p.w.roles
            .find_by_project_user(None, p.id, p.member)
            .await
            .expect("find")
            .expect("role");
    let m = access
        .update_member(
            &p.owner_c(),
            p.name,
            p.member.get(),
            &MemberPatch {
                role: Some("viewer".into()),
            },
        )
        .await
        .expect("change");
    assert_eq!(m.role, Role::Viewer);
    let after =
        p.w.roles
            .find_by_project_user(None, p.id, p.member)
            .await
            .expect("find")
            .expect("role");
    assert_eq!(after.id, before.id, "changed in place, same row");
    let log = p.w.central_log().await;
    assert_entry(
        &log[0],
        AuditAction::Modify,
        PlatformAuditEntity::Role,
        before.id.get(),
        p.owner,
    );
    access
        .update_member(
            &p.owner_c(),
            p.name,
            p.member.get(),
            &MemberPatch {
                role: Some("viewer".into()),
            },
        )
        .await
        .expect("unchanged");
    assert_eq!(
        p.w.central_log().await.len(),
        1,
        "no entry for an unchanged role"
    );
}

#[tokio::test]
async fn fr_acc_014_last_owner_cannot_be_demoted_or_removed() {
    let p = Proj::new().await;
    let access = p.w.access();
    let demote = MemberPatch {
        role: Some("member".into()),
    };
    assert_rule(
        access
            .update_member(&p.owner_c(), p.name, p.owner.get(), &demote)
            .await,
        Code::AccLastOwner,
        "FR-ACC-014",
    );
    assert_rule(
        access
            .remove_member(&p.admin_c(), p.name, p.owner.get())
            .await,
        Code::AccLastOwner,
        "FR-ACC-014",
    );
    // With a second owner the first may step down.
    access
        .update_member(
            &p.owner_c(),
            p.name,
            p.member.get(),
            &MemberPatch {
                role: Some("owner".into()),
            },
        )
        .await
        .expect("promote");
    access
        .update_member(&p.owner_c(), p.name, p.owner.get(), &demote)
        .await
        .expect("demote self");
}

#[tokio::test]
async fn fr_acc_009_remove_member_deletes_the_role_with_an_entry() {
    let p = Proj::new().await;
    let access = p.w.access();
    access
        .remove_member(&p.owner_c(), p.name, p.viewer.get())
        .await
        .expect("remove");
    assert_eq!(roles_of_user(&p.w, p.viewer).await, 0);
    let log = p.w.central_log().await;
    assert_eq!(
        (log[0].action(), log[0].entity()),
        (AuditAction::Delete, PlatformAuditEntity::Role)
    );
    assert_code(
        access
            .remove_member(&p.owner_c(), p.name, p.outsider.get())
            .await,
        Code::NotFound,
    );
}

#[tokio::test]
async fn fr_acc_013_grant_admin_with_entry_and_no_op_for_an_admin() {
    let p = Proj::new().await;
    let access = p.w.access();
    let v = access
        .grant_admin(&p.admin_c(), p.member.get())
        .await
        .expect("grant");
    assert!(v.is_admin && v.can_remove_admin && !v.can_grant_admin);
    let log = p.w.central_log().await;
    assert_entry(
        &log[0],
        AuditAction::Modify,
        PlatformAuditEntity::User,
        p.member.get(),
        p.admin,
    );
    access
        .grant_admin(&p.admin_c(), p.member.get())
        .await
        .expect("no-op");
    assert_eq!(p.w.central_log().await.len(), 1);
    assert_code(
        access.grant_admin(&p.owner_c(), p.viewer.get()).await,
        Code::Forbidden,
    );
    let token = p.token_c(p.admin, TokenLevel::ReadWrite).await;
    assert_code(
        access.grant_admin(&token, p.viewer.get()).await,
        Code::Forbidden,
    );
}

#[tokio::test]
async fn fr_acc_016_last_active_administrator_cannot_be_removed() {
    let p = Proj::new().await;
    let access = p.w.access();
    assert_rule(
        access.remove_admin(&p.admin_c(), p.admin.get()).await,
        Code::AccLastAdmin,
        "FR-ACC-016",
    );
    access
        .grant_admin(&p.admin_c(), p.owner.get())
        .await
        .expect("grant");
    let v = access
        .remove_admin(&p.owner_c(), p.admin.get())
        .await
        .expect("remove");
    assert!(!v.is_admin);
    // Removing a non-administrator changes nothing.
    let before = p.w.central_log().await.len();
    access
        .remove_admin(&p.owner_c(), p.viewer.get())
        .await
        .expect("no-op");
    assert_eq!(p.w.central_log().await.len(), before);
}

#[tokio::test]
async fn fr_acc_020_021_user_search_term_shorter_than_2_code_points_too_short() {
    let p = Proj::new().await;
    let access = p.w.access();
    let e = assert_field(
        access
            .search_project_users(&p.owner_c(), p.name, " é ")
            .await,
        "q",
        FieldCode::TooShort,
    );
    assert_eq!(e.errors()[0].requirement, "FR-ACC-020");
    let e = assert_field(
        access.search_users(&p.admin_c(), "a").await,
        "q",
        FieldCode::TooShort,
    );
    assert_eq!(e.errors()[0].requirement, "FR-ACC-021");
    // Two code points pass after trimming.
    let r = access
        .search_users(&p.admin_c(), "  ow ")
        .await
        .expect("search");
    assert_eq!(r.items.len(), 1);
    assert_eq!(r.items[0].id, p.owner);
}

#[tokio::test]
async fn fr_acc_020_user_search_20_results_and_more() {
    let p = Proj::new().await;
    for i in 0..21 {
        p.w.user(&format!("zed{i:02}"), false).await;
    }
    let r =
        p.w.access()
            .search_users(&p.admin_c(), "zed")
            .await
            .expect("search");
    assert_eq!(r.items.len(), 20);
    assert!(r.more);
    let r =
        p.w.access()
            .search_users(&p.admin_c(), "zed2")
            .await
            .expect("search");
    assert_eq!(r.items.len(), 1);
    assert!(!r.more);
}

#[tokio::test]
async fn fr_acc_019_user_search_rights_escaping_and_deactivated_users() {
    let p = Proj::new().await;
    let access = p.w.access();
    assert_code(
        access
            .search_project_users(&p.member_c(), p.name, "ow")
            .await,
        Code::Forbidden,
    );
    assert_code(
        access.search_users(&p.owner_c(), "ow").await,
        Code::Forbidden,
    );
    // `%` and `_` are matched literally, never as wildcards.
    assert_empty(
        &access
            .search_users(&p.admin_c(), "o%")
            .await
            .expect("search")
            .items,
    );
    assert_empty(
        &access
            .search_users(&p.admin_c(), "o_n")
            .await
            .expect("search")
            .items,
    );
    // A deactivated user is not found.
    p.w.deactivate(p.viewer).await;
    assert_empty(
        &access
            .search_users(&p.admin_c(), "viewer")
            .await
            .expect("search")
            .items,
    );
}

// =============================================================================================
// Identity: login (security.md OIDC login; FR-IDN-004, 014, 017, 023; FR-ACC-012)
// =============================================================================================

async fn start(w: &World) -> String {
    w.identity().login_start().await.expect("start").prelogin
}

fn callback(prelogin: &str, state: Option<&str>, code: Option<&str>) -> LoginCallbackInput {
    LoginCallbackInput {
        prelogin: Some(prelogin.to_owned()),
        state: state.map(str::to_owned),
        code: code.map(str::to_owned),
        error: None,
    }
}

fn state_of(prelogin: &str) -> String {
    prelogin.split('.').next().expect("state").to_owned()
}

async fn login(
    w: &World,
) -> Result<
    planner_business_contracts::dto::LoginSession,
    planner_business_contracts::error::BusinessError,
> {
    let prelogin = start(w).await;
    let state = state_of(&prelogin);
    w.identity()
        .login_callback(&callback(&prelogin, Some(&state), Some("code")))
        .await
}

async fn user_by_sub(w: &World, sub: &str) -> Option<planner_domain::entities::User> {
    w.users
        .find_by_idp_subject(None, &IdpSubject::new(sub).expect("sub"))
        .await
        .expect("find")
}

#[tokio::test]
async fn security_oidc_login_state_mismatch_refused_auth_login_invalid() {
    let w = World::new();
    w.idp.identity("s-1", Some("Ann"), None);
    let prelogin = start(&w).await;
    let e = assert_code(
        w.identity()
            .login_callback(&callback(&prelogin, Some("other-state"), Some("code")))
            .await,
        Code::AuthLoginInvalid,
    );
    assert_eq!(e.kind(), ErrorKind::Validation);
    assert_code(
        w.identity()
            .login_callback(&callback(&prelogin, None, Some("code")))
            .await,
        Code::AuthLoginInvalid,
    );
    assert_code(
        w.identity()
            .login_callback(&callback("garbage", Some("x"), Some("code")))
            .await,
        Code::AuthLoginInvalid,
    );
    assert_eq!(
        w.idp.completes(),
        0,
        "refused before the provider is called"
    );
}

#[tokio::test]
async fn security_oidc_login_expired_prelogin_refused() {
    let w = World::new();
    w.idp.identity("s-1", Some("Ann"), None);
    let prelogin = start(&w).await;
    let state = state_of(&prelogin);
    // Valid for 10 minutes: refused from the expiry on.
    w.clock.advance(Duration::from_mins(10));
    assert_code(
        w.identity()
            .login_callback(&callback(&prelogin, Some(&state), Some("code")))
            .await,
        Code::AuthLoginInvalid,
    );
}

#[tokio::test]
async fn security_oidc_login_without_code_or_with_error_refused() {
    let w = World::new();
    w.idp.identity("s-1", Some("Ann"), None);
    let prelogin = start(&w).await;
    let state = state_of(&prelogin);
    assert_code(
        w.identity()
            .login_callback(&callback(&prelogin, Some(&state), None))
            .await,
        Code::AuthLoginInvalid,
    );
    let mut input = callback(&prelogin, Some(&state), Some("code"));
    input.error = Some("access_denied".into());
    assert_code(
        w.identity().login_callback(&input).await,
        Code::AuthLoginInvalid,
    );
}

/// #188 (user decision 2026-12-02): a pre-login cookie accepted for a code exchange is
/// consumed until its expiry; presenting it again, even with a new code, is refused with
/// `AUTH_LOGIN_INVALID` before the provider is called. Refusals before the exchange consume
/// nothing, and another cookie is unaffected.
#[tokio::test]
async fn security_oidc_login_reused_prelogin_refused() {
    let w = World::new();
    w.idp.identity("s-1", Some("Ann"), None);
    // One unit instance, as the container builds it: the record lives in the unit.
    let identity = w.identity();
    let prelogin = identity.login_start().await.expect("start").prelogin;
    let state = state_of(&prelogin);
    let mut cancelled = callback(&prelogin, Some(&state), Some("code"));
    cancelled.error = Some("access_denied".into());
    assert_code(
        identity.login_callback(&cancelled).await,
        Code::AuthLoginInvalid,
    );
    identity
        .login_callback(&callback(&prelogin, Some(&state), Some("code")))
        .await
        .expect("the cookie still completes after a refusal before the exchange");
    assert_eq!(w.idp.completes(), 1);

    let e = assert_code(
        identity
            .login_callback(&callback(&prelogin, Some(&state), Some("another-code")))
            .await,
        Code::AuthLoginInvalid,
    );
    assert_eq!(e.kind(), ErrorKind::Validation);
    assert_eq!(
        w.idp.completes(),
        1,
        "refused before the provider is called"
    );

    // Still refused just before the cookie's expiry; another cookie completes.
    w.clock.advance(Duration::from_secs(9 * 60 + 59));
    assert_code(
        identity
            .login_callback(&callback(&prelogin, Some(&state), Some("code")))
            .await,
        Code::AuthLoginInvalid,
    );
    let other = identity.login_start().await.expect("start").prelogin;
    identity
        .login_callback(&callback(&other, Some(&state_of(&other)), Some("code")))
        .await
        .expect("a new cookie completes");
    assert_eq!(w.idp.completes(), 2);
}

#[tokio::test]
async fn security_oidc_login_provider_failures() {
    let w = World::new();
    w.idp.set(Err(IdpError::NonceMismatch));
    assert_code(login(&w).await, Code::AuthLoginInvalid);
    w.idp.set(Err(IdpError::Unavailable("down".into())));
    let e = assert_code(login(&w).await, Code::AuthIdpUnavailable);
    assert_eq!(e.kind(), ErrorKind::Unavailable);
    // An invalid `sub` (DM1: empty) is an invalid provider response.
    w.idp.identity("", Some("Ann"), None);
    assert_code(login(&w).await, Code::AuthIdpUnavailable);
    assert_empty(&w.central_log().await);
}

#[tokio::test]
async fn fr_idn_004_023_first_login_creates_the_profile_truncated_to_64_code_points() {
    let w = World::new();
    let long_name: String = "é".repeat(70);
    let long_mail = format!("{}@example.org", "m".repeat(70));
    w.idp.identity("s-1", Some(&long_name), Some(&long_mail));
    w.clock.set(at("2026-06-15T08:00:00"));
    let session = login(&w).await.expect("login");
    assert_eq!(u64::from(session.max_age), ABSOLUTE.as_secs());
    let user = user_by_sub(&w, "s-1").await.expect("profile created");
    assert_eq!(user.name().map(|n| n.chars().count()), Some(64));
    assert_eq!(user.email().map(|n| n.chars().count()), Some(64));
    assert!(!user.is_admin() && !user.is_deactivated());
    assert_eq!(user.displayname, None);
    // The session row is stored under the SHA-256 of the cookie value.
    let hash = planner_domain::values::SessionIdHash::new(sha256(session.session_id.as_bytes()));
    assert!(
        w.sessions
            .get(None, &CentralScope, &hash)
            .await
            .expect("get")
            .is_some()
    );
    let log = w.central_log().await;
    assert_eq!(log.len(), 1);
    assert_entry(
        &log[0],
        AuditAction::Create,
        PlatformAuditEntity::User,
        user.id.get(),
        user.id,
    );
    assert_eq!(log[0].deviceid(), &DeviceId::Gui);
    assert_eq!(log[0].createddt(), at("2026-06-15T08:00:00"));
}

#[tokio::test]
async fn fr_idn_014_deactivated_user_login_refused() {
    let w = World::new();
    w.idp.identity("s-1", Some("Ann"), None);
    login(&w).await.expect("first login");
    let id = user_by_sub(&w, "s-1").await.expect("profile").id;
    w.deactivate(id).await;
    let e = assert_code(login(&w).await, Code::IdnDeactivated);
    assert_eq!(e.requirement(), Some("FR-IDN-014"));
    assert_eq!(sessions_of(&w, id).await, 1, "no session added");
}

#[tokio::test]
async fn fr_acc_012_first_administrator_at_first_login() {
    let w = World::new();
    w.idp.identity(FIRST_ADMIN_SUB, Some("Root"), None);
    login(&w).await.expect("login");
    let user = user_by_sub(&w, FIRST_ADMIN_SUB).await.expect("profile");
    assert!(user.is_admin());
    let log = w.central_log().await;
    assert_eq!(
        log.iter()
            .map(planner_domain::entities::AuditEntry::action)
            .collect::<Vec<_>>(),
        vec![AuditAction::Create, AuditAction::Modify]
    );
    assert!(log.iter().all(|e| e.createddt() == log[0].createddt()));
}

#[tokio::test]
async fn fr_acc_012_first_administrator_not_granted_when_an_admin_exists() {
    let w = World::new();
    w.user("admin", true).await;
    w.idp.identity(FIRST_ADMIN_SUB, Some("Root"), None);
    login(&w).await.expect("login");
    assert!(
        !user_by_sub(&w, FIRST_ADMIN_SUB)
            .await
            .expect("profile")
            .is_admin()
    );
}

#[tokio::test]
async fn fr_acc_012_first_administrator_at_a_later_login() {
    let w = World::new();
    let admin = w.user("admin", true).await;
    w.idp.identity(FIRST_ADMIN_SUB, Some("Root"), None);
    login(&w).await.expect("first login");
    let id = user_by_sub(&w, FIRST_ADMIN_SUB).await.expect("profile").id;
    // The only administrator loses the status; the configured `sub` gets it at its next login.
    let mut row = w.get_user(admin).await;
    row.set_admin(false);
    w.users
        .update(None, &CentralScope, &row)
        .await
        .expect("update");
    let before = w.central_log().await.len();
    login(&w).await.expect("later login");
    assert!(w.get_user(id).await.is_admin());
    let log = w.central_log().await;
    assert_eq!(log.len(), before + 1);
    assert_entry(
        &log[before],
        AuditAction::Modify,
        PlatformAuditEntity::User,
        id.get(),
        id,
    );
    // A further login changes nothing.
    login(&w).await.expect("again");
    assert_eq!(w.central_log().await.len(), before + 1);
}

// =============================================================================================
// Identity: deactivation, reactivation, profile, photo (FR-IDN-007…029)
// =============================================================================================

#[tokio::test]
async fn fr_idn_012_deactivation_removes_roles_revokes_tokens_deletes_sessions_with_entries() {
    let p = Proj::new().await;
    let t1 =
        p.w.token(p.member, "dev1", 30, vec![grant(p.id, TokenLevel::Read)])
            .await;
    let t2 =
        p.w.token(
            p.member,
            "dev2",
            31,
            vec![grant(p.id, TokenLevel::ReadWrite)],
        )
        .await;
    p.w.session_row(p.member, [3; 32]).await;
    let v =
        p.w.identity()
            .deactivate_user(&p.admin_c(), p.member.get())
            .await
            .expect("deactivate");
    assert!(v.is_deactivated && v.can_reactivate && !v.can_deactivate);
    assert_eq!(roles_of_user(&p.w, p.member).await, 0);
    assert!(
        tokens_of(&p.w, p.member)
            .await
            .iter()
            .all(planner_domain::entities::Token::revoked)
    );
    assert_eq!(sessions_of(&p.w, p.member).await, 0);
    let log = p.w.central_log().await;
    assert_entry(
        &log[0],
        AuditAction::Modify,
        PlatformAuditEntity::User,
        p.member.get(),
        p.admin,
    );
    let roles = log
        .iter()
        .filter(|e| e.entity() == PlatformAuditEntity::Role && e.action() == AuditAction::Delete)
        .count();
    assert_eq!(roles, 1);
    let mut tokens: Vec<u32> = log
        .iter()
        .filter(|e| e.entity() == PlatformAuditEntity::Token && e.action() == AuditAction::Modify)
        .map(planner_domain::entities::AuditEntry::entityid)
        .collect();
    tokens.sort_unstable();
    assert_eq!(tokens, vec![t1.get(), t2.get()]);
    assert!(log.iter().all(|e| e.createddt() == log[0].createddt()));
}

#[tokio::test]
async fn fr_idn_028_018_020_deactivation_refusals() {
    let p = Proj::new().await;
    let identity = p.w.identity();
    assert_rule(
        identity.deactivate_user(&p.admin_c(), p.owner.get()).await,
        Code::AccLastOwner,
        "FR-IDN-018",
    );
    assert_rule(
        identity.deactivate_user(&p.admin_c(), p.admin.get()).await,
        Code::AccLastAdmin,
        "FR-IDN-020",
    );
    identity
        .deactivate_user(&p.admin_c(), p.viewer.get())
        .await
        .expect("deactivate");
    assert_rule(
        identity.deactivate_user(&p.admin_c(), p.viewer.get()).await,
        Code::IdnAlreadyDeactivated,
        "FR-IDN-028",
    );
    assert_code(
        identity.deactivate_user(&p.owner_c(), p.member.get()).await,
        Code::Forbidden,
    );
    assert_code(
        identity.deactivate_user(&p.admin_c(), 999).await,
        Code::NotFound,
    );
}

#[tokio::test]
async fn fr_idn_015_016_029_reactivation() {
    let p = Proj::new().await;
    let identity = p.w.identity();
    assert_rule(
        identity.reactivate_user(&p.admin_c(), p.viewer.get()).await,
        Code::IdnNotDeactivated,
        "FR-IDN-029",
    );
    identity
        .deactivate_user(&p.admin_c(), p.viewer.get())
        .await
        .expect("deactivate");
    let before = p.w.central_log().await.len();
    let v = identity
        .reactivate_user(&p.admin_c(), p.viewer.get())
        .await
        .expect("reactivate");
    assert!(!v.is_deactivated);
    assert_eq!(
        roles_of_user(&p.w, p.viewer).await,
        0,
        "no role restored (FR-IDN-016)"
    );
    let log = p.w.central_log().await;
    assert_eq!(log.len(), before + 1);
    assert_entry(
        &log[before],
        AuditAction::Modify,
        PlatformAuditEntity::User,
        p.viewer.get(),
        p.admin,
    );
}

#[tokio::test]
async fn fr_idn_007_022_own_profile_edit_with_entry_and_validation() {
    let p = Proj::new().await;
    let identity = p.w.identity();
    let patch = ProfilePatch {
        name: Some(Some("  Mem Ber ".into())),
        email: Some(Some("mem@example.org".into())),
        displayname: Some(None),
    };
    let view = identity
        .update_own_profile(&p.member_c(), &patch)
        .await
        .expect("edit");
    assert_eq!(view.name.as_deref(), Some("Mem Ber"));
    assert_eq!(view.displayname, None);
    assert_eq!(view.user.display.as_deref(), Some("Mem Ber"));
    let log = p.w.central_log().await;
    assert_entry(
        &log[0],
        AuditAction::Modify,
        PlatformAuditEntity::User,
        p.member.get(),
        p.member,
    );
    // The same values again change nothing.
    identity
        .update_own_profile(&p.member_c(), &patch)
        .await
        .expect("same");
    assert_eq!(p.w.central_log().await.len(), 1);
    assert_field(
        identity
            .update_own_profile(
                &p.member_c(),
                &ProfilePatch {
                    email: Some(Some("not-an-email".into())),
                    ..Default::default()
                },
            )
            .await,
        "email",
        FieldCode::Malformed,
    );
    // WEBSITE-only (FR-IDN-007).
    let token = p.token_c(p.member, TokenLevel::ReadWrite).await;
    assert_code(
        identity.update_own_profile(&token, &patch).await,
        Code::Forbidden,
    );
    assert_code(identity.own_profile(&token).await, Code::Forbidden);
}

#[tokio::test]
async fn architecture_photo_replacement_order_write_touch_then_commit() {
    let p = Proj::new().await;
    let old = PhotoKey::new([1; 16]);
    let ancient = at("2020-01-01T00:00:00");
    p.w.photos
        .insert(&PhotoFileName::Photo(old), b"old", ancient);
    let mut row = p.w.get_user(p.member).await;
    row.photo = Some(old);
    p.w.users
        .update(None, &CentralScope, &row)
        .await
        .expect("update");

    let png = {
        let mut out = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(10, 10, image::Rgb([1, 2, 3]))
            .write_to(&mut out, image::ImageFormat::Png)
            .expect("png");
        out.into_inner()
    };
    let view =
        p.w.identity()
            .set_own_photo(&p.member_c(), &PhotoInput { content: png })
            .await
            .expect("set photo");
    assert!(view.has_photo);
    let new_key = p.w.get_user(p.member).await.photo.expect("new key");
    assert_ne!(new_key, old);
    let calls = p.w.photo_calls.lock().expect("calls").clone();
    let ops: Vec<_> = calls.iter().map(|c| (c.op, c.key)).collect();
    assert_eq!(ops, vec![("write", Some(new_key)), ("touch", Some(old))]);
    // Both file operations ran before the commit: the stored key was still the old one.
    for call in &calls {
        assert!(call.committed_keys.contains(&Some(old)));
        assert!(!call.committed_keys.contains(&Some(new_key)));
    }
    // The old file was touched (kept for the sweep delay); the new file holds a WebP.
    let files = p.w.photos.list().await.expect("list");
    let old_file = files
        .iter()
        .find(|f| f.name == PhotoFileName::Photo(old))
        .expect("old");
    assert!(old_file.modified > ancient);
    let content =
        p.w.photos
            .read(&new_key)
            .await
            .expect("read")
            .expect("new file");
    assert_eq!(&content[8..12], b"WEBP");
    let log = p.w.central_log().await;
    assert_entry(
        &log[0],
        AuditAction::Modify,
        PlatformAuditEntity::User,
        p.member.get(),
        p.member,
    );
}

#[tokio::test]
async fn architecture_photo_write_failure_changes_nothing() {
    let p = Proj::new().await;
    p.w.photos.fail_next(DataError::Other("disk".into()));
    let png = {
        let mut out = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(4, 4, image::Rgb([1, 2, 3]))
            .write_to(&mut out, image::ImageFormat::Png)
            .expect("png");
        out.into_inner()
    };
    assert_code(
        p.w.identity()
            .set_own_photo(&p.member_c(), &PhotoInput { content: png })
            .await,
        Code::Internal,
    );
    assert_eq!(p.w.get_user(p.member).await.photo, None);
    assert_empty(&p.w.central_log().await);
}

#[tokio::test]
async fn fr_idn_006_photo_refusals_before_any_store_call() {
    let p = Proj::new().await;
    let identity = p.w.identity();
    assert_field(
        identity
            .set_own_photo(
                &p.member_c(),
                &PhotoInput {
                    content: b"GIF89a....".to_vec(),
                },
            )
            .await,
        "photo",
        FieldCode::Malformed,
    );
    assert!(p.w.photo_calls.lock().expect("calls").is_empty());
}

// =============================================================================================
// Authentication: tokens (cli-authentication.md; FR-AUTH-002…028, security.md CLI tokens)
// =============================================================================================

fn issue_input(device: &str, expiry: Option<&str>, grants: &[(&str, &str)]) -> TokenIssueInput {
    TokenIssueInput {
        deviceid: Some(device.to_owned()),
        expiry: expiry.map(str::to_owned),
        grants: grants
            .iter()
            .map(|(project, level)| TokenGrantInput {
                project: (*project).to_owned(),
                level: (*level).to_owned(),
            })
            .collect(),
    }
}

const DEV: &str = "ABCDEFGHIJKLMNOPQRSTUVWX";

async fn issue(p: &Proj, expiry: Option<&str>) -> String {
    p.w.authentication()
        .issue_token(
            &p.member_c(),
            &issue_input(DEV, expiry, &[("alpha", "read+write")]),
        )
        .await
        .expect("issue")
        .expose()
        .to_owned()
}

#[tokio::test]
async fn fr_auth_002_issue_with_default_30_days_and_entry() {
    let p = Proj::new().await;
    p.w.clock.set(at("2026-06-15T10:00:00"));
    let secret = issue(&p, None).await;
    assert!(secret.starts_with("plnr_") && secret.len() == 48);
    let tokens = tokens_of(&p.w, p.member).await;
    assert_eq!(tokens.len(), 1);
    let t = &tokens[0];
    assert_eq!(t.issueddt(), at("2026-06-15T10:00:00"));
    assert_eq!(t.expiresdt(), at("2026-07-15T10:00:00"));
    assert_eq!(t.grants(), &[grant(p.id, TokenLevel::ReadWrite)]);
    assert_eq!(
        t.secret_hash().as_bytes(),
        &sha256(secret.as_bytes()),
        "only the hash is stored"
    );
    let log = p.w.central_log().await;
    assert_entry(
        &log[0],
        AuditAction::Create,
        PlatformAuditEntity::Token,
        t.id.get(),
        p.member,
    );
    assert_eq!(log[0].createddt(), t.issueddt());
}

#[tokio::test]
async fn fr_auth_003_expiry_range_1_to_365_days() {
    let p = Proj::new().await;
    let auth = p.w.authentication();
    let e = assert_field(
        auth.issue_token(
            &p.member_c(),
            &issue_input(DEV, Some("366"), &[("alpha", "read")]),
        )
        .await,
        "expiry",
        FieldCode::OutOfRange,
    );
    assert_eq!(e.errors()[0].requirement, "FR-AUTH-003");
    assert_field(
        auth.issue_token(
            &p.member_c(),
            &issue_input(DEV, Some("0"), &[("alpha", "read")]),
        )
        .await,
        "expiry",
        FieldCode::OutOfRange,
    );
    assert_field(
        auth.issue_token(
            &p.member_c(),
            &issue_input(DEV, Some("ten"), &[("alpha", "read")]),
        )
        .await,
        "expiry",
        FieldCode::Malformed,
    );
    auth.issue_token(
        &p.member_c(),
        &issue_input(DEV, Some("365"), &[("alpha", "read")]),
    )
    .await
    .expect("365 accepted");
}

#[tokio::test]
async fn dm6_fr_auth_006_grants_required_and_not_repeated() {
    let p = Proj::new().await;
    let auth = p.w.authentication();
    let e = assert_field(
        auth.issue_token(&p.member_c(), &issue_input(DEV, None, &[]))
            .await,
        "project",
        FieldCode::Required,
    );
    assert_eq!(e.errors()[0].requirement, "DM6");
    // A pair with an empty level is ignored, so it does not count as a grant.
    assert_field(
        auth.issue_token(&p.member_c(), &issue_input(DEV, None, &[("alpha", " ")]))
            .await,
        "project",
        FieldCode::Required,
    );
    let e = assert_field(
        auth.issue_token(
            &p.member_c(),
            &issue_input(DEV, None, &[("alpha", "read"), ("alpha", "read+write")]),
        )
        .await,
        "project",
        FieldCode::Repeated,
    );
    assert_eq!(e.errors()[0].requirement, "FR-AUTH-006");
    assert_field(
        auth.issue_token(
            &p.member_c(),
            &issue_input("short", None, &[("alpha", "read")]),
        )
        .await,
        "deviceid",
        FieldCode::Malformed,
    );
    // A project the caller cannot read is refused as absent.
    assert_code(
        auth.issue_token(
            &p.outsider_c(),
            &issue_input(DEV, None, &[("alpha", "read")]),
        )
        .await,
        Code::NotFound,
    );
    assert_empty(&tokens_of(&p.w, p.member).await);
}

#[tokio::test]
async fn fr_auth_010_authenticate_token_ok_and_missing() {
    let p = Proj::new().await;
    let secret = issue(&p, None).await;
    let auth = p.w.authentication();
    let caller = auth
        .authenticate_token(Some(&secret), Some(DEV))
        .await
        .expect("valid token");
    assert_eq!(caller.user(), p.member);
    assert_eq!(caller.grants(), &[grant(p.id, TokenLevel::ReadWrite)]);
    let e = assert_code(
        auth.authenticate_token(None, Some(DEV)).await,
        Code::TokenMissing,
    );
    assert_eq!(e.kind(), ErrorKind::Unauthenticated);
}

#[tokio::test]
async fn security_cli_tokens_malformed_secret_token_invalid_without_repository_call() {
    let p = Proj::new().await;
    p.w.tokens
        .fail_next(DataError::Other("must not be called".into()));
    let auth = p.w.authentication();
    assert_code(
        auth.authenticate_token(Some("plnr_short"), Some(DEV)).await,
        Code::TokenInvalid,
    );
    // The queued fault is still there: the repository was not called.
    assert_code(
        auth.authenticate_token(Some(&format!("plnr_{}", "a".repeat(43))), Some(DEV))
            .await,
        Code::Internal,
    );
    // Unknown well-formed secret.
    assert_code(
        auth.authenticate_token(Some(&format!("plnr_{}", "a".repeat(43))), Some(DEV))
            .await,
        Code::TokenInvalid,
    );
}

#[tokio::test]
async fn fr_auth_026_token_expired_at_expiresdt_equal_now() {
    let p = Proj::new().await;
    let secret = issue(&p, Some("1")).await;
    let auth = p.w.authentication();
    p.w.clock
        .advance(Duration::from_hours(24) - Duration::from_secs(1));
    auth.authenticate_token(Some(&secret), Some(DEV))
        .await
        .expect("one second left");
    p.w.clock.advance(Duration::from_secs(1));
    assert_code(
        auth.authenticate_token(Some(&secret), Some(DEV)).await,
        Code::TokenExpired,
    );
}

#[tokio::test]
async fn fr_auth_011_013_revoked_token_and_device_mismatch() {
    let p = Proj::new().await;
    let secret = issue(&p, None).await;
    let auth = p.w.authentication();
    assert_code(
        auth.authenticate_token(Some(&secret), Some("ZZZZZZZZZZZZZZZZZZZZZZZZ"))
            .await,
        Code::DeviceMismatch,
    );
    assert_code(
        auth.authenticate_token(Some(&secret), None).await,
        Code::DeviceMismatch,
    );
    let id = tokens_of(&p.w, p.member).await[0].id;
    auth.revoke_token(&p.member_c(), id.get())
        .await
        .expect("revoke");
    assert_code(
        auth.authenticate_token(Some(&secret), Some(DEV)).await,
        Code::TokenRevoked,
    );
}

#[tokio::test]
async fn fr_auth_028_revoke_twice_and_foreign_token() {
    let p = Proj::new().await;
    issue(&p, None).await;
    let id = tokens_of(&p.w, p.member).await[0].id;
    let auth = p.w.authentication();
    assert_code(
        auth.revoke_token(&p.owner_c(), id.get()).await,
        Code::NotFound,
    );
    let view = auth
        .revoke_token(&p.member_c(), id.get())
        .await
        .expect("revoke");
    assert!(view.revoked && !view.can_revoke);
    let log = p.w.central_log().await;
    assert_entry(
        log.last().expect("entry"),
        AuditAction::Modify,
        PlatformAuditEntity::Token,
        id.get(),
        p.member,
    );
    assert_rule(
        auth.revoke_token(&p.member_c(), id.get()).await,
        Code::AuthAlreadyRevoked,
        "FR-AUTH-028",
    );
}

#[tokio::test]
async fn fr_auth_017_024_token_caller_refused_on_website_only_operations() {
    let p = Proj::new().await;
    let token: Caller = p.token_c(p.admin, TokenLevel::ReadWrite).await;
    let auth = p.w.authentication();
    assert_code(auth.logout(&token).await, Code::Forbidden);
    assert_code(
        auth.list_tokens(&token, &PageInput::default()).await,
        Code::Forbidden,
    );
    assert_code(auth.token_issue_choices(&token).await, Code::Forbidden);
    assert_code(
        auth.issue_token(&token, &issue_input(DEV, None, &[("alpha", "read")]))
            .await,
        Code::Forbidden,
    );
    assert_code(auth.revoke_token(&token, 1).await, Code::Forbidden);
    let identity = p.w.identity();
    assert_code(
        identity.list_users(&token, &PageInput::default()).await,
        Code::Forbidden,
    );
    assert_code(
        identity.deactivate_user(&token, p.viewer.get()).await,
        Code::Forbidden,
    );
    assert_code(identity.remove_own_photo(&token).await, Code::Forbidden);
    assert_code(
        p.w.access().search_users(&token, "ow").await,
        Code::Forbidden,
    );
    assert_code(
        p.w.projects_unit().delete_project(&token, p.name).await,
        Code::Forbidden,
    );
    // The user card stays open to any valid token (FR-AUTH-027).
    p.w.identity()
        .user_card(&token, p.owner.get())
        .await
        .expect("user card");
}

#[tokio::test]
async fn fr_auth_005_token_list_and_issue_choices() {
    let p = Proj::new().await;
    issue(&p, Some("1")).await;
    let auth = p.w.authentication();
    p.w.clock.advance(Duration::from_hours(24));
    let page = auth
        .list_tokens(&p.member_c(), &PageInput::default())
        .await
        .expect("list");
    assert_eq!(page.items.len(), 1);
    let v = &page.items[0];
    assert!(v.expired && !v.revoked && v.can_revoke);
    assert_eq!(v.grants[0].project.as_str(), "alpha");
    let choices = auth
        .token_issue_choices(&p.outsider_c())
        .await
        .expect("choices");
    assert_empty(&choices.projects);
    assert_eq!(choices.default_expiry.get(), 30);
    let choices = auth
        .token_issue_choices(&p.viewer_c())
        .await
        .expect("choices");
    assert_eq!(choices.projects.len(), 1);
}

// =============================================================================================
// Authentication: sessions (security.md SE2, CSRF)
// =============================================================================================

const COOKIE: &str = "the-session-cookie-value";

async fn seed_session(w: &World, user: UserId) {
    w.session_row(user, sha256(COOKIE.as_bytes())).await;
}

fn csrf() -> String {
    base64url(&[9; 32])
}

#[tokio::test]
async fn se2_session_authenticated_and_touched() {
    let p = Proj::new().await;
    seed_session(&p.w, p.member).await;
    p.w.clock.advance(Duration::from_hours(1));
    let (caller, ctx) =
        p.w.authentication()
            .authenticate_session(Some(COOKIE))
            .await
            .expect("ok")
            .expect("session");
    assert!(caller.is_session());
    assert_eq!(caller.user(), p.member);
    assert_eq!(ctx.csrf_token, csrf());
    assert!(!ctx.is_admin);
    let hash = planner_domain::values::SessionIdHash::new(sha256(COOKIE.as_bytes()));
    let row =
        p.w.sessions
            .get(None, &CentralScope, &hash)
            .await
            .expect("get")
            .expect("row");
    assert_eq!(row.lastseendt(), p.w.clock.now(), "lastseendt touched");
    assert!(
        p.w.authentication()
            .authenticate_session(Some("unknown"))
            .await
            .expect("ok")
            .is_none()
    );
    assert!(
        p.w.authentication()
            .authenticate_session(None)
            .await
            .expect("ok")
            .is_none()
    );
}

#[tokio::test]
async fn se2_idle_timeout_ends_the_session_and_deletes_it() {
    let p = Proj::new().await;
    seed_session(&p.w, p.member).await;
    let auth = p.w.authentication();
    p.w.clock
        .advance(IDLE.saturating_sub(Duration::from_secs(1)));
    assert!(
        auth.authenticate_session(Some(COOKIE))
            .await
            .expect("ok")
            .is_some()
    );
    // Idle measured from the last touch.
    p.w.clock.advance(IDLE);
    assert!(
        auth.authenticate_session(Some(COOKIE))
            .await
            .expect("ok")
            .is_none()
    );
    assert_eq!(
        sessions_of(&p.w, p.member).await,
        0,
        "the expired session is deleted"
    );
}

#[tokio::test]
async fn se2_absolute_timeout_ends_the_session() {
    let p = Proj::new().await;
    seed_session(&p.w, p.member).await;
    let auth = p.w.authentication();
    // Keep it active every 7 hours until the absolute limit is reached.
    let mut elapsed = Duration::ZERO;
    while elapsed + Duration::from_hours(7) < ABSOLUTE {
        p.w.clock.advance(Duration::from_hours(7));
        elapsed += Duration::from_hours(7);
        assert!(
            auth.authenticate_session(Some(COOKIE))
                .await
                .expect("ok")
                .is_some()
        );
    }
    p.w.clock.advance(ABSOLUTE.saturating_sub(elapsed));
    assert!(
        auth.authenticate_session(Some(COOKIE))
            .await
            .expect("ok")
            .is_none()
    );
}

#[tokio::test]
async fn security_csrf_state_changing_request_needs_the_session_token() {
    let p = Proj::new().await;
    seed_session(&p.w, p.member).await;
    let auth = p.w.authentication();
    let e = assert_code(
        auth.authenticate_session_write(Some(COOKIE), None).await,
        Code::CsrfRejected,
    );
    assert_eq!(e.kind(), ErrorKind::Forbidden);
    assert_code(
        auth.authenticate_session_write(Some(COOKIE), Some("wrong"))
            .await,
        Code::CsrfRejected,
    );
    assert!(
        auth.authenticate_session_write(Some(COOKIE), Some(&csrf()))
            .await
            .expect("ok")
            .is_some()
    );
}

#[tokio::test]
async fn logout_deletes_the_session_without_an_entry() {
    let p = Proj::new().await;
    seed_session(&p.w, p.member).await;
    let auth = p.w.authentication();
    let (caller, _) = auth
        .authenticate_session(Some(COOKIE))
        .await
        .expect("ok")
        .expect("session");
    auth.logout(&caller).await.expect("logout");
    assert_eq!(sessions_of(&p.w, p.member).await, 0);
    assert_empty(&p.w.central_log().await);
}
