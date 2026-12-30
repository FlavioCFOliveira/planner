//! The state, extractors and error responses of the WEBSITE handlers (security.md, WEBSITE
//! sessions, CSRF; web-api.md WEBSITE routes; P4, P6, P8).
//!
//! * [`Web`] authenticates a `GET` with the session cookie
//!   (`IAuthenticationService::authenticate_session`); for a full-page request it notes the
//!   value for `IProjectService::project_switcher` (the page's project on a project page, the
//!   raw remembered-project cookie elsewhere), which the page handler asks once through
//!   [`Web::load_switcher`] before rendering, for the layout's project switcher
//!   ([`super::switcher`]; web-api.md Project switcher targets; security.md SE8).
//! * [`Write`] authenticates a `POST`, `PUT`, `PATCH` or `DELETE`: P4 first (`Origin` equal to
//!   the origin of `PLANNER_PUBLIC_URL`, else 403 `CSRF_REJECTED`), then the form body
//!   (`application/x-www-form-urlencoded`; a `DELETE` carries none, security.md CSRF step 2),
//!   then `authenticate_session_write` with the `X-CSRF-Token` header, else the `csrf_token`
//!   field. The token itself is compared by the business layer.
//! * A request without a valid session is answered by [`unauthenticated`]: without
//!   `HX-Request: true`, 401 with `WWW-Authenticate: Session realm="planner"` and the login
//!   page; with it, 200 with `HX-Redirect` to the same-origin path and query of
//!   `HX-Current-URL`, else `/` (no open redirect).
//! * [`WebError`] answers a refusal: on an htmx request the error fragment with the status of
//!   web-api.md Status mapping and `HX-Retarget: #errors`; on any other request the error page
//!   `error.html` with that status (web-api.md WEBSITE routes, Refusals).
//! * Form and query values reach the services as strings in the input DTOs, numbers included
//!   (LA10; web-api.md Field numbers). What is refused here is a request that cannot be read (P6),
//!   with 400 `INVALID_REQUEST`: a field that the route does not have or that is given twice
//!   ([`Web::accept`]), an id of the path that does not parse, and a parameter of the page itself.

use std::borrow::Cow;
use std::str::FromStr;
use std::sync::Arc;

use axum::Form;
use axum::extract::multipart::MultipartError;
use axum::extract::rejection::FormRejection;
use axum::extract::{FromRequest, FromRequestParts, MatchedPath, Multipart, Path, Query, Request};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{
    CallerContext, PageInput, PhotoInput, ProjectContext, ProjectSwitcher, ResultPage,
};
use planner_business_contracts::error::{BusinessError, Code, ErrorExtension, ErrorKind};
use planner_business_contracts::services::authentication::IAuthenticationService;
use planner_business_contracts::services::projects::IProjectService;
use planner_business_contracts::services::registry::IServices;
use planner_business_contracts::services::work_items::IWorkItemService;
use planner_domain::values::ProjectName;

use super::render;
use super::switcher::{self, PageRoute, ShownProject};
use crate::error::{
    PresentationCode, PresentationRefusal, request_id_in, retry_after_of, status_of,
};
use crate::filter::QueryText;
use crate::http::p2_rate_limit::RateLimits;
use crate::http::p4_origin::{PublicOrigin, origin_allowed};
use crate::http::p6_request_parsing::no_parameter;
use crate::http::p7_request_id::{RequestId, RequestLog};
use crate::http::p8_cookies::{self, CookieKeys};
use crate::templates::layout::{
    ErrorFragment, ErrorPage, FieldError, Login, PageCaller, SwitcherView,
};
use crate::templates::messages;
use crate::templates::names;
use crate::templates::pagination::{self, ListAddress, ListAt};

/// `HX-Request` (htmx request header, S86).
pub static HX_REQUEST: HeaderName = HeaderName::from_static("hx-request");

/// `HX-Current-URL` (htmx request header, S92).
pub static HX_CURRENT_URL: HeaderName = HeaderName::from_static("hx-current-url");

/// `X-CSRF-Token` (security.md, CSRF step 2).
pub static X_CSRF_TOKEN: HeaderName = HeaderName::from_static("x-csrf-token");

/// The form field of the synchronizer token (security.md, CSRF step 2).
pub const CSRF_FIELD: &str = "csrf_token";

/// The challenge of the 401 of an unauthenticated WEBSITE request (security.md, WEBSITE
/// sessions).
pub const WWW_AUTHENTICATE_SESSION: &str = r#"Session realm="planner""#;

/// The server configuration the WEBSITE needs: the public origin (P4 and `HX-Redirect`), the
/// pre-login cookie keys (P8) and the P2 buckets (login bucket).
#[derive(Debug)]
pub struct Site {
    /// The origin of `PLANNER_PUBLIC_URL`.
    pub public_origin: PublicOrigin,
    /// `PLANNER_COOKIE_KEY` and `PLANNER_COOKIE_KEY_PREVIOUS`.
    pub cookie_keys: CookieKeys,
    /// The P2 buckets.
    pub limits: Arc<RateLimits>,
}

/// The state of the WEBSITE router: the services (LA15) and the [`Site`] configuration.
pub struct WebState<S> {
    /// The services.
    pub services: Arc<S>,
    /// The configuration.
    pub site: Arc<Site>,
}

impl<S> Clone for WebState<S> {
    fn clone(&self) -> Self {
        Self {
            services: Arc::clone(&self.services),
            site: Arc::clone(&self.site),
        }
    }
}

/// True when the request carries `HX-Request: true` (S86).
#[must_use]
pub fn is_htmx(headers: &HeaderMap) -> bool {
    headers
        .get(&HX_REQUEST)
        .is_some_and(|value| value.as_bytes() == b"true")
}

