//! `/me` and `/me/token`: the token's own user and token, and the logout (FR-AUTH-042,
//! FR-AUTH-064; web-api.md, Own user and token).

use std::sync::Arc;

use axum::Router;
use axum::http::StatusCode;
use axum::routing::{delete, get};
use planner_api_types::dto::{MeResponse, MeToken, MeUser};
use planner_business_contracts::services::authentication::IAuthenticationService;
use planner_business_contracts::services::registry::IServices;

use super::convert;
use super::extract::{Api, ApiResult};

/// The routes of this module, relative to `/api/v1`.
pub fn routes<S: IServices>() -> Router<Arc<S>> {
    Router::new()
        .route("/me", get(me::<S>))
        .route("/me/token", delete(revoke_own_token::<S>))
}

/// `GET /me`: the token's user, `email` included, and the token (FR-AUTH-064).
async fn me<S: IServices>(api: Api<S>) -> ApiResult<axum::Json<MeResponse>> {
    let view = api
        .services
        .authentication()
        .me(&api.caller)
        .await
        .map_err(api.refused())?;
    Ok(axum::Json(MeResponse {
        user: MeUser {
            id: view.user.id.get(),
            name: view.user.name,
            display: view.user.display,
            displayname: view.user.displayname,
            email: view.user.email,
        },
        token: MeToken {
            id: view.token.id.get(),
            kind: view.token.kind.as_db_str().to_owned(),
            deviceid: view.token.deviceid.as_str().to_owned(),
            issueddt: convert::datetime(view.token.issueddt),
            refresheddt: convert::datetime(view.token.refresheddt),
            expiresdt: convert::datetime(view.token.expiresdt),
            access_expiresdt: convert::datetime(view.token.access_expiresdt),
        },
    }))
}

/// `DELETE /me/token`: revokes the token of the bearer credential (FR-AUTH-042, FR-AUTH-043);
/// 204.
async fn revoke_own_token<S: IServices>(api: Api<S>) -> ApiResult<StatusCode> {
    api.services
        .authentication()
        .revoke_own_token(&api.caller)
        .await
        .map_err(api.refused())?;
    Ok(StatusCode::NO_CONTENT)
}
