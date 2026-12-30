//! The Authentication unit: authentication of WEBSITE sessions (with the CSRF synchronizer
//! token of state-changing requests) and of CLI tokens, logout, the CLI login (authorization
//! request, consent, code exchange, refresh) and the list and revocation of tokens
//! (layered-architecture.md, Business units; security.md, Website sessions, CSRF, CLI login,
//! Credentials; cli-authentication.md).

use std::marker::PhantomData;
use std::sync::Arc;
use std::time::Duration;

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{
    AuthorizeInput, AuthorizeOutcome, AuthorizeRequest, CallerContext, CodeExchangeInput,
    ConsentOutcome, ConsentView, IssuedToken, MeView, OwnToken, OwnUser, PageInput, RefreshInput,
    ResultPage, TokenView,
};
use planner_business_contracts::error::{BusinessError, Code, ErrorKind, FieldCode};
use planner_business_contracts::services::authentication::IAuthenticationService;
use planner_business_contracts::url::normalise_http_url;
use planner_data::backend::IDataBackend;
use planner_data::error::DataError;
use planner_data::page::{LockMode, Order};
use planner_data::source::IDataSource;
use planner_domain::entities::{
    EntityError, LOGIN_CODE_LIFETIME, NewAuthCode, NewRefreshCredential, NewToken, Session, Token,
};
use planner_domain::enums::{AuditAction, TokenKind};
use planner_domain::ids::TokenId;
use planner_domain::time::UtcDateTime;
use planner_domain::values::{
    CliDeviceId, Credential, CredentialHash, CredentialKind, DeviceId, PkceChallenge,
    RedirectTarget, SessionIdHash, ValueRule, is_random_text,
};

use crate::internal::actor;
use crate::internal::audit_writer::AuditWriter;
use crate::internal::calls;
use crate::internal::clock::IClock;
use crate::internal::input::{Fields, page_request, trimmed};
use crate::internal::outputs::{photo_version, user_ref};
use crate::internal::permission::valid_token;
use crate::internal::plumbing::central::{
    auth_codes, refresh_credentials, sessions, tokens, users,
};
use crate::internal::refusal::{
    entity_refusal, forbidden, from_op, internal, not_found, require_session,
};
use crate::internal::repositories::ICentralRepositories;
use crate::internal::secrets::{base64url, constant_time_eq, random_32, sha256};
use crate::internal::tx_runner::{OpError, TxRunner};

/// The one public client identifier of the CLI and the other WEB API clients (security.md,
/// Authorization request; FR-AUTH-024).
pub const CLIENT_ID: &str = "planner";

/// The Authentication unit (LA2 naming: `IAuthenticationService` / `AuthenticationService`),
/// over the data source `D`, the clock `C` and the central repositories `R`
/// (layered-architecture.md, Business units).
#[derive(Debug)]
pub struct AuthenticationService<B, D, C, R> {
    source: Arc<D>,
    clock: Arc<C>,
    central: Arc<R>,
    idle_timeout: Duration,
    absolute_timeout: Duration,
    pasted_redirect: String,
    backend: PhantomData<fn() -> B>,
}

impl<B, D, C, R> AuthenticationService<B, D, C, R> {
    /// The unit over its dependencies, each shared by the container (LA20), with the session
    /// timeouts of the configuration, `PLANNER_SESSION_IDLE_TIMEOUT` and
    /// `PLANNER_SESSION_ABSOLUTE_TIMEOUT` (security.md SE2), and `pasted_redirect`, the absolute
    /// URL that is the redirect URI of the pasted-code mode (security.md SE9), compared after
    /// normalisation ([`normalise_http_url`]). A value that is no absolute `http(s)` URL is used
    /// as given and matches nothing but itself.
    #[must_use]
    pub fn new(
        source: Arc<D>,
        clock: Arc<C>,
        central: Arc<R>,
        idle_timeout: Duration,
        absolute_timeout: Duration,
        pasted_redirect: &str,
    ) -> Self {
        Self {
            source,
            clock,
            central,
            idle_timeout,
            absolute_timeout,
            pasted_redirect: normalise_http_url(pasted_redirect)
                .unwrap_or_else(|| pasted_redirect.to_owned()),
            backend: PhantomData,
        }
    }
}

/// `at` plus `duration`; `None` past the largest representable date-time, which no session
/// limit reaches in practice (it then never passes).
pub(crate) fn plus(at: UtcDateTime, duration: Duration) -> Option<time::PrimitiveDateTime> {
    time::Duration::try_from(duration)
        .ok()
        .and_then(|d| at.get().checked_add(d))
}

/// The synchronizer-token requirement of a request (security.md, CSRF).
#[derive(Debug, Clone, Copy)]
enum Csrf<'a> {
    /// A request that changes no state.
    NotRequired,
    /// A state-changing request, with the token it carries, if any.
    Presented(Option<&'a str>),
}

/// A refusal of the token credential: status 401 (FR-AUTH-011; web-api.md Status mapping).
fn unauthenticated(code: Code, detail: &str) -> BusinessError {
    BusinessError::new(ErrorKind::Unauthenticated, code, detail)
}

/// A refusal of the token endpoint (web-api.md, Token endpoint): status 400 by code.
fn grant_refusal(code: Code, requirement: &'static str, detail: &str) -> BusinessError {
    BusinessError::new(ErrorKind::Validation, code, detail).with_requirement(requirement)
}

/// `AUTH_REQUEST_INVALID`: an invalid authorization request answered on the WEBSITE error page
/// (security.md, Authorization request).
fn request_invalid(detail: &str) -> BusinessError {
    BusinessError::new(ErrorKind::Validation, Code::AuthRequestInvalid, detail)
}

/// A fresh credential of `kind`: its prefix and the base64url of 32 CSPRNG bytes, and its
/// SHA-256, the only form stored (security.md SE4).
fn new_credential(kind: CredentialKind) -> Result<(Credential, CredentialHash), BusinessError> {
    let text = format!("{}{}", kind.prefix(), base64url(&random_32()));
    let credential = Credential::of_kind(&text, kind)
        .map_err(|e| internal(&format!("generated credential refused: {e}")))?;
    let hash = CredentialHash::new(sha256(text.as_bytes()));
    Ok((credential, hash))
}

