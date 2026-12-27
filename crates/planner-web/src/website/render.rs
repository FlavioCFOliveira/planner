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
//!
//! Every error response, a refusal rendered by [`error_fragment`] or the 500 of a failed render,
//! carries `HX-Retarget: #errors` and `HX-Reswap: innerHTML`, so htmx swaps it into the fixed
//! error area of `layout.html` and leaves the request's own target untouched (web-api.md WEBSITE
//! routes, Refusals). `innerHTML` keeps the `#errors` element itself in place whatever `hx-swap`
//! the request carried.

use std::sync::atomic::{AtomicUsize, Ordering};

use askama::Template;
use axum::body::Body;
use axum::http::HeaderName;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::Response;

use crate::templates::layout::ErrorFragment;

/// The SE7 policy, set on every WEBSITE response (security.md, Content Security Policy).
pub const CONTENT_SECURITY_POLICY: &str = "default-src 'self'; style-src-attr 'unsafe-inline'; \
     base-uri 'none'; form-action 'self'; frame-ancestors 'none'";

/// `Content-Type` of every rendered template.
const TEXT_HTML: &str = "text/html; charset=utf-8";

/// `HX-Retarget` value of an error response: the error area of `layout.html` (W7 Refusals).
const ERRORS_TARGET: &str = "#errors";

/// `HX-Reswap` value of an error response: replace the content of the error area.
const ERRORS_SWAP: &str = "innerHTML";

/// The htmx 4 response header that replaces the swap target (S86).
static HX_RETARGET: HeaderName = HeaderName::from_static("hx-retarget");

/// The htmx 4 response header that makes the client load another page (S86).
static HX_REDIRECT: HeaderName = HeaderName::from_static("hx-redirect");

/// The htmx 4 response header that makes the client reload the page (S172).
static HX_REFRESH: HeaderName = HeaderName::from_static("hx-refresh");

/// The htmx 4 response header that replaces the address of the page (S172).
static HX_REPLACE_URL: HeaderName = HeaderName::from_static("hx-replace-url");

/// The htmx 4 response header that replaces the swap style.
static HX_RESWAP: HeaderName = HeaderName::from_static("hx-reswap");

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

/// An htmx fragment: `template` rendered with `status`, as `text/html; charset=utf-8`; the
/// success response of a write (W7). A refusal goes through [`error_fragment`]. A render error
/// is logged at ERROR and returns 500 with a static body.
pub fn fragment<T: Template + RenderSize>(status: StatusCode, template: &T) -> Response {
    html(status, template)
}

/// An htmx fragment followed by `extra`, markup already rendered: the out-of-band card bodies
/// that a drawer write appends after its own fragment (web-api.md WEBSITE routes, Write
/// responses; FR-KBN-044). A render error is logged at ERROR and returns 500 with a static
/// body.
pub fn fragment_with<T: Template + RenderSize>(
    status: StatusCode,
    template: &T,
    extra: &str,
) -> Response {
    let mut buffer = match render_buffer(template) {
        Ok(buffer) => buffer,
        Err(error) => return render_failed(std::any::type_name::<T>(), &error),
    };
    buffer.push_str(extra);
    rendered(status, buffer)
}

/// An htmx response of `markup`, already rendered: the out-of-band card bodies alone, the answer to
/// a value saved from the drawer that re-renders nothing in it (FR-KBN-076).
#[must_use]
pub fn rendered(status: StatusCode, markup: String) -> Response {
    let mut response = response(status, Body::from(markup));
    response
        .headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(TEXT_HTML));
    response
}

/// A refusal for an htmx request: the error fragment with `status` (web-api.md Status
/// mapping), retargeted to `#errors` (W7 Refusals). A render error is logged at ERROR and
/// returns 500 with a static body, retargeted too.
#[must_use]
pub fn error_fragment(status: StatusCode, template: &ErrorFragment<'_>) -> Response {
    let mut response = html(status, template);
    retarget_to_errors(&mut response);
    response
}

/// 200 with an empty body: the response to a deletion, which htmx swaps in (W7).
#[must_use]
pub fn empty() -> Response {
    response(StatusCode::OK, Body::empty())
}

/// 200 with `HX-Redirect: location` and an empty body: htmx loads `location` as a full page.
/// The success response of `POST /projects/{p}/boards`, with the new board's page, and of
/// `DELETE /projects/{p}/boards/{id}`, with the project's board list (W7 Write responses; htmx
/// ignores response headers on a 3xx, S86).
#[must_use]
pub fn redirect(location: HeaderValue) -> Response {
    let mut response = response(StatusCode::OK, Body::empty());
    response.headers_mut().insert(HX_REDIRECT.clone(), location);
    response
}

