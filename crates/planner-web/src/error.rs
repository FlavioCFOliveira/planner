//! Problem details and the HTTP status of errors (web-api.md W2, Errors, Status mapping;
//! layered-architecture.md LA13, LA33).
//!
//! * A [`BusinessError`] takes the status that web-api.md Status mapping gives its `code`,
//!   otherwise the status of its kind ([`status_of`]). The presentation layer never raises a
//!   business-rule code (LA13).
//! * The presentation layer raises only the codes of its own HTTP protocol mechanisms (LA23):
//!   [`PresentationCode`].
//! * `/api/v1` answers an error with a [`Problem`] as `application/problem+json`, with the P7
//!   request id ([`ApiError`]). The WEBSITE uses the same status for its error fragment
//!   ([`status_of`], [`PresentationCode::status`]).
//! * `Retry-After: 1` on the 503 of `RETRY_EXHAUSTED` and `POOL_EXHAUSTED`; a 429 carries the
//!   seconds of P2; `PROCESSING_TIMEOUT` carries none.

use std::borrow::Cow;

use axum::Json;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use planner_api_types::problem::{
    Problem, ProblemBulkFailure, ProblemFieldError, ProblemFilterValue,
};
use planner_business_contracts::error::{
    BulkFailure, BusinessError, Code, ErrorExtension, ErrorKind,
};

use crate::http::p2_rate_limit::RateLimited;
use crate::http::p7_request_id::RequestId;

/// The media type of problem details (RFC 9457 §3).
pub const PROBLEM_JSON: &str = "application/problem+json";