/// The answer to a WEBSITE request that needs a session and carries no valid one (security.md,
/// WEBSITE sessions).
#[must_use]
pub fn unauthenticated(headers: &HeaderMap, public: &PublicOrigin) -> Response {
    if is_htmx(headers) {
        let target = headers
            .get(&HX_CURRENT_URL)
            .and_then(|value| value.to_str().ok())
            .and_then(|url| public.same_origin_path(url))
            .and_then(|path| HeaderValue::from_str(path).ok())
            .unwrap_or_else(|| HeaderValue::from_static("/"));
        return render::redirect(target);
    }
    let mut response = render::page(StatusCode::UNAUTHORIZED, &Login::default());
    response.headers_mut().insert(
        header::WWW_AUTHENTICATE,
        HeaderValue::from_static(WWW_AUTHENTICATE_SESSION),
    );
    response
}

/// What a [`WebError`] reports.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Source {
    Business(BusinessError),
    Presentation(PresentationRefusal),
}

/// The method and the route, as the router declares it, of a WEBSITE request: what decides
/// whether a business-rule refusal is field-bound (architecture.md Field-bound refusals).
#[derive(Debug, Clone)]
pub struct WebRoute {
    method: Method,
    path: MatchedPath,
}

impl WebRoute {
    /// The route of the request of `parts`, when the router matched one.
    #[must_use]
    pub fn of(parts: &Parts) -> Option<Self> {
        parts.extensions.get::<MatchedPath>().map(|path| Self {
            method: parts.method.clone(),
            path: path.clone(),
        })
    }
}

impl PartialEq for WebRoute {
    fn eq(&self, other: &Self) -> bool {
        self.method == other.method && self.path.as_str() == other.path.as_str()
    }
}

impl Eq for WebRoute {}

/// A WEBSITE refusal, rendered as the error fragment for htmx and as `error.html` otherwise.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebError {
    source: Source,
    request_id: RequestId,
    htmx: bool,
    /// Boxed: only a refusal pays for it, and `WebError` stays small (`result_large_err`).
    route: Option<Box<WebRoute>>,
}

impl WebError {
    /// The refusal of a business operation (LA13).
    #[must_use]
    pub const fn business(error: BusinessError, request_id: RequestId, htmx: bool) -> Self {
        Self {
            source: Source::Business(error),
            request_id,
            htmx,
            route: None,
        }
    }

    /// The same refusal answering a request of `route`, so that a business-rule refusal
    /// field-bound on that route is rendered as one field entry (architecture.md Field-bound
    /// refusals).
    #[must_use]
    pub fn on_route(mut self, route: Option<WebRoute>) -> Self {
        self.route = route.map(Box::new);
        self
    }

    /// A refusal by an HTTP protocol mechanism (LA23).
    #[must_use]
    pub fn presentation(
        refusal: impl Into<PresentationRefusal>,
        request_id: RequestId,
        htmx: bool,
    ) -> Self {
        Self {
            source: Source::Presentation(refusal.into()),
            request_id,
            htmx,
            route: None,
        }
    }

    /// A refusal by an HTTP protocol mechanism for the request of `parts`.
    #[must_use]
    pub fn presentation_for(refusal: impl Into<PresentationRefusal>, parts: &Parts) -> Self {
        Self::presentation(
            refusal,
            request_id_in(&parts.extensions),
            is_htmx(&parts.headers),
        )
    }

    /// The status of the response (web-api.md Status mapping; LA33).
    #[must_use]
    pub fn status(&self) -> StatusCode {
        match &self.source {
            Source::Business(error) => status_of(error),
            Source::Presentation(refusal) => refusal.code.status(),
        }
    }
}

/// The message of each field that `error` refuses, followed by what it names.
fn field_texts(error: &BusinessError) -> Vec<String> {
    error
        .errors()
        .iter()
        .map(|field| {
            let message =
                messages::field_message(field.code.as_str(), &field.field, Some(field.requirement));
            names::sentence(message, names::of_field(field, message))
        })
        .collect()
}

impl IntoResponse for WebError {
    fn into_response(self) -> Response {
        let status = self.status();
        let request_id = self.request_id.as_str();
        // FR-PLT-010: what a refusal names follows its message, in the entry or in the alert.
        let business = match &self.source {
            Source::Business(error) => Some(error),
            Source::Presentation(_) => None,
        };
        let field_texts = business.map_or_else(Vec::new, field_texts);
        let (code, requirement, retry_after, mut fields): (&str, Option<&str>, _, Vec<_>) =
            match &self.source {
                Source::Business(error) => (
                    error.code().as_str(),
                    error.requirement(),
                    retry_after_of(error),
                    error
                        .errors()
                        .iter()
                        .zip(&field_texts)
                        .map(|(field, message)| FieldError {
                            field: &field.field,
                            code: field.code.as_str(),
                            requirement: Some(field.requirement),
                            message,
                        })
                        .collect(),
                ),
                Source::Presentation(refusal) => {
                    (refusal.code.as_str(), None, refusal.retry_after, Vec::new())
                }
            };
        let heading = messages::error_heading(code, status.as_u16());
        let message = messages::error_message(code, requirement, status.as_u16());
        // architecture.md Field-bound refusals: one entry, the VALIDATION_FAILED message;
        // status and `data-code` unchanged.
        let bound = match (&self.source, &self.route) {
            (Source::Business(error), _)
                if let Some(ErrorExtension::MissingReference { field, .. }) = error.extension() =>
            {
                Some(messages::missing_reference(field))
            }
            (Source::Business(error), Some(route)) if error.errors().is_empty() => {
                messages::field_bound(
                    code,
                    requirement,
                    route.method.as_str(),
                    route.path.as_str(),
                )
            }
            _ => None,
        };
        let text = bound.map_or(message, |bound| bound.message);
        let extension = business.and_then(BusinessError::extension);
        let shown = extension.map_or(Cow::Borrowed(text), |extension| {
            Cow::Owned(names::sentence(text, names::of_extension(extension)))
        });
        let mut message: &str = &shown;
        if let Some(bound) = bound {
            message =
                messages::error_message(Code::ValidationFailed.as_str(), None, status.as_u16());
            fields.push(FieldError {
                field: bound.field,
                code,
                requirement,
                message: &shown,
            });
        }
        let mut response = if self.htmx {
            render::error_fragment(
                status,
                &ErrorFragment {
                    status: status.as_u16(),
                    heading,
                    message,
                    fields: &fields,
                    code,
                    requirement,
                    request_id,
                },
            )
        } else {
            render::page(
                status,
                &ErrorPage {
                    status: status.as_u16(),
                    heading,
                    message,
                    fields: &fields,
                    code,
                    requirement,
                    request_id,
                },
            )
        };
        if let Some(seconds) = retry_after {
            response
                .headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from(seconds));
        }
        response
    }
}

