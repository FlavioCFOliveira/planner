//! `IAuthenticationService`: contract of the authentication business unit (layered-architecture.md#business-units).
//!
//! functional-spec/cli-authentication.md and WEBSITE sessions:
//! authenticate a session (with its CSRF token for state-changing requests) or a token, issue,
//! list and revoke tokens, logout.
//!
//! The presentation layer extracts the raw credentials (cookie value, `Authorization: Bearer`
//! value, `X-Device-Id`, CSRF field or header) and hands them over unchanged; every check on
//! them is here (layered-architecture.md, Layer boundaries; LA23).

use planner_domain::ids::TokenId;
use planner_domain::values::TokenSecret;

use crate::caller::Caller;
use crate::dto::{
    CallerContext, PageInput, ResultPage, TokenIssueChoices, TokenIssueInput, TokenView,
};
use crate::error::BusinessError;

/// The authentication unit (layered-architecture.md, Business units).
///
/// Token operations are WEBSITE-only (FR-AUTH-017): they are refused for a token `Caller`
/// (FR-AUTH-024).
pub trait IAuthenticationService: Send + Sync {
    /// Authenticates the session of a WEBSITE request that changes no state, from the raw
    /// session cookie value: looks it up, deletes it when either timeout has passed, touches
    /// `lastseendt` otherwise (security.md SE2, Website sessions). Returns the session `Caller`
    /// with its [`CallerContext`]; `None` when the request carries no valid session, which the
    /// presentation layer answers as an unauthenticated request (security.md, Website
    /// sessions).
    fn authenticate_session(
        &self,
        session_cookie: Option<&str>,
    ) -> impl Future<Output = Result<Option<(Caller, CallerContext)>, BusinessError>> + Send;

    /// As [`IAuthenticationService::authenticate_session`], for a state-changing WEBSITE
    /// request (`POST`, `PUT`, `PATCH`, `DELETE`): also compares, in constant time, the
    /// synchronizer token from the form field `csrf_token` or the header `X-CSRF-Token` with
    /// the session's, and refuses a missing or different one with `CSRF_REJECTED` (security.md
    /// SE3, CSRF, step 2).
    fn authenticate_session_write(
        &self,
        session_cookie: Option<&str>,
        csrf_token: Option<&str>,
    ) -> impl Future<Output = Result<Option<(Caller, CallerContext)>, BusinessError>> + Send;

    /// Authenticates an `/api/v1` request from the secret of its `Authorization: Bearer`
    /// header and its `X-Device-Id`: refuses a missing, unknown, revoked or expired token and a
    /// device mismatch with `TOKEN_MISSING`, `TOKEN_INVALID`, `TOKEN_REVOKED`, `TOKEN_EXPIRED`
    /// or `DEVICE_MISMATCH` (FR-AUTH-010, FR-AUTH-011, FR-AUTH-014, FR-AUTH-026, NFR-SEC-001;
    /// security.md, CLI tokens). A header that is not of the `Bearer` scheme is refused by the
    /// presentation layer before this call (P6).
    fn authenticate_token(
        &self,
        bearer: Option<&str>,
        device_id: Option<&str>,
    ) -> impl Future<Output = Result<Caller, BusinessError>> + Send;

    /// Ends the caller's session: deletes its row (security.md, Website sessions, Logout).
    /// Session only. `POST /auth/logout`.
    fn logout(&self, caller: &Caller) -> impl Future<Output = Result<(), BusinessError>> + Send;

    /// The caller's tokens, without secret or hash; session only (FR-AUTH-005, FR-AUTH-017,
    /// FR-AUTH-026). `GET /tokens`.
    fn list_tokens(
        &self,
        caller: &Caller,
        page: &PageInput<u32>,
    ) -> impl Future<Output = Result<ResultPage<TokenView, TokenId>, BusinessError>> + Send;

    /// The projects a token may cover and the default expiry; session only (FR-AUTH-002,
    /// FR-AUTH-006, FR-AUTH-008, FR-AUTH-022). `GET /tokens/new`.
    fn token_issue_choices(
        &self,
        caller: &Caller,
    ) -> impl Future<Output = Result<TokenIssueChoices, BusinessError>> + Send;

    /// Issues a token for a device, with its grants and expiry, and returns its secret, shown
    /// once; refused for a deactivated user; session only (FR-AUTH-001…003, FR-AUTH-006,
    /// FR-AUTH-009, FR-AUTH-017, FR-AUTH-023, FR-AUTH-025, FR-IDN-014; security.md SE4).
    /// `POST /tokens`.
    fn issue_token(
        &self,
        caller: &Caller,
        input: &TokenIssueInput,
    ) -> impl Future<Output = Result<TokenSecret, BusinessError>> + Send;

    /// Revokes one of the caller's tokens; session only (FR-AUTH-004, FR-AUTH-005,
    /// FR-AUTH-017, FR-AUTH-028). `POST /tokens/{id}/revoke`.
    fn revoke_token(
        &self,
        caller: &Caller,
        token_id: u32,
    ) -> impl Future<Output = Result<TokenView, BusinessError>> + Send;
}
