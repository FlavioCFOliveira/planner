//! `/projects/{p}/workitems[/{id}]`, `…/close`, `…/reopen`, `…/tags/{tag_id}` and
//! `…/blocks/{blocked_id}`: token clients maintain Work Items, their state, tags and blocking
//! links (FR-WI-*, FR-CLS-*, FR-TAG-005, FR-TAG-006, FR-VIEW-002, FR-VIEW-006).
//!
//! Closing rules, type checks, levels and visibility are the services' (LA1); a handler only
//! parses, calls one operation and maps its output.

use std::sync::Arc;

use axum::response::IntoResponse;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use planner_api_types::dto::{
    WorkItem, WorkItemCreateRequest, WorkItemDetail, WorkItemListQuery, WorkItemListResponse,
    WorkItemPatchRequest,
};
use planner_business_contracts::dto::{
    NewWorkItemInput, PageInput, WorkItemListInput, WorkItemPatch,
};
use planner_business_contracts::services::registry::IServices;
use planner_business_contracts::services::work_items::IWorkItemService;

use super::assignee;
use super::convert;
use super::extract::{Api, ApiJson, ApiMultiQuery, ApiPath, ApiResult, Created, NO_CONTENT};

/// The routes of this module, relative to `/api/v1`.
pub fn routes<S: IServices>() -> Router<Arc<S>> {
    Router::new()
        .route(
            "/projects/{p}/workitems",
            get(list_work_items::<S>).post(create_work_item::<S>),
        )
        .route(
            "/projects/{p}/workitems/{id}",
            get(get_work_item::<S>)
                .patch(update_work_item::<S>)
                .delete(delete_work_item::<S>),
        )
        .route(
            "/projects/{p}/workitems/{id}/close",
            post(close_work_item::<S>),
        )
        .route(
            "/projects/{p}/workitems/{id}/reopen",
            post(reopen_work_item::<S>),
        )
        .route(
            "/projects/{p}/workitems/{id}/tags/{tag_id}",
            put(apply_tag::<S>).delete(remove_tag::<S>),
        )
        .route(
            "/projects/{p}/workitems/{id}/blocks/{blocked_id}",
            put(add_blocking::<S>).delete(remove_blocking::<S>),
        )
}

/// `GET /projects/{p}/workitems` (`sprint`, `release`, `parent`, `kind` repeatable, `title`,
/// `state`, `assignee`, `no_assignee`, `after`, `limit`, `order`) (FR-VIEW-002, FR-VIEW-006,
/// FR-VIEW-028…034; W10, W20).
async fn list_work_items<S: IServices>(
    api: Api<S>,
    ApiPath(project): ApiPath<String>,
    ApiMultiQuery(query): ApiMultiQuery<WorkItemListQuery>,
) -> ApiResult<Json<WorkItemListResponse>> {
    let assignee = assignee::filter(&api, &project, query.assignee, query.no_assignee).await?;
    let input = WorkItemListInput {
        sprint: query.sprint,
        release: query.release,
        parent: query.parent,
        kinds: query.kind,
        title: query.title,
        state: query.state,
        assignee,
        page: PageInput {
            after: query.after,
            limit: query.limit,
            order: query.order,
        },
    };
    let items = api
        .services
        .work_items()
        .list_work_items(&api.caller, &project, &input)
        .await
        .map_err(api.refused())?;
    Ok(Json(convert::page(items, |view| {
        convert::work_item_view(&view)
    })))
}

/// `POST /projects/{p}/workitems` (FR-WI-002…005, FR-WI-038).
async fn create_work_item<S: IServices>(
    api: Api<S>,
    ApiPath(project): ApiPath<String>,
    ApiJson(body): ApiJson<WorkItemCreateRequest>,
) -> ApiResult<Created<WorkItem>> {
    let assignee = assignee::for_create(&api, &project, body.assignee).await?;
    let input = NewWorkItemInput {
        kind: body.kind,
        title: body.title,
        desc: body.desc,
        parent: body.parent,
        planstart: body.planstart,
        planend: body.planend,
        starteddt: body.starteddt,
        sprint: body.sprint,
        release: body.release,
        assignee,
    };
    let view = api
        .services
        .work_items()
        .create_work_item(&api.caller, &project, &input)
        .await
        .map_err(api.refused())?;
    Ok(Created::at(
        format_args!("/projects/{project}/workitems/{}", view.item.id.get()),
        convert::work_item_view(&view),
    ))
}

/// `GET /projects/{p}/workitems/{id}`.
async fn get_work_item<S: IServices>(
    api: Api<S>,
    ApiPath((project, id)): ApiPath<(String, u32)>,
) -> ApiResult<Json<WorkItemDetail>> {
    let detail = api
        .services
        .work_items()
        .get_work_item(&api.caller, &project, id)
        .await
        .map_err(api.refused())?;
    Ok(Json(convert::work_item_detail(&detail)))
}

