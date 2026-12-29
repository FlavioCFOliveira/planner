//! `IViewService`: contract of the views business unit (layered-architecture.md#business-units).
//!
//! functional-spec/project-views.md: the Gantt view model, and the
//! unpaged `FilterOptions` and `TagOptions` (business-outputs.md, Sprints and Releases), the
//! blocks of the Overview page (business-outputs.md, Project overview) and the
//! Work Items of a Sprint or a Release (business-outputs.md, Planning items).

use crate::caller::Caller;
use crate::dto::{
    AppliedFilter, AssigneeOptions, BulkEditOptions, CreationOptions, FilterInput, FilterMode,
    FilterOptions, FilterSuggestions, FilterView, GanttFilterInput, GanttView, PlanningItems,
    PlanningTarget, ProjectOverview, TagOptions,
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
        filter: &GanttFilterInput,
    ) -> impl Future<Output = Result<GanttView, BusinessError>> + Send;

    /// Every Sprint and every Release of the project, unpaged, for the Gantt filters, the
    /// filter bar and the Work Item form selects, and every user assigned to one of its Work
    /// Items, for the `assignee` suggestions (FR-VIEW-006, FR-VIEW-040, FR-VIEW-047, FR-WI-018,
    /// FR-WI-019).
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

    /// What the create dialog of a Work Item offers, with the level of the creation (FR-VIEW-063);
    /// with `parent`, only the kinds that it admits (FR-VIEW-076). A parent that is no number is
    /// `MALFORMED`, FR-WI-015, an empty one is none, one that does not exist is
    /// `NOT_FOUND`, and one whose kind admits no child `WI_PARENT_NOT_ALLOWED` (FR-WI-016).
    fn creation_options(
        &self,
        caller: &Caller,
        project: &str,
        parent: Option<&str>,
    ) -> impl Future<Output = Result<CreationOptions, BusinessError>> + Send;

    /// Every tag of the project, unpaged, for tag application and the board column forms
    /// (FR-TAG-005, FR-KBN-003, FR-KBN-023).
    fn tag_options(
        &self,
        caller: &Caller,
        project: &str,
    ) -> impl Future<Output = Result<TagOptions, BusinessError>> + Send;

    /// The tags of [`Self::tag_options`] whose written form contains `q`, compared as the `tag`
    /// suggestions of [`Self::filter_suggestions`] are, all of them; every tag when `q` is absent
    /// or only spaces (FR-KBN-076, FR-VIEW-073, FR-VIEW-095). WEBSITE only:
    /// `GET /projects/{p}/tag-search`.
    fn search_tags(
        &self,
        caller: &Caller,
        project: &str,
        q: Option<&str>,
    ) -> impl Future<Output = Result<TagOptions, BusinessError>> + Send;

    /// The Sprints that are not closed and the Releases that are not released, unpaged, for the
    /// bulk edit of the WEBSITE's Work Item list (FR-VIEW-095).
    fn bulk_edit_options(
        &self,
        caller: &Caller,
        project: &str,
    ) -> impl Future<Output = Result<BulkEditOptions, BusinessError>> + Send;

    /// The filter `filter` of `view` resolved for the caller, in canonical order: refused at
    /// the first failing rule in mode `Request`, each failing token dropped in mode
    /// `Remembered` (FR-VIEW-035…046, FR-KBN-063; business-outputs.md Work Item filter).
    fn resolve_filter(
        &self,
        caller: &Caller,
        project: &str,
        view: FilterView,
        filter: &FilterInput,
        mode: FilterMode,
    ) -> impl Future<Output = Result<AppliedFilter, BusinessError>> + Send;

    /// The suggestions of the filter bar: without `field`, the fields of `view`; with `field`,
    /// its operators; with `field` and `op` (`eq`, `not` or `or`), its values, special values
    /// first, then the first 20 entities whose label contains `q` ignoring letter case
    /// (FR-VIEW-047; business-outputs.md Work Item filter). A field or operator the view does
    /// not take is refused as the filter refuses it.
    fn filter_suggestions(
        &self,
        caller: &Caller,
        project: &str,
        view: FilterView,
        field: Option<&str>,
        op: Option<&str>,
        q: Option<&str>,
    ) -> impl Future<Output = Result<FilterSuggestions, BusinessError>> + Send;

    /// The blocks of the project Overview page, all read from one snapshot (FR-VIEW-019,
    /// FR-VIEW-106; business-outputs.md, Project overview): the totals of the Work Items
    /// (FR-VIEW-116…121), the open Work Items assigned to the caller (FR-VIEW-107…110), the
    /// current Sprint (FR-VIEW-111…113) and the open Issues (FR-VIEW-114). WEBSITE only:
    /// `GET /projects/{p}`.
    fn project_overview(
        &self,
        caller: &Caller,
        project: &str,
    ) -> impl Future<Output = Result<ProjectOverview, BusinessError>> + Send;

    /// Every Work Item assigned to the Sprint or the Release `target`, unpaged, with its
    /// assignee, in the groups Unstarted, Ongoing and Completed; `NOT_FOUND` when `target` does
    /// not exist (FR-SPR-030…037, FR-REL-027…030; business-outputs.md, Planning items). WEBSITE
    /// only: `GET /projects/{p}/sprints/{id}`, `GET /projects/{p}/releases/{id}`.
    fn planning_items(
        &self,
        caller: &Caller,
        project: &str,
        target: PlanningTarget,
    ) -> impl Future<Output = Result<PlanningItems, BusinessError>> + Send;
}
