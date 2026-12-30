//! `IReleaseService`: contract of the releases business unit (layered-architecture.md#business-units).
//!
//! functional-spec/releases.md.

use crate::caller::Caller;
use crate::dto::{
    BulkAssignmentInput, BulkEditResult, NewReleaseInput, PlanningListInput, ReleaseInput,
    ReleaseListView, ReleasePatch, ReleaseView,
};
use crate::error::BusinessError;

/// The releases unit (layered-architecture.md, Business units).
///
/// Reads need `read`; writes need `read+write` (FR-REL-008). Writes are audited with `entity`
/// `release` (FR-REL-009).
pub trait IReleaseService: Send + Sync {
    /// The Releases of the project under a state and a free text, with their flags and their counts by
    /// state (FR-REL-001, FR-REL-002, FR-REL-031, BR-REL-003; LA29). Any other filter is `VALIDATION_FAILED`.
    /// `GET /projects/{p}/releases`.
    fn list_releases(
        &self,
        caller: &Caller,
        project: &str,
        input: &PlanningListInput,
    ) -> impl Future<Output = Result<ReleaseListView, BusinessError>> + Send;

    /// Creates an unreleased Release (FR-REL-010…012, FR-REL-017, FR-REL-021).
    /// `POST /projects/{p}/releases`.
    fn create_release(
        &self,
        caller: &Caller,
        project: &str,
        input: &NewReleaseInput,
    ) -> impl Future<Output = Result<ReleaseView, BusinessError>> + Send;

    /// One Release with its flags (FR-REL-002; LA29). `GET /projects/{p}/releases/{id}`.
    fn get_release(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
    ) -> impl Future<Output = Result<ReleaseView, BusinessError>> + Send;

    /// Edits an unreleased Release (FR-REL-012, FR-REL-014, FR-REL-019, FR-REL-021).
    /// `PATCH /projects/{p}/releases/{id}`.
    fn update_release(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
        patch: &ReleasePatch,
    ) -> impl Future<Output = Result<ReleaseView, BusinessError>> + Send;

    /// Deletes an unreleased Release with no Work Item (FR-REL-016, FR-REL-020).
    /// `DELETE /projects/{p}/releases/{id}`.
    fn delete_release(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
    ) -> impl Future<Output = Result<(), BusinessError>> + Send;

    /// Releases a Release whose Work Items are all closed, on a date not later than the
    /// current UTC date (FR-REL-004, FR-REL-005, FR-REL-013, FR-REL-018, FR-REL-019,
    /// UC-REL-001). `POST /projects/{p}/releases/{id}/release`.
    fn release_release(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
        input: &ReleaseInput,
    ) -> impl Future<Output = Result<ReleaseView, BusinessError>> + Send;

    /// Assigns several Work Items to the Release: the bulk edit whose one change is that Release
    /// (FR-REL-022, FR-REL-024…026). A Release that does not exist is `NOT_FOUND`.
    /// `POST /projects/{p}/releases/{id}/assign`.
    fn assign(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
        input: &BulkAssignmentInput,
    ) -> impl Future<Output = Result<BulkEditResult, BusinessError>> + Send;

    /// Unassigns several Work Items from the Release: the bulk edit that clears it, except that a Work
    /// Item assigned to another Release is refused on its own with `REL_NOT_ASSIGNED` (FR-REL-023…026).
    /// A Release that does not exist is `NOT_FOUND`.
    /// `POST /projects/{p}/releases/{id}/unassign`.
    fn unassign(
        &self,
        caller: &Caller,
        project: &str,
        id: u16,
        input: &BulkAssignmentInput,
    ) -> impl Future<Output = Result<BulkEditResult, BusinessError>> + Send;
}