/// The status of a kind (layered-architecture.md Contracts; LA33).
#[must_use]
pub const fn status_of_kind(kind: ErrorKind) -> StatusCode {
    match kind {
        ErrorKind::Validation => StatusCode::BAD_REQUEST,
        ErrorKind::NotFound => StatusCode::NOT_FOUND,
        ErrorKind::Conflict => StatusCode::CONFLICT,
        ErrorKind::Forbidden => StatusCode::FORBIDDEN,
        ErrorKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        ErrorKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
        ErrorKind::Internal => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

/// The status that web-api.md Status mapping gives `code`; `None` for a code that table does
/// not list, whose status is then its kind's (LA33).
///
/// Business-rule codes take 409, the row "Business-rule refusal"; `SPR_HAS_ITEMS` and
/// `REL_HAS_ITEMS` are also the codes of the row of a referenced row. `CSRF_REJECTED` is not
/// in the table: its kind gives 403 (security.md, CSRF).
#[must_use]
pub const fn status_of_code(code: Code) -> Option<StatusCode> {
    Some(match code {
        Code::ValidationFailed
        | Code::ImageTooLarge
        | Code::AuthLoginInvalid
        | Code::AuthRequestInvalid
        | Code::AuthClientInvalid
        | Code::AuthCodeInvalid
        | Code::AuthCodeExpired
        | Code::AuthPkceMismatch
        | Code::RefreshInvalid
        | Code::RefreshReused
        | Code::RefreshExpired => StatusCode::BAD_REQUEST,
        Code::TokenMissing
        | Code::TokenInvalid
        | Code::TokenExpired
        | Code::TokenRevoked
        | Code::DeviceMismatch => StatusCode::UNAUTHORIZED,
        Code::Forbidden | Code::IdnDeactivated => StatusCode::FORBIDDEN,
        Code::NotFound | Code::IdnNoPhoto => StatusCode::NOT_FOUND,
        Code::ReferenceNotFound => StatusCode::UNPROCESSABLE_ENTITY,
        Code::AuthIdpUnavailable | Code::RetryExhausted | Code::PoolExhausted => {
            StatusCode::SERVICE_UNAVAILABLE
        }
        Code::IdSpaceExhausted | Code::Internal => StatusCode::INTERNAL_SERVER_ERROR,
        Code::CsrfRejected => return None,
        Code::Duplicate
        | Code::InUse
        | Code::ClsOpenChildren
        | Code::ClsBlockedByOpenIssue
        | Code::ClsParentClosed
        | Code::ClsBlocksClosedItem
        | Code::ClsLinkToClosedItem
        | Code::ClsNewParentClosed
        | Code::ClsReopenFrozen
        | Code::ClsAlreadyClosed
        | Code::ClsNotClosed
        | Code::WiKindImmutable
        | Code::WiParentNotAllowed
        | Code::WiBlockerNotIssue
        | Code::WiSelfBlock
        | Code::WiLinkExists
        | Code::WiBlockingCycle
        | Code::WiDeleteFrozen
        | Code::WiAssigneeIneligible
        | Code::SprInvalidTransition
        | Code::SprAlreadyActive
        | Code::SprOpenItems
        | Code::SprKindNotAllowed
        | Code::SprNameTaken
        | Code::SprAssignmentFrozen
        | Code::SprHasItems
        | Code::SprFrozen
        | Code::SprDeleteClosed
        | Code::RelOpenItems
        | Code::RelKindNotAllowed
        | Code::RelNameTaken
        | Code::RelUnrelease
        | Code::RelAssignmentFrozen
        | Code::RelHasItems
        | Code::RelDateInFuture
        | Code::RelFrozen
        | Code::RelDeleteReleased
        | Code::TagAlreadyApplied
        | Code::TagDuplicate
        | Code::TagNameConflict
        | Code::KbnDuplicateColumn
        | Code::KbnNameTaken
        | Code::KbnTooManyColumns
        | Code::KbnBoardChanged
        | Code::KbnPositionExhausted
        | Code::AccAlreadyMember
        | Code::AccLastOwner
        | Code::AccLastAdmin
        | Code::AccNoProfile
        | Code::AccUserDeactivated
        | Code::AccUserAmbiguous
        | Code::IdnAlreadyDeactivated
        | Code::IdnNotDeactivated
        | Code::AuthAlreadyRevoked
        | Code::KbnSourceAmbiguous
        | Code::KbnCardNotOnBoard
        | Code::SprBulkRefused
        | Code::RelBulkRefused
        | Code::SprNotAssigned
        | Code::RelNotAssigned
        | Code::Repeated => StatusCode::CONFLICT,
    })
}

/// The status of `error`: the status of its `code` where web-api.md Status mapping fixes one,
/// otherwise the status of its kind (LA33).
#[must_use]
pub fn status_of(error: &BusinessError) -> StatusCode {
    status_of_code(error.code()).unwrap_or_else(|| status_of_kind(error.kind()))
}

/// The `Retry-After` seconds of `error`: 1 for `RETRY_EXHAUSTED` and `POOL_EXHAUSTED`
/// (web-api.md Status mapping).
#[must_use]
pub fn retry_after_of(error: &BusinessError) -> Option<u64> {
    matches!(error.code(), Code::RetryExhausted | Code::PoolExhausted).then_some(1)
}

/// The codes the presentation layer raises itself, one per refusal of its HTTP protocol
/// mechanisms (LA23; web-api.md Status mapping).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PresentationCode {
    /// P6: malformed JSON, unknown member, parameter that does not parse (400).
    InvalidRequest,
    /// P6: no `Authorization` header on an `/api/v1` request (401).
    TokenMissing,
    /// P6: an `Authorization` header that is not `Bearer <b64token>` (401).
    TokenInvalid,
    /// P3: a token request not received over HTTPS (403).
    HttpsRequired,
    /// P2: a rate-limit bucket refused the request (429).
    RateLimited,
    /// P4: the `Origin` check of a state-changing WEBSITE request failed (403).
    CsrfRejected,
    /// P5: the request body is over the route's limit (413).
    PayloadTooLarge,
    /// P5: the body is incomplete when the 30 s timer expires (408).
    RequestTimeout,
    /// P5: the body is complete, the response not ready when the 30 s timer expires (503).
    ProcessingTimeout,
}

impl PresentationCode {
    /// Every presentation code, in declaration order.
    pub const ALL: &[Self] = &[
        Self::InvalidRequest,
        Self::TokenMissing,
        Self::TokenInvalid,
        Self::HttpsRequired,
        Self::RateLimited,
        Self::CsrfRejected,
        Self::PayloadTooLarge,
        Self::RequestTimeout,
        Self::ProcessingTimeout,
    ];

    /// The literal of the code (web-api.md W2).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InvalidRequest => "INVALID_REQUEST",
            Self::TokenMissing => "TOKEN_MISSING",
            Self::TokenInvalid => "TOKEN_INVALID",
            Self::HttpsRequired => "HTTPS_REQUIRED",
            Self::RateLimited => "RATE_LIMITED",
            Self::CsrfRejected => "CSRF_REJECTED",
            Self::PayloadTooLarge => "PAYLOAD_TOO_LARGE",
            Self::RequestTimeout => "REQUEST_TIMEOUT",
            Self::ProcessingTimeout => "PROCESSING_TIMEOUT",
        }
    }

    /// The status of the code (web-api.md Status mapping; security.md, CSRF).
    #[must_use]
    pub const fn status(self) -> StatusCode {
        match self {
            Self::InvalidRequest => StatusCode::BAD_REQUEST,
            Self::TokenMissing | Self::TokenInvalid => StatusCode::UNAUTHORIZED,
            Self::HttpsRequired | Self::CsrfRejected => StatusCode::FORBIDDEN,
            Self::RateLimited => StatusCode::TOO_MANY_REQUESTS,
            Self::PayloadTooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            Self::RequestTimeout => StatusCode::REQUEST_TIMEOUT,
            Self::ProcessingTimeout => StatusCode::SERVICE_UNAVAILABLE,
        }
    }

    /// The default `detail`, one human sentence.
    #[must_use]
    pub const fn default_detail(self) -> &'static str {
        match self {
            Self::InvalidRequest => "The request is malformed.",
            Self::TokenMissing => "The request carries no Authorization header.",
            Self::TokenInvalid => "The Authorization header is not a Bearer token.",
            Self::HttpsRequired => "Token requests must be sent over HTTPS.",
            Self::RateLimited => "Too many requests; retry after the time given.",
            Self::CsrfRejected => "The request origin is not allowed.",
            Self::PayloadTooLarge => "The request body is larger than this route accepts.",
            Self::RequestTimeout => "The request body was not received in time.",
            Self::ProcessingTimeout => "The response was not ready in time.",
        }
    }
}

