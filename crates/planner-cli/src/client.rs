//! HTTP client of `/api/v1` (reqwest with rustls, C8).
//!
//! docs/technical-spec/cli.md, Configuration and credentials (Transport): every request sends
//! `X-Device-Id` (FR-AUTH-014) and, except the token endpoint, `Authorization: Bearer
//! <credential>` (FR-CLI-004); the server URL MUST be `https`, except `http` on the loopback
//! hosts `127.0.0.1`, `::1` and `localhost`. The token endpoint `POST /api/v1/oauth/token`
//! speaks the OAuth 2.0 wire format (web-api.md W9): a form-encoded request and RFC 6749 JSON
//! bodies.
//!
//! The client is blocking: one run makes one request, so an async runtime would add size and
//! nothing else (cli.md is silent on the I/O model).

use std::ffi::OsStr;
use std::fmt::Display;
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;
use std::time::Duration;

use reqwest::blocking::{Client, RequestBuilder, Response};
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE, HeaderName, HeaderValue};
use reqwest::redirect::Policy;
use reqwest::{Method, Url};
use serde::Deserialize;

use crate::config::{DeviceId, Secret};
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

/// One path segment of an [`ApiRequest`], encoded when the URL is built.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Segment {
    /// Percent-encoded by the URL's own path-segment rules: a project name, a noun, an id.
    Plain(String),
    /// Every byte outside the RFC 3986 unreserved set (`A–Z a–z 0–9 - . _ ~`) percent-encoded:
    /// a user `email` (cli.md, User arguments; C18).
    Strict(String),
}

/// One request to `/api/v1`: method, path segments below `/api/v1`, query and JSON body.
///
/// Path segments are percent-encoded when the URL is built, so a project name or an id is
/// passed as it is.
#[derive(Debug, Clone)]
pub struct ApiRequest {
    method: Method,
    segments: Vec<Segment>,
    query: Vec<(&'static str, String)>,
    body: Option<serde_json::Value>,
}

impl ApiRequest {
    /// A request with `method` on `/api/v1/<segments…>`.
    #[must_use]
    pub fn new<S: AsRef<str>>(method: Method, segments: &[S]) -> Self {
        Self {
            method,
            segments: segments
                .iter()
                .map(|s| Segment::Plain(s.as_ref().to_owned()))
                .collect(),
            query: Vec::new(),
            body: None,
        }
    }

    /// Appends a path segment encoded strictly: every byte outside the RFC 3986 unreserved set
    /// percent-encoded (cli.md, User arguments: the `{user}` segment of the membership verbs).
    #[must_use]
    pub fn strict_segment(mut self, segment: &str) -> Self {
        self.segments.push(Segment::Strict(segment.to_owned()));
        self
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

    /// Refuses a value of the command that leaves the request without its address (cli.md, Local
    /// validation): an empty path segment, or `.` and `..`, which a URL drops with the segment
    /// before it, so that the request would go to another resource.
    ///
    /// Errors: such a segment (exit 2, `USAGE`).
    pub fn check_address(&self) -> Result<(), CliError> {
        let unusable = |segment: &&Segment| {
            let (Segment::Plain(text) | Segment::Strict(text)) = segment;
            matches!(text.as_str(), "" | "." | "..")
        };
        match self.segments.iter().find(unusable) {
            None => Ok(()),
            Some(Segment::Plain(text) | Segment::Strict(text)) => Err(CliError::new(
                ErrorCode::Usage,
                format!(
                    "'{text}' designates no project, entity or user: an empty value, . and .. are \
                     no part of an address; nothing was sent"
                ),
            )),
        }
    }

    /// Sets the JSON body.
    #[must_use]
    pub fn json(mut self, body: serde_json::Value) -> Self {
        self.body = Some(body);
        self
    }
}

#[cfg(test)]
impl ApiRequest {
    /// The HTTP method, for the request-building tests of the noun modules.
    pub fn method(&self) -> &Method {
        &self.method
    }

