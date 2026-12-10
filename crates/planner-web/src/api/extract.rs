//! The extractors and response helpers of the `/api/v1` handlers (P6; web-api.md Errors,
//! Status mapping).
//!
//! * [`Api`] gives a handler the services (LA15), the `Caller` that [`super::auth::token_auth`]
//!   stored and the P7 request id of its problem details.
//! * [`ApiPath`], [`ApiQuery`] and [`ApiJson`] parse the transport format into the
//!   `planner-api-types` types (P6, LA10): a path parameter, query string or body that does not
//!   parse, or carries an unknown member, is refused with 400 `INVALID_REQUEST` without calling
//!   a service; the parser's message is the problem `detail`. A body over the route's limit
//!   (P5) stays 413 `PAYLOAD_TOO_LARGE`.

use std::sync::Arc;

use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::extract::{FromRequest, FromRequestParts, Path, Query, Request};
use axum::http::StatusCode;
use axum::http::request::Parts;
use axum::response::{IntoResponse, Response};
use planner_api_types::pagination::PageQuery;
use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{FilterInput, PageInput};
use planner_business_contracts::error::BusinessError;
use planner_business_contracts::services::registry::IServices;

use super::auth::ApiCaller;
use crate::error::{ApiError, PresentationCode, PresentationRefusal, request_id_in};
use crate::http::p7_request_id::RequestId;

/// The result of an `/api/v1` handler.
pub type ApiResult<T> = Result<T, ApiError>;

/// The services, the authenticated `Caller` and the request id of an `/api/v1` request.
pub struct Api<S> {
    /// The services (LA15).
    pub services: Arc<S>,
    /// The caller returned by `IAuthenticationService::authenticate_token`.
    pub caller: Caller,
    /// The P7 request id.
    pub request_id: RequestId,
}

impl<S> Api<S> {
    /// Maps a refusal of the business layer to its problem details (LA13).
    pub fn refused(&self) -> impl FnOnce(BusinessError) -> ApiError + use<S> {
        let request_id = self.request_id.clone();
        move |error| ApiError::business(error, request_id)
    }

    /// A 400 `INVALID_REQUEST` with `detail` (P6).
    #[must_use]
    pub fn invalid(&self, detail: &'static str) -> ApiError {
        ApiError::presentation(
            PresentationRefusal::new(PresentationCode::InvalidRequest).with_detail(detail),
            self.request_id.clone(),
        )
    }

    /// The page parameters as the service's [`PageInput`]: `after` must fit the list's id
    /// type, otherwise it does not parse (400 `INVALID_REQUEST`); `limit` and `order` are passed
    /// as they are, their bounds being business validation (web-api.md W3, Pagination).
    pub fn page_input<K: PageKey>(&self, query: PageQuery) -> ApiResult<PageInput<K>> {
        Ok(PageInput {
            after: self.after(query.after)?,
            limit: query.limit,
            order: query.order,
        })
    }

    /// An `after` id as the list's id type (see [`Api::page_input`]).
    pub fn after<K: PageKey>(&self, after: Option<u32>) -> ApiResult<Option<K>> {
        after
            .map(|value| {
                K::from_query(value)
                    .ok_or_else(|| self.invalid("The parameter `after` is out of range."))
            })
            .transpose()
    }
}

impl<S: IServices> FromRequestParts<Arc<S>> for Api<S> {
    type Rejection = Response;

    /// The `Caller` must have been stored by the token authentication; its absence is a
    /// wiring defect (500).
    async fn from_request_parts(parts: &mut Parts, state: &Arc<S>) -> Result<Self, Response> {
        let ApiCaller(caller) = ApiCaller::from_request_parts(parts, state).await?;
        Ok(Self {
            services: Arc::clone(state),
            caller,
            request_id: request_id_in(&parts.extensions),
        })
    }
}

/// The key type of a keyset list, parsed from the `after` parameter (a `u32` on the wire).
pub trait PageKey: Sized {
    /// The id, or `None` when it does not fit the type.
    fn from_query(value: u32) -> Option<Self>;
}

impl PageKey for u32 {
    fn from_query(value: u32) -> Option<Self> {
        Some(value)
    }
}

impl PageKey for u16 {
    fn from_query(value: u32) -> Option<Self> {
        Self::try_from(value).ok()
    }
}

/// A 400 `INVALID_REQUEST` (P6) whose `detail` is the parser's message.
fn invalid_request(detail: String, extensions: &axum::http::Extensions) -> Response {
    ApiError::presentation(
        PresentationRefusal::new(PresentationCode::InvalidRequest).with_detail(detail),
        request_id_in(extensions),
    )
    .into_response()
}

/// The path parameters, parsed with `T` (P6).
pub struct ApiPath<T>(pub T);

