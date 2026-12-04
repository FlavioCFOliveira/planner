//! Embedded static assets, served at `GET /static/{name}` (architecture.md A5, A13; web-api.md
//! W7).
//!
//! `build.rs` hashes every file under `assets/` into a URL name `<stem>.<8 hex>.<ext>`, and
//! precompresses it with brotli and gzip; the bodies are compiled into the binary. A changed
//! asset gets a new URL, so responses are cached for a year as `immutable`. The handler reads
//! nothing from disk and calls no service. Every response, 200, 304 and 404 alike, carries the
//! `Content-Security-Policy` of security.md SE7, as every other WEBSITE response does.

use axum::body::Body;
use axum::extract::Path;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::Response;

use crate::website::render::CONTENT_SECURITY_POLICY;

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
/// 404 for an unknown name. Every response carries the SE7 `Content-Security-Policy`.
/// Otherwise `Content-Type`, `ETag`, `Cache-Control` and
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
        let mut response = status_only(StatusCode::OK);
        *response.body_mut() = Body::from(selected.body);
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

/// An empty response with `status` and the SE7 `Content-Security-Policy`.
fn status_only(status: StatusCode) -> Response {
    let mut response = Response::new(Body::empty());
    *response.status_mut() = status;
    response.headers_mut().insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(CONTENT_SECURITY_POLICY),
    );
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

#[cfg(test)]
mod tests {
    use std::io::Read as _;
    use std::pin::pin;
    use std::task::{Context, Poll, Waker};

    use axum::Router;
    use axum::body::{Body, to_bytes};
    use axum::http::{Request, StatusCode, header};
    use axum::response::Response;
    use axum::routing::get;
    use sha2::{Digest, Sha256};
    use tower::ServiceExt as _;

    use super::{asset_url, serve};
    use crate::website::render::CONTENT_SECURITY_POLICY;

    /// The embedded assets: logical name, served bytes, `Content-Type`. `planner.css` is served
    /// as `build.rs` rewrote it: its `url()` paths replaced by the assets' `/static/` URLs.
    const ASSETS: [(&str, &[u8], &str); 8] = [
        (
            "css/planner.css",
            include_bytes!(concat!(env!("OUT_DIR"), "/rewritten/css/planner.css")),
            "text/css; charset=utf-8",
        ),
        (
            "js/planner.js",
            include_bytes!("../assets/js/planner.js"),
            "text/javascript; charset=utf-8",
        ),
        (
            "vendor/htmx-4.0.2.min.js",
            include_bytes!("../assets/vendor/htmx-4.0.2.min.js"),
            "text/javascript; charset=utf-8",
        ),
        (
            "vendor/Sortable-1.15.7.min.js",
            include_bytes!("../assets/vendor/Sortable-1.15.7.min.js"),
            "text/javascript; charset=utf-8",
        ),
        (
            "vendor/tabler-1.8.0.min.css",
            include_bytes!("../assets/vendor/tabler-1.8.0.min.css"),
            "text/css; charset=utf-8",
        ),
        (
            "vendor/tabler-1.8.0.min.js",
            include_bytes!("../assets/vendor/tabler-1.8.0.min.js"),
            "text/javascript; charset=utf-8",
        ),
        (
            "vendor/tabler-icons/icon-plus.svg",
            include_bytes!("../assets/vendor/tabler-icons/icon-plus.svg"),
            "image/svg+xml",
        ),
        (
            "vendor/tabler-icons/ti-check.svg",
            include_bytes!("../assets/vendor/tabler-icons/ti-check.svg"),
            "image/svg+xml",
        ),
    ];

    /// The source of `planner.css`, before `build.rs` rewrites its `url()` paths.
    const CSS_SOURCE: &str = include_str!("../assets/css/planner.css");

    const CSS: &[u8] = ASSETS[0].1;

    /// Drives `future` to completion; nothing here waits on I/O, so it never parks.
    fn ready<F: Future>(future: F) -> F::Output {
        let mut future = pin!(future);
        let mut context = Context::from_waker(Waker::noop());
        loop {
            if let Poll::Ready(output) = future.as_mut().poll(&mut context) {
                return output;
            }
        }
    }

    fn hex(bytes: &[u8]) -> String {
        use std::fmt::Write as _;
        bytes.iter().fold(String::new(), |mut out, b| {
            let _ = write!(out, "{b:02x}");
            out
        })
    }

    /// The `/static/{name}` route, as the WEBSITE router mounts it (W7).
    fn get_static(url: &str, headers: &[(&str, &str)]) -> Response {
        let mut request = Request::get(url);
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let router = Router::new().route("/static/{name}", get(serve));
        ready(router.oneshot(request.body(Body::empty()).expect("request"))).expect("infallible")
    }

    fn header(response: &Response, name: header::HeaderName) -> Option<&str> {
        response
            .headers()
            .get(name)
            .map(|v| v.to_str().expect("ASCII header"))
    }