/// `PATCH /projects/{p}/workitems/{id}` (FR-WI-022): an omitted member is unchanged, `null`
/// clears an optional one; `assignee` assigns (id or `email`) or unassigns (`null`) (W20).
async fn update_work_item<S: IServices>(
    api: Api<S>,
    ApiPath((project, id)): ApiPath<(String, u32)>,
    ApiJson(body): ApiJson<WorkItemPatchRequest>,
) -> ApiResult<Json<WorkItemDetail>> {
    let assignee = assignee::for_patch(&api, &project, body.assignee).await?;
    let patch = WorkItemPatch {
        kind: body.kind,
        title: body.title,
        desc: body.desc,
        parent: body.parent,
        planstart: body.planstart,
        planend: body.planend,
        starteddt: body.starteddt,
        sprint: body.sprint,
        release: body.release,
        assignee,
    };
    let detail = api
        .services
        .work_items()
        .update_work_item(&api.caller, &project, id, &patch)
        .await
        .map_err(api.refused())?;
    Ok(Json(convert::work_item_detail(&detail)))
}

/// `DELETE /projects/{p}/workitems/{id}` (FR-WI-020).
async fn delete_work_item<S: IServices>(
    api: Api<S>,
    ApiPath((project, id)): ApiPath<(String, u32)>,
) -> ApiResult<impl IntoResponse> {
    api.services
        .work_items()
        .delete_work_item(&api.caller, &project, id)
        .await
        .map_err(api.refused())?;
    Ok(NO_CONTENT)
}

/// `POST /projects/{p}/workitems/{id}/close` (FR-WI-007, closing rules).
async fn close_work_item<S: IServices>(
    api: Api<S>,
    ApiPath((project, id)): ApiPath<(String, u32)>,
) -> ApiResult<Json<WorkItemDetail>> {
    let detail = api
        .services
        .work_items()
        .close_work_item(&api.caller, &project, id)
        .await
        .map_err(api.refused())?;
    Ok(Json(convert::work_item_detail(&detail)))
}

/// `POST /projects/{p}/workitems/{id}/reopen` (FR-WI-008, closing rules).
async fn reopen_work_item<S: IServices>(
    api: Api<S>,
    ApiPath((project, id)): ApiPath<(String, u32)>,
) -> ApiResult<Json<WorkItemDetail>> {
    let detail = api
        .services
        .work_items()
        .reopen_work_item(&api.caller, &project, id)
        .await
        .map_err(api.refused())?;
    Ok(Json(convert::work_item_detail(&detail)))
}

/// `PUT /projects/{p}/workitems/{id}/tags/{tag_id}` (FR-TAG-005, FR-TAG-006).
async fn apply_tag<S: IServices>(
    api: Api<S>,
    ApiPath((project, id, tag_id)): ApiPath<(String, u32, u16)>,
) -> ApiResult<Json<WorkItemDetail>> {
    let detail = api
        .services
        .work_items()
        .apply_tag(&api.caller, &project, id, tag_id)
        .await
        .map_err(api.refused())?;
    Ok(Json(convert::work_item_detail(&detail)))
}

/// `DELETE /projects/{p}/workitems/{id}/tags/{tag_id}` (FR-TAG-005).
async fn remove_tag<S: IServices>(
    api: Api<S>,
    ApiPath((project, id, tag_id)): ApiPath<(String, u32, u16)>,
) -> ApiResult<Json<WorkItemDetail>> {
    let detail = api
        .services
        .work_items()
        .remove_tag(&api.caller, &project, id, tag_id)
        .await
        .map_err(api.refused())?;
    Ok(Json(convert::work_item_detail(&detail)))
}

/// `PUT /projects/{p}/workitems/{id}/blocks/{blocked_id}`: the Issue `{id}` blocks
/// `{blocked_id}` (FR-WI-009, FR-WI-017, FR-WI-023).
async fn add_blocking<S: IServices>(
    api: Api<S>,
    ApiPath((project, id, blocked_id)): ApiPath<(String, u32, u32)>,
) -> ApiResult<impl IntoResponse> {
    api.services
        .work_items()
        .add_blocking(&api.caller, &project, id, blocked_id)
        .await
        .map_err(api.refused())?;
    Ok(NO_CONTENT)
}

/// `DELETE /projects/{p}/workitems/{id}/blocks/{blocked_id}` (FR-WI-009).
async fn remove_blocking<S: IServices>(
    api: Api<S>,
    ApiPath((project, id, blocked_id)): ApiPath<(String, u32, u32)>,
) -> ApiResult<impl IntoResponse> {
    api.services
        .work_items()
        .remove_blocking(&api.caller, &project, id, blocked_id)
        .await
        .map_err(api.refused())?;
    Ok(NO_CONTENT)
}
