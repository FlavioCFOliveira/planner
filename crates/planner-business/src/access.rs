//! The Access unit: project membership and roles, platform administrators and the user
//! searches (layered-architecture.md, Business units; actors-and-roles.md).

use std::marker::PhantomData;
use std::sync::Arc;

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{
    AdminUserView, MemberPatch, NewMemberInput, PageInput, ProjectMember, ResultPage,
    UserEmailPurpose, UserRef, UserSearchResult,
};
use planner_business_contracts::error::{BusinessError, Code, ErrorExtension, FieldCode};
use planner_business_contracts::services::access::IAccessService;
use planner_data::backend::IDataBackend;
use planner_data::page::LockMode;
use planner_data::repositories::ProjectRoleFilter;
use planner_data::source::IDataSource;
use planner_domain::entities::{NewProjectRole, User};
use planner_domain::enums::{AuditAction, PlatformAuditEntity, Role};
use planner_domain::ids::{ProjectId, ProjectRoleId, UserId};
use planner_domain::values::ProjectName;

use crate::internal::actor;
use crate::internal::audit_writer::AuditWriter;
use crate::internal::calls;
use crate::internal::changes;
use crate::internal::clock::IClock;
use crate::internal::input::{Fields, invalid_field, page_request, project_path, user_path};
use crate::internal::outputs::{admin_user_view, user_ref};
use crate::internal::permission::{LockModes, Need, PermissionGrant};
use crate::internal::plumbing::central::{project_roles, users};
use crate::internal::refusal::{
    conflict, forbidden, from_check, from_op, internal, not_found, require_session, user_not_found,
};
use crate::internal::repositories::ICentralRepositories;
use crate::internal::tx_runner::{OpError, TxRunner};

/// The rows a user search returns at most: 20 results and one more to know whether more exist
/// (web-api.md User search; FR-ACC-020).
const SEARCH_ROWS: u16 = 21;

/// The results a user search shows (FR-ACC-020).
const SEARCH_RESULTS: usize = 20;

/// The Access unit (LA2 naming: `IAccessService` / `AccessService`), over the data source `D`,
/// the clock `C` and the central repositories `R` (layered-architecture.md, Business units).
#[derive(Debug)]
pub struct AccessService<B, D, C, R> {
    source: Arc<D>,
    clock: Arc<C>,
    central: Arc<R>,
    backend: PhantomData<fn() -> B>,
}

impl<B, D, C, R> AccessService<B, D, C, R> {
    /// The unit over its dependencies, each shared by the container (LA20).
    #[must_use]
    pub const fn new(source: Arc<D>, clock: Arc<C>, central: Arc<R>) -> Self {
        Self {
            source,
            clock,
            central,
            backend: PhantomData,
        }
    }
}

/// What a membership change does to the member's role.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Change {
    /// A new role (FR-ACC-009).
    Set(Role),
    /// The removal of the member (FR-ACC-009).
    Remove,
}

