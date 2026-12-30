//! Fake of `ISprintService`.

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{
    BulkAssignmentInput, BulkEditResult, NewSprintInput, PlanningListInput, SprintListView,
    SprintPatch, SprintView,
};
use planner_business_contracts::error::BusinessError;
use planner_business_contracts::services::sprints::ISprintService;

use super::fake_service;

fake_service! {
    /// The fake [`ISprintService`] (module [`crate::services`]).
    FakeSprintService: ISprintService {
        fn list_sprints(
            caller: &Caller => Caller,
            project: &str => String,
            input: &PlanningListInput => PlanningListInput,
        ) -> SprintListView;
        fn create_sprint(
            caller: &Caller => Caller,
            project: &str => String,
            input: &NewSprintInput => NewSprintInput,
        ) -> SprintView;
        fn get_sprint(
            caller: &Caller => Caller,
            project: &str => String,
            id: u16 => u16,
        ) -> SprintView;
        fn update_sprint(
            caller: &Caller => Caller,
            project: &str => String,
            id: u16 => u16,
            patch: &SprintPatch => SprintPatch,
        ) -> SprintView;
        fn delete_sprint(caller: &Caller => Caller, project: &str => String, id: u16 => u16) -> ();
        fn activate_sprint(
            caller: &Caller => Caller,
            project: &str => String,
            id: u16 => u16,
        ) -> SprintView;
        fn close_sprint(
            caller: &Caller => Caller,
            project: &str => String,
            id: u16 => u16,
        ) -> SprintView;
            fn assign(
            caller: &Caller => Caller,
            project: &str => String,
            id: u16 => u16,
            input: &BulkAssignmentInput => BulkAssignmentInput,
        ) -> BulkEditResult;
        fn unassign(
            caller: &Caller => Caller,
            project: &str => String,
            id: u16 => u16,
            input: &BulkAssignmentInput => BulkAssignmentInput,
        ) -> BulkEditResult;
    }
}