/// The result of a WEBSITE handler.
pub type WebResult = Result<Response, WebError>;

/// The services, the session `Caller` and its [`CallerContext`], the request id and the htmx
/// flag of an authenticated WEBSITE request.
pub struct Web<S> {
    /// The services (LA15).
    pub services: Arc<S>,
    /// The caller returned by the Authentication unit.
    pub caller: Caller,
    /// The caller as the layout renders it, with the CSRF token and, on a full page, the
    /// project switcher.
    pub ctx: PageCaller,
    /// The P7 request id.
    pub request_id: RequestId,
    /// True for an htmx request (`HX-Request: true`).
    pub htmx: bool,
    /// The method and route of the request (architecture.md Field-bound refusals).
    pub route: Option<WebRoute>,
    /// For a full-page request, the page's row of the route table and the `remembered` value
    /// for `IProjectService::project_switcher`, which [`Web::load_switcher`] asks once the
    /// handler has parsed its input and run its operations (P6 refusals call no business
    /// operation).
    switcher_request: Option<(PageRoute, Option<String>)>,
    /// On a project page, where its project is recorded for the remembered-project cookie.
    shown: Option<ShownProject>,
}

impl<S: IServices> Web<S> {
    /// Maps a refusal of the business layer to its rendered error (LA13).
    pub fn refused(&self) -> impl FnOnce(BusinessError) -> WebError + use<S> {
        let request_id = self.request_id.clone();
        let htmx = self.htmx;
        let route = self.route.clone();
        move |error| WebError::business(error, request_id, htmx).on_route(route)
    }

    /// Awaits a business operation, mapping its refusal (LA13).
    pub async fn run<T>(
        &self,
        operation: impl Future<Output = Result<T, BusinessError>>,
    ) -> Result<T, WebError> {
        operation.await.map_err(self.refused())
    }

    /// A 400 `INVALID_REQUEST` with `detail` (P6).
    #[must_use]
    pub fn invalid(&self, detail: String) -> WebError {
        WebError::presentation(
            PresentationRefusal::new(PresentationCode::InvalidRequest).with_detail(detail),
            self.request_id.clone(),
            self.htmx,
        )
    }

    /// The CSRF token of the session, for the forms of a fragment.
    #[must_use]
    pub fn csrf(&self) -> &str {
        &self.ctx.csrf_token
    }

    /// Loads the project switcher of a full page into `ctx`, once, right before the page is
    /// rendered (web-api.md Project switcher targets): `remembered` is the page's project on
    /// a project page, otherwise the raw remembered-project cookie (security.md,
    /// Remembered-project cookie, Read). Does nothing for a request that renders no full page,
    /// such as a fragment.
    ///
    /// # Errors
    ///
    /// The refusal of `IProjectService::project_switcher`.
    pub async fn load_switcher(&mut self) -> Result<(), WebError> {
        let Some((route, remembered)) = self.switcher_request.take() else {
            return Ok(());
        };
        let list = self
            .run(
                self.services
                    .projects()
                    .project_switcher(&self.caller, remembered.as_deref()),
            )
            .await?;
        self.ctx.switcher = Some(SwitcherView {
            list,
            target: route.target,
            project_page: route.project_page,
        });
        Ok(())
    }

    /// The caller's project list and current project, after [`Web::load_switcher`] (`/` and
    /// `/projects` are always full pages).
    ///
    /// # Errors
    ///
    /// None when the switcher is loaded; a defect (500) otherwise.
    pub fn switcher(&self) -> Result<&ProjectSwitcher, WebError> {
        self.ctx
            .switcher
            .as_ref()
            .map(|view| &view.list)
            .ok_or_else(|| {
                tracing::error!("project switcher not loaded for a full page");
                self.refused()(BusinessError::new(
                    ErrorKind::Internal,
                    Code::Internal,
                    "The project switcher was not loaded.",
                ))
            })
    }

    /// The project of a project page and the caller's rights on it.
    pub async fn project(&self, project: &str) -> Result<ProjectContext, WebError> {
        let context = self
            .run(
                self.services
                    .projects()
                    .project_context(&self.caller, project),
            )
            .await?;
        if let Some(shown) = &self.shown {
            shown.set(&context.name);
        }
        Ok(context)
    }

    /// The name of the project that `project`, the text of the request's address, names, as the
    /// business layer reads it, for the addresses that an answer gives.
    ///
    /// # Errors
    ///
    /// The refusal of a text that is no project name, which every operation gives.
    pub fn project_name(&self, project: &str) -> Result<ProjectName, WebError> {
        self.services
            .projects()
            .project_name(project)
            .map_err(self.refused())
    }

    /// The address `/projects/<name><rest>` of the project that `project` names
    /// ([`Web::project_name`]).
    ///
    /// # Errors
    ///
    /// As [`Web::project_name`].
    pub fn in_project(
        &self,
        project: &str,
        rest: impl std::fmt::Display,
    ) -> Result<String, WebError> {
        let name = self.project_name(project)?;
        Ok(format!("/projects/{}{rest}", name.as_str()))
    }

    /// An optional number field: absent or empty is `None`; otherwise it must parse (P6).
    pub fn number<T: FromStr>(
        &self,
        name: &str,
        value: Option<&str>,
    ) -> Result<Option<T>, WebError> {
        match value.map(str::trim) {
            None | Some("") => Ok(None),
            Some(text) => text
                .parse()
                .map(Some)
                .map_err(|_| self.invalid(format!("The field `{name}` is not a valid number."))),
        }
    }