/// The SHA-256 of `credential`.
fn hash_of(credential: &Credential) -> CredentialHash {
    CredentialHash::new(sha256(credential.expose().as_bytes()))
}

/// The refusal of a domain transition that the checks before it made impossible: a defect.
fn defect(error: EntityError) -> OpError {
    internal(&format!("unexpected token refusal: {error}")).into()
}

// ---------------------------------------------------------------------------------------------
// Authorization request (security.md, Authorization request)
// ---------------------------------------------------------------------------------------------

/// A validated authorization request.
#[derive(Debug, Clone)]
struct Authorization {
    redirect: RedirectTarget,
    redirect_uri: String,
    challenge: PkceChallenge,
    state: String,
    deviceid: CliDeviceId,
    kind: TokenKind,
    /// `decision`, present on the consent `POST` only.
    decision: Option<String>,
}

impl Authorization {
    /// The echo of the request for the consent form's hidden fields.
    fn echo(&self) -> AuthorizeRequest {
        AuthorizeRequest {
            response_type: "code".to_owned(),
            client_id: CLIENT_ID.to_owned(),
            redirect_uri: self.redirect_uri.clone(),
            code_challenge: self.challenge.as_str().to_owned(),
            code_challenge_method: "S256".to_owned(),
            state: self.state.clone(),
            device_id: self.deviceid.as_str().to_owned(),
            token_kind: self.kind.as_str().to_owned(),
        }
    }
}

/// Why an authorization request is refused.
#[derive(Debug)]
enum RequestRefusal {
    /// The WEBSITE error page, 400 `AUTH_REQUEST_INVALID`: `client_id` or `redirect_uri`
    /// invalid, or any invalid parameter in the pasted-code mode.
    Page(BusinessError),
    /// The loopback mode with another invalid parameter: `redirect_uri` with
    /// `error=invalid_request` and the request's `state`.
    Loopback(String),
}

/// The single value of parameter `name`; `Err` when it is repeated.
fn single<'a>(params: &'a [(String, String)], name: &str) -> Result<Option<&'a str>, ()> {
    let mut values = params
        .iter()
        .filter(|(n, _)| n == name)
        .map(|(_, v)| v.as_str());
    let first = values.next();
    if values.next().is_some() {
        Err(())
    } else {
        Ok(first)
    }
}

/// Whether the `redirect_uri` of a request names the pasted-code mode, whose normalised URI is
/// `pasted`: equal once normalised by [`normalise_http_url`].
fn is_pasted_redirect(redirect_uri: &str, pasted: &str) -> bool {
    normalise_http_url(redirect_uri).is_some_and(|uri| uri == pasted)
}

/// `<port>` of `http://127.0.0.1:<port>/callback`: decimal 1–65535 without leading zero
/// (security.md, Authorization request).
fn loopback_port(uri: &str) -> Option<std::num::NonZeroU16> {
    let port = uri
        .strip_prefix("http://127.0.0.1:")?
        .strip_suffix("/callback")?;
    if port.is_empty() || port.starts_with('0') || !port.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    port.parse::<u16>().ok().and_then(std::num::NonZeroU16::new)
}

