//! Rendering of WEBSITE templates into HTTP responses.
//!
//! A render writes into one output buffer, reserved up front at the larger of askama's size
//! hint and the size of the last render of the same template type, so a steady-state render
//! allocates once (testing.md T9). The buffer becomes the response body without a copy.
//! Every response built here carries the `Content-Security-Policy` of security.md SE7. Write
//! responses follow web-api.md WEBSITE routes, Write responses (W7): the fragment, an empty
//! 200 for a deletion, a 204 for the board move and order requests.
//!
//! A failed render is a defect (layered-architecture.md, Presentation layer; LA22): it is
//! logged at ERROR with `tracing` and answered with a static 500. The request id is not a
//! parameter of the helpers: P7 attaches it to every log line of the request through the
//! request's span (operations.md, Observability), so the event carries it whenever the
//! render runs inside that span.

use std::sync::atomic::{AtomicUsize, Ordering};

use askama::Template;
use axum::body::Body;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::Response;

/// The SE7 policy, set on every WEBSITE response (security.md, Content Security Policy).
pub const CONTENT_SECURITY_POLICY: &str =
    "default-src 'self'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'";

/// `Content-Type` of every rendered template.
const TEXT_HTML: &str = "text/html; charset=utf-8";

/// Body of the 500 response to a failed render: static, so it cannot fail itself.
const RENDER_FAILED_BODY: &str = "Internal Server Error";

/// The size of the last render of one template type, which sizes the next render's buffer.
///
/// Implemented per template struct by [`render_size!`](crate::render_size).
pub trait RenderSize {
    /// The last rendered size, in bytes, of this template type.
    fn last_size() -> &'static AtomicUsize;
}

/// Implements [`RenderSize`] for each listed template type, each with its own counter.
///
/// ```ignore
/// planner_web::render_size!(Layout<'_>, ErrorPage<'_>);
/// ```
#[macro_export]
macro_rules! render_size {
    ($($template:ty),+ $(,)?) => {
        $(
            impl $crate::website::render::RenderSize for $template {
                fn last_size() -> &'static ::std::sync::atomic::AtomicUsize {
                    static LAST_SIZE: ::std::sync::atomic::AtomicUsize =
                        ::std::sync::atomic::AtomicUsize::new(0);
                    &LAST_SIZE
                }
            }
        )+
    };
}

/// Renders `template` into a new buffer of capacity `max(T::SIZE_HINT, last size of T)`.
///
/// The rendered size is then recorded as the last size of `T`.
pub fn render_buffer<T: Template + RenderSize>(template: &T) -> askama::Result<String> {
    // Relaxed: the size is a capacity hint only; no other memory is published through it.
    let last = T::last_size().load(Ordering::Relaxed);
    let mut buffer = String::with_capacity(T::SIZE_HINT.max(last));
    template.render_into(&mut buffer)?;
    T::last_size().store(buffer.len(), Ordering::Relaxed);
    Ok(buffer)
}

/// A full page: `template` rendered with `status`, as `text/html; charset=utf-8`.
///
/// A render error is logged at ERROR and returns 500 with a static body.
pub fn page<T: Template + RenderSize>(status: StatusCode, template: &T) -> Response {
    html(status, template)
}

/// An htmx fragment: `template` rendered with `status`, as `text/html; charset=utf-8`.
///
/// A refusal is the error fragment with the status of web-api.md Status mapping, which htmx 4
/// swaps (W7). A render error is logged at ERROR and returns 500 with a static body.
pub fn fragment<T: Template + RenderSize>(status: StatusCode, template: &T) -> Response {
    html(status, template)
}

/// 200 with an empty body: the response to a deletion, which htmx swaps in (W7).
#[must_use]
pub fn empty() -> Response {
    response(StatusCode::OK, Body::empty())
}

/// 204: the response to the board move and order requests of `planner.js` (W7).
#[must_use]
pub fn no_content() -> Response {
    response(StatusCode::NO_CONTENT, Body::empty())
}

/// Renders `template` into an HTML response, or logs the error and returns a 500.
fn html<T: Template + RenderSize>(status: StatusCode, template: &T) -> Response {
    let buffer = match render_buffer(template) {
        Ok(buffer) => buffer,
        Err(error) => return render_failed(std::any::type_name::<T>(), &error),
    };
    let mut response = response(status, Body::from(buffer));
    response
        .headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(TEXT_HTML));
    response
}

/// Logs a failed render of `template` at ERROR and builds the static 500 response.
///
/// Cold: the success path of [`html`] stays small.
#[cold]
fn render_failed(template: &'static str, error: &askama::Error) -> Response {
    tracing::error!(template, %error, "template render failed");
    let mut response = response(
        StatusCode::INTERNAL_SERVER_ERROR,
        Body::from(RENDER_FAILED_BODY),
    );
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/plain; charset=utf-8"),
    );
    response
}

/// A response with `status`, `body` and the SE7 `Content-Security-Policy` header.
fn response(status: StatusCode, body: Body) -> Response {
    let mut response = Response::new(body);
    *response.status_mut() = status;
    response.headers_mut().insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(CONTENT_SECURITY_POLICY),
    );
    response
}