    /// Refuses a form or a query string that carries a name the route does not have, neither in
    /// `single` nor in `repeated`, or one of `single` given more than once, as the WEB API refuses
    /// an unknown and a repeated member: nothing sent is dropped (LA10, FR-PLT-034). The
    /// synchronizer token is always a name of the form.
    ///
    /// # Errors
    ///
    /// 400 `INVALID_REQUEST` naming the field (P6).
    pub fn accept(
        &self,
        fields: &Fields,
        single: &[&str],
        repeated: &[&str],
    ) -> Result<(), WebError> {
        check_names(fields, single, repeated).map_err(|detail| self.invalid(detail))
    }

    /// The value of the parameter `name` of `query`, given at most once.
    ///
    /// # Errors
    ///
    /// 400 `INVALID_REQUEST` when it is given more than once (P6).
    pub(super) fn once<'q>(
        &self,
        query: &'q Fields,
        name: &'q str,
    ) -> Result<Option<&'q str>, WebError> {
        let mut values = query.all(name);
        let value = values.next();
        if values.next().is_some() {
            return Err(self.invalid(format!("The parameter `{name}` is given more than once.")));
        }
        Ok(value)
    }

    /// The page number of the parameter `name` whose value is `value`: 1 when absent or empty
    /// (web-api.md List pages, Value).
    ///
    /// # Errors
    ///
    /// 400 `INVALID_REQUEST` naming the parameter for `0` or a non-digit (Malformed).
    pub fn page_number(&self, name: &str, value: Option<&str>) -> Result<u32, WebError> {
        parse_page(value.unwrap_or_default()).ok_or_else(|| {
            self.invalid(format!(
                "The parameter `{name}` is not a whole number of at least 1."
            ))
        })
    }

    /// The page number of the parameter `name` of `query` (see [`Web::page_number`]), given at
    /// most once.
    ///
    /// # Errors
    ///
    /// 400 `INVALID_REQUEST` naming the parameter.
    pub fn page_of(&self, query: &Fields, name: &str) -> Result<u32, WebError> {
        self.page_number(name, self.once(query, name)?)
    }

    /// The page size that the parameter whose value is `limit` states, as the business layer reads
    /// it: for an address that shows several lists, and for a write that answers with a page of one,
    /// which asks it before it changes anything (web-api.md List pages).
    ///
    /// # Errors
    ///
    /// The refusal of a page size that a list refuses (FR-PLT-024).
    pub fn page_limit(&self, limit: Option<&str>) -> Result<Option<u16>, WebError> {
        self.services
            .work_items()
            .page_limit(limit)
            .map_err(self.refused())
    }

    /// The page, its size and the order that the address of a list asks for (web-api.md List pages).
    ///
    /// # Errors
    ///
    /// 400 `INVALID_REQUEST` naming a parameter that does not exist or is given more than once, or a
    /// malformed `page`.
    pub fn list(&self, query: &Fields) -> Result<ListRequest, WebError> {
        self.accept(query, &["page", "limit", "order"], &[])?;
        Ok(ListRequest::new(
            self.page_of(query, "page")?,
            self.once(query, "limit")?.map(str::to_owned),
            self.once(query, "order")?.map(str::to_owned),
        ))
    }
}

/// The check of [`Web::accept`], also for a route without a session.
///
/// # Errors
///
/// The detail of the 400 `INVALID_REQUEST`, which names the field (P6).
pub(super) fn check_names(
    fields: &Fields,
    single: &[&str],
    repeated: &[&str],
) -> Result<(), String> {
    for (at, (name, _)) in fields.0.iter().enumerate() {
        let name = name.as_str();
        if repeated.contains(&name) {
            continue;
        }
        if name != CSRF_FIELD && !single.contains(&name) {
            return Err(format!("The field `{name}` does not exist here."));
        }
        if fields.0[..at].iter().any(|(earlier, _)| earlier == name) {
            return Err(format!("The field `{name}` is given more than once."));
        }
    }
    Ok(())
}

/// The routes, by method and template, that take a query string: their handlers read it with
/// [`WebQuery`] and refuse a name they do not have. Every other route takes none, and
/// [`Web`] and [`Write`] refuse any parameter there (web-api.md WEBSITE routes, Request bodies; P6).
pub const QUERY_ROUTES: &[(&str, &str)] = &[
    ("GET", "/projects"),
    ("GET", "/projects/{p}/members"),
    ("GET", "/projects/{p}/user-search"),
    ("GET", "/projects/{p}/workitems"),
    ("GET", "/projects/{p}/workitems/new"),
    ("GET", "/projects/{p}/workitems/bulk/fields"),
    ("GET", "/projects/{p}/workitems/bulk/parents"),
    ("GET", "/projects/{p}/workitems/{id}"),
    ("DELETE", "/projects/{p}/workitems/{id}"),
    ("GET", "/projects/{p}/workitems/{id}/panel/{section}"),
    ("PUT", "/projects/{p}/workitems/{id}/tags/{tag_id}"),
    ("DELETE", "/projects/{p}/workitems/{id}/tags/{tag_id}"),
    ("PUT", "/projects/{p}/workitems/{id}/blocks/{blocked_id}"),
    ("DELETE", "/projects/{p}/workitems/{id}/blocks/{blocked_id}"),
    ("GET", "/projects/{p}/workitems/{id}/links/search"),
    ("GET", "/projects/{p}/workitems/{id}/comments"),
    ("POST", "/projects/{p}/workitems/{id}/comments"),
    ("GET", "/projects/{p}/workitems/{id}/comments/new"),
    ("GET", "/projects/{p}/comments/{id}"),
    ("PATCH", "/projects/{p}/comments/{id}"),
    ("DELETE", "/projects/{p}/comments/{id}"),
    ("GET", "/projects/{p}/comments/{id}/edit"),
    ("GET", "/projects/{p}/boards"),
    ("GET", "/projects/{p}/boards/switcher"),
    ("GET", "/projects/{p}/boards/{id}"),
    ("GET", "/projects/{p}/boards/{id}/columns/{column_id}/cards"),
    ("GET", "/projects/{p}/gantt"),
    ("GET", "/projects/{p}/audit"),
    ("GET", "/projects/{p}/filter-values"),
    ("GET", "/projects/{p}/tag-search"),
    ("GET", "/projects/{p}/tags"),
    ("GET", "/projects/{p}/sprints"),
    ("GET", "/projects/{p}/releases"),
    ("GET", "/users/{id}/photo"),
    ("GET", "/tokens"),
    ("GET", "/admin/projects"),
    ("GET", "/admin/projects/{p}"),
    ("GET", "/admin/user-search"),
    ("GET", "/admin/users"),
    ("GET", "/admin/audit"),
];

