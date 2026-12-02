//! The Authentication unit: authentication of WEBSITE sessions (with the CSRF synchronizer
//! token of state-changing requests) and of CLI tokens, logout, and the issue, list and
//! revocation of tokens (layered-architecture.md, Business units, Placement: session and token
//! validation; security.md, Website sessions, CSRF, CLI tokens; cli-authentication.md).

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::marker::PhantomData;
use std::sync::Arc;
use std::time::Duration;

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{
    CallerContext, PageInput, ResultPage, TokenGrantView, TokenIssueChoices, TokenIssueInput,
    TokenView,
};
use planner_business_contracts::error::{BusinessError, Code, ErrorKind, FieldCode};
use planner_business_contracts::services::authentication::IAuthenticationService;
use planner_data::backend::IDataBackend;
use planner_data::capabilities::{CentralScope, IDeleteRepository, IReadRepository};
use planner_data::page::LockMode;
use planner_data::repositories::{
    IProjectRepository, IProjectRoleRepository, ISessionRepository, ITokenRepository, TokenFilter,
};
use planner_data::source::IDataSource;
use planner_domain::entities::{EntityError, NewToken, Session, Token, TokenGrant};
use planner_domain::enums::{AuditAction, PlatformAuditEntity, ProjectState, TokenLevel};
use planner_domain::ids::{ProjectId, TokenId, UserId};
use planner_domain::time::UtcDateTime;
use planner_domain::values::{
    CliDeviceId, ExpiryDays, ProjectName, SessionIdHash, TokenSecret, TokenSecretHash, ValueRule,
};

use crate::internal::actor;
use crate::internal::audit_writer::AuditWriter;
use crate::internal::clock::IClock;
use crate::internal::input::{Fields, invalid_field, page_request, trimmed};
use crate::internal::outputs::user_ref;
use crate::internal::permission::{CallerKind, effective_permission};
use crate::internal::plumbing::central::{
    project_roles, projects, sessions, token_grants, tokens, users,
};
use crate::internal::refusal::{
    data_error, entity_refusal, from_op, internal, not_found, project_not_found, require_session,
};
use crate::internal::repositories::ICentralRepositories;
use crate::internal::secrets::{base64url, constant_time_eq, random_32, sha256};
use crate::internal::tx_runner::{OnTable, OpError, TxRunner};
use crate::projects::readable_projects;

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
        actor::active_user::<B, R::Users>(self.central.users(), caller).await?;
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

    async fn list_tokens(
        &self,
        caller: &Caller,
        page: &PageInput<u32>,
    ) -> Result<ResultPage<TokenView, TokenId>, BusinessError> {
        require_session(caller)?;
        actor::active_user::<B, R::Users>(self.central.users(), caller).await?;
        let request = page_request(page, |after| TokenId::new(after).ok())?;
        let page = tokens::list::<B, R::Tokens>(
            self.central.tokens(),
            None,
            &TokenFilter {
                user: Some(caller.user()),
            },
            &request,
        )
        .await
        .map_err(from_op)?;
        let now = self.clock.now();
        let mut names = ProjectNames::default();
        let mut items = Vec::with_capacity(page.items.len());
        for token in &page.items {
            items.push(self.token_view(token, now, &mut names).await?);
        }
        Ok(ResultPage {
            items,
            next: page.next,
        })
    }

    async fn token_issue_choices(
        &self,
        caller: &Caller,
    ) -> Result<TokenIssueChoices, BusinessError> {
        require_session(caller)?;
        let central = &*self.central;
        let user = actor::active_user::<B, R::Users>(central.users(), caller).await?;
        let readable = readable_projects::<B, R>(central, caller, &user).await?;
        Ok(TokenIssueChoices {
            projects: readable
                .into_iter()
                .map(|(project, _)| project.name().clone())
                .collect(),
            default_expiry: ExpiryDays::DEFAULT,
        })
    }

    async fn issue_token(
        &self,
        caller: &Caller,
        input: &TokenIssueInput,
    ) -> Result<TokenSecret, BusinessError> {
        require_session(caller)?;
        let issue = issue_input(input)?;
        // SE4: `plnr_` + base64url of 32 CSPRNG bytes; only its SHA-256 is stored.
        let text = format!("plnr_{}", base64url(&random_32()));
        let hash = TokenSecretHash::new(sha256(text.as_bytes()));
        let secret = TokenSecret::new(&text)
            .map_err(|e| internal(&format!("generated token secret refused: {e}")))?;
        let central = &*self.central;
        let clock = &*self.clock;
        let issue = &issue;
        TxRunner::<B, D>::new(&*self.source)
            .run(|mut tx| async move {
                let result = async {
                    let (user, grants) =
                        lock_grants::<B, R>(&mut tx, central, caller, issue).await?;
                    let now = clock.now();
                    let new = NewToken::issue(
                        user,
                        hash,
                        issue.deviceid.clone(),
                        now,
                        issue.expiry,
                        grants,
                    )
                    .map_err(token_refusal)?;
                    let id =
                        tokens::create::<B, R::Tokens>(central.tokens(), &mut tx, &new).await?;
                    for grant in new.grants(id) {
                        token_grants::create::<B, R::TokenGrants>(
                            central.token_grants(),
                            &mut tx,
                            &grant,
                        )
                        .await?;
                    }
                    let mut audit = AuditWriter::for_caller(caller);
                    audit.central(AuditAction::Create, PlatformAuditEntity::Token, id.get());
                    audit
                        .finish_at(now)
                        .write_central::<B, R::AuditLog>(&mut tx, central.audit_log())
                        .await?;
                    Ok(())
                }
                .await;
                (tx, result)
            })
            .await?;
        Ok(secret)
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
                    audit.central(
                        AuditAction::Modify,
                        PlatformAuditEntity::Token,
                        token.id.get(),
                    );
                    audit
                        .finish(clock)
                        .write_central::<B, R::AuditLog>(&mut tx, central.audit_log())
                        .await?;
                    Ok(token)
                }
                .await;
                (tx, result)
            })
            .await?;
        let mut names = ProjectNames::default();
        self.token_view(&token, self.clock.now(), &mut names).await
    }
}

