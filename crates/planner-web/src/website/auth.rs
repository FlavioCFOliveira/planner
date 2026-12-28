//! The WEBSITE authentication routes (FR-IDN-001, FR-IDN-002; security.md, OIDC login,
//! Pre-login cookie, WEBSITE sessions, CSRF; P2, P4, P8).
//!
//! | Route | Method | Response |
//! |-------|--------|----------|
//! | `/auth/login` (`return`) | GET | 303 to the provider's authorization URL, setting the sealed pre-login cookie |
//! | `/auth/callback` | GET | 303 to the kept `return` path or `/`, expiring the pre-login cookie and setting the session cookie |
//! | `/auth/logout` | POST | 303 to `/`, expiring the session cookie |
//!
//! The presentation layer only seals and unseals the pre-login cookie and sets the cookie
//! attributes (P8); `state`, `nonce`, PKCE, the code exchange and the session are the Identity
//! and Authentication units' (layered-architecture.md, Placement of existing mechanisms). An
//! absent or undecryptable pre-login cookie is passed as absent, and the Identity unit refuses
//! it with `AUTH_LOGIN_INVALID`. `/auth/login` and `/auth/callback` pass the login bucket of
//! the client IP first (P2, 429 `RATE_LIMITED`); `/auth/logout` is a state-changing request and
//! passes the CSRF checks of [`Act`]. A refusal is rendered by [`WebError`].

use axum::Router;
use axum::extract::{FromRequestParts, State};
use axum::http::request::Parts;
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use planner_business_contracts::dto::{LoginCallbackInput, LoginRedirect, LoginSession};
use planner_business_contracts::services::authentication::IAuthenticationService;
use planner_business_contracts::services::identity::IIdentityService;
use planner_business_contracts::services::registry::IServices;

use super::extract::{Act, WebError, WebQuery, WebState, check_names, is_htmx};
use super::render;
use crate::error::{PresentationCode, PresentationRefusal, request_id_in};
use crate::http::p1_client_address::ClientInfo;
use crate::http::p8_cookies;

/// The authentication routes.
pub fn routes<S: IServices>() -> Router<WebState<S>> {
    Router::new()
        .route("/auth/login", get(login::<S>))
        .route("/auth/callback", get(callback::<S>))
        .route("/auth/logout", post(logout::<S>))
}

/// P2: the login bucket of the client IP, checked before `/auth/login` and `/auth/callback`
/// (security.md, Rate limiting).
pub struct LoginBucket;

impl<S: IServices> FromRequestParts<WebState<S>> for LoginBucket {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &WebState<S>) -> Result<Self, Response> {
        let client = ClientInfo::from_request_parts(parts, state).await?;
        state
            .site
            .limits
            .check_login(client.ip)
            .map(|()| Self)
            .map_err(|refusal| WebError::presentation_for(refusal, parts).into_response())
    }
}

/// `GET /auth/login`: the Identity unit's login start, its payload sealed in the pre-login
/// cookie, and a redirect to the authorization URL.
async fn login<S: IServices>(
    _bucket: LoginBucket,
    State(state): State<WebState<S>>,
    WebQuery(query): WebQuery,
    parts: Parts,
) -> Response {
    if let Err(detail) = check_names(&query, &["return"], &[]) {
        return invalid(detail, &parts);
    }
    // The raw `return` value; the Identity unit keeps only a consent page path (FR-AUTH-031).
    let return_to = query.get("return").map(str::to_owned);
    match state
        .services
        .identity()
        .login_start(return_to.as_deref())
        .await
    {
        Ok(LoginRedirect {
            authorization_url,
            prelogin,
            max_age,
        }) => {
            let Ok(location) = HeaderValue::try_from(authorization_url) else {
                tracing::error!("the authorization URL is not a valid header value");
                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
            };
            (
                p8_cookies::seal_login(&state.site.cookie_keys, prelogin, max_age),
                render::see_other(location),
            )
                .into_response()
        }
        Err(error) => refused(error, &parts),
    }
}

/// `GET /auth/callback`: the unsealed pre-login payload and the provider's parameters go to
/// the Identity unit; on success the session cookie is set and the browser goes home. The
/// pre-login cookie is expired in every response, so it is used once.
async fn callback<S: IServices>(
    _bucket: LoginBucket,
    State(state): State<WebState<S>>,
    WebQuery(query): WebQuery,
    parts: Parts,
) -> Response {
    let input = LoginCallbackInput {
        prelogin: p8_cookies::unseal_login(&state.site.cookie_keys, &parts.headers),
        state: query.text("state"),
        code: query.text("code"),
        error: query.text("error"),
    };
    let expire = p8_cookies::expire_login();
    match state.services.identity().login_callback(&input).await {
        Ok(LoginSession {
            session_id,
            max_age,
            return_to,
        }) => {
            // The business layer kept only a relative consent page path (FR-AUTH-031).
            let location = return_to
                .and_then(|path| HeaderValue::try_from(path).ok())
                .unwrap_or_else(|| HeaderValue::from_static("/"));
            (
                expire,
                p8_cookies::session_cookie(session_id, max_age),
                render::see_other(location),
            )
                .into_response()
        }
        Err(error) => (expire, refused(error, &parts)).into_response(),
    }
}

/// `POST /auth/logout`: the Authentication unit deletes the session; the cookie is expired and
/// the browser is sent to `/` with 303 (security.md, WEBSITE sessions).
async fn logout<S: IServices>(Act(web): Act<S>) -> Response {
    match web.services.authentication().logout(&web.caller).await {
        Ok(()) => (
            p8_cookies::expire_session_cookie(),
            render::see_other(HeaderValue::from_static("/")),
        )
            .into_response(),
        Err(error) => WebError::business(error, web.request_id, web.htmx).into_response(),
    }
}

/// The 400 `INVALID_REQUEST` of a request without a session (P6), rendered.
pub(super) fn invalid(detail: String, parts: &Parts) -> Response {
    let refusal = PresentationRefusal::new(PresentationCode::InvalidRequest).with_detail(detail);
    WebError::presentation_for(refusal, parts).into_response()
}

/// A business refusal of a request without a session, rendered.
fn refused(error: planner_business_contracts::error::BusinessError, parts: &Parts) -> Response {
    WebError::business(
        error,
        request_id_in(&parts.extensions),
        is_htmx(&parts.headers),
    )
    .into_response()
}
