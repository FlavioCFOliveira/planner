//! The Identity unit: the OIDC login with profile creation and the first-administrator rule;
//! profiles, deactivation and reactivation, user cards, the administrator user list and photos
//! (layered-architecture.md, Business units; users-and-identity.md; security.md, OIDC login,
//! First administrator).

use std::marker::PhantomData;
use std::sync::Arc;
use std::time::Duration;

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{
    AdminUserView, LoginCallbackInput, LoginRedirect, LoginSession, PhotoInput, PlanningListInput,
    ProfilePatch, ProfileView, UserCard, UserListView,
};
use planner_business_contracts::error::{BusinessError, Code, ErrorKind};
use planner_business_contracts::services::identity::IIdentityService;
use planner_data::backend::IDataBackend;
use planner_data::error::DataError;
use planner_data::page::LockMode;
use planner_data::photo_store::IPhotoStore;
use planner_data::repositories::{ProjectRoleFilter, UserListFilter};
use planner_data::source::IDataSource;
use planner_domain::entities::{
    AuditChange, AuditValue, EntityError, NewUser, ProjectRole, Session, User,
};
use planner_domain::enums::{AuditAction, PlatformAuditEntity, Role, UserState};
use planner_domain::ids::{ProjectId, UserId};
use planner_domain::time::UtcDateTime;
use planner_domain::values::{
    DeviceId, Email, IdpSubject, Name64, Name200, PhotoKey, SessionIdHash, ValueError,
    is_random_text, optional_text,
};

use crate::internal::actor;
use crate::internal::audit_writer::AuditWriter;
use crate::internal::calls;
use crate::internal::changes;
use crate::internal::clock::IClock;
use crate::internal::consumed_prelogins::ConsumedPrelogins;
use crate::internal::filter::PlanningFilter;
use crate::internal::identity_provider::{IIdentityProvider, IdpError, IdpIdentity};
use crate::internal::input::{Fields, page_request, user_path};
use crate::internal::last_holders::{self, Leaving};
use crate::internal::outputs::{admin_user_view, profile_view, user_card};
use crate::internal::photo::process_blocking;
use crate::internal::plumbing::central::{project_roles, projects, sessions, users};
use crate::internal::refusal::{
    entity_refusal, forbidden, from_op, internal, require_session, user_not_found,
};
use crate::internal::repositories::ICentralRepositories;
use crate::internal::secrets::{base64url, constant_time_eq, random_32, sha256};
use crate::internal::tx_runner::{OpError, TxRunner, map_data_error};
use crate::internal::unit::result_page;

/// The lifetime of the pre-login cookie and of its content, 10 minutes in seconds (security.md,
/// Pre-login cookie).
const PRELOGIN_LIFETIME: u32 = 10 * 60;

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
    /// The path of the consent page, the only one a login returns to (FR-AUTH-031).
    consent_path: String,
    /// The pre-login cookies already accepted for a code exchange (#188).
    consumed: ConsumedPrelogins,
    backend: PhantomData<fn() -> B>,
}

/// The `sub` of the first administrator that the operator configured as `text` (FR-ACC-012),
/// checked at startup.
///
/// # Errors
///
/// Why `text` is no `sub`, a sentence without its subject, which the configuration names.
pub fn first_admin_subject(text: &str) -> Result<IdpSubject, String> {
    IdpSubject::new(text).map_err(|_| {
        format!(
            "is not an OIDC subject (1-{} printable ASCII characters, no space at either end; DM1)",
            IdpSubject::MAX
        )
    })
}

