//! Construction of the output types shared by several units (business-outputs.md; LA28, LA29).

use planner_business_contracts::dto::{AdminUserView, ProfileView, UserCard, UserRef};
use planner_domain::entities::User;

/// The user as it appears in an output: the name to display is `displayname`, else `name`,
/// absent when the profile has neither (FR-IDN-021, FR-IDN-030, FR-IDN-031).
#[must_use]
pub fn user_ref(user: &User) -> UserRef {
    UserRef {
        id: user.id,
        display: user
            .displayname
            .as_ref()
            .map(|d| d.as_str().to_owned())
            .or_else(|| user.name().map(str::to_owned)),
    }
}

/// The administrator user list item with its flags (business-outputs.md, Administration;
/// Rights and state flags).
#[must_use]
pub fn admin_user_view(user: &User) -> AdminUserView {
    AdminUserView {
        user: user_ref(user),
        is_admin: user.is_admin(),
        is_deactivated: user.is_deactivated(),
        can_deactivate: !user.is_deactivated(),
        can_reactivate: user.is_deactivated(),
        can_grant_admin: !user.is_admin(),
        can_remove_admin: user.is_admin(),
    }
}

/// The profile of `user`, without its `IdP` subject (FR-IDN-006, FR-IDN-007, FR-IDN-027).
#[must_use]
pub fn profile_view(user: &User) -> ProfileView {
    ProfileView {
        user: user_ref(user),
        name: user.name().map(str::to_owned),
        email: user.email().map(str::to_owned),
        displayname: user.displayname.clone(),
        has_photo: user.photo.is_some(),
    }
}

/// The user card of `user` (FR-IDN-006, FR-IDN-021, FR-AUTH-027).
#[must_use]
pub fn user_card(user: &User) -> UserCard {
    UserCard {
        user: user_ref(user),
        has_photo: user.photo.is_some(),
    }
}
