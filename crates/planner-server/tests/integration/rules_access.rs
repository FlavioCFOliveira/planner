//! Rule tests of projects, membership, users, tokens and audit through the real server
//! (testing.md › Integration tests, Rules, Search, Privileges; actors-and-roles.md,
//! users-and-identity.md, multi-project.md, cli-authentication.md, audit-log.md; web-api.md ›
//! Status mapping, Business-rule codes, User search; security.md › Authorisation;
//! data-integrity-and-concurrency.md › Project provisioning and deletion, Other composite
//! operations).
//!
//! WEBSITE-only operations (projects, administrators, profiles, tokens, the central audit log)
//! are reached through the built `IServices` with a session `Caller`, as no `/api/v1` route
//! exists for them (W5); token rules, the user read and the response bodies go over HTTP.
//! Expired tokens are backdated rows (T10). Every test name cites the requirements it proves.

#![allow(
    clippy::too_many_lines,
    reason = "a rule test walks its acceptance scenarios end to end"
)]

use crate::{rules_support, support};

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{
    MemberPatch, NewCommentInput, NewMemberInput, NewProjectInput, PageInput, PhotoInput,
    PlanningListInput, ProfilePatch, ProjectSettingsPatch, UserInput, UserSearchResult,
    WorkItemPatch,
};
use planner_business_contracts::error::{BusinessError, Code, FieldCode};
use planner_business_contracts::services::access::IAccessService;
use planner_business_contracts::services::audit::IAuditService;
use planner_business_contracts::services::authentication::IAuthenticationService;
use planner_business_contracts::services::comments::ICommentService;
use planner_business_contracts::services::identity::IIdentityService;
use planner_business_contracts::services::maintenance::IMaintenanceService;
use planner_business_contracts::services::projects::IProjectService;
use planner_business_contracts::services::registry::IServices;
use planner_business_contracts::services::work_items::IWorkItemService;
use planner_testkit::fixtures::database_exists;
use rules_support::{
    Actor, Env, PROJECT, assert_code, assert_field, assert_problem, json, keys, named,
};
use serde_json::{Value, json};
use support::{Method, NewToken, NewUser, TokenFixture};

// ---- helpers -------------------------------------------------------------------------------

async fn add(
    env: &Env,
    caller: &Caller,
    project: &str,
    user: u32,
    role: &str,
) -> Result<(), BusinessError> {
    env.services()
        .access()
        .add_member(
            caller,
            project,
            &NewMemberInput {
                user: Some(UserInput::from(user)),
                role: Some(role.to_owned()),
            },
        )
        .await
        .map(|_| ())
}

async fn set_role(
    env: &Env,
    caller: &Caller,
    project: &str,
    user: u32,
    role: &str,
) -> Result<(), BusinessError> {
    env.services()
        .access()
        .update_member(
            caller,
            project,
            &UserInput::from(user),
            &MemberPatch {
                role: Some(Some(role.to_owned())),
            },
        )
        .await
        .map(|_| ())
}

async fn members(env: &Env, project: &str) -> Vec<(u32, &'static str)> {
    let page = env
        .services()
        .access()
        .list_members(&env.admin.caller, project, &PlanningListInput::default())
        .await
        .expect("list members")
        .page;
    let mut members: Vec<_> = page
        .items
        .iter()
        .map(|m| (m.user.id.get(), m.role.as_str()))
        .collect();
    members.sort_unstable();
    members
}

async fn create_project(env: &Env, name: &str, owners: &[u32]) -> Result<(), BusinessError> {
    env.services()
        .projects()
        .create_project(
            &env.admin.caller,
            &NewProjectInput {
                name: Some(name.to_owned()),
                owners: owners.iter().map(ToString::to_string).collect(),
            },
        )
        .await
        .map(|_| ())
}

