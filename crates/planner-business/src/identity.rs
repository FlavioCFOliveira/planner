//! The Identity unit: the OIDC login with profile creation and the first-administrator rule;
//! profiles, deactivation and reactivation, user cards, the administrator user list and photos
//! (layered-architecture.md, Business units; users-and-identity.md; security.md, OIDC login,
//! First administrator).

use std::marker::PhantomData;
use std::sync::Arc;
use std::time::Duration;

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{
    AdminUserView, LoginCallbackInput, LoginRedirect, LoginSession, PageInput, PhotoInput,
    ProfilePatch, ProfileView, ResultPage, UserCard,
};
use planner_business_contracts::error::{BusinessError, Code, ErrorKind};
use planner_business_contracts::services::identity::IIdentityService;
use planner_data::backend::IDataBackend;
use planner_data::capabilities::{CentralScope, ICreateRepository};
use planner_data::error::DataError;
use planner_data::page::LockMode;
use planner_data::photo_store::IPhotoStore;
use planner_data::repositories::IUserRepository;
use planner_data::source::IDataSource;
use planner_domain::entities::{NewUser, Session};
use planner_domain::enums::{AuditAction, PlatformAuditEntity};
use planner_domain::ids::UserId;
use planner_domain::time::UtcDateTime;
use planner_domain::values::{DeviceId, IdpSubject, SessionIdHash};

use crate::internal::audit_writer::AuditWriter;
use crate::internal::clock::IClock;
use crate::internal::identity_provider::{IIdentityProvider, IdpError, IdpIdentity};
use crate::internal::plumbing::central::{sessions, users};
use crate::internal::refusal::internal;
use crate::internal::repositories::ICentralRepositories;
use crate::internal::secrets::{base64url, constant_time_eq, random_32, sha256};
use crate::internal::tx_runner::{OnTable, OpError, TxRunner};

/// The lifetime of the pre-login cookie content, 10 minutes (security.md, Pre-login cookie).
const PRELOGIN_LIFETIME: time::Duration = time::Duration::minutes(10);

/// The Identity unit (LA2 naming: `IIdentityService` / `IdentityService`), over the data
/// source `D`, the clock `C`, the central repositories `R`, the Identity Provider `I` and the
/// photo store `P` (layered-architecture.md, Business units).
#[derive(Debug)]
pub struct IdentityService<B, D, C, R, I, P> {
    source: Arc<D>,
    clock: Arc<C>,
    central: Arc<R>,
    idp: Arc<I>,
    photos: Arc<P>,
    first_admin: IdpSubject,
    absolute_timeout: Duration,
    backend: PhantomData<fn() -> B>,
}

impl<B, D, C, R, I, P> IdentityService<B, D, C, R, I, P> {
    /// The unit over its dependencies, each shared by the container (LA20), with the `sub` of
    /// the first administrator, `PLANNER_FIRST_ADMIN_SUB` (FR-ACC-012), and the session absolute
    /// timeout, `PLANNER_SESSION_ABSOLUTE_TIMEOUT` (security.md SE2).
    #[must_use]
    pub const fn new(
        source: Arc<D>,
        clock: Arc<C>,
        central: Arc<R>,
        idp: Arc<I>,
        photos: Arc<P>,
        first_admin: IdpSubject,
        absolute_timeout: Duration,
    ) -> Self {
        Self {
            source,
            clock,
            central,
            idp,
            photos,
            first_admin,
            absolute_timeout,
            backend: PhantomData,
        }
    }
}

/// `AUTH_LOGIN_INVALID`: the pre-login cookie absent, undecryptable or expired, or a `state`
/// or `nonce` that does not match (security.md, OIDC login, Login refusals; status 400 by code,
/// LA33).
fn login_invalid() -> BusinessError {
    BusinessError::new(
        ErrorKind::Validation,
        Code::AuthLoginInvalid,
        "The login could not be completed; sign in again.",
    )
}

/// `AUTH_IDP_UNAVAILABLE`, logged at ERROR with `what` (security.md, OIDC login, Login
/// refusals; status 503 by code, LA33).
fn idp_unavailable(what: &str) -> BusinessError {
    tracing::error!(
        failure = what,
        "OIDC login refused: identity provider unavailable"
    );
    BusinessError::new(
        ErrorKind::Unavailable,
        Code::AuthIdpUnavailable,
        "The identity provider is unavailable; try again later.",
    )
}