/// The names of the projects already read, by id, for the grants of a token list.
type ProjectNames = BTreeMap<ProjectId, Option<ProjectName>>;

impl<B, D, C, R> AuthenticationService<B, D, C, R>
where
    B: IDataBackend,
    D: IDataSource<B>,
    C: IClock,
    R: ICentralRepositories<B>,
{
    /// The [`TokenView`] of `token` at `now` (FR-AUTH-005, FR-AUTH-026): a grant whose project
    /// no longer exists (a deletion in progress) is left out.
    async fn token_view(
        &self,
        token: &Token,
        now: UtcDateTime,
        names: &mut ProjectNames,
    ) -> Result<TokenView, BusinessError> {
        let mut grants = Vec::with_capacity(token.grants().len());
        for grant in token.grants() {
            if let Entry::Vacant(slot) = names.entry(grant.project) {
                let project = self
                    .central
                    .projects()
                    .get(None, &CentralScope, &grant.project)
                    .await
                    .map_err(|e| data_error(e, projects::TABLE))?;
                slot.insert(project.map(|p| p.name().clone()));
            }
            if let Some(Some(name)) = names.get(&grant.project) {
                grants.push(TokenGrantView {
                    project: name.clone(),
                    level: grant.level,
                });
            }
        }
        Ok(TokenView {
            id: token.id,
            deviceid: token.deviceid().clone(),
            issueddt: token.issueddt(),
            expiresdt: token.expiresdt(),
            revoked: token.revoked(),
            expired: token.expiresdt() <= now,
            grants,
            can_revoke: !token.revoked(),
        })
    }
}

/// The locks of a token issue, in L3 order: S on the `projects` rows of the grants (ascending
/// id), each `active` and still of that name; S on the acting user, active; S on the user's
/// `project_roles` rows of those projects. A project the caller cannot read gives no
/// permission and would reveal its name: refused as absent, `NOT_FOUND` (business-outputs.md,
/// `TokenIssueChoices`). Returns the acting user's id and the grants.
async fn lock_grants<B, R>(
    tx: &mut B::Tx<'_>,
    central: &R,
    caller: &Caller,
    issue: &IssueInput,
) -> Result<(UserId, Vec<TokenGrant>), OpError>
where
    B: IDataBackend,
    R: ICentralRepositories<B>,
{
    let mut grants = Vec::with_capacity(issue.grants.len());
    for (name, level) in &issue.grants {
        let Some(found) = central
            .projects()
            .find_by_name(Some(&mut *tx), name)
            .await
            .on(projects::TABLE)?
        else {
            return Err(project_not_found().into());
        };
        grants.push((found.id, name, *level));
    }
    grants.sort_by_key(|(id, _, _)| *id);
    for (id, name, _) in &grants {
        let locked =
            projects::get_locked::<B, R::Projects>(central.projects(), tx, id, LockMode::Shared)
                .await?;
        if !locked.is_some_and(|p| p.name() == *name && p.state() == ProjectState::Active) {
            return Err(project_not_found().into());
        }
    }
    let user =
        actor::lock_active_user::<B, R::Users>(tx, central.users(), caller, LockMode::Shared)
            .await?;
    for (id, _, _) in &grants {
        let role = central
            .project_roles()
            .lock_by_project_user(tx, *id, user.id, LockMode::Shared)
            .await
            .on(project_roles::TABLE)?;
        let readable =
            effective_permission(CallerKind::Session, user.is_admin(), role.map(|r| r.role))
                .can_read();
        if !readable {
            return Err(project_not_found().into());
        }
    }
    Ok((
        user.id,
        grants
            .into_iter()
            .map(|(project, _, level)| TokenGrant { project, level })
            .collect(),
    ))
}