/// The page number that `text` states: 1 when empty, a number too large for `u32` as the
/// largest, so beyond the last page of any list; `None` for `0` or a non-digit (web-api.md List
/// pages, Value, Malformed).
#[must_use]
pub fn parse_page(text: &str) -> Option<u32> {
    if text.is_empty() {
        return Some(1);
    }
    if !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    // Digits only: the one failure left is a value above `u32::MAX`.
    Some(text.parse().unwrap_or(u32::MAX)).filter(|page| *page > 0)
}

/// The page parameters of the page `page` of a list, of the size `limit` and in the order `order`,
/// both as given, for the business layer, which finds where the page starts (web-api.md List pages,
/// Page size). Page 1 is the start of the list, as when no page is given.
#[must_use]
pub fn page_input(page: u32, limit: Option<String>, order: Option<String>) -> PageInput {
    PageInput {
        limit,
        offset: None,
        page: (page > 1).then_some(page),
        order,
    }
}

/// What the address of a list page asks for (web-api.md List pages).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListRequest {
    /// The number of the page (P6).
    pub page: u32,
    /// The page as the business layer reads it, `limit` and `order` as given (LA10).
    pub input: PageInput,
}

impl ListRequest {
    /// The page `page` of the size `limit` in the order `order`, both as given.
    #[must_use]
    pub fn new(page: u32, limit: Option<String>, order: Option<String>) -> Self {
        Self {
            page,
            input: page_input(page, limit, order),
        }
    }

    /// The page, its size and the order for the links: the order and the size, when the address
    /// gives one, are those that the business layer read for `list` (`ResultPage::order`,
    /// `ResultPage::limit`).
    #[must_use]
    pub const fn at<T>(&self, list: &ResultPage<T>) -> ListAt {
        ListAt {
            page: self.page,
            order: list.order,
            limit: if self.input.limit.is_some() {
                Some(list.limit)
            } else {
                None
            },
        }
    }

    /// The canonical address of the list of which `shown` is a page: `path` with the canonical filter
    /// `filter`, the order, the page size and the page, the last one when the one asked for is beyond
    /// it (FR-VIEW-048, FR-PLT-032).
    #[must_use]
    pub fn address<T>(&self, path: &str, filter: impl QueryText, shown: &ResultPage<T>) -> String {
        let at = self.at(shown);
        let address = ListAddress {
            path,
            query: filter,
            order: at.order,
            limit: at.limit,
        };
        let page = pagination::beyond(self.page, shown.total, shown.limit).unwrap_or(self.page);
        pagination::href(address, page).to_string()
    }

    /// The answer to an address of a filtered list that is not the canonical one: 303 to
    /// [`ListRequest::address`]. `None` when `uri` is that address (FR-VIEW-048, FR-SPR-044,
    /// FR-PLT-032).
    #[must_use]
    pub fn canonical<T>(
        &self,
        uri: &Uri,
        path: &str,
        filter: impl QueryText,
        shown: &ResultPage<T>,
    ) -> Option<Response> {
        let canonical = self.address(path, filter, shown);
        // A canonical filter carries no `?` of its own.
        let query = canonical.split_once('?').map_or("", |(_, query)| query);
        (uri.query().unwrap_or_default() != query).then(|| render::see_other_to(&canonical))
    }

    /// The answer to a page beyond the last one of `shown`: 303 to the same address, `path` with
    /// `query`, the order and the page size, at the last page (FR-PLT-032). `None` when the page exists.
    #[must_use]
    pub fn beyond<T>(&self, path: &str, query: &str, shown: &ResultPage<T>) -> Option<Response> {
        let last = pagination::beyond(self.page, shown.total, shown.limit)?;
        let at = self.at(shown);
        let address = ListAddress {
            path,
            query,
            order: at.order,
            limit: at.limit,
        };
        Some(render::see_other_to(
            &pagination::href(address, last).to_string(),
        ))
    }
}

/// Whether the request was sent from the page at the path `list`, as `HX-Current-URL` says; `None`
/// without that header.
fn sent_from(public: &PublicOrigin, headers: &HeaderMap, list: &str) -> Option<bool> {
    let url = headers.get(&HX_CURRENT_URL)?;
    let path = url
        .to_str()
        .ok()
        .and_then(|url| public.same_origin_path(url))
        .and_then(|path| path.split('?').next());
    Some(path == Some(list))
}

/// True when the request was sent from the list at the path `list`: a change made there is answered
/// with `HX-Refresh`, so its rows, counts and block are up to date, and its forms open in a dialog
/// (FR-SPR-049, FR-SPR-050, FR-REL-032). From an item page, and without the header, false.
#[must_use]
pub fn is_from_list(public: &PublicOrigin, headers: &HeaderMap, list: &str) -> bool {
    sent_from(public, headers, list) == Some(true)
}

/// The answer to a deletion from the list shown at the path `list`: 200 empty with
/// `HX-Refresh`, so the list, its total and its block stay true; without it when the deletion
/// was sent from another page, as a Sprint deleted on its own item page (web-api.md List pages,
/// Writes: tables).
#[must_use]
pub fn deleted_from(public: &PublicOrigin, headers: &HeaderMap, list: &str) -> Response {
    if sent_from(public, headers, list) == Some(false) {
        render::empty()
    } else {
        render::refresh()
    }
}

