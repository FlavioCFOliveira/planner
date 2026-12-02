//! Fake of `IWorkItemService`.

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{
    NewWorkItemInput, ResultPage, WorkItemDetail, WorkItemListInput, WorkItemPatch,
};
use planner_business_contracts::error::BusinessError;
use planner_business_contracts::services::work_items::IWorkItemService;
use planner_domain::entities::WorkItem;
use planner_domain::ids::WorkItemId;

use super::fake_service;

fake_service! {
    /// The fake [`IWorkItemService`] (module [`crate::services`]).
    FakeWorkItemService: IWorkItemService {
        fn list_work_items(
            caller: &Caller => Caller,
            project: &str => String,
            input: &WorkItemListInput => WorkItemListInput,
        ) -> ResultPage<WorkItem, WorkItemId>;
        fn get_work_item(
            caller: &Caller => Caller,
            project: &str => String,
            id: u32 => u32,
        ) -> WorkItemDetail;
        fn create_work_item(
            caller: &Caller => Caller,
            project: &str => String,
            input: &NewWorkItemInput => NewWorkItemInput,
        ) -> WorkItem;
        fn update_work_item(
            caller: &Caller => Caller,
            project: &str => String,
            id: u32 => u32,
            patch: &WorkItemPatch => WorkItemPatch,
        ) -> WorkItemDetail;
        fn delete_work_item(
            caller: &Caller => Caller,
            project: &str => String,
            id: u32 => u32,
        ) -> ();
        fn close_work_item(
            caller: &Caller => Caller,
            project: &str => String,
            id: u32 => u32,
        ) -> WorkItemDetail;
        fn reopen_work_item(
            caller: &Caller => Caller,
            project: &str => String,
            id: u32 => u32,
        ) -> WorkItemDetail;
        fn apply_tag(
            caller: &Caller => Caller,
            project: &str => String,
            id: u32 => u32,
            tag_id: u16 => u16,
        ) -> WorkItemDetail;
        fn remove_tag(
            caller: &Caller => Caller,
            project: &str => String,
            id: u32 => u32,
            tag_id: u16 => u16,
        ) -> WorkItemDetail;
        fn add_blocking(
            caller: &Caller => Caller,
            project: &str => String,
            id: u32 => u32,
            blocked_id: u32 => u32,
        ) -> ();
        fn remove_blocking(
            caller: &Caller => Caller,
            project: &str => String,
            id: u32 => u32,
            blocked_id: u32 => u32,
        ) -> ();
    }
}