/// A 2×2 RGB PNG (valid chunks and CRCs), a photo the server accepts (FR-IDN-006).
const TWO_PIXEL_PNG: [u8; 74] = [
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x02, 0x08, 0x02, 0x00, 0x00, 0x00, 0xfd, 0xd4, 0x9a,
    0x73, 0x00, 0x00, 0x00, 0x11, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0xf8, 0xcf, 0xc0, 0xc0,
    0xf0, 0x1f, 0x8c, 0x80, 0x18, 0x00, 0x1d, 0xf0, 0x03, 0xfd, 0xd3, 0xd0, 0x7d, 0x26, 0x00, 0x00,
    0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

const DEVICE: &str = "AbCdEfGhIjKlMnOpQrStUvWx";
const OTHER_DEVICE: &str = "ZyXwVuTsRqPoNmLkJiHgFeDc";

async fn status_of(
    env: &Env,
    method: Method,
    path: &str,
    token: &TokenFixture,
    body: Option<Value>,
) -> (u16, Value) {
    let mut request = env.server.client().api(method, path, token);
    if let Some(body) = body {
        request = request.json(&body);
    }
    let (status, body) = json(request.send().await.expect("request")).await;
    (status.as_u16(), body)
}

/// Asserts a role refusal problem of FR-ACC-024 (W18, web-api.md Role refusals): 403
/// `FORBIDDEN`, requirement FR-ACC-024, `caller_role` (`null` without a role, present either
/// way) and `required_role`.
#[track_caller]
fn assert_role_problem(status: u16, body: &Value, caller_role: Option<&str>, required: &str) {
    assert_eq!(status, 403, "{body}");
    assert_eq!(body["code"], "FORBIDDEN", "{body}");
    assert_eq!(body["requirement"], "FR-ACC-024", "{body}");
    assert!(
        body.as_object()
            .is_some_and(|o| o.contains_key("caller_role")),
        "{body}"
    );
    assert_eq!(body["caller_role"], json!(caller_role), "{body}");
    assert_eq!(body["required_role"], required, "{body}");
}

async fn search_project(
    env: &Env,
    caller: &Caller,
    q: &str,
) -> Result<UserSearchResult, BusinessError> {
    env.services()
        .access()
        .search_project_users(caller, PROJECT, q)
        .await
}

fn ids(result: &UserSearchResult) -> Vec<u32> {
    result.items.iter().map(|u| u.id.get()).collect()
}

fn user(
    subject: &str,
    name: Option<&str>,
    displayname: Option<&str>,
    email: Option<&str>,
) -> NewUser {
    let mut user = NewUser::new(subject);
    user.name = name.map(str::to_owned);
    user.displayname = displayname.map(str::to_owned);
    user.email = email.map(str::to_owned);
    user
}

// ---- membership ----------------------------------------------------------------------------

/// FR-ACC-014 / `ACC_LAST_OWNER`: the only owner cannot demote themselves, nor can an
/// administrator remove them; with two owners one demotes themselves. FR-ACC-001, FR-ACC-002,
/// FR-ACC-009: the owner adds, re-roles and removes members, each audited in the central log
/// (`create`/`modify`/`delete` `role`, FR-AUD-007); a `member` cannot. FR-ACC-002 /
/// `ACC_ALREADY_MEMBER`, FR-ACC-023 / `NOT_FOUND` with `user_id` (an id of no user, never logged
/// in), FR-ACC-022 / `ACC_USER_DEACTIVATED` (also as the owner of a new project). FR-ACC-015: a project without an
/// owner is refused.
#[tokio::test(flavor = "multi_thread")]
async fn fr_acc_001_002_009_014_015_018_022_membership_rules() {
    let env = Env::start().await;
    let owner = &env.owner.caller;
    let error = assert_code(
        set_role(&env, owner, PROJECT, env.owner.id, "member").await,
        Code::AccLastOwner,
    );
    assert_eq!(error.requirement(), Some("FR-ACC-014"));
    assert_code(
        env.services()
            .access()
            .remove_member(&env.admin.caller, PROJECT, &UserInput::from(env.owner.id))
            .await,
        Code::AccLastOwner,
    );

    let second = env.actor(named("owner-2", "Otto Owner")).await;
    let since = env.platform_audit().await.len();
    add(&env, owner, PROJECT, second.id, "owner")
        .await
        .expect("second owner");
    set_role(&env, owner, PROJECT, env.owner.id, "member")
        .await
        .expect("two owners: demote self");
    let central = env.platform_audit().await.split_off(since);
    assert_eq!(
        central
            .iter()
            .map(|e| (e.action, e.entity))
            .collect::<Vec<_>>(),
        [("create", "role"), ("modify", "role")]
    );
    assert_eq!(members(&env, PROJECT).await, {
        let mut m = vec![
            (env.owner.id, "member"),
            (env.member.id, "member"),
            (env.viewer.id, "viewer"),
            (second.id, "owner"),
        ];
        m.sort_unstable();
        m
    });

    let newcomer = env.actor(named("new-1", "Nina New")).await;
    assert_code(
        add(&env, &env.member.caller, PROJECT, newcomer.id, "viewer").await,
        Code::Forbidden,
    );
    // FR-ACC-025: refused whatever the role requested, naming the role held, which stays.
    for requested in ["viewer", "member"] {
        let error = assert_code(
            add(&env, &second.caller, PROJECT, env.member.id, requested).await,
            Code::AccAlreadyMember,
        );
        assert_eq!(error.requirement(), Some("FR-ACC-025"));
        assert_eq!(
            error.extension(),
            Some(
                &planner_business_contracts::error::ErrorExtension::CurrentRole(
                    planner_domain::enums::Role::Member
                )
            )
        );
    }
    // FR-ACC-024 first: a `member` adding a user who holds a role gets the role refusal.
    let error = assert_code(
        add(&env, &env.member.caller, PROJECT, env.viewer.id, "member").await,
        Code::Forbidden,
    );
    assert_eq!(error.requirement(), Some("FR-ACC-024"));
    let error = assert_code(
        add(&env, &second.caller, PROJECT, 999_999, "viewer").await,
        Code::NotFound,
    );
    assert_eq!(error.requirement(), Some("FR-ACC-023"));
    assert_eq!(
        error.extension(),
        Some(&planner_business_contracts::error::ErrorExtension::UserId(
            999_999
        ))
    );
    let gone = env
        .server
        .insert_user(&NewUser::new("gone-1").deactivated())
        .await;
    let error = assert_code(
        add(&env, &second.caller, PROJECT, gone, "member").await,
        Code::AccUserDeactivated,
    );
    assert_eq!(error.requirement(), Some("FR-ACC-022"));
    assert_code(
        create_project(&env, "with_gone", &[gone]).await,
        Code::AccUserDeactivated,
    );
    assert_field(
        create_project(&env, "ownerless", &[]).await,
        "owners",
        FieldCode::Required,
    );

    let since = env.platform_audit().await.len();
    env.services()
        .access()
        .remove_member(&second.caller, PROJECT, &UserInput::from(env.viewer.id))
        .await
        .expect("remove");
    let central = env.platform_audit().await.split_off(since);
    assert_eq!(
        central
            .iter()
            .map(|e| (e.action, e.entity))
            .collect::<Vec<_>>(),
        [("delete", "role")]
    );

    env.stop().await;
}

/// FR-ACC-007, FR-ACC-011, FR-ACC-013: an administrator grants administrator status; several
/// administrators coexist; an administrator removes their own status. FR-ACC-016 /
/// `ACC_LAST_ADMIN`: the only administrator cannot remove their own status, nor can the only
/// active one beside a deactivated administrator. FR-IDN-020: the last active administrator is
/// not deactivated. FR-AUD-007: administrator status changes are `modify` `user` entries.
#[tokio::test(flavor = "multi_thread")]
async fn fr_acc_007_011_013_016_fr_idn_020_administrators() {
    let env = Env::start().await;
    let access = env.services().access();
    let admin = &env.admin.caller;
    let error = assert_code(
        access.remove_admin(admin, env.admin.id).await,
        Code::AccLastAdmin,
    );
    assert_eq!(error.requirement(), Some("FR-ACC-016"));
    env.server
        .insert_user(&NewUser::new("old-admin").admin().deactivated())
        .await;
    assert_code(
        access.remove_admin(admin, env.admin.id).await,
        Code::AccLastAdmin,
    );
    assert_code(
        env.services()
            .identity()
            .deactivate_user(admin, env.admin.id)
            .await,
        Code::AccLastAdmin,
    );

    // A non-administrator cannot grant.
    assert_code(
        access.grant_admin(&env.owner.caller, env.member.id).await,
        Code::Forbidden,
    );
    let since = env.platform_audit().await.len();
    let granted = access
        .grant_admin(admin, env.owner.id)
        .await
        .expect("grant");
    assert!(granted.is_admin);
    assert_eq!(
        keys(&env.platform_audit().await.split_off(since)),
        [("modify", "user", env.owner.id)]
    );
    access
        .remove_admin(admin, env.admin.id)
        .await
        .expect("two administrators: remove own");
    // The central log is now read by the new administrator.
    let central = env
        .services()
        .audit()
        .platform_audit(
            &env.owner.caller,
            &PlanningListInput {
                page: PageInput {
                    limit: Some("200".to_owned()),
                    offset: None,
                    page: None,
                    order: Some("desc".to_owned()),
                },
                ..PlanningListInput::default()
            },
        )
        .await
        .expect("the new administrator reads the central log");
    let last = &central.page.items[0].entry;
    assert_eq!(
        (
            last.action().as_str(),
            last.entity().as_str(),
            last.entityid()
        ),
        ("modify", "user", env.admin.id)
    );
    // The former administrator lost the platform operations.
    assert_code(
        env.services()
            .audit()
            .platform_audit(admin, &PlanningListInput::default())
            .await,
        Code::Forbidden,
    );
    env.stop().await;
}

/// FR-IDN-010, FR-IDN-012, BR-AUTH-004, FR-AUD-014: deactivating a user with two tokens and roles
/// in two projects revokes both tokens, removes both roles and writes five central entries; the
/// tokens are then refused (401 `TOKEN_REVOKED`) and the sessions are gone (FR-IDN-014).
/// FR-IDN-013: the audit entries of the user keep their attribution. FR-IDN-028 /
/// `IDN_ALREADY_DEACTIVATED`; FR-IDN-015, FR-IDN-016: reactivation restores no role and no token;
/// FR-IDN-029 / `IDN_NOT_DEACTIVATED`. FR-IDN-018 / `ACC_LAST_OWNER`: the last owner of a project
/// is not deactivated. FR-IDN-019: a deactivated administrator keeps the status. FR-IDN-011: no
/// operation deletes a user.
#[tokio::test(flavor = "multi_thread")]
async fn fr_idn_010_to_019_028_029_br_auth_004_deactivation() {
    let env = Env::start().await;
    let identity = env.services().identity();
    let admin = &env.admin.caller;
    env.server
        .create_project(&env.admin.session, "q", &[env.owner.id])
        .await;
    let target = env.actor(named("target-1", "Tess Target")).await;
    env.add_member(target.id, "member").await;
    add(&env, &env.owner.caller, "q", target.id, "viewer")
        .await
        .expect("role in q");
    let first = env.server.token(target.id).await;
    let second = env.server.token(target.id).await;
    let (status, body) = status_of(
        &env,
        Method::POST,
        &format!("/api/v1/projects/{PROJECT}/workitems"),
        &first,
        Some(json!({"kind": "task", "title": "t", "desc": "d"})),
    )
    .await;
    assert_eq!(status, 201, "{body}");
    let wi = u32::try_from(body["id"].as_u64().expect("id")).expect("u32");

    let since = env.platform_audit().await.len();
    let view = identity
        .deactivate_user(admin, target.id)
        .await
        .expect("deactivate");
    assert!(view.is_deactivated);
    let central = env.platform_audit().await.split_off(since);
    assert_eq!(central.len(), 5, "{central:?}");
    let mut kinds: Vec<_> = central.iter().map(|e| (e.action, e.entity)).collect();
    kinds.sort_unstable();
    assert_eq!(
        kinds,
        [
            ("delete", "role"),
            ("delete", "role"),
            ("modify", "token"),
            ("modify", "token"),
            ("modify", "user")
        ]
    );
    assert!(
        central
            .iter()
            .any(|e| e.key() == ("modify", "user", target.id))
    );
    assert!(
        !members(&env, PROJECT)
            .await
            .iter()
            .any(|(id, _)| *id == target.id)
    );
    assert!(
        !members(&env, "q")
            .await
            .iter()
            .any(|(id, _)| *id == target.id)
    );
    for token in [&first, &second] {
        let (status, body) = status_of(&env, Method::GET, "/api/v1/projects", token, None).await;
        assert_problem(
            support::StatusCode::from_u16(status).expect("status"),
            &body,
            401,
            "TOKEN_REVOKED",
        );
    }
    let session = env
        .services()
        .authentication()
        .authenticate_session(Some(&target.session.cookie))
        .await
        .expect("authenticate");
    assert!(session.is_none(), "FR-IDN-014: the session is deleted");

    // FR-IDN-013: the entry of the Work Item still names the user.
    let entries = env.audit().await;
    let created = entries
        .iter()
        .find(|e| e.key() == ("create", "workitem", wi))
        .expect("entry");
    assert_eq!(created.user, target.id);
    assert_eq!(created.deviceid, first.device_id);

    assert_code(
        identity.deactivate_user(admin, target.id).await,
        Code::IdnAlreadyDeactivated,
    );
    let view = identity
        .reactivate_user(admin, target.id)
        .await
        .expect("reactivate");
    assert!(!view.is_deactivated);
    assert!(
        !members(&env, PROJECT)
            .await
            .iter()
            .any(|(id, _)| *id == target.id),
        "FR-IDN-016"
    );
    let (status, _) = status_of(&env, Method::GET, "/api/v1/projects", &first, None).await;
    assert_eq!(status, 401, "FR-IDN-016: tokens stay revoked");
    assert_code(
        identity.reactivate_user(admin, target.id).await,
        Code::IdnNotDeactivated,
    );

    let error = assert_code(
        identity.deactivate_user(admin, env.owner.id).await,
        Code::AccLastOwner,
    );
    assert_eq!(error.requirement(), Some("FR-IDN-018"));

    let other_admin = env.actor(NewUser::new("admin-2").admin()).await;
    let view = identity
        .deactivate_user(admin, other_admin.id)
        .await
        .expect("deactivate admin");
    assert!(view.is_admin && view.is_deactivated, "FR-IDN-019");

    env.stop().await;
}

/// FR-IDN-014, FR-AUTH-036, security.md › Authorisation: a deactivated user cannot authorise a
/// CLI login, and a token of a deactivated user (a row left behind) is refused for every
/// operation with 403 `FORBIDDEN`.
#[tokio::test(flavor = "multi_thread")]
async fn fr_idn_014_deactivated_user_issues_nothing_and_acts_on_nothing() {
    let env = Env::start().await;
    let target = env.actor(named("target-1", "Tess Target")).await;
    env.add_member(target.id, "member").await;
    env.services()
        .identity()
        .deactivate_user(&env.admin.caller, target.id)
        .await
        .expect("deactivate");

    // A session row and a token row written after the deactivation.
    let session = env.server.session(target.id).await;
    let refused = env
        .server
        .client()
        .web_form(
            Method::POST,
            "/oauth/authorize",
            &session,
            &[
                ("response_type", "code"),
                ("client_id", "planner"),
                ("redirect_uri", &pasted()),
                ("code_challenge", CHALLENGE),
                ("code_challenge_method", "S256"),
                ("state", &"q".repeat(43)),
                ("device_id", DEVICE),
                ("token_kind", "login"),
                ("decision", "approve"),
            ],
        )
        .send()
        .await
        .expect("POST /oauth/authorize");
    let status = refused.status().as_u16();
    assert!(status == 401 || status == 403, "consent refused: {status}");
    let leftover = env.server.insert_token(&NewToken::new(target.id)).await;
    let (status, body) = status_of(&env, Method::GET, "/api/v1/projects", &leftover, None).await;
    assert_problem(
        support::StatusCode::from_u16(status).expect("status"),
        &body,
        403,
        "FORBIDDEN",
    );
    let (status, body) = status_of(
        &env,
        Method::GET,
        &format!("/api/v1/users/{}", env.owner.id),
        &leftover,
        None,
    )
    .await;
    assert_problem(
        support::StatusCode::from_u16(status).expect("status"),
        &body,
        403,
        "FORBIDDEN",
    );
    env.stop().await;
}

// ---- projects ------------------------------------------------------------------------------

/// FR-PRJ-005: `web_app2` is accepted; `2web`, `Web` and `web-app` are refused. FR-PRJ-006: a
/// second `web` is refused (409). FR-PRJ-002, FR-PRJ-008, FR-ACC-010, FR-AUD-007: an
/// administrator creates a project, its database exists, the central log holds `create`
/// `project` and `create` `role` per owner; a non-administrator cannot create or delete.
/// FR-PRJ-007: no rename (an API `name` member is refused). FR-PRJ-010, FR-ACC-008, FR-AUD-015:
/// a `member` cannot edit `desc`, an `owner` can, with a project-log `modify` `project` entry and
/// no central entry. BR-PRJ-001: Work Item ids are per project.
#[tokio::test(flavor = "multi_thread")]
async fn fr_prj_001_to_008_010_br_prj_001_project_creation_and_settings() {
    let env = Env::start().await;
    let since = env.platform_audit().await.len();
    create_project(&env, "web_app2", &[env.owner.id, env.member.id])
        .await
        .expect("web_app2");
    let central = env.platform_audit().await.split_off(since);
    let mut kinds: Vec<_> = central.iter().map(|e| (e.action, e.entity)).collect();
    kinds.sort_unstable();
    assert_eq!(
        kinds,
        [
            ("create", "project"),
            ("create", "role"),
            ("create", "role")
        ]
    );
    assert!(
        database_exists(env.server.db(), "planner_web_app2").await,
        "FR-PRJ-002"
    );
    for name in ["2web", "Web", "web-app"] {
        assert_field(
            create_project(&env, name, &[env.owner.id]).await,
            "name",
            FieldCode::Malformed,
        );
    }
    create_project(&env, "web", &[env.owner.id])
        .await
        .expect("web");
    assert_code(
        create_project(&env, "web", &[env.owner.id]).await,
        Code::Duplicate,
    );
    assert_code(
        env.services()
            .projects()
            .create_project(
                &env.owner.caller,
                &NewProjectInput {
                    name: Some("mine".to_owned()),
                    owners: vec![env.owner.id.to_string()],
                },
            )
            .await,
        Code::Forbidden,
    );
    assert_code(
        env.services()
            .projects()
            .delete_project(&env.owner.caller, "web")
            .await,
        Code::Forbidden,
    );

    // FR-PRJ-007: no rename operation; the API refuses a `name` member.
    let token = env.token(env.owner.id).await;
    let (status, body) = status_of(
        &env,
        Method::PATCH,
        &format!("/api/v1/projects/{PROJECT}"),
        &token,
        Some(json!({"name": "renamed"})),
    )
    .await;
    assert_problem(
        support::StatusCode::from_u16(status).expect("status"),
        &body,
        400,
        "INVALID_REQUEST",
    );

    // FR-PRJ-010, FR-AUD-015.
    let desc = ProjectSettingsPatch {
        desc: Some(Some("a project".to_owned())),
    };
    assert_code(
        env.services()
            .projects()
            .update_settings(&env.member.caller, PROJECT, &desc)
            .await,
        Code::Forbidden,
    );
    let project_since = env.audit().await.len();
    let central_since = env.platform_audit().await.len();
    let settings = env
        .services()
        .projects()
        .update_settings(&env.owner.caller, PROJECT, &desc)
        .await
        .expect("owner edits desc");
    assert_eq!(
        settings
            .desc
            .as_ref()
            .map(planner_domain::values::LongText::as_str),
        Some("a project")
    );
    let entries = env.audit_after(project_since).await;
    assert_eq!(
        entries
            .iter()
            .map(|e| (e.action, e.entity))
            .collect::<Vec<_>>(),
        [("modify", "project")]
    );
    assert!(
        env.platform_audit().await.len() == central_since,
        "no central entry"
    );

    // BR-PRJ-001: both projects start their own Work Item ids.
    let here = env.wi("task", None).await;
    let there = env
        .services()
        .work_items()
        .create_work_item(
            &env.member.caller,
            "web_app2",
            &rules_support::new_wi("task", None),
        )
        .await
        .expect("create in web_app2")
        .item
        .id
        .get();
    assert_eq!(here, there, "the same first id in each project");

    env.stop().await;
}

/// FR-PRJ-009, FR-AUD-013, FR-AUD-014: deleting a project with two roles drops its database,
/// removes the roles and writes three central entries (the project, each role); a token of a
/// member stays active, and the project is then unknown to it (404).
#[tokio::test(flavor = "multi_thread")]
async fn fr_prj_009_fr_aud_013_project_deletion() {
    let env = Env::start().await;
    env.server
        .create_project(&env.admin.session, "q", &[env.owner.id])
        .await;
    add(&env, &env.owner.caller, "q", env.member.id, "member")
        .await
        .expect("member");
    let token = env.server.token(env.member.id).await;
    let mut fixtures = env.server.fixtures().await;
    let project_id = fixtures.project_id("q").await;
    assert_eq!(fixtures.role_count(project_id).await, 2);
    fixtures.close().await;

    let since = env.platform_audit().await.len();
    env.services()
        .projects()
        .delete_project(&env.admin.caller, "q")
        .await
        .expect("delete");
    let central = env.platform_audit().await.split_off(since);
    let mut expected = vec![("delete", "project", u32::from(project_id))];
    let roles: Vec<_> = central.iter().filter(|e| e.entity == "role").collect();
    assert_eq!(roles.len(), 2, "{central:?}");
    assert!(roles.iter().all(|r| r.action == "delete"), "{central:?}");
    expected.extend(
        central
            .iter()
            .filter(|e| e.entity == "role")
            .map(rules_support::Entry::key),
    );
    expected.sort_unstable();
    assert_eq!(keys(&central), expected);
    assert!(
        !database_exists(env.server.db(), "planner_q").await,
        "database dropped"
    );
    let mut fixtures = env.server.fixtures().await;
    assert_eq!(fixtures.role_count(project_id).await, 0);
    assert!(
        !fixtures
            .token_row(token.id)
            .await
            .expect("token row")
            .revoked,
        "tokens are unaffected"
    );
    fixtures.close().await;
    assert_code(
        env.services()
            .projects()
            .project_context(&env.admin.caller, "q")
            .await,
        Code::NotFound,
    );
    let (status, body) = status_of(&env, Method::GET, "/api/v1/projects/q", &token, None).await;
    assert_problem(
        support::StatusCode::from_u16(status).expect("status"),
        &body,
        404,
        "NOT_FOUND",
    );
    env.stop().await;
}

// ---- tokens --------------------------------------------------------------------------------

/// The PKCE pair of RFC 7636 Appendix B.
const VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
const CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";

/// The pasted-code redirect URI of the test server (security.md SE9).
fn pasted() -> String {
    format!("{}/oauth/code", support::PUBLIC_URL)
}

/// The parameters of an authorization request of `kind` from `device` to `redirect_uri`.
fn authorize_params(
    device: &str,
    kind: &str,
    state: &str,
    redirect_uri: &str,
) -> Vec<(String, String)> {
    [
        ("response_type", "code"),
        ("client_id", "planner"),
        ("redirect_uri", redirect_uri),
        ("code_challenge", CHALLENGE),
        ("code_challenge_method", "S256"),
        ("state", state),
        ("device_id", device),
        ("token_kind", kind),
    ]
    .iter()
    .map(|(n, v)| ((*n).to_owned(), (*v).to_owned()))
    .collect()
}

/// Approves a pasted-code login over HTTP as `session`: the consent page, then the `POST`;
/// returns the login code of the code page.
async fn approve_over_http(
    env: &Env,
    session: &support::SessionFixture,
    device: &str,
    kind: &str,
) -> String {
    approve_over_http_to(env, session, device, kind, &pasted()).await
}

/// [`approve_over_http`] with the pasted-code `redirect_uri` written as `redirect_uri`.
async fn approve_over_http_to(
    env: &Env,
    session: &support::SessionFixture,
    device: &str,
    kind: &str,
    redirect_uri: &str,
) -> String {
    let state = "q".repeat(43);
    let params = authorize_params(device, kind, &state, redirect_uri);
    let pairs: Vec<(&str, &str)> = params
        .iter()
        .map(|(n, v)| (n.as_str(), v.as_str()))
        .collect();
    let query = support::form_urlencoded(&pairs);
    let client = env.server.client();
    let consent = client
        .web(Method::GET, &format!("/oauth/authorize?{query}"), session)
        .send()
        .await
        .expect("GET /oauth/authorize");
    assert_eq!(consent.status().as_u16(), 200);
    let page = consent.text().await.expect("consent page");
    assert!(page.contains(device), "FR-AUTH-032: the DEVICE-ID is shown");
    let mut form = pairs.clone();
    form.push(("decision", "approve"));
    let code_page = client
        .web_form(Method::POST, "/oauth/authorize", session, &form)
        .send()
        .await
        .expect("POST /oauth/authorize");
    assert_eq!(code_page.status().as_u16(), 200);
    let text = code_page.text().await.expect("code page");
    let start = text.find("plnr_ac_").expect("the login code");
    let value = &text[start..start + 51 + 1 + 43];
    let (code, returned_state) = value.split_once('#').expect("code#state");
    assert_eq!(returned_state, state, "FR-AUTH-056");
    code.to_owned()
}

/// `POST /api/v1/oauth/token` with `fields` and `X-Device-Id: device`.
async fn token_endpoint(env: &Env, device: &str, fields: &[(&str, &str)]) -> (u16, Value) {
    let response = env
        .server
        .client()
        .request(Method::POST, "/api/v1/oauth/token")
        .header("x-device-id", device)
        .header("content-type", "application/x-www-form-urlencoded")
        .body(support::form_urlencoded(fields))
        .send()
        .await
        .expect("POST /api/v1/oauth/token");
    let status = response.status().as_u16();
    (status, response.json().await.expect("a JSON body"))
}

/// The code exchange of `code` for a token of `kind` on `device`.
async fn exchange(env: &Env, device: &str, code: &str, kind: &str) -> (u16, Value) {
    token_endpoint(
        env,
        device,
        &[
            ("grant_type", "authorization_code"),
            ("client_id", "planner"),
            ("code", code),
            ("code_verifier", VERIFIER),
            ("redirect_uri", &pasted()),
            ("token_kind", kind),
        ],
    )
    .await
}

/// The bearer fixture of a token endpoint answer.
fn fixture_of(body: &Value, device: &str) -> TokenFixture {
    TokenFixture {
        id: 0,
        kind: if body["token_kind"] == "setup-token" {
            planner_testkit::fixtures::TokenKind::SetupToken
        } else {
            planner_testkit::fixtures::TokenKind::Login
        },
        secret: body["access_token"]
            .as_str()
            .expect("access_token")
            .to_owned(),
        refresh: body["refresh_token"].as_str().map(str::to_owned),
        device_id: device.to_owned(),
    }
}

/// FR-AUTH-030…033, FR-AUTH-052, FR-AUTH-054…056, FR-AUTH-062, FR-AUTH-064, FR-AUTH-071,
/// FR-AUD-016, over HTTP: consent page, code page, code exchange, `/api/v1/me`, a second use
/// of the code (refused, the token revoked, audited with the token's DEVICE-ID), and a setup
/// token valid 365 days without refresh.
#[tokio::test(flavor = "multi_thread")]
async fn fr_auth_030_to_033_052_056_062_064_071_cli_login_over_http() {
    let env = Env::start().await;
    let session = &env.owner.session;
    let since = env.platform_audit().await.len();
    let code = approve_over_http(&env, session, DEVICE, "login").await;
    let (status, body) = exchange(&env, DEVICE, &code, "login").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["token_type"], "Bearer");
    assert_eq!(body["expires_in"], 28_800);
    assert_eq!(body["token_kind"], "login");
    assert_eq!(body["device_id"], DEVICE);
    let token = fixture_of(&body, DEVICE);
    let me = env
        .server
        .client()
        .api(Method::GET, "/api/v1/me", &token)
        .send()
        .await
        .expect("GET /api/v1/me");
    assert_eq!(me.status().as_u16(), 200);
    let me: Value = me.json().await.expect("me");
    assert_eq!(me["user"]["id"], env.owner.id);
    assert_eq!(me["token"]["kind"], "login");
    assert_eq!(me["token"]["deviceid"], DEVICE);
    let token_id = u32::try_from(me["token"]["id"].as_u64().expect("id")).expect("u32");

    // A second use: refused, and the token of the first use revoked (FR-AUTH-071).
    let (status, body) = exchange(&env, DEVICE, &code, "login").await;
    assert_eq!(
        (status, body["error"].as_str()),
        (400, Some("invalid_grant"))
    );
    assert_eq!(body["code"], "AUTH_CODE_INVALID");
    let (status, body) = status_of(&env, Method::GET, "/api/v1/me", &token, None).await;
    assert_problem(
        support::StatusCode::from_u16(status).expect("status"),
        &body,
        401,
        "TOKEN_REVOKED",
    );
    let central = env.platform_audit().await.split_off(since);
    assert_eq!(
        keys(&central),
        [("create", "token", token_id), ("modify", "token", token_id)]
    );
    assert!(
        central
            .iter()
            .all(|e| e.deviceid == DEVICE && e.user == env.owner.id)
    );

    // A setup token (FR-AUTH-058, FR-AUTH-059): no refresh credential, 365 days.
    let code = approve_over_http(&env, session, OTHER_DEVICE, "setup-token").await;
    let (status, body) = exchange(&env, OTHER_DEVICE, &code, "setup-token").await;
    assert_eq!(status, 200, "{body}");
    assert!(
        body["access_token"]
            .as_str()
            .is_some_and(|t| t.starts_with("plnr_st_"))
    );
    assert!(body.get("refresh_token").is_none());
    assert_eq!(body["access_expiresdt"], body["expiresdt"]);
    let setup = fixture_of(&body, OTHER_DEVICE);
    assert_eq!(
        status_of(
            &env,
            Method::GET,
            &format!("/api/v1/projects/{PROJECT}"),
            &setup,
            None
        )
        .await
        .0,
        200
    );
    env.stop().await;
}