impl<T, St> FromRequestParts<St> for ApiPath<T>
where
    Path<T>: FromRequestParts<St, Rejection = PathRejection>,
    St: Send + Sync,
{
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &St) -> Result<Self, Response> {
        match Path::<T>::from_request_parts(parts, state).await {
            Ok(Path(value)) => Ok(Self(value)),
            Err(PathRejection::FailedToDeserializePathParams(error)) => {
                Err(invalid_request(error.body_text(), &parts.extensions))
            }
            Err(rejection) => {
                tracing::error!(%rejection, "path parameters missing from an /api/v1 route");
                Err(StatusCode::INTERNAL_SERVER_ERROR.into_response())
            }
        }
    }
}

/// The query string, parsed with `T`, which denies unknown parameters (P6).
pub struct ApiQuery<T>(pub T);

impl<T, St> FromRequestParts<St> for ApiQuery<T>
where
    Query<T>: FromRequestParts<St, Rejection = QueryRejection>,
    St: Send + Sync,
{
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &St) -> Result<Self, Response> {
        Query::<T>::from_request_parts(parts, state)
            .await
            .map(|Query(value)| Self(value))
            .map_err(|rejection| invalid_request(rejection.body_text(), &parts.extensions))
    }
}

/// The query string of a filtered read (web-api.md W21, Work Item filter): the filter pairs,
/// decoded, in request order, passed to the business layer as they are (LA10), and the page
/// parameters `after`, `limit` and `order`. A repeated page parameter, or an `after` or
/// `limit` that is not an unsigned 32-bit integer, is 400 `INVALID_REQUEST` (P6).
pub struct ApiFilterQuery {
    /// Every pair other than `after`, `limit` and `order`.
    pub filter: FilterInput,
    /// `after`.
    pub after: Option<u32>,
    /// `limit`.
    pub limit: Option<u32>,
    /// `order`, as given.
    pub order: Option<String>,
}

impl ApiFilterQuery {
    /// The filter and page parameters of the decoded `pairs`; the `detail` of the refusal
    /// otherwise.
    fn of(pairs: Vec<(String, String)>) -> Result<Self, String> {
        let (filter, page) = crate::filter::split(pairs)
            .map_err(|key| format!("The parameter `{key}` is given more than once."))?;
        let number = |name: &str, value: Option<String>| {
            value
                .map(|v| {
                    v.parse::<u32>()
                        .map_err(|_| format!("The parameter `{name}` is not an unsigned integer."))
                })
                .transpose()
        };
        Ok(Self {
            after: number("after", page.after)?,
            limit: number("limit", page.limit)?,
            order: page.order,
            filter,
        })
    }
}

impl<St: Send + Sync> FromRequestParts<St> for ApiFilterQuery {
    type Rejection = Response;

    /// The pairs are collected by `axum_extra::extract::Query` (`serde_html_form`), percent-
    /// decoded, in request order [S154] (web-api.md Work Item filter, Keys).
    async fn from_request_parts(parts: &mut Parts, state: &St) -> Result<Self, Response> {
        let axum_extra::extract::Query(pairs) =
            axum_extra::extract::Query::<Vec<(String, String)>>::from_request_parts(parts, state)
                .await
                .map_err(|rejection| invalid_request(rejection.body_text(), &parts.extensions))?;
        Self::of(pairs).map_err(|detail| invalid_request(detail, &parts.extensions))
    }
}

/// The JSON body, parsed with `T`, which denies unknown members (P6).
pub struct ApiJson<T>(pub T);

impl<T, St> FromRequest<St> for ApiJson<T>
where
    Json<T>: FromRequest<St, Rejection = JsonRejection>,
    St: Send + Sync,
{
    type Rejection = Response;

    async fn from_request(request: Request, state: &St) -> Result<Self, Response> {
        let request_id = request_id_in(request.extensions());
        match Json::<T>::from_request(request, state).await {
            Ok(Json(value)) => Ok(Self(value)),
            Err(rejection) if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE => Err(
                ApiError::presentation(PresentationCode::PayloadTooLarge, request_id)
                    .into_response(),
            ),
            Err(rejection) => Err(ApiError::presentation(
                PresentationRefusal::new(PresentationCode::InvalidRequest)
                    .with_detail(rejection.body_text()),
                request_id,
            )
            .into_response()),
        }
    }
}

/// The success of a write whose operation returns nothing: 204, no body.
pub const NO_CONTENT: StatusCode = StatusCode::NO_CONTENT;

/// The success of a creating `POST`: 201 with the JSON body of the new resource and a
/// `Location` header holding its `/api/v1` path (web-api.md W8).
pub struct Created<T> {
    location: String,
    body: T,
}

impl<T> Created<T> {
    /// The new resource `body`, found at the path `/api/v1{path}`.
    #[must_use]
    pub fn at(path: std::fmt::Arguments<'_>, body: T) -> Self {
        Self {
            location: format!("{}{path}", super::PREFIX),
            body,
        }
    }
}

