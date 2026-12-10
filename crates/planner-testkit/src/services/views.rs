//! Fake of `IViewService`.

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{
    AssigneeOptions, FilterInput, FilterOptions, GanttView, TagOptions, WorkItemTree,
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
            filter: &FilterInput => FilterInput,
        ) -> GanttView;
        fn filter_options(caller: &Caller => Caller, project: &str => String) -> FilterOptions;
        fn assignee_options(
            caller: &Caller => Caller,
            project: &str => String,
        ) -> AssigneeOptions;
        fn tag_options(caller: &Caller => Caller, project: &str => String) -> TagOptions;
        fn work_item_tree(caller: &Caller => Caller, project: &str => String) -> WorkItemTree;
    }
}
