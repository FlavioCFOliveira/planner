//! P5 request limits: the body size limit per route and the 30 s request timer
//! (layered-architecture.md P5; architecture.md, User photo storage).
//!
//! * Body size: [`DEFAULT_BODY_LIMIT`] (1 MiB) on every route and [`PHOTO_BODY_LIMIT`]
//!   (2 MiB + 64 KiB, the 2 MiB file and its `multipart/form-data` overhead) on the photo
//!   routes, set with axum's `DefaultBodyLimit`. The extractors that read a body refuse a larger
//!   one with 413 `PAYLOAD_TOO_LARGE`.
//! * Timer: [`request_timer`] starts one 30 s timer when the request reaches it, right after the
//!   request head. When it expires, a request whose body is still incomplete is refused with
//!   408 `REQUEST_TIMEOUT`, any other with 503 `PROCESSING_TIMEOUT`, without `Retry-After`.
//!
//! The refusal is rendered by the interface: problem details on `/api/v1`, the error fragment
//! or `error.html` on the WEBSITE ([`RefusalAnswer`]).

use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::{Context, Poll};
use std::time::Duration;

use axum::body::{Body, Bytes, HttpBody};
use axum::extract::{Request, State};
use axum::middleware::Next;
use axum::response::Response;
use http_body::{Frame, SizeHint};

use crate::error::{PresentationCode, request_id_in};
use crate::http::p7_request_id::RequestId;
use crate::website::extract::is_htmx;

/// The body limit of every route, in bytes (1 MiB).
pub const DEFAULT_BODY_LIMIT: usize = 1_048_576;

/// The body limit of the photo routes, in bytes (2 MiB + 64 KiB).
pub const PHOTO_BODY_LIMIT: usize = 2_162_688;

/// The request timer (30 s).
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// Renders a P5 refusal for the interface: its code, the request id and whether the request
/// is an htmx request.
pub type RefusalAnswer = fn(PresentationCode, RequestId, bool) -> Response;

/// A request body that records when it has been read to its end.
struct Tracked {
    inner: Body,
    complete: Arc<AtomicBool>,
}

impl Tracked {
    fn mark(&self) {
        // Release pairs with the Acquire load of the timer: the flag publishes nothing else, but
        // the timer runs on another task.
        self.complete.store(true, Ordering::Release);
    }
}

impl HttpBody for Tracked {
    type Data = Bytes;
    type Error = axum::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Self::Data>, Self::Error>>> {
        let polled = Pin::new(&mut self.inner).poll_frame(cx);
        match &polled {
            Poll::Ready(None) => self.mark(),
            Poll::Ready(Some(Ok(_))) if self.inner.is_end_stream() => self.mark(),
            _ => {}
        }
        polled
    }

    fn is_end_stream(&self) -> bool {
        self.inner.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        self.inner.size_hint()
    }
}

/// Middleware: the 30 s request timer, with `answer` rendering its refusal. Installed inside
/// the general rate-limit bucket and outside the route authentication.
pub async fn request_timer(
    State(answer): State<RefusalAnswer>,
    request: Request,
    next: Next,
) -> Response {
    let (parts, body) = request.into_parts();
    let request_id = request_id_in(&parts.extensions);
    let htmx = is_htmx(&parts.headers);
    let complete = Arc::new(AtomicBool::new(body.is_end_stream()));
    let body = Body::new(Tracked {
        inner: body,
        complete: Arc::clone(&complete),
    });
    let request = Request::from_parts(parts, body);
    if let Ok(response) = tokio::time::timeout(REQUEST_TIMEOUT, next.run(request)).await {
        response
    } else {
        let code = if complete.load(Ordering::Acquire) {
            PresentationCode::ProcessingTimeout
        } else {
            PresentationCode::RequestTimeout
        };
        tracing::info!(code = code.as_str(), "request timer expired");
        answer(code, request_id, htmx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::to_bytes;

    #[test]
    fn limits_are_those_of_p5() {
        assert_eq!(DEFAULT_BODY_LIMIT, 1024 * 1024);
        assert_eq!(PHOTO_BODY_LIMIT, 2 * 1024 * 1024 + 64 * 1024);
        assert_eq!(REQUEST_TIMEOUT, Duration::from_secs(30));
    }

    /// Polls a future that completes without waiting on I/O or timers.
    fn ready<F: Future>(future: F) -> F::Output {
        let mut future = std::pin::pin!(future);
        let mut context = Context::from_waker(std::task::Waker::noop());
        loop {
            if let Poll::Ready(output) = future.as_mut().poll(&mut context) {
                return output;
            }
        }
    }

    #[test]
    fn a_body_read_to_its_end_is_complete() {
        let complete = Arc::new(AtomicBool::new(false));
        let body = Body::new(Tracked {
            inner: Body::from("abc"),
            complete: Arc::clone(&complete),
        });
        assert!(!complete.load(Ordering::Acquire));
        let bytes = ready(to_bytes(body, 16)).unwrap();
        assert_eq!(&bytes[..], b"abc");
        assert!(complete.load(Ordering::Acquire));
    }
}