/// The answer to a deletion offered by the list at the path `list` and by the page of what was
/// deleted: `HX-Refresh` for the list, as [`deleted_from`]; for that page, which is gone, `HX-Redirect`
/// to the list without a filter (FR-PRJ-031, FR-PRJ-040).
#[must_use]
pub fn deleted_with_page(
    public: &PublicOrigin,
    headers: &HeaderMap,
    list: &'static str,
) -> Response {
    if sent_from(public, headers, list) == Some(false) {
        render::redirect(HeaderValue::from_static(list))
    } else {
        render::refresh()
    }
}

impl<S: IServices> FromRequestParts<WebState<S>> for Web<S> {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &WebState<S>) -> Result<Self, Response> {
        let request_id = request_id_in(&parts.extensions);
        let htmx = is_htmx(&parts.headers);
        let cookie = p8_cookies::session_id(&parts.headers);
        let authenticated = state
            .services
            .authentication()
            .authenticate_session(cookie.as_deref())
            .await;
        let mut web = session(state, parts, authenticated, request_id, htmx)?;
        web.switcher_request = switcher::full_page(
            &parts.method,
            parts
                .extensions
                .get::<MatchedPath>()
                .map(MatchedPath::as_str),
        )
        .map(|route| {
            let remembered = if route.project_page {
                switcher::page_project(&parts.uri).map(str::to_owned)
            } else {
                p8_cookies::remembered_project(&parts.headers)
            };
            (route, remembered)
        });
        Ok(web)
    }
}

/// The [`Web`] of an authentication result, or the response that refuses it; a parameter on a
/// route that takes none is 400 `INVALID_REQUEST` (P6).
#[allow(
    clippy::result_large_err,
    reason = "the rejection is the response axum sends, as for its own extractors"
)]
fn session<S: IServices>(
    state: &WebState<S>,
    parts: &Parts,
    authenticated: Result<Option<(Caller, CallerContext)>, BusinessError>,
    request_id: RequestId,
    htmx: bool,
) -> Result<Web<S>, Response> {
    match authenticated {
        Ok(Some((caller, ctx))) => {
            RequestLog::record_caller_in(&parts.extensions, &caller);
            let web = Web {
                services: Arc::clone(&state.services),
                caller,
                ctx: PageCaller::new(ctx),
                request_id,
                htmx,
                route: WebRoute::of(parts),
                switcher_request: None,
                shown: parts.extensions.get().cloned(),
            };
            no_parameter(parts, QUERY_ROUTES)
                .map_err(|detail| web.invalid(detail).into_response())?;
            Ok(web)
        }
        Ok(None) => Err(unauthenticated(&parts.headers, &state.site.public_origin)),
        Err(error) => Err(WebError::business(error, request_id, htmx).into_response()),
    }
}

/// Authenticates a state-changing request whose body has been read: P4, then the session with
/// the CSRF token of the `X-CSRF-Token` header, else `field_token` (security.md, CSRF).
///
/// # Errors
///
/// The response refusing the request: 403 `CSRF_REJECTED` (P4 or the business token check),
/// the unauthenticated answer, or another business refusal.
#[allow(
    clippy::result_large_err,
    reason = "the rejection is the response axum sends, as for its own extractors"
)]
pub async fn authenticate_write<S: IServices>(
    state: &WebState<S>,
    parts: &Parts,
    field_token: Option<&str>,
) -> Result<Web<S>, Response> {
    let request_id = request_id_in(&parts.extensions);
    let htmx = is_htmx(&parts.headers);
    let cookie = p8_cookies::session_id(&parts.headers);
    let token = parts
        .headers
        .get(&X_CSRF_TOKEN)
        .and_then(|value| value.to_str().ok())
        .or(field_token);
    let authenticated = state
        .services
        .authentication()
        .authenticate_session_write(cookie.as_deref(), token)
        .await;
    session(state, parts, authenticated, request_id, htmx)
}

/// P4 for the request of `parts`: the refusal when its `Origin` is not the public origin.
///
/// # Errors
///
/// 403 `CSRF_REJECTED`, rendered.
#[allow(
    clippy::result_large_err,
    reason = "the rejection is the response axum sends, as for its own extractors"
)]
pub fn check_origin(parts: &Parts, public: &PublicOrigin) -> Result<(), Response> {
    if origin_allowed(&parts.headers, public) {
        Ok(())
    } else {
        Err(WebError::presentation_for(PresentationCode::CsrfRejected, parts).into_response())
    }
}

/// An authenticated state-changing WEBSITE request and its form fields.
pub struct Write<S> {
    /// The authenticated request.
    pub web: Web<S>,
    /// The form fields of the body; empty for a `DELETE`.
    pub form: Fields,
}

impl<S: IServices> FromRequest<WebState<S>> for Write<S> {
    type Rejection = Response;

    async fn from_request(request: Request, state: &WebState<S>) -> Result<Self, Response> {
        let (parts, body) = request.into_parts();
        check_origin(&parts, &state.site.public_origin)?;
        let form = if parts.method == Method::DELETE {
            Fields::default()
        } else {
            let request = Request::from_parts(parts.clone(), body);
            match Form::<Vec<(String, String)>>::from_request(request, &()).await {
                Ok(Form(pairs)) => Fields(pairs),
                Err(rejection) => return Err(form_refused(&rejection, &parts)),
            }
        };
        let web = authenticate_write(state, &parts, form.get(CSRF_FIELD)).await?;
        Ok(Self { web, form })
    }
}

/// An authenticated state-changing WEBSITE request without a field of its own: a field that comes with
/// it, the synchronizer token aside, is 400 `INVALID_REQUEST` (P6).
pub struct Act<S>(pub Web<S>);

impl<S: IServices> FromRequest<WebState<S>> for Act<S> {
    type Rejection = Response;

    async fn from_request(request: Request, state: &WebState<S>) -> Result<Self, Response> {
        let Write { web, form } = Write::from_request(request, state).await?;
        web.accept(&form, &[], &[])
            .map_err(IntoResponse::into_response)?;
        Ok(Self(web))
    }
}

/// The form field of the photo file (web-api.md WEBSITE routes, Request bodies).
pub const PHOTO_FIELD: &str = "photo";

