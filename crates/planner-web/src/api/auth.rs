//! The token authentication of `/api/v1` (FR-AUTH-010, FR-AUTH-011, NFR-SEC-001; security.md,
//! CLI tokens; P3, P6).
//!
//! The presentation layer checks only what needs the HTTP request alone, then hands the raw
//! credential to the Authentication unit, which validates the token (layered-architecture.md,
//! Layer boundaries):
//!
//! 1. P3: 403 `HTTPS_REQUIRED` unless the scheme resolved by P1 is `https` or the request is a
//!    direct loopback request.
//! 2. P2: the failed-authentication bucket of the client IP is checked before the token lookup
//!    (429 `RATE_LIMITED`).
//! 3. P6: no `Authorization` header is 401 `TOKEN_MISSING`; a header that is not
//!    `Bearer <b64token>` is 401 `TOKEN_INVALID`. Neither calls a service.
//! 4. `IAuthenticationService::authenticate_token(secret, X-Device-Id)`; its refusal is
//!    answered with its own problem details. The `Caller` goes to the request extensions, for
//!    the P2 token bucket ([`crate::http::p2_rate_limit::token_limit`]), the request log (P7)
//!    and the handlers ([`ApiCaller`]).
//!
//! Every 401 of `/api/v1` carries `WWW-Authenticate: Bearer error="invalid_token"` (RFC 6750
//! §3.1) and charges the failed-authentication bucket, whether this middleware raised it or an
//! operation refused the token under its lock (`TOKEN_REVOKED`, `TOKEN_EXPIRED`,
//! `DEVICE_MISMATCH`). Cookies are ignored (web-api.md, Authentication).

use std::sync::Arc;

use axum::extract::{FromRequestParts, Request, State};
use axum::http::header::{self, HeaderName};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use planner_business_contracts::caller::Caller;
use planner_business_contracts::services::authentication::IAuthenticationService;
use planner_business_contracts::services::registry::IServices;

use crate::error::{ApiError, PresentationCode, request_id_in};
use crate::http::p1_client_address::{ClientInfo, Scheme};
use crate::http::p2_rate_limit::RateLimits;
use crate::http::p7_request_id::{Redacted, RequestLog};

/// `X-Device-Id` (FR-AUTH-014; security.md, CLI tokens).
pub static X_DEVICE_ID: HeaderName = HeaderName::from_static("x-device-id");

/// The challenge of every 401 of `/api/v1` (security.md, CLI tokens; RFC 6750 §3.1).
pub const WWW_AUTHENTICATE_INVALID_TOKEN: &str = r#"Bearer error="invalid_token""#;

/// The state of [`token_auth`]: the services and the rate-limit buckets.
pub struct TokenAuthState<S> {
    /// The services (LA15).
    pub services: Arc<S>,
    /// The P2 buckets.
    pub limits: Arc<RateLimits>,
}

impl<S> Clone for TokenAuthState<S> {
    fn clone(&self) -> Self {
        Self {
            services: Arc::clone(&self.services),
            limits: Arc::clone(&self.limits),
        }
    }
}

/// The `Authorization` header of a request, as P6 reads it.
#[derive(Debug, PartialEq, Eq)]
enum Bearer {
    /// No `Authorization` header.
    Missing,
    /// A header that is not `Bearer <b64token>`, or more than one header.
    Malformed,
    /// The token of a `Bearer` header.
    Token(Redacted<String>),
}

/// Reads the `Authorization` header: `"Bearer" 1*SP b64token` (RFC 6750 §2.1), the scheme
/// compared case-insensitively (RFC 9110 §11.1).
fn bearer(headers: &HeaderMap) -> Bearer {
    let mut values = headers.get_all(header::AUTHORIZATION).iter();
    let Some(value) = values.next() else {
        return Bearer::Missing;
    };
    if values.next().is_some() {
        return Bearer::Malformed;
    }
    let Ok(value) = value.to_str() else {
        return Bearer::Malformed;
    };
    let Some((scheme, token)) = value.trim().split_once(' ') else {
        return Bearer::Malformed;
    };
    let token = token.trim_start_matches(' ');
    if scheme.eq_ignore_ascii_case("bearer") && is_b64token(token) {
        Bearer::Token(Redacted(token.to_owned()))
    } else {
        Bearer::Malformed
    }
}

/// `b64token = 1*( ALPHA / DIGIT / "-" / "." / "_" / "~" / "+" / "/" ) *"="` (RFC 6750 §2.1).
fn is_b64token(token: &str) -> bool {
    let body = token.trim_end_matches('=');
    !body.is_empty()
        && body.bytes().all(|b| {
            b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~' | b'+' | b'/')
        })
}

/// P3: a token request is accepted over HTTPS, or directly on the loopback interface.
const fn transport_allowed(client: &ClientInfo) -> bool {
    matches!(client.scheme, Scheme::Https) || client.direct_loopback
}