/// Over HTTP and MariaDB (rmp #204): a code exchange with a `code_verifier` that does not
/// match the challenge is refused with `AUTH_PKCE_MISMATCH` (SE9, step 4), creates nothing and
/// leaves the code usable; a code displayed 10 minutes ago (row backdated, T10) is refused with
/// `AUTH_CODE_EXPIRED` (FR-AUTH-052); neither refusal writes an audit entry. The pasted-code
/// `redirect_uri` is compared after normalisation (security.md, Authorization request): upper
/// case scheme and host and the default port `:443` are accepted at consent and at exchange, a
/// path prefix or a trailing `/` is not. FR-AUTH-070: a replaced refresh credential 30 days old
/// is purged by the hourly task; presented again it is unknown (`REFRESH_INVALID`) and the
/// token stays active. FR-AUD-016: the `create` and `modify` (FR-AUTH-048) entries carry the
/// token's DEVICE-ID.
#[tokio::test(flavor = "multi_thread")]
async fn fr_auth_052_070_pkce_expiry_normalised_redirect_and_purge_over_http() {
    let env = Env::start().await;
    let session = &env.member.session;
    let since = env.platform_audit().await.len();
    let exchange_fields = |code: &str, verifier: &str, redirect: &str| {
        let fields = [
            ("grant_type", "authorization_code"),
            ("client_id", "planner"),
            ("code", code),
            ("code_verifier", verifier),
            ("redirect_uri", redirect),
            ("token_kind", "login"),
        ];
        fields.map(|(n, v)| (n.to_owned(), v.to_owned()))
    };
    let post = |fields: [(String, String); 6]| {
        let env = &env;
        async move {
            let pairs: Vec<(&str, &str)> = fields
                .iter()
                .map(|(n, v)| (n.as_str(), v.as_str()))
                .collect();
            token_endpoint(env, DEVICE, &pairs).await
        }
    };

    // PKCE mismatch: refused, nothing written, the code still usable.
    let code = approve_over_http(&env, session, DEVICE, "login").await;
    let wrong = "w".repeat(43);
    let (status, body) = post(exchange_fields(&code, &wrong, &pasted())).await;
    assert_eq!(
        (status, body["error"].as_str()),
        (400, Some("invalid_grant"))
    );
    assert_eq!(body["code"], "AUTH_PKCE_MISMATCH");
    assert_eq!(
        env.platform_audit().await.len(),
        since,
        "a refusal writes nothing"
    );
    let (status, body) = post(exchange_fields(&code, VERIFIER, &pasted())).await;
    assert_eq!(status, 200, "{body}");
    let first = fixture_of(&body, DEVICE);
    let mut root = env.server.root().await;

    // FR-AUTH-070: the replaced credential, issued 30 days ago, is purged.
    let r1 = first.refresh.clone().expect("refresh credential");
    let refresh = |credential: String| {
        let env = &env;
        async move {
            token_endpoint(
                env,
                DEVICE,
                &[
                    ("grant_type", "refresh_token"),
                    ("client_id", "planner"),
                    ("refresh_token", &credential),
                ],
            )
            .await
        }
    };
    let (status, body) = refresh(r1.clone()).await;
    assert_eq!(status, 200, "{body}");
    let second = fixture_of(&body, DEVICE);
    let moved = root
        .execute(&format!(
            "UPDATE planner.refresh_credentials \
             SET issueddt = UTC_TIMESTAMP() - INTERVAL 30 DAY \
             WHERE secret_hash = UNHEX(SHA2('{r1}', 256)) AND replaced = 1"
        ))
        .await;
    assert_eq!(moved, 1);
    env.server
        .services()
        .maintenance()
        .purge_login_credentials()
        .await
        .expect("purge");
    let (status, body) = refresh(r1).await;
    assert_eq!(
        (status, body["code"].as_str()),
        (400, Some("REFRESH_INVALID"))
    );
    let path = format!("/api/v1/projects/{PROJECT}");
    assert_eq!(
        status_of(&env, Method::GET, &path, &second, None).await.0,
        200,
        "FR-AUTH-070: not revoked"
    );

    // Expired: displayed 10 minutes ago.
    let late = approve_over_http(&env, session, DEVICE, "login").await;
    let moved = root
        .execute(&format!(
            "UPDATE planner.auth_codes SET createddt = createddt - INTERVAL 10 MINUTE, \
             expiresdt = expiresdt - INTERVAL 10 MINUTE \
             WHERE code_hash = UNHEX(SHA2('{late}', 256))"
        ))
        .await;
    assert_eq!(moved, 1);
    let before = env.platform_audit().await.len();
    let (status, body) = post(exchange_fields(&late, VERIFIER, &pasted())).await;
    assert_eq!(
        (status, body["code"].as_str()),
        (400, Some("AUTH_CODE_EXPIRED"))
    );
    assert_eq!(env.platform_audit().await.len(), before);
    root.close().await;

    // Normalised pasted-code redirect URI: scheme and host case, default port.
    let upper = format!(
        "{}:443/oauth/code",
        support::PUBLIC_URL.to_ascii_uppercase()
    );
    let code = approve_over_http_to(&env, session, DEVICE, "login", &upper).await;
    let (status, body) = post(exchange_fields(&code, VERIFIER, &pasted())).await;
    assert_eq!(status, 200, "{body}");
    let code = approve_over_http(&env, session, DEVICE, "login").await;
    let (status, body) = post(exchange_fields(&code, VERIFIER, &upper)).await;
    assert_eq!(status, 200, "{body}");
    for other in [
        format!("{}/prefix/oauth/code", support::PUBLIC_URL),
        format!("{}/oauth/code/", support::PUBLIC_URL),
    ] {
        let params = authorize_params(DEVICE, "login", &"q".repeat(43), &other);
        let pairs: Vec<(&str, &str)> = params
            .iter()
            .map(|(n, v)| (n.as_str(), v.as_str()))
            .collect();
        let response = env
            .server
            .client()
            .web(
                Method::GET,
                &format!("/oauth/authorize?{}", support::form_urlencoded(&pairs)),
                session,
            )
            .send()
            .await
            .expect("GET /oauth/authorize");
        assert_eq!(response.status().as_u16(), 400, "{other}");
        let page = response.text().await.expect("error page");
        assert!(
            page.contains("data-code=\"AUTH_REQUEST_INVALID\""),
            "{other}: {page}"
        );
    }

    // FR-AUD-016: one `create` `token` per created token and one `modify` `token` per token
    // that the next login on the device revoked (FR-AUTH-048), each with the token's DEVICE-ID.
    let central = env.platform_audit().await.split_off(since);
    let actions: Vec<&str> = central.iter().map(|e| e.action).collect();
    assert_eq!(
        actions,
        ["create", "modify", "create", "modify", "create"],
        "{central:?}"
    );
    assert!(
        central
            .iter()
            .all(|e| e.entity == "token" && e.deviceid == DEVICE && e.user == env.member.id),
        "{central:?}"
    );
    env.stop().await;
}