/// A refusal by an HTTP protocol mechanism (LA23): its code, `detail` and, for 429, the
/// `Retry-After` seconds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresentationRefusal {
    /// The code.
    pub code: PresentationCode,
    /// One human sentence.
    pub detail: Cow<'static, str>,
    /// The `Retry-After` seconds.
    pub retry_after: Option<u64>,
}

impl PresentationRefusal {
    /// A refusal with the code's default `detail`.
    #[must_use]
    pub const fn new(code: PresentationCode) -> Self {
        Self {
            code,
            detail: Cow::Borrowed(code.default_detail()),
            retry_after: None,
        }
    }

    /// The same refusal with `detail`.
    #[must_use]
    pub fn with_detail(mut self, detail: impl Into<Cow<'static, str>>) -> Self {
        self.detail = detail.into();
        self
    }
}

impl From<PresentationCode> for PresentationRefusal {
    fn from(code: PresentationCode) -> Self {
        Self::new(code)
    }
}

impl From<RateLimited> for PresentationRefusal {
    fn from(refusal: RateLimited) -> Self {
        Self {
            retry_after: Some(refusal.retry_after_secs),
            ..Self::new(PresentationCode::RateLimited)
        }
    }
}

/// What an [`ApiError`] reports.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Source {
    Business(BusinessError),
    Presentation(PresentationRefusal),
}

/// An `/api/v1` error: answered as problem details with the request id (web-api.md Errors).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiError {
    source: Source,
    request_id: RequestId,
}

impl ApiError {
    /// The error of a business operation.
    #[must_use]
    pub const fn business(error: BusinessError, request_id: RequestId) -> Self {
        Self {
            source: Source::Business(error),
            request_id,
        }
    }

    /// A refusal by an HTTP protocol mechanism.
    #[must_use]
    pub fn presentation(refusal: impl Into<PresentationRefusal>, request_id: RequestId) -> Self {
        Self {
            source: Source::Presentation(refusal.into()),
            request_id,
        }
    }

    /// The status of the response.
    #[must_use]
    pub fn status(&self) -> StatusCode {
        match &self.source {
            Source::Business(error) => status_of(error),
            Source::Presentation(refusal) => refusal.code.status(),
        }
    }

