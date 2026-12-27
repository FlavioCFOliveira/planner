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
use super::pagination::{PageAddress, PageBlock, write_pages};
use super::work_items::ItemUrl;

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

/// The place of a comments section: its page, and what its links and controls keep (web-api.md
/// List pages, Writes: comments, Drawer).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommentsAt {
    /// The page of the comments shown, 1-based.
    pub page: u32,
    /// The page of the children on the same item page; 1 in the drawer, which shows none.
    pub children_page: u32,
    /// Rendered in the board drawer: the page links swap the section, the writes carry
    /// `drawer=1`.
    pub drawer: bool,
}

/// The addresses of the pages of the comments of a Work Item: its item page at
/// `comments_page`, the page of the children kept, at `#comments`; or, in the drawer, the route
/// of the section alone (web-api.md List pages).
#[derive(Debug, Clone, Copy)]
pub struct CommentsAddress<'a> {
    project: &'a ProjectName,
    wiid: WorkItemId,
    children_page: u32,
    section: bool,
}

impl PageAddress for CommentsAddress<'_> {
    fn write(&self, page: u32, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let item = ItemUrl {
            project: self.project.as_str(),
            wiid: self.wiid.get(),
            children_page: self.children_page,
            comments_page: page,
        };
        if self.section {
            let path = ItemUrl {
                children_page: 1,
                comments_page: 1,
                ..item
            };
            write_pages(f, format_args!("{path}/comments"), &[("page", page)])
        } else {
            write!(f, "{item}#comments")
        }
    }
}

/// The pagination block of the comments of the Work Item `wiid`, `total` in all.
#[must_use]
pub fn block<'a>(
    project: &'a ProjectName,
    wiid: &WorkItemId,
    total: &u32,
    at: &CommentsAt,
) -> PageBlock<CommentsAddress<'a>> {
    let address = |section| CommentsAddress {
        project,
        wiid: *wiid,
        children_page: at.children_page,
        section,
    };
    PageBlock {
        label: "Comments pagination",
        total: *total,
        page: at.page,
        address: address(false),
        swap: at.drawer.then(|| address(true)),
    }
}

/// `/projects/{p}/comments/{id}{suffix}` with the place of the section, `page` above 1 and
/// `drawer=1`: a deletion answers the section at that page, and a comment replaced by its edit
/// form and back keeps it (web-api.md List pages, Writes: comments).
#[derive(Debug, Clone, Copy)]
pub struct CommentUrl<'a> {
    project: &'a ProjectName,
    id: CommentId,
    suffix: &'static str,
    at: CommentsAt,
}

/// The route of the comment `id` (see [`CommentUrl`]).
#[must_use]
pub const fn comment_url<'a>(
    project: &'a ProjectName,
    id: &CommentId,
    suffix: &'static str,
    at: &CommentsAt,
) -> CommentUrl<'a> {
    CommentUrl {
        project,
        id: *id,
        suffix,
        at: *at,
    }
}

impl fmt::Display for CommentUrl<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_pages(
            f,
            format_args!(
                "/projects/{}/comments/{}{}",
                self.project.as_str(),
                self.id.get(),
                self.suffix
            ),
            &[("page", self.at.page)],
        )?;
        if self.at.drawer {
            f.write_str(if self.at.page > 1 { "&" } else { "?" })?;
            f.write_str("drawer=1")?;
        }
        Ok(())
    }
}

/// `fragments/comments.html`: the comments section of one Work Item, with its pagination
/// block: part of the item page, and the response to `GET` and `POST
/// /projects/{p}/workitems/{id}/comments` and to `DELETE /projects/{p}/comments/{id}`; "New comment" loading `…/comments/new` when `can_write` (FR-CMT-002, FR-CMT-004).
#[derive(Debug, Template)]
#[template(path = "fragments/comments.html")]
pub struct Comments<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The Work Item the comments belong to.
    pub wiid: WorkItemId,
    /// The page shown of the comments.
    pub page: &'a ResultPage<CommentView>,
    /// The place of the section.
    pub at: CommentsAt,
}

/// `fragments/comment.html`: one comment, the response to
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
    /// The place of its section.
    pub at: CommentsAt,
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
    /// Rendered in the board drawer: the form carries `drawer=1` and keeps a draft
    /// (FR-KBN-078).
    pub drawer: bool,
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
    /// The place of its section.
    pub at: CommentsAt,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

crate::render_size!(
    Comments<'_>,
    CommentFragment<'_>,
    CommentForm<'_>,
    CommentEdit<'_>,
);