/// FR-AUTH-038…040, FR-AUTH-042, FR-AUTH-043, FR-AUTH-053, FR-AUD-016, over HTTP: a refresh
/// rotates both credentials and the old access credential stops working; the replaced refresh
/// credential presented again revokes the token; a fresh login is revoked by logout
/// (`DELETE /api/v1/me/token`), after which neither credential works.
#[tokio::test(flavor = "multi_thread")]
async fn fr_auth_038_to_043_053_refresh_reuse_and_logout_over_http() {
    let env = Env::start().await;
    let session = &env.member.session;
    let code = approve_over_http(&env, session, DEVICE, "login").await;
    let (_, body) = exchange(&env, DEVICE, &code, "login").await;
    let first = fixture_of(&body, DEVICE);
    let r1 = first.refresh.clone().expect("refresh credential");
    let refresh = |credential: String, device: &'static str| {
        let env = &env;
        async move {
            token_endpoint(
                env,
                device,
                &[
                    ("grant_type", "refresh_token"),
                    ("client_id", "planner"),
                    ("refresh_token", &credential),
                ],
            )
            .await
        }
    };
    let (status, body) = refresh(r1.clone(), OTHER_DEVICE).await;
    assert_eq!(
        (status, body["code"].as_str()),
        (400, Some("DEVICE_MISMATCH"))
    );
    let mut current_elsewhere = body;
    let since = env.platform_audit().await.len();
    let (status, body) = refresh(r1.clone(), DEVICE).await;
    assert_eq!(
        status, 200,
        "a refresh from another device changes nothing: {body}"
    );
    let second = fixture_of(&body, DEVICE);
    assert_ne!(second.refresh, first.refresh);
    let path = format!("/api/v1/projects/{PROJECT}");
    let (status, body) = status_of(&env, Method::GET, &path, &first, None).await;
    assert_problem(
        support::StatusCode::from_u16(status).expect("status"),
        &body,
        401,
        "TOKEN_INVALID",
    );
    assert_eq!(
        status_of(&env, Method::GET, &path, &second, None).await.0,
        200
    );
    let (status, body) = refresh(r1, DEVICE).await;
    assert_eq!(
        (status, body["code"].as_str()),
        (400, Some("REFRESH_REUSED"))
    );
    let (status, _) = status_of(&env, Method::GET, &path, &second, None).await;
    assert_eq!(status, 401, "FR-AUTH-053: the whole token is revoked");
    let revocations = env.platform_audit().await.split_off(since);
    assert_eq!(revocations.len(), 1, "{revocations:?}");

    // FR-AUTH-053 whatever the DEVICE-ID: a replaced credential from another device revokes too,
    // and its answer is that of a current credential from another device.
    let code = approve_over_http(&env, session, DEVICE, "login").await;
    let (_, body) = exchange(&env, DEVICE, &code, "login").await;
    let replaced = fixture_of(&body, DEVICE)
        .refresh
        .expect("refresh credential");
    let (status, body) = refresh(replaced.clone(), DEVICE).await;
    assert_eq!(status, 200, "{body}");
    let current = fixture_of(&body, DEVICE);
    let since = env.platform_audit().await.len();
    current_elsewhere["request_id"] = Value::Null;
    // Again when the token is revoked: the same answer, and no other entry.
    for _ in 0..2 {
        let (status, mut body) = refresh(replaced.clone(), OTHER_DEVICE).await;
        assert_eq!(status, 400, "{body}");
        body["request_id"] = Value::Null;
        assert_eq!(body, current_elsewhere);
        let (status, _) = status_of(&env, Method::GET, &path, &current, None).await;
        assert_eq!(status, 401, "FR-AUTH-053: the whole token is revoked");
    }
    let revocations = env.platform_audit().await.split_off(since);
    assert_eq!(revocations.len(), 1, "{revocations:?}");
    assert_eq!(
        (
            revocations[0].action,
            revocations[0].entity,
            revocations[0].deviceid.as_str(),
            revocations[0].user
        ),
        ("modify", "token", DEVICE, env.member.id)
    );

    let code = approve_over_http(&env, session, DEVICE, "login").await;
    let (_, body) = exchange(&env, DEVICE, &code, "login").await;
    let third = fixture_of(&body, DEVICE);
    let since = env.platform_audit().await.len();
    let logout = env
        .server
        .client()
        .api(Method::DELETE, "/api/v1/me/token", &third)
        .send()
        .await
        .expect("DELETE /api/v1/me/token");
    assert_eq!(logout.status().as_u16(), 204);
    let central = env.platform_audit().await.split_off(since);
    assert_eq!(central.len(), 1);
    assert_eq!(
        (
            central[0].action,
            central[0].entity,
            central[0].deviceid.as_str()
        ),
        ("modify", "token", DEVICE)
    );
    let (status, _) = status_of(&env, Method::GET, &path, &third, None).await;
    assert_eq!(status, 401);
    let (status, body) = refresh(third.refresh.expect("refresh"), DEVICE).await;
    assert_eq!(
        (status, body["code"].as_str()),
        (400, Some("TOKEN_REVOKED"))
    );
    env.stop().await;
}

