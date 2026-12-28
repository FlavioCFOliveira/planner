//! The WEBSITE routes of the CLI login (FR-AUTH-031…035, FR-AUTH-056, FR-AUTH-057;
//! security.md, Authorization request, Consent; web-api.md, WEBSITE routes of the login).
//!
//! | Route | Methods | Response |
//! |-------|---------|----------|
//! | `/oauth/authorize` | GET (the authorization request) | page: consent; 303 `invalid_request` to the loopback listener; the error page; without a session 401 and the login page whose link returns here |
//! | `/oauth/authorize` | POST (the same, `csrf_token`, `decision`) | page: hand-back, code page or refusal |
//! | `/oauth/result` | GET (`outcome`, `device_id`) | page: success or failure text |
//!
//! Both `/oauth/authorize` methods pass the login bucket of the client IP first (P2). The
//! `POST` passes the CSRF checks of [`Write`] (P4 and the synchronizer token). The consent,
//! hand-back and code pages carry `Cache-Control: no-store`; the hand-back page also
//! `Referrer-Policy: no-referrer`. The request parameters are passed to the Authentication unit
//! as strings (LA10); neither they nor the code are logged (operations.md, Never logged).

use axum::Router;
use axum::extract::State;
use axum::http::request::Parts;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use planner_business_contracts::dto::{AuthorizeInput, AuthorizeOutcome, ConsentOutcome};
use planner_business_contracts::services::authentication::IAuthenticationService;
use planner_business_contracts::services::registry::IServices;

use super::auth::LoginBucket;
use super::extract::{
    CSRF_FIELD, WWW_AUTHENTICATE_SESSION, WebError, WebQuery, WebState, Write, is_htmx,
};
use super::render;
use crate::error::{PresentationCode, PresentationRefusal, request_id_in};
use crate::http::p8_cookies;
use crate::templates::layout::Login;
use crate::templates::oauth::{
    CodePage, ConsentPage, HandBackPage, LoginOutcome, LoginResultPage, RefusedPage,
};

/// The path of the consent page, the only one a login returns to (FR-AUTH-031). The container
/// gives it to the Identity unit. The route below writes it as a literal, which the tests of the
/// route table read.
pub const CONSENT_PATH: &str = "/oauth/authorize";

/// The path of the page that the pasted-code mode of the CLI login names as `redirect_uri`
/// (security.md SE9). The container gives its address to the Authentication unit.
pub const PASTED_CODE_PATH: &str = "/oauth/code";

/// The routes of this module.
pub fn routes<S: IServices>() -> Router<WebState<S>> {
    Router::new()
        .route("/oauth/authorize", get(authorize::<S>).post(consent::<S>))
        .route("/oauth/result", get(result))
}