/// The refusal of an Identity Provider failure.
fn idp_refusal(error: &IdpError) -> BusinessError {
    match error {
        IdpError::NonceMismatch => login_invalid(),
        IdpError::Unavailable(what) => idp_unavailable(what),
    }
}

/// The content of the pre-login cookie (security.md, Pre-login cookie): `state`, `nonce`, the
/// PKCE verifier and the expiry, produced and checked here; the presentation layer only seals
/// it (P8).
#[derive(Debug, PartialEq, Eq)]
struct Prelogin {
    state: String,
    nonce: String,
    verifier: String,
    /// The expiry, in seconds since the Unix epoch (UTC).
    expires: i64,
}

impl Prelogin {
    /// The serialised form: the four values joined by `.` (base64url never contains `.`).
    fn encode(&self) -> String {
        format!(
            "{}.{}.{}.{}",
            self.state, self.nonce, self.verifier, self.expires
        )
    }

    /// The content of `text`, `None` when it is not of the serialised form.
    fn decode(text: &str) -> Option<Self> {
        let mut parts = text.split('.');
        let (state, nonce, verifier, expires) =
            (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
        let random = |p: &str| {
            p.len() == 43
                && p.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        };
        if parts.next().is_some() || !random(state) || !random(nonce) || !random(verifier) {
            return None;
        }
        Some(Self {
            state: state.to_owned(),
            nonce: nonce.to_owned(),
            verifier: verifier.to_owned(),
            expires: expires.parse().ok()?,
        })
    }
}

/// Seconds since the Unix epoch of `at`.
fn unix_seconds(at: UtcDateTime) -> i64 {
    at.get().assume_utc().unix_timestamp()
}

impl<B, D, C, R, I, P> IdentityService<B, D, C, R, I, P>
where
    B: IDataBackend,
    D: IDataSource<B>,
    C: IClock,
    R: ICentralRepositories<B>,
    I: IIdentityProvider,
    P: IPhotoStore,
{
    /// The login transaction (security.md, OIDC login, steps 5–6; First administrator): the
    /// profile looked up by `sub`, a deactivated user refused (FR-IDN-014), an absent profile
    /// created from the provider's values (FR-IDN-004, FR-IDN-017, FR-IDN-023), the
    /// first-administrator rule applied (FR-ACC-012), and the session inserted. Entries are
    /// attributed to the user, `GUI`, with one `createddt` (L5).
    async fn login_transaction(
        &self,
        subject: &IdpSubject,
        identity: &IdpIdentity,
        session_hash: SessionIdHash,
        csrf_token: [u8; 32],
    ) -> Result<(), BusinessError> {
        let central = &*self.central;
        let clock = &*self.clock;
        let first_admin = subject == &self.first_admin;
        TxRunner::<B, D>::new(&*self.source)
            .run(|mut tx| async move {
                let result = async {
                    let now = clock.now();
                    let found = central
                        .users()
                        .find_by_idp_subject(Some(&mut tx), subject)
                        .await
                        .on(users::TABLE)?;
                    let (user, audit) = if let Some(found) = found {
                        existing_login::<B, R>(&mut tx, central, found.id, first_admin).await?
                    } else {
                        let is_admin = first_admin && no_admin::<B, R>(&mut tx, central).await?;
                        let new = NewUser::from_idp(
                            subject.clone(),
                            identity.name.as_deref(),
                            identity.email.as_deref(),
                            is_admin,
                        );
                        let id = create_user::<B, R>(&mut tx, central, &new).await?;
                        let mut audit = AuditWriter::new(id, DeviceId::Gui);
                        audit.central(AuditAction::Create, PlatformAuditEntity::User, id.get());
                        if is_admin {
                            audit.central(AuditAction::Modify, PlatformAuditEntity::User, id.get());
                        }
                        (id, audit)
                    };
                    // L3: `sessions` rows last.
                    sessions::create::<B, R::Sessions>(
                        central.sessions(),
                        &mut tx,
                        &Session::new(session_hash, user, csrf_token, now),
                    )
                    .await?;
                    audit
                        .finish_at(now)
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

/// The login of an existing profile `id`: locked (X when the first-administrator rule may
/// change the row, L3), refused when deactivated (FR-IDN-014), then made administrator by the
/// first-administrator rule when it applies (FR-ACC-012), audited as `modify` `user`.
async fn existing_login<B, R>(
    tx: &mut B::Tx<'_>,
    central: &R,
    id: UserId,
    first_admin: bool,
) -> Result<(UserId, AuditWriter), OpError>
where
    B: IDataBackend,
    R: ICentralRepositories<B>,
{
    let mode = if first_admin {
        LockMode::Exclusive
    } else {
        LockMode::Shared
    };
    let Some(mut user) = users::get_locked::<B, R::Users>(central.users(), tx, &id, mode).await?
    else {
        return Err(internal("a users row disappeared during login").into());
    };
    if user.is_deactivated() {
        return Err(BusinessError::new(
            ErrorKind::Forbidden,
            Code::IdnDeactivated,
            "The user is deactivated.",
        )
        .with_requirement("FR-IDN-014")
        .into());
    }
    let mut audit = AuditWriter::new(user.id, DeviceId::Gui);
    if first_admin && !user.is_admin() && no_admin::<B, R>(tx, central).await? {
        user.set_admin(true);
        users::update::<B, R::Users>(central.users(), tx, &user).await?;
        audit.central(
            AuditAction::Modify,
            PlatformAuditEntity::User,
            user.id.get(),
        );
    }
    Ok((user.id, audit))
}

/// Whether no `users` row has `is_admin = 1`, read with S locks: none exist, so the read locks
/// the gap and blocks a concurrent grant (FR-ACC-012; data-integrity-and-concurrency.md, Rule
/// enforcement).
async fn no_admin<B, R>(tx: &mut B::Tx<'_>, central: &R) -> Result<bool, OpError>
where
    B: IDataBackend,
    R: ICentralRepositories<B>,
{
    let admins = central
        .users()
        .lock_admins(tx, LockMode::Shared)
        .await
        .on(users::TABLE)?;
    Ok(admins.is_empty())
}

/// Inserts the profile of a first login. A concurrent first login of the same `sub` is
/// serialised by `uq_users_idp_subject` (data-integrity-and-concurrency.md, Rule enforcement):
/// the loser re-runs the whole login transaction, which then finds the profile, as for any
/// other transaction conflict (L4).
async fn create_user<B, R>(
    tx: &mut B::Tx<'_>,
    central: &R,
    new: &NewUser,
) -> Result<UserId, OpError>
where
    B: IDataBackend,
    R: ICentralRepositories<B>,
{
    match central.users().create(Some(tx), &CentralScope, new).await {
        Ok(id) => Ok(id),
        Err(DataError::UniqueViolation {
            constraint: "uq_users_idp_subject",
        }) => Err(OpError::data(DataError::Retryable, users::TABLE)),
        Err(error) => Err(OpError::data(error, users::TABLE)),
    }
}

impl<B, D, C, R, I, P> IIdentityService for IdentityService<B, D, C, R, I, P>
where
    B: IDataBackend,
    D: IDataSource<B>,
    C: IClock,
    R: ICentralRepositories<B>,
    I: IIdentityProvider,
    P: IPhotoStore,
{
    async fn login_start(&self) -> Result<LoginRedirect, BusinessError> {
        // security.md, OIDC login, step 2: 32 CSPRNG bytes each, base64url.
        let prelogin = Prelogin {
            state: base64url(&random_32()),
            nonce: base64url(&random_32()),
            verifier: base64url(&random_32()),
            expires: unix_seconds(self.clock.now()) + PRELOGIN_LIFETIME.whole_seconds(),
        };
        let authorization_url = self
            .idp
            .authorization_url(&prelogin.state, &prelogin.nonce, &prelogin.verifier)
            .await
            .map_err(|e| idp_refusal(&e))?;
        Ok(LoginRedirect {
            authorization_url,
            prelogin: prelogin.encode(),
        })
    }

    async fn login_callback(
        &self,
        input: &LoginCallbackInput,
    ) -> Result<LoginSession, BusinessError> {
        // Step 3: the pre-login cookie present, valid and not expired, and its `state` equal to
        // the `state` parameter.
        let prelogin = input
            .prelogin
            .as_deref()
            .and_then(Prelogin::decode)
            .ok_or_else(login_invalid)?;
        if unix_seconds(self.clock.now()) >= prelogin.expires {
            return Err(login_invalid());
        }
        let state_matches = input
            .state
            .as_deref()
            .is_some_and(|s| constant_time_eq(s.as_bytes(), prelogin.state.as_bytes()));
        if !state_matches {
            return Err(login_invalid());
        }
        let Some(code) = input.code.as_deref() else {
            return Err(idp_unavailable(
                "the authorization response carries no code",
            ));
        };
        // Steps 3–4 complete before the login transaction begins (L6).
        let identity = self
            .idp
            .complete(code, &prelogin.verifier, &prelogin.nonce)
            .await
            .map_err(|e| idp_refusal(&e))?;
        let subject = IdpSubject::new(&identity.subject)
            .map_err(|e| idp_unavailable(&format!("the ID Token sub is not valid: {e}")))?;
        // Step 6: a new session id at every login; only its SHA-256 is stored.
        let session_id = base64url(&random_32());
        let session_hash = SessionIdHash::new(sha256(session_id.as_bytes()));
        self.login_transaction(&subject, &identity, session_hash, random_32())
            .await?;
        Ok(LoginSession {
            session_id,
            max_age: u32::try_from(self.absolute_timeout.as_secs()).unwrap_or(u32::MAX),
        })
    }

    fn user_card(
        &self,
        caller: &Caller,
        user_id: u32,
    ) -> impl Future<Output = Result<UserCard, BusinessError>> + Send {
        let _ = (caller, user_id, &self.photos);
        std::future::ready(Err(internal("user cards are implemented by task #93")))
    }

    fn user_photo(
        &self,
        caller: &Caller,
        user_id: u32,
    ) -> impl Future<Output = Result<Option<Vec<u8>>, BusinessError>> + Send {
        let _ = (caller, user_id);
        std::future::ready(Err(internal("photos are implemented by task #95")))
    }

    fn own_profile(
        &self,
        caller: &Caller,
    ) -> impl Future<Output = Result<ProfileView, BusinessError>> + Send {
        let _ = caller;
        std::future::ready(Err(internal("profiles are implemented by task #93")))
    }

    fn update_own_profile(
        &self,
        caller: &Caller,
        patch: &ProfilePatch,
    ) -> impl Future<Output = Result<ProfileView, BusinessError>> + Send {
        let _ = (caller, patch);
        std::future::ready(Err(internal("profiles are implemented by task #93")))
    }

    fn set_own_photo(
        &self,
        caller: &Caller,
        input: &PhotoInput,
    ) -> impl Future<Output = Result<ProfileView, BusinessError>> + Send {
        let _ = (caller, input);
        std::future::ready(Err(internal("photos are implemented by task #95")))
    }

    fn remove_own_photo(
        &self,
        caller: &Caller,
    ) -> impl Future<Output = Result<ProfileView, BusinessError>> + Send {
        let _ = caller;
        std::future::ready(Err(internal("photos are implemented by task #95")))
    }

    fn list_users(
        &self,
        caller: &Caller,
        page: &PageInput<u32>,
    ) -> impl Future<Output = Result<ResultPage<AdminUserView, UserId>, BusinessError>> + Send {
        let _ = (caller, page);
        std::future::ready(Err(internal("the user list is implemented by task #93")))
    }

    fn user_profile(
        &self,
        caller: &Caller,
        user_id: u32,
    ) -> impl Future<Output = Result<ProfileView, BusinessError>> + Send {
        let _ = (caller, user_id);
        std::future::ready(Err(internal("profiles are implemented by task #93")))
    }

    fn update_user_profile(
        &self,
        caller: &Caller,
        user_id: u32,
        patch: &ProfilePatch,
    ) -> impl Future<Output = Result<ProfileView, BusinessError>> + Send {
        let _ = (caller, user_id, patch);
        std::future::ready(Err(internal("profiles are implemented by task #93")))
    }

    fn set_user_photo(
        &self,
        caller: &Caller,
        user_id: u32,
        input: &PhotoInput,
    ) -> impl Future<Output = Result<ProfileView, BusinessError>> + Send {
        let _ = (caller, user_id, input);
        std::future::ready(Err(internal("photos are implemented by task #95")))
    }

    fn remove_user_photo(
        &self,
        caller: &Caller,
        user_id: u32,
    ) -> impl Future<Output = Result<ProfileView, BusinessError>> + Send {
        let _ = (caller, user_id);
        std::future::ready(Err(internal("photos are implemented by task #95")))
    }

    fn deactivate_user(
        &self,
        caller: &Caller,
        user_id: u32,
    ) -> impl Future<Output = Result<AdminUserView, BusinessError>> + Send {
        let _ = (caller, user_id);
        std::future::ready(Err(internal("deactivation is implemented by task #93")))
    }

    fn reactivate_user(
        &self,
        caller: &Caller,
        user_id: u32,
    ) -> impl Future<Output = Result<AdminUserView, BusinessError>> + Send {
        let _ = (caller, user_id);
        std::future::ready(Err(internal("reactivation is implemented by task #93")))
    }
}
