//! `IWorkItemService`: contract of the work items business unit (layered-architecture.md#business-units).
//!
//! functional-spec/work-items.md,
//! functional-spec/closing-rules.md: CRUD, hierarchy, close and reopen,
//! blocking links, tag application.

use crate::caller::Caller;
use crate::dto::{
    ActivityInput, BulkEditFields, BulkEditInput, BulkEditResult, LinkRole, ListOrder,
    NewWorkItemInput, TagApplication, WorkItemActivityView, WorkItemCandidates, WorkItemDetail,
    WorkItemListInput, WorkItemListView, WorkItemPageView, WorkItemPanelView, WorkItemPatch,
    WorkItemRowView, WorkItemRowsView, WorkItemView,
};
use crate::error::BusinessError;

/// The work items unit (layered-architecture.md, Business units).
///
/// Reads need `read`; writes need `read+write` (FR-ACC-004, FR-AUTH-008).
pub trait IWorkItemService: Send + Sync {
    /// The Work Items of the project with their assignees, under the filter, and the filter as
    /// applied (FR-VIEW-002, FR-VIEW-035…046, FR-WI-015; business-outputs.md Work Item filter).
    /// `GET /projects/{p}/workitems`.
    fn list_work_items(
        &self,
        caller: &Caller,
        project: &str,
        input: &WorkItemListInput,
    ) -> impl Future<Output = Result<WorkItemListView, BusinessError>> + Send;

    /// One Work Item with its tags, blocking links and flags (FR-WI-002, FR-WI-009, FR-WI-017,
    /// FR-TAG-005; LA29). `GET /projects/{p}/workitems/{id}`.
    fn get_work_item(
        &self,
        caller: &Caller,
        project: &str,
        id: u32,
    ) -> impl Future<Output = Result<WorkItemDetail, BusinessError>> + Send;

    /// One Work Item as the board drawer shows it: its detail, its parent, Sprint and Release
    /// by title or name, its open blockers and its child progress (FR-KBN-073 to FR-KBN-075).
    /// `GET /projects/{p}/workitems/{id}/panel` of the WEBSITE.
    fn work_item_panel(
        &self,
        caller: &Caller,
        project: &str,
        id: u32,
    ) -> impl Future<Output = Result<WorkItemPanelView, BusinessError>> + Send;

    /// The Work Item list as the WEBSITE shows it: one page of rows under the filter, with the
    /// names a row shows, and the open and closed counts under the filter without its `state`
    /// token (FR-VIEW-002, FR-VIEW-035…049). Refusals as [`IWorkItemService::list_work_items`].
    /// `GET /projects/{p}/workitems` of the WEBSITE.
    fn list_work_item_rows(
        &self,
        caller: &Caller,
        project: &str,
        input: &WorkItemListInput,
    ) -> impl Future<Output = Result<WorkItemRowsView, BusinessError>> + Send;

    /// The order that a list reads in `order`, the text of the parameter in the address of a list
    /// already shown (web-api.md Pagination): what the links drawn again into that list carry. It
    /// reads no data. `None` without a text, or for one that a list refuses. Also the order of the
    /// activity that the address of an item page carries (FR-VIEW-083).
    fn list_order(&self, order: Option<&str>) -> Option<ListOrder>;

    /// The page size that a list reads in `limit`, the text of a parameter that states it
    /// (web-api.md Pagination): what an address that shows several lists, or a write that answers
    /// with a page of one, carries for each. It reads no data. `None` without a text.
    ///
    /// # Errors
    ///
    /// `VALIDATION_FAILED` for a `limit` that a list refuses, as the list refuses it (FR-PLT-024).
    fn page_limit(&self, limit: Option<&str>) -> Result<Option<u16>, BusinessError>;

    /// One row of the WEBSITE's Work Item list, whatever filter the list has (FR-VIEW-049).
    /// Refusals as [`IWorkItemService::get_work_item`].
    fn work_item_row(
        &self,
        caller: &Caller,
        project: &str,
        id: u32,
    ) -> impl Future<Output = Result<WorkItemRowView, BusinessError>> + Send;

