//! The comment list of a Work Item, one comment, and the create and edit forms
//! (FR-CMT-002, FR-CMT-004…013, FR-IDN-021, FR-IDN-030; web-api.md W7).
//!
//! The structs borrow the business outputs as the services return them (LA28). Edit and delete
//! render only from `CommentView::can_edit` / `can_delete` (LA29); "New comment" from
//! `ProjectContext::can_write`. The author renders through the user macro (LA32).

use std::fmt;

use askama::Template;
use planner_business_contracts::dto::{ActivityShow, CommentView, ProjectContext, ResultPage};
use planner_domain::entities::Comment;
use planner_domain::enums::CommentKind;
use planner_domain::ids::{CommentId, WorkItemId};
use planner_domain::values::ProjectName;

use super::activity::ActivityAt;
use super::filters;
use super::pagination::{
    ListAddress, ListOrder, PageAddress, PageBlock, Separator, Swap, write_place,
};
use super::work_items::{ChildrenAt, ItemUrl};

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

/// The place of a comment and of the list that holds it, which its links and controls keep
/// (web-api.md List pages, Writes: comments, Drawer; FR-CMT-016).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommentsAt {
    /// The comments of the drawer: the page links swap the section, the writes carry `drawer=1`.
    Drawer {
        /// The page of the comments shown, 1-based.
        page: u32,
        /// The page size, when one was chosen (FR-PLT-040).
        limit: Option<u16>,
    },
    /// The activity of the item page: the writes carry `place=page`.
    Page {
        /// The part of the children on the same page.
        children: ChildrenAt,
        /// The part of the activity shown.
        activity: ActivityAt,
    },
}

impl CommentsAt {
    /// True in the drawer.
    #[must_use]
    pub const fn is_drawer(&self) -> bool {
        matches!(self, Self::Drawer { .. })
    }
}

/// The addresses of the pages of the comments of the drawer: the route of the section alone, or,
/// for a new tab, the item page showing the same comments (web-api.md List pages, Drawer).
#[derive(Debug, Clone, Copy)]
pub struct CommentsAddress<'a> {
    project: &'a ProjectName,
    wiid: WorkItemId,
    order: Option<ListOrder>,
    limit: Option<u16>,
    section: bool,
}

impl PageAddress for CommentsAddress<'_> {
    fn write(&self, page: u32, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let item = ItemUrl::new(self.project.as_str(), self.wiid.get());
        if self.section {
            ListAddress {
                path: format_args!("{item}/comments"),
                query: "",
                order: self.order,
                limit: self.limit,
            }
            .write(page, f)
        } else {
            let item = ItemUrl {
                activity: ActivityAt {
                    show: ActivityShow::Comments,
                    order: self.order.unwrap_or(ListOrder::Asc),
                    limit: self.limit,
                    page,
                },
                ..item
            };
            write!(f, "{item}#activity")
        }
    }

    fn with_limit(self, limit: u16) -> Self {
        Self {
            limit: Some(limit),
            ..self
        }
    }
}

/// `/projects/{p}/comments/{id}{suffix}` with the place of the comment: in the drawer, the `limit`
/// chosen, `page` above 1 and `drawer=1`, since a deletion answers the section at that page, and a comment
/// replaced by its edit form and back keeps it; on the item page, `place=page`, the rest being
/// in the address of the page (web-api.md List pages, Writes: comments).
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
        let path = format_args!(
            "/projects/{}/comments/{}{}",
            self.project.as_str(),
            self.id.get(),
            self.suffix
        );
        match self.at {
            CommentsAt::Drawer { page, limit } => {
                write!(f, "{path}")?;
                let mut separator = Separator::new();
                write_place(f, &mut separator, ("limit", limit), ("page", page))?;
                separator.write(f)?;
                f.write_str("drawer=1")
            }
            CommentsAt::Page { .. } => write!(f, "{path}?place=page"),
        }
    }
}

