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
//! * [`Api`] refuses in the same way a query string on a route that takes none ([`QUERY_ROUTES`]).

use std::sync::Arc;

use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::extract::{FromRequest, FromRequestParts, Path, Query, Request};
use axum::http::StatusCode;
use axum::http::request::Parts;
use axum::response::{IntoResponse, Response};
use planner_api_types::pagination::PageQuery;
use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{FilterInput, PageInput, PlanningListInput};
use planner_business_contracts::error::BusinessError;
use planner_business_contracts::services::projects::IProjectService;
use planner_business_contracts::services::registry::IServices;

use super::auth::ApiCaller;
use crate::error::{ApiError, PresentationCode, PresentationRefusal, request_id_in};
use crate::filter::{self, API_LIST_KEYS, PageParams};
use crate::http::p6_request_parsing::no_parameter;
use crate::http::p7_request_id::RequestId;

/// The routes, by method and template, that take a query string, read with [`ApiQuery`] or
/// [`ApiFilterQuery`].
pub const QUERY_ROUTES: &[(&str, &str)] = &[
    ("GET", "/api/v1/projects"),
    ("GET", "/api/v1/projects/{p}/members"),
    ("GET", "/api/v1/projects/{p}/user-search"),
    ("GET", "/api/v1/projects/{p}/workitems"),
    ("GET", "/api/v1/projects/{p}/workitems/{id}/comments"),
    ("GET", "/api/v1/projects/{p}/tags"),
    ("GET", "/api/v1/projects/{p}/sprints"),
    ("GET", "/api/v1/projects/{p}/releases"),
    ("GET", "/api/v1/projects/{p}/boards"),
    ("GET", "/api/v1/projects/{p}/boards/{id}"),
    (
        "GET",
        "/api/v1/projects/{p}/boards/{id}/columns/{column_id}/cards",
    ),
    ("GET", "/api/v1/projects/{p}/gantt"),
    ("GET", "/api/v1/projects/{p}/audit"),
];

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

    /// The answer that created `body`, found at `path` in the project that `project`, the text of
    /// the request's address, names: the name in the `Location` is the business layer's.
    ///
    /// # Errors
    ///
    /// The refusal of a text that is no project name, which the operation has given before.
    pub fn created<T>(
        &self,
        project: &str,
        path: std::fmt::Arguments<'_>,
        body: T,
    ) -> ApiResult<Created<T>>
    where
        S: IServices,
    {
        let name = self
            .services
            .projects()
            .project_name(project)
            .map_err(self.refused())?;
        Ok(Created::at(
            format_args!("/projects/{}{path}", name.as_str()),
            body,
        ))
    }

    /// A 400 `INVALID_REQUEST` with `detail` (P6).
    #[must_use]
    pub fn invalid(&self, detail: &'static str) -> ApiError {
        ApiError::presentation(
            PresentationRefusal::new(PresentationCode::InvalidRequest).with_detail(detail),
            self.request_id.clone(),
        )
    }

    /// The filter and the page parameters `keys` of a filtered read (web-api.md Work Item
    /// filter, Keys).
    ///
    /// # Errors
    ///
    /// 400 `INVALID_REQUEST` for a page parameter given more than once (P6).
    pub fn split(
        &self,
        ApiFilterQuery(pairs): ApiFilterQuery,
        keys: &[&'static str],
    ) -> ApiResult<(FilterInput, PageParams)> {
        filter::split(pairs, keys).map_err(|key| {
            ApiError::presentation(
                PresentationRefusal::new(PresentationCode::InvalidRequest)
                    .with_detail(format!("The parameter `{key}` is given more than once.")),
                self.request_id.clone(),
            )
        })
    }

    /// The input of the lists of projects, Sprints, Releases, tags, members, boards and audit entries:
    /// every parameter but those of
    /// the page is the filter, passed on as given for the business layer to accept or refuse
    /// (web-api.md Sprint and Release filter, Tag and member filter; FR-SPR-038, FR-SPR-039,
    /// FR-REL-031, FR-TAG-022, FR-ACC-028, FR-AUD-024,
    /// FR-PRJ-032, FR-KBN-085).
    ///
    /// # Errors
    ///
    /// As [`Self::split`].
    pub fn planning_list(&self, query: ApiFilterQuery) -> ApiResult<PlanningListInput> {
        let (filter, page) = self.split(query, API_LIST_KEYS)?;
        Ok(PlanningListInput {
            filter,
            page: PageInput {
                limit: page.limit,
                offset: page.offset,
                page: None,
                order: page.order,
            },
        })
    }
}

/// The page parameters as the service's [`PageInput`], the text as given: parsing them and their
/// bounds are business validation (web-api.md W3, Pagination; LA10).
#[must_use]
pub fn page_input(query: PageQuery) -> PageInput {
    PageInput {
        limit: query.limit,
        offset: query.offset,
        page: None,
        order: query.order,
    }
}

impl<S: IServices> FromRequestParts<Arc<S>> for Api<S> {
    type Rejection = Response;

    /// The `Caller` must have been stored by the token authentication; its absence is a
    /// wiring defect (500).
    async fn from_request_parts(parts: &mut Parts, state: &Arc<S>) -> Result<Self, Response> {
        let ApiCaller(caller) = ApiCaller::from_request_parts(parts, state).await?;
        no_parameter(parts, QUERY_ROUTES)
            .map_err(|detail| invalid_request(detail, &parts.extensions))?;
        Ok(Self {
            services: Arc::clone(state),
            caller,
            request_id: request_id_in(&parts.extensions),
        })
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

/// The query string of a filtered read (web-api.md W21, Work Item filter): every pair, decoded,
/// in request order; [`Api::split`] takes the page parameters of the route out of them.
pub struct ApiFilterQuery(pub Vec<(String, String)>);

impl<St: Send + Sync> FromRequestParts<St> for ApiFilterQuery {
    type Rejection = Response;

    /// The pairs are collected by `axum_extra::extract::Query` (`serde_html_form`), percent-
    /// decoded, in request order [S154] (web-api.md Work Item filter, Keys).
    async fn from_request_parts(parts: &mut Parts, state: &St) -> Result<Self, Response> {
        let axum_extra::extract::Query(pairs) =
            axum_extra::extract::Query::<Vec<(String, String)>>::from_request_parts(parts, state)
                .await
                .map_err(|rejection| invalid_request(rejection.body_text(), &parts.extensions))?;
        Ok(Self(pairs))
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

    /// LA10, FR-PLT-024: the text reaches the business layer as given; an unknown parameter,
    /// `after` included, and a repeated one are refused here.
    #[test]
    fn page_parameters_pass_as_text_and_deny_unknown_or_repeated_names() {
        for (uri, want) in [
            ("/q?limit=500", r#"Some("500")"#),
            ("/q?limit=x", r#"Some("x")"#),
            ("/q?limit=-1", r#"Some("-1")"#),
            ("/q?limit=", r#"Some("")"#),
            ("/q", "None"),
        ] {
            assert_eq!(get_uri(uri).2, want, "{uri}");
        }
        for uri in [
            "/q?after=1",
            "/q?bogus=1",
            "/q?offset=1&offset=2",
            "/q?limit=1&limit=1",
        ] {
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
        assert_eq!(
            post_json(r#"{"wiids":[3,1]}"#, true).2,
            r#"[Number("3"), Number("1")]"#
        );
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
