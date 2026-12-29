//! WEBSITE pages of projects, settings and membership (FR-PRJ-001, FR-PRJ-010, FR-ACC-001,
//! FR-ACC-009, FR-ACC-014, FR-ACC-018, FR-ACC-019, FR-ACC-020; web-api.md WEBSITE routes).
//!
//! | Route | Methods | Response |
//! |-------|---------|----------|
//! | `/` | GET | 303 to `/projects/{q}`, `q` the current project (FR-PRJ-016, FR-PRJ-017); with no current project, 200 with the page of `/projects` |
//! | `/projects` | GET | page: the project list page, the caller's project list in name order, unpaged; "No projects" when it is empty (FR-PRJ-011, FR-PRJ-012) |
//! | `/projects/{p}` | GET, PATCH (`desc`) | page: the Overview, project with `desc` and `ProjectOverview` / fragment: `desc` |
//! | `/projects/{p}/edit` | GET | fragment: `desc` form |
//! | `/projects/{p}/members` | GET (`page`, `limit`, `order`), POST (`user`, `role`) | page: members (paged) / `HX-Refresh` |
//! | `/projects/{p}/members/{user_id}` | PATCH (`role`), DELETE | fragment: member row / `HX-Refresh` |
//! | `/projects/{p}/user-search` | GET (`q`) | fragment: `UserSearchResult` |

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::Response;
use axum::routing::get;
use planner_business_contracts::dto::{
    MemberPatch, NewMemberInput, ProjectSettingsPatch, ReadableProject, UserInput,
};
use planner_business_contracts::services::access::IAccessService;
use planner_business_contracts::services::projects::IProjectService;
use planner_business_contracts::services::registry::IServices;
use planner_business_contracts::services::views::IViewService;

use super::extract::{
    Act, Web, WebError, WebPath, WebQuery, WebResult, WebState, Write, deleted_from,
};
use super::render::{fragment, page, refresh, see_other};
use crate::templates::projects::{
    MemberRow, Members, ProjectDesc, ProjectDescForm, ProjectPage, Projects, UserSearch,
};

/// The form the user search results submit with: the member add form of `members.html`.
const MEMBER_ADD_FORM: &str = "member-add";

/// The routes of this module.
pub fn routes<S: IServices>() -> Router<WebState<S>> {
    Router::new()
        .route("/", get(home::<S>))
        .route("/projects", get(projects::<S>))
        .route(
            "/projects/{p}",
            get(project::<S>).patch(update_settings::<S>),
        )
        .route("/projects/{p}/edit", get(edit_settings::<S>))
        .route(
            "/projects/{p}/members",
            get(members::<S>).post(add_member::<S>),
        )
        .route(
            "/projects/{p}/members/{user_id}",
            axum::routing::patch(update_member::<S>).delete(remove_member::<S>),
        )
        .route("/projects/{p}/user-search", get(user_search::<S>))
}

/// `GET /`: the WEBSITE home, 303 See Other to the Overview of the current project, resolved
/// from the remembered-project cookie by the extractor; with no current project, the project
/// list page with "No projects" (FR-PRJ-016, FR-PRJ-017; web-api.md WEBSITE routes).
async fn home<S: IServices>(mut web: Web<S>) -> WebResult {
    web.load_switcher().await?;
    let switcher = web.switcher()?;
    if let Some(current) = &switcher.current
        && let Ok(location) = HeaderValue::from_str(&format!("/projects/{}", current.as_str()))
    {
        return Ok(see_other(location));
    }
    Ok(project_list(&web, &switcher.projects))
}

/// `GET /projects`: the project list page (FR-PRJ-011, FR-PRJ-012).
async fn projects<S: IServices>(mut web: Web<S>, WebQuery(query): WebQuery) -> WebResult {
    web.accept(&query, &[], &[])?;
    web.load_switcher().await?;
    let switcher = web.switcher()?;
    Ok(project_list(&web, &switcher.projects))
}

/// The project list page of `projects`, the caller's project list.
fn project_list<S>(web: &Web<S>, projects: &[ReadableProject]) -> Response {
    page(
        StatusCode::OK,
        &Projects {
            caller: &web.ctx,
            projects,
        },
    )
}

/// `GET /projects/{p}`: the Overview page (FR-PRJ-010, FR-VIEW-019, FR-VIEW-106). `get_settings`
/// is the first call, as in the operation of the WEB API (LA35).
async fn project<S: IServices>(mut web: Web<S>, WebPath(p): WebPath<String>) -> WebResult {
    let settings = web
        .run(web.services.projects().get_settings(&web.caller, &p))
        .await?;
    let overview = web
        .run(web.services.views().project_overview(&web.caller, &p))
        .await?;
    let project = web.project(&p).await?;
    web.load_switcher().await?;
    Ok(page(
        StatusCode::OK,
        &ProjectPage {
            caller: &web.ctx,
            project: &project,
            settings: &settings,
            overview: &overview,
        },
    ))
}