/// FR-AUTH-004, FR-AUTH-005, FR-AUTH-011, FR-AUTH-028, FR-AUTH-041, FR-AUTH-044, NFR-SEC-001:
/// several tokens are active at once and each is revoked alone on the WEBSITE; a revoked token
/// is refused (401 `TOKEN_REVOKED`), revoking it again is `AUTH_ALREADY_REVOKED`; another device
/// is refused (401 `DEVICE_MISMATCH`); an access credential past its 8 hours and a token past
/// `expiresdt` (backdated rows, T10) are refused (401 `TOKEN_EXPIRED`) and leave the list.
#[tokio::test(flavor = "multi_thread")]
async fn fr_auth_004_005_011_028_041_044_revocation_device_and_expiry() {
    let env = Env::start().await;
    let owner = &env.owner.caller;
    let first = env
        .server
        .insert_token(&NewToken::new(env.owner.id).on_device(DEVICE))
        .await;
    let second = env
        .server
        .insert_token(&NewToken::setup(env.owner.id).on_device(OTHER_DEVICE))
        .await;
    let path = format!("/api/v1/projects/{PROJECT}");
    for token in [&first, &second] {
        assert_eq!(
            status_of(&env, Method::GET, &path, token, None).await.0,
            200
        );
    }
    let page = env
        .services()
        .authentication()
        .list_tokens(owner, &PageInput::default())
        .await
        .expect("list");
    assert_eq!(page.items.len(), 2);
    assert!(
        page.items
            .iter()
            .any(|t| t.id.get() == second.id && t.last_use.is_none())
    );
    let since = env.platform_audit().await.len();
    let revoked = env
        .services()
        .authentication()
        .revoke_token(owner, first.id)
        .await
        .expect("revoke");
    assert!(!revoked.can_revoke);
    let central = env.platform_audit().await.split_off(since);
    assert_eq!(keys(&central), [("modify", "token", first.id)]);
    assert_eq!(
        central[0].deviceid, DEVICE,
        "FR-AUD-016: the token's DEVICE-ID"
    );
    let (status, body) = status_of(&env, Method::GET, &path, &first, None).await;
    assert_problem(
        support::StatusCode::from_u16(status).expect("status"),
        &body,
        401,
        "TOKEN_REVOKED",
    );
    assert_eq!(
        status_of(&env, Method::GET, &path, &second, None).await.0,
        200,
        "FR-AUTH-005"
    );
    let error = assert_code(
        env.services()
            .authentication()
            .revoke_token(owner, first.id)
            .await,
        Code::AuthAlreadyRevoked,
    );
    assert_eq!(error.requirement(), Some("FR-AUTH-028"));

    let mismatched = TokenFixture {
        device_id: DEVICE.to_owned(),
        ..second.clone()
    };
    let (status, body) = status_of(&env, Method::GET, &path, &mismatched, None).await;
    assert_problem(
        support::StatusCode::from_u16(status).expect("status"),
        &body,
        401,
        "DEVICE_MISMATCH",
    );

    // An access credential issued 8 h ago: expired, the token still active and listed.
    let stale = env.server.insert_token(&NewToken::new(env.owner.id)).await;
    let mut fixtures = env.server.fixtures().await;
    fixtures
        .backdate_token(stale.id, -8 * 3_600, 0, 22 * 86_400)
        .await;
    // A token past its `expiresdt`.
    let expired = fixtures.insert_token(&NewToken::new(env.owner.id)).await;
    fixtures
        .backdate_token(expired.id, -31 * 86_400, -30 * 86_400, -1)
        .await;
    fixtures.close().await;
    for token in [&stale, &expired] {
        let (status, body) = status_of(&env, Method::GET, &path, token, None).await;
        assert_problem(
            support::StatusCode::from_u16(status).expect("status"),
            &body,
            401,
            "TOKEN_EXPIRED",
        );
    }
    let listed: Vec<u32> = env
        .services()
        .authentication()
        .list_tokens(owner, &PageInput::default())
        .await
        .expect("list")
        .items
        .iter()
        .map(|t| t.id.get())
        .collect();
    assert_eq!(
        listed,
        [stale.id, second.id],
        "FR-AUTH-044: active tokens only; FR-AUTH-072: the newest first"
    );

    env.stop().await;
}

/// FR-AUTH-008: a token has its user's role at each request: a viewer's token cannot write; a
/// member's token writes until the user is demoted to `viewer`, then only reads; a user with no
/// role has nothing (403 naming no role, FR-ACC-024, W18). A `member`'s token cannot configure a
/// board (FR-KBN-016). FR-AUTH-046: an administrator's token gives nothing where the
/// administrator holds no role (403, `caller_role` null), and the role's rights where one is
/// held. FR-AUTH-024: a third-party client creates a
/// Work Item within its user's role and cannot create a project. BR-AUTH-001, BR-AUTH-002,
/// BR-ACC-002, FR-AUD-005, FR-AUTH-015: the entry names the token's user and device; a WEBSITE
/// change is `GUI`.
#[tokio::test(flavor = "multi_thread")]
async fn fr_auth_008_024_046_br_auth_001_002_token_permissions() {
    let env = Env::start().await;
    let wi = env.wi("task", None).await;
    let path = format!("/api/v1/projects/{PROJECT}/workitems/{wi}");
    let title = || Some(json!({"title": "changed"}));

    let viewer = env.token(env.viewer.id).await;
    let (status, body) = status_of(&env, Method::PATCH, &path, &viewer, title()).await;
    assert_role_problem(status, &body, Some("viewer"), "member");

    let demoted = env.actor(named("member-2", "Mia Member")).await;
    env.add_member(demoted.id, "member").await;
    let rw = env.token(demoted.id).await;
    assert_eq!(
        status_of(&env, Method::PATCH, &path, &rw, title()).await.0,
        200
    );
    set_role(&env, &env.owner.caller, PROJECT, demoted.id, "viewer")
        .await
        .expect("demote");
    let (status, body) = status_of(&env, Method::PATCH, &path, &rw, title()).await;
    assert_role_problem(status, &body, Some("viewer"), "member");
    assert_eq!(
        status_of(&env, Method::GET, &path, &rw, None).await.0,
        200,
        "viewer: read"
    );

    let outsider = env.actor(named("out-1", "Oscar Outsider")).await;
    let no_role = env.token(outsider.id).await;
    let (status, body) = status_of(&env, Method::GET, &path, &no_role, None).await;
    assert_role_problem(status, &body, None, "viewer");

    let member_rw = env.token(env.member.id).await;
    let (status, body) = status_of(
        &env,
        Method::POST,
        &format!("/api/v1/projects/{PROJECT}/boards"),
        &member_rw,
        Some(json!({"name": "Mine", "tags": []})),
    )
    .await;
    assert_role_problem(status, &body, Some("member"), "owner");

    // FR-AUTH-046, FR-ACC-024 (OQ-117): no role, no access, administrator or not: 403 naming
    // no role and the least role, `viewer` to read and `member` to create; a project that does
    // not exist stays 404.
    let admin = env.token(env.admin.id).await;
    let (status, body) = status_of(&env, Method::GET, &path, &admin, None).await;
    assert_role_problem(status, &body, None, "viewer");
    let (status, body) = status_of(
        &env,
        Method::POST,
        &format!("/api/v1/projects/{PROJECT}/workitems"),
        &admin,
        Some(json!({"kind": "task", "title": "T", "desc": "D"})),
    )
    .await;
    assert_role_problem(status, &body, None, "member");
    let (status, body) = status_of(
        &env,
        Method::GET,
        &format!("/api/v1/projects/nosuch/workitems/{wi}"),
        &admin,
        None,
    )
    .await;
    assert_problem(
        support::StatusCode::from_u16(status).expect("status"),
        &body,
        404,
        "NOT_FOUND",
    );
    assert!(body.get("caller_role").is_none(), "{body}");
    let listed = env
        .server
        .client()
        .api(Method::GET, "/api/v1/projects", &admin)
        .send()
        .await
        .expect("GET /api/v1/projects");
    let listed: Value = listed.json().await.expect("project list");
    assert_eq!(
        listed["items"],
        json!([]),
        "FR-PRJ-011: no project without a role"
    );
    env.add_member(env.admin.id, "member").await;
    let since = env.audit().await.len();
    let admin_title = Some(json!({"title": "changed by the administrator"}));
    assert_eq!(
        status_of(&env, Method::PATCH, &path, &admin, admin_title)
            .await
            .0,
        200,
        "the administrator's role"
    );
    let entries = env.audit_after(since).await;
    assert_eq!(entries.len(), 1);
    assert_eq!(
        (entries[0].user, entries[0].deviceid.as_str()),
        (env.admin.id, admin.device_id.as_str())
    );

    // FR-AUTH-024: a third-party client with its own device.
    let since = env.audit().await.len();
    let (status, body) = status_of(
        &env,
        Method::POST,
        &format!("/api/v1/projects/{PROJECT}/workitems"),
        &member_rw,
        Some(json!({"kind": "task", "title": "from a client", "desc": "d"})),
    )
    .await;
    assert_eq!(status, 201, "{body}");
    let entries = env.audit_after(since).await;
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].user, env.member.id, "BR-AUTH-002");
    assert_eq!(
        entries[0].deviceid, member_rw.device_id,
        "BR-AUTH-001, FR-AUD-005"
    );
    let response = env
        .server
        .client()
        .api(Method::POST, "/api/v1/projects", &member_rw)
        .json(&json!({"name": "third", "owners": [env.member.id]}))
        .send()
        .await
        .expect("POST /api/v1/projects");
    assert!(
        response.status().is_client_error(),
        "no project creation: {}",
        response.status()
    );

    // FR-AUTH-015, BR-ACC-002: the same change on the WEBSITE is `GUI`, attributed to the user.
    let since = env.audit().await.len();
    env.patch(
        wi,
        &WorkItemPatch {
            title: Some(Some("from the website".to_owned())),
            ..WorkItemPatch::default()
        },
    )
    .await
    .expect("patch");
    let entries = env.audit_after(since).await;
    assert_eq!(entries[0].key(), ("modify", "workitem", wi));
    assert_eq!(
        (entries[0].user, entries[0].deviceid.as_str()),
        (env.member.id, "GUI")
    );

    env.stop().await;
}

