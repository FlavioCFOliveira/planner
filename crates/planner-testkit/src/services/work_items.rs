//! Fake of `IWorkItemService`.

use super::fake_service;
use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{
    ActivityInput, BulkEditFields, BulkEditInput, BulkEditResult, LinkRole, ListOrder,
    MAX_PAGE_LIMIT, NewWorkItemInput, TagApplication, WorkItemActivityView, WorkItemCandidates,
    WorkItemDetail, WorkItemListInput, WorkItemListView, WorkItemPageView, WorkItemPanelView,
    WorkItemPatch, WorkItemRowView, WorkItemRowsView, WorkItemView,
};
use planner_business_contracts::error::{BusinessError, FieldCode, FieldError};
use planner_business_contracts::services::work_items::IWorkItemService;

fake_service! {
    /// The fake [`IWorkItemService`] (module [`crate::services`]).
    FakeWorkItemService: IWorkItemService {
        fn list_work_items(
            caller: &Caller => Caller,
            project: &str => String,
            input: &WorkItemListInput => WorkItemListInput,
        ) -> WorkItemListView;
        fn get_work_item(
            caller: &Caller => Caller,
            project: &str => String,
            id: u32 => u32,
        ) -> WorkItemDetail;
        fn work_item_panel(
            caller: &Caller => Caller,
            project: &str => String,
            id: u32 => u32,
        ) -> WorkItemPanelView;
        fn list_work_item_rows(
            caller: &Caller => Caller,
            project: &str => String,
            input: &WorkItemListInput => WorkItemListInput,
        ) -> WorkItemRowsView;
        fn work_item_row(
            caller: &Caller => Caller,
            project: &str => String,
            id: u32 => u32,
        ) -> WorkItemRowView;
        fn work_item_page(
            caller: &Caller => Caller,
            project: &str => String,
            id: u32 => u32,
        ) -> WorkItemPageView;
        fn work_item_activity(
            caller: &Caller => Caller,
            project: &str => String,
            id: u32 => u32,
            input: &ActivityInput => ActivityInput,
        ) -> WorkItemActivityView;
        fn create_work_item(
            caller: &Caller => Caller,
            project: &str => String,
            input: &NewWorkItemInput => NewWorkItemInput,
        ) -> WorkItemView;
        fn update_work_item(
            caller: &Caller => Caller,
            project: &str => String,
            id: u32 => u32,
            patch: &WorkItemPatch => WorkItemPatch,
        ) -> WorkItemDetail;
        fn bulk_update_work_items(
            caller: &Caller => Caller,
            project: &str => String,
            input: &BulkEditInput => BulkEditInput,
        ) -> BulkEditResult;
        fn bulk_edit_fields(
            caller: &Caller => Caller,
            project: &str => String,
            kinds: &[String] => Vec<String>,
        ) -> BulkEditFields;
        fn parent_candidates(
            caller: &Caller => Caller,
            project: &str => String,
            kinds: &[String] => Vec<String>,
            q: &str => String,
        ) -> Option<WorkItemCandidates>;
        fn link_candidates(
            caller: &Caller => Caller,
            project: &str => String,
            id: u32 => u32,
            role: LinkRole => LinkRole,
            q: &str => String,
        ) -> Option<WorkItemCandidates>;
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
            tag: &str => String,
        ) -> TagApplication;
        fn remove_tag(
            caller: &Caller => Caller,
            project: &str => String,
            id: u32 => u32,
            tag: &str => String,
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
        itself {
            fn list_order(&self, order: Option<&str>) -> Option<ListOrder> {
                match order?.trim() {
                    "asc" => Some(ListOrder::Asc),
                    "desc" => Some(ListOrder::Desc),
                    _ => None,
                }
            }
            fn page_limit(&self, limit: Option<&str>) -> Result<Option<u16>, BusinessError> {
                let Some(text) = limit else { return Ok(None) };
                let code = match text.parse::<i64>() {
                    Ok(number) => match u16::try_from(number) {
                        Ok(limit) if (1..=MAX_PAGE_LIMIT).contains(&limit) => return Ok(Some(limit)),
                        _ => FieldCode::OutOfRange,
                    },
                    Err(_) => FieldCode::Malformed,
                };
                Err(BusinessError::validation(
                    "One or more fields are invalid.",
                    vec![FieldError::new("limit", code, "FR-PLT-024").with_value(text)],
                ))
            }
        }
    }
}