impl<B, D, C, R, I, P> IdentityService<B, D, C, R, I, P> {
    /// The unit over its dependencies, each shared by the container (LA20), with the `sub` of
    /// the first administrator, `PLANNER_FIRST_ADMIN_SUB` (FR-ACC-012), the session absolute
    /// timeout, `PLANNER_SESSION_ABSOLUTE_TIMEOUT` (security.md SE2), and the path of the consent
    /// page of the CLI login (FR-AUTH-031).
    #[must_use]
    #[expect(
        clippy::too_many_arguments,
        reason = "one argument per dependency of the unit, each built by the container (LA20)"
    )]
    pub const fn new(
        source: Arc<D>,
        clock: Arc<C>,
        central: Arc<R>,
        idp: Arc<I>,
        photos: Arc<P>,
        first_admin: IdpSubject,
        absolute_timeout: Duration,
        consent_path: String,
    ) -> Self {
        Self {
            source,
            clock,
            central,
            idp,
            photos,
            first_admin,
            absolute_timeout,
            consent_path,
            consumed: ConsumedPrelogins::new(),
            backend: PhantomData,
        }
    }
}

/// `AUTH_LOGIN_INVALID`: the callback without `code` or with an `error` parameter, the
/// pre-login cookie absent, undecryptable, expired or already used (#188), or a `state` or
/// `nonce` that does not match (security.md, OIDC login, Login refusals; status 400 by code,
/// LA33).
fn login_invalid() -> BusinessError {
    BusinessError::new(
        ErrorKind::Validation,
        Code::AuthLoginInvalid,
        "The login could not be completed; sign in again.",
    )
}

