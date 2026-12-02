//! The checks on the acting user of an operation that is not project-scoped: the
//! administrator-only operations of the WEBSITE (FR-ACC-007, FR-ACC-010, FR-ACC-013,
//! FR-ACC-021, FR-AUTH-019) and the caller's own profile and tokens (FR-IDN-007,
//! FR-AUTH-017).
//!
//! The acting user's `users` row decides the operation, so a write reads it with a locking
//! read in its transaction (L1, L2; data-integrity-and-concurrency.md, Permission check in
//! writes) and a read with a plain read. A deactivated acting user is refused with
//! `FORBIDDEN`, as in the permission check of project writes (a request already in flight when
//! the user was deactivated).

use planner_business_contracts::caller::Caller;
use planner_business_contracts::error::BusinessError;
use planner_data::backend::IDataBackend;
use planner_data::capabilities::CentralScope;
use planner_data::page::LockMode;
use planner_data::repositories::IUserRepository;
use planner_domain::entities::User;
use planner_domain::ids::UserId;

use crate::internal::plumbing::central::users;
use crate::internal::refusal::{data_error, forbidden, internal, require_session, user_not_found};
use crate::internal::tx_runner::OpError;

/// The acting user of `caller`, active, read with a plain read (reads that decide nothing).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send so callers need no auto-trait leakage through \
              `&mut B::Tx<'_>`, which rustc cannot prove (rust-lang/rust#100013)"
)]
pub fn active_user<B, U>(
    repository: &U,
    caller: &Caller,
) -> impl Future<Output = Result<User, BusinessError>> + Send
where
    B: IDataBackend,
    U: IUserRepository<B> + Sync,
{
    async move {
        let user = repository
            .get(None, &CentralScope, &caller.user())
            .await
            .map_err(|e| data_error(e, users::TABLE))?;
        active(user)
    }
}

/// The acting user of a session `caller` who is an administrator, read with a plain read;
/// `FORBIDDEN` for a token caller or a user who is not an administrator (FR-ACC-007,
/// FR-AUTH-019).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send so callers need no auto-trait leakage through \
              `&mut B::Tx<'_>`, which rustc cannot prove (rust-lang/rust#100013)"
)]
pub fn admin_session<B, U>(
    repository: &U,
    caller: &Caller,
) -> impl Future<Output = Result<User, BusinessError>> + Send
where
    B: IDataBackend,
    U: IUserRepository<B> + Sync,
{
    async move {
        require_session(caller)?;
        let user = active_user::<B, U>(repository, caller).await?;
        administrator(user)
    }
}

/// The acting user of `caller`, active, locked with `mode` in the write's transaction (L1).
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send so callers need no auto-trait leakage through \
              `&mut B::Tx<'_>`, which rustc cannot prove (rust-lang/rust#100013)"
)]
pub fn lock_active_user<B, U>(
    tx: &mut B::Tx<'_>,
    repository: &U,
    caller: &Caller,
    mode: LockMode,
) -> impl Future<Output = Result<User, OpError>> + Send
where
    B: IDataBackend,
    U: IUserRepository<B> + Sync,
{
    async move {
        let user = users::get_locked::<B, U>(repository, tx, &caller.user(), mode).await?;
        Ok(active(user)?)
    }
}

/// The acting user of a session `caller` who is an administrator, locked with `mode` in the
/// write's transaction (L1); `FORBIDDEN` for a token caller or a user who is not an
/// administrator.
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send so callers need no auto-trait leakage through \
              `&mut B::Tx<'_>`, which rustc cannot prove (rust-lang/rust#100013)"
)]
pub fn lock_admin_session<B, U>(
    tx: &mut B::Tx<'_>,
    repository: &U,
    caller: &Caller,
    mode: LockMode,
) -> impl Future<Output = Result<User, OpError>> + Send
where
    B: IDataBackend,
    U: IUserRepository<B> + Sync,
{
    async move {
        require_session(caller)?;
        let user = lock_active_user::<B, U>(tx, repository, caller, mode).await?;
        Ok(administrator(user)?)
    }
}

/// The locks of an administrator's operation on another user's row: the acting administrator
/// (S) and the `target` row (X), in ascending id (L3); one X lock when they are the same user.
/// Returns the target; `NOT_FOUND` when it has no profile.
#[expect(
    clippy::manual_async_fn,
    reason = "the future is declared Send so callers need no auto-trait leakage through \
              `&mut B::Tx<'_>`, which rustc cannot prove (rust-lang/rust#100013)"
)]
pub fn lock_admin_and_target<B, U>(
    tx: &mut B::Tx<'_>,
    repository: &U,
    caller: &Caller,
    target: UserId,
) -> impl Future<Output = Result<User, OpError>> + Send
where
    B: IDataBackend,
    U: IUserRepository<B> + Sync,
{
    async move {
        require_session(caller)?;
        let acting = caller.user();
        if acting == target {
            let row =
                users::get_locked::<B, U>(repository, tx, &acting, LockMode::Exclusive).await?;
            return Ok(administrator(active(row)?)?);
        }
        let mode = |id: UserId| {
            if id == target {
                LockMode::Exclusive
            } else {
                LockMode::Shared
            }
        };
        let (low, high) = if acting < target {
            (acting, target)
        } else {
            (target, acting)
        };
        let low_row = users::get_locked::<B, U>(repository, tx, &low, mode(low)).await?;
        let high_row = users::get_locked::<B, U>(repository, tx, &high, mode(high)).await?;
        let (acting_row, target_row) = if acting < target {
            (low_row, high_row)
        } else {
            (high_row, low_row)
        };
        administrator(active(acting_row)?)?;
        Ok(target_row.ok_or_else(user_not_found)?)
    }
}

/// `user`, refused unless it exists and is active.
pub fn active(user: Option<User>) -> Result<User, BusinessError> {
    match user {
        // Users are never deleted (FR-IDN-011): a `Caller` naming no user is a defect.
        None => Err(internal("the acting user has no users row")),
        Some(user) if user.is_deactivated() => Err(forbidden()),
        Some(user) => Ok(user),
    }
}

/// `user`, refused with `FORBIDDEN` unless an administrator.
pub fn administrator(user: User) -> Result<User, BusinessError> {
    if user.is_admin() {
        Ok(user)
    } else {
        Err(forbidden())
    }
}