/// Percent-encodes `value` for a query string: every byte but the unreserved characters of
/// RFC 3986 §2.3.
fn query_value(value: &str) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(value.len());
    for b in value.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(b));
        } else {
            // Writing to a `String` cannot fail.
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

/// `redirect_uri` with `pairs` appended as its query.
fn with_query(redirect_uri: &str, pairs: &[(&str, &str)]) -> String {
    let mut location = redirect_uri.to_owned();
    for (i, (name, value)) in pairs.iter().enumerate() {
        location.push(if i == 0 { '?' } else { '&' });
        location.push_str(name);
        location.push('=');
        location.push_str(&query_value(value));
    }
    location
}

impl<B, D, C, R> AuthenticationService<B, D, C, R> {
    /// Whether `redirect_uri` is the redirect URI of `target` (security.md, Code exchange,
    /// step 4): the loopback URI compared as a string; the pasted-code URI after normalisation
    /// on both sides (U, 2026-12-04).
    fn redirect_matches(&self, target: RedirectTarget, redirect_uri: &str) -> bool {
        match target {
            RedirectTarget::Loopback(port) => {
                redirect_uri == format!("http://127.0.0.1:{port}/callback")
            }
            RedirectTarget::PastedCode => self.is_pasted(redirect_uri),
        }
    }

    /// Whether `redirect_uri` names the pasted-code mode.
    fn is_pasted(&self, redirect_uri: &str) -> bool {
        redirect_uri == self.pasted_redirect
            || is_pasted_redirect(redirect_uri, &self.pasted_redirect)
    }

    /// Validates an authorization request in the order of security.md, Authorization request:
    /// `client_id` and `redirect_uri` first (error page), then the other parameters (the
    /// loopback redirect, or the error page in the pasted-code mode).
    fn parse_request(&self, input: &AuthorizeInput) -> Result<Authorization, RequestRefusal> {
        let params = &input.params;
        let page = |detail: &str| RequestRefusal::Page(request_invalid(detail));
        if single(params, "client_id") != Ok(Some(CLIENT_ID)) {
            return Err(page("The client_id is missing, repeated or not planner."));
        }
        let Ok(Some(redirect_uri)) = single(params, "redirect_uri") else {
            return Err(page("The redirect_uri is missing or repeated."));
        };
        let redirect = if self.is_pasted(redirect_uri) {
            RedirectTarget::PastedCode
        } else if let Some(port) = loopback_port(redirect_uri) {
            RedirectTarget::Loopback(port)
        } else {
            return Err(page("The redirect_uri is not allowed."));
        };
        let raw_state = single(params, "state").ok().flatten();
        let invalid = |detail: &str| match redirect {
            RedirectTarget::PastedCode => page(detail),
            RedirectTarget::Loopback(_) => {
                let mut pairs = vec![("error", "invalid_request")];
                if let Some(state) = raw_state {
                    pairs.push(("state", state));
                }
                RequestRefusal::Loopback(with_query(redirect_uri, &pairs))
            }
        };
        if single(params, "response_type") != Ok(Some("code")) {
            return Err(invalid("The response_type must be code."));
        }
        if single(params, "code_challenge_method") != Ok(Some("S256")) {
            return Err(invalid("The code_challenge_method must be S256."));
        }
        let challenge = match single(params, "code_challenge") {
            Ok(Some(value)) => PkceChallenge::new(value)
                .map_err(|_| invalid("The code_challenge is malformed."))?,
            _ => return Err(invalid("The code_challenge is missing or repeated.")),
        };
        let state = match single(params, "state") {
            Ok(Some(value)) if is_random_text(value) => value.to_owned(),
            _ => return Err(invalid("The state is missing, repeated or malformed.")),
        };
        let deviceid = match single(params, "device_id") {
            Ok(Some(value)) => CliDeviceId::exact(value).ok_or_else(|| {
                invalid(&format!(
                    "The device_id is not {} letters and digits.",
                    CliDeviceId::LEN
                ))
            })?,
            _ => return Err(invalid("The device_id is missing or repeated.")),
        };
        let kind = match single(params, "token_kind") {
            Ok(Some(value)) => TokenKind::from_literal(value)
                .ok_or_else(|| invalid("The token_kind must be login or setup-token."))?,
            _ => return Err(invalid("The token_kind is missing or repeated.")),
        };
        let decision = single(params, "decision")
            .map_err(|()| invalid("The decision is repeated."))?
            .map(str::to_owned);
        Ok(Authorization {
            redirect,
            redirect_uri: redirect_uri.to_owned(),
            challenge,
            state,
            deviceid,
            kind,
            decision,
        })
    }
}

// ---------------------------------------------------------------------------------------------
// Token endpoint inputs (web-api.md, Token endpoint)
// ---------------------------------------------------------------------------------------------

/// The validated members of a code exchange.
#[derive(Debug)]
struct Exchange {
    code: Credential,
    verifier: String,
    redirect_uri: String,
    kind: TokenKind,
    replaced: Option<Credential>,
    deviceid: CliDeviceId,
}

/// Whether `verifier` is a PKCE code verifier: 43–128 unreserved characters (RFC 7636 §4.1).
fn is_verifier(verifier: &str) -> bool {
    (43..=128).contains(&verifier.len())
        && verifier
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~'))
}

/// A credential member of kind `kind` (`VALIDATION_FAILED` when missing or malformed).
fn credential_member(
    fields: &mut Fields,
    field: &'static str,
    value: Option<&str>,
    kind: CredentialKind,
) -> Option<Credential> {
    let value = fields.required(field, value, "SE9")?;
    fields.check(field, Credential::of_kind(value, kind), "SE4")
}

/// The `X-Device-Id` of a token request (FR-AUTH-014): `VALIDATION_FAILED` on `device_id`
/// when missing or not 24 letters and digits.
fn device_member(fields: &mut Fields, value: Option<&str>) -> Option<CliDeviceId> {
    let value = fields.required("device_id", value, "FR-AUTH-014")?;
    let device = CliDeviceId::exact(value);
    if device.is_none() {
        fields.refuse("device_id", FieldCode::Malformed, "FR-AUTH-013");
    }
    device
}

/// Refuses a `client_id` other than `planner` with `AUTH_CLIENT_INVALID`; a missing one is a
/// field error recorded in `fields`.
fn client_member(fields: &mut Fields, value: Option<&str>) -> Result<(), BusinessError> {
    match value {
        None => {
            fields.refuse("client_id", FieldCode::Required, "SE9");
            Ok(())
        }
        Some(CLIENT_ID) => Ok(()),
        Some(_) => Err(grant_refusal(
            Code::AuthClientInvalid,
            "FR-AUTH-024",
            "The client_id is not planner.",
        )),
    }
}

/// Parses a code exchange: malformed or missing members are `VALIDATION_FAILED`
/// (`invalid_request`), a wrong client `AUTH_CLIENT_INVALID` (`invalid_client`).
fn exchange_input(input: &CodeExchangeInput) -> Result<Exchange, BusinessError> {
    let mut fields = Fields::new();
    let client = client_member(&mut fields, input.client_id.as_deref());
    let code = credential_member(
        &mut fields,
        "code",
        input.code.as_deref(),
        CredentialKind::LoginCode,
    );
    let verifier = match input.code_verifier.as_deref() {
        None => {
            fields.refuse("code_verifier", FieldCode::Required, "SE9");
            None
        }
        Some(v) if is_verifier(v) => Some(v.to_owned()),
        Some(_) => {
            fields.refuse("code_verifier", FieldCode::Malformed, "SE9");
            None
        }
    };
    let redirect_uri = fields
        .required("redirect_uri", input.redirect_uri.as_deref(), "SE9")
        .map(str::to_owned);
    let kind = fields
        .required("token_kind", input.token_kind.as_deref(), "FR-AUTH-062")
        .and_then(|k| {
            let kind = TokenKind::from_literal(k);
            if kind.is_none() {
                fields.refuse("token_kind", FieldCode::Malformed, "FR-AUTH-062");
            }
            kind
        });
    let replaced = trimmed(input.replaced_refresh_token.as_deref()).and_then(|value| {
        fields.check(
            "replaced_refresh_token",
            Credential::of_kind(value, CredentialKind::Refresh),
            "SE4",
        )
    });
    let deviceid = device_member(&mut fields, input.device_id.as_deref());
    fields.finish()?;
    client?;
    match (code, verifier, redirect_uri, kind, deviceid) {
        (Some(code), Some(verifier), Some(redirect_uri), Some(kind), Some(deviceid)) => {
            Ok(Exchange {
                code,
                verifier,
                redirect_uri,
                kind,
                replaced,
                deviceid,
            })
        }
        _ => Err(internal("code exchange input accepted without a value")),
    }
}

/// Parses a refresh: the refresh credential and the device.
fn refresh_input(input: &RefreshInput) -> Result<(Credential, CliDeviceId), BusinessError> {
    let mut fields = Fields::new();
    let client = client_member(&mut fields, input.client_id.as_deref());
    let refresh = credential_member(
        &mut fields,
        "refresh_token",
        input.refresh_token.as_deref(),
        CredentialKind::Refresh,
    );
    let deviceid = device_member(&mut fields, input.device_id.as_deref());
    fields.finish()?;
    client?;
    match (refresh, deviceid) {
        (Some(refresh), Some(deviceid)) => Ok((refresh, deviceid)),
        _ => Err(internal("refresh input accepted without a value")),
    }
}

/// The credentials a code exchange or refresh issues, as the token endpoint returns them.
fn issued(
    token: &Token,
    access: &Credential,
    refresh: Option<&Credential>,
    now: UtcDateTime,
) -> IssuedToken {
    let seconds = (token.access_expiresdt().get() - now.get()).whole_seconds();
    IssuedToken {
        access_token: access.expose().to_owned(),
        refresh_token: refresh.map(|r| r.expose().to_owned()),
        kind: token.kind(),
        access_expiresdt: token.access_expiresdt(),
        expiresdt: token.expiresdt(),
        expires_in: u64::try_from(seconds).unwrap_or(0),
        deviceid: token.deviceid().clone(),
    }
}

/// The view of `token` in the token list (FR-AUTH-044).
fn token_view(token: &Token) -> TokenView {
    TokenView {
        id: token.id,
        kind: token.kind(),
        deviceid: token.deviceid().clone(),
        issueddt: token.issueddt(),
        last_use: token.last_use(),
        expiresdt: token.expiresdt(),
        revoked: token.revoked(),
        can_revoke: !token.revoked(),
    }
}

/// The result of an operation that commits its writes and still refuses: a second use of a
/// login code (FR-AUTH-071) and the reuse of a replaced refresh credential (FR-AUTH-053).
type Committed<T> = Result<T, BusinessError>;

impl<B, D, C, R> AuthenticationService<B, D, C, R>
where
    B: IDataBackend,
    D: IDataSource<B>,
    C: IClock,
    R: ICentralRepositories<B>,
{
    /// Whether `session` has passed its idle or absolute timeout at `now` (security.md SE2): a
    /// limit is passed from the moment the current date-time reaches it.
    fn expired(&self, session: &Session, now: UtcDateTime) -> bool {
        let passed = |limit: Option<time::PrimitiveDateTime>| limit.is_some_and(|l| now.get() >= l);
        passed(plus(session.lastseendt(), self.idle_timeout))
            || passed(plus(session.createddt(), self.absolute_timeout))
    }

    /// Authenticates the session of `cookie` (security.md, Website sessions, Per request):
    /// looks it up by the SHA-256 of the cookie value; deletes it when a timeout has passed;
    /// for a state-changing request compares `csrf` with the session's synchronizer token in
    /// constant time (security.md, CSRF, step 2); touches `lastseendt` in its own statement,
    /// before any request transaction. `None` when the request carries no valid session.
    async fn session(
        &self,
        cookie: Option<&str>,
        csrf: Csrf<'_>,
    ) -> Result<Option<(Caller, CallerContext)>, BusinessError> {
        let Some(cookie) = cookie.filter(|c| !c.is_empty()) else {
            return Ok(None);
        };
        let central = &*self.central;
        let hash = SessionIdHash::new(sha256(cookie.as_bytes()));
        let Some(session) = sessions::get::<B, R::Sessions>(central.sessions(), None, &hash)
            .await
            .map_err(from_op)?
        else {
            return Ok(None);
        };
        let instant = self.clock.now();
        let now = instant.to_whole_seconds();
        if self.expired(&session, now) {
            calls::delete_session::<B, R::Sessions>(central.sessions(), &hash)
                .await
                .map_err(from_op)?;
            return Ok(None);
        }
        let token = base64url(session.csrf_token());
        if let Csrf::Presented(presented) = csrf {
            let matches =
                presented.is_some_and(|p| constant_time_eq(p.as_bytes(), token.as_bytes()));
            if !matches {
                return Err(BusinessError::new(
                    ErrorKind::Forbidden,
                    Code::CsrfRejected,
                    "The request does not carry the session's CSRF token.",
                ));
            }
        }
        let touched = calls::touch_session::<B, R::Sessions>(central.sessions(), &hash, now)
            .await
            .map_err(from_op)?;
        if !touched {
            // Deleted concurrently (logout, deactivation, purge), or created after `now`.
            return Ok(None);
        }
        let user = users::get::<B, R::Users>(central.users(), None, &session.user())
            .await
            .map_err(from_op)?
            .ok_or_else(|| internal("a session names a user without a users row"))?;
        let context = CallerContext {
            user: user_ref(&user),
            photo: photo_version(&user),
            is_admin: user.is_admin(),
            csrf_token: token,
        };
        Ok(Some((Caller::session(user.id, hash), context)))
    }

    /// Revokes `token` in `tx`, recording `modify` `token` with its `DEVICE-ID` in `audit`.
    /// A token already revoked is left as it is.
    async fn revoke_in(
        &self,
        tx: &mut B::Tx<'_>,
        mut token: Token,
        audit: &mut AuditWriter,
    ) -> Result<(), OpError> {
        if token.revoked() {
            return Ok(());
        }
        token.revoke().map_err(defect)?;
        tokens::update::<B, R::Tokens>(self.central.tokens(), tx, &token).await?;
        audit.token(AuditAction::Modify, token.id.get(), token.deviceid());
        Ok(())
    }

    /// One attempt of the code exchange, in `tx` (security.md, Code exchange): `Ok(Err(_))` is
    /// a second use of the code, committed with the revocation of the token of its first use.
    #[expect(
        clippy::too_many_lines,
        reason = "the five steps of security.md, Code exchange, in their order, in one place"
    )]
    async fn exchange_in(
        &self,
        tx: &mut B::Tx<'_>,
        input: &Exchange,
        code_hash: &CredentialHash,
    ) -> Result<Committed<IssuedToken>, OpError> {
        let central = &*self.central;
        let invalid = || {
            grant_refusal(
                Code::AuthCodeInvalid,
                "FR-AUTH-052",
                "The login code is unknown, already used, or not for this request.",
            )
        };
        // Step 1: the code by its hash, plain read.
        let Some(code) =
            auth_codes::get::<B, R::AuthCodes>(central.auth_codes(), Some(&mut *tx), code_hash)
                .await?
        else {
            return Err(invalid().into());
        };
        let instant = self.clock.now();
        let now = instant.to_whole_seconds();
        if code.used() {
            // A second use revokes the token of the first, then refuses (FR-AUTH-071).
            if let Some(id) = code.token() {
                let token = tokens::get_locked::<B, R::Tokens>(
                    central.tokens(),
                    tx,
                    &id,
                    LockMode::Exclusive,
                )
                .await?
                .ok_or_else(|| internal("a used login code names no token"))?;
                if token.is_active(now) {
                    let mut audit =
                        AuditWriter::new(token.user(), DeviceId::Device(token.deviceid().clone()));
                    self.revoke_in(tx, token, &mut audit).await?;
                    audit
                        .finish_at(instant)?
                        .write_central::<B, R::AuditLog>(tx, central.audit_log())
                        .await?;
                }
            }
            return Ok(Err(invalid()));
        }
        // Step 2: S on the user's row (FR-AUTH-036).
        let user =
            users::get_locked::<B, R::Users>(central.users(), tx, &code.user(), LockMode::Shared)
                .await?
                .ok_or_else(|| internal("a login code names no user"))?;
        if user.is_deactivated() {
            return Err(grant_refusal(
                Code::IdnDeactivated,
                "FR-AUTH-036",
                "The user who authorised the login is deactivated.",
            )
            .into());
        }
        let mut audit = AuditWriter::new(user.id, DeviceId::Device(code.deviceid().clone()));
        // Step 3 (`login` only, FR-AUTH-048): the replaced token, whoever its user is, and
        // the user's other active `login` tokens on the device; never a setup token.
        if code.kind() == TokenKind::Login {
            let mut revoked: Vec<TokenId> = Vec::new();
            if let Some(replaced) = &input.replaced {
                let found = calls::refresh_by_secret_hash::<B, R::RefreshCredentials>(
                    central.refresh_credentials(),
                    tx,
                    &hash_of(replaced),
                )
                .await?;
                if let Some(credential) = found.filter(|c| !c.replaced()) {
                    let token = tokens::get_locked::<B, R::Tokens>(
                        central.tokens(),
                        tx,
                        &credential.token(),
                        LockMode::Exclusive,
                    )
                    .await?;
                    if let Some(token) = token.filter(|t| {
                        t.kind() == TokenKind::Login
                            && t.is_active(now)
                            && *t.deviceid() == input.deviceid
                    }) {
                        revoked.push(token.id);
                        self.revoke_in(tx, token, &mut audit).await?;
                    }
                }
            }
            let others = calls::lock_logins_on_device::<B, R::Tokens>(
                central.tokens(),
                tx,
                user.id,
                &input.deviceid,
                now,
            )
            .await?;
            for token in others {
                if !revoked.contains(&token.id) {
                    self.revoke_in(tx, token, &mut audit).await?;
                }
            }
        }
        // Step 4: X on the code, then its checks in order.
        let mut code = auth_codes::get_locked::<B, R::AuthCodes>(
            central.auth_codes(),
            tx,
            code_hash,
            LockMode::Exclusive,
        )
        .await?
        .ok_or_else(invalid)?;
        if code.used() {
            // A concurrent exchange won after step 1: run once more, whose step 1 sees the
            // second use; this keeps the `tokens` lock ahead of the `auth_codes` lock (L3).
            return Err(OpError::Data {
                error: DataError::Retryable,
                table: None,
            });
        }
        if code.is_expired(now) {
            return Err(grant_refusal(
                Code::AuthCodeExpired,
                "FR-AUTH-052",
                &format!(
                    "The login code was displayed {} minutes ago or more.",
                    LOGIN_CODE_LIFETIME.whole_minutes()
                ),
            )
            .into());
        }
        if !self.redirect_matches(code.redirect(), &input.redirect_uri)
            || code.kind() != input.kind
            || *code.deviceid() != input.deviceid
        {
            return Err(invalid().into());
        }
        let challenge = base64url(&sha256(input.verifier.as_bytes()));
        if !constant_time_eq(challenge.as_bytes(), code.challenge().as_str().as_bytes()) {
            return Err(grant_refusal(
                Code::AuthPkceMismatch,
                "SE9",
                "The code_verifier does not match the code_challenge.",
            )
            .into());
        }
        code.redeem(now).map_err(defect)?;
        // Step 5: the token, its first refresh credential, the code's token, the audit entry.
        let (access, access_hash, new) = match code.kind() {
            TokenKind::Login => {
                let (access, hash) = new_credential(CredentialKind::Access)?;
                let new =
                    NewToken::login(user.id, input.deviceid.clone(), hash, now).map_err(defect)?;
                (access, hash, new)
            }
            TokenKind::SetupToken => {
                let (access, hash) = new_credential(CredentialKind::Setup)?;
                let new =
                    NewToken::setup(user.id, input.deviceid.clone(), hash, now).map_err(defect)?;
                (access, hash, new)
            }
        };
        let id = tokens::create::<B, R::Tokens>(central.tokens(), tx, &new).await?;
        let refresh = if code.kind() == TokenKind::Login {
            let (refresh, hash) = new_credential(CredentialKind::Refresh)?;
            refresh_credentials::create::<B, R::RefreshCredentials>(
                central.refresh_credentials(),
                tx,
                &NewRefreshCredential::new(id, hash, now),
            )
            .await?;
            Some(refresh)
        } else {
            None
        };
        code.record_token(id).map_err(defect)?;
        auth_codes::update::<B, R::AuthCodes>(central.auth_codes(), tx, &code).await?;
        audit.token(AuditAction::Create, id.get(), &input.deviceid);
        audit
            .finish_at(instant)?
            .write_central::<B, R::AuditLog>(tx, central.audit_log())
            .await?;
        let token = Token::restore(
            id,
            new.user(),
            new.kind(),
            new.deviceid().clone(),
            access_hash,
            new.access_expiresdt(),
            new.issueddt(),
            new.refresheddt(),
            new.expiresdt(),
            false,
        );
        Ok(Ok(issued(&token, &access, refresh.as_ref(), now)))
    }

    /// One attempt of the refresh, in `tx` (security.md, Refresh): `Ok(Err(_))` is the reuse
    /// of a replaced credential, committed with the revocation of its token, whatever the
    /// `DEVICE-ID` sent with it (FR-AUTH-053).
    async fn refresh_in(
        &self,
        tx: &mut B::Tx<'_>,
        hash: &CredentialHash,
        deviceid: &CliDeviceId,
    ) -> Result<Committed<IssuedToken>, OpError> {
        let central = &*self.central;
        let found = calls::refresh_by_secret_hash::<B, R::RefreshCredentials>(
            central.refresh_credentials(),
            tx,
            hash,
        )
        .await?;
        let Some(found) = found else {
            return Err(grant_refusal(
                Code::RefreshInvalid,
                "FR-AUTH-070",
                "The refresh credential is unknown.",
            )
            .into());
        };
        // X on the token, then on the credential (L3).
        let mut token = tokens::get_locked::<B, R::Tokens>(
            central.tokens(),
            tx,
            &found.token(),
            LockMode::Exclusive,
        )
        .await?
        .ok_or_else(|| internal("a refresh credential names no token"))?;
        let mut credential = refresh_credentials::get_locked::<B, R::RefreshCredentials>(
            central.refresh_credentials(),
            tx,
            &found.id,
            LockMode::Exclusive,
        )
        .await?
        .ok_or_else(|| internal("a refresh credential vanished under its token's lock"))?;
        // Decided now and answered after the reuse, which another device does not hide. It comes
        // before every other refusal: a caller with the wrong device learns neither that the
        // credential was replaced nor that the token is revoked.
        let mismatch = (token.deviceid() != deviceid).then(|| {
            grant_refusal(
                Code::DeviceMismatch,
                "FR-AUTH-010",
                "The DEVICE-ID differs from the token's device.",
            )
        });
        let instant = self.clock.now();
        let now = instant.to_whole_seconds();
        if credential.replaced() && !token.revoked() {
            // The server cannot tell the legitimate client from an attacker: the whole token
            // goes (FR-AUTH-053).
            let mut audit =
                AuditWriter::new(token.user(), DeviceId::Device(token.deviceid().clone()));
            self.revoke_in(tx, token, &mut audit).await?;
            audit
                .finish_at(instant)?
                .write_central::<B, R::AuditLog>(tx, central.audit_log())
                .await?;
            return Ok(Err(mismatch.unwrap_or_else(|| {
                grant_refusal(
                    Code::RefreshReused,
                    "FR-AUTH-053",
                    "The refresh credential was already used; the token is revoked.",
                )
            })));
        }
        if let Some(mismatch) = mismatch {
            return Err(mismatch.into());
        }
        if token.revoked() {
            return Err(
                grant_refusal(Code::TokenRevoked, "FR-AUTH-040", "The token is revoked.").into(),
            );
        }
        if token.is_expired(now) {
            return Err(grant_refusal(
                Code::RefreshExpired,
                "FR-AUTH-026",
                "The refresh credential has expired.",
            )
            .into());
        }
        credential.replace().map_err(defect)?;
        refresh_credentials::update::<B, R::RefreshCredentials>(
            central.refresh_credentials(),
            tx,
            &credential,
        )
        .await?;
        let (refresh, refresh_hash) = new_credential(CredentialKind::Refresh)?;
        refresh_credentials::create::<B, R::RefreshCredentials>(
            central.refresh_credentials(),
            tx,
            &NewRefreshCredential::new(token.id, refresh_hash, now),
        )
        .await?;
        let (access, access_hash) = new_credential(CredentialKind::Access)?;
        token.refresh(access_hash, now).map_err(defect)?;
        tokens::update::<B, R::Tokens>(central.tokens(), tx, &token).await?;
        Ok(Ok(issued(&token, &access, Some(&refresh), now)))
    }
}

