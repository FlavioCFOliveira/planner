//! `/projects`, `/projects/{p}`, `/projects/{p}/members[/{user}]` and
//! `/projects/{p}/user-search`: token clients read projects, manage membership and search users
//! (FR-PRJ-001, FR-PRJ-010, FR-ACC-001, FR-ACC-009, FR-ACC-019, FR-ACC-020).
//!
//! Projects are addressed by name (W6); level and role are checked by the services (LA1).

use std::sync::Arc;

use axum::response::IntoResponse;
use axum::routing::get;
use axum::{Json, Router};
use planner_api_types::dto::{
    Member, MemberCreateRequest, MemberListResponse, MemberPatchRequest, ProjectItem,
    ProjectListResponse, ProjectPatchRequest, ProjectResponse, UserSearchQuery, UserSearchResponse,
};
use planner_api_types::pagination::PageQuery;
use planner_business_contracts::dto::{
    MemberPatch, NewMemberInput, ProjectMember, ProjectSettingsPatch, ProjectSettingsView,
    ReadableProject, UserInput,
};
use planner_business_contracts::services::access::IAccessService;
use planner_business_contracts::services::projects::IProjectService;
use planner_business_contracts::services::registry::IServices;

use super::convert;
use super::extract::{
    Api, ApiFilterQuery, ApiJson, ApiPath, ApiQuery, ApiResult, Created, NO_CONTENT, page_input,
};

/// The routes of this module, relative to `/api/v1`.
pub fn routes<S: IServices>() -> Router<Arc<S>> {
    Router::new()
        .route("/projects", get(list_projects::<S>))
        .route(
            "/projects/{p}",
            get(get_project::<S>).patch(update_project::<S>),
        )
        .route(
            "/projects/{p}/members",
            get(list_members::<S>).post(add_member::<S>),
        )
        .route(
            "/projects/{p}/members/{user}",
            axum::routing::patch(update_member::<S>).delete(remove_member::<S>),
        )
        .route("/projects/{p}/user-search", get(search_users::<S>))
}

fn project_item(project: &ReadableProject) -> ProjectItem {
    ProjectItem {
        name: project.name.as_str().to_owned(),
        role: project.role.map(|role| role.as_str().to_owned()),
    }
}

fn project_response(settings: &ProjectSettingsView) -> ProjectResponse {
    ProjectResponse {
        name: settings.name.as_str().to_owned(),
        desc: settings.desc.as_ref().map(|desc| desc.as_str().to_owned()),
    }
}

fn member(member: ProjectMember) -> Member {
    Member {
        user: convert::user(member.user),
        email: member.email,
        role: member.role.as_str().to_owned(),
    }
}

/// `GET /projects` (`limit`, `offset`, `order`): the projects the token can read, by name
/// (FR-PRJ-001, FR-PRJ-011; web-api.md Project listing).
async fn list_projects<S: IServices>(
    api: Api<S>,
    ApiQuery(query): ApiQuery<PageQuery>,
) -> ApiResult<Json<ProjectListResponse>> {
    let page = page_input(query);
    let projects = api
        .services
        .projects()
        .list_projects(&api.caller, &page)
        .await
        .map_err(api.refused())?;
    Ok(Json(convert::page(projects, |project| {
        project_item(&project)
    })))
}

/// `GET /projects/{p}`: the project and its description (FR-PRJ-010).
async fn get_project<S: IServices>(
    api: Api<S>,
    ApiPath(project): ApiPath<String>,
) -> ApiResult<Json<ProjectResponse>> {
    let settings = api
        .services
        .projects()
        .get_settings(&api.caller, &project)
        .await
        .map_err(api.refused())?;
    Ok(Json(project_response(&settings)))
}

/// `PATCH /projects/{p}` (`desc`) (FR-PRJ-010).
async fn update_project<S: IServices>(
    api: Api<S>,
    ApiPath(project): ApiPath<String>,
    ApiJson(body): ApiJson<ProjectPatchRequest>,
) -> ApiResult<Json<ProjectResponse>> {
    let patch = ProjectSettingsPatch { desc: body.desc };
    let settings = api
        .services
        .projects()
        .update_settings(&api.caller, &project, &patch)
        .await
        .map_err(api.refused())?;
    Ok(Json(project_response(&settings)))
}

