//! `IAuthenticationService`: contract of the authentication business unit (layered-architecture.md#business-units).
//!
//! functional-spec/cli-authentication.md and WEBSITE sessions:
//! authenticate a session (with its CSRF token for state-changing requests) or a token; the CLI
//! login: authorization request, consent, code exchange and refresh (security.md, CLI login);
//! list and revoke tokens, logout, the token's own user and token.
//!
//! The presentation layer extracts the raw credentials (cookie value, `Authorization: Bearer`
//! value, `X-Device-Id`, CSRF field or header) and hands them over unchanged; every check on
//! them is here (layered-architecture.md, Layer boundaries; LA23).

use planner_domain::values::CliDeviceId;

use crate::caller::Caller;
use crate::dto::{
    AuthorizeInput, AuthorizeOutcome, CallerContext, CodeExchangeInput, ConsentOutcome,
    IssuedToken, MeView, PageInput, RefreshInput, ResultPage, TokenView,
};
use crate::error::BusinessError;

/// The authentication unit (layered-architecture.md, Business units).
///
/// The token list, its revocation and the consent are WEBSITE operations: they are refused for
/// a token `Caller` (FR-AUTH-024, FR-AUTH-045). The code exchange and the refresh take no
/// `Caller`: the request carries no bearer credential (web-api.md, Token endpoint).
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
    /// security.md, Request authentication). A credential that is neither an access
    /// credential nor a setup token is refused without a repository call; an access credential
    /// past its 8 hours is `TOKEN_EXPIRED` (FR-AUTH-002). A header that is not of the `Bearer`
    /// scheme is refused by the presentation layer before this call (P6).
    fn authenticate_token(
        &self,
        bearer: Option<&str>,
        device_id: Option<&str>,
    ) -> impl Future<Output = Result<Caller, BusinessError>> + Send;

    /// The device whose login `/oauth/result` announces, from its `device_id` parameter
    /// (FR-AUTH-013, FR-AUTH-057): `AUTH_REQUEST_INVALID` when it is missing or no `DEVICE-ID`.
    fn login_result_device(
        &self,
        device_id: Option<&str>,
    ) -> impl Future<Output = Result<CliDeviceId, BusinessError>> + Send;

    /// Ends the caller's session: deletes its row (security.md, Website sessions, Logout).
    /// Session only. `POST /auth/logout`.
    fn logout(&self, caller: &Caller) -> impl Future<Output = Result<(), BusinessError>> + Send;

    /// The caller's active tokens, without credential or hash; session only (FR-AUTH-005,
    /// FR-AUTH-041, FR-AUTH-044), by id, the newest first when `page` gives no order
    /// (FR-AUTH-072). `GET /tokens`.
    fn list_tokens(
        &self,
        caller: &Caller,
        page: &PageInput,
    ) -> impl Future<Output = Result<ResultPage<TokenView>, BusinessError>> + Send;

    /// Revokes one of the caller's tokens, audited `modify` `token` with the token's
    /// `DEVICE-ID`; session only (FR-AUTH-004, FR-AUTH-005, FR-AUTH-028, FR-AUD-016). Returns
    /// the revoked token's row, with `revoked` true. `POST /tokens/{id}/revoke`.
    fn revoke_token(
        &self,
        caller: &Caller,
        token_id: u32,
    ) -> impl Future<Output = Result<TokenView, BusinessError>> + Send;

    /// Validates an authorization request of the CLI login and returns the consent page, or the
    /// redirect of an `invalid_request` in the loopback mode; session only (FR-AUTH-031,
    /// FR-AUTH-032; security.md, Authorization request, Consent). An invalid `client_id` or
    /// `redirect_uri`, or any invalid parameter in the pasted-code mode, is refused with
    /// `AUTH_REQUEST_INVALID`. `GET /oauth/authorize`.
    fn authorize(
        &self,
        caller: &Caller,
        input: &AuthorizeInput,
    ) -> impl Future<Output = Result<AuthorizeOutcome, BusinessError>> + Send;

    /// The consent decision (`decision` = `approve` or `deny`) on a validated authorization
    /// request: an approval writes one login code, shown once in the hand-back target or the
    /// code page; a refusal writes nothing (FR-AUTH-033, FR-AUTH-035, FR-AUTH-036,
    /// FR-AUTH-052, FR-AUTH-056; security.md, Consent). Session only; the CSRF checks are made
    /// before. `POST /oauth/authorize`.
    fn consent(
        &self,
        caller: &Caller,
        input: &AuthorizeInput,
    ) -> impl Future<Output = Result<ConsentOutcome, BusinessError>> + Send;

    /// The code exchange, `grant_type=authorization_code`: creates the token of the login code
    /// and, for `login`, revokes the replaced token and the user's other `login` tokens on the
    /// device; a second use of a code revokes the token of its first use (FR-AUTH-033,
    /// FR-AUTH-036, FR-AUTH-048, FR-AUTH-052, FR-AUTH-071, FR-AUD-016; security.md, Code
    /// exchange). A malformed or missing member is `VALIDATION_FAILED`. No `Caller`.
    /// `POST /api/v1/oauth/token`.
    fn exchange_code(
        &self,
        input: &CodeExchangeInput,
    ) -> impl Future<Output = Result<IssuedToken, BusinessError>> + Send;

    /// The refresh, `grant_type=refresh_token`: rotates the refresh credential and issues a new
    /// access credential; a replaced credential still kept revokes its token (FR-AUTH-039,
    /// FR-AUTH-040, FR-AUTH-049, FR-AUTH-053, FR-AUTH-070; security.md, Refresh). A malformed
    /// or missing member is `VALIDATION_FAILED`. No `Caller`. `POST /api/v1/oauth/token`.
    fn refresh(
        &self,
        input: &RefreshInput,
    ) -> impl Future<Output = Result<IssuedToken, BusinessError>> + Send;

    /// The token's own user, `email` included, and the token; token only (FR-AUTH-064).
    /// `GET /api/v1/me`.
    fn me(&self, caller: &Caller) -> impl Future<Output = Result<MeView, BusinessError>> + Send;

    /// Revokes the token of the request (logout), audited `modify` `token` with its
    /// `DEVICE-ID`; token only (FR-AUTH-042, FR-AUTH-043, FR-AUD-016).
    /// `DELETE /api/v1/me/token`.
    fn revoke_own_token(
        &self,
        caller: &Caller,
    ) -> impl Future<Output = Result<(), BusinessError>> + Send;
}