impl<T> IntoResponse for Created<T>
where
    Json<T>: IntoResponse,
{
    fn into_response(self) -> Response {
        let Ok(location) = axum::http::HeaderValue::try_from(self.location) else {
            tracing::error!("the Location of a created resource is not a valid header value");
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        };
        (
            StatusCode::CREATED,
            [(axum::http::header::LOCATION, location)],
            Json(self.body),
        )
            .into_response()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::Router;
    use axum::body::Body;
    use axum::extract::DefaultBodyLimit;
    use axum::http::header;
    use axum::routing::{get, post};
    use planner_api_types::dto::ColumnOrderRequest;
    use tower::ServiceExt as _;

    #[test]
    fn created_is_201_with_the_location() {
        let response = Created::at(format_args!("/projects/{}/tags/{}", "demo", 7), vec![1_u8])
            .into_response();
        assert_eq!(response.status(), StatusCode::CREATED);
        assert_eq!(
            response.headers()[header::LOCATION],
            "/api/v1/projects/demo/tags/7"
        );
        let body = futures_ready(axum::body::to_bytes(response.into_body(), 64)).unwrap();
        assert_eq!(&body[..], b"[1]");
    }

    #[test]
    fn page_keys_fit_their_id_type() {
        assert_eq!(<u16 as PageKey>::from_query(65_535), Some(65_535));
        assert_eq!(<u16 as PageKey>::from_query(65_536), None);
        assert_eq!(<u32 as PageKey>::from_query(u32::MAX), Some(u32::MAX));
    }

    fn app() -> Router {
        Router::new()
            .route(
                "/q",
                get(|ApiQuery(q): ApiQuery<PageQuery>| async move { format!("{:?}", q.limit) }),
            )
            .route(
                "/wide/{id}",
                get(|ApiPath(id): ApiPath<u32>| async move { id.to_string() }),
            )
            .route(
                "/narrow/{p}/{id}",
                get(|ApiPath((p, id)): ApiPath<(String, u16)>| async move { format!("{p}{id}") }),
            )
            .route(
                "/json",
                post(|ApiJson(body): ApiJson<ColumnOrderRequest>| async move {
                    format!("{:?}", body.wiids)
                }),
            )
            .layer(DefaultBodyLimit::max(32))
    }

    /// The status, `Content-Type` and body of `request` sent to [`app`].
    fn send(request: Request) -> (StatusCode, String, String) {
        let mut request = request;
        request.extensions_mut().insert(RequestId::generate());
        let response = futures_ready(app().oneshot(request)).unwrap();
        let status = response.status();
        let content_type = response
            .headers()
            .get(header::CONTENT_TYPE)
            .map_or_else(String::new, |value| value.to_str().unwrap().to_owned());
        let body = futures_ready(axum::body::to_bytes(response.into_body(), 4096)).unwrap();
        (
            status,
            content_type,
            String::from_utf8(body.to_vec()).unwrap(),
        )
    }

    fn get_uri(uri: &str) -> (StatusCode, String, String) {
        send(Request::get(uri).body(Body::empty()).unwrap())
    }

    fn post_json(body: &'static str, json: bool) -> (StatusCode, String, String) {
        let mut request = Request::post("/json");
        if json {
            request = request.header(header::CONTENT_TYPE, "application/json");
        }
        send(request.body(Body::from(body)).unwrap())
    }

    fn assert_refused(
        (status, content_type, body): (StatusCode, String, String),
        expected: StatusCode,
        code: &str,
    ) {
        assert_eq!(status, expected, "{body}");
        assert_eq!(content_type, crate::error::PROBLEM_JSON);
        assert!(body.contains(&format!(r#""code":"{code}""#)), "{body}");
    }

    #[test]
    fn query_parameters_parse_as_integers_and_deny_unknown_names() {
        assert_eq!(
            get_uri("/q?limit=500").2,
            "Some(500)",
            "the bound is business"
        );
        assert_eq!(get_uri("/q").2, "None");
        for uri in ["/q?limit=x", "/q?limit=-1", "/q?after=1.5", "/q?bogus=1"] {
            assert_refused(get_uri(uri), StatusCode::BAD_REQUEST, "INVALID_REQUEST");
        }
    }

    #[test]
    fn path_parameters_parse_into_the_id_width() {
        assert_eq!(get_uri("/wide/4000000000").2, "4000000000");
        assert_eq!(get_uri("/narrow/alpha/65535").2, "alpha65535");
        for uri in ["/wide/x", "/wide/-1", "/narrow/alpha/65536"] {
            assert_refused(get_uri(uri), StatusCode::BAD_REQUEST, "INVALID_REQUEST");
        }
    }

    #[test]
    fn json_bodies_are_refused_when_malformed_unknown_or_too_large() {
        assert_eq!(post_json(r#"{"wiids":[3,1]}"#, true).2, "[3, 1]");
        for (body, json) in [
            (r#"{"wiids":[3,1]}"#, false),
            (r#"{"wiids":[3,1],"x":0}"#, true),
            (r#"{"wiids":"3"}"#, true),
            ("{", true),
        ] {
            assert_refused(
                post_json(body, json),
                StatusCode::BAD_REQUEST,
                "INVALID_REQUEST",
            );
        }
        assert_refused(
            post_json(r#"{"wiids":[1,2,3,4,5,6,7,8,9,10,11,12]}"#, true),
            StatusCode::PAYLOAD_TOO_LARGE,
            "PAYLOAD_TOO_LARGE",
        );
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