// ---- users ---------------------------------------------------------------------------------

/// Sends a photo, or its removal, to `path` as `actor`, and returns the answer.
async fn change_photo(env: &Env, actor: &Actor, method: Method, path: &str) -> String {
    let put = method == Method::PUT;
    let mut request = env
        .server
        .client()
        .web(method, path, &actor.session)
        .header("hx-request", "true");
    if put {
        let mut body = b"--part\r\nContent-Disposition: form-data; name=\"photo\"; \
            filename=\"a.png\"\r\nContent-Type: image/png\r\n\r\n"
            .to_vec();
        body.extend(TWO_PIXEL_PNG);
        body.extend(b"\r\n--part--\r\n");
        request = request
            .header("content-type", "multipart/form-data; boundary=part")
            .body(body);
    }
    let response = request.send().await.expect("an answer");
    let status = response.status().as_u16();
    let text = response.text().await.expect("a body");
    assert_eq!(status, 200, "{path}: {text}");
    text
}

/// The address of the photo that the avatar of the header shows in `html`: `None` for the icon.
fn header_photo(html: &str) -> Option<String> {
    let avatar = html
        .split_once("id=\"header-avatar\"")
        .expect("the avatar of the header")
        .1;
    let tag = avatar.split_once('>').expect("the end of the tag").0;
    let url = tag.split_once("url(")?.1;
    Some(url.split_once(')').expect("the end of url()").0.to_owned())
}

/// FR-IDN-034: with a real store, the header follows each change of the user's own photo, in the
/// profile and in the user administration, in the answer and on the next page; every upload has a new
/// address; the change of another user's photo leaves the header out of the answer, and shows on the
/// next page of that user.
#[tokio::test(flavor = "multi_thread")]
async fn fr_idn_034_the_header_follows_the_photo_of_the_user() {
    let env = Env::start().await;
    let next_page = async |actor: &Actor| {
        let response = env
            .server
            .client()
            .web(Method::GET, "/tokens", &actor.session)
            .send()
            .await
            .expect("GET /tokens");
        assert_eq!(response.status().as_u16(), 200);
        header_photo(&response.text().await.expect("a page"))
    };
    let admin = &env.admin;
    let own = format!("/admin/users/{}/photo", admin.id);
    let mut seen = Vec::new();
    assert_eq!(next_page(admin).await, None);
    for path in ["/profile/photo", own.as_str()] {
        for _ in 0..2 {
            let answer = change_photo(&env, admin, Method::PUT, path).await;
            let address = header_photo(&answer).expect("a photo");
            assert!(
                address.starts_with(&format!("/users/{}/photo?v=", admin.id)),
                "{address}"
            );
            assert_eq!(
                answer.matches(&address).count(),
                2,
                "the block and the header"
            );
            assert_eq!(next_page(admin).await.as_ref(), Some(&address));
            assert!(!seen.contains(&address), "{address} again");
            let response = env
                .server
                .client()
                .web(Method::GET, &address, &admin.session)
                .send()
                .await
                .expect("GET photo");
            assert_eq!(response.status().as_u16(), 200, "{address}");
            seen.push(address);
        }
        let answer = change_photo(&env, admin, Method::DELETE, path).await;
        assert_eq!(header_photo(&answer), None);
        assert_eq!(next_page(admin).await, None);
    }

    let theirs = format!("/admin/users/{}/photo", env.member.id);
    let answer = change_photo(&env, admin, Method::PUT, &theirs).await;
    assert!(!answer.contains("header-avatar"), "{answer}");
    assert_eq!(next_page(admin).await, None);
    assert!(next_page(&env.member).await.is_some());
    let answer = change_photo(&env, admin, Method::DELETE, &theirs).await;
    assert!(!answer.contains("header-avatar"), "{answer}");
    assert_eq!(next_page(&env.member).await, None);
    env.stop().await;
}

