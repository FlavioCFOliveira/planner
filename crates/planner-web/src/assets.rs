//! Embedded static assets, served at `GET /static/{name}` (architecture.md A5, A13; web-api.md
//! W7).
//!
//! `build.rs` hashes every file under `assets/` into a URL name `<stem>.<8 hex>.<ext>`, and
//! precompresses it with brotli and gzip; the bodies are compiled into the binary. A changed
//! asset gets a new URL, so responses are cached for a year as `immutable`. The handler reads
//! nothing from disk and calls no service.

use axum::body::Body;
use axum::extract::Path;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::Response;

/// One embedded asset and its precompressed bodies.
struct Asset {
    /// The original bytes (identity coding).
    body: &'static [u8],
    /// The brotli body, when smaller than `body`.
    br: Option<&'static [u8]>,
    /// The gzip body, when smaller than `body`.
    gz: Option<&'static [u8]>,
    /// `Content-Type` of the asset.
    content_type: &'static str,
    /// Strong `ETag` of the identity body.
    etag: &'static str,
    /// Strong `ETag` of the brotli body.
    etag_br: &'static str,
    /// Strong `ETag` of the gzip body.
    etag_gz: &'static str,
}

include!(concat!(env!("OUT_DIR"), "/assets_gen.rs"));

/// `Cache-Control` of every asset: its URL changes with its content.
const CACHE_CONTROL: HeaderValue = HeaderValue::from_static("public, max-age=31536000, immutable");

/// The selected representation of an asset.
struct Representation {
    body: &'static [u8],
    encoding: Option<&'static str>,
    etag: &'static str,
}

/// `GET /static/{name}`: the embedded asset whose URL name is `name`.
///
/// 404 for an unknown name. Otherwise `Content-Type`, `ETag`, `Cache-Control` and
/// `Vary: Accept-Encoding`; 304 when `If-None-Match` matches the `ETag` of the selected
/// representation; the body is brotli, else gzip, else identity, as `Accept-Encoding` allows.
#[allow(
    clippy::unused_async,
    reason = "an axum handler is an async fn; the response needs no await"
)]
pub async fn serve(Path(name): Path<String>, headers: HeaderMap) -> Response {
    respond(&name, &headers)
}

/// The response of [`serve`] for the URL name `name` and the request `headers`.
#[must_use]
pub fn respond(name: &str, headers: &HeaderMap) -> Response {
    let Some(asset) = lookup(name) else {
        return status_only(StatusCode::NOT_FOUND);
    };
    let accept = headers.get(header::ACCEPT_ENCODING);
    let selected = select(asset, accept);

    let mut response = if if_none_match(headers, selected.etag) {
        status_only(StatusCode::NOT_MODIFIED)
    } else {
        let mut response = Response::new(Body::from(selected.body));
        response.headers_mut().insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static(asset.content_type),
        );
        if let Some(encoding) = selected.encoding {
            response
                .headers_mut()
                .insert(header::CONTENT_ENCODING, HeaderValue::from_static(encoding));
        }
        response
    };
    let headers = response.headers_mut();
    headers.insert(header::ETAG, HeaderValue::from_static(selected.etag));
    headers.insert(header::CACHE_CONTROL, CACHE_CONTROL);
    headers.insert(header::VARY, HeaderValue::from_static("accept-encoding"));
    response
}

/// An empty response with `status`.
fn status_only(status: StatusCode) -> Response {
    let mut response = Response::new(Body::empty());
    *response.status_mut() = status;
    response
}

/// Brotli before gzip before identity, each only when `Accept-Encoding` allows it.
fn select(asset: &'static Asset, accept: Option<&HeaderValue>) -> Representation {
    let accept = accept.and_then(|v| v.to_str().ok()).unwrap_or("");
    if let Some(body) = asset.br.filter(|_| accepts(accept, "br")) {
        return Representation {
            body,
            encoding: Some("br"),
            etag: asset.etag_br,
        };
    }
    if let Some(body) = asset.gz.filter(|_| accepts(accept, "gzip")) {
        return Representation {
            body,
            encoding: Some("gzip"),
            etag: asset.etag_gz,
        };
    }
    Representation {
        body: asset.body,
        encoding: None,
        etag: asset.etag,
    }
}

/// Whether the `Accept-Encoding` value allows `coding` (RFC 9110 §12.5.3): listed, or covered
/// by `*`, with a non-zero quality.
fn accepts(accept: &str, coding: &str) -> bool {
    let mut explicit = None;
    let mut wildcard = None;
    for element in accept.split(',') {
        let mut parts = element.split(';');
        let name = parts.next().unwrap_or("").trim();
        let allowed = parts
            .filter_map(|p| {
                p.trim()
                    .strip_prefix("q=")
                    .or_else(|| p.trim().strip_prefix("Q="))
            })
            .all(|q| !q.trim().chars().all(|c| c == '0' || c == '.'));
        if name.eq_ignore_ascii_case(coding) {
            explicit = Some(allowed);
        } else if name == "*" {
            wildcard = Some(allowed);
        }
    }
    explicit.or(wildcard).unwrap_or(false)
}

/// Whether `If-None-Match` matches `etag` by the weak comparison of RFC 9110 §13.1.2.
fn if_none_match(headers: &HeaderMap, etag: &str) -> bool {
    headers
        .get_all(header::IF_NONE_MATCH)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .map(str::trim)
        .any(|tag| tag == "*" || tag.strip_prefix("W/").unwrap_or(tag) == etag)
}