/// 303 See Other to `location`, without a body: the end of the login, the callback and the
/// logout (security.md, OIDC login, WEBSITE sessions; RFC 9110 §15.4.4).
#[must_use]
pub fn see_other(location: HeaderValue) -> Response {
    let mut response = response(StatusCode::SEE_OTHER, Body::empty());
    response.headers_mut().insert(header::LOCATION, location);
    response
}

/// 303 See Other to `location` (RFC 9110 §15.4.4); a location that is not a header value is a
/// defect (500).
#[must_use]
pub fn see_other_to(location: &str) -> Response {
    HeaderValue::from_str(location).map_or_else(
        |_| {
            tracing::error!("a 303 location is not a valid header value");
            response(StatusCode::INTERNAL_SERVER_ERROR, Body::empty())
        },
        see_other,
    )
}

/// 200 with `HX-Refresh: true` and an empty body: htmx reloads the page at its address, so the
/// rows, the summary and the pagination block of the list are rendered again. The success
/// response of a creation in, or a deletion from, a list shown on its own page (web-api.md List
/// pages, Writes: tables).
#[must_use]
pub fn refresh() -> Response {
    let mut response = response(StatusCode::OK, Body::empty());
    response
        .headers_mut()
        .insert(HX_REFRESH.clone(), HeaderValue::from_static("true"));
    response
}

/// Adds `HX-Replace-Url: address` to `response`: htmx replaces the address of the page shown
/// (web-api.md List pages, Writes: comments).
pub fn replace_url(response: &mut Response, address: &str) {
    if let Ok(value) = HeaderValue::from_str(address) {
        response.headers_mut().insert(HX_REPLACE_URL.clone(), value);
    } else {
        tracing::error!("an HX-Replace-Url address is not a valid header value");
    }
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
    rendered(status, buffer)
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
    retarget_to_errors(&mut response);
    response
}

