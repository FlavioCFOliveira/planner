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
    AdministeredProjectListView, AuthorizeInput, AuthorizeOutcome, CodeExchangeInput,
    ConsentOutcome, EmptyPlanningList, FilterInput, IssuedToken, LoginCallbackInput, MemberPatch,
    NewMemberInput, NewProjectInput, PageInput, PhotoInput, PlanningListInput, ProfilePatch,
    ProjectListView, ProjectSettingsPatch, ProjectSwitcher, RefreshInput, UserInput, UserListView,
};
use planner_business_contracts::error::{Code, ErrorKind, FieldCode};
use planner_business_contracts::services::access::IAccessService as _;
use planner_business_contracts::services::authentication::IAuthenticationService as _;
use planner_business_contracts::services::identity::IIdentityService as _;
use planner_business_contracts::services::maintenance::IMaintenanceService as _;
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
    AuditAction, PlatformAuditEntity, ProjectAuditEntity, Role, TokenKind, UserState,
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
                offset: 0,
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
                offset: 0,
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
                offset: 0,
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
                offset: 0,
                limit: 200,
                order: Order::Asc,
            },
        )
        .await
        .expect("list tokens")
        .items
}

fn new_project(name: &str, owners: &[u32]) -> NewProjectInput {
    NewProjectInput {
        name: Some(name.to_owned()),
        owners: owners.iter().map(ToString::to_string).collect(),
    }
}

fn member_input(user: u32, role: &str) -> NewMemberInput {
    NewMemberInput {
        user: Some(UserInput::from(user)),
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
        .create_project(&session(admin), &new_project("beta", &[b.get(), a.get()]))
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
        log.iter().all(
            |e| e.createddt() == at_ms("2026-06-15T09:30:00") && e.deviceid() == &DeviceId::Gui
        )
    );
}

#[tokio::test]
async fn fr_acc_018_create_project_with_owner_without_profile_refused_acc_no_profile() {
    let w = World::new();
    let admin = w.user("admin", true).await;
    let unit = w.projects_unit();
    assert_rule(
        unit.create_project(&session(admin), &new_project("beta", &[999]))
            .await,
        Code::AccNoProfile,
        "FR-ACC-018",
    );
    // An id beyond the users id range has no profile either.
    assert_rule(
        unit.create_project(&session(admin), &new_project("beta", &[16_777_216]))
            .await,
        Code::AccNoProfile,
        "FR-ACC-018",
    );
    // Nothing was reserved: the name is still free.
    unit.create_project(&session(admin), &new_project("beta", &[admin.get()]))
        .await
        .expect("name still free");
}

#[tokio::test]
async fn fr_acc_015_create_project_owners_required_and_not_repeated() {
    let w = World::new();
    let admin = w.user("admin", true).await;
    let unit = w.projects_unit();
    let e = assert_field(
        unit.create_project(&session(admin), &new_project("beta", &[]))
            .await,
        "owners",
        FieldCode::Required,
    );
    assert_eq!(e.errors()[0].requirement, "FR-ACC-015");
    assert_field(
        unit.create_project(
            &session(admin),
            &new_project("beta", &[admin.get(), admin.get()]),
        )
        .await,
        "owners",
        FieldCode::Repeated,
    );
    assert_field(
        unit.create_project(&session(admin), &new_project("Bad Name", &[admin.get()]))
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
            .create_project(&session(admin), &new_project("beta", &[gone.get()]))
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
            .create_project(&p.admin_c(), &new_project("alpha", &[p.owner.get()]))
            .await,
        Code::Duplicate,
    );
}

