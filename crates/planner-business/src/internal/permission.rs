//! Permission check: the effective permission of security.md (Authorisation) and its locked
//! re-check in every write (data-integrity-and-concurrency.md, Permission check in writes).
//!
//! [`effective_permission`] is the pure evaluation of the security.md table over the caller
//! kind, the administrator status and the project role (FR-ACC-002…006, FR-AUTH-008,
//! FR-AUTH-046, BR-ACC-003): a token carries no grant and gives exactly its user's role.
//! [`Need`] states what an operation requires; [`EffectivePermission::require`] refuses an
//! unmet need with `FORBIDDEN`, requirement FR-ACC-024, naming the caller's role (`None` when
//! it holds none) and the least role that permits the operation (W18, web-api.md Role
//! refusals). Only a project that does not exist or is not active is `NOT_FOUND`.
//!
//! [`PermissionCheck::check_write`] reads the rows the rule depends on with locking reads, in
//! L3 order, inside the write's own transaction (L1, L2): S on the `projects` row
//! (`state = 'active'`), S on the acting user's `users` row (`is_deactivated = 0`, `is_admin`
//! read here), S on the `project_roles` row (`project_id`, `user_id`) with the gap lock of a
//! missing row, and, for a token caller, S on the `tokens` row (not revoked, access credential
//! and token not expired, device matches). An operation that itself needs X on one of these
//! rows passes it in [`LockModes`] (L3: never S first and X later).
//! [`PermissionCheck::check_read`] applies the same rules with plain reads (L1 applies to
//! writes only).

use planner_business_contracts::caller::Caller;
use planner_business_contracts::error::{BusinessError, Code, ErrorExtension, ErrorKind};
use planner_data::backend::IDataBackend;
use planner_data::capabilities::CentralScope;
use planner_data::error::DataError;
use planner_data::page::LockMode;
use planner_data::repositories::{
    IProjectRepository, IProjectRoleRepository, ITokenRepository, IUserRepository,
};
use planner_domain::entities::{Project, ProjectRole, Token, User};
use planner_domain::enums::{ProjectState, Role};
use planner_domain::ids::UserId;
use planner_domain::time::UtcDateTime;
use planner_domain::values::{CliDeviceId, DeviceId, ProjectName};

use crate::internal::clock::IClock;

// ---------------------------------------------------------------------------------------------
// Effective permission (pure)
// ---------------------------------------------------------------------------------------------

/// The kind of caller, as the security.md Authorisation table distinguishes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallerKind {
    /// A WEBSITE session.
    Session,
    /// A token of either kind: it carries no grant (FR-AUTH-008).
    Token,
}

/// The access level of an effective permission (security.md Authorisation: **R**, **W**).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    /// Only operations that change no state.
    Read,
    /// Every operation the role permits.
    ReadWrite,
}

/// What an operation requires (web-api.md Resource map: **R**, **W** and the roles;
/// actors-and-roles.md Permission summary).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Need {
    /// **R**: consult the project.
    Read,
    /// **W** and a role that may change the project: `member`, `owner` or administrator
    /// (Work Items, comments, tags, Sprints, Releases, card moves and orders).
    Write,
    /// **R** and the `owner` role or administrator status: the project user search
    /// (FR-ACC-019, FR-ACC-020, BR-ACC-003; security.md Authorisation).
    OwnerRead,
    /// **W** and the `owner` role or administrator status: the project settings,
    /// membership, board configuration and the project description (FR-ACC-008, FR-KBN-016,
    /// FR-KBN-023, FR-PRJ-010).
    OwnerWrite,
    /// A comment edit or deletion, whose rights depend on the authorship, known only once the
    /// comment is read (FR-CMT-006, FR-CMT-007, FR-CMT-010). The check grants it to every
    /// caller it does not refuse otherwise (token, deactivated user), a caller without a role
    /// included, so that the refusal of FR-ACC-024 can name the least role for that comment;
    /// the operation MUST then decide with [`EffectivePermission::require_comment_change`].
    CommentChange,
}

impl Need {
    /// The least role, in the order `viewer`, `member`, `owner`, that satisfies the need
    /// (web-api.md Role refusals); for [`Need::CommentChange`], the least role whatever the
    /// authorship, `member`.
    #[must_use]
    pub const fn required_role(self) -> Role {
        match self {
            Self::Read => Role::Viewer,
            Self::Write | Self::CommentChange => Role::Member,
            Self::OwnerRead | Self::OwnerWrite => Role::Owner,
        }
    }
}

