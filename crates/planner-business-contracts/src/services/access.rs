//! `IAccessService`: contract of the access business unit (layered-architecture.md#business-units).
//!
//! functional-spec/actors-and-roles.md: roles, administrators, user
//! search.

use planner_domain::ids::ProjectRoleId;

use crate::caller::Caller;
use crate::dto::{
    AdminUserView, MemberPatch, NewMemberInput, PageInput, ProjectMember, ResultPage,
    UserEmailPurpose, UserSearchResult,
};
use crate::error::BusinessError;

/// The access unit (layered-architecture.md, Business units).
pub trait IAccessService: Send + Sync {
    /// The members of a project with their roles; needs `read` (FR-ACC-001, FR-IDN-026).
    /// `GET /projects/{p}/members`.
    fn list_members(
        &self,
        caller: &Caller,
        project: &str,
        page: &PageInput<u32>,
    ) -> impl Future<Output = Result<ResultPage<ProjectMember, ProjectRoleId>, BusinessError>> + Send;

    /// Gives a user with a profile a role in the project; `owner` or administrator
    /// (FR-ACC-002, FR-ACC-009, FR-ACC-018). `POST /projects/{p}/members`.
    fn add_member(
        &self,
        caller: &Caller,
        project: &str,
        input: &NewMemberInput,
    ) -> impl Future<Output = Result<ProjectMember, BusinessError>> + Send;

    /// Changes a member's role, keeping at least one `owner`; `owner` or administrator
    /// (FR-ACC-009, FR-ACC-014). `PATCH /projects/{p}/members/{user_id}`.
    fn update_member(
        &self,
        caller: &Caller,
        project: &str,
        user_id: u32,
        patch: &MemberPatch,
    ) -> impl Future<Output = Result<ProjectMember, BusinessError>> + Send;

    /// Removes a member, keeping at least one `owner`; `owner` or administrator (FR-ACC-009,
    /// FR-ACC-014). `DELETE /projects/{p}/members/{user_id}`.
    fn remove_member(
        &self,
        caller: &Caller,
        project: &str,
        user_id: u32,
    ) -> impl Future<Output = Result<(), BusinessError>> + Send;

    /// The user id of the active user designated by `email` for an operation of `project`
    /// whose `purpose` is a membership change, an assignment or an assignee filter (W17, W20,
    /// FR-CLI-018…020; web-api.md Member designation, Work Item assignee). The caller's
    /// permission for `purpose` (see [`UserEmailPurpose`]) is checked first, by a plain read,
    /// so a refusal is the same whatever `email` is: `NOT_FOUND` for a project the caller
    /// cannot read, `FORBIDDEN` otherwise. Then `email`, trimmed, matches the active users with
    /// an `email` whose lower case equals its lower case: none is `NOT_FOUND` (requirement
    /// FR-CLI-019), several `ACC_USER_AMBIGUOUS` with `matching_users` (FR-CLI-020). Changes
    /// nothing.
    fn resolve_user_email(
        &self,
        caller: &Caller,
        project: &str,
        email: &str,
        purpose: UserEmailPurpose,
    ) -> impl Future<Output = Result<u32, BusinessError>> + Send;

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
