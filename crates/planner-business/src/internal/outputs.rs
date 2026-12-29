//! Construction of the output types shared by several units (business-outputs.md; LA28, LA29).

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{
    AdminUserView, CommentView, PhotoVersion, ProfileView, Progress, UserCard, UserRef,
};
use planner_data::repositories::UserFound;
use planner_domain::entities::{Comment, User};
use planner_domain::values::Name200;

use crate::internal::permission::EffectivePermission;
use crate::internal::secrets::sha256;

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

/// The name to display of a profile: `displayname`, else `name`, absent when it has neither
/// (FR-IDN-021, FR-IDN-030, FR-IDN-031).
fn name_to_display<T>(displayname: Option<T>, name: Option<T>) -> Option<T> {
    displayname.or(name)
}

/// The user as it appears in an output.
#[must_use]
pub fn user_ref(user: &User) -> UserRef {
    let displayname = user.displayname.as_ref().map(Name200::as_str);
    UserRef {
        id: user.id,
        display: name_to_display(displayname, user.name()).map(str::to_owned),
    }
}

/// The user that a search found, as it appears in an output.
#[must_use]
pub fn found_user_ref(found: UserFound) -> UserRef {
    UserRef {
        id: found.id,
        display: name_to_display(found.displayname, found.name),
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

/// The version of the photo of `user`, `None` without one (FR-IDN-034): the first 16 hexadecimal
/// digits of the SHA-256 of its key. Each upload has a new random key, so a new version; the key
/// itself, the name of the file, cannot be read from it.
#[must_use]
pub fn photo_version(user: &User) -> Option<PhotoVersion> {
    user.photo.as_ref().map(|key| {
        let start = sha256(key.as_bytes())[..8]
            .iter()
            .fold(0_u64, |start, byte| start << 8 | u64::from(*byte));
        PhotoVersion::new(format!("{start:016x}"))
    })
}

/// The profile of `user`, without its `IdP` subject (FR-IDN-006, FR-IDN-007, FR-IDN-027).
#[must_use]
pub fn profile_view(user: &User) -> ProfileView {
    ProfileView {
        user: user_ref(user),
        name: user.name().map(str::to_owned),
        email: user.email().map(str::to_owned),
        displayname: user.displayname.clone(),
        photo: photo_version(user),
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