/// The effective permission of a caller in one project (security.md Authorisation).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EffectivePermission {
    level: Option<Level>,
    owner: bool,
    role: Option<Role>,
}

/// Evaluates the security.md Authorisation table (FR-ACC-002…006, FR-AUTH-008, FR-AUTH-046,
/// BR-ACC-001, BR-ACC-003).
///
/// | Caller | Administrator | Role | Effective |
/// |--------|---------------|------|-----------|
/// | session | yes | any or none | every operation |
/// | session | no | `owner` / `member` / `viewer` | the role's rights |
/// | session | no | none | none: 403, FR-ACC-024 |
/// | token, either kind | yes or no | `owner` / `member` / `viewer` | the role's rights |
/// | token, either kind | yes or no | none | none: 403, FR-ACC-024 (FR-AUTH-046) |
///
/// Administrators hold every right of every role (BR-ACC-003), the owner's included, on the
/// WEBSITE only: through a token an administrator has exactly the role held.
#[must_use]
pub const fn effective_permission(
    caller: CallerKind,
    is_admin: bool,
    role: Option<Role>,
) -> EffectivePermission {
    let (level, owner) = match (caller, is_admin, role) {
        (CallerKind::Session, true, _) => (Some(Level::ReadWrite), true),
        (CallerKind::Session | CallerKind::Token, _, Some(role)) => {
            (Some(role_level(role)), role_owner(role))
        }
        (CallerKind::Session | CallerKind::Token, _, None) => (None, false),
    };
    EffectivePermission { level, owner, role }
}

/// The level a role permits: `read+write` for `owner` and `member`, `read` for `viewer`.
const fn role_level(role: Role) -> Level {
    match role {
        Role::Owner | Role::Member => Level::ReadWrite,
        Role::Viewer => Level::Read,
    }
}

/// Whether the role holds the owner's rights (the project settings, FR-ACC-008).
const fn role_owner(role: Role) -> bool {
    matches!(role, Role::Owner)
}

impl EffectivePermission {
    /// The access level; `None` when the caller cannot read the project.
    #[must_use]
    pub const fn level(&self) -> Option<Level> {
        self.level
    }

    /// Whether the caller can read the project.
    #[must_use]
    pub const fn can_read(&self) -> bool {
        self.level.is_some()
    }

    /// Whether the caller holds the owner's rights: the `owner` role, or administrator status
    /// (BR-ACC-003). Bounded by [`EffectivePermission::level`].
    #[must_use]
    pub const fn is_owner(&self) -> bool {
        self.owner
    }

    /// The caller's role in the project, if any (BR-ACC-001: exactly three roles).
    #[must_use]
    pub const fn role(&self) -> Option<Role> {
        self.role
    }

    /// Whether the permission satisfies `need`.
    #[must_use]
    pub const fn allows(&self, need: Need) -> bool {
        let write = matches!(self.level, Some(Level::ReadWrite));
        match need {
            Need::Read => self.level.is_some(),
            Need::Write => write,
            Need::OwnerRead => self.level.is_some() && self.owner,
            Need::OwnerWrite => write && self.owner,
            Need::CommentChange => true,
        }
    }

    /// Whether the caller may edit or delete a comment: its author while holding the `member`
    /// or `owner` role, a user with the `owner` role, or an administrator (FR-CMT-006,
    /// FR-CMT-007, FR-CMT-010); always with **W**.
    #[must_use]
    pub const fn allows_comment_change(&self, is_author: bool) -> bool {
        let write = matches!(self.level, Some(Level::ReadWrite));
        let author_rights = is_author && matches!(self.role, Some(Role::Member | Role::Owner));
        write && (self.owner || author_rights)
    }

    /// Refuses unless the permission satisfies `need`, with the role refusal of FR-ACC-024
    /// ([`role_refusal`]), also when the caller holds no role (W18).
    pub fn require(&self, need: Need) -> Result<(), BusinessError> {
        if self.allows(need) {
            Ok(())
        } else {
            Err(role_refusal(self.role, need.required_role()))
        }
    }

