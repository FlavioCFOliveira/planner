//! `IProjectService`: contract of the projects business unit (layered-architecture.md#business-units).
//!
//! functional-spec/multi-project.md: create, delete, settings; the readable projects by name,
//! the project switcher and `ProjectContext` (business-outputs.md, Caller and projects).

use planner_domain::values::ProjectName;

use crate::caller::Caller;
use crate::dto::{
    AdministeredProjectListView, NewProjectInput, PlanningListInput, ProjectAdministration,
    ProjectContext, ProjectListView, ProjectSettingsPatch, ProjectSettingsView, ProjectSwitcher,
    ReadableProject,
};
use crate::error::BusinessError;

/// The projects unit (layered-architecture.md, Business units).
///
/// A project the caller cannot read is refused with `NOT_FOUND`, indistinguishable from a
/// missing one (web-api.md Status mapping).
pub trait IProjectService: Send + Sync {
    /// The projects the caller can read: for an administrator every project, otherwise those
    /// where the caller holds a role; for a token, further limited to its grants (FR-PRJ-001,
    /// FR-ACC-006, FR-ACC-007; security.md, Authorisation). Ordered by project name, ascending
    /// (`order=desc` reverses it); `total` counts the projects of that list only (FR-PRJ-011,
    /// FR-PLT-025; web-api.md Project listing). The free text `search` of `input` keeps those whose
    /// name contains it, ignoring letter case; the list shows no id, so `#<id>` is a text as any
    /// other (FR-PRJ-032).
    fn list_projects(
        &self,
        caller: &Caller,
        input: &PlanningListInput,
    ) -> impl Future<Output = Result<ProjectListView, BusinessError>> + Send;

    /// Every active project of the platform with its members and owners, by name, under the free
    /// text `search` of `input`; administrator session only, whatever the caller's project roles
    /// (FR-PRJ-024, FR-PRJ-025, BR-PRJ-002, FR-AUTH-047). Another operation than
    /// [`IProjectService::list_projects`]. For `GET /admin/projects`.
    fn administered_projects(
        &self,
        caller: &Caller,
        input: &PlanningListInput,
    ) -> impl Future<Output = Result<AdministeredProjectListView, BusinessError>> + Send;

    /// The active project that `project` names, with its id, its name and its description, for the page
    /// on which it is administered; administrator session only, whatever the caller's role in the
    /// project. Any other caller is refused with `FORBIDDEN` before the project is looked up, so
    /// that the refusal does not say whether it exists; to an administrator, a project that does not
    /// exist is `NOT_FOUND` (FR-PRJ-036, FR-PRJ-037, FR-PRJ-038, FR-PRJ-041).
    /// `GET /admin/projects/{p}`.
    fn administered_project(
        &self,
        caller: &Caller,
        project: &str,
    ) -> impl Future<Output = Result<ProjectAdministration, BusinessError>> + Send;

    /// The WEBSITE project switcher: the caller's project list, unpaged, in the order of
    /// [`IProjectService::list_projects`], and the current project: `remembered` when it parses
    /// as a project name and names a project of the list, otherwise the first project, `None`
    /// with an empty list (FR-PRJ-011, FR-PRJ-016, FR-PRJ-018; business-outputs.md, Caller and
    /// projects). `remembered` is the page's project on a project page, otherwise the raw
    /// remembered-project cookie (security.md, Remembered-project cookie). Session callers
    /// only: a token caller is refused with `FORBIDDEN` (FR-PRJ-023, FR-AUTH-024).
    fn project_switcher(
        &self,
        caller: &Caller,
        remembered: Option<&str>,
    ) -> impl Future<Output = Result<ProjectSwitcher, BusinessError>> + Send;

    /// The project of a project page and the caller's rights on it; needs `read`
    /// (business-outputs.md, Caller and projects; LA29).
    fn project_context(
        &self,
        caller: &Caller,
        project: &str,
    ) -> impl Future<Output = Result<ProjectContext, BusinessError>> + Send;

    /// As [`IProjectService::project_context`], but refused with `FORBIDDEN` unless the caller
    /// holds `read+write` (FR-ACC-004, BR-ACC-003). Serves the WEBSITE create and edit forms
    /// whose write needs `read+write` and no role, which have the level of that write
    /// (web-api.md WEBSITE routes, Forms).
    fn write_context(
        &self,
        caller: &Caller,
        project: &str,
    ) -> impl Future<Output = Result<ProjectContext, BusinessError>> + Send;

    /// As [`IProjectService::write_context`], but refused with `FORBIDDEN` unless the caller
    /// also holds the `owner` role or is an administrator (FR-ACC-003, FR-ACC-008, FR-KBN-016,
    /// FR-PRJ-010). Serves the WEBSITE forms whose write needs `owner` (web-api.md WEBSITE
    /// routes, Forms).
    fn settings_context(
        &self,
        caller: &Caller,
        project: &str,
    ) -> impl Future<Output = Result<ProjectContext, BusinessError>> + Send;

    /// The name of the project that `project`, the text of an address, names (FR-PRJ-005): what an
    /// application writes in the addresses of its answers. It reads nothing and says nothing of
    /// the project's existence; a text that is no name is refused with `NOT_FOUND`, as by every
    /// operation.
    fn project_name(&self, project: &str) -> Result<ProjectName, BusinessError>;

    /// The project name and settings: its description (FR-PRJ-010). `GET /projects/{p}`.
    fn get_settings(
        &self,
        caller: &Caller,
        project: &str,
    ) -> impl Future<Output = Result<ProjectSettingsView, BusinessError>> + Send;

    /// Edits the project description; `owner` or administrator; audited in the project log
    /// only (FR-PRJ-010, FR-ACC-008, FR-AUD-015). `PATCH /projects/{p}`.
    fn update_settings(
        &self,
        caller: &Caller,
        project: &str,
        patch: &ProjectSettingsPatch,
    ) -> impl Future<Output = Result<ProjectSettingsView, BusinessError>> + Send;

    /// Refused unless the caller is an administrator with a session (FR-PRJ-008, FR-ACC-010,
    /// FR-AUTH-047). Serves the project create form, `GET /admin/new-project`.
    fn new_project_form(
        &self,
        caller: &Caller,
    ) -> impl Future<Output = Result<(), BusinessError>> + Send;

    /// Creates a project with its initial owners and provisions its database; administrator
    /// session only (FR-PRJ-002, FR-PRJ-005, FR-PRJ-006, FR-PRJ-008, FR-ACC-010, FR-ACC-015,
    /// FR-ACC-018). `POST /admin/projects`.
    fn create_project(
        &self,
        caller: &Caller,
        input: &NewProjectInput,
    ) -> impl Future<Output = Result<ReadableProject, BusinessError>> + Send;

    /// Deletes a project: its database and roles; administrator session only (FR-PRJ-008,
    /// FR-PRJ-009, FR-AUD-013, FR-AUD-014).
    /// `DELETE /admin/projects/{p}`.
    fn delete_project(
        &self,
        caller: &Caller,
        project: &str,
    ) -> impl Future<Output = Result<(), BusinessError>> + Send;
}
