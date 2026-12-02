//! `/users/{id}` and `/users/{id}/photo`: any valid token reads any user's name to display and
//! photo (FR-AUTH-027, FR-IDN-021, FR-IDN-006).

use std::sync::Arc;

use axum::Router;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use planner_api_types::dto::User;
use planner_business_contracts::services::identity::IIdentityService;
use planner_business_contracts::services::registry::IServices;

use super::convert;
use super::extract::{Api, ApiPath, ApiResult};

/// The media type of a stored photo (architecture.md, User photo storage).
const IMAGE_WEBP: &str = "image/webp";

/// The routes of this module, relative to `/api/v1`.
pub fn routes<S: IServices>() -> Router<Arc<S>> {
    Router::new()
        .route("/users/{id}", get(user_card::<S>))
        .route("/users/{id}/photo", get(user_photo::<S>))
}

/// `GET /users/{id}`: `id` and `display` (FR-IDN-021, FR-AUTH-027).
async fn user_card<S: IServices>(
    api: Api<S>,
    ApiPath(id): ApiPath<u32>,
) -> ApiResult<axum::Json<User>> {
    let card = api
        .services
        .identity()
        .user_card(&api.caller, id)
        .await
        .map_err(api.refused())?;
    Ok(axum::Json(convert::user(card.user)))
}

/// `GET /users/{id}/photo`: the WebP bytes; a user without a photo is a plain 404, since the
/// service reports no error for it and the presentation raises no business code (LA13).
async fn user_photo<S: IServices>(api: Api<S>, ApiPath(id): ApiPath<u32>) -> ApiResult<Response> {
    let photo = api
        .services
        .identity()
        .user_photo(&api.caller, id)
        .await
        .map_err(api.refused())?;
    Ok(match photo {
        Some(bytes) => (
            [(header::CONTENT_TYPE, HeaderValue::from_static(IMAGE_WEBP))],
            bytes,
        )
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    })
}