/// `GET /projects/{p}/members` (`role`, `search`, `limit`, `offset`, `order`) (FR-ACC-001,
/// FR-ACC-028).
async fn list_members<S: IServices>(
    api: Api<S>,
    ApiPath(project): ApiPath<String>,
    query: ApiFilterQuery,
) -> ApiResult<Json<MemberListResponse>> {
    let input = api.planning_list(query)?;
    let members = api
        .services
        .access()
        .list_members(&api.caller, &project, &input)
        .await
        .map_err(api.refused())?;
    Ok(Json(convert::page(members.page, member)))
}

/// The path segment `{user}` of a membership operation (W17): only the digits `0`–`9` are a
/// user id, which must fit an unsigned 32-bit integer (else 400 `INVALID_REQUEST`, P6); any
/// other value, already percent-decoded by `Path` [S157], is an `email`.
fn member_segment<S>(api: &Api<S>, segment: String) -> ApiResult<UserInput> {
    if !segment.is_empty() && segment.bytes().all(|b| b.is_ascii_digit()) {
        segment
            .parse::<u32>()
            .map(UserInput::from)
            .map_err(|_| api.invalid("The user id in the path is out of range."))
    } else {
        Ok(UserInput::IdOrEmail(segment))
    }
}

/// `POST /projects/{p}/members` (`user`: id or `email`, `role`) (FR-ACC-009, FR-ACC-018,
/// FR-CLI-018…020).
async fn add_member<S: IServices>(
    api: Api<S>,
    ApiPath(project): ApiPath<String>,
    ApiJson(body): ApiJson<MemberCreateRequest>,
) -> ApiResult<Created<Member>> {
    let input = NewMemberInput {
        user: body.user.map(convert::user_input),
        role: body.role,
    };
    let added = api
        .services
        .access()
        .add_member(&api.caller, &project, &input)
        .await
        .map_err(api.refused())?;
    api.created(
        &project,
        format_args!("/members/{}", added.user.id.get()),
        member(added),
    )
}

/// `PATCH /projects/{p}/members/{user}` (`role`; `{user}` id or `email`) (FR-ACC-009,
/// FR-ACC-014, FR-CLI-018…020).
async fn update_member<S: IServices>(
    api: Api<S>,
    ApiPath((project, user)): ApiPath<(String, String)>,
    ApiJson(body): ApiJson<MemberPatchRequest>,
) -> ApiResult<Json<Member>> {
    let user = member_segment(&api, user)?;
    let patch = MemberPatch { role: body.role };
    let updated = api
        .services
        .access()
        .update_member(&api.caller, &project, &user, &patch)
        .await
        .map_err(api.refused())?;
    Ok(Json(member(updated)))
}

/// `DELETE /projects/{p}/members/{user}` (`{user}` id or `email`) (FR-ACC-009, FR-ACC-014,
/// FR-CLI-018…020).
async fn remove_member<S: IServices>(
    api: Api<S>,
    ApiPath((project, user)): ApiPath<(String, String)>,
) -> ApiResult<impl IntoResponse> {
    let user = member_segment(&api, user)?;
    api.services
        .access()
        .remove_member(&api.caller, &project, &user)
        .await
        .map_err(api.refused())?;
    Ok(NO_CONTENT)
}

/// `GET /projects/{p}/user-search` (`q`): the first 20 active users and `more`, not paged
/// (FR-ACC-019, FR-ACC-020). An absent `q` is the empty term, which the business layer refuses
/// as shorter than 2 code points (web-api.md User search, Short term).
async fn search_users<S: IServices>(
    api: Api<S>,
    ApiPath(project): ApiPath<String>,
    ApiQuery(query): ApiQuery<UserSearchQuery>,
) -> ApiResult<Json<UserSearchResponse>> {
    let result = api
        .services
        .access()
        .search_project_users(
            &api.caller,
            &project,
            query.q.as_deref().unwrap_or_default(),
        )
        .await
        .map_err(api.refused())?;
    Ok(Json(UserSearchResponse {
        items: result.items.into_iter().map(convert::user).collect(),
        more: result.more,
    }))
}
