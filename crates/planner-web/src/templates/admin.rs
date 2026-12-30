//! The administrator pages: the project list of `/admin/projects` with the dialog that creates a
//! project, the administration page of a project, and the user list of `/admin/users` with deactivation and administrator status
//! (FR-ACC-007, FR-ACC-013, FR-ACC-015, FR-ACC-021, FR-PRJ-008, FR-PRJ-009, FR-PRJ-024…031, FR-PRJ-036…041,
//! FR-IDN-010, FR-IDN-015, FR-IDN-035…040; web-api.md W7).
//!
//! Both lists are as the Sprint list ([`super::planning::SprintsPage`]) and share its fragments, its
//! classes and its script (architecture.md, Administration lists). The user row controls render from
//! the `AdminUserView` flags (LA29). The owner picker of the create dialog requests
//! `/admin/user-search`, whose response is the user search fragment of `projects.rs` (FR-ACC-015,
//! FR-ACC-021). The user's profile page is `identity.rs`; the central audit log is `audit.rs`.

use askama::Template;
use planner_business_contracts::dto::{
    AdministeredProjectListView, EmptyPlanningList, MemberListView, ProjectContext,
    ProjectSettingsView, UserListView,
};
use planner_domain::enums::UserState;
use planner_domain::ids::ProjectId;

use super::filter_bar::{BarField, FieldBar, FieldListUrl, StateLink};
use super::layout::PageCaller;
use super::pagination::{ListAt, PageBlock};
use super::projects::MemberListPage;
use super::urls::{ProjectUrl, admin_project_url};
use crate::filter::{ListField, ListQuery};

/// The id of the project create form: the `form` the `/admin/user-search` fragment binds its
/// checkboxes to (`UserSearch::form`).
pub const PROJECT_ADD_FORM: &str = "project-add";

/// The field of the picked owners: `POST /admin/projects` sends `name` and the repeated field
/// `owner` (user ids), the `UserSearch::field` of `/admin/user-search` (web-api.md Request
/// bodies; FR-ACC-015).
pub const OWNER_FIELD: &str = "owner";

/// The path of the list of projects.
pub const PROJECTS_PATH: &str = "/admin/projects";

/// The path of the list of users.
pub const USERS_PATH: &str = "/admin/users";

/// The canonical query of the filter applied to the list of projects (FR-PRJ-026).
#[must_use]
pub fn admin_project_query(list: &AdministeredProjectListView) -> ListQuery<'_> {
    ListQuery::text(list.search.as_deref())
}

/// The canonical query of the filter applied to the list of users (FR-IDN-036).
#[must_use]
pub fn user_query(list: &UserListView) -> ListQuery<'_> {
    ListQuery::of(
        ListField::STATE,
        list.state.map(UserState::as_str),
        list.search.as_deref(),
    )
}

/// `admin_projects.html`: every project, for `/admin/projects`, with its members, its owners, the role
/// of the caller and its deletion; "New project" loads the dialog of `/admin/new-project`
/// (FR-ACC-007, FR-PRJ-024…031).
#[derive(Debug, Template)]
#[template(path = "admin_projects.html")]
pub struct AdminProjectsPage<'a> {
    /// The session caller (layout).
    pub caller: &'a PageCaller,
    /// The page of projects and the filter as applied.
    pub list: &'a AdministeredProjectListView,
    /// The page shown, its order and its size.
    pub at: ListAt,
}

impl AdminProjectsPage<'_> {
    /// The filter bar, a free text alone, whose links keep the order and the page size (FR-PRJ-026).
    #[must_use]
    pub fn bar(&self) -> FieldBar<'_, &'static str> {
        FieldBar::search_only(
            PROJECTS_PATH,
            "Search projects",
            admin_project_query(self.list),
            self.at,
        )
    }

    /// The list in the other order (FR-PRJ-026).
    #[must_use]
    pub fn other_order(&self) -> FieldListUrl<'_, &'static str> {
        self.bar().other_order()
    }

    /// Why the page has no row, as the business layer says; `None` when it has rows (FR-PRJ-030).
    #[must_use]
    pub const fn empty(&self) -> Option<EmptyPlanningList> {
        self.list.empty
    }

    /// The pagination block of the list, whose links keep the filter and the order (FR-PLT-027).
    #[must_use]
    pub fn block(&self) -> PageBlock<FieldListUrl<'_, &'static str>> {
        self.bar().block(&self.list.page)
    }
}

