//! The `planner-web` router: every route and layer, composed once (architecture.md A2;
//! web-api.md W5, W7; layered-architecture.md P1–P9).
//!
//! # Routes
//!
//! * `/api/v1/*`: the WEB API ([`crate::api::routes`]), holding only the operations FR-CLI-005
//!   gives the CLI (W5, FR-AUTH-024).
//! * The WEBSITE routes and `/auth/*` ([`crate::website::routes`]).
//! * `/static/{name}` ([`crate::assets::serve`]), `/health` and `/ready` (P9).
//!
//! # Layers
//!
//! Outermost first, on every route:
//!
//! 1. P1, client address ([`client_info`]);
//! 2. P7, request id and request log line ([`request_id`]), after routing so that the route
//!    template is logged;
//! 3. P5, the default body limit of 1,048,576 bytes; the photo routes set 2,162,688 bytes on
//!    their own route;
//!
//! then per interface:
//!
//! 4. P2, the general bucket: problem details on `/api/v1` ([`general_limit`]), a rendered
//!    refusal elsewhere ([`website_general_limit`]);
//! 5. P5, the 30 s request timer ([`request_timer`]), answered by the interface;
//! 6. `/api/v1` only: the token authentication ([`token_auth`], P3, P6), then the token bucket
//!    ([`token_limit`]); `POST /api/v1/oauth/token` alone has no bearer credential and runs its
//!    own P3 and buckets ([`crate::api::oauth`]);
//!
//! and on the WEBSITE, `/static`, `/health` and `/ready` the SE7 `Content-Security-Policy`
//! header on every response, including axum's own rejections
//! ([`content_security_policy`]). The login bucket is checked by the `/auth/login` and
//! `/auth/callback` handlers.

use std::sync::Arc;

