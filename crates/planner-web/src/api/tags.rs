//! `/projects/{p}/tags[/{id}]`: token clients read and maintain the project tags
//! (FR-TAG-001…011). Uniqueness, colour and value rules are the service's (LA1).

use std::sync::Arc;

use axum::response::IntoResponse;
use axum::routing::get;
use axum::{Json, Router};
use planner_api_types::dto::{Tag, TagCreateRequest, TagListResponse, TagPatchRequest};
use planner_api_types::pagination::PageQuery;
use planner_business_contracts::dto::{NewTagInput, TagPatch};
use planner_business_contracts::services::registry::IServices;
use planner_business_contracts::services::tags::ITagService;

use super::convert;
use super::extract::{Api, ApiJson, ApiPath, ApiQuery, ApiResult, Created, NO_CONTENT, page_input};

/// The routes of this module, relative to `/api/v1`.
pub fn routes<S: IServices>() -> Router<Arc<S>> {
    Router::new()
        .route(
            "/projects/{p}/tags",
            get(list_tags::<S>).post(create_tag::<S>),
        )
        .route(
            "/projects/{p}/tags/{id}",
            get(get_tag::<S>)
                .patch(update_tag::<S>)
                .delete(delete_tag::<S>),
        )
}

/// `GET /projects/{p}/tags` (`limit`, `offset`, `order`) (FR-TAG-001).
async fn list_tags<S: IServices>(
    api: Api<S>,
    ApiPath(project): ApiPath<String>,
    ApiQuery(query): ApiQuery<PageQuery>,
) -> ApiResult<Json<TagListResponse>> {
    let page = page_input(query);
    let tags = api
        .services
        .tags()
        .list_tags(&api.caller, &project, &page)
        .await
        .map_err(api.refused())?;
    Ok(Json(convert::page(tags, |tag| convert::tag(&tag))))
}

/// `POST /projects/{p}/tags` (FR-TAG-002).
async fn create_tag<S: IServices>(
    api: Api<S>,
    ApiPath(project): ApiPath<String>,
    ApiJson(body): ApiJson<TagCreateRequest>,
) -> ApiResult<Created<Tag>> {
    let input = NewTagInput {
        name: body.name,
        desc: body.desc,
        color: body.color,
        value: body.value,
    };
    let tag = api
        .services
        .tags()
        .create_tag(&api.caller, &project, &input)
        .await
        .map_err(api.refused())?;
    Ok(Created::at(
        format_args!("/projects/{project}/tags/{}", tag.id.get()),
        convert::tag(&tag),
    ))
}

/// `GET /projects/{p}/tags/{id}`: `{id}` is the id of the tag or its written form (FR-TAG-021),
/// as in the two routes below.
async fn get_tag<S: IServices>(
    api: Api<S>,
    ApiPath((project, tag)): ApiPath<(String, String)>,
) -> ApiResult<Json<Tag>> {
    let tag = api
        .services
        .tags()
        .get_tag(&api.caller, &project, &tag)
        .await
        .map_err(api.refused())?;
    Ok(Json(convert::tag(&tag)))
}

/// `PATCH /projects/{p}/tags/{id}` (FR-TAG-009): an omitted member is unchanged, `null`
/// clears an optional one.
async fn update_tag<S: IServices>(
    api: Api<S>,
    ApiPath((project, tag)): ApiPath<(String, String)>,
    ApiJson(body): ApiJson<TagPatchRequest>,
) -> ApiResult<Json<Tag>> {
    let patch = TagPatch {
        name: body.name,
        desc: body.desc,
        color: body.color,
        value: body.value,
    };
    let tag = api
        .services
        .tags()
        .update_tag(&api.caller, &project, &tag, &patch)
        .await
        .map_err(api.refused())?;
    Ok(Json(convert::tag(&tag)))
}

/// `DELETE /projects/{p}/tags/{id}` (FR-TAG-010).
async fn delete_tag<S: IServices>(
    api: Api<S>,
    ApiPath((project, tag)): ApiPath<(String, String)>,
) -> ApiResult<impl IntoResponse> {
    api.services
        .tags()
        .delete_tag(&api.caller, &project, &tag)
        .await
        .map_err(api.refused())?;
    Ok(NO_CONTENT)
}
