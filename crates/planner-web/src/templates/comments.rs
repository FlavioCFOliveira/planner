//! The comment list of a Work Item, one comment, and the create and edit forms
//! (FR-CMT-002, FR-CMT-004…013, FR-IDN-021, FR-IDN-030; web-api.md W7).
//!
//! The structs borrow the business outputs as the services return them (LA28). Edit and delete
//! render only from `CommentView::can_edit` / `can_delete` (LA29); "New comment" from
//! `ProjectContext::can_write`. The author renders through the user macro (LA32).

use std::fmt;

use askama::Template;
use planner_business_contracts::dto::{CommentView, ProjectContext, ResultPage};
use planner_domain::entities::Comment;
use planner_domain::enums::CommentKind;
use planner_domain::ids::{CommentId, WorkItemId};
use planner_domain::values::ProjectName;

use super::filters;

/// The fifteen comment types with their definitions, in the order of comments.md Comment types
/// (BR-CMT-001): the options and the static help of the comment form.
pub const COMMENT_KINDS: [(CommentKind, &str); 15] = [
    (
        CommentKind::Hypothesis,
        "Something to verify or evaluate: a probable explanation, or a proposed approach not yet validated. It always requires a decision, even if that decision is to do nothing.",
    ),
    (
        CommentKind::Test,
        "Result of tests that were run: what happened and how (for example, all unit tests passed with no failures, or 7 of 100 tests passed, with the errors detailed).",
    ),
    (
        CommentKind::Finding,
        "A fact observed or discovered during the work, backed by evidence (from a TEST, investigation, reading code, and so on).",
    ),
    (
        CommentKind::Decision,
        "A choice that was made, with the alternatives considered and the justification.",
    ),
    (
        CommentKind::Progress,
        "Concrete progress on the Work Item's work: what has been done since the last entry.",
    ),
    (
        CommentKind::Update,
        "A change to the Work Item's scope, requirements, priority or context. It is not work done; that is PROGRESS.",
    ),
    (
        CommentKind::Note,
        "Free context or reference information (links, observations) that does not fit any other type.",
    ),
    (
        CommentKind::Question,
        "An open question that needs an answer from someone for the work to proceed correctly. The answer goes in another comment (for example DECISION or NOTE).",
    ),
    (
        CommentKind::FollowUp,
        "Work identified for later, outside the Work Item's current scope; it may give rise to a new Work Item.",
    ),
    (
        CommentKind::Blocker,
        "Something currently preventing progress on this Work Item, and why. If the blocker needs to be managed as work in its own right, it should give rise to an Issue.",
    ),
    (
        CommentKind::Handoff,
        "Handing the Work Item over to another person, with the current state, context and next steps.",
    ),
    (
        CommentKind::Assumption,
        "A premise accepted as true without verification so the work can proceed. Unlike HYPOTHESIS, it is not verified; if it turns out to be false, the work may need to be revisited.",
    ),
    (
        CommentKind::Risk,
        "A problem that has not happened yet but may happen, with its impact and, if possible, its mitigation. Unlike BLOCKER, it is not yet preventing the work.",
    ),
    (
        CommentKind::Review,
        "Result of a review of the Work Item's work (code, design, documentation): what was reviewed, observations, and verdict (approved or changes requested).",
    ),
    (
        CommentKind::Debt,
        "Existing technical debt identified while working on the Work Item; it may give rise to a Refactoring.",
    ),
];

/// `/projects/{p}/workitems/{id}/comments`: the comment page route, for the pager (W7).
#[derive(Debug, Clone, Copy)]
pub struct CommentsUrl<'a> {
    project: &'a ProjectName,
    wiid: WorkItemId,
}

/// The comment page route of the Work Item `wiid`.
#[must_use]
pub const fn comments_url<'a>(project: &'a ProjectName, wiid: &WorkItemId) -> CommentsUrl<'a> {
    CommentsUrl {
        project,
        wiid: *wiid,
    }
}

impl fmt::Display for CommentsUrl<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "/projects/{}/workitems/{}/comments",
            self.project.as_str(),
            self.wiid.get()
        )
    }
}

/// `fragments/comments.html`: the comments of one Work Item, the response to
/// `GET /projects/{p}/workitems/{id}/comments` without `after` and the block of the detail page;
/// "New comment" loading `…/comments/new` when `can_write` (FR-CMT-002, FR-CMT-004).
#[derive(Debug, Template)]
#[template(path = "fragments/comments.html")]
pub struct Comments<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The Work Item the comments belong to.
    pub wiid: WorkItemId,
    /// The first page of comments.
    pub page: &'a ResultPage<CommentView, CommentId>,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

/// `fragments/comment_items.html`: the comments of a following page, with the pager item
/// (web-api.md W7 Pages); `fragments/comments.html` includes it for the first page.
#[derive(Debug, Template)]
#[template(path = "fragments/comment_items.html")]
pub struct CommentItems<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The Work Item the comments belong to.
    pub wiid: WorkItemId,
    /// A page of comments.
    pub page: &'a ResultPage<CommentView, CommentId>,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

/// `fragments/comment.html`: one comment, the response to `POST …/comments`,
/// `PATCH /projects/{p}/comments/{id}` and `GET /projects/{p}/comments/{id}`: type literal
/// (BR-CMT-001), author (LA32), `createddt`, `editeddt` (LA31); edit when `can_edit`, delete
/// when `can_delete` (LA29).
#[derive(Debug, Template)]
#[template(path = "fragments/comment.html")]
pub struct CommentFragment<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The comment with its author and flags.
    pub view: &'a CommentView,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

/// `fragments/comment_form.html`: the create form of `…/workitems/{id}/comments/new`, with the
/// fifteen type literals and their definitions as static help (FR-CMT-004, FR-CMT-005,
/// BR-CMT-001).
#[derive(Debug, Template)]
#[template(path = "fragments/comment_form.html")]
pub struct CommentForm<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The Work Item the comment is for.
    pub wiid: WorkItemId,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

/// `fragments/comment_edit.html`: the text form of `/projects/{p}/comments/{id}/edit`; the type
/// is shown, not editable (DM6; FR-CMT-006, FR-CMT-008).
#[derive(Debug, Template)]
#[template(path = "fragments/comment_edit.html")]
pub struct CommentEdit<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The comment to edit.
    pub comment: &'a Comment,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

crate::render_size!(
    Comments<'_>,
    CommentItems<'_>,
    CommentFragment<'_>,
    CommentForm<'_>,
    CommentEdit<'_>,
);