    /// The problem details of the response.
    #[must_use]
    pub fn problem(&self) -> Problem {
        let status = self.status();
        let title = status.canonical_reason().unwrap_or_default().to_owned();
        let request_id = self.request_id.as_str().to_owned();
        match &self.source {
            Source::Business(error) => {
                let mut problem = empty_problem(
                    title,
                    status,
                    error.detail().to_owned(),
                    error.code().as_str(),
                    request_id,
                );
                problem.requirement = error.requirement().map(str::to_owned);
                problem.errors = error
                    .errors()
                    .iter()
                    .map(|field| ProblemFieldError {
                        field: field.field.clone().into_owned(),
                        code: field.code.as_str().to_owned(),
                        requirement: field.requirement.to_owned(),
                        value: field.value.clone(),
                        work_items: field.work_items.clone(),
                        duplicates: field.duplicates.clone(),
                        limit: field.limit,
                    })
                    .collect();
                if let Some(extension) = error.extension() {
                    extension_members(&mut problem, extension);
                }
                problem
            }
            Source::Presentation(refusal) => empty_problem(
                title,
                status,
                refusal.detail.clone().into_owned(),
                refusal.code.as_str(),
                request_id,
            ),
        }
    }

    fn retry_after(&self) -> Option<u64> {
        match &self.source {
            Source::Business(error) => retry_after_of(error),
            Source::Presentation(refusal) => refusal.retry_after,
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = self.status();
        let mut response = (status, Json(self.problem())).into_response();
        let headers = response.headers_mut();
        headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(PROBLEM_JSON));
        if let Some(seconds) = self.retry_after() {
            headers.insert(header::RETRY_AFTER, HeaderValue::from(seconds));
        }
        response
    }
}

/// The [`RequestId`] that P7 stored in `extensions`; a fresh one, with an ERROR log, when P7
/// did not run (a wiring defect).
#[must_use]
pub fn request_id_in(extensions: &axum::http::Extensions) -> RequestId {
    extensions.get::<RequestId>().cloned().unwrap_or_else(|| {
        tracing::error!("problem details without the P7 request id");
        RequestId::generate()
    })
}

/// A problem with the W2 members only: no requirement, field errors or extension members.
fn empty_problem(
    title: String,
    status: StatusCode,
    detail: String,
    code: &str,
    request_id: String,
) -> Problem {
    Problem {
        title,
        status: status.as_u16(),
        detail,
        code: code.to_owned(),
        requirement: None,
        request_id,
        errors: Vec::new(),
        failures: None,
        columns: None,
        child_kind: None,
        allowed_parent_kinds: None,
        open_children: None,
        blocking_issues: None,
        matching_users: None,
        open_items: None,
        active_sprint: None,
        parent: None,
        closed_items: None,
        closed_sprint: None,
        released_release: None,
        assigned_items: None,
        current_role: None,
        caller_role: None,
        required_role: None,
        user_id: None,
        filter_value: None,
        missing_tags: None,
        conflicting_tags: None,
        conflicting_items: None,
    }
}

/// One `failures` entry: `closed_sprint` on a `SPR_ASSIGNMENT_FROZEN` entry and
/// `released_release` on a `REL_ASSIGNMENT_FROZEN` one, each always present there (`null`
/// for an assignment to a frozen target) and absent from every other entry (web-api.md Bulk
/// assignment; FR-SPR-020, FR-REL-015).
fn bulk_failure(failure: &BulkFailure) -> ProblemBulkFailure {
    ProblemBulkFailure {
        wiid: failure.wiid,
        code: failure.code.as_str().to_owned(),
        requirement: failure.requirement.to_owned(),
        closed_sprint: (failure.code == Code::SprAssignmentFrozen).then_some(failure.frozen_source),
        released_release: (failure.code == Code::RelAssignmentFrozen)
            .then_some(failure.frozen_source),
    }
}