    /// One Work Item as its page of the WEBSITE shows it, without its children and its activity:
    /// what the drawer shows, the rows of the Work Items at the other end of its blocking links,
    /// and its creation and newest change from the audit log (FR-WI-002, FR-WI-009, FR-AUD-010).
    /// Refusals as [`IWorkItemService::get_work_item`].
    /// `GET /projects/{p}/workitems/{id}` of the WEBSITE.
    fn work_item_page(
        &self,
        caller: &Caller,
        project: &str,
        id: u32,
    ) -> impl Future<Output = Result<WorkItemPageView, BusinessError>> + Send;

    /// One page of the activity of a Work Item: its comments and its own audit entries merged by
    /// date, oldest first unless `input` gives the other order (FR-VIEW-082), an entry before a
    /// comment of the same second, with the names of what the entries refer to (FR-CMT-002,
    /// FR-AUD-010). The entries of its comments are not part of it.
    /// Refusals as [`IWorkItemService::get_work_item`], and those of the page (web-api.md W3).
    /// WEBSITE only.
    fn work_item_activity(
        &self,
        caller: &Caller,
        project: &str,
        id: u32,
        input: &ActivityInput,
    ) -> impl Future<Output = Result<WorkItemActivityView, BusinessError>> + Send;

    /// Creates a Work Item (FR-WI-002…005, FR-WI-016, FR-WI-025, FR-CLS-002, FR-CLS-003,
    /// FR-SPR-011, FR-SPR-020, FR-REL-007, FR-REL-015, FR-KBN-021), with its optional assignee
    /// (FR-WI-038) and tags, all in one operation (FR-WI-039, FR-KBN-042).
    /// `POST /projects/{p}/workitems`.
    fn create_work_item(
        &self,
        caller: &Caller,
        project: &str,
        input: &NewWorkItemInput,
    ) -> impl Future<Output = Result<WorkItemView, BusinessError>> + Send;

    /// Edits a Work Item, its assignee included (FR-WI-010, FR-WI-016, FR-WI-022, FR-WI-028…036,
    /// FR-CLS-005, FR-SPR-011, FR-SPR-020, FR-REL-007, FR-REL-015).
    /// `PATCH /projects/{p}/workitems/{id}`.
    fn update_work_item(
        &self,
        caller: &Caller,
        project: &str,
        id: u32,
        patch: &WorkItemPatch,
    ) -> impl Future<Output = Result<WorkItemDetail, BusinessError>> + Send;

    /// Makes the same changes to each of several Work Items (FR-VIEW-098…103). Each is updated on
    /// its own, all its changes or none, under the rules of the operations on one Work Item; one
    /// that is refused does not prevent the others, and the order of the ids does not matter. A
    /// change that sets what is already so is accepted and changes nothing.
    /// `POST /projects/{p}/workitems/bulk`.
    ///
    /// Refused as a whole, with nothing changed: no Work Item, more than 100 or a repeated one,
    /// no change, an unknown state, a caller who may not write, an assignee who cannot be
    /// assigned, a tag, Sprint, Release or parent that does not exist
    /// (`ErrorExtension::MissingReference`, with `NOT_FOUND` for a tag), two tags of one name among those to add and not to
    /// remove (`TAG_NAME_CONFLICT`, FR-TAG-017). A failure before the first accepted Work Item is
    /// returned as the error, a later one in `BulkEditResult::failure`.
    fn bulk_update_work_items(
        &self,
        caller: &Caller,
        project: &str,
        input: &BulkEditInput,
    ) -> impl Future<Output = Result<BulkEditResult, BusinessError>> + Send;

    /// What a bulk edit admits for Work Items of the kinds `kinds`, the literals of FR-WI-001 in any
    /// order, and why not (FR-VIEW-096), with the level of the bulk edit. No kind, or a text that
    /// is none, is refused.
    fn bulk_edit_fields(
        &self,
        caller: &Caller,
        project: &str,
        kinds: &[String],
    ) -> impl Future<Output = Result<BulkEditFields, BusinessError>> + Send;

    /// The open Work Items that `q` finds, by `title` or by `#<id>` (FR-VIEW-041), whose kind is
    /// allowed as the parent of every one of `kinds` (FR-VIEW-095, BR-WI-014); `None` without a
    /// text. Level and refusals as [`IWorkItemService::bulk_edit_fields`].
    fn parent_candidates(
        &self,
        caller: &Caller,
        project: &str,
        kinds: &[String],
        q: &str,
    ) -> impl Future<Output = Result<Option<WorkItemCandidates>, BusinessError>> + Send;

