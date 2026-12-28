//! The Access unit: project membership and roles, platform administrators and the user
//! searches (layered-architecture.md, Business units; actors-and-roles.md).

use std::marker::PhantomData;
use std::sync::Arc;

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{
    AdminUserView, MIN_SEARCH_CHARS, MemberPatch, NewMemberInput, PageInput, ProjectMember,
    ResultPage, USER_SEARCH_RESULTS, UserInput, UserSearchResult,
};
use planner_business_contracts::error::{BusinessError, Code, ErrorExtension, FieldCode};
use planner_business_contracts::services::access::IAccessService;
use planner_data::backend::IDataBackend;
use planner_data::page::LockMode;
use planner_data::repositories::{ProjectRoleFilter, UserSearch};
use planner_data::source::IDataSource;
use planner_domain::entities::{NewProjectRole, User};
use planner_domain::enums::{AuditAction, PlatformAuditEntity, Role};
use planner_domain::ids::UserId;
use planner_domain::values::ProjectName;

use crate::internal::actor;
use crate::internal::audit_writer::AuditWriter;
use crate::internal::calls;
use crate::internal::changes;
use crate::internal::clock::IClock;
use crate::internal::designators::{NamedUser, user_of_email};
use crate::internal::input::{Fields, invalid_field, page_request, project_path, user_path};
use crate::internal::last_holders::{Leaving, keep_an_administrator, keep_an_owner};
use crate::internal::outputs::{NAMELESS_PREFIX, admin_user_view, found_user_ref, user_ref};
use crate::internal::permission::{LockModes, Need, PermissionGrant};
use crate::internal::plumbing::central::{project_roles, users};
use crate::internal::refusal::{
    conflict, forbidden, from_check, from_op, internal, not_found, require_session,
    user_deactivated, user_not_found,
};
use crate::internal::repositories::ICentralRepositories;
use crate::internal::tx_runner::{OpError, TxRunner};

/// The rows a user search returns at most: its results and one more to know whether more exist
/// (web-api.md User search; FR-ACC-020).
const SEARCH_ROWS: u16 = USER_SEARCH_RESULTS + 1;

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

    /// The id of `user`, named for a membership operation on `project` (web-api.md Member
    /// designation, steps 1 to 3 and 5). An `email`, and an id outside the `users` id range,
    /// which no row can match, are refused after the permission check, by plain reads; for any
    /// other id the check of the transaction decides, before the user is looked up.
    async fn member_id(
        &self,
        caller: &Caller,
        project: &str,
        user: NamedUser,
    ) -> Result<UserId, BusinessError> {
        if let NamedUser::Id(id) = user
            && let Ok(id) = UserId::new(id)
        {
            return Ok(id);
        }
        self.check_read(caller, project, Need::OwnerWrite).await?;
        match user {
            NamedUser::Id(id) => Err(no_user(id)),
            NamedUser::Email(email) => {
                let active = calls::active_emails::<B, R::Users>(self.central.users(), None)
                    .await
                    .map_err(from_op)?;
                user_of_email(&active, &email)
            }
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
        if term.chars().count() < MIN_SEARCH_CHARS {
            return Err(invalid_field("q", FieldCode::TooShort, requirement));
        }
        let search = UserSearch {
            term,
            active_only: true,
            nameless_prefix: NAMELESS_PREFIX,
            limit: SEARCH_ROWS,
        };
        let mut rows = calls::search_users::<B, R::Users>(self.central.users(), &search)
            .await
            .map_err(from_op)?;
        let shown = usize::from(USER_SEARCH_RESULTS);
        let more = rows.len() > shown;
        rows.truncate(shown);
        Ok(UserSearchResult {
            items: rows.into_iter().map(found_user_ref).collect(),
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
                        let in_project = grant.project.id;
                        keep_an_owner::<B, R>(&mut tx, central, in_project, user, Leaving::Role)
                            .await?;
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
    keep_an_administrator(&admins, target, Leaving::Role)?;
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
            role.as_str()
        ),
    )
    .with_extension(ErrorExtension::CurrentRole(role))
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
            let role = Role::from_literal(text);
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
        page: &PageInput,
    ) -> Result<ResultPage<ProjectMember>, BusinessError> {
        let request = page_request(page)?;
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
            total: roles.total,
            limit: request.limit,
            offset: request.offset,
            order: request.given,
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
        // Empty is missing, however the user is named (FR-PLT-006).
        let user = match &input.user {
            Some(UserInput::Id(text) | UserInput::IdOrEmail(text)) if !text.trim().is_empty() => {
                fields.user("user", input.user.as_ref(), "FR-ACC-009")
            }
            _ => {
                fields.refuse("user", FieldCode::Required, "FR-ACC-009");
                None
            }
        };
        let role = role_input(&mut fields, input.role.as_deref());
        fields.finish()?;
        let (Some(user), Some(role)) = (user, role) else {
            return Err(internal("membership input accepted without a value"));
        };
        let user = self.member_id(caller, project, user).await?;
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
        user: &UserInput,
        patch: &MemberPatch,
    ) -> Result<ProjectMember, BusinessError> {
        let name = project_path(project)?;
        let mut fields = Fields::new();
        let user = fields.user("user", Some(user), "FR-ACC-009");
        let role = match patch.role.as_ref() {
            None => role_input(&mut fields, None),
            given => fields
                .not_cleared("role", given)
                .and_then(|role| role_input(&mut fields, Some(role))),
        };
        fields.finish()?;
        let (Some(user), Some(role)) = (user, role) else {
            return Err(internal("membership input accepted without a value"));
        };
        let user = self.member_id(caller, project, user).await?;
        self.change_member(caller, &name, user, Change::Set(role))
            .await?
            .ok_or_else(|| internal("a role change returned no member"))
    }

    async fn remove_member(
        &self,
        caller: &Caller,
        project: &str,
        user: &UserInput,
    ) -> Result<(), BusinessError> {
        let name = project_path(project)?;
        let mut fields = Fields::new();
        let user = fields.user("user", Some(user), "FR-ACC-009");
        fields.finish()?;
        let user = user.ok_or_else(|| internal("membership input accepted without a value"))?;
        let user = self.member_id(caller, project, user).await?;
        self.change_member(caller, &name, user, Change::Remove)
            .await
            .map(|_| ())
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