/// `IDN_NO_PHOTO`: the photo of an existing user who has no photo, or whose photo file is
/// absent (FR-IDN-032; web-api.md Status mapping, 404 by code, LA33), told apart from the
/// `NOT_FOUND` of a user who does not exist (FR-PLT-010).
fn no_photo() -> BusinessError {
    BusinessError::new(
        ErrorKind::NotFound,
        Code::IdnNoPhoto,
        "The user has no photo.",
    )
    .with_requirement("FR-IDN-032")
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
/// PKCE verifier, the expiry and the optional `return` path, produced and checked here; the
/// presentation layer only seals it (P8).
#[derive(Debug, PartialEq, Eq)]
struct Prelogin {
    state: String,
    nonce: String,
    verifier: String,
    /// The expiry, in seconds since the Unix epoch (UTC).
    expires: i64,
    /// The `return` path after sign-in (FR-AUTH-031), already accepted by [`return_path`].
    return_to: Option<String>,
}

impl Prelogin {
    /// The serialised form: the four values joined by `.` (base64url never contains `.`), then
    /// `.` and the `return` path when there is one; the path may contain `.`, so it is last.
    fn encode(&self) -> String {
        let mut text = format!(
            "{}.{}.{}.{}",
            self.state, self.nonce, self.verifier, self.expires
        );
        if let Some(path) = &self.return_to {
            text.push('.');
            text.push_str(path);
        }
        text
    }

    /// The content of `text`, `None` when it is not of the serialised form; `consent` as in
    /// [`return_path`].
    fn decode(text: &str, consent: &str) -> Option<Self> {
        let mut parts = text.splitn(5, '.');
        let (state, nonce, verifier, expires) =
            (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
        if ![state, nonce, verifier].into_iter().all(is_random_text) {
            return None;
        }
        let return_to = match parts.next() {
            None => None,
            Some(path) => Some(return_path(path, consent)?.to_owned()),
        };
        Some(Self {
            state: state.to_owned(),
            nonce: nonce.to_owned(),
            verifier: verifier.to_owned(),
            expires: expires.parse().ok()?,
            return_to,
        })
    }
}

/// The longest `return` path kept (security.md, OIDC login, step 2).
const RETURN_MAX_CHARS: usize = 2048;

/// `path` when it is a `return` value the login keeps: the path `consent` followed by a query, at
/// most 2,048 characters, every character visible ASCII; `None`
/// otherwise, and the value is then ignored, so there is no open redirect (FR-AUTH-031;
/// security.md, OIDC login, step 2).
fn return_path<'a>(path: &'a str, consent: &str) -> Option<&'a str> {
    (path
        .strip_prefix(consent)
        .is_some_and(|rest| rest.starts_with('?'))
        && path.len() <= RETURN_MAX_CHARS
        && path.bytes().all(|b| b.is_ascii_graphic()))
    .then_some(path)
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
    /// The user `id`, read with a plain read; `NOT_FOUND` when it has no profile.
    async fn user(&self, id: UserId) -> Result<User, BusinessError> {
        users::get::<B, R::Users>(self.central.users(), None, &id)
            .await
            .map_err(from_op)?
            .ok_or_else(user_not_found)
    }

    /// Edits the profile of `target`: the caller's own (FR-IDN-007), or another user's by an
    /// administrator, X on the row (L1); audited as `modify` `user` when a field changes.
    async fn edit_profile(
        &self,
        caller: &Caller,
        target: UserId,
        edit: &ProfileEdit,
    ) -> Result<ProfileView, BusinessError> {
        let central = &*self.central;
        let clock = &*self.clock;
        TxRunner::<B, D>::new(&*self.source)
            .run(|mut tx| async move {
                let result = async {
                    let mut user = if target == caller.user() {
                        actor::lock_active_user::<B, R::Users>(
                            &mut tx,
                            central.users(),
                            caller,
                            LockMode::Exclusive,
                        )
                        .await?
                    } else {
                        actor::lock_admin_and_target::<B, R::Users>(
                            &mut tx,
                            central.users(),
                            caller,
                            target,
                        )
                        .await?
                    };
                    let before = user.clone();
                    edit.apply(&mut user);
                    if user != before {
                        users::update::<B, R::Users>(central.users(), &mut tx, &user).await?;
                        let mut audit = AuditWriter::for_caller(caller);
                        audit.central_modify(
                            PlatformAuditEntity::User,
                            user.id.get(),
                            changes::user(&before, &user),
                        );
                        audit
                            .finish(clock)?
                            .write_central::<B, R::AuditLog>(&mut tx, central.audit_log())
                            .await?;
                    }
                    Ok(profile_view(&user))
                }
                .await;
                (tx, result)
            })
            .await
    }

    /// Replaces the photo of `target` (architecture.md, User photo storage, Replacement order):
    /// the file checked and processed before any transaction; (1) written atomically under a
    /// new random key; (2) the old file touched; (3) `photo_key` set with its audit entry
    /// `modify` `user` in one transaction. No `IPhotoStore` call while the transaction holds
    /// locks (L6).
    async fn set_photo(
        &self,
        caller: &Caller,
        target: UserId,
        content: &[u8],
    ) -> Result<ProfileView, BusinessError> {
        let webp = process_blocking(content.to_vec()).await?;
        let mut key = [0_u8; 16];
        rand::fill(&mut key);
        let key = PhotoKey::new(key);
        self.photos
            .write(&key, &webp)
            .await
            .map_err(|e| map_data_error(e, None))?;
        self.touch_current(target).await?;
        self.commit_photo(caller, target, Some(key)).await
    }

    /// Removes the photo of `target`: the current file touched, then `photo_key = NULL` with
    /// its audit entry committed (architecture.md, User photo storage).
    async fn remove_photo(
        &self,
        caller: &Caller,
        target: UserId,
    ) -> Result<ProfileView, BusinessError> {
        self.touch_current(target).await?;
        self.commit_photo(caller, target, None).await
    }

    /// Sets the modification time of the current photo file of `target` to now, so the sweep
    /// keeps it for the delay after the change (architecture.md, User photo storage, step 2).
    async fn touch_current(&self, target: UserId) -> Result<(), BusinessError> {
        if let Some(old) = self.user(target).await?.photo {
            self.photos
                .touch(&old, self.clock.now().to_whole_seconds())
                .await
                .map_err(|e| map_data_error(e, None))?;
        }
        Ok(())
    }

    /// The transaction of a photo change: X on the row of `target` (the caller's own, or
    /// another user's by an administrator), `photo_key` set to `key`, audited as `modify`
    /// `user` when it changes (architecture.md, User photo storage, step 3).
    async fn commit_photo(
        &self,
        caller: &Caller,
        target: UserId,
        key: Option<PhotoKey>,
    ) -> Result<ProfileView, BusinessError> {
        let central = &*self.central;
        let clock = &*self.clock;
        TxRunner::<B, D>::new(&*self.source)
            .run(|mut tx| async move {
                let result = async {
                    let mut user = if target == caller.user() {
                        actor::lock_active_user::<B, R::Users>(
                            &mut tx,
                            central.users(),
                            caller,
                            LockMode::Exclusive,
                        )
                        .await?
                    } else {
                        actor::lock_admin_and_target::<B, R::Users>(
                            &mut tx,
                            central.users(),
                            caller,
                            target,
                        )
                        .await?
                    };
                    if user.photo != key {
                        let before = user.clone();
                        user.photo = key;
                        users::update::<B, R::Users>(central.users(), &mut tx, &user).await?;
                        let mut audit = AuditWriter::for_caller(caller);
                        audit.central_modify(
                            PlatformAuditEntity::User,
                            user.id.get(),
                            changes::user(&before, &user),
                        );
                        audit
                            .finish(clock)?
                            .write_central::<B, R::AuditLog>(&mut tx, central.audit_log())
                            .await?;
                    }
                    Ok(profile_view(&user))
                }
                .await;
                (tx, result)
            })
            .await
    }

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
                    let instant = clock.now();
                    let now = instant.to_whole_seconds();
                    let found = calls::user_by_idp_subject::<B, R::Users>(
                        central.users(),
                        &mut tx,
                        subject,
                    )
                    .await?;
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
                            audit.central_modify(
                                PlatformAuditEntity::User,
                                id.get(),
                                vec![AuditChange::values(
                                    "admin",
                                    AuditValue::Bool(false),
                                    AuditValue::Bool(true),
                                )],
                            );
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
                        .finish_at(instant)?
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

/// The login of an existing profile `id`: locked, refused when deactivated (FR-IDN-014), then
/// made administrator by the first-administrator rule when it applies (FR-ACC-012), audited as
/// `modify` `user`. For the configured `sub`, one `lock_admins` with X locks every `users` row
/// and gap, the user's own row included (the `is_admin = 1` read has no index; data-integrity-
/// and-concurrency.md, Rule enforcement FR-ACC-012), so the row is never locked S or X before
/// that scan; otherwise the user's row is locked S.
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
    let (mode, admins) = if first_admin {
        let admins =
            calls::lock_admins::<B, R::Users>(central.users(), tx, LockMode::Exclusive).await?;
        (LockMode::Exclusive, Some(admins))
    } else {
        (LockMode::Shared, None)
    };
    // For the configured `sub` the row is already held X by the scan: a current read (L7).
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
    if admins.as_ref().is_some_and(Vec::is_empty) && !user.is_admin() {
        let before = user.clone();
        user.set_admin(true);
        users::update::<B, R::Users>(central.users(), tx, &user).await?;
        audit.central_modify(
            PlatformAuditEntity::User,
            user.id.get(),
            changes::user(&before, &user),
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
    let admins = calls::lock_admins::<B, R::Users>(central.users(), tx, LockMode::Shared).await?;
    Ok(admins.is_empty())
}

/// Inserts the profile of a first login. A concurrent first login of the same `sub` is
/// serialised by the uniqueness of the `sub` (data-integrity-and-concurrency.md, Rule enforcement):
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
    calls::create_user::<B, R::Users>(central.users(), tx, new)
        .await
        .map_err(|error| match error {
            DataError::UniqueViolation { constraint } if users::TABLE.reruns(constraint) => {
                OpError::data(DataError::Retryable, users::TABLE)
            }
            error => OpError::data(error, users::TABLE),
        })
}

/// The validated fields of a profile edit (FR-IDN-022): `None` leaves a field unchanged,
/// `Some(None)` clears it (web-api.md Representation, Update).
#[derive(Debug, Default)]
#[allow(
    clippy::option_option,
    reason = "PATCH: omitted is unchanged, null clears (web-api.md Representation)"
)]
struct ProfileEdit {
    name: Option<Option<Name64>>,
    email: Option<Option<Email>>,
    displayname: Option<Option<Name200>>,
}