    /// As [`EffectivePermission::require`], for a comment edit or deletion
    /// ([`EffectivePermission::allows_comment_change`]): the least role is `member` for its
    /// author and `owner` otherwise (web-api.md Role refusals).
    pub fn require_comment_change(&self, is_author: bool) -> Result<(), BusinessError> {
        if self.allows_comment_change(is_author) {
            Ok(())
        } else {
            let required = if is_author { Role::Member } else { Role::Owner };
            Err(role_refusal(self.role, required))
        }
    }
}

/// `NOT_FOUND` for a project that is absent or not active (web-api.md Status mapping; an
/// existing active project where the caller holds no role is a role refusal, W18).
fn project_not_found() -> BusinessError {
    BusinessError::new(
        ErrorKind::NotFound,
        Code::NotFound,
        "The project does not exist.",
    )
}

/// `FORBIDDEN`, requirement FR-ACC-024, because the caller's role in the project, `caller`
/// (`None` when it holds none), does not permit the operation, whose least role is `required`
/// (web-api.md Role refusals). The refusal states nothing else about the project.
#[must_use]
pub fn role_refusal(caller: Option<Role>, required: Role) -> BusinessError {
    let required_text = required.as_str();
    let detail = match caller {
        Some(role) => format!(
            "Your role in this project ({}) does not permit this operation; the least role \
             that permits it is {required_text}.",
            role.as_str()
        ),
        None => format!(
            "You hold no role in this project; the least role that permits this operation is \
             {required_text}."
        ),
    };
    BusinessError::new(ErrorKind::Forbidden, Code::Forbidden, detail)
        .with_requirement("FR-ACC-024")
        .with_extension(ErrorExtension::RoleRefusal {
            caller_role: caller,
            required_role: required,
        })
}

/// `FORBIDDEN` without requirement: a deactivated acting user (security.md Authorisation).
fn forbidden() -> BusinessError {
    BusinessError::new(
        ErrorKind::Forbidden,
        Code::Forbidden,
        "The caller's level or role does not permit this operation.",
    )
}

// ---------------------------------------------------------------------------------------------
// Check against the stored rows
// ---------------------------------------------------------------------------------------------

/// Why a permission check did not grant the operation.
#[derive(Debug)]
pub enum CheckError {
    /// The rows refuse the operation; the error carries its code (web-api.md Status mapping).
    Refused(BusinessError),
    /// A read failed. A `DataError::Retryable` here is retried with the whole operation (L4).
    Data(DataError),
}

impl From<DataError> for CheckError {
    fn from(error: DataError) -> Self {
        Self::Data(error)
    }
}

impl From<BusinessError> for CheckError {
    fn from(error: BusinessError) -> Self {
        Self::Refused(error)
    }
}

/// The lock taken on each row of the write check: S by default; X for an operation that
/// itself needs X on that row (membership change, user deactivation), taken at its first lock
/// (L3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LockModes {
    /// The `projects` row of the target project.
    pub project: LockMode,
    /// The acting user's `users` row.
    pub user: LockMode,
    /// The `project_roles` row (`project_id`, `user_id`) of the acting user.
    pub role: LockMode,
    /// The `tokens` row of a token caller.
    pub token: LockMode,
}

impl LockModes {
    /// S on every row (data-integrity-and-concurrency.md, Permission check in writes).
    pub const SHARED: Self = Self {
        project: LockMode::Shared,
        user: LockMode::Shared,
        role: LockMode::Shared,
        token: LockMode::Shared,
    };
}

impl Default for LockModes {
    fn default() -> Self {
        Self::SHARED
    }
}

/// The rows a granted check read, and the caller's effective permission in the project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionGrant {
    /// The target project, `active`.
    pub project: Project,
    /// The acting user, not deactivated.
    pub user: User,
    /// The acting user's role in the project, if any.
    pub role: Option<ProjectRole>,
    /// The effective permission, which satisfied the operation's [`Need`].
    pub permission: EffectivePermission,
}

/// The permission check over the central repositories and the business clock (token expiry).
#[derive(Debug)]
pub struct PermissionCheck<'a, P, U, R, T, C> {
    projects: &'a P,
    users: &'a U,
    roles: &'a R,
    tokens: &'a T,
    clock: &'a C,
}

