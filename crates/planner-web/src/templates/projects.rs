//! The project list, the project page and its description, the members, and the user search
//! (FR-PRJ-001, FR-PRJ-010, FR-VIEW-106, FR-ACC-001, FR-ACC-009, FR-ACC-014, FR-ACC-019…021; web-api.md W7).
//!
//! The structs borrow the business outputs as the services return them (LA28): pages take the
//! `&PageCaller` of the layout and, inside a project, the `&ProjectContext` of the project
//! navigation. Settings controls render only when `ProjectContext::can_manage_settings` allows
//! (LA29). A fragment with a form carries the session's `csrf_token` (security.md CSRF step 2).

use askama::Template;
use planner_business_contracts::dto::{
    EmptyPlanningList, MemberListView, ProjectContext, ProjectListView, ProjectMember,
    ProjectOverview, ProjectSettingsView, UserSearchResult,
};
use planner_domain::enums::Role;

use super::filter_bar::{BarField, FieldBar, FieldListUrl, StateLink};
use super::filters;
use super::layout::PageCaller;
use super::pagination::{ListAt, PageBlock};
use super::urls::{ProjectUrl, project_url};
use crate::filter::{ListField, ListQuery};

/// The path of the list of projects, also on the home page.
pub const PROJECTS_PATH: &str = "/projects";

/// The canonical query of the filter applied to the project list (FR-PRJ-033).
#[must_use]
pub fn project_query(list: &ProjectListView) -> ListQuery<'_> {
    ListQuery::text(list.search.as_deref())
}

/// `projects.html`: the project list page, for `/projects` and for `/` without a current
/// project: the caller's projects with the caller's role, as the Sprint list
/// ([`super::planning::SprintsPage`]), with a free text alone as filter (FR-PRJ-011, FR-PRJ-012,
/// FR-PRJ-017, FR-PRJ-032…035, FR-ACC-006).
#[derive(Debug, Template)]
#[template(path = "projects.html")]
pub struct Projects<'a> {
    /// The session caller (layout).
    pub caller: &'a PageCaller,
    /// The page of the caller's projects and the filter as applied.
    pub list: &'a ProjectListView,
    /// The page shown, its order and its size.
    pub at: ListAt,
}

impl Projects<'_> {
    /// The filter bar, a free text alone, whose links keep the order and the page size (FR-PRJ-033).
    #[must_use]
    pub fn bar(&self) -> FieldBar<'_, &'static str> {
        FieldBar::search_only(
            PROJECTS_PATH,
            "Search projects",
            project_query(self.list),
            self.at,
        )
    }

    /// The list in the other order (FR-PRJ-033).
    #[must_use]
    pub fn other_order(&self) -> FieldListUrl<'_, &'static str> {
        self.bar().other_order()
    }

    /// Why the page has no row, as the business layer says; `None` when it has rows (FR-PRJ-035).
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

/// `project.html`: the project Overview page (FR-VIEW-019, FR-VIEW-106; architecture.md, Overview
/// page): the totals (FR-VIEW-116…121), My work, only when the output has it (FR-VIEW-107…110), Current Sprint
/// (FR-VIEW-111…113), Open Issues (FR-VIEW-114) and the description (FR-PRJ-010, FR-VIEW-115).
#[derive(Debug, Template)]
#[template(path = "project.html")]
pub struct ProjectPage<'a> {
    /// The session caller (layout).
    pub caller: &'a PageCaller,
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The project settings: `desc`.
    pub settings: &'a ProjectSettingsView,
    /// The blocks, as the business layer gives them.
    pub overview: &'a ProjectOverview,
}

/// The page that shows the description block (`fragments/project_desc.html`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DescPlace {
    /// The Overview page: its form takes the place of the block (FR-VIEW-115).
    Overview,
    /// The administration page: its form is a dialog (FR-PRJ-038).
    Administration,
}

impl DescPlace {
    /// True where the form is a dialog.
    #[must_use]
    pub const fn in_dialog(&self) -> bool {
        matches!(self, Self::Administration)
    }

    /// The lines of the text shown before "Full description" (FR-VIEW-115, FR-PRJ-038).
    #[must_use]
    pub const fn lines(&self) -> u8 {
        match self {
            Self::Overview => 6,
            Self::Administration => 3,
        }
    }
}

/// `fragments/project_desc_saved.html`: the description block (`fragments/project_desc.html`) as the
/// response to `PATCH /projects/{p}`; "Edit description", which takes the focus, when
/// `can_manage_settings` (FR-PRJ-010, FR-ACC-008).
#[derive(Debug, Template)]
#[template(path = "fragments/project_desc_saved.html")]
pub struct ProjectDesc<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The project settings: `desc`.
    pub settings: &'a ProjectSettingsView,
    /// The page that shows it.
    pub place: DescPlace,
}

/// `fragments/project_desc_dialog.html`: the dialog of `/projects/{p}/edit` for the administration page
/// of the project, submitted with `hx-patch` to `/projects/{p}`, whose answer takes the place of the
/// description block alone (FR-PRJ-038).
#[derive(Debug, Template)]
#[template(path = "fragments/project_desc_dialog.html")]
pub struct ProjectDescDialog<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The project settings: `desc`.
    pub settings: &'a ProjectSettingsView,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

/// `fragments/project_desc_form.html`: the `desc` form of `/projects/{p}/edit`, submitted with
/// `hx-patch` to `/projects/{p}` (FR-PRJ-010).
#[derive(Debug, Template)]
#[template(path = "fragments/project_desc_form.html")]
pub struct ProjectDescForm<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The project settings: `desc`.
    pub settings: &'a ProjectSettingsView,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

