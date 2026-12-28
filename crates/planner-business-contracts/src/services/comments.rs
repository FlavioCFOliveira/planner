//! `ICommentService`: contract of the comments business unit (layered-architecture.md#business-units).
//!
//! functional-spec/comments.md.

use planner_domain::ids::WorkItemId;

use crate::caller::Caller;
use crate::dto::{CommentListView, CommentPatch, CommentView, NewCommentInput, PageInput};
use crate::error::BusinessError;

/// The comments unit (layered-architecture.md, Business units).
pub trait ICommentService: Send + Sync {
    /// The comments of one Work Item; needs `read` (FR-CMT-002, FR-CMT-013).
    /// `GET /projects/{p}/workitems/{id}/comments`.
    fn list_comments(
        &self,
        caller: &Caller,
        project: &str,
        work_item_id: u32,
        page: &PageInput,
    ) -> impl Future<Output = Result<CommentListView, BusinessError>> + Send;

    /// Creates a comment authored by the caller; needs `read+write` (FR-CMT-002…005,
    /// FR-CMT-011). `POST /projects/{p}/workitems/{id}/comments`.
    fn create_comment(
        &self,
        caller: &Caller,
        project: &str,
        work_item_id: u32,
        input: &NewCommentInput,
    ) -> impl Future<Output = Result<CommentView, BusinessError>> + Send;

    /// One comment; needs `read` (FR-CMT-013). `GET /projects/{p}/comments/{id}`.
    fn get_comment(
        &self,
        caller: &Caller,
        project: &str,
        id: u32,
    ) -> impl Future<Output = Result<CommentView, BusinessError>> + Send;

    /// One comment, refused with `FORBIDDEN` unless the caller may edit it: the edit form has
    /// the rights of the edit (FR-CMT-006, FR-CMT-010; web-api.md WEBSITE routes, Forms).
    /// `GET /projects/{p}/comments/{id}/edit`.
    fn edit_comment_form(
        &self,
        caller: &Caller,
        project: &str,
        id: u32,
    ) -> impl Future<Output = Result<CommentView, BusinessError>> + Send;

    /// Edits a comment's text: its author while `member` or `owner`, an `owner`, or an
    /// administrator (FR-CMT-006, FR-CMT-008, FR-CMT-010). `PATCH /projects/{p}/comments/{id}`.
    fn update_comment(
        &self,
        caller: &Caller,
        project: &str,
        id: u32,
        patch: &CommentPatch,
    ) -> impl Future<Output = Result<CommentView, BusinessError>> + Send;

    /// Deletes a comment, with the rights of the edit (FR-CMT-007, FR-CMT-010), and gives the
    /// Work Item it was on.
    /// `DELETE /projects/{p}/comments/{id}`.
    fn delete_comment(
        &self,
        caller: &Caller,
        project: &str,
        id: u32,
    ) -> impl Future<Output = Result<WorkItemId, BusinessError>> + Send;
}
