//! HTTP client of `/api/v1` (reqwest with rustls, C8).
//!
//! docs/technical-spec/cli.md, Configuration and credentials (Transport): every request sends
//! `Authorization: Bearer <token>` and `X-Device-Id` (FR-CLI-004, FR-AUTH-014); the server URL
//! MUST be `https`, except `http` on the loopback hosts `127.0.0.1`, `::1` and `localhost`.
//!
//! The client is blocking: one run makes one request, so an async runtime would add size and
//! nothing else (cli.md is silent on the I/O model).

use std::fmt::Display;
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;
use std::time::Duration;

use reqwest::blocking::{Client, Response};
use reqwest::header::{AUTHORIZATION, HeaderMap, HeaderName, HeaderValue};
use reqwest::redirect::Policy;
use reqwest::{Method, Url};

use crate::config::{DeviceId, Secret, Settings};
use crate::output::{CliError, ErrorCode};

/// The request timeout (connect, send and whole response).
const TIMEOUT: Duration = Duration::from_secs(30);

/// The device header (web-api.md, Headers; security.md, CLI tokens).
const X_DEVICE_ID: HeaderName = HeaderName::from_static("x-device-id");

/// The path of the WEB API under the server URL.
const API_PREFIX: [&str; 2] = ["api", "v1"];

/// The hosts on which `http` is accepted, as `Url::host_str` normalises them (an IPv6 host
/// keeps its brackets).
const LOOPBACK_HOSTS: [&str; 3] = ["127.0.0.1", "[::1]", "localhost"];

/// One request to `/api/v1`: method, path segments below `/api/v1`, query and JSON body.
///
/// Path segments are percent-encoded when the URL is built, so a project name or an id is
/// passed as it is.
#[derive(Debug, Clone)]
pub struct ApiRequest {
    method: Method,
    segments: Vec<String>,
    query: Vec<(&'static str, String)>,
    body: Option<serde_json::Value>,
}

impl ApiRequest {
    /// A request with `method` on `/api/v1/<segments…>`.
    #[must_use]
    pub fn new<S: AsRef<str>>(method: Method, segments: &[S]) -> Self {
        Self {
            method,
            segments: segments.iter().map(|s| s.as_ref().to_owned()).collect(),
            query: Vec::new(),
            body: None,
        }
    }

    /// `GET /api/v1/<segments…>`.
    #[must_use]
    pub fn get<S: AsRef<str>>(segments: &[S]) -> Self {
        Self::new(Method::GET, segments)
    }

    /// `POST /api/v1/<segments…>`.
    #[must_use]
    pub fn post<S: AsRef<str>>(segments: &[S]) -> Self {
        Self::new(Method::POST, segments)
    }

    /// `PUT /api/v1/<segments…>`.
    #[must_use]
    pub fn put<S: AsRef<str>>(segments: &[S]) -> Self {
        Self::new(Method::PUT, segments)
    }

    /// `PATCH /api/v1/<segments…>`.
    #[must_use]
    pub fn patch<S: AsRef<str>>(segments: &[S]) -> Self {
        Self::new(Method::PATCH, segments)
    }

    /// `DELETE /api/v1/<segments…>`.
    #[must_use]
    pub fn delete<S: AsRef<str>>(segments: &[S]) -> Self {
        Self::new(Method::DELETE, segments)
    }

    /// Appends the query parameter `name=value`.
    #[must_use]
    pub fn query(mut self, name: &'static str, value: impl Display) -> Self {
        self.query.push((name, value.to_string()));
        self
    }

    /// Appends `name=value` when `value` is present (an optional flag).
    #[must_use]
    pub fn query_opt(self, name: &'static str, value: Option<impl Display>) -> Self {
        match value {
            Some(value) => self.query(name, value),
            None => self,
        }
    }

    /// Sets the JSON body.
    #[must_use]
    pub fn json(mut self, body: serde_json::Value) -> Self {
        self.body = Some(body);
        self
    }
}

/// A response received from the server: its status and its body bytes, unchanged.
#[derive(Debug)]
pub struct ApiResponse {
    /// The HTTP status code.
    pub status: u16,
    /// The body bytes.
    pub body: Vec<u8>,
}

/// The client of `/api/v1`: base URL, credentials headers, 30 s timeout, no redirects.
pub struct ApiClient {
    http: Client,
    base: Url,
}

impl ApiClient {
    /// Builds the client from the effective settings.
    ///
    /// Errors, in this order: no server URL (exit 8, `SERVER_URL_MISSING`); a server URL that
    /// does not parse (exit 2, `USAGE`) or is outside the policy (exit 2, `INSECURE_URL`); no token
    /// (exit 3, `TOKEN_MISSING`); a token that is not a valid header value (exit 8,
    /// `CONFIG_UNREADABLE`).
    pub fn new(settings: &Settings, device_id: &DeviceId) -> Result<Self, CliError> {
        let raw = settings.server_url.as_deref().ok_or_else(|| {
            CliError::new(
                ErrorCode::ServerUrlMissing,
                "no server URL configured; run `planner config set-server` or set \
                 PLANNER_SERVER_URL",
            )
        })?;
        let base = check_server_url(raw)?;
        let token = settings.token.as_ref().ok_or_else(|| {
            CliError::new(
                ErrorCode::TokenMissing,
                "no token configured; run `planner config set-token` or set PLANNER_TOKEN",
            )
        })?;
        let http = Client::builder()
            .timeout(TIMEOUT)
            // A redirect is never part of `/api/v1`; following one could carry the token to
            // another origin or downgrade it to plain http.
            .redirect(Policy::none())
            .user_agent(concat!("planner-cli/", env!("CARGO_PKG_VERSION")))
            .default_headers(credential_headers(token, device_id)?)
            .build()
            .map_err(|e| {
                CliError::new(
                    ErrorCode::IoError,
                    format!("cannot initialise the HTTP client: {}", chain(&e)),
                )
            })?;
        Ok(Self { http, base })
    }