/// `admin_project.html`: the administration page of a project, for `/admin/projects/{p}`: its name and
/// its id, its description, whose form is a dialog, and its member list
/// ([`super::projects::Members`]) at the address of this page (FR-PRJ-036…041).
#[derive(Debug, Template)]
#[template(path = "admin_project.html")]
pub struct AdminProjectPage<'a> {
    /// The session caller (layout).
    pub caller: &'a PageCaller,
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The project `id` (FR-PRJ-037).
    pub id: ProjectId,
    /// The project settings: `desc`.
    pub settings: &'a ProjectSettingsView,
    /// The page of members, the filter as applied and the counts of the selector.
    pub list: &'a MemberListView,
    /// The page shown, its order and its size.
    pub at: ListAt,
}

impl MemberListPage for AdminProjectPage<'_> {
    fn path(&self) -> ProjectUrl<'_> {
        admin_project_url(&self.project.name)
    }

    fn members(&self) -> (&MemberListView, ListAt) {
        (self.list, self.at)
    }
}

/// `fragments/project_dialog.html`: the dialog of `/admin/new-project`: the name, the owners chosen
/// and the user search, which requests `/admin/user-search?q=` and receives the user search
/// fragment with checkboxes named [`OWNER_FIELD`] bound to the form ([`PROJECT_ADD_FORM`]); posted to
/// `/admin/projects` as `name` and the repeated `owner` (FR-ACC-015, FR-ACC-021, FR-PRJ-008,
/// FR-PRJ-029).
#[derive(Debug, Template)]
#[template(path = "fragments/project_dialog.html")]
pub struct ProjectDialog<'a> {
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

/// `admin_users.html`: every user, for `/admin/users`: the user (LA32) linking to
/// `/admin/users/{id}`, the e-mail address, the administrator and state badges; deactivate or
/// reactivate when `can_deactivate` or `can_reactivate`, grant or remove administrator when
/// `can_grant_admin` or `can_remove_admin` (LA29; FR-ACC-007, FR-ACC-013, FR-IDN-010, FR-IDN-015,
/// FR-IDN-035…040).
#[derive(Debug, Template)]
#[template(path = "admin_users.html")]
pub struct AdminUsersPage<'a> {
    /// The session caller (layout).
    pub caller: &'a PageCaller,
    /// The page of users, the filter as applied and the counts of the state selector.
    pub list: &'a UserListView,
    /// The page shown, its order and its size.
    pub at: ListAt,
}

impl AdminUsersPage<'_> {
    /// The filter bar, whose links keep the order and the page size (FR-IDN-036).
    #[must_use]
    pub fn bar(&self) -> FieldBar<'_, &'static str> {
        FieldBar::new(
            USERS_PATH,
            const { &[BarField::literals(ListField::STATE, UserState::LITERALS)] },
            user_query(self.list),
            self.at,
        )
    }

    /// The state selector: `Active`, `Deactivated` and `All` (FR-IDN-036).
    #[must_use]
    pub fn states(&self) -> [StateLink<FieldListUrl<'_, &'static str>>; 3] {
        let bar = self.bar();
        [
            bar.link(Some(UserState::Active.as_str()), self.list.active),
            bar.link(Some(UserState::Deactivated.as_str()), self.list.deactivated),
            bar.link(None, self.list.all),
        ]
    }

    /// The list in the other order (FR-IDN-036).
    #[must_use]
    pub fn other_order(&self) -> FieldListUrl<'_, &'static str> {
        self.bar().other_order()
    }

    /// Why the page has no row, as the business layer says; `None` when it has rows (FR-IDN-040).
    #[must_use]
    pub const fn empty(&self) -> Option<EmptyPlanningList> {
        self.list.empty
    }

    /// The pagination block of the list, whose links keep the filter and the order (FR-PLT-027).
    #[must_use]
    pub fn block(&self) -> PageBlock<FieldListUrl<'_, &'static str>> {
        self.bar().block(&self.list.page)
    }
}

crate::render_size!(
    AdminProjectsPage<'_>,
    AdminProjectPage<'_>,
    ProjectDialog<'_>,
    AdminUsersPage<'_>,
);