    fn body(response: Response) -> Vec<u8> {
        ready(to_bytes(response.into_body(), usize::MAX))
            .expect("body")
            .to_vec()
    }

    fn css_url() -> &'static str {
        asset_url("css/planner.css").expect("planner.css")
    }

    /// The strong `ETag` of the identity body: the first 16 hex digits of its SHA-256.
    fn css_etag(suffix: &str) -> String {
        format!("\"{}{suffix}\"", &hex(&Sha256::digest(CSS))[..16])
    }

    #[test]
    fn asset_urls_are_content_hashed() {
        for (logical, bytes, _) in ASSETS {
            let url = asset_url(logical).expect(logical);
            let file = logical.rsplit('/').next().expect("file name");
            let (stem, ext) = file.rsplit_once('.').expect("extension");
            // The URL changes with any byte of the asset (task #48).
            let hash = &hex(&Sha256::digest(bytes))[..8];
            assert_eq!(url, format!("/static/{stem}.{hash}.{ext}"));
        }
    }

    #[test]
    fn unknown_and_unserved_files_have_no_url() {
        assert_eq!(asset_url("css/missing.css"), None);
        assert_eq!(asset_url("planner.css"), None);
        assert_eq!(asset_url("vendor/SHA256SUMS"), None);
        assert_eq!(asset_url("vendor/htmx-4.0.2.LICENSE"), None);
        assert_eq!(asset_url("vendor/tabler-1.8.0.LICENSE"), None);
        assert_eq!(asset_url("vendor/tabler-icons/SHA256SUMS"), None);
        assert_eq!(
            asset_url("vendor/tabler-icons/tabler-icons-3.55.0.LICENSE"),
            None
        );
    }

    /// Every `url()` of `planner.css` names an asset below `assets/` in the source and that
    /// asset's `/static/` URL in the served body: the 32 overrides of Tabler's `data:` icons
    /// (architecture.md, Tabler CSS icon overrides), none left as a `data:` URL, and one
    /// `icon-{name}.svg` per template icon (architecture.md, Template icons).
    #[test]
    fn planner_css_urls_are_rewritten_to_asset_urls() {
        let served = std::str::from_utf8(CSS).expect("UTF-8 CSS");
        let paths: Vec<&str> = CSS_SOURCE
            .split("url(\"")
            .skip(1)
            .map(|rest| rest.split_once('"').expect("closing quote").0)
            .collect();
        let overrides = paths
            .iter()
            .filter(|p| p.starts_with("vendor/tabler-icons/ti-"))
            .count();
        assert_eq!(overrides, 32, "one url() per override");
        let urls: Vec<&str> = served
            .split("url(\"")
            .skip(1)
            .map(|rest| rest.split_once('"').expect("closing quote").0)
            .collect();
        assert_eq!(urls.len(), paths.len());
        for (path, url) in paths.iter().zip(&urls) {
            assert!(
                path.starts_with("vendor/tabler-icons/ti-")
                    || path.starts_with("vendor/tabler-icons/icon-"),
                "{path}"
            );
            assert_eq!(asset_url(path), Some(*url), "{path}");
        }
        assert!(!served.contains("url(\"data:") && !served.contains("url(data:"));
    }

    /// The names of the icons the templates render: the first argument of every call of the
    /// `icon` macro (`m::icon("name", …)`, or `icon("name", …)` inside `macros.html`).
    fn template_icon_names() -> std::collections::BTreeSet<String> {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("templates");
        let mut names = std::collections::BTreeSet::new();
        let mut stack = vec![dir];
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(&dir).expect("read templates") {
                let path = entry.expect("entry").path();
                if path.is_dir() {
                    stack.push(path);
                    continue;
                }
                let text = std::fs::read_to_string(&path).expect("read template");
                for (at, _) in text.match_indices("icon(\"") {
                    let before = text[..at].chars().next_back();
                    if before.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
                        continue;
                    }
                    let rest = &text[at + "icon(\"".len()..];
                    let name = rest.split_once('"').expect("closing quote").0;
                    names.insert(name.to_owned());
                }
            }
        }
        names
    }

    /// Every icon a template renders has its `.ti-{name}` rule, whose `url()` names
    /// `icon-{name}.svg` (architecture.md, Template icons); `build.rs` fails the build when that
    /// file is missing.
    #[test]
    fn every_template_icon_has_a_mask_rule() {
        let names = template_icon_names();
        assert!(names.len() >= 27, "{names:?}");
        for name in &names {
            let rule = format!(
                ".ti-{name} {{\n  mask-image: url(\"vendor/tabler-icons/icon-{name}.svg\");\n}}"
            );
            assert!(CSS_SOURCE.contains(&rule), "missing rule for `{name}`");
        }
    }

    #[test]
    fn identity_response_headers() {
        for (logical, bytes, content_type) in ASSETS {
            let response = get_static(asset_url(logical).expect(logical), &[]);
            assert_eq!(response.status(), StatusCode::OK);
            assert_eq!(header(&response, header::CONTENT_TYPE), Some(content_type));
            assert_eq!(
                header(&response, header::CACHE_CONTROL),
                Some("public, max-age=31536000, immutable")
            );
            assert_eq!(header(&response, header::VARY), Some("accept-encoding"));
            assert_eq!(header(&response, header::CONTENT_ENCODING), None);
            let etag = format!("\"{}\"", &hex(&Sha256::digest(bytes))[..16]);
            assert_eq!(header(&response, header::ETAG), Some(etag.as_str()));
            assert_eq!(body(response), bytes);
        }
    }

    #[test]
    fn brotli_first_then_gzip_then_identity() {
        let response = get_static(css_url(), &[("accept-encoding", "gzip, deflate, br")]);
        assert_eq!(header(&response, header::CONTENT_ENCODING), Some("br"));
        assert_eq!(
            header(&response, header::ETAG),
            Some(css_etag(".br").as_str())
        );
        let mut decoded = Vec::new();
        brotli::BrotliDecompress(&mut body(response).as_slice(), &mut decoded).expect("brotli");
        assert_eq!(decoded, CSS);

        for accept in ["gzip", "br;q=0, gzip", "gzip;q=1.0, br;q=0.0"] {
            let response = get_static(css_url(), &[("accept-encoding", accept)]);
            assert_eq!(
                header(&response, header::CONTENT_ENCODING),
                Some("gzip"),
                "{accept}"
            );
            assert_eq!(
                header(&response, header::ETAG),
                Some(css_etag(".gz").as_str())
            );
            let mut decoded = Vec::new();
            flate2::read::GzDecoder::new(body(response).as_slice())
                .read_to_end(&mut decoded)
                .expect("gzip");
            assert_eq!(decoded, CSS);
        }

        let response = get_static(css_url(), &[("accept-encoding", "*")]);
        assert_eq!(header(&response, header::CONTENT_ENCODING), Some("br"));

        for accept in ["identity", "gzip;q=0, br;q=0", "deflate", "*;q=0"] {
            let response = get_static(css_url(), &[("accept-encoding", accept)]);
            assert_eq!(
                header(&response, header::CONTENT_ENCODING),
                None,
                "{accept}"
            );
            assert_eq!(header(&response, header::ETAG), Some(css_etag("").as_str()));
            assert_eq!(body(response), CSS);
        }
    }

    #[test]
    fn not_modified_on_a_matching_if_none_match() {
        let etag = css_etag("");
        let weak = format!("W/{etag}");
        let listed = format!("\"other\", {etag}");
        for value in [etag.as_str(), weak.as_str(), listed.as_str(), "*"] {
            let response = get_static(css_url(), &[("if-none-match", value)]);
            assert_eq!(response.status(), StatusCode::NOT_MODIFIED, "{value}");
            assert_eq!(header(&response, header::ETAG), Some(etag.as_str()));
            assert_eq!(
                header(&response, header::CACHE_CONTROL),
                Some("public, max-age=31536000, immutable")
            );
            assert_eq!(header(&response, header::VARY), Some("accept-encoding"));
            assert_eq!(body(response), Vec::<u8>::new());
        }
        // The brotli representation has its own ETag.
        let response = get_static(
            css_url(),
            &[
                ("if-none-match", &css_etag(".br")),
                ("accept-encoding", "br"),
            ],
        );
        assert_eq!(response.status(), StatusCode::NOT_MODIFIED);
        let response = get_static(
            css_url(),
            &[("if-none-match", &etag), ("accept-encoding", "br")],
        );
        assert_eq!(response.status(), StatusCode::OK);
    }

    /// N2: every `/static/{name}` response, 200, 304 and 404 alike, carries the SE7 policy.
    #[test]
    fn every_static_response_carries_the_policy() {
        let etag = css_etag("");
        for (url, request, status) in [
            (css_url(), None, StatusCode::OK),
            (css_url(), Some(("accept-encoding", "br")), StatusCode::OK),
            (
                css_url(),
                Some(("if-none-match", etag.as_str())),
                StatusCode::NOT_MODIFIED,
            ),
            ("/static/planner.00000000.css", None, StatusCode::NOT_FOUND),
        ] {
            let headers: Vec<(&str, &str)> = request.into_iter().collect();
            let response = get_static(url, &headers);
            assert_eq!(response.status(), status, "{url}");
            assert_eq!(
                header(&response, header::CONTENT_SECURITY_POLICY),
                Some(CONTENT_SECURITY_POLICY),
                "{url} {status}"
            );
        }
    }

    #[test]
    fn unknown_name_is_404() {
        for url in ["/static/planner.00000000.css", "/static/planner.css"] {
            let response = get_static(url, &[]);
            assert_eq!(response.status(), StatusCode::NOT_FOUND);
            assert_eq!(body(response), Vec::<u8>::new());
        }
    }
}