/// FR-AUTH-027, FR-IDN-021, FR-IDN-031: a token covering only the project reads any user's name
/// to display: `displayname` (`ana`), else `name` (`Ana Silva`), else `null` with no substitute;
/// the body holds `id` and `display` only (web-api.md › Resource map), and the user cannot be
/// changed through the WEB API (FR-IDN-007). FR-IDN-025, FR-IDN-026, FR-IDN-027: users are
/// designated by `id`, and no `/api/v1` body holds an `IdP` subject.
#[tokio::test(flavor = "multi_thread")]
async fn fr_auth_027_fr_idn_021_025_to_027_031_user_reads_and_no_idp_subject() {
    let env = Env::start().await;
    let ana = env
        .server
        .insert_user(&user(
            "subject-ana-7f3k",
            Some("Ana Silva"),
            Some("ana"),
            Some("a@x.test"),
        ))
        .await;
    let silva = env
        .server
        .insert_user(&user("subject-silva-9q2w", Some("Ana Silva"), None, None))
        .await;
    let nobody = env
        .server
        .insert_user(&user("subject-nobody-4m8z", None, None, None))
        .await;
    let token = env.token(env.member.id).await;
    for (id, display) in [
        (ana, json!("ana")),
        (silva, json!("Ana Silva")),
        (nobody, Value::Null),
    ] {
        let (status, body) = status_of(
            &env,
            Method::GET,
            &format!("/api/v1/users/{id}"),
            &token,
            None,
        )
        .await;
        assert_eq!(status, 200, "{body}");
        assert_eq!(body, json!({"id": id, "display": display}));
    }
    let response = env
        .server
        .client()
        .api(Method::PATCH, &format!("/api/v1/users/{ana}"), &token)
        .json(&json!({"displayname": "other"}))
        .send()
        .await
        .expect("PATCH user");
    assert!(response.status().is_client_error(), "{}", response.status());

    // FR-AUTH-027: the same token reads the photo of a user with no role (WebP, as stored).
    env.services()
        .identity()
        .set_user_photo(
            &env.admin.caller,
            ana,
            &PhotoInput {
                content: TWO_PIXEL_PNG.to_vec(),
            },
        )
        .await
        .expect("set the photo");
    let response = env
        .server
        .client()
        .api(Method::GET, &format!("/api/v1/users/{ana}/photo"), &token)
        .send()
        .await
        .expect("GET photo");
    assert_eq!(response.status().as_u16(), 200);
    assert_eq!(
        response
            .headers()
            .get("content-type")
            .map(|v| v.to_str().expect("ascii")),
        Some("image/webp")
    );
    let response = env
        .server
        .client()
        .api(Method::GET, &format!("/api/v1/users/{silva}/photo"), &token)
        .send()
        .await
        .expect("GET photo");
    assert_eq!(response.status().as_u16(), 404, "no photo");
    // FR-IDN-032: the refusal says that the user has no photo, distinct from NOT_FOUND.
    let problem: serde_json::Value = response.json().await.expect("problem JSON");
    assert_eq!(problem["code"], "IDN_NO_PHOTO", "{problem}");
    assert_eq!(problem["requirement"], "FR-IDN-032", "{problem}");

    // Every `/api/v1` read that names users: no IdP subject anywhere.
    let spy = env
        .actor(user(
            "subject-spy-1x9c",
            Some("Sam Spy"),
            Some("sam"),
            Some("sam@x.test"),
        ))
        .await;
    env.add_member(spy.id, "owner").await;
    let wi = env.wi("task", None).await;
    env.services()
        .comments()
        .create_comment(
            &spy.caller,
            PROJECT,
            wi,
            &NewCommentInput {
                kind: Some("NOTE".to_owned()),
                text: Some("hello".to_owned()),
            },
        )
        .await
        .expect("comment");
    let owner_token = env.token(spy.id).await;
    let subjects = [
        "subject-ana-7f3k",
        "subject-silva-9q2w",
        "subject-nobody-4m8z",
        "subject-spy-1x9c",
        "owner-1",
        "member-1",
        "viewer-1",
        "admin-1",
    ];
    for path in [
        "/api/v1/projects".to_owned(),
        format!("/api/v1/projects/{PROJECT}"),
        format!("/api/v1/projects/{PROJECT}/members"),
        format!("/api/v1/projects/{PROJECT}/workitems"),
        format!("/api/v1/projects/{PROJECT}/workitems/{wi}"),
        format!("/api/v1/projects/{PROJECT}/workitems/{wi}/comments"),
        format!("/api/v1/projects/{PROJECT}/audit"),
        format!("/api/v1/projects/{PROJECT}/user-search?q=sam"),
        format!("/api/v1/projects/{PROJECT}/user-search?q=ana"),
        format!("/api/v1/users/{}", spy.id),
    ] {
        let (status, mut body) = status_of(&env, Method::GET, &path, &owner_token, None).await;
        assert_eq!(status, 200, "{path}: {body}");
        // FR-ACC-027: the member list carries each member's `email`, an intended output whose
        // fixture values contain the subjects' text (`owner-1@example.test`); the scan for an
        // `IdP` subject covers every other member of the items.
        if path.ends_with("/members") {
            for item in body["items"].as_array_mut().expect("items") {
                item.as_object_mut().expect("member").remove("email");
            }
        }
        let text = body.to_string();
        for subject in subjects {
            assert!(!text.contains(subject), "{path} leaks {subject}: {text}");
        }
        assert!(!text.contains("idp"), "{path}: {text}");
    }
    let (_, members) = status_of(
        &env,
        Method::GET,
        &format!("/api/v1/projects/{PROJECT}/members"),
        &owner_token,
        None,
    )
    .await;
    let member = members["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|m| m["user"]["id"] == json!(spy.id))
        .expect("the spy is listed by id (FR-IDN-026)");
    assert_eq!(member["user"]["display"], "sam");
    assert_eq!(member["email"], "sam@x.test", "FR-ACC-027");

    env.stop().await;
}

/// FR-IDN-022: a 201-character `displayname`, a 65-character `name` and a valid 65-character
/// `email` are refused; a 64-character `name` is accepted. FR-IDN-007, FR-IDN-008: the user and
/// an administrator edit the profile, nobody else. FR-IDN-021, FR-CMT-013: comments show
/// `displayname`, then `name` once it is cleared. FR-IDN-003, FR-IDN-025, BR-IDN-001: two
/// profiles sharing `name` and `email` but not the `IdP` id are distinct users with distinct ids.
#[tokio::test(flavor = "multi_thread")]
async fn fr_idn_003_007_008_021_022_025_br_idn_001_profiles() {
    let env = Env::start().await;
    let identity = env.services().identity();
    let ana = env
        .actor(user(
            "ana-1",
            Some("Ana Silva"),
            Some("ana"),
            Some("ana@x.test"),
        ))
        .await;
    env.add_member(ana.id, "member").await;
    let patch = |name: Option<Option<String>>,
                 email: Option<Option<String>>,
                 displayname: Option<Option<String>>| ProfilePatch {
        name,
        email,
        displayname,
    };
    assert_field(
        identity
            .update_own_profile(&ana.caller, &patch(None, None, Some(Some("d".repeat(201)))))
            .await,
        "displayname",
        FieldCode::TooLong,
    );
    assert_field(
        identity
            .update_own_profile(&ana.caller, &patch(Some(Some("n".repeat(65))), None, None))
            .await,
        "name",
        FieldCode::TooLong,
    );
    let long_email = format!("{}@x.test", "e".repeat(65 - "@x.test".len()));
    assert_eq!(long_email.chars().count(), 65);
    assert_field(
        identity
            .update_own_profile(&ana.caller, &patch(None, Some(Some(long_email)), None))
            .await,
        "email",
        FieldCode::TooLong,
    );
    let view = identity
        .update_own_profile(&ana.caller, &patch(Some(Some("n".repeat(64))), None, None))
        .await
        .expect("64 characters");
    assert_eq!(view.name.as_deref().map(str::len), Some(64));
    identity
        .update_own_profile(
            &ana.caller,
            &patch(Some(Some("Ana Silva".to_owned())), None, None),
        )
        .await
        .expect("restore the name");

    assert_code(
        identity
            .update_user_profile(&env.member.caller, ana.id, &patch(None, None, Some(None)))
            .await,
        Code::Forbidden,
    );
    identity
        .update_user_profile(
            &env.admin.caller,
            ana.id,
            &patch(None, Some(Some("ana@y.test".to_owned())), None),
        )
        .await
        .expect("an administrator edits");

    let wi = env.wi("task", None).await;
    let id = env
        .services()
        .comments()
        .create_comment(
            &ana.caller,
            PROJECT,
            wi,
            &NewCommentInput {
                kind: Some("NOTE".to_owned()),
                text: Some("hi".to_owned()),
            },
        )
        .await
        .expect("comment")
        .comment
        .id
        .get();
    let author = |view: planner_business_contracts::dto::CommentView| view.author.display;
    let shown = author(
        env.services()
            .comments()
            .get_comment(&env.member.caller, PROJECT, id)
            .await
            .expect("read"),
    );
    assert_eq!(shown.as_deref(), Some("ana"));
    identity
        .update_own_profile(&ana.caller, &patch(None, None, Some(None)))
        .await
        .expect("clear displayname");
    let shown = author(
        env.services()
            .comments()
            .get_comment(&env.member.caller, PROJECT, id)
            .await
            .expect("read"),
    );
    assert_eq!(shown.as_deref(), Some("Ana Silva"));

    let twin_a = env
        .server
        .insert_user(&user("idp-a", Some("Twin"), None, Some("twin@x.test")))
        .await;
    let twin_b = env
        .server
        .insert_user(&user("idp-b", Some("Twin"), None, Some("twin@x.test")))
        .await;
    assert!(twin_b > twin_a, "FR-IDN-025: distinct, increasing ids");

    env.stop().await;
}

// ---- user search ---------------------------------------------------------------------------

/// FR-ACC-019, FR-ACC-020 (project search, over the WEB API as the CLI uses it): `Vasco`, `Zita`
/// and user 9-like (no name) come back as the nameless user first (ordered as `User #<id>`,
/// `display` null), then `Vasco`, `Zita`; `JOSE` and `ribe` find `José Ribeiro`; ` a ` is refused;
/// a deactivated `Ana Costa` is absent while the active `ana` is found; `Álvaro`, `ana`, `bruno`
/// order ignoring case and accents; 30 matches give 20 and `more`, 20 give 20 and no `more`; a
/// `member` is refused (403).
#[tokio::test(flavor = "multi_thread")]
async fn fr_acc_019_020_project_user_search() {
    let env = Env::start().await;
    let nameless = env
        .server
        .insert_user(&user("s-1", None, None, Some("p.match@x.test")))
        .await;
    let vasco = env
        .server
        .insert_user(&user("s-2", Some("Vasco"), None, Some("v.match@x.test")))
        .await;
    let zita = env
        .server
        .insert_user(&user("s-3", None, Some("Zita"), Some("z.match@x.test")))
        .await;
    let jose = env
        .server
        .insert_user(&user("s-4", Some("José Ribeiro"), None, None))
        .await;
    let ana = env
        .server
        .insert_user(&user("s-5", None, Some("ana"), None))
        .await;
    let mut costa = user("s-6", Some("Ana Costa"), None, None);
    costa.is_deactivated = true;
    let costa = env.server.insert_user(&costa).await;
    let bruno = env
        .server
        .insert_user(&user("s-7", None, Some("bruno"), Some("o1.order@x.test")))
        .await;
    let alvaro = env
        .server
        .insert_user(&user("s-8", None, Some("Álvaro"), Some("o2.order@x.test")))
        .await;
    let ana_o = env
        .server
        .insert_user(&user("s-9", None, Some("ana"), Some("o3.order@x.test")))
        .await;
    let mut thirty = Vec::new();
    for i in 0..30 {
        thirty.push(
            env.server
                .insert_user(&user(
                    &format!("b-{i}"),
                    Some(&format!("Bulk {i:02}")),
                    None,
                    Some(&format!("b{i}@thirty.test")),
                ))
                .await,
        );
    }
    let mut twenty = Vec::new();
    for i in 0..20 {
        twenty.push(
            env.server
                .insert_user(&user(
                    &format!("c-{i}"),
                    Some(&format!("Core {i:02}")),
                    None,
                    Some(&format!("c{i}@twenty.test")),
                ))
                .await,
        );
    }

    let token = env.token(env.owner.id).await;
    let search = |q: &str| {
        format!(
            "/api/v1/projects/{PROJECT}/user-search?q={}",
            q.replace(' ', "%20")
        )
    };
    let (status, body) = status_of(&env, Method::GET, &search("match"), &token, None).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        body,
        json!({"items": [
            {"id": nameless, "display": null},
            {"id": vasco, "display": "Vasco"},
            {"id": zita, "display": "Zita"},
        ], "more": false})
    );
    for q in ["JOSE", "ribe"] {
        let (_, body) = status_of(&env, Method::GET, &search(q), &token, None).await;
        assert_eq!(
            body["items"],
            json!([{"id": jose, "display": "José Ribeiro"}]),
            "{q}"
        );
    }
    let (status, body) = status_of(&env, Method::GET, &search(" a "), &token, None).await;
    assert_problem(
        support::StatusCode::from_u16(status).expect("status"),
        &body,
        400,
        "VALIDATION_FAILED",
    );
    assert_eq!(body["errors"][0]["code"], "TOO_SHORT", "{body}");
    assert_eq!(body["errors"][0]["requirement"], "FR-ACC-020", "{body}");

    let owner = &env.owner.caller;
    let found = search_project(&env, owner, "ana").await.expect("search");
    assert!(
        ids(&found).contains(&ana) && !ids(&found).contains(&costa),
        "{found:?}"
    );
    let ordered = search_project(&env, owner, "order").await.expect("search");
    assert_eq!(ids(&ordered), [alvaro, ana_o, bruno]);
    let page = search_project(&env, owner, "thirty").await.expect("search");
    assert_eq!(ids(&page), thirty[..20]);
    assert!(page.more);
    let page = search_project(&env, owner, "twenty").await.expect("search");
    assert_eq!(ids(&page), twenty);
    assert!(!page.more);

    let member = env.token(env.member.id).await;
    let (status, body) = status_of(&env, Method::GET, &search("ana"), &member, None).await;
    assert_problem(
        support::StatusCode::from_u16(status).expect("status"),
        &body,
        403,
        "FORBIDDEN",
    );
    assert_code(
        search_project(&env, &env.member.caller, "ana").await,
        Code::Forbidden,
    );

    env.stop().await;
}

/// FR-ACC-021, FR-ACC-015: an administrator finds `José Ribeiro` (no role anywhere) by `ribe`
/// and names him owner of a new project; ` a ` is refused; a deactivated `ana` is absent; a
/// project `owner` who is not an administrator, and a token caller, are refused.
#[tokio::test(flavor = "multi_thread")]
async fn fr_acc_021_administrator_user_search() {
    let env = Env::start().await;
    let access = env.services().access();
    let jose = env
        .server
        .insert_user(&user("s-4", Some("José Ribeiro"), None, None))
        .await;
    let mut gone = user("s-5", None, Some("ana"), None);
    gone.is_deactivated = true;
    let gone = env.server.insert_user(&gone).await;
    let found = access
        .search_users(&env.admin.caller, "ribe")
        .await
        .expect("search");
    assert_eq!(ids(&found), [jose]);
    assert_eq!(found.items[0].display.as_deref(), Some("José Ribeiro"));
    create_project(&env, "joses", &[jose])
        .await
        .expect("name him owner");
    assert_eq!(members(&env, "joses").await, [(jose, "owner")]);
    assert_field(
        access.search_users(&env.admin.caller, " a ").await,
        "q",
        FieldCode::TooShort,
    );
    let found = access
        .search_users(&env.admin.caller, "ana")
        .await
        .expect("search");
    assert!(!ids(&found).contains(&gone));
    assert_code(
        access.search_users(&env.owner.caller, "ribe").await,
        Code::Forbidden,
    );
    let token = env.token(env.admin.id).await;
    let token_caller = env.server.token_caller(&token).await;
    assert_code(
        access.search_users(&token_caller, "ribe").await,
        Code::Forbidden,
    );
    env.stop().await;
}