impl<'a, P, U, R, T, C> PermissionCheck<'a, P, U, R, T, C> {
    /// A check over `projects`, `users`, `project_roles` and `tokens`, with `clock` for the
    /// token expiry (FR-AUTH-026).
    #[must_use]
    pub const fn new(
        projects: &'a P,
        users: &'a U,
        roles: &'a R,
        tokens: &'a T,
        clock: &'a C,
    ) -> Self {
        Self {
            projects,
            users,
            roles,
            tokens,
            clock,
        }
    }

    /// The locked check of a write to `project` by `caller`, in the write's transaction `tx`
    /// (data-integrity-and-concurrency.md, Permission check in writes): locks the rows in L3
    /// order with `modes`, then refuses an absent or not active project (`NOT_FOUND`), an
    /// unknown or revoked token, an expired access credential or token, or a device mismatch
    /// (`TOKEN_INVALID`, `TOKEN_REVOKED`, `TOKEN_EXPIRED`, `DEVICE_MISMATCH`), a deactivated
    /// acting user (`FORBIDDEN`) and an unmet `need`, no role included (`FORBIDDEN`,
    /// FR-ACC-024).
    #[expect(
        clippy::manual_async_fn,
        reason = "the future is declared Send so callers need no auto-trait leakage through \
                  `&mut B::Tx<'_>`, which rustc cannot prove (rust-lang/rust#100013)"
    )]
    pub fn check_write<B>(
        &self,
        tx: &mut B::Tx<'_>,
        caller: &Caller,
        project: &ProjectName,
        need: Need,
        modes: LockModes,
    ) -> impl Future<Output = Result<PermissionGrant, CheckError>> + Send
    where
        B: IDataBackend,
        P: IProjectRepository<B>,
        U: IUserRepository<B>,
        R: IProjectRoleRepository<B>,
        T: ITokenRepository<B>,
        P: Sync,
        U: Sync,
        R: Sync,
        T: Sync,
        C: IClock,
    {
        async move {
            self.locked_check::<B>(tx, caller, project, need, modes, None)
                .await
                .map(|(grant, _)| grant)
        }
    }

    /// [`PermissionCheck::check_write`] of an operation that also depends on the `users` row
    /// of `target`, another user: the role grant (FR-ACC-018, FR-ACC-022;
    /// data-integrity-and-concurrency.md, Rule enforcement). The target row is locked S
    /// together with the acting user's row, in ascending id, before the `project_roles` row
    /// (L3); when `target` is the acting user, its row is locked once, with `modes.user`.
    /// Returns the grant and the target row, `None` when no profile has that id.
    #[expect(
        clippy::manual_async_fn,
        reason = "the future is declared Send so callers need no auto-trait leakage through \
                  `&mut B::Tx<'_>`, which rustc cannot prove (rust-lang/rust#100013)"
    )]
    pub fn check_write_with_user<B>(
        &self,
        tx: &mut B::Tx<'_>,
        caller: &Caller,
        project: &ProjectName,
        need: Need,
        modes: LockModes,
        target: UserId,
    ) -> impl Future<Output = Result<(PermissionGrant, Option<User>), CheckError>> + Send
    where
        B: IDataBackend,
        P: IProjectRepository<B>,
        U: IUserRepository<B>,
        R: IProjectRoleRepository<B>,
        T: ITokenRepository<B>,
        P: Sync,
        U: Sync,
        R: Sync,
        T: Sync,
        C: IClock,
    {
        async move {
            let (grant, row) = self
                .locked_check::<B>(tx, caller, project, need, modes, Some(target))
                .await?;
            let row = if target == grant.user.id {
                Some(grant.user.clone())
            } else {
                row
            };
            Ok((grant, row))
        }
    }

    /// The locks and the decision of [`PermissionCheck::check_write`], with the `users` row
    /// of `target` locked S in ascending id with the acting user's (L3).
    #[expect(
        clippy::manual_async_fn,
        reason = "the future is declared Send so callers need no auto-trait leakage through \
                  `&mut B::Tx<'_>`, which rustc cannot prove (rust-lang/rust#100013)"
    )]
    fn locked_check<B>(
        &self,
        tx: &mut B::Tx<'_>,
        caller: &Caller,
        project: &ProjectName,
        need: Need,
        modes: LockModes,
        target: Option<UserId>,
    ) -> impl Future<Output = Result<(PermissionGrant, Option<User>), CheckError>> + Send
    where
        B: IDataBackend,
        P: IProjectRepository<B>,
        U: IUserRepository<B>,
        R: IProjectRoleRepository<B>,
        T: ITokenRepository<B>,
        P: Sync,
        U: Sync,
        R: Sync,
        T: Sync,
        C: IClock,
    {
        async move {
            // `projects`: the id is read by name, then the row is locked by id and its name and
            // state re-checked under the lock.
            let Some(found) = self.projects.find_by_name(Some(&mut *tx), project).await? else {
                return Err(project_not_found().into());
            };
            let locked = self
                .projects
                .get_locked(tx, &CentralScope, &found.id, modes.project)
                .await?;
            let project = active_project(locked, project)?;
            let acting = caller.user();
            let other = target.filter(|t| *t != acting);
            let mut user = None;
            let mut target_row = None;
            let mut ids = [Some(acting), other];
            ids.sort();
            for id in ids.into_iter().flatten() {
                if id == acting {
                    user = self
                        .users
                        .get_locked(tx, &CentralScope, &id, modes.user)
                        .await?;
                } else {
                    target_row = self
                        .users
                        .get_locked(tx, &CentralScope, &id, LockMode::Shared)
                        .await?;
                }
            }
            let role = self
                .roles
                .lock_by_project_user(tx, project.id, acting, modes.role)
                .await?;
            let token = match caller.token_id() {
                Some(id) => TokenRow::Read(
                    self.tokens
                        .get_locked(tx, &CentralScope, &id, modes.token)
                        .await?,
                ),
                None => TokenRow::Session,
            };
            let grant = self.decide(caller, project, user, role, token, need)?;
            Ok((grant, target_row))
        }
    }

    /// The check of a read of `project` by `caller`: the rules of
    /// [`PermissionCheck::check_write`] with plain reads (L1 applies to writes only).
    #[expect(
        clippy::manual_async_fn,
        reason = "the future is declared Send so callers need no auto-trait leakage through \
                  `&mut B::Tx<'_>`, which rustc cannot prove (rust-lang/rust#100013)"
    )]
    pub fn check_read<B>(
        &self,
        caller: &Caller,
        project: &ProjectName,
        need: Need,
    ) -> impl Future<Output = Result<PermissionGrant, CheckError>> + Send
    where
        B: IDataBackend,
        P: IProjectRepository<B>,
        U: IUserRepository<B>,
        R: IProjectRoleRepository<B>,
        T: ITokenRepository<B>,
        P: Sync,
        U: Sync,
        R: Sync,
        T: Sync,
        C: IClock,
    {
        async move {
            let found = self.projects.find_by_name(None, project).await?;
            let project = active_project(found, project)?;
            let user = self.users.get(None, &CentralScope, &caller.user()).await?;
            let role = self
                .roles
                .find_by_project_user(None, project.id, caller.user())
                .await?;
            let token = match caller.token_id() {
                Some(id) => TokenRow::Read(self.tokens.get(None, &CentralScope, &id).await?),
                None => TokenRow::Session,
            };
            self.decide(caller, project, user, role, token, need)
        }
    }

    /// [`PermissionCheck::check_read`] with its plain reads in `tx`, so that a read that runs
    /// every statement on one connection checks permission on it too (business-outputs.md
    /// Board read, card page read).
    #[expect(
        clippy::manual_async_fn,
        reason = "the future is declared Send so callers need no auto-trait leakage through \
                  `&mut B::Tx<'_>`, which rustc cannot prove (rust-lang/rust#100013)"
    )]
    pub fn check_read_in<'b, B>(
        &'b self,
        tx: &'b mut B::Tx<'_>,
        caller: &'b Caller,
        project: &'b ProjectName,
        need: Need,
    ) -> impl Future<Output = Result<PermissionGrant, CheckError>> + Send + 'b
    where
        B: IDataBackend,
        P: IProjectRepository<B>,
        U: IUserRepository<B>,
        R: IProjectRoleRepository<B>,
        T: ITokenRepository<B>,
        P: Sync,
        U: Sync,
        R: Sync,
        T: Sync,
        C: IClock,
    {
        async move {
            let found = self.projects.find_by_name(Some(&mut *tx), project).await?;
            let project = active_project(found, project)?;
            let user = self
                .users
                .get(Some(&mut *tx), &CentralScope, &caller.user())
                .await?;
            let role = self
                .roles
                .find_by_project_user(Some(&mut *tx), project.id, caller.user())
                .await?;
            let token = match caller.token_id() {
                Some(id) => {
                    TokenRow::Read(self.tokens.get(Some(&mut *tx), &CentralScope, &id).await?)
                }
                None => TokenRow::Session,
            };
            self.decide(caller, project, user, role, token, need)
        }
    }

    /// Decides on the rows read: the token first (a deactivation revokes the user's tokens in
    /// its own transaction, FR-IDN-012), then the user, then the effective permission.
    fn decide(
        &self,
        caller: &Caller,
        project: Project,
        user: Option<User>,
        role: Option<ProjectRole>,
        token: TokenRow,
        need: Need,
    ) -> Result<PermissionGrant, CheckError>
    where
        C: IClock,
    {
        let kind = match token {
            TokenRow::Session => CallerKind::Session,
            TokenRow::Read(token) => {
                let device = match caller.device() {
                    DeviceId::Device(device) => Some(device),
                    DeviceId::Gui => None,
                };
                valid_token(token, self.clock.now().to_whole_seconds(), device.as_ref())?;
                CallerKind::Token
            }
        };
        let Some(user) = user else {
            // Users are never deleted (FR-IDN-011): a `Caller` naming no user is a defect.
            tracing::error!(
                user = caller.user().get(),
                "permission check: the acting user has no users row"
            );
            return Err(internal().into());
        };
        if user.is_deactivated() {
            // A deactivated acting user is refused with `FORBIDDEN`, administrator or not, for
            // example a request already in flight when the user was deactivated
            // (data-integrity-and-concurrency.md, Permission check in writes).
            return Err(forbidden().into());
        }
        let permission = effective_permission(kind, user.is_admin(), role.as_ref().map(|r| r.role));
        permission.require(need)?;
        Ok(PermissionGrant {
            project,
            user,
            role,
            permission,
        })
    }
}

