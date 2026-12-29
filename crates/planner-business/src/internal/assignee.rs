//! The Work Item assignee rules shared by the units (web-api.md Work Item assignee, W20;
//! data-integrity-and-concurrency.md, Rule enforcement): the eligibility of a user given as
//! assignee (FR-WI-030, FR-WI-031), and the `UserRef` of each distinct assignee of an output,
//! with whether the user has a photo for a card (FR-WI-037, FR-KBN-040).

use std::collections::{BTreeMap, BTreeSet};

use planner_business_contracts::dto::UserRef;
use planner_business_contracts::error::{BusinessError, Code, ErrorExtension};
use planner_data::backend::IDataBackend;
use planner_data::page::LockMode;
use planner_data::repositories::ProjectRoleFilter;
use planner_domain::entities::User;
use planner_domain::enums::Role;
use planner_domain::ids::{ProjectId, UserId};

use crate::internal::calls;
use crate::internal::outputs::{user_label, user_ref};
use crate::internal::plumbing::central::{project_roles, users};
use crate::internal::refusal::{conflict, internal, no_user};
use crate::internal::repositories::ICentralRepositories;
use crate::internal::tx_runner::OpError;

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

/// Whether `user`, who holds `role` in a project, may be the assignee of its Work Items: active,
/// with the owner or member role (FR-WI-030).
#[must_use]
pub const fn may_be_assigned(user: &User, role: Option<Role>) -> bool {
    !user.is_deactivated() && matches!(role, Some(Role::Owner | Role::Member))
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
    if may_be_assigned(&row, role.map(|r| r.role)) {
        Ok(id)
    } else {
        Err(ineligible(user).into())
    }
}

/// Whether `user`, the assignee of a Work Item of the project `project`, may still be assigned
/// (FR-WI-030, FR-WI-033, FR-WI-034), by plain reads: what a page shows, not a check of a write.
///
/// # Errors
///
/// A data failure.
pub async fn is_assignable<B, R>(
    central: &R,
    project: ProjectId,
    user: UserId,
) -> Result<bool, OpError>
where
    B: IDataBackend,
    R: ICentralRepositories<B>,
{
    let filter = ProjectRoleFilter {
        project: Some(project),
        user: Some(user),
    };
    let roles =
        project_roles::list_all::<B, R::ProjectRoles>(central.project_roles(), None, &filter)
            .await?;
    let row = users::get::<B, R::Users>(central.users(), None, &user).await?;
    Ok(row.is_some_and(|row| may_be_assigned(&row, roles.first().map(|role| role.role))))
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
    tx: Option<&mut B::Tx<'_>>,
    central: &R,
    refs: &mut BTreeMap<UserId, UserRef>,
    ids: impl IntoIterator<Item = UserId>,
) -> Result<(), OpError>
where
    B: IDataBackend,
    R: ICentralRepositories<B>,
{
    let ids: BTreeSet<UserId> = ids.into_iter().collect();
    for (id, user) in read_assignees::<B, R>(tx, central, ids, |id| refs.contains_key(id)).await? {
        refs.insert(id, user_ref(&user));
    }
    Ok(())
}

/// The rows of the users of `ids` that are not `known`, in one statement, or none when there is
/// nobody to read. Users are never deleted (FR-IDN-011): a missing row is a defect.
async fn read_assignees<B, R>(
    tx: Option<&mut B::Tx<'_>>,
    central: &R,
    ids: BTreeSet<UserId>,
    known: impl Fn(&UserId) -> bool,
) -> Result<BTreeMap<UserId, User>, OpError>
where
    B: IDataBackend,
    R: ICentralRepositories<B>,
{
    let wanted: Vec<UserId> = ids.into_iter().filter(|id| !known(id)).collect();
    if wanted.is_empty() {
        return Ok(BTreeMap::new());
    }
    let found = calls::users_by_ids::<B, R::Users>(central.users(), tx, &wanted).await?;
    if found.len() < wanted.len() {
        return Err(internal("a Work Item names an assignee without a users row").into());
    }
    Ok(found)
}

/// The assignee of a card: the `UserRef` and whether the user has a photo (FR-KBN-040,
/// FR-IDN-006).
pub type CardAssignee = (UserRef, bool);

/// Adds to `cards` the [`CardAssignee`] of each of `ids` not already in it, each user read once
/// by primary key with a plain read, in `tx` when given (business-outputs.md Board read,
/// `assignee_has_photo`).
///
/// # Errors
///
/// As [`user_refs`].
pub async fn add_card_assignees<B, R>(
    tx: Option<&mut B::Tx<'_>>,
    central: &R,
    cards: &mut BTreeMap<UserId, CardAssignee>,
    ids: impl IntoIterator<Item = UserId>,
) -> Result<(), OpError>
where
    B: IDataBackend,
    R: ICentralRepositories<B>,
{
    let ids: BTreeSet<UserId> = ids.into_iter().collect();
    for (id, user) in read_assignees::<B, R>(tx, central, ids, |id| cards.contains_key(id)).await? {
        cards.insert(id, (user_ref(&user), user.photo.is_some()));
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
    users.sort_by_cached_key(|u| (user_label(u).to_lowercase(), u.id));
}
