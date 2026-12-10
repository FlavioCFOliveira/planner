//! `IViewService`: contract of the views business unit (layered-architecture.md#business-units).
//!
//! functional-spec/project-views.md: the Gantt view model, and the
//! unpaged `FilterOptions` and `TagOptions` (business-outputs.md, Sprints and Releases), and the
//! Work Item tree of the Overview page (business-outputs.md, Work Item tree).

use crate::caller::Caller;
use crate::dto::{
    AssigneeOptions, FilterInput, FilterOptions, GanttView, TagOptions, WorkItemTree,
};
use crate::error::BusinessError;

/// The views unit (layered-architecture.md, Business units). Every operation needs `read`.
pub trait IViewService: Send + Sync {
    /// The Gantt view model under the Sprint and Release filters, positions computed with the
    /// business clock (FR-VIEW-003…018; business-outputs.md, Gantt view model).
    /// `GET /projects/{p}/gantt`.
    fn gantt(
        &self,
        caller: &Caller,
        project: &str,
        filter: &FilterInput,
    ) -> impl Future<Output = Result<GanttView, BusinessError>> + Send;

    /// Every Sprint and every Release of the project, unpaged, for the filters and the Work
    /// Item form selects, and every user assigned to one of its Work Items, for the assignee
    /// filter (FR-VIEW-006, FR-VIEW-034, FR-KBN-018, FR-KBN-032, FR-WI-018, FR-WI-019).
    fn filter_options(
        &self,
        caller: &Caller,
        project: &str,
    ) -> impl Future<Output = Result<FilterOptions, BusinessError>> + Send;

    /// The members of the project who may be assigned to a Work Item, those holding `owner` or
    /// `member` (FR-WI-028, FR-WI-030, FR-WI-038), for the WEBSITE assignee form and create
    /// form; needs `read` (business-outputs.md, Sprints and Releases).
    fn assignee_options(
        &self,
        caller: &Caller,
        project: &str,
    ) -> impl Future<Output = Result<AssigneeOptions, BusinessError>> + Send;

    /// Every tag of the project, unpaged, for tag application and the board column forms
    /// (FR-TAG-005, FR-KBN-003, FR-KBN-023).
    fn tag_options(
        &self,
        caller: &Caller,
        project: &str,
    ) -> impl Future<Output = Result<TagOptions, BusinessError>> + Send;

    /// The Work Item tree of the project Overview page: open non-Issue Work Items, with the
    /// progress of their descendant Tasks (FR-VIEW-019…027, BR-VIEW-001, BR-VIEW-002;
    /// business-outputs.md, Work Item tree). WEBSITE only: `GET /projects/{p}`.
    fn work_item_tree(
        &self,
        caller: &Caller,
        project: &str,
    ) -> impl Future<Output = Result<WorkItemTree, BusinessError>> + Send;
}