    /// The Work Items that `q` finds, by `title` or by `#<id>` (FR-VIEW-041), and that a new
    /// blocking link of `id` may name: only Issues for [`LinkRole::BlockedBy`], and neither `id`
    /// itself nor one already linked to it in that direction (FR-VIEW-078); `None` without a text.
    /// Needs the level of [`IWorkItemService::add_blocking`]. [`LinkRole::Blocks`] on a Work Item
    /// that is no Issue is `WI_BLOCKER_NOT_ISSUE` (FR-WI-009).
    fn link_candidates(
        &self,
        caller: &Caller,
        project: &str,
        id: u32,
        role: LinkRole,
        q: &str,
    ) -> impl Future<Output = Result<Option<WorkItemCandidates>, BusinessError>> + Send;

    /// Deletes a Work Item with its comments, links and tag assignments, clearing its
    /// children's parent (FR-WI-020, FR-WI-021, FR-WI-024, FR-AUD-014).
    /// `DELETE /projects/{p}/workitems/{id}`.
    fn delete_work_item(
        &self,
        caller: &Caller,
        project: &str,
        id: u32,
    ) -> impl Future<Output = Result<(), BusinessError>> + Send;

    /// Closes a Work Item (FR-WI-007, FR-CLS-001, FR-CLS-007, UC-CLS-001).
    /// `POST /projects/{p}/workitems/{id}/close`.
    fn close_work_item(
        &self,
        caller: &Caller,
        project: &str,
        id: u32,
    ) -> impl Future<Output = Result<WorkItemDetail, BusinessError>> + Send;

    /// Reopens a Work Item (FR-WI-008, FR-CLS-002, FR-CLS-003, FR-CLS-006, FR-CLS-008).
    /// `POST /projects/{p}/workitems/{id}/reopen`.
    fn reopen_work_item(
        &self,
        caller: &Caller,
        project: &str,
        id: u32,
    ) -> impl Future<Output = Result<WorkItemDetail, BusinessError>> + Send;

    /// Applies a tag, given by its id or its written form (FR-TAG-021), to a Work Item (FR-TAG-005, FR-TAG-006, FR-TAG-011, FR-KBN-021), in the
    /// place of the tags of the same name that it has (FR-TAG-016), which the outcome gives.
    /// `PUT /projects/{p}/workitems/{id}/tags/{tag_id}`.
    fn apply_tag(
        &self,
        caller: &Caller,
        project: &str,
        id: u32,
        tag: &str,
    ) -> impl Future<Output = Result<TagApplication, BusinessError>> + Send;

    /// Removes a tag from a Work Item (FR-TAG-005, FR-TAG-011, FR-KBN-021).
    /// `DELETE /projects/{p}/workitems/{id}/tags/{tag_id}`.
    fn remove_tag(
        &self,
        caller: &Caller,
        project: &str,
        id: u32,
        tag: &str,
    ) -> impl Future<Output = Result<WorkItemDetail, BusinessError>> + Send;

    /// Adds the link by which the Issue `id` blocks `blocked_id` (FR-WI-009, FR-WI-017,
    /// FR-WI-023, FR-CLS-004). The WEBSITE may show either end, so the presentation layer
    /// reads the Work Item it shows with [`IWorkItemService::get_work_item`].
    /// `PUT /projects/{p}/workitems/{id}/blocks/{blocked_id}`.
    fn add_blocking(
        &self,
        caller: &Caller,
        project: &str,
        id: u32,
        blocked_id: u32,
    ) -> impl Future<Output = Result<(), BusinessError>> + Send;

    /// Removes the link by which the Issue `id` blocks `blocked_id` (FR-WI-009, FR-WI-017).
    /// `DELETE /projects/{p}/workitems/{id}/blocks/{blocked_id}`.
    fn remove_blocking(
        &self,
        caller: &Caller,
        project: &str,
        id: u32,
        blocked_id: u32,
    ) -> impl Future<Output = Result<(), BusinessError>> + Send;
}
