//! `ISprintService`: contract of the sprints business unit (layered-architecture.md#business-units).
//!
//! functional-spec/sprints.md.

use planner_domain::ids::SprintId;

use crate::caller::Caller;
use crate::dto::{
    BulkAssignmentInput, BulkAssignmentResult, NewSprintInput, PageInput, ResultPage, SprintPatch,
    SprintView,
};
use crate::error::BusinessError;

/// The sprints unit (layered-architecture.md, Business units).
///
/// Reads need `read`; writes need `read+write` (FR-SPR-013). Writes are audited with `entity`
/// `sprint` (FR-SPR-014).
pub trait ISprintService: Send + Sync {
    /// The Sprints of the project with their flags (FR-SPR-001, FR-SPR-002; LA29).
    /// `GET /projects/{p}/sprints`.
    fn list_sprints(
        &self,
        caller: &Caller,
        project: &str,
        page: &PageInput<u16>,
    ) -> impl Future<Output = Result<ResultPage<SprintView, SprintId>, BusinessError>> + Send;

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

    /// Assigns several Work Items to the Sprint in one all-or-nothing operation; one already in
    /// it is accepted unchanged (FR-SPR-025, FR-SPR-027…029; web-api.md Bulk assignment). A
    /// refusal is `SPR_BULK_REFUSED` with `failures`. `POST /projects/{p}/sprints/{id}/assign`.
    fn assign(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
        input: &BulkAssignmentInput,
    ) -> impl Future<Output = Result<BulkAssignmentResult, BusinessError>> + Send;

    /// Unassigns several Work Items from the Sprint in one all-or-nothing operation; each must
    /// be assigned to it (FR-SPR-026…029). `POST /projects/{p}/sprints/{id}/unassign`.
    fn unassign(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
        input: &BulkAssignmentInput,
    ) -> impl Future<Output = Result<BulkAssignmentResult, BusinessError>> + Send;
}