impl ProfileEdit {
    /// Parses `patch`: each text trimmed, empty meaning absent (FR-PLT-006); `name` 1–64 code
    /// points, `email` a WHATWG valid e-mail address of 1–64 code points, `displayname` 1–200
    /// code points (FR-IDN-022).
    fn parse(patch: &ProfilePatch) -> Result<Self, BusinessError> {
        let mut fields = Fields::new();
        let name = edit(&mut fields, "name", patch.name.as_ref(), Name64::new);
        let email = edit(&mut fields, "email", patch.email.as_ref(), Email::new);
        let displayname = edit(
            &mut fields,
            "displayname",
            patch.displayname.as_ref(),
            Name200::new,
        );
        fields.finish()?;
        Ok(Self {
            name,
            email,
            displayname,
        })
    }

    /// Applies the edit to `user` (FR-IDN-007, FR-IDN-008: the planner profile only).
    fn apply(&self, user: &mut User) {
        if let Some(name) = &self.name {
            user.set_name(name.clone());
        }
        if let Some(email) = &self.email {
            user.set_email(email.clone());
        }
        if let Some(displayname) = &self.displayname {
            user.displayname.clone_from(displayname);
        }
    }
}

/// One field of a profile edit: absent is unchanged, `null` clears, text is parsed by `new`
/// after trimming, empty meaning absent (FR-PLT-006).
#[allow(
    clippy::option_option,
    reason = "PATCH: omitted is unchanged, null clears (web-api.md Representation)"
)]
fn edit<T>(
    fields: &mut Fields,
    name: &'static str,
    value: Option<&Option<String>>,
    new: impl FnOnce(&str) -> Result<T, ValueError>,
) -> Option<Option<T>> {
    match value? {
        None => Some(None),
        Some(text) => fields.check(name, optional_text(text, new), "FR-IDN-022"),
    }
}

