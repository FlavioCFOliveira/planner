//! The profile page and its fragments, for the session user (`/profile`) and for an
//! administrator editing a user (`/admin/users/{id}`), and the photo fragment
//! (FR-IDN-006, FR-IDN-007, FR-IDN-022, FR-IDN-027; web-api.md W7).
//!
//! The structs borrow the domain `User` as the Identity unit returns it (business-outputs.md:
//! another user's profile is the domain `User`). The templates read `name`, `email`,
//! `displayname` and `photo` only; the `IdP` subject is never rendered (FR-IDN-027).

use std::fmt;

use askama::Template;
use planner_business_contracts::dto::CallerContext;
use planner_domain::entities::User;
use planner_domain::ids::UserId;

/// The base path of a profile: `/profile` for the session user, `/admin/users/{id}` for an
/// administrator editing a user (W7). The edit form is `{base}/edit`, the photo routes
/// `{base}/photo`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfilePath {
    /// `/profile`: the session user's own profile (FR-IDN-007).
    Own,
    /// `/admin/users/{id}`: a user's profile, for an administrator (FR-IDN-007).
    Admin(UserId),
}

impl fmt::Display for ProfilePath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Own => f.write_str("/profile"),
            Self::Admin(id) => write!(f, "/admin/users/{}", id.get()),
        }
    }
}

/// `profile.html`: the profile page of `/profile` or `/admin/users/{id}`: the profile block
/// (`fragments/profile.html`) and the photo block (`fragments/photo.html`).
#[derive(Debug, Template)]
#[template(path = "profile.html")]
pub struct ProfilePage<'a> {
    /// The session caller (layout).
    pub caller: &'a CallerContext,
    /// The user whose profile is shown.
    pub user: &'a User,
    /// `/profile` or `/admin/users/{id}`.
    pub base: ProfilePath,
}

/// `fragments/profile.html`: the profile block, the response to `PATCH /profile` and
/// `PATCH /admin/users/{id}`: `name`, `email`, `displayname`, and "Edit" loading `{base}/edit`
/// (FR-IDN-006, FR-IDN-007).
#[derive(Debug, Template)]
#[template(path = "fragments/profile.html")]
pub struct ProfileFragment<'a> {
    /// The user whose profile is shown.
    pub user: &'a User,
    /// `/profile` or `/admin/users/{id}`.
    pub base: ProfilePath,
}

/// `fragments/profile_form.html`: the profile form of `/profile/edit` and
/// `/admin/users/{id}/edit`: `name`, `email`, `displayname`, submitted with `hx-patch` to
/// `{base}`, replaced by the profile block (FR-IDN-007, FR-IDN-022).
#[derive(Debug, Template)]
#[template(path = "fragments/profile_form.html")]
pub struct ProfileForm<'a> {
    /// The user whose profile is edited.
    pub user: &'a User,
    /// `/profile` or `/admin/users/{id}`.
    pub base: ProfilePath,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

/// `fragments/photo.html`: the photo block, the response to `PUT` and `DELETE {base}/photo`:
/// the photo (`/users/{id}/photo`) when `User::photo` is set, the upload form
/// (`multipart/form-data`, `hx-put`) and the removal (`hx-delete`) (FR-IDN-006, FR-IDN-007).
#[derive(Debug, Template)]
#[template(path = "fragments/photo.html")]
pub struct PhotoFragment<'a> {
    /// The user whose photo is shown.
    pub user: &'a User,
    /// `/profile` or `/admin/users/{id}`.
    pub base: ProfilePath,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

crate::render_size!(
    ProfilePage<'_>,
    ProfileFragment<'_>,
    ProfileForm<'_>,
    PhotoFragment<'_>,
);
