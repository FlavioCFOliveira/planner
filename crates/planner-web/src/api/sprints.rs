//! `/projects/{p}/sprints[/{id}]`, `…/activate` and `…/close`: token clients manage Sprints and
//! their state (FR-SPR-*). Transitions and frozen-state rules are the service's (LA1).

use std::sync::Arc;

use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use planner_api_types::dto::{
    BulkAssignmentRequest, BulkAssignmentResponse, Sprint, SprintCreateRequest, SprintListResponse,
    SprintPatchRequest,
};
use planner_api_types::pagination::PageQuery;
use planner_business_contracts::dto::{BulkAssignmentInput, NewSprintInput, SprintPatch};
use planner_business_contracts::services::registry::IServices;
use planner_business_contracts::services::sprints::ISprintService;

use super::convert;
use super::extract::{Api, ApiJson, ApiPath, ApiQuery, ApiResult, Created, NO_CONTENT, page_input};

/// The routes of this module, relative to `/api/v1`.
pub fn routes<S: IServices>() -> Router<Arc<S>> {
    Router::new()
        .route("/projects/{p}/sprints/{id}/assign", post(assign::<S>))
        .route("/projects/{p}/sprints/{id}/unassign", post(unassign::<S>))
        .route(
            "/projects/{p}/sprints",
            get(list_sprints::<S>).post(create_sprint::<S>),
        )
        .route(
            "/projects/{p}/sprints/{id}",
            get(get_sprint::<S>)
                .patch(update_sprint::<S>)
                .delete(delete_sprint::<S>),
        )
        .route(
            "/projects/{p}/sprints/{id}/activate",
            post(activate_sprint::<S>),
        )
        .route("/projects/{p}/sprints/{id}/close", post(close_sprint::<S>))
}

/// `GET /projects/{p}/sprints` (`limit`, `offset`, `order`) (FR-SPR-002).
async fn list_sprints<S: IServices>(
    api: Api<S>,
    ApiPath(project): ApiPath<String>,
    ApiQuery(query): ApiQuery<PageQuery>,
) -> ApiResult<Json<SprintListResponse>> {
    let page = page_input(query);
    let sprints = api
        .services
        .sprints()
        .list_sprints(&api.caller, &project, &page)
        .await
        .map_err(api.refused())?;
    Ok(Json(convert::page(sprints, |view| convert::sprint(&view))))
}

/// `POST /projects/{p}/sprints` (FR-SPR-003…006).
async fn create_sprint<S: IServices>(
    api: Api<S>,
    ApiPath(project): ApiPath<String>,
    ApiJson(body): ApiJson<SprintCreateRequest>,
) -> ApiResult<Created<Sprint>> {
    let input = NewSprintInput {
        name: body.name,
        goal: body.goal,
        startdt: body.startdt,
        enddt: body.enddt,
    };
    let sprint = api
        .services
        .sprints()
        .create_sprint(&api.caller, &project, &input)
        .await
        .map_err(api.refused())?;
    Ok(Created::at(
        format_args!("/projects/{project}/sprints/{}", sprint.sprint.id.get()),
        convert::sprint(&sprint),
    ))
}

/// `GET /projects/{p}/sprints/{id}`.
async fn get_sprint<S: IServices>(
    api: Api<S>,
    ApiPath((project, id)): ApiPath<(String, u16)>,
) -> ApiResult<Json<Sprint>> {
    let sprint = api
        .services
        .sprints()
        .get_sprint(&api.caller, &project, id)
        .await
        .map_err(api.refused())?;
    Ok(Json(convert::sprint(&sprint)))
}

/// `PATCH /projects/{p}/sprints/{id}` (FR-SPR-022): an omitted member is unchanged, `null`
/// clears the goal.
async fn update_sprint<S: IServices>(
    api: Api<S>,
    ApiPath((project, id)): ApiPath<(String, u16)>,
    ApiJson(body): ApiJson<SprintPatchRequest>,
) -> ApiResult<Json<Sprint>> {
    let patch = SprintPatch {
        name: body.name,
        goal: body.goal,
        startdt: body.startdt,
        enddt: body.enddt,
    };
    let sprint = api
        .services
        .sprints()
        .update_sprint(&api.caller, &project, id, &patch)
        .await
        .map_err(api.refused())?;
    Ok(Json(convert::sprint(&sprint)))
}

/// `DELETE /projects/{p}/sprints/{id}` (FR-SPR-021, FR-SPR-023).
async fn delete_sprint<S: IServices>(
    api: Api<S>,
    ApiPath((project, id)): ApiPath<(String, u16)>,
) -> ApiResult<impl IntoResponse> {
    api.services
        .sprints()
        .delete_sprint(&api.caller, &project, id)
        .await
        .map_err(api.refused())?;
    Ok(NO_CONTENT)
}

/// `POST /projects/{p}/sprints/{id}/activate` (FR-SPR-007, FR-SPR-008).
async fn activate_sprint<S: IServices>(
    api: Api<S>,
    ApiPath((project, id)): ApiPath<(String, u16)>,
) -> ApiResult<Json<Sprint>> {
    let sprint = api
        .services
        .sprints()
        .activate_sprint(&api.caller, &project, id)
        .await
        .map_err(api.refused())?;
    Ok(Json(convert::sprint(&sprint)))
}

/// `POST /projects/{p}/sprints/{id}/close` (FR-SPR-007, FR-SPR-009).
async fn close_sprint<S: IServices>(
    api: Api<S>,
    ApiPath((project, id)): ApiPath<(String, u16)>,
) -> ApiResult<Json<Sprint>> {
    let sprint = api
        .services
        .sprints()
        .close_sprint(&api.caller, &project, id)
        .await
        .map_err(api.refused())?;
    Ok(Json(convert::sprint(&sprint)))
}

/// `POST /projects/{p}/sprints/{id}/assign` (`{"wiids": [...]}`): the bulk assignment, 200
/// `{"changed", "unchanged"}` (FR-SPR-025…029; W11).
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
        .sprints()
        .assign(&api.caller, &project, id, &input)
        .await
        .map_err(api.refused())?;
    Ok(Json(convert::bulk_result(&result)))
}

/// `POST /projects/{p}/sprints/{id}/unassign` (`{"wiids": [...]}`): the bulk unassignment,
/// 200 `{"changed", "unchanged"}` (FR-SPR-025…029; W11).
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
        .sprints()
        .unassign(&api.caller, &project, id, &input)
        .await
        .map_err(api.refused())?;
    Ok(Json(convert::bulk_result(&result)))
}