    /// The JSON body, for the request-building tests of the noun modules.
    pub fn body(&self) -> Option<&serde_json::Value> {
        self.body.as_ref()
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

/// The credential headers of one request: the bearer credential and the `DEVICE-ID` sent with
/// it.
#[derive(Debug, Clone, Copy)]
pub struct Bearer<'a> {
    /// The access credential or the setup token.
    pub token: &'a Secret,
    /// The `DEVICE-ID` the credential is bound to.
    pub device_id: &'a DeviceId,
}

/// A successful response of the token endpoint (web-api.md, Token endpoint). Unknown members
/// are ignored [RFC 6749 §5.1]. The credentials are registered for redaction on receipt.
#[derive(Debug, Deserialize)]
pub struct TokenGrant {
    /// `plnr_at_…` (login) or `plnr_st_…` (setup token).
    #[serde(deserialize_with = "secret")]
    pub access_token: Secret,
    /// Seconds to the access credential's expiry.
    #[serde(default)]
    pub expires_in: Option<i64>,
    /// `plnr_rt_…`; absent for a setup token.
    #[serde(default, deserialize_with = "optional_secret")]
    pub refresh_token: Option<Secret>,
    /// The access credential's expiry (RFC 3339).
    #[serde(default)]
    pub access_expiresdt: Option<String>,
    /// The refresh credential's expiry, or the setup token's (RFC 3339).
    #[serde(default)]
    pub expiresdt: Option<String>,
}

impl TokenGrant {
    /// `access_expiresdt`, else the time `expires_in` seconds after `now`.
    #[must_use]
    pub fn access_expires(&self, now: i64) -> Option<String> {
        self.access_expiresdt.clone().or_else(|| {
            self.expires_in
                .map(|seconds| crate::utc::format(now.saturating_add(seconds)))
        })
    }
}

fn secret<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Secret, D::Error> {
    String::deserialize(d).map(Secret::new)
}

fn optional_secret<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Secret>, D::Error> {
    Option::<String>::deserialize(d).map(|v| v.map(Secret::new))
}

/// An RFC 6749 error body of the token endpoint, with the planner members (web-api.md W9).
#[derive(Debug, Deserialize)]
pub struct TokenError {
    /// `invalid_request`, `invalid_client`, `invalid_grant`, `unsupported_grant_type`, …
    pub error: String,
    /// One human sentence.
    #[serde(default)]
    pub error_description: Option<String>,
    /// The planner problem code, for example `REFRESH_EXPIRED`.
    #[serde(default)]
    pub code: Option<String>,
    /// The requirement the refusal enforces.
    #[serde(default)]
    pub requirement: Option<String>,
}

impl TokenError {
    /// The planner `code`, else the RFC 6749 `error`.
    #[must_use]
    pub fn reason(&self) -> &str {
        self.code.as_deref().unwrap_or(&self.error)
    }
}

/// The outcome of a token request that reached the server.
#[derive(Debug)]
pub enum TokenReply {
    /// 200 with a token response.
    Granted(TokenGrant),
    /// A 4xx RFC 6749 error body.
    Refused {
        /// The HTTP status.
        status: u16,
        /// The body.
        error: TokenError,
    },
    /// Any other response (403 `HTTPS_REQUIRED`, 429, 5xx in problem form, or a body that is
    /// neither), printed as any API failure.
    Other(ApiResponse),
}

/// The client of `/api/v1`: base URL, 30 s timeout, no redirects. Credentials are given per
/// request ([`Bearer`]).
pub struct ApiClient {
    http: Client,
    base: Url,
}

impl ApiClient {
    /// Builds the client for the effective server URL.
    ///
    /// Errors, in this order: no server URL (exit 8, `SERVER_URL_MISSING`); a server URL that
    /// does not parse (exit 2, `USAGE`) or is outside the policy (exit 2, `INSECURE_URL`).
    pub fn new(server_url: Option<&str>) -> Result<Self, CliError> {
        let raw = server_url.ok_or_else(|| {
            CliError::new(
                ErrorCode::ServerUrlMissing,
                "no server URL configured; run planner config set-server or set \
                 PLANNER_SERVER_URL",
            )
        })?;
        let base = check_server_url(raw)?;
        let builder = Client::builder()
            .timeout(TIMEOUT)
            // A redirect is never part of `/api/v1`; following one could carry the token to
            // another origin or downgrade it to plain http.
            .redirect(Policy::none())
            .user_agent(concat!("planner-cli/", env!("CARGO_PKG_VERSION")));
        #[cfg(target_os = "macos")]
        let builder = trust_environment_roots(builder)?;
        let http = builder.build().map_err(|e| client_build_error(&e))?;
        Ok(Self { http, base })
    }

