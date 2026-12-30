//! The profile page and its fragments, for the session user (`/profile`) and for an
//! administrator editing a user (`/admin/users/{id}`), the photo fragment and the user card of
//! `/users/{id}` (FR-IDN-006, FR-IDN-007, FR-IDN-021, FR-IDN-022, FR-IDN-027, FR-IDN-030;
//! web-api.md W7).
//!
//! The structs borrow the business outputs `ProfileView` and `UserCard` as the Identity unit
//! returns them (LA28; business-outputs.md Users and profiles). `ProfileView` carries no domain
//! `User`, so the `IdP` subject cannot be rendered (FR-IDN-027): the templates read `user`,
//! `name`, `email`, `displayname` and `photo`. The photo and its removal render only when
//! `photo` is set; the file input has no `accept` attribute (LA29).

use std::fmt;

use askama::Template;
use planner_business_contracts::dto::{ProfileView, UserCard};
use planner_domain::ids::UserId;

use super::layout::PageCaller;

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

impl ProfilePath {
    /// True for the profile that the session user edits as their own, whose page has the navigation of
    /// the user's own pages (FR-PLT-044).
    #[must_use]
    pub const fn is_own(&self) -> bool {
        matches!(self, Self::Own)
    }
}

impl fmt::Display for ProfilePath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Own => f.write_str("/profile"),
            Self::Admin(id) => write!(f, "/admin/users/{}", id.get()),
        }
    }
}

/// `profile.html`: the profile page of `/profile` or `/admin/users/{id}`, titled with the name
/// to display or `User #<id>` (LA32; FR-IDN-021, FR-IDN-030): the profile block
/// (`fragments/profile.html`) and the photo block (`fragments/photo.html`).
#[derive(Debug, Template)]
#[template(path = "profile.html")]
pub struct ProfilePage<'a> {
    /// The session caller (layout).
    pub caller: &'a PageCaller,
    /// The profile shown.
    pub profile: &'a ProfileView,
    /// `/profile` or `/admin/users/{id}`.
    pub base: ProfilePath,
}

/// `fragments/profile.html`: the profile block, the response to `PATCH /profile` and
/// `PATCH /admin/users/{id}`: `name`, `email`, `displayname`, and "Edit" loading `{base}/edit`
/// (FR-IDN-006, FR-IDN-007).
#[derive(Debug, Template)]
#[template(path = "fragments/profile.html")]
pub struct ProfileFragment<'a> {
    /// The profile shown.
    pub profile: &'a ProfileView,
    /// `/profile` or `/admin/users/{id}`.
    pub base: ProfilePath,
}

/// `fragments/profile_form.html`: the profile form of `/profile/edit` and
/// `/admin/users/{id}/edit`: `name`, `email`, `displayname`, submitted with `hx-patch` to
/// `{base}`, replaced by the profile block (FR-IDN-007, FR-IDN-022).
#[derive(Debug, Template)]
#[template(path = "fragments/profile_form.html")]
pub struct ProfileForm<'a> {
    /// The profile edited.
    pub profile: &'a ProfileView,
    /// `/profile` or `/admin/users/{id}`.
    pub base: ProfilePath,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

/// `fragments/photo_changed.html`: the response to `PUT` and `DELETE {base}/photo`.
///
/// The photo block (`fragments/photo.html`): the photo (`/users/{id}/photo?v=<version>`) and its
/// removal (`hx-delete`) when `photo` is set, and the upload form (`multipart/form-data`, the file
/// in `photo`, `hx-put`) (FR-IDN-006, FR-IDN-007; web-api.md Request bodies). With `own`, the
/// avatar of the header too, swapped out of band (FR-IDN-034).
#[derive(Debug, Template)]
#[template(path = "fragments/photo_changed.html")]
pub struct PhotoFragment<'a> {
    /// The profile whose photo is shown.
    pub profile: &'a ProfileView,
    /// `/profile` or `/admin/users/{id}`.
    pub base: ProfilePath,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
    /// The profile is that of the session user, whose photo the header shows.
    pub own: bool,
}

/// `fragments/user_card.html`: the user card of `/users/{id}`: the name to display, or
/// `User #<id>` (LA32, FR-IDN-030), and the photo when `has_photo` is set (FR-IDN-006,
/// FR-IDN-021).
#[derive(Debug, Template)]
#[template(path = "fragments/user_card.html")]
pub struct UserCardFragment<'a> {
    /// The user card.
    pub card: &'a UserCard,
}

crate::render_size!(
    ProfilePage<'_>,
    ProfileFragment<'_>,
    ProfileForm<'_>,
    PhotoFragment<'_>,
    UserCardFragment<'_>,
);