impl<B, D, C, R> IAuthenticationService for AuthenticationService<B, D, C, R>
where
    B: IDataBackend,
    D: IDataSource<B>,
    C: IClock,
    R: ICentralRepositories<B>,
{
    async fn authenticate_session(
        &self,
        session_cookie: Option<&str>,
    ) -> Result<Option<(Caller, CallerContext)>, BusinessError> {
        self.session(session_cookie, Csrf::NotRequired).await
    }

    async fn authenticate_session_write(
        &self,
        session_cookie: Option<&str>,
        csrf_token: Option<&str>,
    ) -> Result<Option<(Caller, CallerContext)>, BusinessError> {
        self.session(session_cookie, Csrf::Presented(csrf_token))
            .await
    }

    async fn authenticate_token(
        &self,
        bearer: Option<&str>,
        device_id: Option<&str>,
    ) -> Result<Caller, BusinessError> {
        let missing = || unauthenticated(Code::TokenMissing, "No token was presented.");
        let invalid = || unauthenticated(Code::TokenInvalid, "The token is unknown.");
        let bearer = bearer.ok_or_else(missing)?;
        // A credential of the wrong form or type is refused without a repository call
        // (security.md, Request authentication, Validation).
        let credential = Credential::new(bearer).map_err(|e| match e.rule() {
            ValueRule::Missing => missing(),
            _ => invalid(),
        })?;
        if !matches!(
            credential.kind(),
            CredentialKind::Access | CredentialKind::Setup
        ) {
            return Err(invalid());
        }
        let token = calls::token_by_access_hash::<B, R::Tokens>(
            self.central.tokens(),
            &hash_of(&credential),
        )
        .await
        .map_err(from_op)?;
        let device = device_id.and_then(CliDeviceId::exact);
        let token = valid_token(token, self.clock.now().to_whole_seconds(), device.as_ref())?;
        Ok(Caller::token(
            token.user(),
            token.id,
            token.kind(),
            token.deviceid().clone(),
        ))
    }

    fn login_result_device(
        &self,
        device: Option<&str>,
    ) -> impl Future<Output = Result<CliDeviceId, BusinessError>> + Send {
        std::future::ready(device.and_then(CliDeviceId::exact).ok_or_else(|| {
            request_invalid(&format!(
                "The device_id is missing or not {} letters and digits.",
                CliDeviceId::LEN
            ))
        }))
    }

    async fn logout(&self, caller: &Caller) -> Result<(), BusinessError> {
        require_session(caller)?;
        actor::active_user::<B, R::Users>(self.central.users(), caller).await?;
        let Some(hash) = caller.session_id_hash() else {
            return Err(internal("a session caller without its session key"));
        };
        // Not audited (data-integrity-and-concurrency.md, Other composite operations).
        calls::delete_session::<B, R::Sessions>(self.central.sessions(), hash)
            .await
            .map_err(from_op)?;
        Ok(())
    }

    async fn list_tokens(
        &self,
        caller: &Caller,
        page: &PageInput,
    ) -> Result<ResultPage<TokenView>, BusinessError> {
        require_session(caller)?;
        actor::active_user::<B, R::Users>(self.central.users(), caller).await?;
        let mut request = page_request(page)?;
        if request.given.is_none() {
            // The newest first: the token that the user has just created is the one looked for
            // (FR-AUTH-072).
            request.request.order = Order::Desc;
        }
        let page = calls::active_tokens_of_user::<B, R::Tokens>(
            self.central.tokens(),
            caller.user(),
            self.clock.now().to_whole_seconds(),
            &request,
        )
        .await
        .map_err(from_op)?;
        Ok(ResultPage {
            items: page.items.iter().map(token_view).collect(),
            total: page.total,
            limit: request.limit,
            offset: request.offset,
            order: request.given,
        })
    }

    async fn revoke_token(
        &self,
        caller: &Caller,
        token_id: u32,
    ) -> Result<TokenView, BusinessError> {
        require_session(caller)?;
        let id = TokenId::new(token_id).map_err(|_| token_not_found())?;
        let central = &*self.central;
        let clock = &*self.clock;
        let token = TxRunner::<B, D>::new(&*self.source)
            .run(|mut tx| async move {
                let result = async {
                    // L3: the acting user, then the token.
                    actor::lock_active_user::<B, R::Users>(
                        &mut tx,
                        central.users(),
                        caller,
                        LockMode::Shared,
                    )
                    .await?;
                    let mut token = match tokens::get_locked::<B, R::Tokens>(
                        central.tokens(),
                        &mut tx,
                        &id,
                        LockMode::Exclusive,
                    )
                    .await?
                    {
                        // Another user's token is indistinguishable from an absent one.
                        Some(t) if t.user() == caller.user() => t,
                        _ => return Err(token_not_found().into()),
                    };
                    token.revoke().map_err(entity_refusal)?;
                    tokens::update::<B, R::Tokens>(central.tokens(), &mut tx, &token).await?;
                    let mut audit = AuditWriter::for_caller(caller);
                    audit.token(AuditAction::Modify, token.id.get(), token.deviceid());
                    audit
                        .finish(clock)?
                        .write_central::<B, R::AuditLog>(&mut tx, central.audit_log())
                        .await?;
                    Ok(token)
                }
                .await;
                (tx, result)
            })
            .await?;
        Ok(token_view(&token))
    }

    async fn authorize(
        &self,
        caller: &Caller,
        input: &AuthorizeInput,
    ) -> Result<AuthorizeOutcome, BusinessError> {
        require_session(caller)?;
        let request = match self.parse_request(input) {
            Ok(request) => request,
            Err(RequestRefusal::Page(error)) => return Err(error),
            Err(RequestRefusal::Loopback(location)) => {
                return Ok(AuthorizeOutcome::Redirect { location });
            }
        };
        let user = actor::active_user::<B, R::Users>(self.central.users(), caller).await?;
        Ok(AuthorizeOutcome::Consent(Box::new(ConsentView {
            deviceid: request.deviceid.clone(),
            user: user_ref(&user),
            kind: request.kind,
            request: request.echo(),
        })))
    }

    async fn consent(
        &self,
        caller: &Caller,
        input: &AuthorizeInput,
    ) -> Result<ConsentOutcome, BusinessError> {
        require_session(caller)?;
        // SE12: the consent decision is answered with a page, never a redirect, so the
        // `invalid_request` of the loopback mode is a hand-back page too.
        let request = match self.parse_request(input) {
            Ok(request) => request,
            Err(RequestRefusal::Page(error)) => return Err(error),
            Err(RequestRefusal::Loopback(location)) => {
                return Ok(ConsentOutcome::HandBack { location });
            }
        };
        let approve = match request.decision.as_deref() {
            Some("approve") => true,
            Some("deny") => false,
            _ => {
                return match request.redirect {
                    RedirectTarget::PastedCode => {
                        Err(request_invalid("The decision must be approve or deny."))
                    }
                    RedirectTarget::Loopback(_) => Ok(ConsentOutcome::HandBack {
                        location: with_query(
                            &request.redirect_uri,
                            &[("error", "invalid_request"), ("state", &request.state)],
                        ),
                    }),
                };
            }
        };
        if !approve {
            // FR-AUTH-035: no row is written, no code displayed.
            actor::active_user::<B, R::Users>(self.central.users(), caller).await?;
            return Ok(match request.redirect {
                RedirectTarget::PastedCode => ConsentOutcome::Refused,
                RedirectTarget::Loopback(_) => ConsentOutcome::HandBack {
                    location: with_query(
                        &request.redirect_uri,
                        &[("error", "access_denied"), ("state", &request.state)],
                    ),
                },
            });
        }
        let (code, code_hash) = new_credential(CredentialKind::LoginCode)?;
        let central = &*self.central;
        let clock = &*self.clock;
        let request_ref = &request;
        TxRunner::<B, D>::new(&*self.source)
            .run(|mut tx| async move {
                let result = async {
                    // A deactivated user has no session (FR-IDN-014); the S lock makes a
                    // deactivation in flight wait (FR-AUTH-036).
                    let user = actor::lock_active_user::<B, R::Users>(
                        &mut tx,
                        central.users(),
                        caller,
                        LockMode::Shared,
                    )
                    .await?;
                    let new = NewAuthCode::new(
                        code_hash,
                        user.id,
                        request_ref.kind,
                        request_ref.deviceid.clone(),
                        request_ref.challenge.clone(),
                        request_ref.redirect,
                        clock.now().to_whole_seconds(),
                    )
                    .map_err(defect)?;
                    // No audit entry: a token is not yet created (FR-AUD-016).
                    auth_codes::create::<B, R::AuthCodes>(central.auth_codes(), &mut tx, &new)
                        .await?;
                    Ok(())
                }
                .await;
                (tx, result)
            })
            .await?;
        Ok(match request.redirect {
            RedirectTarget::Loopback(_) => ConsentOutcome::HandBack {
                location: with_query(
                    &request.redirect_uri,
                    &[("code", code.expose()), ("state", &request.state)],
                ),
            },
            RedirectTarget::PastedCode => ConsentOutcome::CodePage {
                value: format!("{}#{}", code.expose(), request.state),
            },
        })
    }

    async fn exchange_code(&self, input: &CodeExchangeInput) -> Result<IssuedToken, BusinessError> {
        let exchange = exchange_input(input)?;
        let code_hash = hash_of(&exchange.code);
        let exchange = &exchange;
        let code_hash = &code_hash;
        TxRunner::<B, D>::new(&*self.source)
            .run(|mut tx| async move {
                let result = self.exchange_in(&mut tx, exchange, code_hash).await;
                (tx, result)
            })
            .await?
    }

    async fn refresh(&self, input: &RefreshInput) -> Result<IssuedToken, BusinessError> {
        let (refresh, deviceid) = refresh_input(input)?;
        let hash = hash_of(&refresh);
        let hash = &hash;
        let deviceid = &deviceid;
        TxRunner::<B, D>::new(&*self.source)
            .run(|mut tx| async move {
                let result = self.refresh_in(&mut tx, hash, deviceid).await;
                (tx, result)
            })
            .await?
    }

    async fn me(&self, caller: &Caller) -> Result<MeView, BusinessError> {
        let Some(id) = caller.token_id() else {
            return Err(forbidden());
        };
        let central = &*self.central;
        let user = actor::active_user::<B, R::Users>(central.users(), caller).await?;
        let token = tokens::get::<B, R::Tokens>(central.tokens(), None, &id)
            .await
            .map_err(from_op)?
            .ok_or_else(|| internal("an authenticated token has no tokens row"))?;
        Ok(MeView {
            user: OwnUser {
                id: user.id,
                name: user.name().map(str::to_owned),
                display: user_ref(&user).display,
                displayname: user.displayname.as_ref().map(|d| d.as_str().to_owned()),
                email: user.email().map(str::to_owned),
            },
            token: OwnToken {
                id: token.id,
                kind: token.kind(),
                deviceid: token.deviceid().clone(),
                issueddt: token.issueddt(),
                refresheddt: token.refresheddt(),
                expiresdt: token.expiresdt(),
                access_expiresdt: token.access_expiresdt(),
            },
        })
    }

    async fn revoke_own_token(&self, caller: &Caller) -> Result<(), BusinessError> {
        let Some(id) = caller.token_id() else {
            return Err(forbidden());
        };
        let central = &*self.central;
        let clock = &*self.clock;
        TxRunner::<B, D>::new(&*self.source)
            .run(|mut tx| async move {
                let result = async {
                    // L3: the acting user, then the token.
                    actor::lock_active_user::<B, R::Users>(
                        &mut tx,
                        central.users(),
                        caller,
                        LockMode::Shared,
                    )
                    .await?;
                    let mut token = tokens::get_locked::<B, R::Tokens>(
                        central.tokens(),
                        &mut tx,
                        &id,
                        LockMode::Exclusive,
                    )
                    .await?
                    .ok_or_else(|| internal("an authenticated token has no tokens row"))?;
                    if token.revoked() {
                        // Revoked since the request was authenticated (FR-AUTH-028).
                        return Err(
                            unauthenticated(Code::TokenRevoked, "The token is revoked.").into()
                        );
                    }
                    token.revoke().map_err(entity_refusal)?;
                    tokens::update::<B, R::Tokens>(central.tokens(), &mut tx, &token).await?;
                    let mut audit = AuditWriter::for_caller(caller);
                    audit.token(AuditAction::Modify, token.id.get(), token.deviceid());
                    audit
                        .finish(clock)?
                        .write_central::<B, R::AuditLog>(&mut tx, central.audit_log())
                        .await?;
                    Ok(())
                }
                .await;
                (tx, result)
            })
            .await
    }
}