/// `NOT_FOUND` for a token that is absent or not the caller's.
fn token_not_found() -> BusinessError {
    not_found("The token does not exist.")
}

/// The validated input of a token issue (FR-AUTH-002, FR-AUTH-003, FR-AUTH-006, FR-AUTH-009,
/// FR-AUTH-023; DM6).
#[derive(Debug)]
struct IssueInput {
    deviceid: CliDeviceId,
    expiry: ExpiryDays,
    grants: Vec<(ProjectName, TokenLevel)>,
}

/// Parses a token issue: the device id (FR-AUTH-009, FR-AUTH-023); the expiry, absent or empty
/// for the default 30 days, else 1–365 (FR-AUTH-002, FR-AUTH-003); the grants, ignoring a pair
/// whose level is empty (web-api.md WEBSITE routes, Request bodies), at least one (DM6), one per
/// project (FR-AUTH-006). A project name that is not a valid `ProjectName` names no project:
/// `NOT_FOUND`.
fn issue_input(input: &TokenIssueInput) -> Result<IssueInput, BusinessError> {
    let mut fields = Fields::new();
    let deviceid = fields
        .required(
            "deviceid",
            trimmed(input.deviceid.as_deref()),
            "FR-AUTH-009",
        )
        .and_then(|d| fields.check("deviceid", CliDeviceId::new(d), "FR-AUTH-023"));
    let expiry = match trimmed(input.expiry.as_deref()) {
        None => Some(ExpiryDays::DEFAULT),
        Some(text) if text.bytes().all(|b| b.is_ascii_digit()) => {
            let days = text
                .parse::<u16>()
                .ok()
                .and_then(|d| ExpiryDays::new(d).ok());
            if days.is_none() {
                fields.refuse("expiry", FieldCode::OutOfRange, "FR-AUTH-003");
            }
            days
        }
        Some(_) => {
            fields.refuse("expiry", FieldCode::Malformed, "FR-AUTH-003");
            None
        }
    };
    let mut grants = Vec::new();
    let mut unknown = false;
    for pair in &input.grants {
        let level = pair.level.trim();
        if level.is_empty() {
            continue;
        }
        let Some(level) = TokenLevel::from_db_str(level) else {
            fields.refuse("level", FieldCode::Malformed, "FR-AUTH-006");
            continue;
        };
        match ProjectName::new(&pair.project) {
            Ok(name) if grants.iter().any(|(n, _)| *n == name) => {
                fields.refuse("project", FieldCode::Repeated, "FR-AUTH-006");
            }
            Ok(name) => grants.push((name, level)),
            Err(_) => unknown = true,
        }
    }
    if grants.is_empty() && !unknown {
        fields.refuse("project", FieldCode::Required, "DM6");
    }
    fields.finish()?;
    if unknown {
        return Err(project_not_found());
    }
    match (deviceid, expiry) {
        (Some(deviceid), Some(expiry)) => Ok(IssueInput {
            deviceid,
            expiry,
            grants,
        }),
        _ => Err(internal("token issue input accepted without a value")),
    }
}

/// The refusal of `NewToken::issue` (web-api.md Field-error codes): no grant `REQUIRED` (DM6),
/// a repeated project `REPEATED` (FR-AUTH-006); the expiry guard is a defect.
fn token_refusal(error: EntityError) -> OpError {
    match error {
        EntityError::TokenWithoutGrant => {
            invalid_field("project", FieldCode::Required, "DM6").into()
        }
        EntityError::TokenDuplicateGrant(_) => {
            invalid_field("project", FieldCode::Repeated, "FR-AUTH-006").into()
        }
        other => internal(&format!("token issue refused: {other}")).into(),
    }
}
