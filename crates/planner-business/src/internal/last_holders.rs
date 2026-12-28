//! A project keeps one owner and the platform one active administrator (FR-ACC-014, FR-ACC-016,
//! FR-IDN-018, FR-IDN-020), whether the user loses the role or is deactivated.
//!
//! The single door to those refusals: no other file of this crate names their codes
//! (`planner-server`, `tests/architecture.rs`).

use planner_business_contracts::error::{BusinessError, Code};
use planner_data::backend::IDataBackend;
use planner_data::page::LockMode;
use planner_data::repositories::ProjectRoleFilter;
use planner_domain::entities::User;
use planner_domain::enums::Role;
use planner_domain::ids::{ProjectId, UserId};

use crate::internal::plumbing::central::project_roles;
use crate::internal::refusal::conflict;
use crate::internal::repositories::ICentralRepositories;
use crate::internal::tx_runner::OpError;

/// How a user stops being an owner or an administrator; each has its own requirement and text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Leaving {
    /// The role, or the administrator status, is changed or removed.
    Role,
    /// The user is deactivated.
    Account,
}

/// Refuses with `ACC_LAST_OWNER` when `user` is the only owner of `project` (FR-ACC-014,
/// FR-IDN-018). The caller holds X on the `projects` row, so the roles, read with S locks, are
/// current (L1).
///
/// # Errors
///
/// The refusal, or a data failure.
pub async fn keep_an_owner<B, R>(
    tx: &mut B::Tx<'_>,
    central: &R,
    project: ProjectId,
    user: UserId,
    leaving: Leaving,
) -> Result<(), OpError>
where
    B: IDataBackend,
    R: ICentralRepositories<B>,
{
    let roles = project_roles::list_locked::<B, R::ProjectRoles>(
        central.project_roles(),
        tx,
        &ProjectRoleFilter {
            project: Some(project),
            user: None,
        },
        LockMode::Shared,
    )
    .await?;
    let owners: Vec<UserId> = roles
        .iter()
        .filter(|r| r.role == Role::Owner)
        .map(planner_domain::entities::ProjectRole::user)
        .collect();
    if owners != [user] {
        return Ok(());
    }
    let (requirement, detail) = match leaving {
        Leaving::Role => ("FR-ACC-014", "The project must keep at least one owner."),
        Leaving::Account => ("FR-IDN-018", "The user is the last owner of a project."),
    };
    Err(conflict(Code::AccLastOwner, requirement, detail).into())
}

/// Refuses with `ACC_LAST_ADMIN` when `user` is the only active administrator among `admins`,
/// every administrator, all held X by the caller (FR-ACC-016, FR-IDN-020).
///
/// # Errors
///
/// The refusal.
pub fn keep_an_administrator(
    admins: &[User],
    user: UserId,
    leaving: Leaving,
) -> Result<(), BusinessError> {
    let mut active = admins.iter().filter(|u| !u.is_deactivated()).map(|u| u.id);
    if active.next() != Some(user) || active.next().is_some() {
        return Ok(());
    }
    let (requirement, detail) = match leaving {
        Leaving::Role => (
            "FR-ACC-016",
            "The platform must keep at least one active administrator.",
        ),
        Leaving::Account => ("FR-IDN-020", "The user is the last active administrator."),
    };
    Err(conflict(Code::AccLastAdmin, requirement, detail))
}