/// `PATCH /projects/{p}` (`desc`): the description fragment.
async fn update_settings<S: IServices>(
    WebPath(p): WebPath<String>,
    Write { web, form }: Write<S>,
) -> WebResult {
    web.accept(&form, &["desc"], &[])?;
    let patch = ProjectSettingsPatch {
        desc: form.get("desc").map(|desc| Some(desc.to_owned())),
    };
    let settings = web
        .run(
            web.services
                .projects()
                .update_settings(&web.caller, &p, &patch),
        )
        .await?;
    let project = web.project(&p).await?;
    Ok(fragment(
        StatusCode::OK,
        &ProjectDesc {
            project: &project,
            settings: &settings,
        },
    ))
}

/// `GET /projects/{p}/edit`: the description form, with the level and role of the `PATCH`.
async fn edit_settings<S: IServices>(web: Web<S>, WebPath(p): WebPath<String>) -> WebResult {
    let project = web
        .run(web.services.projects().settings_context(&web.caller, &p))
        .await?;
    let settings = web
        .run(web.services.projects().get_settings(&web.caller, &p))
        .await?;
    Ok(fragment(
        StatusCode::OK,
        &ProjectDescForm {
            project: &project,
            settings: &settings,
            csrf_token: web.csrf(),
        },
    ))
}

/// `GET /projects/{p}/members`: the members page (`page`, `limit`, `order`; web-api.md List pages).
async fn members<S: IServices>(
    mut web: Web<S>,
    WebPath(p): WebPath<String>,
    WebQuery(query): WebQuery,
) -> WebResult {
    let request = web.list(&query)?;
    let list = web
        .run(
            web.services
                .access()
                .list_members(&web.caller, &p, &request.input),
        )
        .await?;
    if let Some(last) = request.beyond(&web.in_project(&p, "/members")?, "", &list) {
        return Ok(last);
    }
    let project = web.project(&p).await?;
    web.load_switcher().await?;
    Ok(page(
        StatusCode::OK,
        &Members {
            caller: &web.ctx,
            project: &project,
            page: &list,
            at: request.at(&list),
        },
    ))
}

/// `POST /projects/{p}/members` (`user`, `role`): `HX-Refresh`.
async fn add_member<S: IServices>(
    WebPath(p): WebPath<String>,
    Write { web, form }: Write<S>,
) -> WebResult {
    web.accept(&form, &["user", "role"], &[])?;
    let input = NewMemberInput {
        user: form.text("user").map(UserInput::Id),
        role: form.text("role"),
    };
    web.run(web.services.access().add_member(&web.caller, &p, &input))
        .await?;
    Ok(refresh())
}

/// The user of the path segment `{user_id}`, only digits: the WEBSITE takes no `email`
/// (FR-IDN-026). Anything else is 400 `INVALID_REQUEST` (P6).
fn member<S: IServices>(web: &Web<S>, segment: &str) -> Result<UserInput, WebError> {
    segment
        .parse::<u32>()
        .ok()
        .filter(|_| segment.bytes().all(|b| b.is_ascii_digit()))
        .map(UserInput::from)
        .ok_or_else(|| web.invalid("The user id in the path is not a valid id.".to_owned()))
}

/// `PATCH /projects/{p}/members/{user_id}` (`role`): the member's row.
async fn update_member<S: IServices>(
    WebPath((p, user)): WebPath<(String, String)>,
    Write { web, form }: Write<S>,
) -> WebResult {
    let user = member(&web, &user)?;
    web.accept(&form, &["role"], &[])?;
    let patch = MemberPatch {
        role: form.patch_text("role"),
    };
    let member = web
        .run(
            web.services
                .access()
                .update_member(&web.caller, &p, &user, &patch),
        )
        .await?;
    let project = web.project(&p).await?;
    Ok(fragment(
        StatusCode::OK,
        &MemberRow {
            project: &project,
            member: &member,
            csrf_token: web.csrf(),
        },
    ))
}

/// `DELETE /projects/{p}/members/{user_id}`: `HX-Refresh`.
async fn remove_member<S: IServices>(
    WebPath((p, user)): WebPath<(String, String)>,
    State(state): State<WebState<S>>,
    headers: HeaderMap,
    Act(web): Act<S>,
) -> WebResult {
    let user = member(&web, &user)?;
    web.run(web.services.access().remove_member(&web.caller, &p, &user))
        .await?;
    Ok(deleted_from(
        &state.site.public_origin,
        &headers,
        &web.in_project(&p, "/members")?,
    ))
}

/// `GET /projects/{p}/user-search` (`q`): the results, as radio buttons of the member add form.
async fn user_search<S: IServices>(
    web: Web<S>,
    WebPath(p): WebPath<String>,
    WebQuery(query): WebQuery,
) -> WebResult {
    web.accept(&query, &["q"], &[])?;
    let result = web
        .run(web.services.access().search_project_users(
            &web.caller,
            &p,
            query.get("q").unwrap_or_default(),
        ))
        .await?;
    Ok(fragment(
        StatusCode::OK,
        &UserSearch {
            result: &result,
            field: "user",
            form: MEMBER_ADD_FORM,
            multiple: false,
        },
    ))
}
