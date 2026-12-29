//! The Sprint and Release pages, rows and forms (FR-SPR-002…024, FR-SPR-030…036,
//! FR-REL-002…021, FR-REL-027…029; web-api.md
//! W7).
//!
//! The structs borrow the business outputs as the services return them (LA28). Edit, delete and
//! the state actions render only from the flags of `SprintView` and `ReleaseView` (LA29); the
//! "New" buttons from `ProjectContext::can_write`.

use askama::Template;
use planner_business_contracts::dto::{ProjectContext, ReleaseView, ResultPage, SprintView};
use planner_domain::entities::{Release, Sprint};

use super::filters;
use super::layout::PageCaller;
use super::pagination::{ListAddress, ListAt, PageBlock};
use super::planning_items::PlanningSection;
use super::urls::{ProjectUrl, project_url};

/// `sprints.html`: the Sprints of `/projects/{p}/sprints`; "New Sprint" loading
/// `…/sprints/new` when `can_write` (FR-SPR-002, FR-SPR-003).
#[derive(Debug, Template)]
#[template(path = "sprints.html")]
pub struct SprintsPage<'a> {
    /// The session caller (layout).
    pub caller: &'a PageCaller,
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The page shown of Sprints.
    pub page: &'a ResultPage<SprintView>,
    /// The page shown, its order and its size.
    pub at: ListAt,
}

impl SprintsPage<'_> {
    /// The pagination block of the list (FR-PLT-027).
    #[must_use]
    pub const fn block(&self) -> PageBlock<ListAddress<ProjectUrl<'_>, &'static str>> {
        PageBlock::list(
            project_url(&self.project.name, "/sprints"),
            "",
            self.at,
            self.page,
        )
    }
}

/// `sprint.html`: the Sprint page of `/projects/{p}/sprints/{id}`: the Sprint, then its Work
/// Items (FR-SPR-021…023, FR-SPR-030…036).
#[derive(Debug, Template)]
#[template(path = "sprint.html")]
pub struct SprintPage<'a> {
    /// The session caller (layout).
    pub caller: &'a PageCaller,
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The Sprint with its flags.
    pub view: &'a SprintView,
    /// The Work Items assigned to it.
    pub section: PlanningSection<'a>,
}

/// `fragments/sprint.html`: one Sprint row (name, state literal, `startdt`, `enddt`, goal), the
/// response to `PATCH`, `activate` and `close`; edit when `can_edit`, delete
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
    pub caller: &'a PageCaller,
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The page shown of Releases.
    pub page: &'a ResultPage<ReleaseView>,
    /// The page shown, its order and its size.
    pub at: ListAt,
}

impl ReleasesPage<'_> {
    /// The pagination block of the list (FR-PLT-027).
    #[must_use]
    pub const fn block(&self) -> PageBlock<ListAddress<ProjectUrl<'_>, &'static str>> {
        PageBlock::list(
            project_url(&self.project.name, "/releases"),
            "",
            self.at,
            self.page,
        )
    }
}

/// `release.html`: the Release page of `/projects/{p}/releases/{id}`: the Release, then its Work
/// Items (FR-REL-016, FR-REL-027…029).
#[derive(Debug, Template)]
#[template(path = "release.html")]
pub struct ReleasePage<'a> {
    /// The session caller (layout).
    pub caller: &'a PageCaller,
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The Release with its flags.
    pub view: &'a ReleaseView,
    /// The Work Items assigned to it.
    pub section: PlanningSection<'a>,
}

/// `fragments/release.html`: one Release row (name, desc, `plandt`, `releaseddt`), the response
/// to `PATCH` and `release`; edit when `can_edit`, delete when `can_delete`,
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
    SprintPage<'_>,
    SprintFragment<'_>,
    SprintForm<'_>,
    ReleasesPage<'_>,
    ReleasePage<'_>,
    ReleaseFragment<'_>,
    ReleaseForm<'_>,
);