#[tokio::test]
async fn fr_acc_007_fr_auth_017_create_project_admin_session_only() {
    let p = Proj::new().await;
    let unit = p.w.projects_unit();
    let input = new_project("beta", &[p.owner.get()]);
    assert_code(
        unit.create_project(&p.owner_c(), &input).await,
        Code::Forbidden,
    );
    let token = p.token_c(p.admin).await;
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
            .create_project(&session(admin), &new_project("beta", &[admin.get()]))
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
    let tok = p.w.token(p.member, "dev1").await;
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
    // Tokens carry no grant: the deletion leaves them active and records nothing about them.
    assert!(
        log.iter().all(|e| e.entity() != PlatformAuditEntity::Token),
        "no token entry"
    );
    assert!(
        !p.w.tokens
            .get(None, &CentralScope, &tok)
            .await
            .expect("get")
            .expect("token")
            .revoked()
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
    // FR-ACC-024 (W18): each refusal names the caller's role, or none, and `owner`.
    assert_role_refusal(
        unit.update_settings(&p.member_c(), p.name, &patch).await,
        Some(Role::Member),
        Role::Owner,
    );
    assert_role_refusal(
        unit.update_settings(&p.viewer_c(), p.name, &patch).await,
        Some(Role::Viewer),
        Role::Owner,
    );
    let e = assert_role_refusal(
        unit.update_settings(&p.outsider_c(), p.name, &patch).await,
        None,
        Role::Owner,
    );
    assert_eq!(
        e.detail(),
        "You hold no role in this project; the least role that permits this operation is owner."
    );
    // A token has its user's role (FR-AUTH-008): a member's token cannot change settings.
    let read = p.token_c(p.member).await;
    let e = assert_role_refusal(
        unit.update_settings(&read, p.name, &patch).await,
        Some(Role::Member),
        Role::Owner,
    );
    assert_eq!(
        e.detail(),
        "Your role in this project (member) does not permit this operation; the least role \
         that permits it is owner."
    );
    // Only a project that does not exist is NOT_FOUND (W18).
    assert_code(
        unit.update_settings(&p.outsider_c(), "nosuch", &patch)
            .await,
        Code::NotFound,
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
    let names = |r: ProjectListView| {
        r.page
            .items
            .into_iter()
            .map(|i| i.name.as_str().to_owned())
            .collect::<Vec<_>>()
    };
    let page = PlanningListInput::default();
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
    // A token sees the projects where its user holds a role (FR-AUTH-008); an administrator's
    // token none where the administrator holds no role (FR-AUTH-046).
    let token = p.token_c(p.member).await;
    assert_eq!(
        names(unit.list_projects(&token, &page).await.expect("list")),
        vec!["alpha", "gamma"]
    );
    let admin_token = p.token_c(p.admin).await;
    assert_empty(&names(
        unit.list_projects(&admin_token, &page).await.expect("list"),
    ));
}

fn project_names(view: &ProjectListView) -> Vec<&str> {
    view.page.items.iter().map(|p| p.name.as_str()).collect()
}

fn switcher_names(switcher: &ProjectSwitcher) -> Vec<&str> {
    switcher.projects.iter().map(|p| p.name.as_str()).collect()
}

fn page_input(offset: Option<&str>, limit: Option<&str>, order: Option<&str>) -> PageInput {
    PageInput {
        limit: limit.map(str::to_owned),
        offset: offset.map(str::to_owned),
        page: None,
        order: order.map(str::to_owned),
    }
}

/// The request of a list: the filter `pairs` and `page`.
fn list_input(pairs: &[(&str, &str)], page: PageInput) -> PlanningListInput {
    PlanningListInput {
        filter: FilterInput {
            pairs: pairs
                .iter()
                .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
                .collect(),
        },
        page,
    }
}

/// The request of the first page of a list under the filter `pairs`.
fn filtered(pairs: &[(&str, &str)]) -> PlanningListInput {
    list_input(pairs, PageInput::default())
}

/// The field, the code, the requirement and the value of an entry of a refusal.
type RefusedEntry = (String, FieldCode, &'static str, Option<String>);

/// The [`RefusedEntry`] of each entry of the refusal `result`, which
/// is `VALIDATION_FAILED`, and its detail.
fn filter_refusal<T: std::fmt::Debug>(
    result: Result<T, planner_business_contracts::error::BusinessError>,
) -> (Vec<RefusedEntry>, String) {
    let error = result.expect_err("refused");
    assert_eq!(error.code(), Code::ValidationFailed);
    let entries = error
        .errors()
        .iter()
        .map(|e| (e.field.to_string(), e.code, e.requirement, e.value.clone()))
        .collect();
    (entries, error.detail().to_owned())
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
        .remove_member(&p.admin_c(), "api", &UserInput::from(p.member.get()))
        .await
        .expect("remove role");
    assert_eq!(current(Some("api")).await.as_deref(), Some("web"));
}

#[tokio::test]
async fn fr_prj_023_the_project_switcher_refuses_a_token() {
    let p = Proj::new().await;
    let unit = p.w.projects_unit();
    let token = p.token_c(p.member).await;
    assert_code(unit.project_switcher(&token, None).await, Code::Forbidden);
}

#[tokio::test]
async fn fr_prj_011_list_projects_pages_by_name() {
    let p = Proj::new().await;
    four_projects(&p).await;
    let unit = p.w.projects_unit();
    let admin = p.admin_c();
    let list = |page: PageInput| {
        let input = list_input(&[], page);
        let unit = &unit;
        let admin = admin.clone();
        async move { unit.list_projects(&admin, &input).await }
    };
    let all = list(PageInput::default()).await.expect("list");
    assert_eq!(
        project_names(&all),
        ["alpha", "api", "web", "web2", "web_app"]
    );
    assert_eq!(
        (all.page.total, all.page.limit, all.page.offset),
        (5, 100, 0)
    );
    // Each interval of the list by name, the total whatever the interval (FR-PLT-025).
    for (offset, order, expected) in [
        ("0", None, vec!["alpha", "api"]),
        ("2", None, vec!["web", "web2"]),
        ("4", None, vec!["web_app"]),
        ("5", None, vec![]),
        ("99999999999999999999", None, vec![]),
        ("0", Some("desc"), vec!["web_app", "web2"]),
        ("4", Some("desc"), vec!["alpha"]),
    ] {
        let view = list(page_input(Some(offset), Some("2"), order))
            .await
            .expect("list");
        assert_eq!(project_names(&view), expected, "{offset} {order:?}");
        assert_eq!(
            (view.page.total, view.page.limit),
            (5, 2),
            "{offset} {order:?}"
        );
    }
    assert_field(
        list(page_input(Some("-1"), None, None)).await,
        "offset",
        FieldCode::OutOfRange,
    );
}

#[tokio::test]
async fn fr_auth_008_a_token_lists_the_projects_of_its_users_roles_by_name() {
    let p = Proj::new().await;
    let ids = four_projects(&p).await;
    let unit = p.w.projects_unit();
    // A role in `web`, `api` and `alpha` (FR-PRJ-011: by name, and no other project).
    p.w.role(ids[3], p.member, Role::Member).await;
    p.w.role(ids[2], p.member, Role::Member).await;
    let id = p.w.token(p.member, "dev-1").await;
    let token = token_caller(p.member, id, "dev-1");
    let page = unit
        .list_projects(&token, &PlanningListInput::default())
        .await
        .expect("list");
    assert_eq!(project_names(&page), ["alpha", "api", "web"]);
    // The total counts only what the caller may consult (FR-PLT-025).
    let page = unit
        .list_projects(
            &token,
            &list_input(&[], page_input(Some("2"), Some("2"), None)),
        )
        .await
        .expect("list");
    assert_eq!((project_names(&page), page.page.total), (vec!["web"], 3));
}

/// BR-PRJ-003, FR-PRJ-032: the free text over the name, ignoring letter case, trimmed; `#<id>` is a
/// text as any other; the total counts what the caller may read under the filter; and why the list
/// is empty.
#[tokio::test]
async fn br_prj_003_the_project_list_is_filtered_by_name() {
    use EmptyPlanningList::{Filter, Project};
    let p = Proj::new().await;
    four_projects(&p).await;
    let unit = p.w.projects_unit();
    let by_id = format!("#{}", p.id.get());
    for (filter, names, empty) in [
        (
            &[][..],
            vec!["alpha", "api", "web", "web2", "web_app"],
            None,
        ),
        (&[("search", " WEB ")], vec!["web", "web2", "web_app"], None),
        (&[("search", "a")], vec!["alpha", "api", "web_app"], None),
        (&[("search", "_")], vec!["web_app"], None),
        (&[("search", "%")], vec![], Some(Filter)),
        (&[("search", by_id.as_str())], vec![], Some(Filter)),
        (
            &[("search", " ")],
            vec!["alpha", "api", "web", "web2", "web_app"],
            None,
        ),
    ] {
        let view = unit
            .list_projects(&p.admin_c(), &filtered(filter))
            .await
            .expect("list");
        assert_eq!(project_names(&view), names, "{filter:?}");
        assert_eq!(view.page.total as usize, names.len(), "{filter:?}");
        assert_eq!(view.empty, empty, "{filter:?}");
    }
    // The reverse order, a page of the filtered list, and one beyond its end.
    for (offset, names, empty) in [
        ("0", vec!["web_app", "web2"], None),
        ("2", vec!["web"], None),
        ("4", vec![], Some(Filter)),
    ] {
        let input = list_input(
            &[("search", " web")],
            page_input(Some(offset), Some("2"), Some("desc")),
        );
        let view = unit
            .list_projects(&p.admin_c(), &input)
            .await
            .expect("list");
        assert_eq!((project_names(&view), view.page.total), (names, 3));
        assert_eq!((view.search.as_deref(), view.empty), (Some("web"), empty));
    }
    // A session and a token of a member: only the projects of the member's roles.
    for caller in [p.member_c(), p.token_c(p.member).await] {
        let found = unit
            .list_projects(&caller, &filtered(&[("search", "a")]))
            .await
            .expect("list");
        assert_eq!(
            (project_names(&found), found.page.total),
            (vec!["alpha"], 1)
        );
        let none = unit
            .list_projects(&caller, &filtered(&[("search", "web")]))
            .await
            .expect("list");
        assert_eq!((none.page.total, none.empty), (0, Some(Filter)));
    }
    let none = unit
        .list_projects(&p.outsider_c(), &filtered(&[]))
        .await
        .expect("list");
    assert_eq!(none.empty, Some(Project));
}

/// FR-PRJ-025, FR-PRJ-032: the two lists of projects refuse a second free text and any field, each
/// citing its own requirement.
#[tokio::test]
async fn fr_prj_032_the_refusals_of_the_filters_of_projects() {
    let p = Proj::new().await;
    let unit = p.w.projects_unit();
    for (filter, entries) in [
        (
            &[("search", "a"), ("search", "b")][..],
            vec![("search", FieldCode::SingleValue)],
        ),
        (
            &[("state", "active"), ("not[search]", "x")],
            vec![
                ("state", FieldCode::UnknownField),
                ("not[search]", FieldCode::UnknownField),
            ],
        ),
    ] {
        let input = filtered(filter);
        let own = |requirement| -> Vec<_> {
            entries
                .iter()
                .map(|(field, code)| ((*field).to_owned(), *code, requirement, None))
                .collect()
        };
        let (got, _) = filter_refusal(unit.list_projects(&p.member_c(), &input).await);
        assert_eq!(got, own("FR-PRJ-032"), "{filter:?}");
        let (got, _) = filter_refusal(unit.administered_projects(&p.admin_c(), &input).await);
        assert_eq!(got, own("FR-PRJ-025"), "{filter:?}");
    }
}

/// FR-PRJ-024, BR-PRJ-002: every active project, with its id, the administrator's role, the members
/// and the owners; by name both ways, filtered by name or `#<id>`.
#[tokio::test]
async fn fr_prj_024_the_administered_projects() {
    use EmptyPlanningList::Filter;
    let p = Proj::new().await;
    let ids = four_projects(&p).await;
    let [app, _, api, web] = ids;
    p.w.role(api, p.admin, Role::Member).await;
    p.w.role(web, p.viewer, Role::Owner).await;
    p.w.role(web, p.member, Role::Owner).await;
    p.w.deactivate(p.viewer).await;
    let unit = p.w.projects_unit();
    let admin = p.admin_c();
    let list = async |input: &PlanningListInput| {
        let view = unit.administered_projects(&admin, input).await;
        view.expect("the administered projects")
    };
    let names = |view: &AdministeredProjectListView| -> Vec<String> {
        let items = view.page.items.iter();
        items.map(|p| p.name.as_str().to_owned()).collect()
    };

    let view = list(&filtered(&[])).await;
    assert_eq!(names(&view), ["alpha", "api", "web", "web2", "web_app"]);
    assert_eq!((view.page.total, view.empty), (5, None));
    let rows: Vec<_> = view
        .page
        .items
        .iter()
        .map(|row| {
            let owners: Vec<u32> = row.owners.iter().map(|owner| owner.id.get()).collect();
            (row.id, row.role, row.members, owners)
        })
        .collect();
    // The owners by id, a deactivated one included; the page orders them as it needs.
    let mut both = vec![p.viewer.get(), p.member.get()];
    both.sort_unstable();
    assert_eq!(rows[0], (p.id, None, 3, vec![p.owner.get()]));
    assert_eq!(rows[1], (api, Some(Role::Member), 1, vec![]));
    let (id, role, members, mut owners) = rows[2].clone();
    owners.sort_unstable();
    assert_eq!((id, role, members, owners), (web, None, 2, both));
    assert_eq!(rows[4], (app, None, 0, vec![]));
    assert_eq!(
        view.page.items[0].owners[0].display.as_deref(),
        Some("owner")
    );

    let by_id = format!("#{}", web.get());
    for (search, found) in [
        (" WEB ", vec!["web", "web2", "web_app"]),
        ("_", vec!["web_app"]),
        ("%", vec![]),
        (by_id.as_str(), vec!["web"]),
        ("#99999999999999999999", vec![]),
        // The owners are not searched.
        ("owner", vec![]),
    ] {
        let view = list(&filtered(&[("search", search)])).await;
        assert_eq!(names(&view), found, "{search}");
        assert_eq!(view.page.total as usize, found.len(), "{search}");
        assert_eq!(view.search.as_deref(), Some(search.trim()));
        assert_eq!(view.empty, found.is_empty().then_some(Filter), "{search}");
    }
    let page = page_input(Some("1"), Some("2"), Some("desc"));
    let view = list(&list_input(&[("search", "web")], page)).await;
    assert_eq!(names(&view), ["web2", "web"]);
    assert_eq!(view.page.total, 3);
}

/// FR-PRJ-024, FR-AUTH-047: only a session of a platform administrator reads the administered
/// projects, and it is refused before the page and the filter are judged.
#[tokio::test]
async fn fr_prj_024_only_an_administrator_reads_the_administered_projects() {
    let p = Proj::new().await;
    let unit = p.w.projects_unit();
    let mut wrong = filtered(&[("colour", "x")]);
    wrong.page.limit = Some("0".to_owned());
    for caller in [
        p.owner_c(),
        p.viewer_c(),
        p.outsider_c(),
        p.token_c(p.admin).await,
    ] {
        for input in [&filtered(&[]), &wrong] {
            assert_code(
                unit.administered_projects(&caller, input).await,
                Code::Forbidden,
            );
        }
    }
    assert_field(
        unit.administered_projects(&p.admin_c(), &wrong).await,
        "limit",
        FieldCode::OutOfRange,
    );
}

/// FR-PRJ-036, FR-PRJ-037, FR-PRJ-038: the project as an administrator without a role in it gets it; one
/// that is not active does not exist, and a text that is no name is no project.
#[tokio::test]
async fn fr_prj_036_the_administered_project() {
    let p = Proj::new().await;
    let id = p.w.project("new").await;
    let unit = p.w.projects_unit();
    let admin = p.admin_c();
    let found = unit
        .administered_project(&admin, "new")
        .await
        .expect("a project named new");
    assert_eq!((found.id, found.settings.name.as_str()), (id, "new"));
    assert_eq!(found.settings.desc, None);
    let patch = ProjectSettingsPatch {
        desc: Some(Some("A description".into())),
    };
    let saved = unit
        .update_settings(&admin, "new", &patch)
        .await
        .expect("an administrator without a role");
    let found = unit.administered_project(&admin, "new").await;
    assert_eq!(found.expect("the project").settings, saved);

    let mut project = p.w.get_project(id).await;
    project.start_deletion().expect("start the deletion");
    p.w.projects
        .update(None, &CentralScope, &project)
        .await
        .expect("update the project");
    for name in ["new", "nope", "Bad Name", ""] {
        assert_code(
            unit.administered_project(&admin, name).await,
            Code::NotFound,
        );
    }
}

/// FR-PRJ-036, FR-PRJ-041, FR-AUTH-047: any caller but the session of an administrator gets one and the
/// same refusal, whether or not the project exists; an owner keeps the operations of the project.
#[tokio::test]
async fn fr_prj_036_only_an_administrator_opens_the_administration_page() {
    let p = Proj::new().await;
    let unit = p.w.projects_unit();
    for caller in [
        p.owner_c(),
        p.member_c(),
        p.viewer_c(),
        p.outsider_c(),
        p.token_c(p.admin).await,
    ] {
        let refused = async |name: &str| {
            let refusal = unit.administered_project(&caller, name).await;
            let refusal = refusal.expect_err("refused");
            assert_eq!(refusal.code(), Code::Forbidden, "{name}");
            format!("{refusal:?}")
        };
        let existing = refused(p.name).await;
        for name in ["nope", "Bad Name", ""] {
            assert_eq!(refused(name).await, existing, "{name}");
        }
    }
    let patch = ProjectSettingsPatch {
        desc: Some(Some("x".into())),
    };
    unit.update_settings(&p.owner_c(), p.name, &patch)
        .await
        .expect("an owner still edits the description");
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

/// FR-ACC-023 (web-api.md Member designation, step 5): a user id of no user, 0 and ids above
/// the `users` id range included, is `NOT_FOUND` naming it in `user_id`, for add, set role and
/// remove alike, after the permission check: a `member` caller is refused for lack of
/// permission whatever the id (FR-ACC-024). An existing user who is not a member stays
/// `NOT_FOUND` without requirement. Nothing changes in any refusal.
#[tokio::test]
async fn fr_acc_023_membership_operations_on_a_user_id_of_no_user() {
    use planner_business_contracts::error::ErrorExtension;
    let p = Proj::new().await;
    let access = p.w.access();
    let entries = p.w.central_log().await.len();
    let roles = roles_of_project(&p.w, p.id).await;
    let patch = MemberPatch {
        role: Some(Some("member".into())),
    };
    for id in [35, 0, 16_777_216, u32::MAX] {
        let check = |e: planner_business_contracts::error::BusinessError| {
            assert_eq!(e.code(), Code::NotFound, "{id}: {e}");
            assert_eq!(e.requirement(), Some("FR-ACC-023"), "{id}");
            assert_eq!(e.extension(), Some(&ErrorExtension::UserId(id)), "{id}");
            assert_eq!(e.detail(), format!("No user has user id {id}."));
        };
        check(
            access
                .add_member(&p.owner_c(), p.name, &member_input(id, "viewer"))
                .await
                .expect_err("add"),
        );
        check(
            access
                .update_member(&p.owner_c(), p.name, &UserInput::from(id), &patch)
                .await
                .expect_err("set role"),
        );
        check(
            access
                .remove_member(&p.owner_c(), p.name, &UserInput::from(id))
                .await
                .expect_err("remove"),
        );
        // Permission first: the same refusal as for an existing user (FR-ACC-023).
        for caller in [p.member_c(), p.viewer_c()] {
            assert_code(
                access
                    .add_member(&caller, p.name, &member_input(id, "viewer"))
                    .await,
                Code::Forbidden,
            );
            assert_code(
                access
                    .update_member(&caller, p.name, &UserInput::from(id), &patch)
                    .await,
                Code::Forbidden,
            );
            assert_code(
                access
                    .remove_member(&caller, p.name, &UserInput::from(id))
                    .await,
                Code::Forbidden,
            );
        }
        assert_role_refusal(
            access
                .add_member(&p.member_c(), p.name, &member_input(id, "viewer"))
                .await,
            Some(Role::Member),
            Role::Owner,
        );
        assert_role_refusal(
            access
                .remove_member(&p.outsider_c(), p.name, &UserInput::from(id))
                .await,
            None,
            Role::Owner,
        );
    }
    // The same `member` refusal for an existing user's id (FR-ACC-023, FR-ACC-024).
    assert_role_refusal(
        access
            .add_member(
                &p.member_c(),
                p.name,
                &member_input(p.outsider.get(), "viewer"),
            )
            .await,
        Some(Role::Member),
        Role::Owner,
    );
    // An existing user who is not a member: NOT_FOUND without requirement.
    for result in [
        access
            .update_member(
                &p.owner_c(),
                p.name,
                &UserInput::from(p.outsider.get()),
                &patch,
            )
            .await
            .map(|_| ()),
        access
            .remove_member(&p.owner_c(), p.name, &UserInput::from(p.outsider.get()))
            .await,
    ] {
        let e = assert_code(result, Code::NotFound);
        assert_eq!(e.requirement(), None);
        assert_eq!(e.extension(), None);
        assert_eq!(e.detail(), "The user is not a member of the project.");
    }
    assert_eq!(p.w.central_log().await.len(), entries);
    assert_eq!(roles_of_project(&p.w, p.id).await, roles);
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
        "FR-ACC-025",
    );
    // FR-ACC-023 (OQ-116): an id of no user is NOT_FOUND, not ACC_NO_PROFILE.
    assert_rule(
        access
            .add_member(&p.owner_c(), p.name, &member_input(999, "viewer"))
            .await,
        Code::NotFound,
        "FR-ACC-023",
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

/// FR-ACC-025 (web-api.md Member designation, step 6; Errors, `current_role`): adding a user
/// who already holds a role is refused naming that role, whether the role requested is the one
/// held or another; the role is unchanged and nothing is audited. FR-ACC-024 precedes it: a
/// `member` adding the `viewer` is refused for lack of permission, without `current_role`.
#[tokio::test]
async fn fr_acc_025_already_member_names_the_role_held_after_the_permission_check() {
    use planner_business_contracts::error::ErrorExtension;
    let p = Proj::new().await;
    let access = p.w.access();
    let roles = roles_of_project(&p.w, p.id).await;
    let entries = p.w.central_log().await.len();
    for requested in ["member", "viewer", "owner"] {
        let e = assert_code(
            access
                .add_member(
                    &p.owner_c(),
                    p.name,
                    &member_input(p.viewer.get(), requested),
                )
                .await,
            Code::AccAlreadyMember,
        );
        assert_eq!(e.requirement(), Some("FR-ACC-025"), "{requested}");
        assert_eq!(
            e.extension(),
            Some(&ErrorExtension::CurrentRole(Role::Viewer)),
            "{requested}"
        );
        assert!(e.detail().contains("viewer"), "{}", e.detail());
    }
    let e = assert_code(
        access
            .add_member(&p.owner_c(), p.name, &member_input(p.owner.get(), "member"))
            .await,
        Code::AccAlreadyMember,
    );
    assert_eq!(
        e.extension(),
        Some(&ErrorExtension::CurrentRole(Role::Owner))
    );
    // FR-ACC-024 first: the `member` gets the role refusal, which says nothing of the role held.
    assert_role_refusal(
        access
            .add_member(
                &p.member_c(),
                p.name,
                &member_input(p.viewer.get(), "member"),
            )
            .await,
        Some(Role::Member),
        Role::Owner,
    );
    assert_eq!(roles_of_project(&p.w, p.id).await, roles, "roles unchanged");
    assert_eq!(p.w.central_log().await.len(), entries, "nothing audited");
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
            &UserInput::from(p.member.get()),
            &MemberPatch {
                role: Some(Some("viewer".into())),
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
            &UserInput::from(p.member.get()),
            &MemberPatch {
                role: Some(Some("viewer".into())),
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
        role: Some(Some("member".into())),
    };
    assert_rule(
        access
            .update_member(
                &p.owner_c(),
                p.name,
                &UserInput::from(p.owner.get()),
                &demote,
            )
            .await,
        Code::AccLastOwner,
        "FR-ACC-014",
    );
    assert_rule(
        access
            .remove_member(&p.admin_c(), p.name, &UserInput::from(p.owner.get()))
            .await,
        Code::AccLastOwner,
        "FR-ACC-014",
    );
    // With a second owner the first may step down.
    access
        .update_member(
            &p.owner_c(),
            p.name,
            &UserInput::from(p.member.get()),
            &MemberPatch {
                role: Some(Some("owner".into())),
            },
        )
        .await
        .expect("promote");
    access
        .update_member(
            &p.owner_c(),
            p.name,
            &UserInput::from(p.owner.get()),
            &demote,
        )
        .await
        .expect("demote self");
}

#[tokio::test]
async fn fr_acc_009_remove_member_deletes_the_role_with_an_entry() {
    let p = Proj::new().await;
    let access = p.w.access();
    access
        .remove_member(&p.owner_c(), p.name, &UserInput::from(p.viewer.get()))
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
            .remove_member(&p.owner_c(), p.name, &UserInput::from(p.outsider.get()))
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
    let token = p.token_c(p.admin).await;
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

/// A user whose `IdP` profile has the `email` given (FR-IDN-023: stored as received).
async fn user_with_email(w: &World, sub: &str, email: &str) -> UserId {
    use planner_data::capabilities::ICreateRepository as _;
    let new = planner_domain::entities::NewUser::from_idp(
        IdpSubject::new(sub).expect("valid sub"),
        Some(sub),
        Some(email),
        false,
    );
    w.users
        .create(None, &CentralScope, &new)
        .await
        .expect("create user")
}

/// FR-CLI-018…020 (web-api.md Member designation): an `email` names, ignoring letter case and
/// surrounding spaces, the one active user who has it, in every membership operation; deactivated
/// users never match; none is `NOT_FOUND` (FR-CLI-019), several `ACC_USER_AMBIGUOUS` naming the ids
/// ascending. The field validation and the permission check come first.
#[tokio::test]
async fn fr_cli_018_020_member_email_resolution() {
    use planner_business_contracts::error::ErrorExtension;
    let p = Proj::new().await;
    let access = p.w.access();
    let ana = user_with_email(&p.w, "ana", "Ana@Example.com").await;
    let rui = user_with_email(&p.w, "rui", "rui@example.com").await;
    p.w.deactivate(rui).await;
    let team_a = user_with_email(&p.w, "team-a", "team@example.com").await;
    let team_b = user_with_email(&p.w, "team-b", "TEAM@example.com").await;
    let email = |text: &str| UserInput::IdOrEmail(text.to_owned());
    let new = |text: &str, role: &str| NewMemberInput {
        user: Some(email(text)),
        role: Some(role.to_owned()),
    };
    let role = |name: &str| MemberPatch {
        role: Some(Some(name.to_owned())),
    };

    let added = access
        .add_member(&p.owner_c(), p.name, &new("  ana@example.COM ", "viewer"))
        .await
        .expect("added");
    assert_eq!(added.user.id, ana);
    // An administrator has the owner's rights. Only digits are an id, in a text too.
    let changed = access
        .update_member(
            &p.admin_c(),
            p.name,
            &email("ana@example.com"),
            &role("member"),
        )
        .await
        .expect("changed");
    assert_eq!((changed.user.id, changed.role), (ana, Role::Member));
    access
        .remove_member(&p.owner_c(), p.name, &email(&ana.get().to_string()))
        .await
        .expect("removed");
    let entries = p.w.central_log().await.len();

    for text in ["rui@example.com", "nobody@example.com", "+1"] {
        for refused in [
            access
                .add_member(&p.owner_c(), p.name, &new(text, "member"))
                .await
                .map(|_| ()),
            access
                .update_member(&p.owner_c(), p.name, &email(text), &role("member"))
                .await
                .map(|_| ()),
            access
                .remove_member(&p.owner_c(), p.name, &email(text))
                .await,
        ] {
            let e = assert_code(refused, Code::NotFound);
            assert_eq!(e.requirement(), Some("FR-CLI-019"), "{text}");
            assert_eq!(e.detail(), "No active user has that e-mail address.");
        }
    }

    let e = assert_code(
        access
            .add_member(&p.owner_c(), p.name, &new("team@example.com", "member"))
            .await,
        Code::AccUserAmbiguous,
    );
    assert_eq!(e.requirement(), Some("FR-CLI-020"));
    let mut expected = vec![team_a.get(), team_b.get()];
    expected.sort_unstable();
    assert_eq!(
        e.extension(),
        Some(&ErrorExtension::MatchingUsers(expected))
    );

    for text in ["ana@example.com", "nobody@example.com", "team@example.com"] {
        // The fields first: the same refusal whether or not the e-mail matches.
        assert_code(
            access
                .add_member(&p.owner_c(), p.name, &new(text, "Owner"))
                .await,
            Code::ValidationFailed,
        );
        // Then the permission (FR-CLI-018). FR-ACC-024 (W18): the role refusal names the role, or
        // none, and `owner`.
        for (caller, held) in [(p.member_c(), Some(Role::Member)), (p.outsider_c(), None)] {
            assert_role_refusal(
                access
                    .add_member(&caller, p.name, &new(text, "member"))
                    .await,
                held,
                Role::Owner,
            );
            assert_role_refusal(
                access.remove_member(&caller, p.name, &email(text)).await,
                held,
                Role::Owner,
            );
        }
    }
    // Nothing was written.
    assert_eq!(p.w.central_log().await.len(), entries);
}

/// N1 of the layer audit: a member without a user is `REQUIRED` on `user`, whatever says so: the
/// member missing, `null`, or empty as an id or as a text (FR-ACC-009, FR-PLT-034).
#[tokio::test]
async fn fr_acc_009_a_member_without_a_user_is_required() {
    let p = Proj::new().await;
    for user in [
        None,
        Some(UserInput::Id(String::new())),
        Some(UserInput::IdOrEmail("  ".to_owned())),
    ] {
        let input = NewMemberInput {
            user: user.clone(),
            role: Some("member".to_owned()),
        };
        let e = assert_code(
            p.w.access().add_member(&p.owner_c(), p.name, &input).await,
            Code::ValidationFailed,
        );
        let fields: Vec<_> = e
            .errors()
            .iter()
            .map(|f| (f.field.as_ref(), f.code, f.requirement))
            .collect();
        assert_eq!(
            fields,
            [("user", FieldCode::Required, "FR-ACC-009")],
            "{user:?}"
        );
    }
}

/// FR-IDN-032: the photo of a user without one, or whose file is absent, is `IDN_NO_PHOTO`;
/// a user who does not exist stays `NOT_FOUND`.
#[tokio::test]
async fn fr_idn_032_user_photo_without_a_photo_is_idn_no_photo() {
    let p = Proj::new().await;
    let identity = p.w.identity();
    let e = assert_code(
        identity.user_photo(&p.member_c(), p.owner.get()).await,
        Code::IdnNoPhoto,
    );
    assert_eq!(e.requirement(), Some("FR-IDN-032"));
    assert_eq!(e.detail(), "The user has no photo.");
    assert_eq!(e.kind(), ErrorKind::NotFound);
    let e = assert_code(
        identity.user_photo(&p.member_c(), 999_999).await,
        Code::NotFound,
    );
    assert_eq!(e.requirement(), None);
    // A key whose file is absent.
    let key = PhotoKey::new([7; 16]);
    let mut row = p.w.get_user(p.owner).await;
    row.photo = Some(key);
    p.w.users
        .update(None, &CentralScope, &row)
        .await
        .expect("update");
    assert_code(
        identity.user_photo(&p.member_c(), p.owner.get()).await,
        Code::IdnNoPhoto,
    );
    p.w.photos.insert(
        &PhotoFileName::Photo(key),
        b"RIFF....WEBP",
        at("2026-01-01T00:00:00"),
    );
    let bytes = identity
        .user_photo(&p.member_c(), p.owner.get())
        .await
        .expect("photo");
    assert_eq!(bytes, b"RIFF....WEBP");
}

// =============================================================================================
// Identity: login (security.md OIDC login; FR-IDN-004, 014, 017, 023; FR-ACC-012)
// =============================================================================================

async fn start(w: &World) -> String {
    w.identity()
        .login_start(None)
        .await
        .expect("start")
        .prelogin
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
async fn fr_auth_031_the_return_path_survives_the_sign_in_when_it_is_a_consent_page() {
    let w = World::new();
    w.idp.identity("s-r", Some("Ann"), None);
    for (given, kept) in [
        (Some("/oauth/authorize?client_id=planner&state=x.y"), true),
        (Some("https://evil.example/oauth/authorize?x"), false),
        (Some("/projects"), false),
        (Some("//evil.example/oauth/authorize?"), false),
        (None, false),
    ] {
        let prelogin = w
            .identity()
            .login_start(given)
            .await
            .expect("start")
            .prelogin;
        let state = state_of(&prelogin);
        // A fresh provider identity per login: the fake provider answers once per code.
        w.idp.identity("s-r", Some("Ann"), None);
        let session = w
            .identity()
            .login_callback(&callback(&prelogin, Some(&state), Some("code")))
            .await
            .expect("login");
        let expected = if kept { given.map(str::to_owned) } else { None };
        assert_eq!(session.return_to, expected, "{given:?}");
    }
    let long = format!("/oauth/authorize?{}", "a".repeat(2_048));
    let prelogin = w
        .identity()
        .login_start(Some(&long))
        .await
        .expect("start")
        .prelogin;
    assert!(
        !prelogin.contains("/oauth/"),
        "a path over 2,048 characters is ignored"
    );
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
    let prelogin = identity.login_start(None).await.expect("start").prelogin;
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
    let other = identity.login_start(None).await.expect("start").prelogin;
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
    assert_eq!(log[0].createddt(), at_ms("2026-06-15T08:00:00"));
}

/// FR-IDN-023, FR-IDN-004: a provider identity without `email` (and without `name`) creates the
/// profile with both NULL and does not block the login. The OIDC tests' `IdP` always asserts an
/// address in `UserInfo`, so the Identity unit's handling of the absent claim is pinned here.
#[tokio::test]
async fn fr_idn_004_023_absent_email_and_name_stay_null() {
    let w = World::new();
    w.idp.identity("s-1", None, None);
    login(&w)
        .await
        .expect("the absent claims do not block the login");
    let user = user_by_sub(&w, "s-1").await.expect("profile created");
    assert_eq!(user.email(), None);
    assert_eq!(user.name(), None);
    assert_eq!(user.displayname, None);
    assert!(!user.is_admin() && !user.is_deactivated());

    w.idp.identity("s-2", Some("Ann"), None);
    login(&w)
        .await
        .expect("the absent email does not block the login");
    let user = user_by_sub(&w, "s-2").await.expect("profile created");
    assert_eq!(user.email(), None);
    assert_eq!(user.name(), Some("Ann"));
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
    let t1 = p.w.token(p.member, "dev1").await;
    let t2 = p.w.token(p.member, "dev2").await;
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
    // Each revocation is recorded with the token's own DEVICE-ID (FR-AUD-016).
    let mut devices: Vec<String> = log
        .iter()
        .filter(|e| e.entity() == PlatformAuditEntity::Token)
        .map(|e| e.deviceid().as_str().to_owned())
        .collect();
    devices.sort_unstable();
    assert_eq!(devices, [device("dev1").as_str(), device("dev2").as_str()]);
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
    let token = p.token_c(p.member).await;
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
    assert!(view.photo.is_some());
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
    assert_eq!(
        old_file.modified,
        p.w.clock.now(),
        "the instant of the business clock"
    );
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

/// FR-IDN-034: the session and the profile give the same version of the photo, another one after each
/// upload, of the same image too, and none without a photo; the key is in neither.
#[tokio::test]
async fn fr_idn_034_the_version_of_the_photo_changes_with_each_upload() {
    let p = Proj::new().await;
    seed_session(&p.w, p.member).await;
    let identity = p.w.identity();
    let header = async || {
        let (_, context) =
            p.w.authentication()
                .authenticate_session(Some(COOKIE))
                .await
                .expect("ok")
                .expect("session");
        context.photo
    };
    assert_eq!(header().await, None);
    let png = {
        let mut out = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(4, 4, image::Rgb([1, 2, 3]))
            .write_to(&mut out, image::ImageFormat::Png)
            .expect("png");
        out.into_inner()
    };
    let mut versions = Vec::new();
    for _ in 0..3 {
        let photo = PhotoInput {
            content: png.clone(),
        };
        let view = identity
            .set_own_photo(&p.member_c(), &photo)
            .await
            .expect("set photo");
        let version = view.photo.expect("a version");
        assert_eq!(header().await.as_ref(), Some(&version));
        let shown = identity.own_profile(&p.member_c()).await.expect("profile");
        assert_eq!(shown.photo.as_ref(), Some(&version));
        let text = version.as_str().to_owned();
        assert_eq!(text.len(), 16, "{text}");
        assert!(
            text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
            "{text}"
        );
        let key = p.w.get_user(p.member).await.photo.expect("a key");
        let key: String = key
            .as_bytes()
            .iter()
            .flat_map(|byte| [byte >> 4, byte & 15])
            .filter_map(|digit| char::from_digit(digit.into(), 16))
            .collect();
        assert_eq!(key.len(), 32);
        assert!(!key.contains(&text), "the version is no part of the key");
        assert!(!versions.contains(&text), "{text} again");
        versions.push(text);
    }
    let view = identity
        .remove_own_photo(&p.member_c())
        .await
        .expect("remove photo");
    assert_eq!(view.photo, None);
    assert_eq!(header().await, None);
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
// Authentication: CLI login and tokens (cli-authentication.md; security.md CLI login,
// Credentials, Request authentication, Refresh, Revocation)
// =============================================================================================

/// The PKCE pair of RFC 7636 Appendix B.
const VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
const CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
const DEV: &str = "ABCDEFGHIJKLMNOPQRSTUVWX";
const DEV2: &str = "abcdefghijklmnopqrstuvwx";
const LOOPBACK: &str = "http://127.0.0.1:53682/callback";

fn state() -> String {
    "s".repeat(43)
}

fn pasted() -> String {
    format!("{PUBLIC_ORIGIN}/oauth/code")
}

/// The parameters of an authorization request.
fn request(redirect_uri: &str, device: &str, kind: &str) -> Vec<(String, String)> {
    [
        ("response_type", "code"),
        ("client_id", "planner"),
        ("redirect_uri", redirect_uri),
        ("code_challenge", CHALLENGE),
        ("code_challenge_method", "S256"),
        ("state", &state()),
        ("device_id", device),
        ("token_kind", kind),
    ]
    .iter()
    .map(|(n, v)| ((*n).to_owned(), (*v).to_owned()))
    .collect()
}

/// `request` with `decision`.
fn decided(mut params: Vec<(String, String)>, decision: &str) -> AuthorizeInput {
    params.push(("decision".to_owned(), decision.to_owned()));
    AuthorizeInput { params }
}

/// Approves a pasted-code login of `caller` and returns the login code.
async fn approve(w: &World, caller: &Caller, device: &str, kind: &str) -> String {
    let outcome = w
        .authentication()
        .consent(
            caller,
            &decided(request(&pasted(), device, kind), "approve"),
        )
        .await
        .expect("consent");
    let ConsentOutcome::CodePage { value } = outcome else {
        panic!("a code page: {outcome:?}");
    };
    let (code, rest) = value.split_once('#').expect("code#state");
    assert_eq!(rest, state());
    code.to_owned()
}

fn exchange_input(code: &str, device: &str, kind: &str) -> CodeExchangeInput {
    CodeExchangeInput {
        client_id: Some("planner".to_owned()),
        code: Some(code.to_owned()),
        code_verifier: Some(VERIFIER.to_owned()),
        redirect_uri: Some(pasted()),
        token_kind: Some(kind.to_owned()),
        replaced_refresh_token: None,
        device_id: Some(device.to_owned()),
    }
}

/// A complete pasted-code login of `caller` on `device`: the credentials issued.
async fn cli_login(w: &World, caller: &Caller, device: &str, kind: &str) -> IssuedToken {
    let code = approve(w, caller, device, kind).await;
    w.authentication()
        .exchange_code(&exchange_input(&code, device, kind))
        .await
        .expect("exchange")
}

fn refresh_input(refresh: &str, device: &str) -> RefreshInput {
    RefreshInput {
        client_id: Some("planner".to_owned()),
        refresh_token: Some(refresh.to_owned()),
        device_id: Some(device.to_owned()),
    }
}

/// The central entries about tokens, as (action, token id, user, device).
async fn token_entries(w: &World) -> Vec<(AuditAction, u32, UserId, String)> {
    w.central_log()
        .await
        .iter()
        .filter(|e| e.entity() == PlatformAuditEntity::Token)
        .map(|e| {
            (
                e.action(),
                e.entityid(),
                e.user(),
                e.deviceid().as_str().to_owned(),
            )
        })
        .collect()
}

#[tokio::test]
async fn fr_auth_032_authorize_shows_the_consent_and_validates_the_request() {
    let p = Proj::new().await;
    let auth = p.w.authentication();
    let outcome = auth
        .authorize(
            &p.member_c(),
            &AuthorizeInput {
                params: request(LOOPBACK, DEV, "login"),
            },
        )
        .await
        .expect("authorize");
    let AuthorizeOutcome::Consent(view) = outcome else {
        panic!("consent: {outcome:?}");
    };
    assert_eq!(view.deviceid.as_str(), DEV);
    assert_eq!(view.user.id, p.member);
    assert_eq!(view.kind, TokenKind::Login);
    assert_eq!(view.request.redirect_uri, LOOPBACK);
    // `client_id` or `redirect_uri` invalid: the error page, never a redirect.
    for (name, value) in [
        ("client_id", "other"),
        ("redirect_uri", "http://localhost:53682/callback"),
        ("redirect_uri", "http://127.0.0.1:0/callback"),
    ] {
        let mut params = request(LOOPBACK, DEV, "login");
        for pair in &mut params {
            if pair.0 == name {
                pair.1 = value.to_owned();
            }
        }
        assert_code(
            auth.authorize(&p.member_c(), &AuthorizeInput { params })
                .await,
            Code::AuthRequestInvalid,
        );
    }
    // Another invalid parameter: a redirect with `invalid_request` in the loopback mode, the
    // error page in the pasted-code mode (FR-AUTH-023: `GUI` is no device).
    let outcome = auth
        .authorize(
            &p.member_c(),
            &AuthorizeInput {
                params: request(LOOPBACK, "GUI", "login"),
            },
        )
        .await
        .expect("redirect");
    assert_eq!(
        outcome,
        AuthorizeOutcome::Redirect {
            location: format!("{LOOPBACK}?error=invalid_request&state={}", state())
        }
    );
    assert_code(
        auth.authorize(
            &p.member_c(),
            &AuthorizeInput {
                params: request(&pasted(), DEV, "plain"),
            },
        )
        .await,
        Code::AuthRequestInvalid,
    );
    // A token caller cannot consent (WEBSITE only).
    let token = p.token_c(p.member).await;
    assert_code(
        auth.authorize(
            &token,
            &AuthorizeInput {
                params: request(LOOPBACK, DEV, "login"),
            },
        )
        .await,
        Code::Forbidden,
    );
}

#[tokio::test]
async fn fr_auth_033_035_consent_hands_back_or_shows_the_code_and_deny_writes_nothing() {
    let p = Proj::new().await;
    let auth = p.w.authentication();
    let outcome = auth
        .consent(
            &p.member_c(),
            &decided(request(LOOPBACK, DEV, "login"), "approve"),
        )
        .await
        .expect("approve");
    let ConsentOutcome::HandBack { location } = outcome else {
        panic!("hand-back: {outcome:?}");
    };
    assert!(location.starts_with(&format!("{LOOPBACK}?code=plnr_ac_")));
    assert!(location.ends_with(&format!("&state={}", state())));
    assert_eq!(
        auth.consent(
            &p.member_c(),
            &decided(request(LOOPBACK, DEV, "login"), "deny")
        )
        .await
        .expect("deny"),
        ConsentOutcome::HandBack {
            location: format!("{LOOPBACK}?error=access_denied&state={}", state())
        }
    );
    assert_eq!(
        auth.consent(
            &p.member_c(),
            &decided(request(&pasted(), DEV, "login"), "deny")
        )
        .await
        .expect("deny"),
        ConsentOutcome::Refused
    );
    // No token was created by the consent, and no audit entry (FR-AUTH-033, FR-AUD-016).
    assert_empty(&tokens_of(&p.w, p.member).await);
    assert_empty(&token_entries(&p.w).await);
}

#[tokio::test]
async fn fr_auth_002_026_033_exchange_creates_a_login_token_with_its_entry() {
    let p = Proj::new().await;
    p.w.clock.set(at("2026-06-15T10:00:00"));
    let issued = cli_login(&p.w, &p.member_c(), DEV, "login").await;
    assert!(issued.access_token.starts_with("plnr_at_") && issued.access_token.len() == 51);
    assert!(
        issued
            .refresh_token
            .as_deref()
            .is_some_and(|r| r.starts_with("plnr_rt_"))
    );
    assert_eq!(issued.kind, TokenKind::Login);
    assert_eq!(issued.expires_in, 28_800);
    assert_eq!(issued.access_expiresdt, at("2026-06-15T18:00:00"));
    assert_eq!(issued.expiresdt, at("2026-07-15T10:00:00"));
    let tokens = tokens_of(&p.w, p.member).await;
    assert_eq!(tokens.len(), 1);
    let t = &tokens[0];
    assert_eq!(
        t.access_hash().as_bytes(),
        &sha256(issued.access_token.as_bytes()),
        "only the hash is stored"
    );
    assert_eq!(
        token_entries(&p.w).await,
        [(AuditAction::Create, t.id.get(), p.member, DEV.to_owned())]
    );
    // The access credential authenticates for 8 h (FR-AUTH-002).
    let auth = p.w.authentication();
    let caller = auth
        .authenticate_token(Some(&issued.access_token), Some(DEV))
        .await
        .expect("valid");
    assert_eq!(
        (caller.user(), caller.token_id(), caller.token_kind()),
        (p.member, Some(t.id), Some(TokenKind::Login))
    );
    p.w.clock.set(at("2026-06-15T17:59:59"));
    auth.authenticate_token(Some(&issued.access_token), Some(DEV))
        .await
        .expect("one second left");
    p.w.clock.set(at("2026-06-15T18:00:00"));
    assert_code(
        auth.authenticate_token(Some(&issued.access_token), Some(DEV))
            .await,
        Code::TokenExpired,
    );
    // A refresh credential is not a bearer credential.
    assert_code(
        auth.authenticate_token(issued.refresh_token.as_deref(), Some(DEV))
            .await,
        Code::TokenInvalid,
    );
}

#[tokio::test]
async fn fr_auth_052_071_exchange_refusals_and_a_reused_code_revokes_its_token() {
    let p = Proj::new().await;
    let auth = p.w.authentication();
    let code = approve(&p.w, &p.member_c(), DEV, "login").await;
    // Refusals of step 4 revoke nothing and keep the code.
    let mut wrong = exchange_input(&code, DEV2, "login");
    assert_code(auth.exchange_code(&wrong).await, Code::AuthCodeInvalid);
    wrong = exchange_input(&code, DEV, "setup-token");
    assert_code(auth.exchange_code(&wrong).await, Code::AuthCodeInvalid);
    wrong = exchange_input(&code, DEV, "login");
    wrong.redirect_uri = Some(LOOPBACK.to_owned());
    assert_code(auth.exchange_code(&wrong).await, Code::AuthCodeInvalid);
    wrong = exchange_input(&code, DEV, "login");
    wrong.code_verifier = Some("x".repeat(43));
    assert_code(auth.exchange_code(&wrong).await, Code::AuthPkceMismatch);
    wrong = exchange_input(&code, DEV, "login");
    wrong.client_id = Some("other".to_owned());
    assert_code(auth.exchange_code(&wrong).await, Code::AuthClientInvalid);
    wrong = exchange_input("plnr_short", DEV, "login");
    assert_code(auth.exchange_code(&wrong).await, Code::ValidationFailed);
    assert_code(
        auth.exchange_code(&exchange_input(
            &format!("plnr_ac_{}", "a".repeat(43)),
            DEV,
            "login",
        ))
        .await,
        Code::AuthCodeInvalid,
    );
    assert_empty(&tokens_of(&p.w, p.member).await);
    // The first use succeeds; the second is refused and revokes the token of the first.
    let issued = auth
        .exchange_code(&exchange_input(&code, DEV, "login"))
        .await
        .expect("first use");
    assert_code(
        auth.exchange_code(&exchange_input(&code, DEV, "login"))
            .await,
        Code::AuthCodeInvalid,
    );
    let token = tokens_of(&p.w, p.member).await[0].clone();
    assert!(token.revoked());
    assert_code(
        auth.authenticate_token(Some(&issued.access_token), Some(DEV))
            .await,
        Code::TokenRevoked,
    );
    let entries = token_entries(&p.w).await;
    assert_eq!(
        entries,
        [
            (
                AuditAction::Create,
                token.id.get(),
                p.member,
                DEV.to_owned()
            ),
            (
                AuditAction::Modify,
                token.id.get(),
                p.member,
                DEV.to_owned()
            ),
        ]
    );
    // A code displayed 10 minutes ago or more is expired.
    let late = approve(&p.w, &p.member_c(), DEV, "login").await;
    p.w.clock.advance(Duration::from_mins(10));
    assert_code(
        auth.exchange_code(&exchange_input(&late, DEV, "login"))
            .await,
        Code::AuthCodeExpired,
    );
}

#[tokio::test]
async fn fr_auth_036_a_deactivated_user_obtains_no_token() {
    let p = Proj::new().await;
    let code = approve(&p.w, &p.viewer_c(), DEV, "login").await;
    p.w.deactivate(p.viewer).await;
    assert_code(
        p.w.authentication()
            .exchange_code(&exchange_input(&code, DEV, "login"))
            .await,
        Code::IdnDeactivated,
    );
    assert_empty(&tokens_of(&p.w, p.viewer).await);
}

#[tokio::test]
async fn fr_auth_048_a_login_revokes_the_replaced_token_and_the_users_logins_on_the_device() {
    let p = Proj::new().await;
    let auth = p.w.authentication();
    // `owner` held the CLI on device DEV; `member` has another login and a setup token there,
    // and a login on DEV2.
    let replaced = cli_login(&p.w, &p.owner_c(), DEV, "login").await;
    let other = cli_login(&p.w, &p.member_c(), DEV, "login").await;
    let setup = cli_login(&p.w, &p.member_c(), DEV, "setup-token").await;
    let elsewhere = cli_login(&p.w, &p.member_c(), DEV2, "login").await;
    let code = approve(&p.w, &p.member_c(), DEV, "login").await;
    let mut input = exchange_input(&code, DEV, "login");
    input.replaced_refresh_token = replaced.refresh_token.clone();
    let new = auth.exchange_code(&input).await.expect("login");
    let state = |issued: &IssuedToken, device: &str| {
        let auth = p.w.authentication();
        let token = issued.access_token.clone();
        let device = device.to_owned();
        async move {
            auth.authenticate_token(Some(&token), Some(&device))
                .await
                .map(|_| ())
        }
    };
    assert_code(state(&replaced, DEV).await, Code::TokenRevoked);
    assert_code(state(&other, DEV).await, Code::TokenRevoked);
    assert!(state(&setup, DEV).await.is_ok(), "a setup token stays");
    assert!(state(&elsewhere, DEV2).await.is_ok(), "other devices stay");
    assert!(state(&new, DEV).await.is_ok());
    // One `modify` `token` per revocation, attributed to the user who logs in, with the token's
    // DEVICE-ID (FR-AUD-016).
    let revocations: Vec<_> = token_entries(&p.w)
        .await
        .into_iter()
        .filter(|e| e.0 == AuditAction::Modify)
        .collect();
    assert_eq!(revocations.len(), 2);
    assert!(revocations.iter().all(|e| e.2 == p.member && e.3 == DEV));
}

#[tokio::test]
async fn fr_auth_039_040_053_070_refresh_rotation_reuse_and_expiry() {
    let p = Proj::new().await;
    let auth = p.w.authentication();
    p.w.clock.set(at("2026-06-15T10:00:00"));
    let first = cli_login(&p.w, &p.member_c(), DEV, "login").await;
    let r1 = first.refresh_token.clone().expect("refresh");
    // Wrong device, then a successful rotation.
    assert_code(
        auth.refresh(&refresh_input(&r1, DEV2)).await,
        Code::DeviceMismatch,
    );
    p.w.clock.set(at("2026-06-20T09:15:00"));
    let second = auth
        .refresh(&refresh_input(&r1, DEV))
        .await
        .expect("refresh");
    let r2 = second.refresh_token.clone().expect("refresh");
    assert_ne!(r1, r2);
    assert_eq!(second.access_expiresdt, at("2026-06-20T17:15:00"));
    assert_eq!(second.expiresdt, at("2026-07-20T09:15:00"));
    let token = tokens_of(&p.w, p.member).await[0].clone();
    assert_eq!(token.refresheddt(), at("2026-06-20T09:15:00"));
    // The previous access credential stops working; the new one works.
    assert_code(
        auth.authenticate_token(Some(&first.access_token), Some(DEV))
            .await,
        Code::TokenInvalid,
    );
    auth.authenticate_token(Some(&second.access_token), Some(DEV))
        .await
        .expect("new access credential");
    // Refreshes are not audited (FR-AUD-016): only the creation so far.
    assert_eq!(token_entries(&p.w).await.len(), 1);
    // Reuse of the replaced credential revokes the whole token (FR-AUTH-053).
    assert_code(
        auth.refresh(&refresh_input(&r1, DEV)).await,
        Code::RefreshReused,
    );
    assert_code(
        auth.authenticate_token(Some(&second.access_token), Some(DEV))
            .await,
        Code::TokenRevoked,
    );
    assert_code(
        auth.refresh(&refresh_input(&r2, DEV)).await,
        Code::TokenRevoked,
    );
    assert_eq!(
        token_entries(&p.w).await.last().map(|e| (e.0, e.2)),
        Some((AuditAction::Modify, p.member))
    );
    // Unknown credential: refused, nothing revoked (FR-AUTH-070).
    assert_code(
        auth.refresh(&refresh_input(&format!("plnr_rt_{}", "b".repeat(43)), DEV))
            .await,
        Code::RefreshInvalid,
    );
    // Expiry: 30 days without use (FR-AUTH-026).
    let other = cli_login(&p.w, &p.owner_c(), DEV2, "login").await;
    p.w.clock.advance(Duration::from_hours(30 * 24));
    assert_code(
        auth.refresh(&refresh_input(
            other.refresh_token.as_deref().expect("refresh"),
            DEV2,
        ))
        .await,
        Code::RefreshExpired,
    );
}

/// FR-AUTH-010, FR-AUTH-040, FR-AUTH-053: a refresh credential, current or replaced, from the
/// device of the token or from another. A replaced one revokes the token from either, once, with
/// the audit entry of FR-AUD-016; a current one from another device changes nothing; and another
/// device is told the same in both cases.
#[tokio::test]
async fn fr_auth_053_a_replaced_refresh_credential_revokes_whatever_the_device() {
    for (replaced, device, answer, revoked) in [
        (false, DEV, None, false),
        (false, DEV2, Some(Code::DeviceMismatch), false),
        (true, DEV, Some(Code::RefreshReused), true),
        (true, DEV2, Some(Code::DeviceMismatch), true),
    ] {
        let what = format!("replaced {replaced}, on {device}");
        let p = Proj::new().await;
        let auth = p.w.authentication();
        let first = cli_login(&p.w, &p.member_c(), DEV, "login").await;
        let r1 = first.refresh_token.clone().expect("refresh");
        let second = auth
            .refresh(&refresh_input(&r1, DEV))
            .await
            .expect("the first refresh");
        let r2 = second.refresh_token.clone().expect("refresh");
        let before = token_entries(&p.w).await;
        let sent = if replaced { &r1 } else { &r2 };
        let result = auth.refresh(&refresh_input(sent, device)).await;
        match answer {
            None => drop(result.expect("refreshed")),
            Some(code) => {
                let error = assert_code(result, code);
                if code == Code::DeviceMismatch {
                    // Nothing in it tells a replaced credential from a current one.
                    assert_eq!(error.requirement(), Some("FR-AUTH-010"), "{what}");
                    assert_eq!(
                        error.detail(),
                        "The DEVICE-ID differs from the token's device.",
                        "{what}"
                    );
                    assert_eq!(error.extension(), None, "{what}");
                }
            }
        }
        let token = tokens_of(&p.w, p.member).await[0].clone();
        assert_eq!(token.revoked(), revoked, "{what}");
        let entries = token_entries(&p.w).await.split_off(before.len());
        let expected = if revoked {
            vec![(
                AuditAction::Modify,
                token.id.get(),
                p.member,
                DEV.to_owned(),
            )]
        } else {
            Vec::new()
        };
        assert_eq!(entries, expected, "{what}");

        // Presented again: refused, and the token is revoked once.
        if revoked {
            let again = match device {
                DEV => Code::TokenRevoked,
                _ => Code::DeviceMismatch,
            };
            assert_code(auth.refresh(&refresh_input(&r1, device)).await, again);
            assert_code(
                auth.refresh(&refresh_input(&r2, DEV)).await,
                Code::TokenRevoked,
            );
            assert_eq!(token_entries(&p.w).await.len(), before.len() + 1, "{what}");
        }
    }
}

#[tokio::test]
async fn fr_auth_059_a_setup_token_lives_365_days_without_refresh() {
    let p = Proj::new().await;
    p.w.clock.set(at("2026-01-01T00:00:00"));
    let setup = cli_login(&p.w, &p.member_c(), DEV, "setup-token").await;
    assert!(setup.access_token.starts_with("plnr_st_"));
    assert_eq!(setup.refresh_token, None);
    assert_eq!(setup.expiresdt, at("2027-01-01T00:00:00"));
    assert_eq!(setup.access_expiresdt, setup.expiresdt);
    let auth = p.w.authentication();
    p.w.clock.set(at("2026-12-31T23:59:59"));
    auth.authenticate_token(Some(&setup.access_token), Some(DEV))
        .await
        .expect("still valid");
    p.w.clock.set(at("2027-01-01T00:00:00"));
    assert_code(
        auth.authenticate_token(Some(&setup.access_token), Some(DEV))
            .await,
        Code::TokenExpired,
    );
}

#[tokio::test]
async fn fr_auth_004_028_044_token_list_and_website_revocation() {
    let p = Proj::new().await;
    let auth = p.w.authentication();
    let login_token = cli_login(&p.w, &p.member_c(), DEV, "login").await;
    cli_login(&p.w, &p.member_c(), DEV2, "setup-token").await;
    let page = auth
        .list_tokens(&p.member_c(), &PageInput::default())
        .await
        .expect("list");
    assert_eq!(page.items.len(), 2);
    assert!(page.items.iter().all(|v| v.can_revoke && !v.revoked));
    // The newest first when no order is given; the order given is kept (FR-AUTH-072).
    let (setup_view, login_view) = (&page.items[0], &page.items[1]);
    assert!(setup_view.id > login_view.id);
    for (order, first, last) in [
        ("asc", login_view, setup_view),
        ("desc", setup_view, login_view),
    ] {
        let given = auth
            .list_tokens(&p.member_c(), &page_input(None, None, Some(order)))
            .await
            .expect("list");
        assert_eq!(given.items, [first.clone(), last.clone()], "{order}");
    }
    let first = auth
        .list_tokens(&p.member_c(), &page_input(None, Some("1"), None))
        .await
        .expect("list");
    assert_eq!(first.items, std::slice::from_ref(setup_view));
    assert_eq!((first.total, first.order), (2, None));
    assert_eq!(login_view.kind, TokenKind::Login);
    assert!(login_view.last_use.is_some());
    assert_eq!(setup_view.kind, TokenKind::SetupToken);
    assert_eq!(setup_view.last_use, None, "a setup token shows no last use");
    // Another user's token is indistinguishable from an absent one.
    assert_code(
        auth.revoke_token(&p.owner_c(), setup_view.id.get()).await,
        Code::NotFound,
    );
    let view = auth
        .revoke_token(&p.member_c(), setup_view.id.get())
        .await
        .expect("revoke");
    assert!(view.revoked && !view.can_revoke);
    assert_eq!(
        token_entries(&p.w).await.last().cloned(),
        Some((
            AuditAction::Modify,
            setup_view.id.get(),
            p.member,
            DEV2.to_owned()
        ))
    );
    assert_rule(
        auth.revoke_token(&p.member_c(), setup_view.id.get()).await,
        Code::AuthAlreadyRevoked,
        "FR-AUTH-028",
    );
    // The list holds the active tokens only.
    let page = auth
        .list_tokens(&p.member_c(), &PageInput::default())
        .await
        .expect("list");
    assert_eq!((page.items.len(), page.total), (1, 1));
    auth.authenticate_token(Some(&login_token.access_token), Some(DEV))
        .await
        .expect("the other token still works");
}

#[tokio::test]
async fn fr_auth_042_064_me_and_logout() {
    let p = Proj::new().await;
    let auth = p.w.authentication();
    let issued = cli_login(&p.w, &p.member_c(), DEV, "login").await;
    let caller = auth
        .authenticate_token(Some(&issued.access_token), Some(DEV))
        .await
        .expect("valid");
    let me = auth.me(&caller).await.expect("me");
    assert_eq!(me.user.id, p.member);
    assert_eq!(me.user.name.as_deref(), Some("member"));
    assert_eq!(me.user.email, None);
    assert_eq!(me.token.kind, TokenKind::Login);
    assert_eq!(me.token.deviceid.as_str(), DEV);
    assert_eq!(me.token.access_expiresdt, issued.access_expiresdt);
    assert_code(auth.me(&p.member_c()).await, Code::Forbidden);
    auth.revoke_own_token(&caller).await.expect("logout");
    assert_code(
        auth.authenticate_token(Some(&issued.access_token), Some(DEV))
            .await,
        Code::TokenRevoked,
    );
    assert_code(
        auth.refresh(&refresh_input(
            issued.refresh_token.as_deref().expect("refresh"),
            DEV,
        ))
        .await,
        Code::TokenRevoked,
    );
    assert_eq!(
        token_entries(&p.w)
            .await
            .last()
            .map(|e| (e.0, e.2, e.3.clone())),
        Some((AuditAction::Modify, p.member, DEV.to_owned()))
    );
    assert_code(auth.revoke_own_token(&caller).await, Code::TokenRevoked);
    assert_code(auth.revoke_own_token(&p.member_c()).await, Code::Forbidden);
}

#[tokio::test]
async fn security_credentials_malformed_or_wrong_type_refused_without_repository_call() {
    let p = Proj::new().await;
    p.w.tokens
        .fail_next(DataError::Other("must not be called".into()));
    let auth = p.w.authentication();
    for bearer in [
        "plnr_short".to_owned(),
        format!("plnr_{}", "a".repeat(43)),
        format!("plnr_rt_{}", "a".repeat(43)),
        format!("plnr_ac_{}", "a".repeat(43)),
    ] {
        assert_code(
            auth.authenticate_token(Some(&bearer), Some(DEV)).await,
            Code::TokenInvalid,
        );
    }
    // The queued fault is still there: the repository was not called.
    assert_code(
        auth.authenticate_token(Some(&format!("plnr_at_{}", "a".repeat(43))), Some(DEV))
            .await,
        Code::Internal,
    );
    assert_code(
        auth.authenticate_token(Some(&format!("plnr_at_{}", "a".repeat(43))), Some(DEV))
            .await,
        Code::TokenInvalid,
    );
    assert_code(
        auth.authenticate_token(None, Some(DEV)).await,
        Code::TokenMissing,
    );
}

#[tokio::test]
async fn fr_auth_024_045_token_caller_refused_on_website_only_operations() {
    let p = Proj::new().await;
    let token: Caller = p.token_c(p.admin).await;
    let auth = p.w.authentication();
    assert_code(auth.logout(&token).await, Code::Forbidden);
    assert_code(
        auth.list_tokens(&token, &PageInput::default()).await,
        Code::Forbidden,
    );
    assert_code(auth.revoke_token(&token, 1).await, Code::Forbidden);
    let identity = p.w.identity();
    assert_code(
        identity
            .list_users(&token, &PlanningListInput::default())
            .await,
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
async fn fr_auth_052_070_purge_of_expired_codes_and_old_replaced_credentials() {
    let p = Proj::new().await;
    p.w.clock.set(at("2026-06-01T00:00:00"));
    let issued = cli_login(&p.w, &p.member_c(), DEV, "login").await;
    approve(&p.w, &p.member_c(), DEV, "login").await;
    p.w.authentication()
        .refresh(&refresh_input(
            issued.refresh_token.as_deref().expect("refresh"),
            DEV,
        ))
        .await
        .expect("refresh");
    p.w.clock.set(at("2026-07-01T00:00:00"));
    p.w.maintenance(Duration::from_secs(1))
        .purge_login_credentials()
        .await
        .expect("purge");
    assert_eq!(codes_count(&p.w).await, 0, "both codes expired");
    // The replaced credential, issued 30 days ago, is gone: its reuse is now unknown and
    // revokes nothing (FR-AUTH-070).
    assert_code(
        p.w.authentication()
            .refresh(&refresh_input(
                issued.refresh_token.as_deref().expect("refresh"),
                DEV,
            ))
            .await,
        Code::RefreshInvalid,
    );
    assert!(!tokens_of(&p.w, p.member).await[0].revoked());
}

async fn codes_count(w: &World) -> usize {
    use planner_data::repositories::AuthCodeFilter;
    w.codes
        .list(
            None,
            &CentralScope,
            &AuthCodeFilter::default(),
            &PageRequest {
                offset: 0,
                limit: 200,
                order: Order::Asc,
            },
        )
        .await
        .expect("codes")
        .items
        .len()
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

/// FR-IDN-021, FR-IDN-031: the business layer chooses the name that a search shows, as everywhere:
/// `displayname`, else `name`, else none.
#[tokio::test]
async fn fr_idn_021_a_search_shows_the_name_of_the_profile() {
    let p = Proj::new().await;
    let set = async |user: planner_domain::ids::UserId, displayname: &str| {
        let patch = ProfilePatch {
            displayname: Some(Some(displayname.to_owned())),
            ..ProfilePatch::default()
        };
        p.w.identity()
            .update_own_profile(&session(user), &patch)
            .await
            .expect("profile")
    };
    let shown = async || {
        let access = p.w.access();
        let found = access.search_users(&p.admin_c(), "owner").await;
        let items = found.expect("search").items;
        items
            .into_iter()
            .find(|user| user.id == p.owner)
            .expect("the owner")
    };
    let name = shown().await.display.expect("a name");
    let changed = set(p.owner, "Chosen").await;
    assert_eq!(changed.user.display.as_deref(), Some("Chosen"));
    assert_ne!(name, "Chosen");
    assert_eq!(shown().await, changed.user);
}

/// security.md, Pre-login cookie: the lifetime given for the cookie is that of its content.
#[tokio::test]
async fn security_pre_login_cookie_lives_as_long_as_its_content() {
    let w = World::new();
    let identity = w.identity();
    let started = identity.login_start(None).await.expect("start");
    let state = state_of(&started.prelogin);
    let input = callback(&started.prelogin, Some(&state), Some("code"));
    w.clock
        .advance(Duration::from_secs(u64::from(started.max_age)));
    assert_code(
        identity.login_callback(&input).await,
        Code::AuthLoginInvalid,
    );
    assert_eq!(started.max_age, 600);
}

/// BR-IDN-002, FR-IDN-035: the state and the free text, over the name to display and the `email`,
/// alone and together; the counts under the filter without its state; `email` and photo in the view;
/// the order by name both ways, a user without a name included.
#[tokio::test]
async fn br_idn_002_the_user_list_is_filtered_and_counted() {
    use EmptyPlanningList::Filter;
    let p = Proj::new().await;
    let new = planner_domain::entities::NewUser::from_idp(
        IdpSubject::new("jose").expect("subject"),
        Some("José Ribeiro"),
        Some("jr@example.com"),
        false,
    );
    let jose = planner_data::capabilities::ICreateRepository::create(
        &p.w.users,
        None,
        &CentralScope,
        &new,
    )
    .await
    .expect("user");
    p.w.deactivate(jose).await;
    let nameless = planner_domain::entities::NewUser::from_idp(
        IdpSubject::new("nameless").expect("subject"),
        None,
        None,
        false,
    );
    let nameless = planner_data::capabilities::ICreateRepository::create(
        &p.w.users,
        None,
        &CentralScope,
        &nameless,
    )
    .await
    .expect("user");
    let unit = p.w.identity();
    let admin = p.admin_c();
    let list =
        async |input: &PlanningListInput| unit.list_users(&admin, input).await.expect("the users");
    let ids = |view: &UserListView| -> Vec<UserId> {
        view.page.items.iter().map(|row| row.user.id).collect()
    };

    // admin, José Ribeiro, member, outsider, owner, User #<id>, viewer.
    let every = vec![
        p.admin, jose, p.member, p.outsider, p.owner, nameless, p.viewer,
    ];
    let active: Vec<UserId> = every.iter().copied().filter(|id| *id != jose).collect();
    let by_id = format!("#{jose}", jose = jose.get());
    for (filter, found, counts) in [
        (&[][..], every.clone(), [6, 1, 7]),
        (&[("state", "active")], active, [6, 1, 7]),
        (&[("state", "deactivated")], vec![jose], [6, 1, 7]),
        (&[("search", " JOSE ")], vec![jose], [0, 1, 1]),
        (&[("search", "example")], vec![jose], [0, 1, 1]),
        (
            &[("search", "e"), ("state", "active")],
            vec![p.member, p.outsider, p.owner, p.viewer],
            [4, 1, 5],
        ),
        (
            &[("search", "jose"), ("state", "active")],
            vec![],
            [0, 1, 1],
        ),
        (&[("search", by_id.as_str())], vec![jose], [0, 1, 1]),
        (&[("search", "#16777216")], vec![], [0, 0, 0]),
        (&[("search", " ")], every.clone(), [6, 1, 7]),
    ] {
        let view = list(&filtered(filter)).await;
        assert_eq!(ids(&view), found, "{filter:?}");
        assert_eq!(view.page.total as usize, found.len(), "{filter:?}");
        assert_eq!(
            [view.active, view.deactivated, view.all],
            counts,
            "{filter:?}"
        );
        assert_eq!(view.empty, found.is_empty().then_some(Filter), "{filter:?}");
    }
    let view = list(&filtered(&[("state", "deactivated"), ("search", " Jose")])).await;
    assert_eq!(view.state, Some(UserState::Deactivated));
    assert_eq!(view.search.as_deref(), Some("Jose"));
    let row = &view.page.items[0];
    assert_eq!(row.email.as_deref(), Some("jr@example.com"));
    assert!(row.is_deactivated && !row.has_photo);

    let mut backwards = every;
    backwards.reverse();
    let page = page_input(Some("2"), Some("3"), Some("desc"));
    let view = list(&list_input(&[], page)).await;
    assert_eq!(ids(&view), backwards[2..5]);
    assert_eq!((view.page.total, view.all), (7, 7));
}

/// FR-IDN-035, FR-SPR-039: the refusals of the filter of the users, and who reads the list.
#[tokio::test]
async fn fr_idn_035_the_refusals_of_the_user_list() {
    let p = Proj::new().await;
    let unit = p.w.identity();
    for value in ["Active", "removed", ""] {
        let input = filtered(&[("state", value)]);
        let (entries, detail) = filter_refusal(unit.list_users(&p.admin_c(), &input).await);
        assert_eq!(
            entries,
            [(
                "state".to_owned(),
                FieldCode::Malformed,
                "FR-IDN-035",
                Some(value.to_owned())
            )]
        );
        assert!(detail.contains("active, deactivated"), "{detail}");
    }
    let input = filtered(&[
        ("state", "active"),
        ("state", "deactivated"),
        ("search", "a"),
        ("search", "b"),
    ]);
    let (entries, _) = filter_refusal(unit.list_users(&p.admin_c(), &input).await);
    let single = |field: &str| (field.to_owned(), FieldCode::SingleValue, "FR-IDN-035", None);
    assert_eq!(entries, [single("state"), single("search")]);
    // The permission before the filter.
    let wrong = filtered(&[("role", "owner")]);
    for caller in [p.owner_c(), p.token_c(p.admin).await] {
        assert_code(unit.list_users(&caller, &wrong).await, Code::Forbidden);
    }
    let (entries, _) = filter_refusal(unit.list_users(&p.admin_c(), &wrong).await);
    assert_eq!(entries[0].1, FieldCode::UnknownField);
}