/// Sets `HX-Retarget: #errors` and `HX-Reswap: innerHTML` on an error response (W7 Refusals).
fn retarget_to_errors(response: &mut Response) {
    let headers = response.headers_mut();
    headers.insert(HX_RETARGET.clone(), HeaderValue::from_static(ERRORS_TARGET));
    headers.insert(HX_RESWAP.clone(), HeaderValue::from_static(ERRORS_SWAP));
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

#[cfg(test)]
mod tests {
    use std::pin::pin;
    use std::task::{Context, Poll, Waker};

    use askama::Template;
    use axum::body::to_bytes;
    use axum::http::{HeaderValue, StatusCode};
    use axum::response::Response;

    use super::{
        CONTENT_SECURITY_POLICY, empty, error_fragment, fragment, no_content, page, redirect,
        refresh, render_buffer, replace_url,
    };
    use crate::templates::layout::ErrorFragment;

    /// Polls `future` once: every body here is complete, so nothing waits.
    fn ready<F: Future>(future: F) -> F::Output {
        let mut future = pin!(future);
        match future
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
        {
            Poll::Ready(output) => output,
            Poll::Pending => panic!("the future is not ready"),
        }
    }

    fn body(response: Response) -> Vec<u8> {
        ready(to_bytes(response.into_body(), usize::MAX))
            .expect("body")
            .to_vec()
    }

    fn header<'a>(response: &'a Response, name: &str) -> Option<&'a str> {
        response
            .headers()
            .get(name)
            .map(|v| v.to_str().expect("ASCII header"))
    }

    #[derive(Template)]
    #[template(source = "<p>{{ text }}</p>", ext = "html")]
    struct Probe<'a> {
        text: &'a str,
    }

    /// A template whose render fails: a defect, answered with a static 500 (LA22).
    #[derive(Template)]
    #[template(source = "<p>{{ self.fail()? }}</p>", ext = "html")]
    struct Failing;

    impl Failing {
        #[allow(clippy::unused_self, reason = "called from the template as a method")]
        fn fail(&self) -> askama::Result<&'static str> {
            Err(askama::Error::Fmt)
        }
    }

    /// A template of its own for the size test, so no other test moves its counter.
    #[derive(Template)]
    #[template(source = "<p>{{ text }}</p>", ext = "html")]
    struct Sized<'a> {
        text: &'a str,
    }

    crate::render_size!(Probe<'_>, Failing, Sized<'_>);

    fn assert_html(response: &Response, status: StatusCode) {
        assert_eq!(response.status(), status);
        assert_eq!(
            header(response, "content-type"),
            Some("text/html; charset=utf-8")
        );
        assert_eq!(
            header(response, "content-security-policy"),
            Some(
                "default-src 'self'; style-src-attr 'unsafe-inline'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'"
            )
        );
    }

    #[test]
    fn the_policy_is_the_one_of_se7() {
        assert_eq!(
            CONTENT_SECURITY_POLICY,
            "default-src 'self'; style-src-attr 'unsafe-inline'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'"
        );
    }

    #[test]
    fn page_and_fragment_are_html_with_the_policy() {
        let probe = Probe { text: "a<b" };
        let response = page(StatusCode::OK, &probe);
        assert_html(&response, StatusCode::OK);
        assert!(header(&response, "hx-retarget").is_none());
        assert_eq!(body(response), b"<p>a&#60;b</p>");

        let response = fragment(StatusCode::CREATED, &probe);
        assert_html(&response, StatusCode::CREATED);
        assert_eq!(body(response), b"<p>a&#60;b</p>");
    }

    #[test]
    fn error_fragment_is_retargeted_to_the_error_area() {
        let template = ErrorFragment {
            status: 409,
            heading: "Could not make this change",
            message: "Another Sprint of this project is already active. Close it first.",
            fields: &[],
            code: "SPRINT_ALREADY_ACTIVE",
            requirement: Some("FR-SPR-008"),
            request_id: "r1",
        };
        let response = error_fragment(StatusCode::CONFLICT, &template);
        assert_html(&response, StatusCode::CONFLICT);
        assert_eq!(header(&response, "hx-retarget"), Some("#errors"));
        assert_eq!(header(&response, "hx-reswap"), Some("innerHTML"));
        let text = String::from_utf8(body(response)).expect("UTF-8");
        assert!(text.contains("SPRINT_ALREADY_ACTIVE"));
    }

    #[test]
    fn empty_is_200_without_a_body() {
        let response = empty();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            header(&response, "content-security-policy"),
            Some(CONTENT_SECURITY_POLICY)
        );
        assert!(header(&response, "content-type").is_none());
        assert_eq!(body(response), Vec::<u8>::new());
    }

    #[test]
    fn no_content_is_204() {
        let response = no_content();
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
        assert_eq!(
            header(&response, "content-security-policy"),
            Some(CONTENT_SECURITY_POLICY)
        );
        assert_eq!(body(response), Vec::<u8>::new());
    }

    #[test]
    fn redirect_is_200_with_hx_redirect() {
        let response = redirect(HeaderValue::from_static("/projects/demo/boards/7"));
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            header(&response, "hx-redirect"),
            Some("/projects/demo/boards/7")
        );
        assert_eq!(
            header(&response, "content-security-policy"),
            Some(CONTENT_SECURITY_POLICY)
        );
        assert_eq!(body(response), Vec::<u8>::new());
    }

    #[test]
    fn refresh_is_200_empty_with_hx_refresh() {
        let mut response = refresh();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(header(&response, "hx-refresh"), Some("true"));
        replace_url(&mut response, "/projects/demo/workitems/1?comments_page=2");
        assert_eq!(
            header(&response, "hx-replace-url"),
            Some("/projects/demo/workitems/1?comments_page=2")
        );
        assert_eq!(body(response), Vec::<u8>::new());
    }

    #[test]
    fn a_failed_render_is_a_static_500() {
        for response in [
            page(StatusCode::OK, &Failing),
            fragment(StatusCode::OK, &Failing),
        ] {
            assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
            assert_eq!(
                header(&response, "content-type"),
                Some("text/plain; charset=utf-8")
            );
            assert_eq!(header(&response, "hx-retarget"), Some("#errors"));
            assert_eq!(
                header(&response, "content-security-policy"),
                Some(CONTENT_SECURITY_POLICY)
            );
            assert_eq!(body(response), b"Internal Server Error");
        }
    }

    #[test]
    fn render_buffer_reserves_the_last_size() {
        let long = "x".repeat(10_000);
        let first = render_buffer(&Sized { text: &long }).expect("render");
        assert_eq!(first.len(), 10_007);
        // The next render of the same type reserves at least the last size.
        let next = render_buffer(&Sized { text: "y" }).expect("render");
        assert!(next.capacity() >= 10_007);
        assert_eq!(next, "<p>y</p>");
    }
}
