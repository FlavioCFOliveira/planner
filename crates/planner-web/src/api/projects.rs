//! `/projects`, `/projects/{p}`, `/projects/{p}/members[/{user_id}]` and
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
use planner_api_types::pagination::{NamePageQuery, Page, PageQuery};
use planner_business_contracts::dto::{
    MemberPatch, NewMemberInput, PageInput, ProjectMember, ProjectSettingsPatch, ReadableProject,
};
use planner_business_contracts::services::access::IAccessService;
use planner_business_contracts::services::projects::IProjectService;
use planner_business_contracts::services::registry::IServices;
use planner_domain::entities::ProjectSettings;

use super::convert;
use super::extract::{Api, ApiJson, ApiPath, ApiQuery, ApiResult, Created, NO_CONTENT};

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
            "/projects/{p}/members/{user_id}",
            axum::routing::patch(update_member::<S>).delete(remove_member::<S>),
        )
        .route("/projects/{p}/user-search", get(search_users::<S>))
}

fn project_item(project: &ReadableProject) -> ProjectItem {
    ProjectItem {
        name: project.name.as_str().to_owned(),
        role: project.role.map(|role| role.as_db_str().to_owned()),
    }
}

fn project_response(name: String, settings: ProjectSettings) -> ProjectResponse {
    ProjectResponse {
        name,
        desc: settings.desc.map(|desc| desc.as_str().to_owned()),
    }
}

fn member(member: ProjectMember) -> Member {
    Member {
        user: convert::user(member.user),
        role: member.role.as_db_str().to_owned(),
    }
}

/// `GET /projects`: the projects the token can read, by name; `after` is a project name,
/// passed through to the business layer, and `next` the last name of a full page (FR-PRJ-001,
/// FR-PRJ-011; web-api.md Project listing).
async fn list_projects<S: IServices>(
    api: Api<S>,
    ApiQuery(query): ApiQuery<NamePageQuery>,
) -> ApiResult<Json<ProjectListResponse>> {
    let page = PageInput {
        after: query.after,
        limit: query.limit,
        order: query.order,
    };
    let projects = api
        .services
        .projects()
        .list_projects(&api.caller, &page)
        .await
        .map_err(api.refused())?;
    Ok(Json(Page {
        items: projects.items.iter().map(project_item).collect(),
        next: projects.next.map(|name| name.as_str().to_owned()),
    }))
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
    Ok(Json(project_response(project, settings)))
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
    Ok(Json(project_response(project, settings)))
}

/// `GET /projects/{p}/members` (FR-ACC-001).
async fn list_members<S: IServices>(
    api: Api<S>,
    ApiPath(project): ApiPath<String>,
    ApiQuery(query): ApiQuery<PageQuery>,
) -> ApiResult<Json<MemberListResponse>> {
    let page = api.page_input::<u32>(query)?;
    let members = api
        .services
        .access()
        .list_members(&api.caller, &project, &page)
        .await
        .map_err(api.refused())?;
    Ok(Json(convert::page(members, member)))
}

/// `POST /projects/{p}/members` (`user`, `role`) (FR-ACC-009, FR-ACC-018).
async fn add_member<S: IServices>(
    api: Api<S>,
    ApiPath(project): ApiPath<String>,
    ApiJson(body): ApiJson<MemberCreateRequest>,
) -> ApiResult<Created<Member>> {
    let input = NewMemberInput {
        user: body.user,
        role: body.role,
    };
    let added = api
        .services
        .access()
        .add_member(&api.caller, &project, &input)
        .await
        .map_err(api.refused())?;
    Ok(Created::at(
        format_args!("/projects/{project}/members/{}", added.user.id.get()),
        member(added),
    ))
}

/// `PATCH /projects/{p}/members/{user_id}` (`role`) (FR-ACC-009, FR-ACC-014).
async fn update_member<S: IServices>(
    api: Api<S>,
    ApiPath((project, user_id)): ApiPath<(String, u32)>,
    ApiJson(body): ApiJson<MemberPatchRequest>,
) -> ApiResult<Json<Member>> {
    let patch = MemberPatch { role: body.role };
    let updated = api
        .services
        .access()
        .update_member(&api.caller, &project, user_id, &patch)
        .await
        .map_err(api.refused())?;
    Ok(Json(member(updated)))
}

/// `DELETE /projects/{p}/members/{user_id}` (FR-ACC-009, FR-ACC-014).
async fn remove_member<S: IServices>(
    api: Api<S>,
    ApiPath((project, user_id)): ApiPath<(String, u32)>,
) -> ApiResult<impl IntoResponse> {
    api.services
        .access()
        .remove_member(&api.caller, &project, user_id)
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