// ---- audit ---------------------------------------------------------------------------------

/// FR-AUD-001, FR-AUD-002, FR-AUD-010, FR-AUD-012: a `viewer` reads the project log through the
/// services and the WEB API, each entry with `user` as `id` and `display`, `deviceid`, `action`,
/// `entity`, `entityid` and `changes`, `null` for a create (FR-AUD-017; FR-AUD-004, which
/// forbade any changed data, is deprecated). FR-AUD-011: a non-administrator, and a
/// token, cannot read the central log; the WEB API has no central log (FR-AUD-012). FR-AUD-006,
/// BR-AUD-001: the runtime account can neither update nor delete either log.
#[tokio::test(flavor = "multi_thread")]
async fn fr_aud_001_002_004_006_010_to_012_br_aud_001_audit_reads_and_append_only() {
    let env = Env::start().await;
    let wi = env.wi("task", None).await;
    let page = env
        .services()
        .audit()
        .project_audit(&env.viewer.caller, PROJECT, &PlanningListInput::default())
        .await
        .expect("viewer reads");
    assert!(
        page.page
            .items
            .iter()
            .any(|v| v.entry.entityid() == wi && v.user.id.get() == env.member.id)
    );

    let token = env.token(env.viewer.id).await;
    let (status, body) = status_of(
        &env,
        Method::GET,
        &format!("/api/v1/projects/{PROJECT}/audit"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let entry = body["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|e| e["entityid"] == json!(wi) && e["entity"] == "workitem")
        .expect("the create entry")
        .clone();
    assert_eq!(entry["action"], "create");
    assert_eq!(entry["deviceid"], "GUI");
    assert_eq!(
        entry["user"],
        json!({"id": env.member.id, "display": "Mario Member"})
    );
    let mut members: Vec<&str> = entry
        .as_object()
        .expect("object")
        .keys()
        .map(String::as_str)
        .collect();
    members.sort_unstable();
    assert_eq!(
        members,
        [
            "action",
            "changes",
            "createddt",
            "deviceid",
            "entity",
            "entityid",
            "id",
            "user"
        ],
        "FR-AUD-017"
    );
    assert_eq!(
        entry["changes"],
        json!(null),
        "a create entry carries no changes"
    );

    assert_code(
        env.services()
            .audit()
            .platform_audit(&env.owner.caller, &PlanningListInput::default())
            .await,
        Code::Forbidden,
    );
    let admin_token = env.token(env.admin.id).await;
    let token_caller = env.server.token_caller(&admin_token).await;
    assert_code(
        env.services()
            .audit()
            .platform_audit(&token_caller, &PlanningListInput::default())
            .await,
        Code::Forbidden,
    );
    let response = env
        .server
        .client()
        .api(Method::GET, "/api/v1/audit", &admin_token)
        .send()
        .await
        .expect("GET");
    assert_eq!(response.status().as_u16(), 404, "no central log in /api/v1");

    let mut fixtures = env.server.fixtures().await;
    for database in ["planner", "planner_p"] {
        let (update, delete) = fixtures.try_change_audit_log(database).await;
        let update = update.unwrap_or_else(|| panic!("UPDATE of {database}.audit_log succeeded"));
        let delete = delete.unwrap_or_else(|| panic!("DELETE of {database}.audit_log succeeded"));
        assert!(
            update.contains("1142") || update.contains("command denied"),
            "{update}"
        );
        assert!(
            delete.contains("1142") || delete.contains("command denied"),
            "{delete}"
        );
    }
    fixtures.close().await;
    assert!(
        env.audit()
            .await
            .iter()
            .any(|e| e.key() == ("create", "workitem", wi)),
        "entries intact"
    );

    env.stop().await;
}

/// Member designation (testing.md; W17, FR-CLI-018…020, FR-ACC-023, FR-ACC-024): over HTTP, the
/// user as a JSON number and as a string in `POST`, by id and by percent-encoded e-mail in the
/// path of `PATCH` and `DELETE` (`a%2Fb@example.com`); letter case ignored; a deactivated user
/// and one without e-mail never match (404, FR-CLI-019); two matches are 409
/// `ACC_USER_AMBIGUOUS` with `matching_users` ascending; a `member` caller is refused 403
/// whatever the e-mail or id, existing or not; user id 35 of no user is 404, requirement
/// FR-ACC-023, `user_id` 35, for add, set role and remove. Nothing changes in any refusal.
#[tokio::test(flavor = "multi_thread")]
async fn w17_fr_acc_023_member_designation_over_http() {
    let env = Env::start().await;
    let mut slash = NewUser::new("slash-1");
    slash.email = Some("A/B@Example.com".to_owned());
    let slash = env.server.insert_user(&slash).await;
    let mut gone = NewUser::new("gone-2").deactivated();
    gone.email = Some("gone@example.com".to_owned());
    env.server.insert_user(&gone).await;
    let mut silent = NewUser::new("silent-1");
    silent.email = None;
    env.server.insert_user(&silent).await;
    let mut twins = Vec::new();
    for subject in ["twin-1", "twin-2"] {
        let mut twin = NewUser::new(subject);
        twin.email = Some("Team@Example.com".to_owned());
        twins.push(env.server.insert_user(&twin).await);
    }
    twins.sort_unstable();
    // User id 35 designates no user (FR-ACC-023).
    assert_code(
        env.services()
            .identity()
            .user_card(&env.admin.caller, 35)
            .await,
        Code::NotFound,
    );
    let owner = env.token(env.owner.id).await;
    let member = env.token(env.member.id).await;
    let base = format!("/api/v1/projects/{PROJECT}/members");
    let before = members(&env, PROJECT).await;
    let central = env.platform_audit().await.len();

    // Refusals first: nothing may change.
    for (token, user, status, code) in [
        (&owner, json!("gone@example.com"), 404, "NOT_FOUND"),
        (&owner, json!("silent-1@example.test"), 404, "NOT_FOUND"),
        (&owner, json!("team@example.com"), 409, "ACC_USER_AMBIGUOUS"),
        (&owner, json!(35), 404, "NOT_FOUND"),
        (&member, json!("a/b@example.com"), 403, "FORBIDDEN"),
        (&member, json!("nobody@example.com"), 403, "FORBIDDEN"),
        (&member, json!(35), 403, "FORBIDDEN"),
        (&member, json!(slash), 403, "FORBIDDEN"),
    ] {
        let (got, body) = status_of(
            &env,
            Method::POST,
            &base,
            token,
            Some(json!({"user": user, "role": "member"})),
        )
        .await;
        assert_eq!((got, body["code"].as_str()), (status, Some(code)), "{body}");
        match code {
            "ACC_USER_AMBIGUOUS" => {
                assert_eq!(body["requirement"], "FR-CLI-020", "{body}");
                assert_eq!(body["matching_users"], json!(twins), "{body}");
            }
            "FORBIDDEN" => assert_role_problem(got, &body, Some("member"), "owner"),
            _ if user == json!(35) => {
                assert_eq!(body["requirement"], "FR-ACC-023", "{body}");
                assert_eq!(body["user_id"], 35, "{body}");
                assert_eq!(body["detail"], "No user has user id 35.", "{body}");
            }
            _ => assert_eq!(body["requirement"], "FR-CLI-019", "{body}"),
        }
    }
    for method in [Method::PATCH, Method::DELETE] {
        let body = (method == Method::PATCH).then(|| json!({"role": "viewer"}));
        let (got, problem) = status_of(
            &env,
            method.clone(),
            &format!("{base}/35"),
            &owner,
            body.clone(),
        )
        .await;
        assert_eq!(got, 404, "{problem}");
        assert_eq!(problem["requirement"], "FR-ACC-023", "{problem}");
        assert_eq!(problem["user_id"], 35, "{problem}");
        let (got, problem) = status_of(
            &env,
            method.clone(),
            &format!("{base}/35"),
            &member,
            body.clone(),
        )
        .await;
        assert_role_problem(got, &problem, Some("member"), "owner");
        let (got, problem) = status_of(
            &env,
            method.clone(),
            &format!("{base}/team%40example.com"),
            &owner,
            body,
        )
        .await;
        assert_eq!(
            (got, problem["code"].as_str()),
            (409, Some("ACC_USER_AMBIGUOUS")),
            "{problem}"
        );
    }
    assert_eq!(members(&env, PROJECT).await, before, "nothing changed");
    assert_eq!(env.platform_audit().await.len(), central, "no entry");

    // The e-mail, letter case ignored, as a JSON string; then set role and remove through the
    // percent-encoded e-mail in the path; the body names the user by id (FR-IDN-026).
    let (got, body) = status_of(
        &env,
        Method::POST,
        &base,
        &owner,
        Some(json!({"user": " a/b@EXAMPLE.com ", "role": "member"})),
    )
    .await;
    assert_eq!(got, 201, "{body}");
    assert_eq!(body["user"]["id"], slash, "{body}");
    let (got, body) = status_of(
        &env,
        Method::PATCH,
        &format!("{base}/a%2Fb%40example.com"),
        &owner,
        Some(json!({"role": "viewer"})),
    )
    .await;
    assert_eq!(got, 200, "{body}");
    assert_eq!(
        (body["user"]["id"].as_u64(), body["role"].as_str()),
        (Some(u64::from(slash)), Some("viewer")),
        "{body}"
    );
    let (got, body) = status_of(
        &env,
        Method::DELETE,
        &format!("{base}/a%2Fb@example.com"),
        &owner,
        None,
    )
    .await;
    assert_eq!(got, 204, "{body}");
    // The id forms, as before.
    let (got, body) = status_of(
        &env,
        Method::POST,
        &base,
        &owner,
        Some(json!({"user": slash, "role": "viewer"})),
    )
    .await;
    assert_eq!(got, 201, "{body}");
    let (got, body) = status_of(
        &env,
        Method::PATCH,
        &format!("{base}/{slash}"),
        &owner,
        Some(json!({"role": "member"})),
    )
    .await;
    assert_eq!(got, 200, "{body}");
    let (got, body) = status_of(
        &env,
        Method::DELETE,
        &format!("{base}/{slash}"),
        &owner,
        None,
    )
    .await;
    assert_eq!(got, 204, "{body}");
    assert_eq!(members(&env, PROJECT).await, before);
    env.stop().await;
}
