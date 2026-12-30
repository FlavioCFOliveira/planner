//! Fake of `IReleaseService`.

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{
    BulkAssignmentInput, BulkEditResult, NewReleaseInput, PlanningListInput, ReleaseInput,
    ReleaseListView, ReleasePatch, ReleaseView,
};
use planner_business_contracts::error::BusinessError;
use planner_business_contracts::services::releases::IReleaseService;

use super::fake_service;

fake_service! {
    /// The fake [`IReleaseService`] (module [`crate::services`]).
    FakeReleaseService: IReleaseService {
        fn list_releases(
            caller: &Caller => Caller,
            project: &str => String,
            input: &PlanningListInput => PlanningListInput,
        ) -> ReleaseListView;
        fn create_release(
            caller: &Caller => Caller,
            project: &str => String,
            input: &NewReleaseInput => NewReleaseInput,
        ) -> ReleaseView;
        fn get_release(
            caller: &Caller => Caller,
            project: &str => String,
            id: u16 => u16,
        ) -> ReleaseView;
        fn update_release(
            caller: &Caller => Caller,
            project: &str => String,
            id: u16 => u16,
            patch: &ReleasePatch => ReleasePatch,
        ) -> ReleaseView;
        fn delete_release(caller: &Caller => Caller, project: &str => String, id: u16 => u16) -> ();
        fn release_release(
            caller: &Caller => Caller,
            project: &str => String,
            id: u16 => u16,
            input: &ReleaseInput => ReleaseInput,
        ) -> ReleaseView;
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
