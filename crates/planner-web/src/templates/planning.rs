//! The Sprint and Release pages, rows and forms (FR-SPR-002…024, FR-REL-002…021; web-api.md
//! W7).
//!
//! The structs borrow the business outputs as the services return them (LA28). Edit, delete and
//! the state actions render only from the flags of `SprintView` and `ReleaseView` (LA29); the
//! "New" buttons from `ProjectContext::can_write`.

use askama::Template;
use planner_business_contracts::dto::{
    CallerContext, ProjectContext, ReleaseView, ResultPage, SprintView,
};
use planner_domain::entities::{Release, Sprint};
use planner_domain::ids::{ReleaseId, SprintId};

use super::filters;

/// `sprints.html`: the Sprints of `/projects/{p}/sprints`; "New Sprint" loading
/// `…/sprints/new` when `can_write` (FR-SPR-002, FR-SPR-003).
#[derive(Debug, Template)]
#[template(path = "sprints.html")]
pub struct SprintsPage<'a> {
    /// The session caller (layout).
    pub caller: &'a CallerContext,
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The first page of Sprints.
    pub page: &'a ResultPage<SprintView, SprintId>,
}

/// `fragments/sprint_rows.html`: the rows of a following page of Sprints, with the pager row
/// (web-api.md W7 Pages); `sprints.html` includes it for the first page.
#[derive(Debug, Template)]
#[template(path = "fragments/sprint_rows.html")]
pub struct SprintRows<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// A page of Sprints.
    pub page: &'a ResultPage<SprintView, SprintId>,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

/// `sprint.html`: the Sprint page of `/projects/{p}/sprints/{id}` (FR-SPR-021…023).
#[derive(Debug, Template)]
#[template(path = "sprint.html")]
pub struct SprintPage<'a> {
    /// The session caller (layout).
    pub caller: &'a CallerContext,
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The Sprint with its flags.
    pub view: &'a SprintView,
}

/// `fragments/sprint.html`: one Sprint row (name, state literal, `startdt`, `enddt`, goal), the
/// response to `POST …/sprints`, `PATCH`, `activate` and `close`; edit when `can_edit`, delete
/// when `can_delete`, activate when `can_activate`, close when `can_close` (LA29;
/// FR-SPR-007…009, FR-SPR-022, FR-SPR-023).
#[derive(Debug, Template)]
#[template(path = "fragments/sprint.html")]
pub struct SprintFragment<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The Sprint with its flags.
    pub view: &'a SprintView,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

/// `fragments/sprint_form.html`: the create form of `…/sprints/new` (`sprint` = `None`) and the
/// edit form of `…/sprints/{id}/edit`, in place of the Sprint's row: name, goal, `startdt`,
/// `enddt` (FR-SPR-003, FR-SPR-022, FR-SPR-024).
#[derive(Debug, Template)]
#[template(path = "fragments/sprint_form.html")]
pub struct SprintForm<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The Sprint to edit; `None` for the create form.
    pub sprint: Option<&'a Sprint>,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

/// `releases.html`: the Releases of `/projects/{p}/releases`; "New Release" loading
/// `…/releases/new` when `can_write` (FR-REL-002).
#[derive(Debug, Template)]
#[template(path = "releases.html")]
pub struct ReleasesPage<'a> {
    /// The session caller (layout).
    pub caller: &'a CallerContext,
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The first page of Releases.
    pub page: &'a ResultPage<ReleaseView, ReleaseId>,
}

/// `fragments/release_rows.html`: the rows of a following page of Releases, with the pager row
/// (web-api.md W7 Pages); `releases.html` includes it for the first page.
#[derive(Debug, Template)]
#[template(path = "fragments/release_rows.html")]
pub struct ReleaseRows<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// A page of Releases.
    pub page: &'a ResultPage<ReleaseView, ReleaseId>,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

/// `release.html`: the Release page of `/projects/{p}/releases/{id}` (FR-REL-016).
#[derive(Debug, Template)]
#[template(path = "release.html")]
pub struct ReleasePage<'a> {
    /// The session caller (layout).
    pub caller: &'a CallerContext,
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The Release with its flags.
    pub view: &'a ReleaseView,
}

/// `fragments/release.html`: one Release row (name, desc, `plandt`, `releaseddt`), the response
/// to `POST …/releases`, `PATCH` and `release`; edit when `can_edit`, delete when `can_delete`,
/// the release action form (`releaseddt`) when `can_release` (LA29; FR-REL-004, FR-REL-005,
/// FR-REL-013, FR-REL-019, FR-REL-020).
#[derive(Debug, Template)]
#[template(path = "fragments/release.html")]
pub struct ReleaseFragment<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The Release with its flags.
    pub view: &'a ReleaseView,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

/// `fragments/release_form.html`: the create form of `…/releases/new` (`release` = `None`) and
/// the edit form of `…/releases/{id}/edit`, in place of the Release's row: name, desc, `plandt`
/// (FR-REL-002, FR-REL-019, FR-REL-021).
#[derive(Debug, Template)]
#[template(path = "fragments/release_form.html")]
pub struct ReleaseForm<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The Release to edit; `None` for the create form.
    pub release: Option<&'a Release>,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

crate::render_size!(
    SprintsPage<'_>,
    SprintRows<'_>,
    SprintPage<'_>,
    SprintFragment<'_>,
    SprintForm<'_>,
    ReleasesPage<'_>,
    ReleaseRows<'_>,
    ReleasePage<'_>,
    ReleaseFragment<'_>,
    ReleaseForm<'_>,
);