/// `Cache-Control: no-store` on `response`.
fn no_store(mut response: Response) -> Response {
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

/// Percent-encodes `value` for a query string: every byte but the unreserved characters of
/// RFC 3986 §2.3.
fn query_value(value: &str) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(value.len());
    for b in value.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(b));
        } else {
            // Writing to a `String` cannot fail.
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

/// `GET /oauth/authorize`: the consent page; without a valid session, 401 and the login page
/// whose "Sign in" link carries `return` = this request's path and query (FR-AUTH-031).
async fn authorize<S: IServices>(
    _bucket: LoginBucket,
    State(state): State<WebState<S>>,
    WebQuery(query): WebQuery,
    parts: Parts,
) -> Response {
    let request_id = request_id_in(&parts.extensions);
    let htmx = is_htmx(&parts.headers);
    let cookie = p8_cookies::session_id(&parts.headers);
    let auth = state.services.authentication();
    let session = match auth.authenticate_session(cookie.as_deref()).await {
        Ok(session) => session,
        Err(error) => return WebError::business(error, request_id, htmx).into_response(),
    };
    let Some((caller, ctx)) = session else {
        let return_to = parts
            .uri
            .path_and_query()
            .map(|pq| query_value(pq.as_str()));
        let mut response = render::page(
            StatusCode::UNAUTHORIZED,
            &Login {
                return_to: return_to.as_deref(),
            },
        );
        response.headers_mut().insert(
            header::WWW_AUTHENTICATE,
            HeaderValue::from_static(WWW_AUTHENTICATE_SESSION),
        );
        return response;
    };
    let input = AuthorizeInput { params: query.0 };
    match auth.authorize(&caller, &input).await {
        Ok(AuthorizeOutcome::Consent(view)) => no_store(render::page(
            StatusCode::OK,
            &ConsentPage {
                view: &view,
                csrf_token: &ctx.csrf_token,
            },
        )),
        Ok(AuthorizeOutcome::Redirect { location }) => {
            if let Ok(location) = HeaderValue::try_from(location) {
                render::see_other(location)
            } else {
                tracing::error!("the authorization redirect is not a valid header value");
                StatusCode::INTERNAL_SERVER_ERROR.into_response()
            }
        }
        Err(error) => WebError::business(error, request_id, htmx).into_response(),
    }
}

/// `POST /oauth/authorize`: the consent decision, answered with a page, never a redirect
/// (SE12).
async fn consent<S: IServices>(_bucket: LoginBucket, Write { web, form }: Write<S>) -> Response {
    let params = form
        .0
        .into_iter()
        .filter(|(name, _)| name != CSRF_FIELD)
        .collect();
    let outcome = web
        .services
        .authentication()
        .consent(&web.caller, &AuthorizeInput { params })
        .await;
    match outcome {
        Ok(ConsentOutcome::HandBack { location }) => {
            let mut response = no_store(render::page(
                StatusCode::OK,
                &HandBackPage {
                    location: &location,
                },
            ));
            response.headers_mut().insert(
                header::REFERRER_POLICY,
                HeaderValue::from_static("no-referrer"),
            );
            response
        }
        Ok(ConsentOutcome::CodePage { value }) => {
            no_store(render::page(StatusCode::OK, &CodePage { value: &value }))
        }
        Ok(ConsentOutcome::Refused) => no_store(render::page(StatusCode::OK, &RefusedPage)),
        Err(error) => WebError::business(error, web.request_id, web.htmx).into_response(),
    }
}

/// Whether `value` is a `DEVICE-ID`: 24 ASCII letters and digits (FR-AUTH-013).
fn is_device_id(value: &str) -> bool {
    value.len() == 24 && value.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// `GET /oauth/result?outcome=<o>&device_id=<id>`: a fixed text naming the `DEVICE-ID`; no
/// session, no change. A parameter that does not parse gives 400 `INVALID_REQUEST` (P6).
async fn result(WebQuery(query): WebQuery, parts: Parts) -> Response {
    let outcome = query.get("outcome").and_then(LoginOutcome::parse);
    let device_id = query.get("device_id").filter(|d| is_device_id(d));
    match (outcome, device_id) {
        (Some(outcome), Some(device_id)) => {
            render::page(StatusCode::OK, &LoginResultPage::new(outcome, device_id))
        }
        _ => WebError::presentation_for(
            PresentationRefusal::new(PresentationCode::InvalidRequest)
                .with_detail("The outcome or the device_id does not parse."),
            &parts,
        )
        .into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_consent_path_is_the_route_of_the_consent_page() {
        let route = format!("(\"{CONSENT_PATH}\", get(authorize");
        assert!(include_str!("oauth.rs").contains(&route), "{route}");
    }

    #[test]
    fn the_return_value_is_percent_encoded() {
        assert_eq!(
            query_value("/oauth/authorize?a=1&b=http://x"),
            "%2Foauth%2Fauthorize%3Fa%3D1%26b%3Dhttp%3A%2F%2Fx"
        );
    }

    #[test]
    fn device_ids_are_24_letters_and_digits() {
        assert!(is_device_id("AbCdEfGhIjKlMnOpQrStUv01"));
        assert!(!is_device_id("GUI"));
        assert!(!is_device_id("AbCdEfGhIjKlMnOpQrStUv0-"));
    }
}
