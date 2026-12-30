//! WEBSITE pages of projects, settings and membership (FR-PRJ-001, FR-PRJ-010, FR-ACC-001,
//! FR-ACC-009, FR-ACC-014, FR-ACC-018, FR-ACC-019, FR-ACC-020, FR-ACC-028…035, FR-PRJ-032…035;
//! web-api.md WEBSITE routes).
//!
//! | Route | Methods | Response |
//! |-------|---------|----------|
//! | `/` | GET | 303 to `/projects/{q}`, `q` the current project (FR-PRJ-016, FR-PRJ-017); with no current project, 200 with the page of `/projects`, whose links go to `/projects` |
//! | `/projects` | GET (the filter, `order`, `limit`, `page`) | page: list and filter bar (paged), 303 to the canonical address (FR-PRJ-011, FR-PRJ-012) |
//! | `/projects/{p}` | GET, PATCH (`desc`) | page: the Overview, project with `desc` and `ProjectOverview` / fragment: `desc` |
//! | `/projects/{p}/edit` | GET | fragment: `desc` form, or its dialog for the administration page of the project (FR-PRJ-038) |
//! | `/projects/{p}/members` | GET (the filter, `order`, `limit`, `page`), POST (`user`, `role`) | page: list and filter bar (paged), 303 to the canonical address / `HX-Refresh` |
//! | `/projects/{p}/members/new` | GET | fragment: add dialog |
//! | `/projects/{p}/members/{user_id}` | PATCH (`role`), DELETE | `HX-Refresh` |
//! | `/projects/{p}/members/{user_id}/edit` | GET | fragment: edit dialog |
//! | `/projects/{p}/user-search` | GET (`q`) | fragment: `UserSearchResult` |

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, StatusCode, Uri};
use axum::routing::get;
use planner_business_contracts::dto::{
    MemberPatch, NewMemberInput, PlanningListInput, ProjectSettingsPatch, UserInput,
};
use planner_business_contracts::services::access::IAccessService;
use planner_business_contracts::services::projects::IProjectService;
use planner_business_contracts::services::registry::IServices;
use planner_business_contracts::services::views::IViewService;

use super::extract::{
    Act, ListRequest, Web, WebError, WebPath, WebQuery, WebResult, WebState, Write, deleted_from,
    is_from_list,
};
use super::planning::planning_request;
use super::render::{fragment, page, refresh, see_other};
use crate::templates::projects::{
    DescPlace, MEMBER_ADD_FORM, MemberAddDialog, MemberDialog, Members, PROJECTS_PATH, ProjectDesc,
    ProjectDescDialog, ProjectDescForm, ProjectPage, Projects, UserSearch, member_query,
    project_query,
};
use crate::templates::urls::admin_project_url;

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
        .route("/projects/{p}/members/new", get(new_member::<S>))
        .route(
            "/projects/{p}/members/{user_id}",
            axum::routing::patch(update_member::<S>).delete(remove_member::<S>),
        )
        .route(
            "/projects/{p}/members/{user_id}/edit",
            get(edit_member::<S>),
        )
        .route("/projects/{p}/user-search", get(user_search::<S>))
}

/// `GET /`: the WEBSITE home, 303 See Other to the Overview of the current project, resolved
/// from the remembered-project cookie by the extractor; with no current project, the first page of
/// the project list, whose links go to `/projects` (FR-PRJ-016, FR-PRJ-017; web-api.md WEBSITE
/// routes).
async fn home<S: IServices>(mut web: Web<S>) -> WebResult {
    web.load_switcher().await?;
    let switcher = web.switcher()?;
    if let Some(current) = &switcher.current
        && let Ok(location) = HeaderValue::from_str(&format!("/projects/{}", current.as_str()))
    {
        return Ok(see_other(location));
    }
    let request = ListRequest::new(1, None, None);
    let input = PlanningListInput::default();
    let list = web
        .run(web.services.projects().list_projects(&web.caller, &input))
        .await?;
    Ok(page(
        StatusCode::OK,
        &Projects {
            caller: &web.ctx,
            list: &list,
            at: request.at(&list.page),
        },
    ))
}

/// `GET /projects`: the project list page under the filter of the address (FR-PRJ-011, FR-PRJ-012,
/// FR-PRJ-032…035; web-api.md List pages). An address that is not in canonical form is answered with
/// 303 to the canonical one.
async fn projects<S: IServices>(mut web: Web<S>, WebQuery(query): WebQuery, uri: Uri) -> WebResult {
    let (request, input) = planning_request(&web, query)?;
    let list = web
        .run(web.services.projects().list_projects(&web.caller, &input))
        .await?;
    let filter = project_query(&list);
    if let Some(canonical) = request.canonical(&uri, PROJECTS_PATH, filter, &list.page) {
        return Ok(canonical);
    }
    web.load_switcher().await?;
    Ok(page(
        StatusCode::OK,
        &Projects {
            caller: &web.ctx,
            list: &list,
            at: request.at(&list.page),
        },
    ))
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

/// Whether the request comes from the administration page of `p`, which shows the same description and
/// the same members (FR-PRJ-036): it chooses only what is shown.
fn of_administration<S: IServices>(
    web: &Web<S>,
    state: &WebState<S>,
    headers: &HeaderMap,
    p: &str,
) -> Result<bool, WebError> {
    let page = admin_project_url(&web.project_name(p)?).to_string();
    Ok(is_from_list(&state.site.public_origin, headers, &page))
}

/// `PATCH /projects/{p}` (`desc`): the description fragment, as the page that sent it shows it
/// (FR-PRJ-010, FR-PRJ-038).
async fn update_settings<S: IServices>(
    WebPath(p): WebPath<String>,
    State(state): State<WebState<S>>,
    headers: HeaderMap,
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
            place: if of_administration(&web, &state, &headers, &p)? {
                DescPlace::Administration
            } else {
                DescPlace::Overview
            },
        },
    ))
}

