//! `POST /api/v1/oauth/token`: the code exchange and the refresh of the CLI login, in the
//! OAuth 2.0 wire format (web-api.md W9, Token endpoint; security.md, Code exchange, Refresh).
//!
//! The one `/api/v1` route without a bearer credential, so it is outside the token
//! authentication. In order:
//!
//! 1. P3: 403 `HTTPS_REQUIRED` unless the request arrived over HTTPS or directly on loopback
//!    (security.md, Request authentication);
//! 2. P2: the token endpoint bucket of the client IP, before any database read, then the
//!    failed token authentication bucket (429 `RATE_LIMITED`);
//! 3. P6: the `application/x-www-form-urlencoded` body; a member repeated, `grant_type`
//!    missing or unknown, is refused without calling a service;
//! 4. `IAuthenticationService::exchange_code` or `refresh`, with `X-Device-Id`.
//!
//! Success: 200, the RFC 6749 §5.1 body with `Cache-Control: no-store` and `Pragma: no-cache`.
//! A refusal of the endpoint is an RFC 6749 §5.2 body (400) with the planner members `code`,
//! `requirement` and `request_id`; each `invalid_grant` is charged to the failed token
//! authentication bucket. `403 HTTPS_REQUIRED`, `429 RATE_LIMITED`, 413 and the 5xx keep their
//! problem details form (web-api.md, Token endpoint). Neither the body nor the credentials are
//! logged (operations.md, Never logged).

use std::sync::Arc;

use axum::Router;
use axum::extract::{FromRequest, Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Form, Json};
use planner_api_types::dto::{OAuthErrorResponse, OAuthTokenResponse};
use planner_business_contracts::dto::{CodeExchangeInput, IssuedToken, RefreshInput};
use planner_business_contracts::error::{BusinessError, Code};
use planner_business_contracts::services::authentication::IAuthenticationService;
use planner_business_contracts::services::registry::IServices;

use super::PREFIX;
use super::auth::X_DEVICE_ID;
use super::convert;
use crate::error::{ApiError, PresentationCode, request_id_in};
use crate::http::p1_client_address::{ClientInfo, Scheme};
use crate::http::p2_rate_limit::RateLimits;
use crate::http::p7_request_id::RequestId;

/// The path of the token endpoint.
pub const TOKEN_PATH: &str = "/oauth/token";

/// The state of the token endpoint: the services and the rate-limit buckets.
pub struct OAuthState<S> {
    /// The services (LA15).
    pub services: Arc<S>,
    /// The P2 buckets.
    pub limits: Arc<RateLimits>,
}

impl<S> Clone for OAuthState<S> {
    fn clone(&self) -> Self {
        Self {
            services: Arc::clone(&self.services),
            limits: Arc::clone(&self.limits),
        }
    }
}

/// The route of the token endpoint, `/api/v1/oauth/token`.
pub fn routes<S: IServices>() -> Router<OAuthState<S>> {
    Router::new().route(&format!("{PREFIX}{TOKEN_PATH}"), post(token::<S>))
}

/// The RFC 6749 `error` of a refusal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OAuthError {
    InvalidRequest,
    UnsupportedGrantType,
    InvalidClient,
    InvalidGrant,
}

impl OAuthError {
    const fn as_str(self) -> &'static str {
        match self {
            Self::InvalidRequest => "invalid_request",
            Self::UnsupportedGrantType => "unsupported_grant_type",
            Self::InvalidClient => "invalid_client",
            Self::InvalidGrant => "invalid_grant",
        }
    }
}

/// The RFC 6749 error of a business refusal; `None` for a failure answered as problem
/// details (5xx).
const fn oauth_error(code: Code) -> Option<OAuthError> {
    match code {
        Code::ValidationFailed => Some(OAuthError::InvalidRequest),
        Code::AuthClientInvalid => Some(OAuthError::InvalidClient),
        Code::AuthCodeInvalid
        | Code::AuthCodeExpired
        | Code::AuthPkceMismatch
        | Code::IdnDeactivated
        | Code::RefreshInvalid
        | Code::RefreshReused
        | Code::RefreshExpired
        | Code::TokenRevoked
        | Code::DeviceMismatch => Some(OAuthError::InvalidGrant),
        _ => None,
    }
}

/// `Cache-Control: no-store` and `Pragma: no-cache` on a token endpoint answer (RFC 6749 §5.1).
fn no_store(mut response: Response) -> Response {
    let headers = response.headers_mut();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(header::PRAGMA, HeaderValue::from_static("no-cache"));
    response
}

/// An RFC 6749 §5.2 error body with the planner members (W9).
fn refusal(
    error: OAuthError,
    code: &str,
    requirement: Option<&str>,
    description: &str,
    request_id: &RequestId,
) -> Response {
    no_store(
        (
            StatusCode::BAD_REQUEST,
            Json(OAuthErrorResponse {
                error: error.as_str().to_owned(),
                error_description: description.to_owned(),
                code: code.to_owned(),
                requirement: requirement.map(str::to_owned),
                request_id: request_id.as_str().to_owned(),
            }),
        )
            .into_response(),
    )
}

/// `invalid_request` with `INVALID_REQUEST`, raised by P6.
fn invalid_request(description: &str, request_id: &RequestId) -> Response {
    refusal(
        OAuthError::InvalidRequest,
        PresentationCode::InvalidRequest.as_str(),
        None,
        description,
        request_id,
    )
}