/// Sets on `problem` the extension members of `extension`, each on its own problem only
/// (web-api.md Errors, W16).
fn extension_members(problem: &mut Problem, extension: &ErrorExtension) {
    match extension {
        ErrorExtension::Failures(failures) => {
            problem.failures = Some(failures.iter().map(bulk_failure).collect());
        }
        ErrorExtension::Columns(columns) => {
            problem.columns = Some(
                columns
                    .iter()
                    .map(crate::api::convert::board_column)
                    .collect(),
            );
        }
        ErrorExtension::ParentNotAllowed {
            child_kind,
            allowed_parent_kinds,
        } => {
            problem.child_kind = Some(child_kind.as_db_str().to_owned());
            problem.allowed_parent_kinds = Some(
                allowed_parent_kinds
                    .iter()
                    .map(|kind| kind.as_db_str().to_owned())
                    .collect(),
            );
        }
        ErrorExtension::OpenChildren(ids) => problem.open_children = Some(ids.clone()),
        ErrorExtension::BlockingIssues(ids) => problem.blocking_issues = Some(ids.clone()),
        ErrorExtension::MatchingUsers(ids) => problem.matching_users = Some(ids.clone()),
        ErrorExtension::OpenItems(ids) => problem.open_items = Some(ids.clone()),
        ErrorExtension::ActiveSprint(id) => problem.active_sprint = Some(*id),
        ErrorExtension::Parent(id) => problem.parent = Some(*id),
        ErrorExtension::ClosedItems(ids) => problem.closed_items = Some(ids.clone()),
        ErrorExtension::Frozen {
            closed_sprint,
            released_release,
        } => {
            problem.closed_sprint = Some(*closed_sprint);
            problem.released_release = Some(*released_release);
        }
        ErrorExtension::ClosedSprint(id) => problem.closed_sprint = Some(*id),
        ErrorExtension::ReleasedRelease(id) => problem.released_release = Some(*id),
        ErrorExtension::AssignedItems(ids) => problem.assigned_items = Some(ids.clone()),
        ErrorExtension::CurrentRole(role) => {
            problem.current_role = Some(role.as_db_str().to_owned());
        }
        ErrorExtension::RoleRefusal {
            caller_role,
            required_role,
        } => {
            problem.caller_role = Some(caller_role.map(|role| role.as_db_str().to_owned()));
            problem.required_role = Some(required_role.as_db_str().to_owned());
        }
        ErrorExtension::UserId(id) => problem.user_id = Some(*id),
        ErrorExtension::FilterValue { field, value } => {
            problem.filter_value = Some(ProblemFilterValue {
                field: (*field).to_owned(),
                value: value.clone(),
            });
        }
        ErrorExtension::MissingTags(ids) => problem.missing_tags = Some(ids.clone()),
        ErrorExtension::ConflictingTags(names) => problem.conflicting_tags = Some(names.clone()),
        ErrorExtension::ConflictingItems(ids) => problem.conflicting_items = Some(ids.clone()),
        // The bulk edit is no operation of the WEB API (FR-VIEW-064).
        ErrorExtension::MissingReference { .. } => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use planner_business_contracts::error::{FieldCode, FieldError};

    fn id() -> RequestId {
        RequestId::generate()
    }

    #[test]
    fn code_first_then_kind() {
        let reference = BusinessError::new(ErrorKind::Conflict, Code::ReferenceNotFound, "x");
        assert_eq!(status_of(&reference), StatusCode::UNPROCESSABLE_ENTITY);
        let image = BusinessError::new(ErrorKind::Validation, Code::ImageTooLarge, "x");
        assert_eq!(status_of(&image), StatusCode::BAD_REQUEST);
        let deactivated = BusinessError::new(ErrorKind::Forbidden, Code::IdnDeactivated, "x");
        assert_eq!(status_of(&deactivated), StatusCode::FORBIDDEN);
        let idp = BusinessError::new(ErrorKind::Unavailable, Code::AuthIdpUnavailable, "x");
        assert_eq!(status_of(&idp), StatusCode::SERVICE_UNAVAILABLE);
        let rule = BusinessError::new(ErrorKind::Conflict, Code::ClsOpenChildren, "x");
        assert_eq!(status_of(&rule), StatusCode::CONFLICT);
        let csrf = BusinessError::new(ErrorKind::Forbidden, Code::CsrfRejected, "x");
        assert_eq!(status_of(&csrf), StatusCode::FORBIDDEN);
    }

    #[test]
    fn every_code_has_a_status() {
        for &code in Code::ALL {
            for kind in [ErrorKind::Validation, ErrorKind::Internal] {
                let status = status_of(&BusinessError::new(kind, code, "x"));
                assert!(
                    status.is_client_error() || status.is_server_error(),
                    "{code}"
                );
            }
        }
    }

    #[test]
    fn validation_problem_has_its_errors_and_no_retry_after() {
        let error = BusinessError::validation(
            "The page size is too large.",
            vec![FieldError::new(
                "limit",
                FieldCode::OutOfRange,
                "FR-PLT-024",
            )],
        );
        let api = ApiError::business(error, id());
        let problem = api.problem();
        assert_eq!(problem.status, 400);
        assert_eq!(problem.title, "Bad Request");
        assert_eq!(problem.code, "VALIDATION_FAILED");
        assert_eq!(problem.errors.len(), 1);
        assert_eq!(problem.errors[0].field, "limit");
        assert_eq!(problem.errors[0].code, "OUT_OF_RANGE");
        assert_eq!(problem.errors[0].requirement, "FR-PLT-024");
        let response = api.into_response();
        assert_eq!(response.headers()[header::CONTENT_TYPE], PROBLEM_JSON);
        assert!(response.headers().get(header::RETRY_AFTER).is_none());
    }

    #[test]
    fn retry_after_on_retry_and_pool_exhaustion_and_rate_limit_only() {
        for code in [Code::RetryExhausted, Code::PoolExhausted] {
            let error = BusinessError::new(ErrorKind::Unavailable, code, "x");
            let response = ApiError::business(error, id()).into_response();
            assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
            assert_eq!(response.headers()[header::RETRY_AFTER], "1");
        }
        let idp = BusinessError::new(ErrorKind::Unavailable, Code::AuthIdpUnavailable, "x");
        let response = ApiError::business(idp, id()).into_response();
        assert!(response.headers().get(header::RETRY_AFTER).is_none());
        let response =
            ApiError::presentation(PresentationCode::ProcessingTimeout, id()).into_response();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert!(response.headers().get(header::RETRY_AFTER).is_none());
        let limited = RateLimited {
            retry_after_secs: 12,
        };
        let response = ApiError::presentation(limited, id()).into_response();
        assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(response.headers()[header::RETRY_AFTER], "12");
    }

    #[test]
    fn presentation_codes_and_statuses() {
        let expected = [
            ("INVALID_REQUEST", 400),
            ("TOKEN_MISSING", 401),
            ("TOKEN_INVALID", 401),
            ("HTTPS_REQUIRED", 403),
            ("RATE_LIMITED", 429),
            ("CSRF_REJECTED", 403),
            ("PAYLOAD_TOO_LARGE", 413),
            ("REQUEST_TIMEOUT", 408),
            ("PROCESSING_TIMEOUT", 503),
        ];
        assert_eq!(PresentationCode::ALL.len(), expected.len());
        for (code, (literal, status)) in PresentationCode::ALL.iter().zip(expected) {
            assert_eq!(code.as_str(), literal);
            assert_eq!(code.status().as_u16(), status);
        }
    }

    /// web-api.md Errors (W16) and Status mapping: the extension members of FR-WI-016,
    /// FR-CLS-001 and FR-CLI-020 on their problems only; `IDN_NO_PHOTO` 404 (FR-IDN-032) and
    /// `ACC_USER_AMBIGUOUS` 409.
    #[test]
    fn w16_extension_members_and_new_code_statuses() {
        use planner_domain::enums::WorkItemKind;
        let parent = BusinessError::new(ErrorKind::Conflict, Code::WiParentNotAllowed, "x")
            .with_extension(ErrorExtension::ParentNotAllowed {
                child_kind: WorkItemKind::Task,
                allowed_parent_kinds: WorkItemKind::Task.allowed_parent_kinds(),
            });
        let json = serde_json::to_value(ApiError::business(parent, id()).problem()).unwrap();
        assert_eq!(json["child_kind"], "task");
        assert_eq!(
            json["allowed_parent_kinds"],
            serde_json::json!(["userstory", "defect", "refactoring", "spike"])
        );
        let none = BusinessError::new(ErrorKind::Conflict, Code::WiParentNotAllowed, "x")
            .with_extension(ErrorExtension::ParentNotAllowed {
                child_kind: WorkItemKind::Defect,
                allowed_parent_kinds: Vec::new(),
            });
        let json = serde_json::to_value(ApiError::business(none, id()).problem()).unwrap();
        assert_eq!(json["allowed_parent_kinds"], serde_json::json!([]));
        for (extension, member) in [
            (ErrorExtension::OpenChildren(vec![4, 5]), "open_children"),
            (
                ErrorExtension::BlockingIssues(vec![7, 8]),
                "blocking_issues",
            ),
            (ErrorExtension::MatchingUsers(vec![4, 9]), "matching_users"),
        ] {
            let expected = match &extension {
                ErrorExtension::OpenChildren(ids)
                | ErrorExtension::BlockingIssues(ids)
                | ErrorExtension::MatchingUsers(ids) => serde_json::json!(ids),
                _ => unreachable!(),
            };
            let error = BusinessError::new(ErrorKind::Conflict, Code::ClsOpenChildren, "x")
                .with_extension(extension);
            let json = serde_json::to_value(ApiError::business(error, id()).problem()).unwrap();
            assert_eq!(json[member], expected, "{member}");
            let others = [
                "open_children",
                "blocking_issues",
                "matching_users",
                "child_kind",
                "allowed_parent_kinds",
            ];
            for other in others.iter().filter(|o| **o != member) {
                assert!(json.get(*other).is_none(), "{other} on {member}");
            }
        }
        let photo = BusinessError::new(ErrorKind::NotFound, Code::IdnNoPhoto, "x");
        assert_eq!(status_of(&photo), StatusCode::NOT_FOUND);
        let ambiguous = BusinessError::new(ErrorKind::Conflict, Code::AccUserAmbiguous, "x");
        assert_eq!(status_of(&ambiguous), StatusCode::CONFLICT);
    }

    /// Every extension member of web-api.md Errors outside `errors`.
    const EXTENSION_MEMBERS: [&str; 20] = [
        "open_items",
        "active_sprint",
        "parent",
        "closed_items",
        "closed_sprint",
        "released_release",
        "caller_role",
        "required_role",
        "user_id",
        "open_children",
        "blocking_issues",
        "matching_users",
        "child_kind",
        "allowed_parent_kinds",
        "assigned_items",
        "current_role",
        "failures",
        "columns",
        "conflicting_tags",
        "conflicting_items",
    ];

    /// Asserts the problem of a refusal carrying `extension` has exactly the members of
    /// `expected`, with their values, and none of the other extension members.
    fn assert_members_only(extension: ErrorExtension, expected: &serde_json::Value) {
        let error = BusinessError::new(ErrorKind::Conflict, Code::ClsReopenFrozen, "x")
            .with_extension(extension);
        let json = serde_json::to_value(ApiError::business(error, id()).problem()).unwrap();
        let expected = expected.as_object().unwrap();
        for member in EXTENSION_MEMBERS {
            match expected.get(member) {
                Some(value) => assert_eq!(&json[member], value, "{member}"),
                None => assert!(json.get(member).is_none(), "{member} in {json}"),
            }
        }
    }

    /// web-api.md Errors, members of 2026-12-09 for FR-WI-024, FR-SPR-020, FR-SPR-021,
    /// FR-REL-015, FR-REL-016 and FR-ACC-025, each on its problem only; `failures` and `columns`
    /// present as `[]` when empty; a bulk entry carries `closed_sprint` on
    /// `SPR_ASSIGNMENT_FROZEN` and `released_release` on `REL_ASSIGNMENT_FROZEN` only.
    #[test]
    fn members_of_2026_12_09_second_batch_on_their_problems_only() {
        use planner_domain::enums::Role;
        let cases = [
            (
                ErrorExtension::Frozen {
                    closed_sprint: None,
                    released_release: Some(4),
                },
                serde_json::json!({"closed_sprint": null, "released_release": 4}),
            ),
            (
                ErrorExtension::ClosedSprint(None),
                serde_json::json!({"closed_sprint": null}),
            ),
            (
                ErrorExtension::ClosedSprint(Some(3)),
                serde_json::json!({"closed_sprint": 3}),
            ),
            (
                ErrorExtension::ReleasedRelease(Some(3)),
                serde_json::json!({"released_release": 3}),
            ),
            (
                ErrorExtension::AssignedItems(vec![4, 5]),
                serde_json::json!({"assigned_items": [4, 5]}),
            ),
            (
                ErrorExtension::CurrentRole(Role::Viewer),
                serde_json::json!({"current_role": "viewer"}),
            ),
            (
                ErrorExtension::ConflictingTags(vec!["a".to_owned(), "a::b".to_owned()]),
                serde_json::json!({"conflicting_tags": ["a", "a::b"]}),
            ),
            (
                ErrorExtension::ConflictingItems(vec![7, 9]),
                serde_json::json!({"conflicting_items": [7, 9]}),
            ),
            (
                ErrorExtension::Failures(Vec::new()),
                serde_json::json!({"failures": []}),
            ),
            (
                ErrorExtension::Columns(Vec::new()),
                serde_json::json!({"columns": []}),
            ),
            (
                ErrorExtension::Failures(vec![
                    BulkFailure {
                        wiid: 7,
                        code: Code::SprAssignmentFrozen,
                        requirement: "FR-SPR-020",
                        frozen_source: None,
                    },
                    BulkFailure {
                        wiid: 8,
                        code: Code::RelAssignmentFrozen,
                        requirement: "FR-REL-015",
                        frozen_source: Some(2),
                    },
                    BulkFailure {
                        wiid: 9,
                        code: Code::NotFound,
                        requirement: "FR-SPR-027",
                        frozen_source: None,
                    },
                ]),
                serde_json::json!({"failures": [
                    {"wiid": 7, "code": "SPR_ASSIGNMENT_FROZEN", "requirement": "FR-SPR-020", "closed_sprint": null},
                    {"wiid": 8, "code": "REL_ASSIGNMENT_FROZEN", "requirement": "FR-REL-015", "released_release": 2},
                    {"wiid": 9, "code": "NOT_FOUND", "requirement": "FR-SPR-027"}
                ]}),
            ),
        ];
        for (extension, expected) in cases {
            assert_members_only(extension, &expected);
        }
    }

    /// web-api.md Errors, members of 2026-12-09: each on its problem only; `closed_sprint` and
    /// `released_release` both present, `null` for the one that does not apply (FR-CLS-006);
    /// `caller_role` `null` without a role (FR-ACC-024); `work_items` and `duplicates` in the
    /// `errors` entries (FR-KBN-025, FR-KBN-031).
    #[test]
    fn members_of_2026_12_09_on_their_problems_only() {
        use planner_business_contracts::error::{FieldCode, FieldError};
        use planner_domain::enums::Role;
        let cases = [
            (
                ErrorExtension::OpenItems(vec![4, 5]),
                serde_json::json!({"open_items": [4, 5]}),
            ),
            (
                ErrorExtension::ActiveSprint(3),
                serde_json::json!({"active_sprint": 3}),
            ),
            (
                ErrorExtension::Parent(10),
                serde_json::json!({"parent": 10}),
            ),
            (
                ErrorExtension::ClosedItems(vec![21, 22]),
                serde_json::json!({"closed_items": [21, 22]}),
            ),
            (
                ErrorExtension::Frozen {
                    closed_sprint: Some(2),
                    released_release: None,
                },
                serde_json::json!({"closed_sprint": 2, "released_release": null}),
            ),
            (
                ErrorExtension::RoleRefusal {
                    caller_role: None,
                    required_role: Role::Member,
                },
                serde_json::json!({"caller_role": null, "required_role": "member"}),
            ),
            (
                ErrorExtension::RoleRefusal {
                    caller_role: Some(Role::Viewer),
                    required_role: Role::Member,
                },
                serde_json::json!({"caller_role": "viewer", "required_role": "member"}),
            ),
            (
                ErrorExtension::UserId(35),
                serde_json::json!({"user_id": 35}),
            ),
        ];
        for (extension, expected) in cases {
            assert_members_only(extension, &expected);
        }
        let error = BusinessError::validation(
            "x",
            vec![
                FieldError::new("wiid", FieldCode::NotInColumn, "FR-KBN-025")
                    .with_work_items([8, 7, 8]),
                FieldError::new("wiid", FieldCode::Repeated, "FR-KBN-025").with_duplicates([3]),
            ],
        );
        let json = serde_json::to_value(ApiError::business(error, id()).problem()).unwrap();
        assert_eq!(
            json["errors"],
            serde_json::json!([
                {"field": "wiid", "code": "NOT_IN_COLUMN", "requirement": "FR-KBN-025", "work_items": [7, 8]},
                {"field": "wiid", "code": "REPEATED", "requirement": "FR-KBN-025", "duplicates": [3]}
            ])
        );
    }

    #[test]
    fn the_problem_carries_the_request_id_and_requirement() {
        let request_id = id();
        let error = BusinessError::new(ErrorKind::Conflict, Code::SprOpenItems, "Open items.")
            .with_requirement("FR-SPR-009");
        let problem = ApiError::business(error, request_id.clone()).problem();
        assert_eq!(problem.request_id, request_id.as_str());
        assert_eq!(problem.requirement.as_deref(), Some("FR-SPR-009"));
        assert_eq!(problem.detail, "Open items.");
    }
}