/// The address of `comment` itself on the item page at `at` (FR-VIEW-087); in the drawer, which
/// links to no comment, on the item page as it opens.
#[must_use]
pub fn comment_link<'a>(
    project: &'a ProjectName,
    comment: &Comment,
    at: &CommentsAt,
) -> CommentLink<'a> {
    let item = ItemUrl::new(project.as_str(), comment.wiid().get());
    let page = match *at {
        CommentsAt::Drawer { .. } => item,
        CommentsAt::Page { children, activity } => ItemUrl {
            children,
            activity,
            ..item
        },
    };
    CommentLink {
        page,
        id: comment.id,
    }
}

/// The address of one comment (see [`comment_link`]).
#[derive(Debug, Clone, Copy)]
pub struct CommentLink<'a> {
    page: ItemUrl<'a>,
    id: CommentId,
}

impl fmt::Display for CommentLink<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}#comment-{}", self.page, self.id.get())
    }
}

/// `fragments/comments.html`: the comments section of the drawer, with its pagination block: the
/// response to `GET` and, from the drawer, to `POST /projects/{p}/workitems/{id}/comments` and
/// to `DELETE /projects/{p}/comments/{id}`; "New comment" loading `…/comments/new` when
/// `can_write` (FR-CMT-002, FR-CMT-004, FR-CMT-016).
#[derive(Debug, Template)]
#[template(path = "fragments/comments.html")]
pub struct Comments<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The Work Item the comments belong to.
    pub wiid: WorkItemId,
    /// The page shown of the comments.
    pub page: &'a ResultPage<CommentView>,
    /// The number of that page, 1-based.
    pub number: u32,
    /// The page size, when the request gives one (FR-PLT-040).
    pub limit: Option<u16>,
}

impl Comments<'_> {
    /// The address of the form of a new comment, with the page size of the section, which its answer
    /// keeps.
    #[must_use]
    pub const fn form_url(&self) -> FormUrl<'_> {
        FormUrl {
            project: &self.project.name,
            wiid: self.wiid,
            limit: self.limit,
        }
    }

    /// The pagination block, whose links replace the section; each `href`, for a new tab, is the
    /// item page showing the same comments (web-api.md List pages, Drawer).
    #[must_use]
    pub const fn block(&self) -> PageBlock<CommentsAddress<'_>> {
        let address = CommentsAddress {
            project: &self.project.name,
            wiid: self.wiid,
            order: self.page.order,
            limit: self.limit,
            section: false,
        };
        PageBlock {
            label: "Comments pagination",
            total: self.page.total,
            page: self.number,
            limit: self.page.limit,
            address,
            swap: Some(Swap {
                address: CommentsAddress {
                    section: true,
                    ..address
                },
                target: "comments",
                from_page: false,
            }),
        }
    }
}

/// `/projects/{p}/workitems/{id}/comments/new` for the drawer (see [`Comments::form_url`]).
#[derive(Debug, Clone, Copy)]
pub struct FormUrl<'a> {
    project: &'a ProjectName,
    wiid: WorkItemId,
    limit: Option<u16>,
}

impl fmt::Display for FormUrl<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let item = ItemUrl::new(self.project.as_str(), self.wiid.get());
        write!(f, "{item}/comments/new")?;
        let mut separator = Separator::new();
        write_place(f, &mut separator, ("limit", self.limit), ("page", 1))?;
        separator.write(f)?;
        f.write_str("drawer=1")
    }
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
    /// The place of the comment.
    pub at: CommentsAt,
    /// The author has a photo, which the item page shows (FR-IDN-006).
    pub photo: bool,
}

/// `fragments/comment_form.html`: the create form of `…/workitems/{id}/comments/new`, for the
/// drawer, and of the activity of the item page, with the
/// fifteen type literals and their definitions as static help (FR-CMT-004, FR-CMT-005,
/// BR-CMT-001).
#[derive(Debug, Template)]
#[template(path = "fragments/comment_form.html")]
pub struct CommentForm<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The Work Item the comment is for.
    pub wiid: WorkItemId,
    /// Rendered in the drawer, into a slot and with `drawer=1`; otherwise the form of the item
    /// page, always there (FR-VIEW-084).
    pub drawer: bool,
    /// In the drawer, the page size of the comments shown, when one was chosen: the answer to the
    /// new comment is the page that holds it (FR-PLT-040).
    pub limit: Option<u16>,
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
    /// The comment to edit, with its author.
    pub view: &'a CommentView,
    /// The place of the comment.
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