/// The success body of `issued` (RFC 6749 §5.1; web-api.md, Token endpoint).
fn success(issued: IssuedToken) -> Response {
    no_store(
        Json(OAuthTokenResponse {
            access_token: issued.access_token,
            token_type: "Bearer".to_owned(),
            expires_in: issued.expires_in,
            refresh_token: issued.refresh_token,
            token_kind: issued.kind.as_db_str().to_owned(),
            access_expiresdt: convert::datetime(issued.access_expiresdt),
            expiresdt: convert::datetime(issued.expiresdt),
            device_id: issued.deviceid.as_str().to_owned(),
        })
        .into_response(),
    )
}

/// The single value of member `name`, `None` when absent.
fn member(pairs: &[(String, String)], name: &str) -> Option<String> {
    pairs
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, v)| v.clone())
}

/// The `X-Device-Id` header, passed raw to the business layer (FR-AUTH-014).
fn device_id(headers: &HeaderMap) -> Option<String> {
    headers
        .get(&X_DEVICE_ID)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned)
}

/// `POST /api/v1/oauth/token`.
async fn token<S: IServices>(State(state): State<OAuthState<S>>, request: Request) -> Response {
    let request_id = request_id_in(request.extensions());
    let Some(client) = request.extensions().get::<ClientInfo>().copied() else {
        tracing::error!("the token endpoint installed without the P1 middleware");
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    if !(matches!(client.scheme, Scheme::Https) || client.direct_loopback) {
        return ApiError::presentation(PresentationCode::HttpsRequired, request_id).into_response();
    }
    if let Err(limited) = state.limits.check_oauth(client.ip) {
        return ApiError::presentation(limited, request_id).into_response();
    }
    if let Err(limited) = state.limits.check_auth_fail(client.ip) {
        return ApiError::presentation(limited, request_id).into_response();
    }
    let device = device_id(request.headers());
    let pairs = match Form::<Vec<(String, String)>>::from_request(request, &()).await {
        Ok(Form(pairs)) => pairs,
        Err(rejection) if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE => {
            return ApiError::presentation(PresentationCode::PayloadTooLarge, request_id)
                .into_response();
        }
        Err(_) => {
            return invalid_request(
                "The body is not application/x-www-form-urlencoded.",
                &request_id,
            );
        }
    };
    let repeated = pairs
        .iter()
        .enumerate()
        .any(|(i, (name, _))| pairs[..i].iter().any(|(n, _)| n == name));
    if repeated {
        return invalid_request("A member is repeated.", &request_id);
    }
    let auth = state.services.authentication();
    let result = match member(&pairs, "grant_type").as_deref() {
        None => return invalid_request("The member grant_type is missing.", &request_id),
        Some("authorization_code") => {
            auth.exchange_code(&CodeExchangeInput {
                client_id: member(&pairs, "client_id"),
                code: member(&pairs, "code"),
                code_verifier: member(&pairs, "code_verifier"),
                redirect_uri: member(&pairs, "redirect_uri"),
                token_kind: member(&pairs, "token_kind"),
                replaced_refresh_token: member(&pairs, "replaced_refresh_token"),
                device_id: device,
            })
            .await
        }
        Some("refresh_token") => {
            auth.refresh(&RefreshInput {
                client_id: member(&pairs, "client_id"),
                refresh_token: member(&pairs, "refresh_token"),
                device_id: device,
            })
            .await
        }
        Some(_) => {
            return refusal(
                OAuthError::UnsupportedGrantType,
                PresentationCode::InvalidRequest.as_str(),
                None,
                "The grant_type is neither authorization_code nor refresh_token.",
                &request_id,
            );
        }
    };
    match result {
        Ok(issued) => success(issued),
        Err(error) => refused(&state.limits, &client, error, request_id),
    }
}

/// The answer to a business refusal: an RFC 6749 error, charged to the failed token
/// authentication bucket for `invalid_grant`; a failure outside the endpoint's refusals as
/// problem details.
fn refused(
    limits: &RateLimits,
    client: &ClientInfo,
    error: BusinessError,
    request_id: RequestId,
) -> Response {
    let Some(kind) = oauth_error(error.code()) else {
        return ApiError::business(error, request_id).into_response();
    };
    if kind == OAuthError::InvalidGrant {
        limits.charge_auth_fail(client.ip);
    }
    let code = if kind == OAuthError::InvalidRequest {
        PresentationCode::InvalidRequest.as_str()
    } else {
        error.code().as_str()
    };
    refusal(kind, code, error.requirement(), error.detail(), &request_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_endpoint_codes_map_to_rfc_6749_errors() {
        assert_eq!(
            oauth_error(Code::ValidationFailed),
            Some(OAuthError::InvalidRequest)
        );
        assert_eq!(
            oauth_error(Code::AuthClientInvalid),
            Some(OAuthError::InvalidClient)
        );
        for code in [
            Code::AuthCodeInvalid,
            Code::AuthCodeExpired,
            Code::AuthPkceMismatch,
            Code::IdnDeactivated,
            Code::RefreshInvalid,
            Code::RefreshReused,
            Code::RefreshExpired,
            Code::TokenRevoked,
            Code::DeviceMismatch,
        ] {
            assert_eq!(oauth_error(code), Some(OAuthError::InvalidGrant), "{code}");
        }
        assert_eq!(oauth_error(Code::RetryExhausted), None);
        assert_eq!(oauth_error(Code::Internal), None);
    }
}