/// Middleware: authenticates an `/api/v1` request and stores its `Caller` in the request
/// extensions. Installed inside P1, P7 and the general bucket, outside the token bucket and the
/// handlers.
///
/// Every 401 that leaves this middleware, whether it refused the request itself or an operation
/// refused the token under its lock (`TOKEN_REVOKED`, `TOKEN_EXPIRED`, `DEVICE_MISMATCH`;
/// data-integrity-and-concurrency.md, Permission check in writes), carries the `Bearer`
/// challenge and charges the failed-authentication bucket of the client IP, once.
pub async fn token_auth<S: IServices>(
    State(state): State<TokenAuthState<S>>,
    request: Request,
    next: Next,
) -> Response {
    let Some(client) = request.extensions().get::<ClientInfo>().copied() else {
        tracing::error!("token authentication installed without the P1 middleware");
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let response = authenticate_and_run(&state, &client, request, next).await;
    challenge(&state.limits, &client, response)
}

/// P3, the failed-authentication check, P6 and `authenticate_token`; then the inner layers and
/// the handler with the `Caller` in the request extensions.
async fn authenticate_and_run<S: IServices>(
    state: &TokenAuthState<S>,
    client: &ClientInfo,
    mut request: Request,
    next: Next,
) -> Response {
    let request_id = request_id_in(request.extensions());
    if !transport_allowed(client) {
        return ApiError::presentation(PresentationCode::HttpsRequired, request_id).into_response();
    }
    if let Err(refusal) = state.limits.check_auth_fail(client.ip) {
        return ApiError::presentation(refusal, request_id).into_response();
    }
    let token = match bearer(request.headers()) {
        Bearer::Token(token) => token,
        Bearer::Missing => {
            return ApiError::presentation(PresentationCode::TokenMissing, request_id)
                .into_response();
        }
        Bearer::Malformed => {
            return ApiError::presentation(PresentationCode::TokenInvalid, request_id)
                .into_response();
        }
    };
    let device_id = request
        .headers()
        .get(&X_DEVICE_ID)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let authenticated = state
        .services
        .authentication()
        .authenticate_token(Some(token.expose()), device_id.as_deref())
        .await;
    match authenticated {
        Ok(caller) => {
            RequestLog::record_caller_in(request.extensions(), &caller);
            request.extensions_mut().insert(caller);
            next.run(request).await
        }
        Err(error) => ApiError::business(error, request_id).into_response(),
    }
}

/// On a 401, whoever raised it: charges the failed-authentication bucket of the client IP and
/// sets the `Bearer` challenge (security.md, CLI tokens and Rate limiting; RFC 9110 §15.5.2).
/// Any other response passes unchanged.
fn challenge(limits: &RateLimits, client: &ClientInfo, mut response: Response) -> Response {
    if response.status() == StatusCode::UNAUTHORIZED {
        limits.charge_auth_fail(client.ip);
        response.headers_mut().insert(
            header::WWW_AUTHENTICATE,
            HeaderValue::from_static(WWW_AUTHENTICATE_INVALID_TOKEN),
        );
    }
    response
}

/// The `Caller` that [`token_auth`] stored, for an `/api/v1` handler.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiCaller(pub Caller);

impl<St: Send + Sync> FromRequestParts<St> for ApiCaller {
    type Rejection = Response;

    /// The stored `Caller`; its absence is a wiring defect (500).
    fn from_request_parts(
        parts: &mut Parts,
        _state: &St,
    ) -> impl Future<Output = Result<Self, Self::Rejection>> + Send {
        std::future::ready(
            parts
                .extensions
                .get::<Caller>()
                .cloned()
                .map(Self)
                .ok_or_else(|| {
                    tracing::error!("ApiCaller extractor used without the token authentication");
                    StatusCode::INTERNAL_SERVER_ERROR.into_response()
                }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::IpAddr;

    fn auth(values: &[&str]) -> Bearer {
        let mut headers = HeaderMap::new();
        for value in values {
            headers.append(header::AUTHORIZATION, HeaderValue::from_str(value).unwrap());
        }
        bearer(&headers)
    }

    const SECRET: &str = "plnr_abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQ";

    #[test]
    fn missing_and_malformed_headers() {
        assert_eq!(auth(&[]), Bearer::Missing);
        for value in [
            "Basic dXNlcjpwYXNz",
            "Bearer",
            "Bearer ",
            "Bearer a b",
            "Bearer a,b",
            "Bearer ===",
            "Token plnr_x",
            "bearer\tplnr_x",
        ] {
            assert_eq!(auth(&[value]), Bearer::Malformed, "{value}");
        }
        assert_eq!(
            auth(&[&format!("Bearer {SECRET}"), "Bearer x"]),
            Bearer::Malformed
        );
    }

    #[test]
    fn bearer_tokens() {
        for value in [
            format!("Bearer {SECRET}"),
            format!("bearer {SECRET}"),
            format!("BEARER  {SECRET}"),
            "Bearer abc-._~+/==".to_owned(),
        ] {
            assert!(matches!(auth(&[&value]), Bearer::Token(_)), "{value}");
        }
        let Bearer::Token(token) = auth(&[&format!("Bearer {SECRET}")]) else {
            panic!("a valid header");
        };
        assert_eq!(token.expose(), SECRET);
        assert_eq!(format!("{token:?}"), "[REDACTED]");
    }

    #[test]
    fn https_or_direct_loopback_only() {
        let ip = IpAddr::from([127, 0, 0, 1]);
        let client = |scheme, direct_loopback| ClientInfo {
            ip,
            scheme,
            direct_loopback,
        };
        assert!(transport_allowed(&client(Scheme::Https, false)));
        assert!(transport_allowed(&client(Scheme::Http, true)));
        assert!(!transport_allowed(&client(Scheme::Http, false)));
    }

    /// Compile-time check: the middleware is a valid axum layer for any `S: IServices`, so its
    /// future is `Send`.
    #[allow(dead_code, reason = "a compile-time check, never called")]
    fn token_auth_is_a_layer<S: IServices>(state: TokenAuthState<S>) -> axum::Router {
        axum::Router::new()
            .route("/api/v1/projects", axum::routing::get(|| async { "" }))
            .layer(axum::middleware::from_fn_with_state(state, token_auth::<S>))
    }
}
