//! `ISprintService`: contract of the sprints business unit (layered-architecture.md#business-units).
//!
//! functional-spec/sprints.md.

use crate::caller::Caller;
use crate::dto::{
    BulkAssignmentInput, BulkEditResult, NewSprintInput, PlanningListInput, SprintListView,
    SprintPatch, SprintView,
};
use crate::error::BusinessError;

/// The sprints unit (layered-architecture.md, Business units).
///
/// Reads need `read`; writes need `read+write` (FR-SPR-013). Writes are audited with `entity`
/// `sprint` (FR-SPR-014).
pub trait ISprintService: Send + Sync {
    /// The Sprints of the project under a state and a free text, with their flags and their counts by
    /// state (FR-SPR-001, FR-SPR-002, FR-SPR-038, BR-SPR-004; LA29). A filter outside FR-SPR-039 is `VALIDATION_FAILED`.
    /// `GET /projects/{p}/sprints`.
    fn list_sprints(
        &self,
        caller: &Caller,
        project: &str,
        input: &PlanningListInput,
    ) -> impl Future<Output = Result<SprintListView, BusinessError>> + Send;

    /// Creates a `planned` Sprint (FR-SPR-003, FR-SPR-006, FR-SPR-015…018, FR-SPR-024).
    /// `POST /projects/{p}/sprints`.
    fn create_sprint(
        &self,
        caller: &Caller,
        project: &str,
        input: &NewSprintInput,
    ) -> impl Future<Output = Result<SprintView, BusinessError>> + Send;

    /// One Sprint with its flags (FR-SPR-002; LA29). `GET /projects/{p}/sprints/{id}`.
    fn get_sprint(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
    ) -> impl Future<Output = Result<SprintView, BusinessError>> + Send;

    /// Edits a Sprint that is not `closed` (FR-SPR-016, FR-SPR-017, FR-SPR-022, FR-SPR-024).
    /// `PATCH /projects/{p}/sprints/{id}`.
    fn update_sprint(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
        patch: &SprintPatch,
    ) -> impl Future<Output = Result<SprintView, BusinessError>> + Send;

    /// Deletes a Sprint with no Work Item that is not `closed` (FR-SPR-021, FR-SPR-023).
    /// `DELETE /projects/{p}/sprints/{id}`.
    fn delete_sprint(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
    ) -> impl Future<Output = Result<(), BusinessError>> + Send;

    /// Makes a `planned` Sprint `active`, while no other Sprint is (FR-SPR-007, FR-SPR-008,
    /// BR-SPR-001). `POST /projects/{p}/sprints/{id}/activate`.
    fn activate_sprint(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
    ) -> impl Future<Output = Result<SprintView, BusinessError>> + Send;

    /// Closes an `active` Sprint whose Work Items are all closed (FR-SPR-007, FR-SPR-009,
    /// UC-SPR-001). `POST /projects/{p}/sprints/{id}/close`.
    fn close_sprint(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
    ) -> impl Future<Output = Result<SprintView, BusinessError>> + Send;

    /// Assigns several Work Items to the Sprint: the bulk edit whose one change is that Sprint
    /// (FR-SPR-025, FR-SPR-027…029). A Sprint that does not exist is `NOT_FOUND`.
    /// `POST /projects/{p}/sprints/{id}/assign`.
    fn assign(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
        input: &BulkAssignmentInput,
    ) -> impl Future<Output = Result<BulkEditResult, BusinessError>> + Send;

    /// Unassigns several Work Items from the Sprint: the bulk edit that clears it, except that a Work
    /// Item assigned to another Sprint is refused on its own with `SPR_NOT_ASSIGNED` (FR-SPR-026…029).
    /// A Sprint that does not exist is `NOT_FOUND`.
    /// `POST /projects/{p}/sprints/{id}/unassign`.
    fn unassign(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
        input: &BulkAssignmentInput,
    ) -> impl Future<Output = Result<BulkEditResult, BusinessError>> + Send;
}