impl<B, D, C, R> AccessService<B, D, C, R>
where
    B: IDataBackend,
    D: IDataSource<B>,
    C: IClock,
    R: ICentralRepositories<B>,
{
    /// The plain permission check of a read of `project` needing `need`.
    async fn check_read(
        &self,
        caller: &Caller,
        project: &str,
        need: Need,
    ) -> Result<PermissionGrant, BusinessError> {
        let name = project_path(project)?;
        self.central
            .permission(&*self.clock)
            .check_read::<B>(caller, &name, need)
            .await
            .map_err(from_check)
    }

    /// The refusal of a membership operation on `project` naming `user`, an id outside the
    /// `users` id range: the permission refusal when the caller may not change the membership,
    /// otherwise `NOT_FOUND`, FR-ACC-023 (web-api.md Member designation, steps 1 and 5). No row
    /// can match, so the check's plain reads decide as its locked reads would.
    async fn no_user_after_check(
        &self,
        caller: &Caller,
        project: &ProjectName,
        user: u32,
    ) -> BusinessError {
        match self
            .central
            .permission(&*self.clock)
            .check_read::<B>(caller, project, Need::OwnerWrite)
            .await
        {
            Ok(_) => no_user(user),
            Err(error) => from_check(error),
        }
    }

    /// The user search of FR-ACC-019…021 (web-api.md User search): `q` trimmed (FR-PLT-006),
    /// at least 2 code points, else `VALIDATION_FAILED` `TOO_SHORT` citing `requirement`; the
    /// first 20 active matches and `more` when a 21st exists. The data layer escapes the term
    /// for `LIKE` (`IUserRepository::search_by_display_name`).
    async fn search(
        &self,
        q: &str,
        requirement: &'static str,
    ) -> Result<UserSearchResult, BusinessError> {
        let term = q.trim();
        if term.chars().count() < 2 {
            return Err(invalid_field("q", FieldCode::TooShort, requirement));
        }
        let mut rows = calls::search_users::<B, R::Users>(self.central.users(), term, SEARCH_ROWS)
            .await
            .map_err(from_op)?;
        let more = rows.len() > SEARCH_RESULTS;
        rows.truncate(SEARCH_RESULTS);
        Ok(UserSearchResult {
            items: rows
                .into_iter()
                .map(|(id, display)| UserRef { id, display })
                .collect(),
            more,
        })
    }

    /// Changes the role of `user` in `project` or removes it (FR-ACC-009), keeping at least one
    /// `owner` (FR-ACC-014): X on the `projects` row, which serialises the membership changes of
    /// the project, then X on the member's `project_roles` row. Audited as `modify` or `delete`
    /// `role` (data-integrity-and-concurrency.md, Other composite operations).
    async fn change_member(
        &self,
        caller: &Caller,
        project: &ProjectName,
        user: UserId,
        change: Change,
    ) -> Result<Option<ProjectMember>, BusinessError> {
        let central = &*self.central;
        let clock = &*self.clock;
        let modes = LockModes {
            project: LockMode::Exclusive,
            // The acting user's own role row is the member's when they change themselves: X at
            // its first lock (L3).
            role: if user == caller.user() {
                LockMode::Exclusive
            } else {
                LockMode::Shared
            },
            ..LockModes::SHARED
        };
        TxRunner::<B, D>::new(&*self.source)
            .run(|mut tx| async move {
                let result = async {
                    let grant = central
                        .permission(clock)
                        .check_write::<B>(&mut tx, caller, project, Need::OwnerWrite, modes)
                        .await?;
                    let Some(mut role) = calls::lock_role::<B, R::ProjectRoles>(
                        central.project_roles(),
                        &mut tx,
                        grant.project.id,
                        user,
                        LockMode::Exclusive,
                    )
                    .await?
                    else {
                        // FR-ACC-023: an id of no user is told apart from a user who is not a
                        // member. Users are never deleted (FR-IDN-011): a plain read suffices.
                        let exists =
                            users::get::<B, R::Users>(central.users(), Some(&mut tx), &user)
                                .await?
                                .is_some();
                        return Err(if exists {
                            not_found("The user is not a member of the project.")
                        } else {
                            no_user(user.get())
                        }
                        .into());
                    };
                    let demotes = role.role == Role::Owner && change != Change::Set(Role::Owner);
                    if demotes {
                        last_owner_check::<B, R>(&mut tx, central, grant.project.id).await?;
                    }
                    let mut audit = AuditWriter::for_caller(caller);
                    match change {
                        Change::Set(new) if new == role.role => {}
                        Change::Set(new) => {
                            let old = role.role;
                            role.role = new;
                            project_roles::update::<B, R::ProjectRoles>(
                                central.project_roles(),
                                &mut tx,
                                &role,
                            )
                            .await?;
                            audit.central_modify(
                                PlatformAuditEntity::Role,
                                role.id.get(),
                                changes::role(old, new),
                            );
                        }
                        Change::Remove => {
                            project_roles::delete::<B, R::ProjectRoles>(
                                central.project_roles(),
                                &mut tx,
                                &role.id,
                            )
                            .await?;
                            audit.central(
                                AuditAction::Delete,
                                PlatformAuditEntity::Role,
                                role.id.get(),
                            );
                        }
                    }
                    audit
                        .finish(clock)?
                        .write_central::<B, R::AuditLog>(&mut tx, central.audit_log())
                        .await?;
                    match change {
                        Change::Remove => Ok(None),
                        Change::Set(_) => {
                            let member = member_user::<B, R>(&mut tx, central, user).await?;
                            Ok(Some(ProjectMember {
                                user: user_ref(&member),
                                email: member.email().map(str::to_owned),
                                role: role.role,
                            }))
                        }
                    }
                }
                .await;
                (tx, result)
            })
            .await
    }

    /// Grants or removes administrator status (FR-ACC-013), keeping one active administrator
    /// (FR-ACC-016). Audited as `modify` `user`.
    async fn set_admin(
        &self,
        caller: &Caller,
        user_id: u32,
        is_admin: bool,
    ) -> Result<AdminUserView, BusinessError> {
        require_session(caller)?;
        let target = user_path(user_id)?;
        let central = &*self.central;
        let clock = &*self.clock;
        TxRunner::<B, D>::new(&*self.source)
            .run(|mut tx| async move {
                let result = async {
                    let mut user = if is_admin {
                        actor::lock_admin_and_target::<B, R::Users>(
                            &mut tx,
                            central.users(),
                            caller,
                            target,
                        )
                        .await?
                    } else {
                        removal_locks::<B, R>(&mut tx, central, caller, target).await?
                    };
                    if user.is_admin() != is_admin {
                        let before = user.clone();
                        user.set_admin(is_admin);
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
                    Ok(admin_user_view(&user))
                }
                .await;
                (tx, result)
            })
            .await
    }
}

/// Refuses with `ACC_LAST_OWNER` when `project` has one `owner` or none left besides the one
/// being demoted or removed (FR-ACC-014). The roles are read with S locks under the X lock on
/// the `projects` row, so the count is current (L1).
async fn last_owner_check<B, R>(
    tx: &mut B::Tx<'_>,
    central: &R,
    project: ProjectId,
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
    let owners = roles.iter().filter(|r| r.role == Role::Owner).count();
    if owners <= 1 {
        return Err(conflict(
            Code::AccLastOwner,
            "FR-ACC-014",
            "The project must keep at least one owner.",
        )
        .into());
    }
    Ok(())
}

/// `NOT_FOUND`, requirement FR-ACC-023: the user id `user` given designates no user
/// (web-api.md Member designation, step 5; `user_id`).
fn no_user(user: u32) -> BusinessError {
    not_found(&format!("No user has user id {user}."))
        .with_requirement("FR-ACC-023")
        .with_extension(ErrorExtension::UserId(user))
}

/// The member's `users` row. Users are never deleted (FR-IDN-011), so a plain read in the
/// transaction suffices and keeps the L3 order of the `users` rows.
async fn member_user<B, R>(tx: &mut B::Tx<'_>, central: &R, user: UserId) -> Result<User, OpError>
where
    B: IDataBackend,
    R: ICentralRepositories<B>,
{
    users::get::<B, R::Users>(central.users(), Some(tx), &user)
        .await?
        .ok_or_else(|| internal("a project role names a user without a users row").into())
}

/// The locks of an administrator removal: X on every administrator row, ascending id
/// (FR-ACC-016; data-integrity-and-concurrency.md, Rule enforcement), which includes the acting
/// administrator; refuses removing the last active administrator with `ACC_LAST_ADMIN`.
/// Returns the target, read with a plain read when it is no administrator (then nothing
/// changes).
async fn removal_locks<B, R>(
    tx: &mut B::Tx<'_>,
    central: &R,
    caller: &Caller,
    target: UserId,
) -> Result<User, OpError>
where
    B: IDataBackend,
    R: ICentralRepositories<B>,
{
    let admins =
        calls::lock_admins::<B, R::Users>(central.users(), tx, LockMode::Exclusive).await?;
    let acting = admins.iter().find(|u| u.id == caller.user()).cloned();
    match acting {
        // Not an administrator: FORBIDDEN; deactivated: FORBIDDEN (actor rules).
        None => return Err(forbidden().into()),
        Some(user) => {
            actor::active(Some(user))?;
        }
    }
    let Some(user) = admins.iter().find(|u| u.id == target).cloned() else {
        return users::get::<B, R::Users>(central.users(), Some(tx), &target)
            .await?
            .ok_or_else(|| user_not_found().into());
    };
    let active = admins.iter().filter(|u| !u.is_deactivated()).count();
    if !user.is_deactivated() && active <= 1 {
        return Err(conflict(
            Code::AccLastAdmin,
            "FR-ACC-016",
            "The platform must keep at least one active administrator.",
        )
        .into());
    }
    Ok(user)
}

/// `ACC_ALREADY_MEMBER` (FR-ACC-025): the user already holds `role` in the project, named as
/// `current_role` (web-api.md Errors), whatever the role requested.
fn already_member(role: Role) -> BusinessError {
    conflict(
        Code::AccAlreadyMember,
        "FR-ACC-025",
        &format!(
            "The user already holds a role in this project ({}).",
            role.as_db_str()
        ),
    )
    .with_extension(ErrorExtension::CurrentRole(role))
}

/// `ACC_USER_DEACTIVATED`: a role for a deactivated user (FR-ACC-022).
pub(crate) fn user_deactivated() -> BusinessError {
    conflict(
        Code::AccUserDeactivated,
        "FR-ACC-022",
        "The user is deactivated.",
    )
}

/// The validated role of a membership input (FR-ACC-002).
fn role_input(fields: &mut Fields, role: Option<&str>) -> Option<Role> {
    match role.map(str::trim) {
        None => {
            fields.refuse("role", FieldCode::Required, "FR-ACC-002");
            None
        }
        Some("") => {
            fields.refuse("role", FieldCode::Required, "FR-PLT-006");
            None
        }
        Some(text) => {
            let role = Role::from_db_str(text);
            if role.is_none() {
                fields.refuse("role", FieldCode::Malformed, "FR-ACC-002");
            }
            role
        }
    }
}

impl<B, D, C, R> IAccessService for AccessService<B, D, C, R>
where
    B: IDataBackend,
    D: IDataSource<B>,
    C: IClock,
    R: ICentralRepositories<B>,
{
    async fn list_members(
        &self,
        caller: &Caller,
        project: &str,
        page: &PageInput<u32>,
    ) -> Result<ResultPage<ProjectMember, ProjectRoleId>, BusinessError> {
        let request = page_request(page, |after| ProjectRoleId::new(after).ok())?;
        let grant = self.check_read(caller, project, Need::Read).await?;
        let central = &*self.central;
        let roles = project_roles::list::<B, R::ProjectRoles>(
            central.project_roles(),
            None,
            &ProjectRoleFilter {
                project: Some(grant.project.id),
                user: None,
            },
            &request,
        )
        .await
        .map_err(from_op)?;
        let mut items = Vec::with_capacity(roles.items.len());
        for role in &roles.items {
            let user = users::get::<B, R::Users>(central.users(), None, &role.user())
                .await
                .map_err(from_op)?
                .ok_or_else(|| internal("a project role names a user without a users row"))?;
            items.push(ProjectMember {
                user: user_ref(&user),
                email: user.email().map(str::to_owned),
                role: role.role,
            });
        }
        Ok(ResultPage {
            items,
            next: roles.next,
        })
    }

    async fn add_member(
        &self,
        caller: &Caller,
        project: &str,
        input: &NewMemberInput,
    ) -> Result<ProjectMember, BusinessError> {
        let name = project_path(project)?;
        let mut fields = Fields::new();
        if input.user.is_none() {
            fields.refuse("user", FieldCode::Required, "FR-ACC-009");
        }
        let role = role_input(&mut fields, input.role.as_deref());
        fields.finish()?;
        let (Some(user), Some(role)) = (input.user, role) else {
            return Err(internal("membership input accepted without a value"));
        };
        // An id beyond the `users` id range designates no user: refused after the permission
        // check (FR-ACC-023).
        let Ok(user) = UserId::new(user) else {
            return Err(self.no_user_after_check(caller, &name, user).await);
        };
        let central = &*self.central;
        let clock = &*self.clock;
        let name = &name;
        let modes = LockModes {
            project: LockMode::Exclusive,
            ..LockModes::SHARED
        };
        TxRunner::<B, D>::new(&*self.source)
            .run(|mut tx| async move {
                let result = async {
                    // FR-ACC-018, FR-ACC-022: the target's `users` row is locked S with the
                    // acting user's, before any `project_roles` row (L3), so a concurrent
                    // deactivation, which holds X on it, serialises with the grant.
                    let (grant, member) = central
                        .permission(clock)
                        .check_write_with_user::<B>(
                            &mut tx,
                            caller,
                            name,
                            Need::OwnerWrite,
                            modes,
                            user,
                        )
                        .await?;
                    let Some(member) = member else {
                        return Err(no_user(user.get()).into());
                    };
                    if member.is_deactivated() {
                        return Err(user_deactivated().into());
                    }
                    // FR-ACC-025: after the permission, FR-ACC-023 and FR-ACC-022 checks, an S
                    // locking read through `uq_project_roles` (L3: `users` → `project_roles`).
                    // A row found is refused naming its role; none locks the gap, which this
                    // insert fills, so a concurrent add of the same user waits and then finds
                    // it. `uq_project_roles` stays as safety net.
                    if let Some(held) = calls::lock_role::<B, R::ProjectRoles>(
                        central.project_roles(),
                        &mut tx,
                        grant.project.id,
                        user,
                        LockMode::Shared,
                    )
                    .await?
                    {
                        return Err(already_member(held.role).into());
                    }
                    let id = project_roles::create::<B, R::ProjectRoles>(
                        central.project_roles(),
                        &mut tx,
                        &NewProjectRole::new(grant.project.id, user, role),
                    )
                    .await?;
                    let mut audit = AuditWriter::for_caller(caller);
                    audit.central(AuditAction::Create, PlatformAuditEntity::Role, id.get());
                    audit
                        .finish(clock)?
                        .write_central::<B, R::AuditLog>(&mut tx, central.audit_log())
                        .await?;
                    Ok(ProjectMember {
                        user: user_ref(&member),
                        email: member.email().map(str::to_owned),
                        role,
                    })
                }
                .await;
                (tx, result)
            })
            .await
    }

    async fn update_member(
        &self,
        caller: &Caller,
        project: &str,
        user_id: u32,
        patch: &MemberPatch,
    ) -> Result<ProjectMember, BusinessError> {
        let name = project_path(project)?;
        let mut fields = Fields::new();
        let role = role_input(&mut fields, patch.role.as_deref());
        fields.finish()?;
        let Some(role) = role else {
            return Err(internal("membership input accepted without a value"));
        };
        let Ok(user) = UserId::new(user_id) else {
            return Err(self.no_user_after_check(caller, &name, user_id).await);
        };
        self.change_member(caller, &name, user, Change::Set(role))
            .await?
            .ok_or_else(|| internal("a role change returned no member"))
    }

    async fn remove_member(
        &self,
        caller: &Caller,
        project: &str,
        user_id: u32,
    ) -> Result<(), BusinessError> {
        let name = project_path(project)?;
        let Ok(user) = UserId::new(user_id) else {
            return Err(self.no_user_after_check(caller, &name, user_id).await);
        };
        self.change_member(caller, &name, user, Change::Remove)
            .await
            .map(|_| ())
    }

    async fn resolve_user_email(
        &self,
        caller: &Caller,
        project: &str,
        email: &str,
        purpose: UserEmailPurpose,
    ) -> Result<u32, BusinessError> {
        // Step 1: the operation's permission, by a plain read, before any resolution, so the
        // refusal does not depend on the e-mail address (FR-CLI-018, FR-WI-032).
        let need = match purpose {
            UserEmailPurpose::Membership => Need::OwnerWrite,
            UserEmailPurpose::Assignment => Need::Write,
            UserEmailPurpose::Filter => Need::Read,
        };
        self.check_read(caller, project, need).await?;
        // Step 2: the active users with an e-mail address, compared in Rust by Unicode lower
        // case, not by a collation (web-api.md Member designation, Comparison).
        let wanted = email.trim().to_lowercase();
        let rows = calls::active_emails::<B, R::Users>(self.central.users())
            .await
            .map_err(from_op)?;
        let mut matching: Vec<u32> = rows
            .iter()
            .filter(|(_, stored)| stored.to_lowercase() == wanted)
            .map(|(id, _)| id.get())
            .collect();
        matching.sort_unstable();
        // Step 3: none, one or several.
        match matching.as_slice() {
            [] => {
                Err(not_found("No active user has that e-mail address.")
                    .with_requirement("FR-CLI-019"))
            }
            [id] => Ok(*id),
            _ => Err(conflict(
                Code::AccUserAmbiguous,
                "FR-CLI-020",
                "The e-mail address matches more than one active user; designate the user by id.",
            )
            .with_extension(ErrorExtension::MatchingUsers(matching))),
        }
    }

    async fn search_project_users(
        &self,
        caller: &Caller,
        project: &str,
        q: &str,
    ) -> Result<UserSearchResult, BusinessError> {
        self.check_read(caller, project, Need::OwnerRead).await?;
        self.search(q, "FR-ACC-020").await
    }

    async fn search_users(
        &self,
        caller: &Caller,
        q: &str,
    ) -> Result<UserSearchResult, BusinessError> {
        actor::admin_session::<B, R::Users>(self.central.users(), caller).await?;
        self.search(q, "FR-ACC-021").await
    }

    async fn grant_admin(
        &self,
        caller: &Caller,
        user_id: u32,
    ) -> Result<AdminUserView, BusinessError> {
        self.set_admin(caller, user_id, true).await
    }

    async fn remove_admin(
        &self,
        caller: &Caller,
        user_id: u32,
    ) -> Result<AdminUserView, BusinessError> {
        self.set_admin(caller, user_id, false).await
    }
}
