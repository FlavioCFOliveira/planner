//! The Authentication unit: authentication of WEBSITE sessions (with the CSRF synchronizer
//! token of state-changing requests) and of CLI tokens, logout, and the issue, list and
//! revocation of tokens (layered-architecture.md, Business units, Placement: session and token
//! validation; security.md, Website sessions, CSRF, CLI tokens; cli-authentication.md).

use std::marker::PhantomData;
use std::sync::Arc;
use std::time::Duration;

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{
    CallerContext, PageInput, ResultPage, TokenIssueChoices, TokenIssueInput, TokenView,
};
use planner_business_contracts::error::{BusinessError, Code, ErrorKind};
use planner_business_contracts::services::authentication::IAuthenticationService;
use planner_data::backend::IDataBackend;
use planner_data::capabilities::{CentralScope, IDeleteRepository, IReadRepository};
use planner_data::repositories::{ISessionRepository, ITokenRepository};
use planner_data::source::IDataSource;
use planner_domain::entities::Session;
use planner_domain::ids::TokenId;
use planner_domain::time::UtcDateTime;
use planner_domain::values::{CliDeviceId, SessionIdHash, TokenSecret, TokenSecretHash, ValueRule};

use crate::internal::clock::IClock;
use crate::internal::outputs::user_ref;
use crate::internal::plumbing::central::{sessions, tokens, users};
use crate::internal::refusal::{data_error, internal, require_session};
use crate::internal::repositories::ICentralRepositories;
use crate::internal::secrets::{base64url, constant_time_eq, sha256};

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
    backend: PhantomData<fn() -> B>,
}

impl<B, D, C, R> AuthenticationService<B, D, C, R> {
    /// The unit over its dependencies, each shared by the container (LA20), with the session
    /// timeouts of the configuration, `PLANNER_SESSION_IDLE_TIMEOUT` and
    /// `PLANNER_SESSION_ABSOLUTE_TIMEOUT` (security.md SE2).
    #[must_use]
    pub const fn new(
        source: Arc<D>,
        clock: Arc<C>,
        central: Arc<R>,
        idle_timeout: Duration,
        absolute_timeout: Duration,
    ) -> Self {
        Self {
            source,
            clock,
            central,
            idle_timeout,
            absolute_timeout,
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

impl<B, D, C, R> AuthenticationService<B, D, C, R>
where
    B: IDataBackend,
    D: IDataSource<B>,
    C: IClock,
    R: ICentralRepositories<B>,
{
    /// Whether `session` has passed its idle or absolute timeout at `now` (security.md SE2): a
    /// limit is passed from the moment the current date-time reaches it, as for the token
    /// expiry (FR-AUTH-026).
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
        let Some(session) = central
            .sessions()
            .get(None, &CentralScope, &hash)
            .await
            .map_err(|e| data_error(e, sessions::TABLE))?
        else {
            return Ok(None);
        };
        let now = self.clock.now();
        if self.expired(&session, now) {
            central
                .sessions()
                .delete(None, &CentralScope, &hash)
                .await
                .map_err(|e| data_error(e, sessions::TABLE))?;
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
        let touched = central
            .sessions()
            .touch(None, &hash, now)
            .await
            .map_err(|e| data_error(e, sessions::TABLE))?;
        if !touched {
            // Deleted concurrently (logout, deactivation, purge), or created after `now`.
            return Ok(None);
        }
        let user = central
            .users()
            .get(None, &CentralScope, &session.user())
            .await
            .map_err(|e| data_error(e, users::TABLE))?
            .ok_or_else(|| internal("a session names a user without a users row"))?;
        let context = CallerContext {
            user: user_ref(&user),
            is_admin: user.is_admin(),
            csrf_token: token,
        };
        Ok(Some((Caller::session(user.id, hash), context)))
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
        // A secret of the wrong form is refused without a repository call (security.md, CLI
        // tokens, Validation).
        let secret = TokenSecret::new(bearer).map_err(|e| match e.rule() {
            ValueRule::Missing => missing(),
            _ => invalid(),
        })?;
        let hash = TokenSecretHash::new(sha256(secret.expose().as_bytes()));
        let token = self
            .central
            .tokens()
            .find_by_secret_hash(None, &hash)
            .await
            .map_err(|e| data_error(e, tokens::TABLE))?
            .ok_or_else(invalid)?;
        if token.revoked() {
            return Err(unauthenticated(Code::TokenRevoked, "The token is revoked."));
        }
        if token.expiresdt() <= self.clock.now() {
            return Err(unauthenticated(Code::TokenExpired, "The token is expired."));
        }
        let device = device_id
            .and_then(|d| CliDeviceId::new(d).ok())
            .filter(|d| d == token.deviceid())
            .ok_or_else(|| {
                unauthenticated(
                    Code::DeviceMismatch,
                    "The DEVICE-ID differs from the token's device.",
                )
            })?;
        Ok(Caller::token(
            token.user(),
            token.id,
            token.grants().to_vec(),
            device,
        ))
    }

    async fn logout(&self, caller: &Caller) -> Result<(), BusinessError> {
        require_session(caller)?;
        let Some(hash) = caller.session_id_hash() else {
            return Err(internal("a session caller without its session key"));
        };
        // Not audited (data-integrity-and-concurrency.md, Other composite operations).
        self.central
            .sessions()
            .delete(None, &CentralScope, hash)
            .await
            .map_err(|e| data_error(e, sessions::TABLE))?;
        Ok(())
    }

    fn list_tokens(
        &self,
        caller: &Caller,
        page: &PageInput<u32>,
    ) -> impl Future<Output = Result<ResultPage<TokenView, TokenId>, BusinessError>> + Send {
        let _ = (caller, page, &self.source);
        std::future::ready(Err(internal("token listing is implemented by task #94")))
    }

    fn token_issue_choices(
        &self,
        caller: &Caller,
    ) -> impl Future<Output = Result<TokenIssueChoices, BusinessError>> + Send {
        let _ = caller;
        std::future::ready(Err(internal(
            "token issue choices are implemented by task #94",
        )))
    }

    fn issue_token(
        &self,
        caller: &Caller,
        input: &TokenIssueInput,
    ) -> impl Future<Output = Result<TokenSecret, BusinessError>> + Send {
        let _ = (caller, input);
        std::future::ready(Err(internal("token issue is implemented by task #94")))
    }

    fn revoke_token(
        &self,
        caller: &Caller,
        token_id: u32,
    ) -> impl Future<Output = Result<TokenView, BusinessError>> + Send {
        let _ = (caller, token_id);
        std::future::ready(Err(internal("token revocation is implemented by task #94")))
    }
}