/// The `tokens` row of the check: none for a session caller, the row read (or its absence)
/// for a token caller.
#[derive(Debug)]
enum TokenRow {
    /// A session caller: no token row.
    Session,
    /// A token caller: the row read for its token id, `None` when absent.
    Read(Option<Token>),
}

/// The project read for `name`, refused with `NOT_FOUND` unless it exists, still has that
/// name and is `active` (only active projects are visible, data-integrity-and-concurrency.md
/// Project provisioning and deletion).
fn active_project(project: Option<Project>, name: &ProjectName) -> Result<Project, CheckError> {
    match project {
        Some(p) if p.name() == name && p.state() == ProjectState::Active => Ok(p),
        _ => Err(project_not_found().into()),
    }
}

/// `token`, the row read for the credential or the token id of a request, refused unless it
/// exists, is not revoked, neither its access credential nor itself has expired at `now`, and it
/// is bound to `device`, the device of the request (FR-AUTH-002, FR-AUTH-010, FR-AUTH-011,
/// FR-AUTH-041; security.md, Request authentication): the one check of a token, at the
/// authentication of the request and again with the rows of each permission check.
///
/// # Errors
///
/// The first of those reasons, status 401.
pub fn valid_token(
    token: Option<Token>,
    now: UtcDateTime,
    device: Option<&CliDeviceId>,
) -> Result<Token, BusinessError> {
    let (code, detail) = match token {
        None => (Code::TokenInvalid, "The token is unknown."),
        Some(t) if t.revoked() => (Code::TokenRevoked, "The token is revoked."),
        Some(t) if t.access_expiresdt() <= now || t.expiresdt() <= now => {
            (Code::TokenExpired, "The token is expired.")
        }
        Some(t) if device != Some(t.deviceid()) => (
            Code::DeviceMismatch,
            "The DEVICE-ID differs from the token's device.",
        ),
        Some(t) => return Ok(t),
    };
    Err(BusinessError::new(ErrorKind::Unauthenticated, code, detail))
}

/// `INTERNAL`: a defect (web-api.md Status mapping, any other failure).
fn internal() -> BusinessError {
    BusinessError::new(ErrorKind::Internal, Code::Internal, "Internal error.")
}
