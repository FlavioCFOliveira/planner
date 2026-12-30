//! Fake of `IProjectService`.

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{
    AdministeredProjectListView, NewProjectInput, PlanningListInput, ProjectAdministration,
    ProjectContext, ProjectListView, ProjectSettingsPatch, ProjectSettingsView, ProjectSwitcher,
    ReadableProject,
};
use planner_business_contracts::error::{BusinessError, Code, ErrorKind};
use planner_business_contracts::services::projects::IProjectService;
use planner_domain::values::ProjectName;

use super::fake_service;

fake_service! {
    /// The fake [`IProjectService`] (module [`crate::services`]).
    FakeProjectService: IProjectService {
        fn list_projects(
            caller: &Caller => Caller,
            input: &PlanningListInput => PlanningListInput,
        ) -> ProjectListView;
        fn administered_projects(
            caller: &Caller => Caller,
            input: &PlanningListInput => PlanningListInput,
        ) -> AdministeredProjectListView;
        fn administered_project(
            caller: &Caller => Caller,
            project: &str => String,
        ) -> ProjectAdministration;
        fn project_switcher(
            caller: &Caller => Caller,
            remembered: Option<&str> => Option<String>,
        ) -> ProjectSwitcher;
        fn project_context(caller: &Caller => Caller, project: &str => String) -> ProjectContext;
        fn write_context(caller: &Caller => Caller, project: &str => String) -> ProjectContext;
        fn settings_context(caller: &Caller => Caller, project: &str => String) -> ProjectContext;
        fn get_settings(caller: &Caller => Caller, project: &str => String) -> ProjectSettingsView;
        fn update_settings(
            caller: &Caller => Caller,
            project: &str => String,
            patch: &ProjectSettingsPatch => ProjectSettingsPatch,
        ) -> ProjectSettingsView;
        fn new_project_form(caller: &Caller => Caller) -> ();
        fn create_project(
            caller: &Caller => Caller,
            input: &NewProjectInput => NewProjectInput,
        ) -> ReadableProject;
        fn delete_project(caller: &Caller => Caller, project: &str => String) -> ();
        itself {
            fn project_name(&self, project: &str) -> Result<ProjectName, BusinessError> {
                ProjectName::new(project).map_err(|_| {
                    BusinessError::new(
                        ErrorKind::NotFound,
                        Code::NotFound,
                        "The project does not exist.",
                    )
                })
            }
        }
    }
}
