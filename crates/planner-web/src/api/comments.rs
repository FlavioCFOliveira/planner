//! `/projects/{p}/workitems/{id}/comments` and `/projects/{p}/comments/{id}`: token clients
//! read and write the work log (FR-CMT-*). Who may edit or delete a comment is decided by the
//! service (FR-CMT-006, FR-CMT-007, FR-CMT-010; LA1).

use std::sync::Arc;

use axum::response::IntoResponse;
use axum::routing::get;
use axum::{Json, Router};
use planner_api_types::dto::{
    Comment, CommentCreateRequest, CommentListResponse, CommentPatchRequest,
};
use planner_api_types::pagination::PageQuery;
use planner_business_contracts::dto::{CommentPatch, NewCommentInput};
use planner_business_contracts::services::comments::ICommentService;
use planner_business_contracts::services::registry::IServices;

use super::convert;
use super::extract::{Api, ApiJson, ApiPath, ApiQuery, ApiResult, Created, NO_CONTENT, page_input};

/// The routes of this module, relative to `/api/v1`.
pub fn routes<S: IServices>() -> Router<Arc<S>> {
    Router::new()
        .route(
            "/projects/{p}/workitems/{id}/comments",
            get(list_comments::<S>).post(create_comment::<S>),
        )
        .route(
            "/projects/{p}/comments/{id}",
            get(get_comment::<S>)
                .patch(update_comment::<S>)
                .delete(delete_comment::<S>),
        )
}

/// `GET /projects/{p}/workitems/{id}/comments` (`limit`, `offset`, `order`) (FR-CMT-002).
async fn list_comments<S: IServices>(
    api: Api<S>,
    ApiPath((project, work_item_id)): ApiPath<(String, u32)>,
    ApiQuery(query): ApiQuery<PageQuery>,
) -> ApiResult<Json<CommentListResponse>> {
    let page = page_input(query);
    let comments = api
        .services
        .comments()
        .list_comments(&api.caller, &project, work_item_id, &page)
        .await
        .map_err(api.refused())?;
    Ok(Json(convert::page(comments.page, convert::comment)))
}

/// `POST /projects/{p}/workitems/{id}/comments` (FR-CMT-004, FR-CMT-011).
async fn create_comment<S: IServices>(
    api: Api<S>,
    ApiPath((project, work_item_id)): ApiPath<(String, u32)>,
    ApiJson(body): ApiJson<CommentCreateRequest>,
) -> ApiResult<Created<Comment>> {
    let input = NewCommentInput {
        kind: body.kind,
        text: body.text,
    };
    let comment = api
        .services
        .comments()
        .create_comment(&api.caller, &project, work_item_id, &input)
        .await
        .map_err(api.refused())?;
    api.created(
        &project,
        format_args!("/comments/{}", comment.comment.id.get()),
        convert::comment(comment),
    )
}

/// `GET /projects/{p}/comments/{id}`.
async fn get_comment<S: IServices>(
    api: Api<S>,
    ApiPath((project, id)): ApiPath<(String, u32)>,
) -> ApiResult<Json<Comment>> {
    let comment = api
        .services
        .comments()
        .get_comment(&api.caller, &project, id)
        .await
        .map_err(api.refused())?;
    Ok(Json(convert::comment(comment)))
}

/// `PATCH /projects/{p}/comments/{id}` (`text`) (FR-CMT-006, FR-CMT-008).
async fn update_comment<S: IServices>(
    api: Api<S>,
    ApiPath((project, id)): ApiPath<(String, u32)>,
    ApiJson(body): ApiJson<CommentPatchRequest>,
) -> ApiResult<Json<Comment>> {
    let patch = CommentPatch { text: body.text };
    let comment = api
        .services
        .comments()
        .update_comment(&api.caller, &project, id, &patch)
        .await
        .map_err(api.refused())?;
    Ok(Json(convert::comment(comment)))
}

/// `DELETE /projects/{p}/comments/{id}` (FR-CMT-007, FR-CMT-010).
async fn delete_comment<S: IServices>(
    api: Api<S>,
    ApiPath((project, id)): ApiPath<(String, u32)>,
) -> ApiResult<impl IntoResponse> {
    api.services
        .comments()
        .delete_comment(&api.caller, &project, id)
        .await
        .map_err(api.refused())?;
    Ok(NO_CONTENT)
}
