//! `/projects/{p}/releases[/{id}]` and `…/release`: token clients manage Releases and release
//! them (FR-REL-*). A Release is released only by `POST …/release`; a `releaseddt` in a `POST`
//! or `PATCH` is passed to the service, which refuses it (`NOT_SETTABLE`, `REL_UNRELEASE`;
//! web-api.md Resource map, Releases).

use std::sync::Arc;

use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use planner_api_types::dto::{
    BulkAssignmentRequest, BulkAssignmentResponse, Release, ReleaseCreateRequest,
    ReleaseListResponse, ReleasePatchRequest, ReleaseReleaseRequest,
};
use planner_api_types::pagination::PageQuery;
use planner_business_contracts::dto::{
    BulkAssignmentInput, NewReleaseInput, ReleaseInput, ReleasePatch,
};
use planner_business_contracts::services::registry::IServices;
use planner_business_contracts::services::releases::IReleaseService;

use super::convert;
use super::extract::{Api, ApiJson, ApiPath, ApiQuery, ApiResult, Created, NO_CONTENT, page_input};

/// The routes of this module, relative to `/api/v1`.
pub fn routes<S: IServices>() -> Router<Arc<S>> {
    Router::new()
        .route("/projects/{p}/releases/{id}/assign", post(assign::<S>))
        .route("/projects/{p}/releases/{id}/unassign", post(unassign::<S>))
        .route(
            "/projects/{p}/releases",
            get(list_releases::<S>).post(create_release::<S>),
        )
        .route(
            "/projects/{p}/releases/{id}",
            get(get_release::<S>)
                .patch(update_release::<S>)
                .delete(delete_release::<S>),
        )
        .route(
            "/projects/{p}/releases/{id}/release",
            post(release_release::<S>),
        )
}

/// `GET /projects/{p}/releases` (`limit`, `offset`, `order`) (FR-REL-002).
async fn list_releases<S: IServices>(
    api: Api<S>,
    ApiPath(project): ApiPath<String>,
    ApiQuery(query): ApiQuery<PageQuery>,
) -> ApiResult<Json<ReleaseListResponse>> {
    let page = page_input(query);
    let releases = api
        .services
        .releases()
        .list_releases(&api.caller, &project, &page)
        .await
        .map_err(api.refused())?;
    Ok(Json(convert::page(releases, |view| {
        convert::release(&view)
    })))
}

/// `POST /projects/{p}/releases` (FR-REL-002).
async fn create_release<S: IServices>(
    api: Api<S>,
    ApiPath(project): ApiPath<String>,
    ApiJson(body): ApiJson<ReleaseCreateRequest>,
) -> ApiResult<Created<Release>> {
    let input = NewReleaseInput {
        name: body.name,
        desc: body.desc,
        plandt: body.plandt,
        releaseddt: body.releaseddt,
    };
    let release = api
        .services
        .releases()
        .create_release(&api.caller, &project, &input)
        .await
        .map_err(api.refused())?;
    Ok(Created::at(
        format_args!("/projects/{project}/releases/{}", release.release.id.get()),
        convert::release(&release),
    ))
}

/// `GET /projects/{p}/releases/{id}`.
async fn get_release<S: IServices>(
    api: Api<S>,
    ApiPath((project, id)): ApiPath<(String, u16)>,
) -> ApiResult<Json<Release>> {
    let release = api
        .services
        .releases()
        .get_release(&api.caller, &project, id)
        .await
        .map_err(api.refused())?;
    Ok(Json(convert::release(&release)))
}

/// `PATCH /projects/{p}/releases/{id}` (FR-REL-019): an omitted member is unchanged, `null`
/// clears an optional one.
async fn update_release<S: IServices>(
    api: Api<S>,
    ApiPath((project, id)): ApiPath<(String, u16)>,
    ApiJson(body): ApiJson<ReleasePatchRequest>,
) -> ApiResult<Json<Release>> {
    let patch = ReleasePatch {
        name: body.name,
        desc: body.desc,
        plandt: body.plandt,
        releaseddt: body.releaseddt,
    };
    let release = api
        .services
        .releases()
        .update_release(&api.caller, &project, id, &patch)
        .await
        .map_err(api.refused())?;
    Ok(Json(convert::release(&release)))
}

/// `DELETE /projects/{p}/releases/{id}` (FR-REL-016, FR-REL-020).
async fn delete_release<S: IServices>(
    api: Api<S>,
    ApiPath((project, id)): ApiPath<(String, u16)>,
) -> ApiResult<impl IntoResponse> {
    api.services
        .releases()
        .delete_release(&api.caller, &project, id)
        .await
        .map_err(api.refused())?;
    Ok(NO_CONTENT)
}

/// `POST /projects/{p}/releases/{id}/release` (`releaseddt`) (FR-REL-004, FR-REL-005,
/// FR-REL-013).
async fn release_release<S: IServices>(
    api: Api<S>,
    ApiPath((project, id)): ApiPath<(String, u16)>,
    ApiJson(body): ApiJson<ReleaseReleaseRequest>,
) -> ApiResult<Json<Release>> {
    let input = ReleaseInput {
        releaseddt: body.releaseddt,
    };
    let release = api
        .services
        .releases()
        .release_release(&api.caller, &project, id, &input)
        .await
        .map_err(api.refused())?;
    Ok(Json(convert::release(&release)))
}

/// `POST /projects/{p}/releases/{id}/assign` (`{"wiids": [...]}`): the bulk assignment, 200
/// `{"changed", "unchanged"}` (FR-REL-022…026; W11).
async fn assign<S: IServices>(
    api: Api<S>,
    ApiPath((project, id)): ApiPath<(String, u16)>,
    ApiJson(body): ApiJson<BulkAssignmentRequest>,
) -> ApiResult<Json<BulkAssignmentResponse>> {
    let input = BulkAssignmentInput {
        wiids: body.wiids.map(convert::numbers),
    };
    let result = api
        .services
        .releases()
        .assign(&api.caller, &project, id, &input)
        .await
        .map_err(api.refused())?;
    Ok(Json(convert::bulk_result(&result)))
}

/// `POST /projects/{p}/releases/{id}/unassign` (`{"wiids": [...]}`): the bulk unassignment,
/// 200 `{"changed", "unchanged"}` (FR-REL-022…026; W11).
async fn unassign<S: IServices>(
    api: Api<S>,
    ApiPath((project, id)): ApiPath<(String, u16)>,
    ApiJson(body): ApiJson<BulkAssignmentRequest>,
) -> ApiResult<Json<BulkAssignmentResponse>> {
    let input = BulkAssignmentInput {
        wiids: body.wiids.map(convert::numbers),
    };
    let result = api
        .services
        .releases()
        .unassign(&api.caller, &project, id, &input)
        .await
        .map_err(api.refused())?;
    Ok(Json(convert::bulk_result(&result)))
}
