//! Construction of the output types shared by several units (business-outputs.md; LA28, LA29).

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{
    AdminUserView, CommentView, PhotoVersion, ProfileView, Progress, ProjectMember, UserCard,
    UserRef,
};
use planner_data::repositories::UserFound;
use planner_domain::entities::{Comment, User};
use planner_domain::enums::{Role, WorkItemKind};
use planner_domain::values::Name200;
use std::cmp::Reverse;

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
        email: user.email().map(str::to_owned),
        has_photo: user.photo.is_some(),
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

/// The member `user` with `role` (FR-ACC-027, FR-ACC-030): the photo is a fact of the row already
/// read.
#[must_use]
pub fn project_member(user: &User, role: Role) -> ProjectMember {
    ProjectMember {
        user: user_ref(user),
        email: user.email().map(str::to_owned),
        role,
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
/// (FR-SPR-034, FR-VIEW-076, FR-VIEW-118); `None` without a Work Item.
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

/// The length of a whole circle, in the unit of a slice (FR-VIEW-121).
const CIRCLE: u32 = 1000;

/// The least length of a slice: about 3.7 px of the ring of a donut of 36 px, which can be seen and
/// pointed at (FR-VIEW-121).
const LEAST_SLICE: u32 = 42;

const _: () = assert!(LEAST_SLICE as usize * WorkItemKind::ALL.len() <= CIRCLE as usize);

/// The length of the slice of each of `counts`, one for each kind, which add up to [`CIRCLE`]
/// (FR-VIEW-121). Each takes [`LEAST_SLICE`], and the rest of the circle is shared in proportion to
/// the counts, rounded down; the units left go to the greatest remainders, the first ones among
/// equals. So a greater count never has a shorter slice, and equal ones differ by 1 at most.
#[must_use]
pub fn slice_lengths(counts: &[(WorkItemKind, u32)]) -> Vec<u32> {
    let total: u64 = counts.iter().map(|&(_, count)| u64::from(count)).sum();
    if total == 0 {
        return vec![0; counts.len()];
    }
    let mut left = counts.iter().fold(CIRCLE, |left, _| left - LEAST_SLICE);
    let rest = u64::from(left);
    let mut lengths = Vec::with_capacity(counts.len());
    let mut remainders = Vec::with_capacity(counts.len());
    for (i, &(_, count)) in counts.iter().enumerate() {
        let part = u64::from(count) * rest;
        // At most `rest`: a count is among the total.
        let share = u32::try_from(part / total).unwrap_or(left);
        lengths.push(LEAST_SLICE + share);
        remainders.push((part % total, i));
        left -= share;
    }
    remainders.sort_by_key(|&(remainder, i)| (Reverse(remainder), i));
    // Fewer than the slices: each remainder is less than one unit.
    for &(_, i) in remainders.iter().take(left as usize) {
        lengths[i] += 1;
    }
    lengths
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
    use super::{LEAST_SLICE, progress, slice_lengths};
    use planner_domain::enums::WorkItemKind;

    fn lengths(counts: &[u32]) -> Vec<u32> {
        let of_kinds: Vec<_> = WorkItemKind::ALL
            .into_iter()
            .zip(counts.iter().copied())
            .collect();
        assert_eq!(of_kinds.len(), counts.len());
        slice_lengths(&of_kinds)
    }

    /// FR-VIEW-121: a thin slice has the least length and a part of the rest, a single kind the
    /// whole circle, and the units left by the rounding go to the first of the equal ones.
    #[test]
    fn a_slice_is_never_too_thin_to_point_at() {
        for (counts, expected) in [
            (vec![], vec![]),
            (vec![1], vec![1000]),
            (vec![10_000], vec![1000]),
            (vec![1, 1], vec![500, 500]),
            (vec![5, 5, 5], vec![334, 333, 333]),
            (vec![7; 8], vec![125; 8]),
            (
                vec![30, 45, 40, 60, 2, 20, 1, 12],
                vec![137, 184, 169, 232, 48, 105, 45, 80],
            ),
            (
                vec![1, 1, 1, 1, 1, 1, 1, 10_000],
                vec![42, 42, 42, 42, 42, 42, 42, 706],
            ),
            (vec![1, u32::MAX], vec![42, 958]),
        ] {
            assert_eq!(lengths(&counts), expected, "{counts:?}");
        }
    }

    /// FR-VIEW-121: for every order of thin and thick slices, the circle is whole, no slice is
    /// below the least length, and their order is that of the counts.
    #[test]
    fn the_slices_fill_the_circle_in_the_order_of_the_counts() {
        const COUNTS: [u32; 6] = [1, 2, 3, 50, 9_999, 10_000];
        for kinds in 1..=5_u32 {
            for n in 0..COUNTS.len().pow(kinds) {
                let counts: Vec<u32> = (0..kinds)
                    .map(|i| COUNTS[n / COUNTS.len().pow(i) % COUNTS.len()])
                    .collect();
                let lengths = lengths(&counts);
                assert_eq!(lengths.iter().sum::<u32>(), 1000, "{counts:?}");
                for (a, x) in counts.iter().zip(&lengths) {
                    assert!(*x >= LEAST_SLICE, "{counts:?}: {lengths:?}");
                    for (b, y) in counts.iter().zip(&lengths) {
                        assert!(a <= b || x >= y, "{counts:?}: {lengths:?}");
                        assert!(a != b || x.abs_diff(*y) <= 1, "{counts:?}: {lengths:?}");
                    }
                }
            }
        }
    }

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