    /// Sends `request` and reads the whole response.
    ///
    /// Errors: connection failure, timeout or a broken response (exit 7, `NETWORK`).
    pub fn send(&self, request: &ApiRequest) -> Result<ApiResponse, CliError> {
        let response = self.execute(request)?;
        let status = response.status().as_u16();
        let body = response.bytes().map_err(network)?.to_vec();
        Ok(ApiResponse { status, body })
    }

    /// Sends `request` and streams a successful (2xx) body into the file `dest`, created or
    /// truncated; returns `None` then. Any other status returns the response, read whole, and
    /// leaves `dest` untouched. A partly written file is removed.
    ///
    /// Errors: transport failure (exit 7, `NETWORK`); `dest` cannot be written (exit 8,
    /// `IO_ERROR`).
    pub fn download(
        &self,
        request: &ApiRequest,
        dest: &Path,
    ) -> Result<Option<ApiResponse>, CliError> {
        let mut response = self.execute(request)?;
        let status = response.status();
        if !status.is_success() {
            let body = response.bytes().map_err(network)?.to_vec();
            return Ok(Some(ApiResponse {
                status: status.as_u16(),
                body,
            }));
        }
        let mut file = File::create(dest).map_err(|e| io_error(dest, &e))?;
        let result = response
            .copy_to(&mut file)
            .map_err(network)
            .and_then(|_| file.flush().map_err(|e| io_error(dest, &e)));
        if result.is_err() {
            drop(file);
            let _ = fs::remove_file(dest);
        }
        result.map(|()| None)
    }

    fn execute(&self, request: &ApiRequest) -> Result<Response, CliError> {
        let mut builder = self.http.request(request.method.clone(), self.url(request));
        if let Some(body) = &request.body {
            builder = builder.json(body);
        }
        builder.send().map_err(network)
    }

