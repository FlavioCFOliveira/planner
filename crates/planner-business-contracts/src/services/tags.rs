//! `ITagService`: contract of the tags business unit (layered-architecture.md#business-units).
//!
//! functional-spec/tags.md. The unpaged `TagOptions` belong to the views unit
//! (layered-architecture.md, Business units).

use planner_domain::entities::Tag;

use crate::caller::Caller;
use crate::dto::{NewTagInput, PlanningListInput, TagListView, TagPatch};
use crate::error::BusinessError;

/// The tags unit (layered-architecture.md, Business units).
///
/// Reads need `read`; writes need `read+write` (FR-TAG-011). A `tag` is given by its id, only
/// digits, or by its written form, resolved after the permission check (FR-TAG-021).
pub trait ITagService: Send + Sync {
    /// The tags of the project under a filter by type and free text, with the counts by type
    /// (FR-TAG-001, FR-TAG-022, BR-TAG-004). `GET /projects/{p}/tags`.
    fn list_tags(
        &self,
        caller: &Caller,
        project: &str,
        input: &PlanningListInput,
    ) -> impl Future<Output = Result<TagListView, BusinessError>> + Send;

    /// Creates a tag (FR-TAG-002…004, FR-TAG-007, FR-TAG-008, FR-TAG-012…015).
    /// `POST /projects/{p}/tags`.
    fn create_tag(
        &self,
        caller: &Caller,
        project: &str,
        input: &NewTagInput,
    ) -> impl Future<Output = Result<Tag, BusinessError>> + Send;

    /// One tag. `GET /projects/{p}/tags/{id}`.
    fn get_tag(
        &self,
        caller: &Caller,
        project: &str,
        tag: &str,
    ) -> impl Future<Output = Result<Tag, BusinessError>> + Send;

    /// Edits a tag, which stays applied and keeps its board columns (FR-TAG-007, FR-TAG-009,
    /// FR-TAG-012…015, FR-KBN-017). `PATCH /projects/{p}/tags/{id}`.
    fn update_tag(
        &self,
        caller: &Caller,
        project: &str,
        tag: &str,
        patch: &TagPatch,
    ) -> impl Future<Output = Result<Tag, BusinessError>> + Send;

    /// Deletes a tag, removing it from every Work Item and every board column it defines
    /// (FR-TAG-010, FR-KBN-017, FR-AUD-014). `DELETE /projects/{p}/tags/{id}`.
    fn delete_tag(
        &self,
        caller: &Caller,
        project: &str,
        tag: &str,
    ) -> impl Future<Output = Result<(), BusinessError>> + Send;
}
