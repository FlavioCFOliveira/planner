//! P7 request id and request log line (operations.md O2, Observability).
//!
//! * Request id: the `X-Request-Id` of a request whose TCP peer is a trusted proxy (P1), else 16
//!   random bytes written as 32 lowercase hex characters. It is set on the response, stored in
//!   the request extensions as [`RequestId`] (for the problem details' `request_id`) and is a
//!   field of the `request` span, so every log line of the request carries it.
//! * Request log: one line per request, target `planner::request`: request id, method, route
//!   template (`MatchedPath`), status, latency in ms from receipt to response (the NFR-PERF-003
//!   measurement point), client IP, user id when known and project when applicable.
//! * Never logged: headers, bodies, and the secrets of operations.md Observability. A secret
//!   that must pass through code that may log is wrapped in [`Redacted`].
//!
//! The user id is not visible to this outer layer from the request extensions, which move into
//! the inner layers and the handler. Whoever obtains the `Caller` records it in the
//! [`RequestLog`] handle that [`request_id`] stores in the request extensions. The project is
//! the path segment that the route template names `{p}` (web-api.md Resource map, WEBSITE
//! routes).

use std::fmt;
use std::net::SocketAddr;
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use axum::extract::{ConnectInfo, FromRequestParts, MatchedPath, Request, State};
use axum::http::header::HeaderName;
use axum::http::request::Parts;
use axum::http::{HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use planner_business_contracts::caller::Caller;
use tracing::Instrument;

use crate::http::p1_client_address::{ClientInfo, TrustedProxies};

/// `X-Request-Id` (operations.md, Observability).
pub static X_REQUEST_ID: HeaderName = HeaderName::from_static("x-request-id");

/// The id of the request (P7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestId(Arc<str>);

impl RequestId {
    /// A new id: 16 random bytes from the thread-local CSPRNG as 32 lowercase hex characters.
    #[must_use]
    pub fn generate() -> Self {
        use std::fmt::Write as _;
        let bytes: [u8; 16] = rand::random();
        let mut hex = String::with_capacity(32);
        for byte in bytes {
            // Writing to a String cannot fail.
            let _ = write!(hex, "{byte:02x}");
        }
        Self(hex.into())
    }

    /// The id as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for RequestId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl<S: Send + Sync> FromRequestParts<S> for RequestId {
    type Rejection = Response;

    /// The [`RequestId`] stored by [`request_id`]; its absence is a wiring defect (500).
    fn from_request_parts(
        parts: &mut Parts,
        _state: &S,
    ) -> impl Future<Output = Result<Self, Self::Rejection>> + Send {
        std::future::ready(parts.extensions.get::<Self>().cloned().ok_or_else(|| {
            tracing::error!("RequestId extractor used without the P7 middleware");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }))
    }
}

/// The fields of the request log line that only inner code knows: the user of the `Caller`.
///
/// Stored by [`request_id`] in the request extensions; cloning shares the same slot.
#[derive(Debug, Clone, Default)]
pub struct RequestLog {
    user: Arc<OnceLock<u32>>,
}

impl RequestLog {
    /// Records the user of `caller` for the request log line; the first record wins.
    pub fn record_caller(&self, caller: &Caller) {
        let _ = self.user.set(caller.user().get());
    }

    /// Records the user of `caller` in the [`RequestLog`] of `extensions`, when there is one.
    pub fn record_caller_in(extensions: &axum::http::Extensions, caller: &Caller) {
        if let Some(log) = extensions.get::<Self>() {
            log.record_caller(caller);
        }
    }

    fn user(&self) -> Option<u32> {
        self.user.get().copied()
    }
}

/// A value that must never appear in a log line: token secrets, session ids, CSRF tokens, OIDC
/// codes, `state`, `nonce` and PKCE verifiers (operations.md, Observability). `Debug` and
/// `Display` print `[REDACTED]`.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Redacted<T>(pub T);

impl<T> Redacted<T> {
    /// The wrapped value, for the one place that needs it.
    #[must_use]
    pub const fn expose(&self) -> &T {
        &self.0
    }

    /// Unwraps the value.
    #[must_use]
    pub fn into_inner(self) -> T {
        self.0
    }
}

impl<T> fmt::Debug for Redacted<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

impl<T> fmt::Display for Redacted<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

/// Middleware: assigns the request id, runs the request in its `request` span, sets
/// `X-Request-Id` on the response and writes the request log line.
///
/// Installed inside P1 ([`crate::http::p1_client_address::client_info`]), whose
/// [`ClientInfo`] it reads, and with `Router::layer`, so that the route's `MatchedPath` is
/// visible. The state is the same [`TrustedProxies`] as P1's.
pub async fn request_id(
    State(trusted): State<Arc<TrustedProxies>>,
    mut request: Request,
    next: Next,
) -> Response {
    let started = Instant::now();
    let id = accepted_id(&request, &trusted).unwrap_or_else(RequestId::generate);
    let log = RequestLog::default();
    let method = request.method().clone();
    let route = request
        .extensions()
        .get::<MatchedPath>()
        .map(|path| path.as_str().to_owned());
    let project = route
        .as_deref()
        .and_then(|template| project_segment(template, request.uri().path()));
    let client_ip = request
        .extensions()
        .get::<ClientInfo>()
        .map(|info| info.ip.to_string());
    request.extensions_mut().insert(id.clone());
    request.extensions_mut().insert(log.clone());

    let span = tracing::info_span!("request", request_id = %id);
    let mut response = next.run(request).instrument(span.clone()).await;

    if let Ok(value) = HeaderValue::from_str(id.as_str()) {
        response.headers_mut().insert(X_REQUEST_ID.clone(), value);
    }
    let latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    span.in_scope(|| {
        tracing::info!(
            target: "planner::request",
            request_id = %id,
            method = %method,
            route = route.as_deref(),
            status = response.status().as_u16(),
            latency_ms,
            client_ip = client_ip.as_deref(),
            user_id = log.user(),
            project = project.as_deref(),
            "request"
        );
    });
    response
}

/// The `X-Request-Id` of a request whose TCP peer is a trusted proxy, when it is non-empty
/// visible ASCII.
fn accepted_id(request: &Request, trusted: &TrustedProxies) -> Option<RequestId> {
    let ConnectInfo(peer) = request.extensions().get::<ConnectInfo<SocketAddr>>()?;
    if !trusted.contains(peer.ip()) {
        return None;
    }
    let value = request.headers().get(&X_REQUEST_ID)?.to_str().ok()?.trim();
    (!value.is_empty()).then(|| RequestId(value.into()))
}

/// The path segment at the position of the `{p}` segment of the route `template`.
fn project_segment(template: &str, path: &str) -> Option<String> {
    let index = template.split('/').position(|segment| segment == "{p}")?;
    path.split('/')
        .nth(index)
        .filter(|segment| !segment.is_empty())
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_ids_are_32_lowercase_hex_and_distinct() {
        let a = RequestId::generate();
        let b = RequestId::generate();
        assert_eq!(a.as_str().len(), 32);
        assert!(
            a.as_str()
                .bytes()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
        );
        assert_ne!(a, b);
    }

    #[test]
    fn redacted_never_prints_its_value() {
        let secret = Redacted("plnr_secret");
        assert_eq!(format!("{secret:?} {secret}"), "[REDACTED] [REDACTED]");
        assert_eq!(*secret.expose(), "plnr_secret");
    }

    #[test]
    fn project_is_the_p_segment() {
        assert_eq!(
            project_segment(
                "/api/v1/projects/{p}/workitems",
                "/api/v1/projects/alpha/workitems"
            ),
            Some("alpha".to_owned())
        );
        assert_eq!(
            project_segment("/api/v1/projects", "/api/v1/projects"),
            None
        );
        assert_eq!(
            project_segment("/admin/projects/{p}", "/admin/projects/beta"),
            Some("beta".to_owned())
        );
    }

    fn request(peer: &str, id: Option<&str>) -> Request {
        let mut builder = Request::builder().uri("/x");
        if let Some(id) = id {
            builder = builder.header(&X_REQUEST_ID, id);
        }
        let mut request = builder.body(axum::body::Body::empty()).unwrap();
        request
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::new(peer.parse().unwrap(), 1)));
        request
    }

    #[test]
    fn a_proxy_id_is_accepted_only_from_a_trusted_peer() {
        let trusted: TrustedProxies = "10.0.0.0/8".parse().unwrap();
        assert_eq!(
            accepted_id(&request("10.0.0.1", Some("abc-1")), &trusted).map(|id| id.0),
            Some("abc-1".into())
        );
        assert!(accepted_id(&request("203.0.113.1", Some("abc-1")), &trusted).is_none());
        assert!(accepted_id(&request("10.0.0.1", Some("  ")), &trusted).is_none());
        assert!(accepted_id(&request("10.0.0.1", None), &trusted).is_none());
    }

    #[test]
    fn the_layer_sets_the_header_and_shares_the_id_with_the_handler() {
        use axum::Router;
        use axum::routing::get;
        use tower::ServiceExt as _;

        let trusted = Arc::new(TrustedProxies::default());
        let app = Router::new()
            .route(
                "/projects/{p}",
                get(|id: RequestId| async move { id.to_string() }),
            )
            .layer(axum::middleware::from_fn_with_state(trusted, request_id));
        let mut request = Request::builder()
            .uri("/projects/alpha")
            .header(&X_REQUEST_ID, "spoofed")
            .body(axum::body::Body::empty())
            .unwrap();
        request
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::from(([203, 0, 113, 1], 1))));
        let response = futures_ready(app.oneshot(request)).unwrap();
        let header = response.headers()[&X_REQUEST_ID]
            .to_str()
            .unwrap()
            .to_owned();
        assert_eq!(header.len(), 32, "an untrusted peer's id is replaced");
        let body = futures_ready(axum::body::to_bytes(response.into_body(), 1024)).unwrap();
        assert_eq!(body, header.as_bytes());
    }

    /// Polls a future that completes without waiting on I/O or timers.
    fn futures_ready<F: Future>(future: F) -> F::Output {
        let mut future = std::pin::pin!(future);
        let mut context = std::task::Context::from_waker(std::task::Waker::noop());
        loop {
            if let std::task::Poll::Ready(output) = future.as_mut().poll(&mut context) {
                return output;
            }
        }
    }
}
