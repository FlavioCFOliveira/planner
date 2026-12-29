//! Fake of `IViewService`.

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{
    AppliedFilter, AssigneeOptions, BulkEditOptions, CreationOptions, FilterInput, FilterMode,
    FilterOptions, FilterSuggestions, FilterView, GanttFilterInput, GanttView, PlanningItems,
    PlanningTarget, ProjectOverview, TagOptions,
};
use planner_business_contracts::error::BusinessError;
use planner_business_contracts::services::views::IViewService;

use super::fake_service;

fake_service! {
    /// The fake [`IViewService`] (module [`crate::services`]).
    FakeViewService: IViewService {
        fn gantt(
            caller: &Caller => Caller,
            project: &str => String,
            filter: &GanttFilterInput => GanttFilterInput,
        ) -> GanttView;
        fn filter_options(caller: &Caller => Caller, project: &str => String) -> FilterOptions;
        fn assignee_options(
            caller: &Caller => Caller,
            project: &str => String,
        ) -> AssigneeOptions;
        fn creation_options(
            caller: &Caller => Caller,
            project: &str => String,
            parent: Option<&str> => Option<String>,
        ) -> CreationOptions;
        fn tag_options(caller: &Caller => Caller, project: &str => String) -> TagOptions;
        fn search_tags(
            caller: &Caller => Caller,
            project: &str => String,
            q: Option<&str> => Option<String>,
        ) -> TagOptions;
        fn bulk_edit_options(
            caller: &Caller => Caller,
            project: &str => String,
        ) -> BulkEditOptions;
        fn resolve_filter(
            caller: &Caller => Caller,
            project: &str => String,
            view: FilterView => FilterView,
            filter: &FilterInput => FilterInput,
            mode: FilterMode => FilterMode,
        ) -> AppliedFilter;
        fn filter_suggestions(
            caller: &Caller => Caller,
            project: &str => String,
            view: FilterView => FilterView,
            field: Option<&str> => Option<String>,
            op: Option<&str> => Option<String>,
            q: Option<&str> => Option<String>,
        ) -> FilterSuggestions;
        fn project_overview(
            caller: &Caller => Caller,
            project: &str => String,
        ) -> ProjectOverview;
        fn planning_items(
            caller: &Caller => Caller,
            project: &str => String,
            target: PlanningTarget => PlanningTarget,
        ) -> PlanningItems;
    }
}