/// An authenticated photo upload: a `multipart/form-data` body with the file in the field
/// `photo` and, unless the `X-CSRF-Token` header carries it, the `csrf_token` field. P4 runs
/// before the body is read; the body limit of the photo routes is P5's. The file is passed to
/// the Identity unit as is (empty when the field is absent): size, format and decoding are
/// business (layered-architecture.md, Placement of existing mechanisms). Another part, or a second
/// one of these two, is 400 `INVALID_REQUEST`, as in a form ([`Web::accept`]).
pub struct PhotoWrite<S> {
    /// The authenticated request.
    pub web: Web<S>,
    /// The file.
    pub photo: PhotoInput,
}

impl<S: IServices> FromRequest<WebState<S>> for PhotoWrite<S> {
    type Rejection = Response;

    async fn from_request(request: Request, state: &WebState<S>) -> Result<Self, Response> {
        let (parts, body) = request.into_parts();
        check_origin(&parts, &state.site.public_origin)?;
        let request = Request::from_parts(parts.clone(), body);
        let mut multipart = Multipart::from_request(request, &())
            .await
            .map_err(|rejection| {
                let refusal = PresentationRefusal::new(PresentationCode::InvalidRequest)
                    .with_detail(rejection.body_text());
                WebError::presentation_for(refusal, &parts).into_response()
            })?;
        let mut photo = PhotoInput::default();
        let mut csrf = None;
        let mut names = Fields::default();
        loop {
            let field = match multipart.next_field().await {
                Ok(Some(field)) => field,
                Ok(None) => break,
                Err(error) => return Err(multipart_refused(&error, &parts)),
            };
            names
                .0
                .push((field.name().unwrap_or_default().to_owned(), String::new()));
            match field.name() {
                Some(PHOTO_FIELD) => match field.bytes().await {
                    Ok(bytes) => photo.content = bytes.to_vec(),
                    Err(error) => return Err(multipart_refused(&error, &parts)),
                },
                Some(CSRF_FIELD) => match field.text().await {
                    Ok(text) => csrf = Some(text),
                    Err(error) => return Err(multipart_refused(&error, &parts)),
                },
                _ => {}
            }
        }
        let web = authenticate_write(state, &parts, csrf.as_deref()).await?;
        web.accept(&names, &[PHOTO_FIELD], &[])
            .map_err(IntoResponse::into_response)?;
        Ok(Self { web, photo })
    }
}

/// The refusal of a multipart body that does not parse (P6) or is over its limit (P5).
fn multipart_refused(error: &MultipartError, parts: &Parts) -> Response {
    let refusal = if error.status() == StatusCode::PAYLOAD_TOO_LARGE {
        PresentationRefusal::new(PresentationCode::PayloadTooLarge)
    } else {
        PresentationRefusal::new(PresentationCode::InvalidRequest).with_detail(error.body_text())
    };
    WebError::presentation_for(refusal, parts).into_response()
}

/// The refusal of a form body that does not parse (P6) or is over its limit (P5).
fn form_refused(rejection: &FormRejection, parts: &Parts) -> Response {
    let refusal = if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE {
        PresentationRefusal::new(PresentationCode::PayloadTooLarge)
    } else {
        PresentationRefusal::new(PresentationCode::InvalidRequest)
            .with_detail(rejection.body_text())
    };
    WebError::presentation_for(refusal, parts).into_response()
}

/// The name–value pairs of a form body or query string, in order; a name may repeat.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Fields(pub Vec<(String, String)>);

impl Fields {
    /// The first value of `name`.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(field, _)| field == name)
            .map(|(_, value)| value.as_str())
    }

    /// The first value of `name`, owned: a text member of an input DTO (LA10).
    #[must_use]
    pub fn text(&self, name: &str) -> Option<String> {
        self.get(name).map(str::to_owned)
    }

    /// The change of a text member of a `PATCH`: present is `Some(Some(text))` (text empty
    /// after trimming clears it in the business layer, FR-PLT-006), absent is `None`
    /// (unchanged).
    #[allow(
        clippy::option_option,
        reason = "PATCH: omitted is unchanged, empty clears (web-api.md Representation)"
    )]
    #[must_use]
    pub fn patch_text(&self, name: &str) -> Option<Option<String>> {
        self.get(name).map(|value| Some(value.to_owned()))
    }

    /// Every value of `name`, in order, owned: a list of an input DTO (LA10).
    #[must_use]
    pub fn texts(&self, name: &str) -> Vec<String> {
        self.all(name).map(str::to_owned).collect()
    }

    /// Every value of `name`, in order.
    pub fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a str> + 'a {
        self.0
            .iter()
            .filter(move |(field, _)| field == name)
            .map(|(_, value)| value.as_str())
    }

    /// The pairs, in order.
    pub fn pairs(&self) -> impl Iterator<Item = (&str, &str)> {
        self.0.iter().map(|(n, v)| (n.as_str(), v.as_str()))
    }
}

/// The query string of a WEBSITE request (P6).
pub struct WebQuery(pub Fields);

impl<St: Send + Sync> FromRequestParts<St> for WebQuery {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &St) -> Result<Self, Response> {
        match Query::<Vec<(String, String)>>::from_request_parts(parts, state).await {
            Ok(Query(pairs)) => Ok(Self(Fields(pairs))),
            Err(rejection) => Err(WebError::presentation_for(
                PresentationRefusal::new(PresentationCode::InvalidRequest)
                    .with_detail(rejection.body_text()),
                parts,
            )
            .into_response()),
        }
    }
}

/// The path parameters of a WEBSITE route, parsed with `T` (P6): a parameter that does not
/// parse is 400 `INVALID_REQUEST`.
pub struct WebPath<T>(pub T);

