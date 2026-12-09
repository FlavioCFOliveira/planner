//! The assignee filter of the Work Item list and the boards, shared by their templates
//! (FR-VIEW-034, FR-KBN-032; web-api.md WEBSITE routes, Assignee controls).
//!
//! The WEBSITE `assignee` parameter takes `""` (no filter), `none` (no assignee) or a user id;
//! the filter select offers "Any", "No assignee" and `FilterOptions::assignees`, plus the
//! filtered user when absent from those, labelled `User #<id>`. Every helper is allocation
//! free (testing.md T9); they take references, as askama passes template arguments.

use std::fmt;

use planner_business_contracts::dto::{AssigneeInput, UserRef};
use planner_domain::ids::UserId;

/// True when the filter keeps the Work Items without assignee (the "No assignee" option).
#[must_use]
pub const fn is_unassigned(filter: &Option<AssigneeInput>) -> bool {
    matches!(filter, Some(AssigneeInput::Unassigned))
}

/// True when the filter keeps the Work Items of `user` (that user's option is selected).
#[must_use]
pub fn is_user(filter: &Option<AssigneeInput>, user: &UserId) -> bool {
    *filter == Some(AssigneeInput::User(user.get()))
}

/// The filtered user id when it is none of `options`: one more option, selected, labelled
/// `User #<id>` (web-api.md WEBSITE routes, Assignee controls).
#[must_use]
pub fn absent(filter: &Option<AssigneeInput>, options: &[UserRef]) -> Option<u32> {
    match *filter {
        Some(AssigneeInput::User(id)) if !options.iter().any(|u| u.id.get() == id) => Some(id),
        _ => None,
    }
}

/// The value of the WEBSITE `assignee` query parameter of a filter: `none` or the user id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Param(pub AssigneeInput);

impl fmt::Display for Param {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            AssigneeInput::Unassigned => f.write_str("none"),
            AssigneeInput::User(id) => write!(f, "{id}"),
        }
    }
}
