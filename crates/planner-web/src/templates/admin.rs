//! The administrator pages: the project list of `/admin/projects` with project creation and
//! deletion, and the user list of `/admin/users` with deactivation and administrator status
//! (FR-ACC-007, FR-ACC-013, FR-ACC-015, FR-ACC-021, FR-PRJ-008, FR-PRJ-009, FR-IDN-010,
//! FR-IDN-015, FR-CLI-006; web-api.md W7).
//!
//! The pages are offered under `CallerContext::is_admin` (business-outputs.md Rights and state
//! flags). The user row controls render from the `AdminUserView` flags (LA29). The owner picker
//! of the create form requests `/admin/user-search`, whose response is the user search
//! fragment of `projects.rs` (FR-ACC-015, FR-ACC-021). The user's profile page is
//! `identity.rs`; the central audit log is `audit.rs`.

use askama::Template;
use planner_business_contracts::dto::{AdminUserView, CallerContext, ReadableProject, ResultPage};
use planner_domain::ids::{ProjectId, UserId};

/// The id of the project create form: the `form` the `/admin/user-search` fragment binds its
/// checkboxes to (`UserSearch::form`).
pub const PROJECT_ADD_FORM: &str = "admin-project-add";

/// The field of the picked owners: `POST /admin/projects` sends `name` and the repeated field
/// `owner` (user ids), the `UserSearch::field` of `/admin/user-search` (web-api.md Request
/// bodies; FR-ACC-015).
pub const OWNER_FIELD: &str = "owner";

/// `admin_projects.html`: every project, for `/admin/projects`; "New project" loading
/// `/admin/projects/new` (FR-ACC-007, FR-PRJ-008).
#[derive(Debug, Template)]
#[template(path = "admin_projects.html")]
pub struct AdminProjectsPage<'a> {
    /// The session caller (layout).
    pub caller: &'a CallerContext,
    /// The first page of projects.
    pub page: &'a ResultPage<ReadableProject, ProjectId>,
}

/// `fragments/admin_project_rows.html`: the rows of a following page, with the pager row
/// (web-api.md W7 Pages); `admin_projects.html` includes it for the first page.
#[derive(Debug, Template)]
#[template(path = "fragments/admin_project_rows.html")]
pub struct AdminProjectRows<'a> {
    /// A page of projects.
    pub page: &'a ResultPage<ReadableProject, ProjectId>,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

/// `fragments/admin_project_row.html`: one project, the response to `POST /admin/projects`;
/// delete (`DELETE /admin/projects/{p}`) behind a confirmation (FR-PRJ-008, FR-PRJ-009).
#[derive(Debug, Template)]
#[template(path = "fragments/admin_project_row.html")]
pub struct AdminProjectRow<'a> {
    /// The project.
    pub item: &'a ReadableProject,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

/// `fragments/admin_project_form.html`: the create form of `/admin/projects/new`: the name
/// and the owner picker, which searches `/admin/user-search?q=` and receives the user search
/// fragment with checkboxes named [`OWNER_FIELD`] bound to this form ([`PROJECT_ADD_FORM`]);
/// posted to `/admin/projects` as `name` and the repeated `owner` (FR-ACC-015, FR-ACC-021,
/// FR-PRJ-008).
#[derive(Debug, Template)]
#[template(path = "fragments/admin_project_form.html")]
pub struct AdminProjectForm<'a> {
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

/// `admin_users.html`: every user, for `/admin/users` (FR-ACC-007, FR-ACC-013, FR-IDN-010,
/// FR-IDN-015).
#[derive(Debug, Template)]
#[template(path = "admin_users.html")]
pub struct AdminUsersPage<'a> {
    /// The session caller (layout).
    pub caller: &'a CallerContext,
    /// The first page of users.
    pub page: &'a ResultPage<AdminUserView, UserId>,
}

/// `fragments/admin_user_rows.html`: the rows of a following page, with the pager row
/// (web-api.md W7 Pages); `admin_users.html` includes it for the first page.
#[derive(Debug, Template)]
#[template(path = "fragments/admin_user_rows.html")]
pub struct AdminUserRows<'a> {
    /// A page of users.
    pub page: &'a ResultPage<AdminUserView, UserId>,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

/// `fragments/admin_user_row.html`: one user, the response to `…/deactivate`, `…/reactivate`
/// and `PUT`/`DELETE …/admin`: the user (LA32) linking to `/admin/users/{id}`, the
/// administrator and deactivated states; deactivate / reactivate when `can_deactivate` /
/// `can_reactivate`, grant / remove administrator when `can_grant_admin` / `can_remove_admin`
/// (LA29; FR-ACC-013, FR-IDN-010, FR-IDN-015).
#[derive(Debug, Template)]
#[template(path = "fragments/admin_user_row.html")]
pub struct AdminUserRow<'a> {
    /// The user with its flags.
    pub view: &'a AdminUserView,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

crate::render_size!(
    AdminProjectsPage<'_>,
    AdminProjectRows<'_>,
    AdminProjectRow<'_>,
    AdminProjectForm<'_>,
    AdminUsersPage<'_>,
    AdminUserRows<'_>,
    AdminUserRow<'_>,
);