impl<T, St> FromRequestParts<St> for WebPath<T>
where
    Path<T>: FromRequestParts<St, Rejection = axum::extract::rejection::PathRejection>,
    St: Send + Sync,
{
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &St) -> Result<Self, Response> {
        use axum::extract::rejection::PathRejection;
        match Path::<T>::from_request_parts(parts, state).await {
            Ok(Path(value)) => Ok(Self(value)),
            Err(PathRejection::FailedToDeserializePathParams(error)) => {
                Err(WebError::presentation_for(
                    PresentationRefusal::new(PresentationCode::InvalidRequest)
                        .with_detail(error.body_text()),
                    parts,
                )
                .into_response())
            }
            Err(rejection) => {
                tracing::error!(%rejection, "path parameters missing from a WEBSITE route");
                Err(StatusCode::INTERNAL_SERVER_ERROR.into_response())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(pairs: &[(&HeaderName, &str)]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for (name, value) in pairs {
            headers.insert((*name).clone(), HeaderValue::from_str(value).unwrap());
        }
        headers
    }

    fn public() -> PublicOrigin {
        PublicOrigin::from_url("https://planner.example").unwrap()
    }

    #[test]
    fn unauthenticated_page_is_401_with_the_session_challenge() {
        let response = unauthenticated(&HeaderMap::new(), &public());
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(
            response.headers()[header::WWW_AUTHENTICATE],
            r#"Session realm="planner""#
        );
        assert!(response.headers().get("hx-redirect").is_none());
    }

    #[test]
    fn unauthenticated_htmx_redirects_to_the_same_origin_path_only() {
        let cases = [
            (
                Some("https://planner.example/projects/a?x=1"),
                "/projects/a?x=1",
            ),
            (Some("https://evil.example/projects/a"), "/"),
            (Some("https://planner.example//evil.example"), "/"),
            (None, "/"),
        ];
        for (current, expected) in cases {
            let mut pairs = vec![(&HX_REQUEST, "true")];
            if let Some(url) = current {
                pairs.push((&HX_CURRENT_URL, url));
            }
            let response = unauthenticated(&headers(&pairs), &public());
            assert_eq!(response.status(), StatusCode::OK);
            assert_eq!(response.headers()["hx-redirect"], expected, "{current:?}");
        }
    }

    /// web-api.md List pages, Value and Malformed.
    #[test]
    fn page_numbers_are_digits_only_from_1() {
        for (text, want) in [
            ("", Some(1)),
            ("1", Some(1)),
            ("007", Some(7)),
            ("4294967295", Some(u32::MAX)),
            ("999999999999", Some(u32::MAX)),
            ("0", None),
            ("00", None),
            ("-1", None),
            ("+1", None),
            (" 1", None),
            ("1.5", None),
            ("x", None),
        ] {
            assert_eq!(parse_page(text), want, "{text:?}");
        }
        assert_eq!(
            page_input(3, Some("x".to_owned()), Some("desc".to_owned())),
            PageInput {
                limit: Some("x".to_owned()),
                offset: None,
                page: Some(3),
                order: Some("desc".to_owned()),
            }
        );
        assert_eq!(page_input(1, None, None), PageInput::default());
    }

    /// web-api.md List pages, Writes: tables.
    #[test]
    fn a_deletion_reloads_only_the_list_shown() {
        for (current, refreshed) in [
            (
                Some("https://planner.example/projects/a/sprints?page=2"),
                true,
            ),
            (Some("https://planner.example/projects/a/sprints/3"), false),
            (Some("https://evil.example/projects/a/sprints"), false),
            (None, true),
        ] {
            let pairs: Vec<_> = current
                .map(|url| (&HX_CURRENT_URL, url))
                .into_iter()
                .collect();
            let response = deleted_from(&public(), &headers(&pairs), "/projects/a/sprints");
            assert_eq!(response.status(), StatusCode::OK);
            assert_eq!(
                response.headers().contains_key("hx-refresh"),
                refreshed,
                "{current:?}"
            );
            // Without the header, a form or a change is not known to be of the list.
            assert_eq!(
                is_from_list(&public(), &headers(&pairs), "/projects/a/sprints"),
                refreshed && current.is_some(),
                "{current:?}"
            );
        }
    }

    /// FR-SPR-044, FR-PLT-032: the canonical address is answered, any other sent to it.
    #[test]
    fn a_filtered_list_is_shown_at_its_canonical_address() {
        use crate::filter::{ListField, ListQuery};

        let shown = ResultPage {
            items: vec![0_u8],
            total: 60,
            limit: 50,
            offset: 0,
            order: None,
        };
        let filter = ListQuery::of(ListField::STATE, Some("active"), Some("a b"));
        for (page, query, want) in [
            (1, "state=active&search=a%20b", None),
            (2, "state=active&search=a%20b&page=2", None),
            (1, "search=a+b&state=active", Some("")),
            (9, "state=active&search=a%20b&page=9", Some("&page=2")),
        ] {
            let uri: Uri = format!("/projects/a/sprints?{query}").parse().expect("uri");
            let answer = ListRequest::new(page, None, None).canonical(
                &uri,
                "/projects/a/sprints",
                filter,
                &shown,
            );
            let location = answer.map(|r| r.headers()[header::LOCATION].clone());
            let want =
                want.map(|rest| format!("/projects/a/sprints?state=active&search=a%20b{rest}"));
            assert_eq!(
                location.as_ref().map(|l| l.to_str().expect("text")),
                want.as_deref(),
                "{query}"
            );
        }
    }

    #[test]
    fn fields_keep_order_and_repetition() {
        let fields = Fields(vec![
            ("tag".into(), "3".into()),
            ("name".into(), "B".into()),
            ("tag".into(), "1".into()),
        ]);
        assert_eq!(fields.get("tag"), Some("3"));
        assert_eq!(fields.all("tag").collect::<Vec<_>>(), ["3", "1"]);
        assert_eq!(fields.text("name").as_deref(), Some("B"));
        assert_eq!(fields.get("x"), None);
    }

    #[test]
    fn errors_render_by_request_kind() {
        let error = |htmx| {
            WebError::presentation(PresentationCode::CsrfRejected, RequestId::generate(), htmx)
                .into_response()
        };
        let fragment = error(true);
        assert_eq!(fragment.status(), StatusCode::FORBIDDEN);
        assert_eq!(fragment.headers()["hx-retarget"], "#errors");
        let page = error(false);
        assert_eq!(page.status(), StatusCode::FORBIDDEN);
        assert!(page.headers().get("hx-retarget").is_none());
    }
}