/// `NOT_FOUND` for a token that is absent or not the caller's.
fn token_not_found() -> BusinessError {
    not_found("The token does not exist.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_redirect_uri_matches_after_normalisation_only() {
        let pasted = "https://planner.example.org/oauth/code";
        for same in [
            "https://planner.example.org/oauth/code",
            "HTTPS://Planner.Example.Org:443/oauth/code",
        ] {
            assert!(is_pasted_redirect(same, pasted), "{same}");
        }
        for other in [
            "https://planner.example.org/oauth/code/",
            "https://planner.example.org/OAuth/code",
            "https://planner.example.org/prefix/oauth/code",
            "http://planner.example.org/oauth/code",
            "https://planner.example.org:8443/oauth/code",
            "https://planner.example.org/oauth/code?x=1",
            "https://user@planner.example.org/oauth/code",
            "planner.example.org/oauth/code",
        ] {
            assert!(!is_pasted_redirect(other, pasted), "{other}");
        }
        let prefixed = "https://h.example/planner/oauth/code";
        assert!(is_pasted_redirect(
            "https://H.example:443/planner/oauth/code",
            prefixed
        ));
        assert!(!is_pasted_redirect(
            "https://h.example/oauth/code",
            prefixed
        ));
    }
    #[test]
    fn se9_loopback_ports_are_decimal_without_leading_zero() {
        assert_eq!(
            loopback_port("http://127.0.0.1:53682/callback").map(std::num::NonZeroU16::get),
            Some(53_682)
        );
        for refused in [
            "http://127.0.0.1:0/callback",
            "http://127.0.0.1:065/callback",
            "http://127.0.0.1:65536/callback",
            "http://127.0.0.1:/callback",
            "http://localhost:8080/callback",
            "http://127.0.0.1:8080/callback/",
            "https://127.0.0.1:8080/callback",
            "http://127.0.0.1:+80/callback",
        ] {
            assert_eq!(loopback_port(refused), None, "{refused}");
        }
    }

    #[test]
    fn se9_query_values_are_percent_encoded() {
        assert_eq!(
            with_query(
                "http://127.0.0.1:1/callback",
                &[("error", "x y"), ("state", "a#b")]
            ),
            "http://127.0.0.1:1/callback?error=x%20y&state=a%23b"
        );
    }

    #[test]
    fn rfc_7636_appendix_b_s256_challenge() {
        // RFC 7636 Appendix B: the verifier and its S256 challenge.
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert!(is_verifier(verifier));
        assert_eq!(
            base64url(&sha256(verifier.as_bytes())),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        assert!(!is_verifier(&verifier[..42]));
        assert!(!is_verifier(&"a".repeat(129)));
    }

    #[test]
    fn repeated_parameters_are_detected() {
        let params = vec![
            ("a".to_owned(), "1".to_owned()),
            ("b".to_owned(), "2".to_owned()),
            ("a".to_owned(), "3".to_owned()),
        ];
        assert_eq!(single(&params, "a"), Err(()));
        assert_eq!(single(&params, "b"), Ok(Some("2")));
        assert_eq!(single(&params, "c"), Ok(None));
    }
}
