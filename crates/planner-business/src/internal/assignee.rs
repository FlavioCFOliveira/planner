//! The Work Item assignee rules shared by the units (web-api.md Work Item assignee, W20;
//! data-integrity-and-concurrency.md, Rule enforcement): the eligibility of a user given as
//! assignee (FR-WI-030, FR-WI-031), the assignee filter (FR-VIEW-034, FR-KBN-032), and the
//! `UserRef` of each distinct assignee of an output (FR-WI-037, FR-KBN-033).

use std::collections::BTreeMap;

use planner_business_contracts::dto::{AssigneeInput, UserRef};
use planner_business_contracts::error::{BusinessError, Code, ErrorExtension};
use planner_data::backend::IDataBackend;
use planner_data::page::LockMode;
use planner_domain::enums::Role;
use planner_domain::ids::{ProjectId, UserId};

use crate::internal::calls;
use crate::internal::outputs::user_ref;
use crate::internal::plumbing::central::users;
use crate::internal::refusal::{conflict, internal, not_found};
use crate::internal::repositories::ICentralRepositories;
use crate::internal::tx_runner::OpError;

/// `NOT_FOUND` naming `user`, an id of no user, with `requirement` (FR-WI-031 for an
/// assignment or creation, FR-VIEW-034 for a filter; web-api.md Work Item assignee).
#[must_use]
pub fn no_user(user: u32, requirement: &'static str) -> BusinessError {
    not_found(&format!("No user has user id {user}."))
        .with_requirement(requirement)
        .with_extension(ErrorExtension::UserId(user))
}

/// `WI_ASSIGNEE_INELIGIBLE` naming `user` (FR-WI-030).
#[must_use]
pub fn ineligible(user: u32) -> BusinessError {
    conflict(
        Code::WiAssigneeIneligible,
        "FR-WI-030",
        &format!(
            "Only a user who holds the owner or member role in this project can be assigned; \
             user id {user} holds neither."
        ),
    )
    .with_extension(ErrorExtension::UserId(user))
}

/// The eligibility of `user` as assignee of a Work Item of the project `project`, checked in
/// `tx` after the permission check and before any project row (FR-WI-030, FR-WI-031,
/// FR-WI-038; data-integrity-and-concurrency.md, Rule enforcement): S on the target `users`
/// row (none, or an id beyond the `users` id range: `NOT_FOUND`, FR-WI-031), then an S locking
/// read of (`project`, `user`) through `uq_project_roles`. A row with `owner` or `member`
/// passes; `viewer`, no row (its gap locked) or a deactivated user is `WI_ASSIGNEE_INELIGIBLE`.
/// A role change or removal takes X on the `projects` row, which the permission check holds S,
/// and a deactivation X on the `users` row, so the verdict holds until the commit.
///
/// # Errors
///
/// The refusals above, or a data failure.
pub async fn check_eligible<B, R>(
    tx: &mut B::Tx<'_>,
    central: &R,
    project: ProjectId,
    user: u32,
) -> Result<UserId, OpError>
where
    B: IDataBackend,
    R: ICentralRepositories<B>,
{
    let Ok(id) = UserId::new(user) else {
        return Err(no_user(user, "FR-WI-031").into());
    };
    let Some(row) =
        users::get_locked::<B, R::Users>(central.users(), &mut *tx, &id, LockMode::Shared).await?
    else {
        return Err(no_user(user, "FR-WI-031").into());
    };
    let role = calls::lock_role::<B, R::ProjectRoles>(
        central.project_roles(),
        &mut *tx,
        project,
        id,
        LockMode::Shared,
    )
    .await?;
    let assignable =
        !row.is_deactivated() && role.is_some_and(|r| matches!(r.role, Role::Owner | Role::Member));
    if assignable {
        Ok(id)
    } else {
        Err(ineligible(user).into())
    }
}

/// The repository conditions of an assignee filter, `(assignee, no_assignee)`, after a check
/// that a named user exists, by a plain read (users are never deleted, FR-IDN-011): an id of no
/// user, `0` and ids beyond the range included, is `NOT_FOUND` with requirement FR-VIEW-034
/// (web-api.md Work Item assignee, Filter). Whatever the user's current role or state
/// (FR-WI-033).
///
/// # Errors
///
/// The refusal above, or a data failure.
pub async fn filter<B, R>(
    tx: Option<&mut B::Tx<'_>>,
    central: &R,
    input: Option<AssigneeInput>,
) -> Result<(Option<UserId>, bool), OpError>
where
    B: IDataBackend,
    R: ICentralRepositories<B>,
{
    match input {
        None => Ok((None, false)),
        Some(AssigneeInput::Unassigned) => Ok((None, true)),
        Some(AssigneeInput::User(user)) => {
            let Ok(id) = UserId::new(user) else {
                return Err(no_user(user, "FR-VIEW-034").into());
            };
            if users::get::<B, R::Users>(central.users(), tx, &id)
                .await?
                .is_none()
            {
                return Err(no_user(user, "FR-VIEW-034").into());
            }
            Ok((Some(id), false))
        }
    }
}

/// The `UserRef` of each of `ids`, each distinct user read once, by primary key, with a plain
/// read in `tx` when given (business-outputs.md, `WorkItemView`; web-api.md Work Item assignee,
/// Display). Users are never deleted (FR-IDN-011): a missing row is a defect.
///
/// # Errors
///
/// A data failure, or `INTERNAL` for an assignee without a `users` row.
pub async fn user_refs<B, R>(
    tx: Option<&mut B::Tx<'_>>,
    central: &R,
    ids: impl IntoIterator<Item = UserId>,
) -> Result<BTreeMap<UserId, UserRef>, OpError>
where
    B: IDataBackend,
    R: ICentralRepositories<B>,
{
    let mut refs = BTreeMap::new();
    add_user_refs::<B, R>(tx, central, &mut refs, ids).await?;
    Ok(refs)
}

/// Adds to `refs` the `UserRef` of each of `ids` not already in it, as [`user_refs`], so that a
/// request reading several pages reads each user once (business-outputs.md, card page read).
///
/// # Errors
///
/// As [`user_refs`].
pub async fn add_user_refs<B, R>(
    mut tx: Option<&mut B::Tx<'_>>,
    central: &R,
    refs: &mut BTreeMap<UserId, UserRef>,
    ids: impl IntoIterator<Item = UserId>,
) -> Result<(), OpError>
where
    B: IDataBackend,
    R: ICentralRepositories<B>,
{
    for id in ids {
        if refs.contains_key(&id) {
            continue;
        }
        let user = users::get::<B, R::Users>(central.users(), tx.as_deref_mut(), &id)
            .await?
            .ok_or_else(|| internal("a Work Item names an assignee without a users row"))?;
        refs.insert(id, user_ref(&user));
    }
    Ok(())
}

/// The `UserRef` of `id` among `refs`, as [`user_refs`] read them.
#[must_use]
pub fn lookup(refs: &BTreeMap<UserId, UserRef>, id: Option<UserId>) -> Option<UserRef> {
    id.and_then(|id| refs.get(&id).cloned())
}

/// Orders `users` by name to display compared after `str::to_lowercase`, a user without one as
/// `User #<id>`, ties by user id (business-outputs.md, `FilterOptions::assignees`,
/// `AssigneeOptions::members`).
pub fn sort_by_display(users: &mut [UserRef]) {
    users.sort_by_cached_key(|u| {
        let label = u
            .display
            .clone()
            .unwrap_or_else(|| format!("User #{}", u.id.get()));
        (label.to_lowercase(), u.id)
    });
}