use axum::Router;
use axum::extract::{DefaultBodyLimit, Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware::{Next, from_fn, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use planner_business_contracts::services::registry::IServices;

use crate::api;
use crate::api::auth::{TokenAuthState, token_auth};
use crate::api::oauth::{self, OAuthState};
use crate::assets;
use crate::error::{ApiError, PresentationCode, request_id_in};
use crate::http::p1_client_address::{ClientInfo, TrustedProxies, client_info};
use crate::http::p2_rate_limit::{RateLimits, general_limit, token_limit};
use crate::http::p4_origin::PublicOrigin;
use crate::http::p5_body_limit::{DEFAULT_BODY_LIMIT, RefusalAnswer, request_timer};
use crate::http::p7_request_id::{RequestId, request_id};
use crate::http::p8_cookies::CookieKeys;
use crate::http::p9_health;
use crate::website::extract::{WebError, is_htmx};
use crate::website::render::CONTENT_SECURITY_POLICY;
use crate::website::{self, Site, WebState};

/// The server configuration of the presentation layer, loaded by `planner-server`
/// (operations.md, Configuration).
#[derive(Debug)]
pub struct WebConfig {
    /// The origin of `PLANNER_PUBLIC_URL` (P4, `HX-Redirect`).
    pub public_origin: PublicOrigin,
    /// `PLANNER_COOKIE_KEY` and `PLANNER_COOKIE_KEY_PREVIOUS` (P8).
    pub cookie_keys: CookieKeys,
    /// `PLANNER_TRUSTED_PROXIES` (P1, P7).
    pub trusted_proxies: TrustedProxies,
    /// The P2 buckets, shared with the hourly task that calls `retain_recent`.
    pub limits: Arc<RateLimits>,
}

/// Every route and layer of `planner-web`, with the services as state (LA15).
pub fn router<S: IServices>(services: Arc<S>, config: WebConfig) -> Router {
    let trusted = Arc::new(config.trusted_proxies);
    let limits = config.limits;
    let site = Arc::new(Site {
        public_origin: config.public_origin,
        cookie_keys: config.cookie_keys,
        limits: Arc::clone(&limits),
    });
    let token_state = TokenAuthState {
        services: Arc::clone(&services),
        limits: Arc::clone(&limits),
    };

    let api = api::routes::<S>()
        .layer(from_fn_with_state(Arc::clone(&limits), token_limit))
        .layer(from_fn_with_state(token_state, token_auth::<S>))
        .layer(from_fn_with_state(
            api_answer as RefusalAnswer,
            request_timer,
        ))
        .layer(from_fn_with_state(Arc::clone(&limits), general_limit))
        .with_state(Arc::clone(&services));

    let oauth = oauth::routes::<S>()
        .layer(from_fn_with_state(
            api_answer as RefusalAnswer,
            request_timer,
        ))
        .layer(from_fn_with_state(Arc::clone(&limits), general_limit))
        .with_state(OAuthState {
            services: Arc::clone(&services),
            limits: Arc::clone(&limits),
        });

    let website = website::routes::<S>()
        .layer(from_fn_with_state(
            website_answer as RefusalAnswer,
            request_timer,
        ))
        .layer(from_fn_with_state(
            Arc::clone(&limits),
            website_general_limit,
        ))
        .layer(from_fn(content_security_policy))
        .with_state(WebState {
            services: Arc::clone(&services),
            site,
        });

    let infrastructure = Router::new()
        .route("/health", get(p9_health::health))
        .route("/ready", get(p9_health::ready::<S>))
        .route("/static/{name}", get(assets::serve))
        .layer(from_fn_with_state(
            website_answer as RefusalAnswer,
            request_timer,
        ))
        .layer(from_fn_with_state(limits, website_general_limit))
        .layer(from_fn(content_security_policy))
        .with_state(services);

    Router::new()
        .merge(api)
        .merge(oauth)
        .merge(website)
        .merge(infrastructure)
        .layer(DefaultBodyLimit::max(DEFAULT_BODY_LIMIT))
        .layer(from_fn_with_state(Arc::clone(&trusted), request_id))
        .layer(from_fn_with_state(trusted, client_info))
}

/// A P5 refusal on `/api/v1`: problem details.
fn api_answer(code: PresentationCode, request_id: RequestId, _htmx: bool) -> Response {
    ApiError::presentation(code, request_id).into_response()
}

/// A P5 refusal on the WEBSITE: the error fragment (htmx) or `error.html`.
fn website_answer(code: PresentationCode, request_id: RequestId, htmx: bool) -> Response {
    WebError::presentation(code, request_id, htmx).into_response()
}

/// Middleware: the P2 general bucket of the client IP for the WEBSITE routes, whose refusal is
/// rendered (web-api.md WEBSITE routes, Refusals). Installed inside P1 and P7.
pub async fn website_general_limit(
    State(limits): State<Arc<RateLimits>>,
    request: Request,
    next: Next,
) -> Response {
    let Some(client) = request.extensions().get::<ClientInfo>().copied() else {
        tracing::error!("P2 rate limiting installed without the P1 middleware");
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    match limits.check_general(client.ip) {
        Ok(()) => next.run(request).await,
        Err(refusal) => WebError::presentation(
            refusal,
            request_id_in(request.extensions()),
            is_htmx(request.headers()),
        )
        .into_response(),
    }
}

/// Middleware: sets the SE7 `Content-Security-Policy` on a response that lacks it (security.md,
/// Content Security Policy).
pub async fn content_security_policy(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    response
        .headers_mut()
        .entry(header::CONTENT_SECURITY_POLICY)
        .or_insert(HeaderValue::from_static(CONTENT_SECURITY_POLICY));
    response
}

#[cfg(test)]
mod tests {
    /// The source of every `/api/v1` route module, which registers its routes with
    /// `.route("<path>", <method>(…)…)`.
    const API_MODULES: [&str; 10] = [
        include_str!("api/projects.rs"),
        include_str!("api/users.rs"),
        include_str!("api/work_items.rs"),
        include_str!("api/comments.rs"),
        include_str!("api/tags.rs"),
        include_str!("api/sprints.rs"),
        include_str!("api/releases.rs"),
        include_str!("api/boards.rs"),
        include_str!("api/views.rs"),
        include_str!("api/me.rs"),
    ];

    /// The `(method, path)` pairs registered in `source`, the path relative to `/api/v1`.
    fn routes(source: &str) -> Vec<(String, String)> {
        let mut found = Vec::new();
        let mut rest = source;
        while let Some(start) = rest.find(".route(") {
            rest = &rest[start + ".route(".len()..];
            let open = rest.find('"').expect("a route path literal");
            let close = open + 1 + rest[open + 1..].find('"').expect("the end of the path");
            let path = rest[open + 1..close].to_owned();
            // The method router runs to the parenthesis that closes `.route(`.
            let mut depth = 1_i32;
            let mut end = close;
            for (index, byte) in rest.bytes().enumerate().skip(close + 1) {
                match byte {
                    b'(' => depth += 1,
                    b')' => depth -= 1,
                    _ => {}
                }
                if depth == 0 {
                    end = index;
                    break;
                }
            }
            let methods = &rest[close + 1..end];
            for method in ["get", "post", "put", "patch", "delete"] {
                let called = methods.match_indices(&format!("{method}(")).any(|(at, _)| {
                    at == 0
                        || !methods.as_bytes()[at - 1].is_ascii_alphanumeric()
                            && methods.as_bytes()[at - 1] != b'_'
                });
                if called {
                    found.push((method.to_ascii_uppercase(), path.clone()));
                }
            }
            rest = &rest[end..];
        }
        found
    }

    #[test]
    fn api_v1_holds_no_w5_exclusion() {
        let routes: Vec<(String, String)> = API_MODULES.iter().flat_map(|s| routes(s)).collect();
        // The resource map of web-api.md: 41 paths, 65 path–method pairs (the four bulk
        // assignment paths of W11, the bulk edit of W25, the column WIP limit `PATCH` of W22
        // (FR-KBN-036) and the three changes of a single column (FR-KBN-084) included), besides `POST /oauth/token`, registered by `api/oauth.rs` outside the
        // token authentication.
        assert_eq!(routes.len(), 65, "{routes:#?}");
        for (method, path) in &routes {
            let excluded =
                // FR-AUTH-045: tokens; FR-IDN-007: profile edit; FR-ACC-007…021: administration,
                // the administrator search and the central audit log.
                ["/tokens", "/profile", "/admin", "/auth", "/audit", "/user-search"]
                    .iter()
                    .any(|prefix| path.starts_with(prefix))
                // FR-PRJ-008: project creation and deletion.
                || (path == "/projects" && method != "GET")
                || (path == "/projects/{p}" && method == "DELETE")
                // FR-IDN-007, FR-IDN-010…020: user administration and photo changes.
                || (path.starts_with("/users") && method != "GET");
            assert!(!excluded, "W5 exclusion in /api/v1: {method} {path}");
        }
        assert!(routes.contains(&("GET".to_owned(), "/projects".to_owned())));
        assert!(routes.contains(&(
            "PUT".to_owned(),
            "/projects/{p}/boards/{id}/columns/{column_id}/order".to_owned()
        )));
        assert!(routes.contains(&(
            "PATCH".to_owned(),
            "/projects/{p}/boards/{id}/columns/{column_id}".to_owned()
        )));
        let mut paths: Vec<&str> = routes.iter().map(|(_, p)| p.as_str()).collect();
        paths.sort_unstable();
        paths.dedup();
        assert_eq!(paths.len(), 41, "{paths:#?}");
    }

    #[test]
    fn route_listing_reads_chained_methods() {
        let source = r#"
            .route("/a/{p}", get(x::<S>).patch(y::<S>))
            .route(
                "/b",
                axum::routing::put(z::<S>).delete(w::<S>),
            )"#;
        assert_eq!(
            routes(source),
            [
                ("GET".to_owned(), "/a/{p}".to_owned()),
                ("PATCH".to_owned(), "/a/{p}".to_owned()),
                ("PUT".to_owned(), "/b".to_owned()),
                ("DELETE".to_owned(), "/b".to_owned()),
            ]
        );
    }
}