/// `GET /projects/{p}/edit`: the description form, with the level and role of the `PATCH`; a dialog for
/// the administration page (FR-PRJ-038).
async fn edit_settings<S: IServices>(
    web: Web<S>,
    WebPath(p): WebPath<String>,
    State(state): State<WebState<S>>,
    headers: HeaderMap,
) -> WebResult {
    let project = web
        .run(web.services.projects().settings_context(&web.caller, &p))
        .await?;
    let settings = web
        .run(web.services.projects().get_settings(&web.caller, &p))
        .await?;
    if of_administration(&web, &state, &headers, &p)? {
        return Ok(fragment(
            StatusCode::OK,
            &ProjectDescDialog {
                project: &project,
                settings: &settings,
                csrf_token: web.csrf(),
            },
        ));
    }
    Ok(fragment(
        StatusCode::OK,
        &ProjectDescForm {
            project: &project,
            settings: &settings,
            csrf_token: web.csrf(),
        },
    ))
}

/// `GET /projects/{p}/members`: the member list under the filter of the address (FR-ACC-028…035;
/// web-api.md List pages). An address that is not in canonical form is answered with 303 to the
/// canonical one.
async fn members<S: IServices>(
    mut web: Web<S>,
    WebPath(p): WebPath<String>,
    WebQuery(query): WebQuery,
    uri: Uri,
) -> WebResult {
    let (request, input) = planning_request(&web, query)?;
    let list = web
        .run(web.services.access().list_members(&web.caller, &p, &input))
        .await?;
    let path = web.in_project(&p, "/members")?;
    if let Some(canonical) = request.canonical(&uri, &path, member_query(&list), &list.page) {
        return Ok(canonical);
    }
    let project = web.project(&p).await?;
    web.load_switcher().await?;
    Ok(page(
        StatusCode::OK,
        &Members {
            caller: &web.ctx,
            project: &project,
            list: &list,
            at: request.at(&list.page),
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

/// `GET /projects/{p}/members/new`: the add dialog, with the level and role of the `POST`.
async fn new_member<S: IServices>(web: Web<S>, WebPath(p): WebPath<String>) -> WebResult {
    let project = web
        .run(web.services.projects().settings_context(&web.caller, &p))
        .await?;
    Ok(fragment(
        StatusCode::OK,
        &MemberAddDialog {
            project: &project,
            csrf_token: web.csrf(),
        },
    ))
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

/// `GET /projects/{p}/members/{user_id}/edit`: the edit dialog, with the level and role of the
/// `PATCH`.
async fn edit_member<S: IServices>(
    web: Web<S>,
    WebPath((p, user)): WebPath<(String, String)>,
) -> WebResult {
    let user = member(&web, &user)?;
    let project = web
        .run(web.services.projects().settings_context(&web.caller, &p))
        .await?;
    let member = web
        .run(web.services.access().get_member(&web.caller, &p, &user))
        .await?;
    Ok(fragment(
        StatusCode::OK,
        &MemberDialog {
            project: &project,
            member: &member,
            csrf_token: web.csrf(),
        },
    ))
}

/// `PATCH /projects/{p}/members/{user_id}` (`role`): `HX-Refresh`.
async fn update_member<S: IServices>(
    WebPath((p, user)): WebPath<(String, String)>,
    Write { web, form }: Write<S>,
) -> WebResult {
    let user = member(&web, &user)?;
    web.accept(&form, &["role"], &[])?;
    let patch = MemberPatch {
        role: form.patch_text("role"),
    };
    web.run(
        web.services
            .access()
            .update_member(&web.caller, &p, &user, &patch),
    )
    .await?;
    Ok(refresh())
}

/// `DELETE /projects/{p}/members/{user_id}`: `HX-Refresh`, on the two pages that show the member list
/// (FR-ACC-034, FR-PRJ-039).
async fn remove_member<S: IServices>(
    WebPath((p, user)): WebPath<(String, String)>,
    State(state): State<WebState<S>>,
    headers: HeaderMap,
    Act(web): Act<S>,
) -> WebResult {
    let user = member(&web, &user)?;
    web.run(web.services.access().remove_member(&web.caller, &p, &user))
        .await?;
    if of_administration(&web, &state, &headers, &p)? {
        return Ok(refresh());
    }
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