    /// `<server URL>/<segments…>`: a WEBSITE address, for the login URLs.
    #[must_use]
    pub fn site_url(&self, segments: &[&str]) -> Url {
        let mut url = self.base.clone();
        if let Ok(mut path) = url.path_segments_mut() {
            path.pop_if_empty().extend(segments);
        }
        url
    }

    /// Sends `request` with `bearer` and reads the whole response.
    ///
    /// Errors: a credential that is not a valid header value (exit 8, `CONFIG_UNREADABLE`);
    /// connection failure, timeout or a broken response (exit 7, `NETWORK`).
    pub fn send(&self, request: &ApiRequest, bearer: Bearer<'_>) -> Result<ApiResponse, CliError> {
        let response = self.execute(request, bearer)?;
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
        bearer: Bearer<'_>,
        dest: &Path,
    ) -> Result<Option<ApiResponse>, CliError> {
        let mut response = self.execute(request, bearer)?;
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

    /// `POST /api/v1/oauth/token` with the form `pairs` and `X-Device-Id: device_id`, no
    /// bearer credential (web-api.md, Token endpoint).
    ///
    /// Errors: connection failure, timeout or a broken response (exit 7, `NETWORK`).
    pub fn token(
        &self,
        device_id: &DeviceId,
        pairs: &[(&str, &str)],
    ) -> Result<TokenReply, CliError> {
        let request = ApiRequest::post(&["oauth", "token"]);
        let builder = self
            .http
            .post(self.url(&request))
            .header(
                CONTENT_TYPE,
                HeaderValue::from_static("application/x-www-form-urlencoded"),
            )
            .body(form_body(pairs));
        let response = with_device(builder, device_id).send().map_err(network)?;
        let status = response.status().as_u16();
        let body = response.bytes().map_err(network)?.to_vec();
        if status == 200
            && let Ok(grant) = serde_json::from_slice::<TokenGrant>(&body)
        {
            return Ok(TokenReply::Granted(grant));
        }
        if (400..500).contains(&status)
            && let Ok(error) = serde_json::from_slice::<TokenError>(&body)
        {
            return Ok(TokenReply::Refused { status, error });
        }
        Ok(TokenReply::Other(ApiResponse { status, body }))
    }

    fn execute(&self, request: &ApiRequest, bearer: Bearer<'_>) -> Result<Response, CliError> {
        let mut builder = self.http.request(request.method.clone(), self.url(request));
        if let Some(body) = &request.body {
            builder = builder.json(body);
        }
        builder = builder.header(AUTHORIZATION, bearer_value(bearer.token)?);
        with_device(builder, bearer.device_id)
            .send()
            .map_err(network)
    }

    /// `<server URL>/api/v1/<segments…>?<query>`, every segment percent-encoded.
    fn url(&self, request: &ApiRequest) -> Url {
        request_url(&self.base, request)
    }
}

/// `<base>/api/v1/<segments…>?<query>`: every segment percent-encoded, the query pairs in the
/// order they were added, a repeated name once per value (`kind=task&kind=defect`, web-api.md
/// W10).
pub fn request_url(base: &Url, request: &ApiRequest) -> Url {
    let mut url = base.clone();
    if let Ok(mut path) = url.path_segments_mut() {
        path.pop_if_empty().extend(API_PREFIX);
    }
    for segment in &request.segments {
        match segment {
            Segment::Plain(text) => {
                if let Ok(mut path) = url.path_segments_mut() {
                    path.push(text);
                }
            }
            // `set_path` keeps `%XX` as it is and the text holds only unreserved bytes and
            // `%XX`, so the encoding is exactly the strict one.
            Segment::Strict(text) => {
                let path = format!("{}/{}", url.path(), strict_encode(text));
                url.set_path(&path);
            }
        }
    }
    if !request.query.is_empty() {
        url.query_pairs_mut()
            .extend_pairs(request.query.iter().map(|(k, v)| (*k, v.as_str())));
    }
    url
}

/// `text` with every byte outside the RFC 3986 unreserved set (`A–Z a–z 0–9 - . _ ~`)
/// percent-encoded, upper-case hex digits (RFC 3986 §2.1, §2.3).
fn strict_encode(text: &str) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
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

/// `Authorization: Bearer <token>`, marked sensitive.
fn bearer_value(token: &Secret) -> Result<HeaderValue, CliError> {
    let mut bearer =
        HeaderValue::from_str(&format!("Bearer {}", token.expose())).map_err(|_| {
            CliError::new(
                ErrorCode::ConfigUnreadable,
                "the token contains characters not allowed in an HTTP header",
            )
        })?;
    bearer.set_sensitive(true);
    Ok(bearer)
}

/// Adds `X-Device-Id`. A `DeviceId` is 24 ASCII alphanumerics, always a valid header value.
fn with_device(builder: RequestBuilder, device_id: &DeviceId) -> RequestBuilder {
    match HeaderValue::from_str(device_id.as_str()) {
        Ok(device) => builder.header(X_DEVICE_ID, device),
        Err(_) => builder,
    }
}

/// `application/x-www-form-urlencoded` body of `pairs` [WHATWG URL, urlencoded serializer],
/// through the `url` crate reqwest already uses (the reqwest `form` feature is not enabled,
/// C8).
fn form_body(pairs: &[(&str, &str)]) -> String {
    let mut url = Url::parse("form:").unwrap_or_else(|_| unreachable!("a valid URL"));
    url.query_pairs_mut().extend_pairs(pairs.iter().copied());
    url.query().unwrap_or_default().to_owned()
}

/// The `detail` of a server certificate the CLI cannot verify (cli.md, Server certificate
/// failures; C22, FR-CLI-021).
pub const CERTIFICATE_DETAIL: &str = "The server certificate could not be verified; to trust a \
     certificate issued by a private certificate authority, see Private CA in planner --help.";

fn network(e: reqwest::Error) -> CliError {
    let e = e.without_url();
    if is_certificate_failure(&e) {
        return CliError::new(ErrorCode::Network, CERTIFICATE_DETAIL);
    }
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

/// Whether a `rustls::Error::InvalidCertificate` is anywhere in the source chain of `e`
/// (cli.md, Server certificate failures). A type check, not the text: the text of an error is
/// no contract of the TLS crate.
fn is_certificate_failure(e: &(dyn std::error::Error + 'static)) -> bool {
    has_rustls_error(e, |error| {
        matches!(error, rustls::Error::InvalidCertificate(_))
    })
}

/// Whether a `rustls::Error` satisfying `test` is anywhere in the source chain of `e`: at each
/// error a `downcast_ref`, and for an `io::Error` also its wrapped error (`get_ref`), because
/// `io::Error::source()` returns the source of the wrapped error, not the wrapped error
/// itself.
fn has_rustls_error(
    e: &(dyn std::error::Error + 'static),
    test: fn(&rustls::Error) -> bool,
) -> bool {
    let mut current = Some(e);
    while let Some(error) = current {
        if error.downcast_ref::<rustls::Error>().is_some_and(test) {
            return true;
        }
        if let Some(wrapped) = error
            .downcast_ref::<std::io::Error>()
            .and_then(std::io::Error::get_ref)
            && has_rustls_error(wrapped, test)
        {
            return true;
        }
        current = error.source();
    }
    false
}

/// `builder` with the server certificate roots of `SSL_CERT_FILE` and `SSL_CERT_DIR` and no
/// other, when either is set; unchanged, so with the system trust, when neither is (cli.md,
/// Server certificate).
///
/// On Linux `rustls-platform-verifier` does this itself. On macOS it asks the Security framework,
/// which reads neither variable, so the same steps are taken here: `rustls-native-certs` reads
/// the variables and the files, certificates `rustls` cannot use as a root are skipped, and the
/// rest are the whole trust store of rustls's `WebPKI` verifier, which checks chain, validity,
/// purpose and host name as on Linux.
///
/// Errors: no root loaded (exit 8, `IO_ERROR`, [`certificate_roots_detail`]).
#[cfg(target_os = "macos")]
fn trust_environment_roots(
    builder: reqwest::blocking::ClientBuilder,
) -> Result<reqwest::blocking::ClientBuilder, CliError> {
    let (file, dirs) = (
        std::env::var_os("SSL_CERT_FILE"),
        std::env::var_os("SSL_CERT_DIR"),
    );
    // `load_native_certs` reads the system store unless a file or a non-empty directory path is
    // named; the system store is the platform verifier's.
    let names_a_dir = dirs
        .as_deref()
        .is_some_and(|dirs| std::env::split_paths(dirs).any(|dir| !dir.as_os_str().is_empty()));
    if file.is_none() && !names_a_dir {
        return Ok(builder);
    }
    let roots: Vec<reqwest::Certificate> = rustls_native_certs::load_native_certs()
        .certs
        .into_iter()
        .filter(|root| rustls::RootCertStore::empty().add(root.clone()).is_ok())
        .filter_map(|root| reqwest::Certificate::from_der(&root).ok())
        .collect();
    if roots.is_empty()
        && let Some(detail) = certificate_roots_detail(file.as_deref(), dirs.as_deref())
    {
        return Err(CliError::new(ErrorCode::IoError, detail));
    }
    Ok(builder.tls_certs_only(roots))
}

/// The failure of building the HTTP client (`IO_ERROR`, exit 8). With `SSL_CERT_FILE` or
/// `SSL_CERT_DIR` set, the server certificate roots come only from them (cli.md, Configuration
/// and credentials, Server certificate): when none loads, on Linux `rustls-platform-verifier` 0.7.1
/// fails the build with a `rustls::Error` ("No CA certificates were loaded from the system"),
/// and the `detail` names the variable, its path and what is wrong with it
/// ([`certificate_roots_detail`]).
fn client_build_error(e: &reqwest::Error) -> CliError {
    if has_rustls_error(e, |_| true)
        && let Some(detail) = certificate_roots_detail(
            std::env::var_os("SSL_CERT_FILE").as_deref(),
            std::env::var_os("SSL_CERT_DIR").as_deref(),
        )
    {
        return CliError::new(ErrorCode::IoError, detail);
    }
    CliError::new(
        ErrorCode::IoError,
        format!("cannot initialise the HTTP client: {}", chain(e)),
    )
}

/// The start of a PEM certificate, the only form `rustls-native-certs` 0.8.5 loads.
const PEM_CERTIFICATE: &[u8] = b"-----BEGIN CERTIFICATE-----";

/// Why no server certificate root could be loaded from `file` (`SSL_CERT_FILE`) and `dirs`
/// (`SSL_CERT_DIR`, paths separated as in `PATH`), or `None` when neither is set: each path
/// that cannot be read or holds no PEM certificate, then that the system store is not used
/// while either is set and where the help says how to set them (Private CA).
fn certificate_roots_detail(file: Option<&OsStr>, dirs: Option<&OsStr>) -> Option<String> {
    if file.is_none() && dirs.is_none() {
        return None;
    }
    let holds_pem = |bytes: &[u8]| {
        bytes
            .windows(PEM_CERTIFICATE.len())
            .any(|w| w == PEM_CERTIFICATE)
    };
    let mut problems: Vec<String> = Vec::new();
    if let Some(file) = file {
        let path = Path::new(file);
        match fs::read(path) {
            Err(e) => problems.push(format!(
                "SSL_CERT_FILE is set to '{}', which cannot be read ({e})",
                path.display()
            )),
            Ok(bytes) if !holds_pem(&bytes) => problems.push(format!(
                "SSL_CERT_FILE is set to '{}', which contains no PEM certificate (no \
                 -----BEGIN CERTIFICATE----- block)",
                path.display()
            )),
            Ok(_) => {}
        }
    }
    for dir in dirs
        .map(std::env::split_paths)
        .into_iter()
        .flatten()
        .filter(|d| !d.as_os_str().is_empty())
    {
        match fs::read_dir(&dir) {
            Err(e) => problems.push(format!(
                "SSL_CERT_DIR names '{}', which cannot be read ({e})",
                dir.display()
            )),
            Ok(entries) => {
                let any_pem = entries
                    .flatten()
                    .any(|entry| fs::read(entry.path()).is_ok_and(|bytes| holds_pem(&bytes)));
                if !any_pem {
                    problems.push(format!(
                        "SSL_CERT_DIR names '{}', which holds no file with a PEM certificate",
                        dir.display()
                    ));
                }
            }
        }
    }
    if problems.is_empty() {
        problems.push(
            "no certificate in SSL_CERT_FILE or SSL_CERT_DIR could be loaded (each PEM \
             certificate there is invalid)"
                .to_owned(),
        );
    }
    Some(format!(
        "No server certificate root could be loaded: {}; while SSL_CERT_FILE or SSL_CERT_DIR is \
         set, the system certificate store is not used; see Private CA in planner --help.",
        problems.join("; ")
    ))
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

    /// A fresh scratch directory of this test process.
    fn scratch(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("planner-cli-client-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("scratch dir");
        dir
    }

    /// cli.md, Server certificate: with `SSL_CERT_FILE` or `SSL_CERT_DIR` set and no root loaded,
    /// the detail names the variable, the path, what is wrong and the Private CA help.
    #[test]
    fn certificate_roots_detail_names_the_variable_and_the_path() {
        assert_eq!(certificate_roots_detail(None, None), None);
        let dir = scratch("roots");
        let missing = dir.join("missing.pem");
        let detail = certificate_roots_detail(Some(missing.as_os_str()), None).expect("detail");
        assert!(
            detail.starts_with(&format!(
                "No server certificate root could be loaded: SSL_CERT_FILE is set to '{}', \
                 which cannot be read (",
                missing.display()
            )),
            "{detail}"
        );
        assert!(
            detail.ends_with(
                "; while SSL_CERT_FILE or SSL_CERT_DIR is set, the system certificate store \
                 is not used; see Private CA in planner --help."
            ),
            "{detail}"
        );
        let junk = dir.join("junk.pem");
        fs::write(&junk, "not a certificate\n").expect("write");
        let detail = certificate_roots_detail(Some(junk.as_os_str()), None).expect("detail");
        assert!(
            detail.contains(&format!(
                "SSL_CERT_FILE is set to '{}', which contains no PEM certificate",
                junk.display()
            )),
            "{detail}"
        );
        let empty = dir.join("empty");
        fs::create_dir_all(&empty).expect("dir");
        let dirs = std::env::join_paths([&empty, &dir.join("nodir")]).expect("join");
        let detail = certificate_roots_detail(None, Some(&dirs)).expect("detail");
        assert!(
            detail.contains(&format!(
                "SSL_CERT_DIR names '{}', which holds no file with a PEM certificate",
                empty.display()
            )) && detail.contains(&format!(
                "SSL_CERT_DIR names '{}', which cannot be read (",
                dir.join("nodir").display()
            )),
            "{detail}"
        );
        // A PEM block that rustls cannot use: the generic sentence, still naming both.
        let pem = dir.join("bad.pem");
        fs::write(
            &pem,
            "-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----\n",
        )
        .expect("write");
        let detail = certificate_roots_detail(Some(pem.as_os_str()), None).expect("detail");
        assert!(
            detail.contains("each PEM certificate there is invalid"),
            "{detail}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    /// cli.md, User arguments (C18): an `email` segment is percent-encoded outside the RFC 3986
    /// unreserved set, `/`, `+`, `@` and non-ASCII included; plain segments keep their rules.
    #[test]
    fn strict_segments_encode_every_byte_outside_the_unreserved_set() {
        let base = Url::parse("https://planner.test/base/").expect("base");
        let request =
            ApiRequest::delete(&["projects", "p 1", "members"]).strict_segment("A.b_c~d-e+f/g@é x");
        assert_eq!(
            request_url(&base, &request).as_str(),
            "https://planner.test/base/api/v1/projects/p%201/members/A.b_c~d-e%2Bf%2Fg%40%C3%A9%20x"
        );
        let request = ApiRequest::patch(&["projects", "p", "members"]).strict_segment("7");
        assert_eq!(
            request_url(&base, &request).path(),
            "/base/api/v1/projects/p/members/7"
        );
        assert_eq!(strict_encode("100%"), "100%25");
    }

    /// An error that wraps another, as `hyper` and `reqwest` wrap the I/O error of the TLS
    /// handshake.
    #[derive(Debug)]
    struct Wrapper(Box<dyn std::error::Error + Send + Sync>);

    impl std::fmt::Display for Wrapper {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("client error (Connect)")
        }
    }

    impl std::error::Error for Wrapper {
        fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
            Some(&*self.0)
        }
    }

    /// FR-CLI-021, cli.md Server certificate failures: `InvalidCertificate` is found by type
    /// through an `io::Error` (whose `source()` skips the wrapped error) at any depth; every
    /// other TLS or I/O error is an ordinary network failure.
    #[test]
    fn fr_cli_021_certificate_failure_is_found_through_the_chain() {
        use rustls::CertificateError;
        let tls = |e: rustls::Error| std::io::Error::new(std::io::ErrorKind::InvalidData, e);
        let unknown_issuer = || {
            Wrapper(Box::new(Wrapper(Box::new(tls(
                rustls::Error::InvalidCertificate(CertificateError::UnknownIssuer),
            )))))
        };
        assert!(
            std::error::Error::source(&tls(rustls::Error::InvalidCertificate(
                CertificateError::Expired
            )))
            .is_none(),
            "io::Error::source() skips the wrapped error, so get_ref is needed"
        );
        assert!(is_certificate_failure(&unknown_issuer()));
        assert!(is_certificate_failure(&tls(
            rustls::Error::InvalidCertificate(CertificateError::NotValidForName)
        )));
        assert!(is_certificate_failure(&rustls::Error::InvalidCertificate(
            CertificateError::BadSignature
        )));
        for other in [
            Wrapper(Box::new(tls(rustls::Error::DecryptError))),
            Wrapper(Box::new(std::io::Error::from(
                std::io::ErrorKind::ConnectionRefused,
            ))),
            Wrapper(Box::new(std::io::Error::other("certificate verify failed"))),
        ] {
            assert!(!is_certificate_failure(&other), "{other:?}");
        }
        assert!(CERTIFICATE_DETAIL.contains("could not be verified"));
        assert!(CERTIFICATE_DETAIL.contains("Private CA in planner --help"));
    }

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

    /// cli.md, Local validation: a value that would move the request to another resource is
    /// refused; any other is encoded.
    #[test]
    fn a_segment_that_is_no_address_is_refused() {
        for segment in ["", ".", ".."] {
            let request = ApiRequest::get(&["projects", "p1", "workitems", segment]);
            let error = request.check_address().expect_err(segment);
            assert_eq!(error.exit(), crate::exit::Exit::Usage, "{segment:?}");
            let request = ApiRequest::delete(&["projects"]).strict_segment(segment);
            assert!(request.check_address().is_err(), "{segment:?}");
        }
        for segment in ["5", "...", "a/b", " ", "%2e"] {
            let request = ApiRequest::get(&["projects", "p1", "workitems", segment]);
            assert!(request.check_address().is_ok(), "{segment:?}");
        }
    }

    #[test]
    fn request_urls_are_under_api_v1_with_encoded_segments() {
        let request = ApiRequest::get(&["projects", "a b/c", "workitems"])
            .query("limit", 50)
            .query_opt("offset", None::<u32>)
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
    fn bearer_value_is_marked_sensitive() {
        let token = Secret::new("plnr_dW5pdC1oZWFkZXJzLXRva2Vu".to_owned());
        let bearer = bearer_value(&token).expect("valid header");
        assert!(bearer.is_sensitive());
        assert_eq!(bearer, "Bearer plnr_dW5pdC1oZWFkZXJzLXRva2Vu");
    }

    #[test]
    fn a_token_that_is_not_a_header_value_is_refused_without_echo() {
        let token = Secret::new("plnr_bad\ntoken-value".to_owned());
        let err = bearer_value(&token).expect_err("newline refused");
        assert_eq!(err.code(), ErrorCode::ConfigUnreadable);
        assert!(!err.detail().contains("token-value"), "{}", err.detail());
    }

    #[test]
    fn form_body_is_urlencoded() {
        assert_eq!(
            form_body(&[
                ("grant_type", "authorization_code"),
                ("redirect_uri", "http://127.0.0.1:4711/callback"),
                ("x", "a b&c=d#e+"),
            ]),
            "grant_type=authorization_code&redirect_uri=http%3A%2F%2F127.0.0.1%3A4711%2Fcallback\
             &x=a+b%26c%3Dd%23e%2B"
        );
    }

    #[test]
    fn site_urls_keep_the_base_path() {
        assert_eq!(
            client("https://p.example.org")
                .site_url(&["oauth", "code"])
                .as_str(),
            "https://p.example.org/oauth/code"
        );
        assert_eq!(
            client("https://p.example.org/base/")
                .site_url(&["oauth", "authorize"])
                .as_str(),
            "https://p.example.org/base/oauth/authorize"
        );
    }

    #[test]
    fn token_bodies_parse() {
        let grant: TokenGrant = serde_json::from_str(
            r#"{"access_token":"plnr_at_x","token_type":"Bearer","expires_in":28800,
                "refresh_token":"plnr_rt_y","token_kind":"login",
                "access_expiresdt":"2026-12-04T18:00:00Z","expiresdt":"2027-01-03T10:00:00Z",
                "device_id":"AbCdEfGhIjKlMnOpQrStUv12","extra":1}"#,
        )
        .expect("grant");
        assert_eq!(grant.access_token.expose(), "plnr_at_x");
        assert_eq!(
            grant.refresh_token.as_ref().map(Secret::expose),
            Some("plnr_rt_y")
        );
        assert_eq!(
            grant.access_expires(0).as_deref(),
            Some("2026-12-04T18:00:00Z")
        );
        let setup: TokenGrant = serde_json::from_str(
            r#"{"access_token":"plnr_st_z","token_type":"Bearer","expires_in":60}"#,
        )
        .expect("grant");
        assert!(setup.refresh_token.is_none());
        assert_eq!(
            setup.access_expires(0).as_deref(),
            Some("1970-01-01T00:01:00Z")
        );
        let error: TokenError = serde_json::from_str(
            r#"{"error":"invalid_grant","error_description":"expired","code":"REFRESH_EXPIRED",
                "requirement":"FR-AUTH-026","request_id":"r1"}"#,
        )
        .expect("error");
        assert_eq!(error.reason(), "REFRESH_EXPIRED");
    }
}
