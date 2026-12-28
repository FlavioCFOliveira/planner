//! Construction of the output types shared by several units (business-outputs.md; LA28, LA29).

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{
    AdminUserView, CommentView, ProfileView, Progress, UserCard, UserRef,
};
use planner_domain::entities::{Comment, User};

use crate::internal::permission::EffectivePermission;

/// What precedes the id of a user without a name to display, wherever users are ordered or
/// matched by that name (FR-IDN-030).
pub const NAMELESS_PREFIX: &str = "User #";

/// The text by which `user` is ordered and matched: the name to display, or `User #<id>` without
/// one (FR-IDN-030). The output keeps the absent name (FR-IDN-031, LA32).
#[must_use]
pub fn user_label(user: &UserRef) -> String {
    user.display
        .clone()
        .unwrap_or_else(|| format!("{NAMELESS_PREFIX}{}", user.id.get()))
}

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

/// The progress of `total` Work Items of which `closed` are closed, its percentage rounded down
/// (FR-SPR-034, FR-VIEW-025, FR-VIEW-076); `None` without a Work Item.
#[must_use]
pub fn progress(closed: u32, total: u32) -> Option<Progress> {
    let percent = (u64::from(closed) * 100).checked_div(u64::from(total))?;
    Some(Progress {
        closed,
        total,
        // At most 100: the closed ones are among all of them.
        percent: u8::try_from(percent).unwrap_or(100),
    })
}

/// The comment view of `comment` by `author` for a caller with `permission` (LA29): edit and
/// delete need `read+write` and the owner's rights, or the authorship while holding `member` or
/// `owner` (FR-CMT-006, FR-CMT-007, FR-CMT-010).
#[must_use]
pub fn comment_view(
    comment: Comment,
    author: UserRef,
    caller: &Caller,
    permission: EffectivePermission,
) -> CommentView {
    let allowed = permission.allows_comment_change(comment.author() == caller.user());
    CommentView {
        comment,
        author,
        can_edit: allowed,
        can_delete: allowed,
    }
}

#[cfg(test)]
mod tests {
    use super::progress;

    #[test]
    fn fr_spr_034_the_percentage_is_rounded_down() {
        let percent = |closed, total| progress(closed, total).map(|p| p.percent);
        assert_eq!(
            [
                percent(1, 3),
                percent(2, 3),
                percent(199, 200),
                percent(2, 2)
            ],
            [Some(33), Some(66), Some(99), Some(100)]
        );
        assert_eq!([percent(0, 5), percent(0, 0)], [Some(0), None]);
        assert_eq!(percent(u32::MAX, u32::MAX), Some(100));
    }
}
