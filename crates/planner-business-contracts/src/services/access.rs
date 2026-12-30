//! `IAccessService`: contract of the access business unit (layered-architecture.md#business-units).
//!
//! functional-spec/actors-and-roles.md: roles, administrators, user
//! search.

use crate::caller::Caller;
use crate::dto::{
    AdminUserView, MemberListView, MemberPatch, NewMemberInput, PlanningListInput, ProjectMember,
    UserInput, UserSearchResult,
};
use crate::error::BusinessError;

/// The access unit (layered-architecture.md, Business units).
///
/// A membership operation resolves a user named by `email` itself, after its field validation and
/// its permission check, so that the refusals do not depend on how the user is named (FR-CLI-018;
/// web-api.md Member designation): an `email` of no active user is `NOT_FOUND` (FR-CLI-019), of
/// several `ACC_USER_AMBIGUOUS` with `matching_users` (FR-CLI-020).
pub trait IAccessService: Send + Sync {
    /// The members of a project with their roles, under a filter by role and free text, with the
    /// counts by role; needs `read` (FR-ACC-001, FR-ACC-028, BR-ACC-004, FR-IDN-026).
    /// `GET /projects/{p}/members`.
    fn list_members(
        &self,
        caller: &Caller,
        project: &str,
        input: &PlanningListInput,
    ) -> impl Future<Output = Result<MemberListView, BusinessError>> + Send;

    /// Gives a user with a profile a role in the project; `owner` or administrator
    /// (FR-ACC-002, FR-ACC-009, FR-ACC-018). `POST /projects/{p}/members`.
    fn add_member(
        &self,
        caller: &Caller,
        project: &str,
        input: &NewMemberInput,
    ) -> impl Future<Output = Result<ProjectMember, BusinessError>> + Send;

    /// One member, for the form that changes their role; `owner` or administrator (FR-ACC-009,
    /// FR-ACC-033). It refuses the project, the caller and a user who is not a member as
    /// [`Self::update_member`] does. Of the WEBSITE only.
    fn get_member(
        &self,
        caller: &Caller,
        project: &str,
        user: &UserInput,
    ) -> impl Future<Output = Result<ProjectMember, BusinessError>> + Send;

    /// Changes a member's role, keeping at least one `owner`; `owner` or administrator
    /// (FR-ACC-009, FR-ACC-014). `PATCH /projects/{p}/members/{user_id}`.
    fn update_member(
        &self,
        caller: &Caller,
        project: &str,
        user: &UserInput,
        patch: &MemberPatch,
    ) -> impl Future<Output = Result<ProjectMember, BusinessError>> + Send;

    /// Removes a member, keeping at least one `owner`; `owner` or administrator (FR-ACC-009,
    /// FR-ACC-014). `DELETE /projects/{p}/members/{user_id}`.
    fn remove_member(
        &self,
        caller: &Caller,
        project: &str,
        user: &UserInput,
    ) -> impl Future<Output = Result<(), BusinessError>> + Send;

    /// Searches the active users by `name`, `displayname` or `email` for the project
    /// membership; `read` and the `owner` role, or administrator (FR-ACC-019, FR-ACC-020;
    /// web-api.md User search). `GET /projects/{p}/user-search`.
    fn search_project_users(
        &self,
        caller: &Caller,
        project: &str,
        q: &str,
    ) -> impl Future<Output = Result<UserSearchResult, BusinessError>> + Send;

    /// The same search outside any project; administrator session only (FR-ACC-021,
    /// FR-AUTH-047). `GET /admin/user-search`.
    fn search_users(
        &self,
        caller: &Caller,
        q: &str,
    ) -> impl Future<Output = Result<UserSearchResult, BusinessError>> + Send;

    /// Grants platform administrator status; administrator session only (FR-ACC-013).
    /// `PUT /admin/users/{id}/admin`.
    fn grant_admin(
        &self,
        caller: &Caller,
        user_id: u32,
    ) -> impl Future<Output = Result<AdminUserView, BusinessError>> + Send;

    /// Removes platform administrator status, keeping one active administrator;
    /// administrator session only (FR-ACC-013, FR-ACC-016). `DELETE /admin/users/{id}/admin`.
    fn remove_admin(
        &self,
        caller: &Caller,
        user_id: u32,
    ) -> impl Future<Output = Result<AdminUserView, BusinessError>> + Send;
}
