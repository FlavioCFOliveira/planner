//! The Sprint and Release lists, item pages, forms and dialogs (FR-SPR-002…024, FR-SPR-030…036,
//! FR-SPR-038…051, FR-REL-002…021, FR-REL-027…029, FR-REL-031…035; web-api.md W7).
//!
//! The structs borrow the business outputs as the services return them (LA28). Edit, delete and
//! the state actions render only from the flags of `SprintView` and `ReleaseView` (LA29); the
//! "New" buttons from `ProjectContext::can_write`.
//!
//! A list has the look of the Work Item list and shares its fragments. Its rows and their dialogs
//! are in the page: a change made there is answered with a reload of the list. The rows of the item
//! pages, `fragments/sprint.html` and `fragments/release.html`, and the forms that take their place
//! are of those pages only.

use askama::Template;
use planner_business_contracts::dto::{
    EmptyPlanningList, ProjectContext, ReleaseListView, ReleaseView, SprintListView, SprintView,
};
use planner_domain::entities::{Release, Sprint};
use planner_domain::enums::{ReleaseState, SprintState};

use super::filter_bar::{BarField, FieldBar, FieldListUrl, StateLink};
use super::filters;
use super::layout::PageCaller;
use super::pagination::{ListAt, PageBlock};
use super::planning_items::PlanningSection;
use super::urls::project_url;
use crate::filter::{ListField, ListQuery};

/// The canonical query of the filter applied to the Sprint list (FR-SPR-044).
#[must_use]
pub fn sprint_query(list: &SprintListView) -> ListQuery<'_> {
    ListQuery::of(
        ListField::STATE,
        list.state.map(SprintState::as_str),
        list.search.as_deref(),
    )
}

/// The canonical query of the filter applied to the Release list (FR-REL-032).
#[must_use]
pub fn release_query(list: &ReleaseListView) -> ListQuery<'_> {
    ListQuery::of(
        ListField::STATE,
        list.state.map(ReleaseState::as_str),
        list.search.as_deref(),
    )
}

/// The class of the badge of a Sprint in the state `state`, which holds it in text too.
#[must_use]
pub const fn sprint_badge(state: SprintState) -> &'static str {
    match state {
        SprintState::Planned => "bg-blue-lt",
        SprintState::Active => "bg-green-lt",
        SprintState::Closed => "bg-secondary-lt",
    }
}

/// The class of the badge of a Release in the state `state`, which holds it in text too.
#[must_use]
pub const fn release_badge(state: ReleaseState) -> &'static str {
    match state {
        ReleaseState::Unreleased => "bg-secondary-lt",
        ReleaseState::Released => "bg-green-lt",
    }
}

/// `sprints.html`: the Sprint list of `/projects/{p}/sprints`, the whole window wide: the top bar
/// (state selector, filter bar, order and, when `can_write`, "New Sprint", which loads the dialog of
/// `…/sprints/new`), then one row per Sprint with the actions of its flags (FR-SPR-040…050; LA29).
#[derive(Debug, Template)]
#[template(path = "sprints.html")]
pub struct SprintsPage<'a> {
    /// The session caller (layout).
    pub caller: &'a PageCaller,
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The page of Sprints, the filter as applied and the counts of the state selector.
    pub list: &'a SprintListView,
    /// The page shown, its order and its size.
    pub at: ListAt,
}

impl SprintsPage<'_> {
    /// The filter bar, whose links keep the order and the page size (FR-SPR-043, FR-SPR-044).
    #[must_use]
    pub fn bar(&self) -> FieldBar<'_> {
        FieldBar::new(
            project_url(&self.project.name, "/sprints"),
            const { &[BarField::literals(ListField::STATE, SprintState::LITERALS)] },
            sprint_query(self.list),
            self.at,
        )
    }

    /// The state selector: `Active`, `Planned`, `Closed` and `All` (FR-SPR-042).
    #[must_use]
    pub fn states(&self) -> [StateLink<FieldListUrl<'_>>; 4] {
        let bar = self.bar();
        [
            bar.link(Some(SprintState::Active.as_str()), self.list.active),
            bar.link(Some(SprintState::Planned.as_str()), self.list.planned),
            bar.link(Some(SprintState::Closed.as_str()), self.list.closed),
            bar.link(None, self.list.all),
        ]
    }

    /// The list in the other order (FR-SPR-041).
    #[must_use]
    pub fn other_order(&self) -> FieldListUrl<'_> {
        self.bar().other_order()
    }

    /// Why the page has no row, as the business layer says; `None` when it has rows (FR-SPR-048).
    #[must_use]
    pub const fn empty(&self) -> Option<EmptyPlanningList> {
        self.list.empty
    }

    /// The pagination block of the list, whose links keep the filter and the order (FR-PLT-027,
    /// FR-SPR-044).
    #[must_use]
    pub fn block(&self) -> PageBlock<FieldListUrl<'_>> {
        self.bar().block(&self.list.page)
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

/// `fragments/sprint.html`: the Sprint of its item page (name, state literal, `startdt`, `enddt`,
/// goal), the response there to `PATCH`, `activate` and `close`; edit when `can_edit`, delete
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

