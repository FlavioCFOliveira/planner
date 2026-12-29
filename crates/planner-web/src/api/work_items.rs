//! `/projects/{p}/workitems[/{id}]`, `…/bulk` ([`bulk`]), `…/close`, `…/reopen`, `…/tags/{tag_id}` and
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
    TagApplication, WorkItem, WorkItemCreateRequest, WorkItemDetail, WorkItemListResponse,
    WorkItemPatchRequest,
};
use planner_business_contracts::dto::{
    NewWorkItemInput, PageInput, WorkItemListInput, WorkItemPatch,
};
use planner_business_contracts::services::registry::IServices;
use planner_business_contracts::services::work_items::IWorkItemService;

use super::extract::{Api, ApiFilterQuery, ApiJson, ApiPath, ApiResult, Created, NO_CONTENT};
use super::{bulk, convert};
use crate::filter::API_LIST_KEYS;

/// The routes of this module, relative to `/api/v1`.
pub fn routes<S: IServices>() -> Router<Arc<S>> {
    Router::new()
        .route(
            "/projects/{p}/workitems",
            get(list_work_items::<S>).post(create_work_item::<S>),
        )
        .route("/projects/{p}/workitems/bulk", post(bulk::edit::<S>))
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

/// `GET /projects/{p}/workitems` (the filter of web-api.md Work Item filter, W21; `limit`,
/// `offset`, `order`) (FR-VIEW-002, FR-VIEW-035…046). The filter as applied is not returned:
/// `/api/v1` returns the page only (business-outputs.md Work Item filter).
async fn list_work_items<S: IServices>(
    api: Api<S>,
    ApiPath(project): ApiPath<String>,
    query: ApiFilterQuery,
) -> ApiResult<Json<WorkItemListResponse>> {
    let (filter, page) = api.split(query, API_LIST_KEYS)?;
    let input = WorkItemListInput {
        filter,
        page: PageInput {
            limit: page.limit,
            offset: page.offset,
            page: None,
            order: page.order,
        },
    };
    let view = api
        .services
        .work_items()
        .list_work_items(&api.caller, &project, &input)
        .await
        .map_err(api.refused())?;
    Ok(Json(convert::page(view.page, |item| {
        convert::work_item_view(&item)
    })))
}

/// `POST /projects/{p}/workitems` (FR-WI-002…005, FR-WI-038, FR-WI-039): `tags`, the tags
/// applied in the same operation (W23), by id or by written form (FR-TAG-021).
async fn create_work_item<S: IServices>(
    api: Api<S>,
    ApiPath(project): ApiPath<String>,
    ApiJson(body): ApiJson<WorkItemCreateRequest>,
) -> ApiResult<Created<WorkItem>> {
    let input = NewWorkItemInput {
        kind: body.kind,
        title: body.title,
        desc: body.desc,
        parent: body.parent.map(convert::number),
        planstart: body.planstart,
        planend: body.planend,
        starteddt: body.starteddt,
        sprint: body.sprint.map(convert::number),
        release: body.release.map(convert::number),
        assignee: body.assignee.map(convert::user_input),
        tags: convert::numbers(body.tags),
    };
    let view = api
        .services
        .work_items()
        .create_work_item(&api.caller, &project, &input)
        .await
        .map_err(api.refused())?;
    api.created(
        &project,
        format_args!("/workitems/{}", view.item.id.get()),
        convert::work_item_view(&view),
    )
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
    let patch = WorkItemPatch {
        kind: body.kind,
        title: body.title,
        desc: body.desc,
        parent: body.parent.map(|id| id.map(convert::number)),
        planstart: body.planstart,
        planend: body.planend,
        starteddt: body.starteddt,
        starteddt_stored: body.starteddt_stored,
        sprint: body.sprint.map(|id| id.map(convert::number)),
        release: body.release.map(|id| id.map(convert::number)),
        assignee: body.assignee.map(|user| user.map(convert::user_input)),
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

/// `PUT /projects/{p}/workitems/{id}/tags/{tag_id}` (FR-TAG-005, FR-TAG-006, FR-TAG-016): the
/// tag by its id or its written form (FR-TAG-021).
async fn apply_tag<S: IServices>(
    api: Api<S>,
    ApiPath((project, id, tag)): ApiPath<(String, u32, String)>,
) -> ApiResult<Json<TagApplication>> {
    let application = api
        .services
        .work_items()
        .apply_tag(&api.caller, &project, id, &tag)
        .await
        .map_err(api.refused())?;
    Ok(Json(convert::tag_application(&application)))
}

/// `DELETE /projects/{p}/workitems/{id}/tags/{tag_id}` (FR-TAG-005).
async fn remove_tag<S: IServices>(
    api: Api<S>,
    ApiPath((project, id, tag)): ApiPath<(String, u32, String)>,
) -> ApiResult<Json<WorkItemDetail>> {
    let detail = api
        .services
        .work_items()
        .remove_tag(&api.caller, &project, id, &tag)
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