    /// `<server URL>/api/v1/<segments…>?<query>`, every segment percent-encoded.
    fn url(&self, request: &ApiRequest) -> Url {
        let mut url = self.base.clone();
        if let Ok(mut path) = url.path_segments_mut() {
            path.pop_if_empty()
                .extend(API_PREFIX)
                .extend(request.segments.iter());
        }
        if !request.query.is_empty() {
            url.query_pairs_mut()
                .extend_pairs(request.query.iter().map(|(k, v)| (*k, v.as_str())));
        }
        url
    }
}

/// Parses `raw` and applies the transport policy: `https`, or `http` with host `127.0.0.1`,
/// `::1` or `localhost`. Query and fragment are dropped.
///
/// Errors: not a URL (exit 2, `USAGE`); outside the policy (exit 2, `INSECURE_URL`) (user
/// decision 2026-12-04).
pub fn check_server_url(raw: &str) -> Result<Url, CliError> {
    let mut url = Url::parse(raw).map_err(|e| {
        CliError::new(
            ErrorCode::Usage,
            format!("the server URL is not a valid URL: {e}"),
        )
    })?;
    let allowed = match url.scheme() {
        "https" => url.host_str().is_some(),
        "http" => url
            .host_str()
            .is_some_and(|host| LOOPBACK_HOSTS.contains(&host)),
        _ => false,
    };
    if !allowed {
        return Err(CliError::new(
            ErrorCode::InsecureUrl,
            "the server URL must use https; http is accepted only for 127.0.0.1, ::1 and \
             localhost",
        ));
    }
    url.set_query(None);
    url.set_fragment(None);
    Ok(url)
}

/// `Authorization: Bearer <token>` (marked sensitive) and `X-Device-Id`.
fn credential_headers(token: &Secret, device_id: &DeviceId) -> Result<HeaderMap, CliError> {
    let mut bearer =
        HeaderValue::from_str(&format!("Bearer {}", token.expose())).map_err(|_| {
            CliError::new(
                ErrorCode::ConfigUnreadable,
                "the token contains characters not allowed in an HTTP header",
            )
        })?;
    bearer.set_sensitive(true);
    let mut headers = HeaderMap::with_capacity(2);
    headers.insert(AUTHORIZATION, bearer);
    // A `DeviceId` is 24 ASCII alphanumerics, always a valid header value.
    if let Ok(device) = HeaderValue::from_str(device_id.as_str()) {
        headers.insert(X_DEVICE_ID, device);
    }
    Ok(headers)
}

fn network(e: reqwest::Error) -> CliError {
    let e = e.without_url();
    let what = if e.is_timeout() {
        "the request timed out after 30 s"
    } else if e.is_connect() {
        "cannot connect to the server"
    } else {
        "the request to the server failed"
    };
    CliError::new(ErrorCode::Network, format!("{what}: {}", chain(&e)))
}

fn io_error(path: &Path, e: &std::io::Error) -> CliError {
    CliError::new(
        ErrorCode::IoError,
        format!("cannot write {}: {e}", path.display()),
    )
}

/// The error and its sources, joined by `: `.
fn chain(e: &dyn std::error::Error) -> String {
    let mut text = e.to_string();
    let mut source = e.source();
    while let Some(cause) = source {
        text.push_str(": ");
        text.push_str(&cause.to_string());
        source = cause.source();
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exit::Exit;

    #[test]
    fn https_is_accepted_on_any_host() {
        for raw in [
            "https://planner.example.org",
            "https://planner.example.org:8443/base/",
            "https://10.0.0.7",
            "https://[2001:db8::1]",
            "https://localhost",
        ] {
            assert!(check_server_url(raw).is_ok(), "{raw}");
        }
    }

    #[test]
    fn http_is_accepted_on_loopback_hosts() {
        for raw in [
            "http://127.0.0.1",
            "http://127.0.0.1:8080",
            "http://[::1]",
            "http://[::1]:8080/",
            "http://localhost",
            "http://localhost:3000",
            "http://LOCALHOST:3000",
        ] {
            assert!(check_server_url(raw).is_ok(), "{raw}");
        }
    }

    #[test]
    fn http_elsewhere_is_insecure_url_exit_2() {
        for raw in [
            "http://planner.example.org",
            "http://10.0.0.7",
            "http://127.0.0.2",
            "http://192.168.1.1:8080",
            "http://[2001:db8::1]",
            "http://localhost.example.org",
            "http://127.0.0.1.example.org",
            "http://0.0.0.0",
            "ftp://127.0.0.1",
            "file:///etc/passwd",
            "ws://localhost",
        ] {
            let err = check_server_url(raw).expect_err(raw);
            assert_eq!(err.code(), ErrorCode::InsecureUrl, "{raw}");
            assert_eq!(err.exit(), Exit::Usage, "{raw}");
        }
    }

    #[test]
    fn a_value_that_is_not_a_url_is_usage_exit_2() {
        for raw in [
            "",
            "planner.example.org",
            "://x",
            "http://",
            "https://exa mple.org",
        ] {
            let err = check_server_url(raw).expect_err(raw);
            assert_eq!(err.code(), ErrorCode::Usage, "{raw}");
            assert_eq!(err.exit(), Exit::Usage, "{raw}");
        }
    }

    #[test]
    fn query_and_fragment_are_dropped() {
        let url = check_server_url("https://planner.example.org/p?x=1#y").expect("valid");
        assert_eq!(url.as_str(), "https://planner.example.org/p");
    }

    fn client(base: &str) -> ApiClient {
        ApiClient {
            http: Client::new(),
            base: check_server_url(base).expect("valid"),
        }
    }

    #[test]
    fn request_urls_are_under_api_v1_with_encoded_segments() {
        let request = ApiRequest::get(&["projects", "a b/c", "workitems"])
            .query("limit", 50)
            .query_opt("after", None::<u32>)
            .query_opt("sprint", Some(3));
        for base in ["https://p.example.org", "https://p.example.org/"] {
            assert_eq!(
                client(base).url(&request).as_str(),
                "https://p.example.org/api/v1/projects/a%20b%2Fc/workitems?limit=50&sprint=3"
            );
        }
        assert_eq!(
            client("https://p.example.org/base/").url(&request).as_str(),
            "https://p.example.org/base/api/v1/projects/a%20b%2Fc/workitems?limit=50&sprint=3"
        );
    }

    #[test]
    fn credential_headers_carry_the_token_marked_sensitive_and_the_device() {
        let token = Secret::new("plnr_dW5pdC1oZWFkZXJzLXRva2Vu".to_owned());
        let device = DeviceId::parse("AbCdEfGhIjKlMnOpQrStUv12").expect("valid id");
        let headers = credential_headers(&token, &device).expect("valid headers");
        let bearer = &headers[AUTHORIZATION];
        assert!(bearer.is_sensitive());
        assert_eq!(bearer, "Bearer plnr_dW5pdC1oZWFkZXJzLXRva2Vu");
        assert_eq!(headers[X_DEVICE_ID], "AbCdEfGhIjKlMnOpQrStUv12");
    }

    #[test]
    fn a_token_that_is_not_a_header_value_is_refused_without_echo() {
        let token = Secret::new("plnr_bad\ntoken-value".to_owned());
        let device = DeviceId::parse("AbCdEfGhIjKlMnOpQrStUv12").expect("valid id");
        let err = credential_headers(&token, &device).expect_err("newline refused");
        assert_eq!(err.code(), ErrorCode::ConfigUnreadable);
        assert!(!err.detail().contains("token-value"), "{}", err.detail());
    }
}