/// `fragments/sprint_form.html`: the edit form of `…/sprints/{id}/edit` on the item page of the
/// Sprint, in place of its row: name, goal, `startdt`, `enddt` (FR-PLT-014, FR-SPR-022,
/// FR-SPR-024, FR-SPR-051).
#[derive(Debug, Template)]
#[template(path = "fragments/sprint_form.html")]
pub struct SprintForm<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The Sprint to edit.
    pub sprint: &'a Sprint,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

impl SprintForm<'_> {
    /// The Sprint that fills the fields (`fragments/sprint_fields.html`).
    #[allow(
        clippy::unnecessary_wraps,
        reason = "the fields are shared with the dialog, which may create"
    )]
    const fn filled(&self) -> Option<&Sprint> {
        Some(self.sprint)
    }
}

/// `fragments/sprint_dialog.html`: the same form in a dialog of the Sprint list, the create form of
/// `…/sprints/new` (`sprint` = `None`) and the edit form of `…/sprints/{id}/edit` (FR-SPR-003,
/// FR-SPR-022, FR-SPR-024, FR-SPR-049).
#[derive(Debug, Template)]
#[template(path = "fragments/sprint_dialog.html")]
pub struct SprintDialog<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The Sprint to edit; `None` for the create form.
    pub sprint: Option<&'a Sprint>,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

impl SprintDialog<'_> {
    /// As [`SprintForm::filled`]; `None` for a new Sprint.
    const fn filled(&self) -> Option<&Sprint> {
        self.sprint
    }
}

/// `releases.html`: the Release list of `/projects/{p}/releases`, as [`SprintsPage`]; "New Release"
/// loads the dialog of `…/releases/new` (FR-REL-032…034; LA29).
#[derive(Debug, Template)]
#[template(path = "releases.html")]
pub struct ReleasesPage<'a> {
    /// The session caller (layout).
    pub caller: &'a PageCaller,
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The page of Releases, the filter as applied and the counts of the state selector.
    pub list: &'a ReleaseListView,
    /// The page shown, its order and its size.
    pub at: ListAt,
}

impl ReleasesPage<'_> {
    /// The filter bar, as [`SprintsPage::bar`].
    #[must_use]
    pub fn bar(&self) -> FieldBar<'_> {
        FieldBar::new(
            project_url(&self.project.name, "/releases"),
            const { &[BarField::literals(ListField::STATE, ReleaseState::LITERALS)] },
            release_query(self.list),
            self.at,
        )
    }

    /// The state selector: `Unreleased`, `Released` and `All` (FR-REL-032).
    #[must_use]
    pub fn states(&self) -> [StateLink<FieldListUrl<'_>>; 3] {
        let bar = self.bar();
        [
            bar.link(
                Some(ReleaseState::Unreleased.as_str()),
                self.list.unreleased,
            ),
            bar.link(Some(ReleaseState::Released.as_str()), self.list.released),
            bar.link(None, self.list.all),
        ]
    }

    /// The list in the other order.
    #[must_use]
    pub fn other_order(&self) -> FieldListUrl<'_> {
        self.bar().other_order()
    }

    /// Why the page has no row, as [`SprintsPage::empty`].
    #[must_use]
    pub const fn empty(&self) -> Option<EmptyPlanningList> {
        self.list.empty
    }

    /// The pagination block of the list, as [`SprintsPage::block`].
    #[must_use]
    pub fn block(&self) -> PageBlock<FieldListUrl<'_>> {
        self.bar().block(&self.list.page)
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

/// `fragments/release.html`: the Release of its item page (name, desc, `plandt`, `releaseddt`), the
/// response there to `PATCH` and `release`; edit when `can_edit`, delete when `can_delete`,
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

/// `fragments/release_form.html`: the edit form of `…/releases/{id}/edit` on the item page of the
/// Release, in place of its row: name, desc, `plandt` (FR-PLT-014, FR-REL-019, FR-REL-021,
/// FR-REL-035).
#[derive(Debug, Template)]
#[template(path = "fragments/release_form.html")]
pub struct ReleaseForm<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The Release to edit.
    pub release: &'a Release,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

impl ReleaseForm<'_> {
    /// The Release that fills the fields (`fragments/release_fields.html`).
    #[allow(
        clippy::unnecessary_wraps,
        reason = "the fields are shared with the dialog, which may create"
    )]
    const fn filled(&self) -> Option<&Release> {
        Some(self.release)
    }
}

/// `fragments/release_dialog.html`: the same form in a dialog of the Release list, the create form
/// of `…/releases/new` (`release` = `None`) and the edit form of `…/releases/{id}/edit` (FR-REL-002,
/// FR-REL-019, FR-REL-021, FR-REL-032).
#[derive(Debug, Template)]
#[template(path = "fragments/release_dialog.html")]
pub struct ReleaseDialog<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The Release to edit; `None` for the create form.
    pub release: Option<&'a Release>,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

impl ReleaseDialog<'_> {
    /// As [`ReleaseForm::filled`]; `None` for a new Release.
    const fn filled(&self) -> Option<&Release> {
        self.release
    }
}

crate::render_size!(
    SprintsPage<'_>,
    SprintPage<'_>,
    SprintFragment<'_>,
    SprintForm<'_>,
    SprintDialog<'_>,
    ReleasesPage<'_>,
    ReleasePage<'_>,
    ReleaseFragment<'_>,
    ReleaseForm<'_>,
    ReleaseDialog<'_>,
);
