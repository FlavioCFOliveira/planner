//! The project list, the project page and its description, the members, and the user search
//! (FR-PRJ-001, FR-PRJ-010, FR-VIEW-106, FR-ACC-001, FR-ACC-009, FR-ACC-014, FR-ACC-019…021; web-api.md W7).
//!
//! The structs borrow the business outputs as the services return them (LA28): pages take the
//! `&PageCaller` of the layout and, inside a project, the `&ProjectContext` of the project
//! navigation. Settings controls render only when `ProjectContext::can_manage_settings` allows
//! (LA29). A fragment with a form carries the session's `csrf_token` (security.md CSRF step 2).

use askama::Template;
use planner_business_contracts::dto::{
    ProjectContext, ProjectMember, ProjectOverview, ProjectSettingsView, ReadableProject,
    ResultPage, UserSearchResult,
};

use super::filters;
use super::layout::PageCaller;
use super::pagination::{ListAddress, ListAt, PageBlock};
use super::urls::{ProjectUrl, project_url};

/// `projects.html`: the project list page, for `/projects` and for `/` without a current
/// project: the caller's project list with the caller's role, in name order, unpaged; "No
/// projects" in place of the list when it is empty (FR-PRJ-011, FR-PRJ-012, FR-PRJ-017,
/// FR-ACC-006).
#[derive(Debug, Template)]
#[template(path = "projects.html")]
pub struct Projects<'a> {
    /// The session caller (layout).
    pub caller: &'a PageCaller,
    /// The caller's project list (`ProjectSwitcher::projects`).
    pub projects: &'a [ReadableProject],
}

/// `fragments/project_rows.html`: the rows of the project list, which `projects.html`
/// includes (FR-PRJ-012).
#[derive(Debug, Template)]
#[template(path = "fragments/project_rows.html")]
pub struct ProjectRows<'a> {
    /// The caller's project list.
    pub projects: &'a [ReadableProject],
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

/// `members.html`: the members of `/projects/{p}/members`; with `can_manage_settings`, the add
/// form and the project user search (FR-ACC-001, FR-ACC-009, FR-ACC-019).
#[derive(Debug, Template)]
#[template(path = "members.html")]
pub struct Members<'a> {
    /// The session caller (layout).
    pub caller: &'a PageCaller,
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The page shown of members.
    pub page: &'a ResultPage<ProjectMember>,
    /// The page shown, its order and its size.
    pub at: ListAt,
}

impl Members<'_> {
    /// The pagination block of the list (FR-PLT-027).
    #[must_use]
    pub const fn block(&self) -> PageBlock<ListAddress<ProjectUrl<'_>, &'static str>> {
        PageBlock::list(
            project_url(&self.project.name, "/members"),
            "",
            self.at,
            self.page,
        )
    }
}

/// `fragments/member_row.html`: one member, the response to `PATCH
/// /projects/{p}/members/{user_id}`; the role select and the removal when
/// `can_manage_settings` (FR-ACC-009, FR-ACC-014, FR-IDN-030).
#[derive(Debug, Template)]
#[template(path = "fragments/member_row.html")]
pub struct MemberRow<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The member.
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
    /// The id of the form that field belongs to (`member-add` on the members page).
    pub form: &'a str,
    /// Checkboxes, to pick several users; radio buttons otherwise.
    pub multiple: bool,
}

crate::render_size!(
    Projects<'_>,
    ProjectRows<'_>,
    ProjectPage<'_>,
    ProjectDesc<'_>,
    ProjectDescForm<'_>,
    Members<'_>,
    MemberRow<'_>,
    UserSearch<'_>,
);