/// The deactivation transaction (FR-IDN-010, FR-IDN-012, FR-IDN-014, FR-IDN-018…020,
/// FR-IDN-028; data-integrity-and-concurrency.md, Rule enforcement and Other composite
/// operations), locks in L3 order: X on every `projects` row where the user is `owner`,
/// ascending id; X on every administrator row and on the user; X on the user's roles, whose
/// owner roles decide FR-IDN-018 (L7: read after the locks with a locking read); the tokens
/// revoked with their locks; the sessions. Audit: `modify` `user`, `delete` `role` per role,
/// `modify` `token` per token revoked (FR-AUD-014).
async fn deactivate<B, R, C>(
    tx: &mut B::Tx<'_>,
    central: &R,
    clock: &C,
    caller: &Caller,
    target: UserId,
) -> Result<AdminUserView, OpError>
where
    B: IDataBackend,
    R: ICentralRepositories<B>,
    C: IClock,
{
    let owned =
        calls::owned_projects::<B, R::ProjectRoles>(central.project_roles(), tx, target).await?;
    for project in &owned {
        projects::get_locked::<B, R::Projects>(
            central.projects(),
            tx,
            project,
            LockMode::Exclusive,
        )
        .await?;
    }
    let admins =
        calls::lock_admins::<B, R::Users>(central.users(), tx, LockMode::Exclusive).await?;
    match admins.iter().find(|u| u.id == caller.user()) {
        Some(acting) => {
            actor::active(Some(acting.clone()))?;
        }
        None => return Err(forbidden().into()),
    }
    let mut user = match admins.iter().find(|u| u.id == target) {
        Some(user) => user.clone(),
        None => users::get_locked::<B, R::Users>(central.users(), tx, &target, LockMode::Exclusive)
            .await?
            .ok_or_else(user_not_found)?,
    };
    if user.is_deactivated() {
        return Err(entity_refusal(EntityError::UserAlreadyDeactivated).into());
    }
    // L7: the plain read of `owned` only chose the `projects` rows to lock and may predate the
    // locks. The user's roles are re-read with a locking read, X because they are deleted below
    // (L3: never S first). A project the user came to own meanwhile is not locked: the whole
    // transaction is re-run (L4), which then locks it in L3 order.
    let roles = project_roles::list_locked::<B, R::ProjectRoles>(
        central.project_roles(),
        tx,
        &ProjectRoleFilter {
            project: None,
            user: Some(target),
        },
        LockMode::Exclusive,
    )
    .await?;
    let mut owned_now: Vec<ProjectId> = roles
        .iter()
        .filter(|r| r.role == Role::Owner)
        .map(ProjectRole::project)
        .collect();
    owned_now.sort_unstable();
    if owned_now.iter().any(|p| !owned.contains(p)) {
        return Err(OpError::data(DataError::Retryable, project_roles::TABLE));
    }
    for project in &owned_now {
        last_holders::keep_an_owner::<B, R>(tx, central, *project, target, Leaving::Account)
            .await?;
    }
    last_holders::keep_an_administrator(&admins, target, Leaving::Account)?;
    let before = user.clone();
    user.deactivate().map_err(entity_refusal)?;
    users::update::<B, R::Users>(central.users(), tx, &user).await?;
    calls::delete_roles_of_user::<B, R::ProjectRoles>(central.project_roles(), tx, target).await?;
    let revoked =
        calls::revoke_tokens_of_user::<B, R::Tokens>(central.tokens(), tx, target).await?;
    // Session deletion is not audited (data-integrity-and-concurrency.md).
    calls::delete_sessions_of_user::<B, R::Sessions>(central.sessions(), tx, target).await?;
    let mut audit = AuditWriter::for_caller(caller);
    audit.central_modify(
        PlatformAuditEntity::User,
        user.id.get(),
        changes::user(&before, &user),
    );
    for role in &roles {
        audit.central(
            AuditAction::Delete,
            PlatformAuditEntity::Role,
            role.id.get(),
        );
    }
    // Each revocation is recorded with the token's own `DEVICE-ID` (FR-AUD-016).
    for (token, deviceid) in &revoked {
        audit.token(AuditAction::Modify, token.get(), deviceid);
    }
    audit
        .finish(clock)?
        .write_central::<B, R::AuditLog>(tx, central.audit_log())
        .await?;
    Ok(admin_user_view(&user))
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
    async fn login_start(&self, return_to: Option<&str>) -> Result<LoginRedirect, BusinessError> {
        // security.md, OIDC login, step 2: 32 CSPRNG bytes each, base64url; a `return` value
        // that is not a consent page path is ignored.
        let prelogin = Prelogin {
            state: base64url(&random_32()),
            nonce: base64url(&random_32()),
            verifier: base64url(&random_32()),
            expires: unix_seconds(self.clock.now().to_whole_seconds())
                + i64::from(PRELOGIN_LIFETIME),
            return_to: return_to
                .and_then(|path| return_path(path, &self.consent_path))
                .map(str::to_owned),
        };
        let authorization_url = self
            .idp
            .authorization_url(&prelogin.state, &prelogin.nonce, &prelogin.verifier)
            .await
            .map_err(|e| idp_refusal(&e))?;
        Ok(LoginRedirect {
            authorization_url,
            prelogin: prelogin.encode(),
            max_age: PRELOGIN_LIFETIME,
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
            .and_then(|text| Prelogin::decode(text, &self.consent_path))
            .ok_or_else(login_invalid)?;
        let now = unix_seconds(self.clock.now().to_whole_seconds());
        if now >= prelogin.expires {
            return Err(login_invalid());
        }
        let state_matches = input
            .state
            .as_deref()
            .is_some_and(|s| constant_time_eq(s.as_bytes(), prelogin.state.as_bytes()));
        if !state_matches {
            return Err(login_invalid());
        }
        // Step 3: a response without `code`, or with `error` (for example the user cancelled
        // at the provider), is an invalid login, logged at INFO (security.md, Login refusals).
        let code = match (input.code.as_deref(), input.error.as_deref()) {
            (Some(code), None) => code,
            (code, error) => {
                tracing::info!(
                    error = error.unwrap_or_default(),
                    code_present = code.is_some(),
                    "OIDC login refused: the authorization response carries no code or an error"
                );
                return Err(login_invalid());
            }
        };
        // Step 3: the cookie is used once. Its `state` is recorded when it is accepted for the
        // code exchange, until its expiry; a second presentation, even with a new code that the
        // provider issued for the same authorization request, is refused (user decision
        // 2026-12-02, task #188). The refusals above consume nothing.
        if !self
            .consumed
            .consume(&prelogin.state, prelogin.expires, now)
        {
            tracing::info!("OIDC login refused: the pre-login cookie was already used");
            return Err(login_invalid());
        }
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
            return_to: prelogin.return_to,
        })
    }

    async fn user_card(&self, caller: &Caller, user_id: u32) -> Result<UserCard, BusinessError> {
        // Any session or any valid token (FR-AUTH-027), whose acting user is active
        // (security.md, Authorisation: FORBIDDEN for a deactivated acting user).
        actor::active_user::<B, R::Users>(self.central.users(), caller).await?;
        let id = user_path(user_id)?;
        let user = self.user(id).await?;
        Ok(user_card(&user))
    }

    async fn user_photo(&self, caller: &Caller, user_id: u32) -> Result<Vec<u8>, BusinessError> {
        // Any session or any valid token (FR-AUTH-027), whose acting user is active
        // (security.md, Authorisation); no photo, or a key whose file is absent, is
        // `IDN_NO_PHOTO` (FR-IDN-032; architecture.md, User photo storage).
        actor::active_user::<B, R::Users>(self.central.users(), caller).await?;
        let user = self.user(user_path(user_id)?).await?;
        let Some(key) = user.photo else {
            return Err(no_photo());
        };
        self.photos
            .read(&key)
            .await
            .map_err(|e| map_data_error(e, None))?
            .ok_or_else(no_photo)
    }

    async fn own_profile(&self, caller: &Caller) -> Result<ProfileView, BusinessError> {
        require_session(caller)?;
        let user = actor::active_user::<B, R::Users>(self.central.users(), caller).await?;
        Ok(profile_view(&user))
    }

    async fn update_own_profile(
        &self,
        caller: &Caller,
        patch: &ProfilePatch,
    ) -> Result<ProfileView, BusinessError> {
        require_session(caller)?;
        let edit = ProfileEdit::parse(patch)?;
        self.edit_profile(caller, caller.user(), &edit).await
    }

    async fn set_own_photo(
        &self,
        caller: &Caller,
        input: &PhotoInput,
    ) -> Result<ProfileView, BusinessError> {
        require_session(caller)?;
        actor::active_user::<B, R::Users>(self.central.users(), caller).await?;
        self.set_photo(caller, caller.user(), &input.content).await
    }

    async fn remove_own_photo(&self, caller: &Caller) -> Result<ProfileView, BusinessError> {
        require_session(caller)?;
        actor::active_user::<B, R::Users>(self.central.users(), caller).await?;
        self.remove_photo(caller, caller.user()).await
    }

    async fn list_users(
        &self,
        caller: &Caller,
        input: &PlanningListInput,
    ) -> Result<UserListView, BusinessError> {
        let users = self.central.users();
        actor::admin_session::<B, R::Users>(users, caller).await?;
        let request = page_request(&input.page)?;
        let asked = PlanningFilter::<UserState>::parse(&input.filter, "state", "FR-IDN-035")?;
        let filter = UserListFilter {
            state: asked.value,
            search: asked.name_search(|id| UserId::new(id).ok()),
        };
        let any_state = UserListFilter {
            state: None,
            ..filter.clone()
        };
        let (filter, any_state, asked_page) = (&filter, &any_state, &request);
        // The page and the counts, with plain reads, see one snapshot.
        let (page, counts) = TxRunner::<B, D>::new(&*self.source)
            .run(|mut tx| async move {
                let result = async {
                    let page =
                        calls::users_by_name::<B, R::Users>(users, &mut tx, filter, asked_page)
                            .await?;
                    let counts =
                        calls::users_by_state::<B, R::Users>(users, &mut tx, any_state).await?;
                    Ok((page, counts))
                }
                .await;
                (tx, result)
            })
            .await?;
        let all = counts.active.saturating_add(counts.deactivated);
        let empty = page.items.is_empty().then(|| asked.why_empty(all));
        Ok(UserListView {
            page: result_page(page, &request, |user| admin_user_view(&user)),
            state: asked.value,
            search: asked.search,
            active: counts.active,
            deactivated: counts.deactivated,
            all,
            empty,
        })
    }

    async fn user_profile(
        &self,
        caller: &Caller,
        user_id: u32,
    ) -> Result<ProfileView, BusinessError> {
        actor::admin_session::<B, R::Users>(self.central.users(), caller).await?;
        let id = user_path(user_id)?;
        let user = self.user(id).await?;
        Ok(profile_view(&user))
    }

    async fn update_user_profile(
        &self,
        caller: &Caller,
        user_id: u32,
        patch: &ProfilePatch,
    ) -> Result<ProfileView, BusinessError> {
        actor::admin_session::<B, R::Users>(self.central.users(), caller).await?;
        let id = user_path(user_id)?;
        let edit = ProfileEdit::parse(patch)?;
        self.edit_profile(caller, id, &edit).await
    }

    async fn set_user_photo(
        &self,
        caller: &Caller,
        user_id: u32,
        input: &PhotoInput,
    ) -> Result<ProfileView, BusinessError> {
        actor::admin_session::<B, R::Users>(self.central.users(), caller).await?;
        let target = user_path(user_id)?;
        self.user(target).await?;
        self.set_photo(caller, target, &input.content).await
    }

    async fn remove_user_photo(
        &self,
        caller: &Caller,
        user_id: u32,
    ) -> Result<ProfileView, BusinessError> {
        actor::admin_session::<B, R::Users>(self.central.users(), caller).await?;
        self.remove_photo(caller, user_path(user_id)?).await
    }

    async fn deactivate_user(
        &self,
        caller: &Caller,
        user_id: u32,
    ) -> Result<AdminUserView, BusinessError> {
        actor::admin_session::<B, R::Users>(self.central.users(), caller).await?;
        let target = user_path(user_id)?;
        let central = &*self.central;
        let clock = &*self.clock;
        TxRunner::<B, D>::new(&*self.source)
            .run(|mut tx| async move {
                let result = deactivate::<B, R, C>(&mut tx, central, clock, caller, target).await;
                (tx, result)
            })
            .await
    }

    async fn reactivate_user(
        &self,
        caller: &Caller,
        user_id: u32,
    ) -> Result<AdminUserView, BusinessError> {
        actor::admin_session::<B, R::Users>(self.central.users(), caller).await?;
        let target = user_path(user_id)?;
        let central = &*self.central;
        let clock = &*self.clock;
        TxRunner::<B, D>::new(&*self.source)
            .run(|mut tx| async move {
                let result = async {
                    let mut user = actor::lock_admin_and_target::<B, R::Users>(
                        &mut tx,
                        central.users(),
                        caller,
                        target,
                    )
                    .await?;
                    // FR-IDN-015, FR-IDN-029; no role or token is restored (FR-IDN-016).
                    let before = user.clone();
                    user.reactivate().map_err(entity_refusal)?;
                    users::update::<B, R::Users>(central.users(), &mut tx, &user).await?;
                    let mut audit = AuditWriter::for_caller(caller);
                    audit.central_modify(
                        PlatformAuditEntity::User,
                        user.id.get(),
                        changes::user(&before, &user),
                    );
                    audit
                        .finish(clock)?
                        .write_central::<B, R::AuditLog>(&mut tx, central.audit_log())
                        .await?;
                    Ok(admin_user_view(&user))
                }
                .await;
                (tx, result)
            })
            .await
    }
}