/// The id of the form of the dialog that adds a member, which the users found by its search belong
/// to.
pub const MEMBER_ADD_FORM: &str = "member-add";

/// The class of the badge of a member with the role `role`, which holds it in text too.
#[must_use]
pub const fn role_badge(role: &Role) -> &'static str {
    match *role {
        Role::Owner => "bg-purple-lt",
        Role::Member => "bg-blue-lt",
        Role::Viewer => "bg-secondary-lt",
    }
}

/// The canonical query of the filter applied to the member list (FR-ACC-029).
#[must_use]
pub fn member_query(list: &MemberListView) -> ListQuery<'_> {
    ListQuery::of(
        ListField::Role,
        list.role.map(Role::as_str),
        list.search.as_deref(),
    )
}

/// `members.html`: the member list of `/projects/{p}/members`, as the Sprint list
/// ([`super::planning::SprintsPage`]); with `can_manage_settings`, "Add member", which loads the
/// dialog of `…/members/new`, and the actions of the rows (FR-ACC-001, FR-ACC-009,
/// FR-ACC-028…034; LA29).
#[derive(Debug, Template)]
#[template(path = "members.html")]
pub struct Members<'a> {
    /// The session caller (layout).
    pub caller: &'a PageCaller,
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The page of members, the filter as applied and the counts of the selector.
    pub list: &'a MemberListView,
    /// The page shown, its order and its size.
    pub at: ListAt,
}

impl MemberListPage for Members<'_> {
    fn path(&self) -> ProjectUrl<'_> {
        project_url(&self.project.name, "/members")
    }

    fn members(&self) -> (&MemberListView, ListAt) {
        (self.list, self.at)
    }
}

/// A page that shows the member list, `fragments/member_list.html`: the member list page
/// ([`Members`]) and the administration page of a project ([`super::admin::AdminProjectPage`];
/// FR-PRJ-039), whose links differ by their path alone.
pub trait MemberListPage {
    /// The path of the page.
    fn path(&self) -> ProjectUrl<'_>;

    /// The page of members and the filter as applied; the page shown, its order and its size.
    fn members(&self) -> (&MemberListView, ListAt);

    /// The filter bar, whose links keep the order and the page size (FR-ACC-029).
    fn bar(&self) -> FieldBar<'_> {
        let (list, at) = self.members();
        FieldBar::new(
            self.path(),
            const { &[BarField::literals(ListField::Role, Role::LITERALS)] },
            member_query(list),
            at,
        )
    }

    /// The selector: `Owner`, `Member`, `Viewer` and `All` (FR-ACC-029).
    fn states(&self) -> [StateLink<FieldListUrl<'_>>; 4] {
        let (bar, (list, _)) = (self.bar(), self.members());
        [
            bar.link(Some(Role::Owner.as_str()), list.owner),
            bar.link(Some(Role::Member.as_str()), list.member),
            bar.link(Some(Role::Viewer.as_str()), list.viewer),
            bar.link(None, list.all),
        ]
    }

    /// The list in the other order (FR-ACC-029).
    fn other_order(&self) -> FieldListUrl<'_> {
        self.bar().other_order()
    }

    /// Why the page has no row, as the business layer says; `None` when it has rows (FR-ACC-029).
    fn empty(&self) -> Option<EmptyPlanningList> {
        self.members().0.empty
    }

    /// The pagination block of the list, whose links keep the filter and the order (FR-PLT-027).
    fn block(&self) -> PageBlock<FieldListUrl<'_>> {
        self.bar().block(&self.members().0.page)
    }
}

/// `fragments/member_add_dialog.html`: the dialog of `…/members/new`, with the project user search and
/// the role (FR-ACC-018, FR-ACC-019, FR-ACC-032).
#[derive(Debug, Template)]
#[template(path = "fragments/member_add_dialog.html")]
pub struct MemberAddDialog<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

/// `fragments/member_dialog.html`: the dialog of `…/members/{user_id}/edit`, which changes the role of a
/// member (FR-ACC-009, FR-ACC-033).
#[derive(Debug, Template)]
#[template(path = "fragments/member_dialog.html")]
pub struct MemberDialog<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The member, with the role last saved.
    pub member: &'a ProjectMember,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

/// `fragments/user_search.html`: a user search result, for `/projects/{p}/user-search` and
/// `/admin/user-search` (FR-ACC-019…021).
///
/// Each user is an input named `field`, attached to the form whose id is `form` through the
/// `form` attribute, so picking a user fills that form without a script (SE7). A nameless user
/// shows `User #<id>` (FR-IDN-030). The 2-code-point minimum is not checked here (LA29).
#[derive(Debug, Template)]
#[template(path = "fragments/user_search.html")]
pub struct UserSearch<'a> {
    /// The search result.
    pub result: &'a UserSearchResult,
    /// The name of the form field the picked user `id` fills (`user` for a member).
    pub field: &'a str,
    /// The id of the form that field belongs to ([`MEMBER_ADD_FORM`] on the members page).
    pub form: &'a str,
    /// Checkboxes, to pick several users; radio buttons otherwise.
    pub multiple: bool,
}

crate::render_size!(
    Projects<'_>,
    ProjectPage<'_>,
    ProjectDesc<'_>,
    ProjectDescForm<'_>,
    ProjectDescDialog<'_>,
    Members<'_>,
    MemberAddDialog<'_>,
    MemberDialog<'_>,
    UserSearch<'_>,
);
