//! `IProjectService`: contract of the projects business unit (layered-architecture.md#business-units).
//!
//! functional-spec/multi-project.md: create, delete, settings; the
//! project list and `ProjectContext` (business-outputs.md, Caller and projects).

use planner_domain::entities::ProjectSettings;
use planner_domain::ids::ProjectId;

use crate::caller::Caller;
use crate::dto::{
    NewProjectInput, PageInput, ProjectContext, ProjectSettingsPatch, ReadableProject, ResultPage,
};
use crate::error::BusinessError;

/// The projects unit (layered-architecture.md, Business units).
///
/// A project the caller cannot read is refused with `NOT_FOUND`, indistinguishable from a
/// missing one (web-api.md Status mapping).
pub trait IProjectService: Send + Sync {
    /// The projects the caller can read: for an administrator every project, otherwise those
    /// where the caller holds a role; for a token, further limited to its grants (FR-PRJ-001,
    /// FR-ACC-006, FR-ACC-007; security.md, Authorisation). Serves `/projects`, `/` and
    /// `/admin/projects`.
    fn list_projects(
        &self,
        caller: &Caller,
        page: &PageInput<u16>,
    ) -> impl Future<Output = Result<ResultPage<ReadableProject, ProjectId>, BusinessError>> + Send;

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

    /// The project settings: its description (FR-PRJ-010). `GET /projects/{p}`.
    fn get_settings(
        &self,
        caller: &Caller,
        project: &str,
    ) -> impl Future<Output = Result<ProjectSettings, BusinessError>> + Send;

    /// Edits the project description; `owner` or administrator; audited in the project log
    /// only (FR-PRJ-010, FR-ACC-008, FR-AUD-015). `PATCH /projects/{p}`.
    fn update_settings(
        &self,
        caller: &Caller,
        project: &str,
        patch: &ProjectSettingsPatch,
    ) -> impl Future<Output = Result<ProjectSettings, BusinessError>> + Send;

    /// Refused unless the caller is an administrator with a session (FR-PRJ-008, FR-ACC-010,
    /// FR-AUTH-019). Serves the project create form, `GET /admin/projects/new`.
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

    /// Deletes a project: its database, roles and token permissions; administrator session
    /// only (FR-PRJ-008, FR-PRJ-009, FR-AUTH-020, FR-AUD-013, FR-AUD-014).
    /// `DELETE /admin/projects/{p}`.
    fn delete_project(
        &self,
        caller: &Caller,
        project: &str,
    ) -> impl Future<Output = Result<(), BusinessError>> + Send;
}
