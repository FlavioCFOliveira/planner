//! Fake of `ITagService`.

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{NewTagInput, PlanningListInput, TagListView, TagPatch};
use planner_business_contracts::error::BusinessError;
use planner_business_contracts::services::tags::ITagService;
use planner_domain::entities::Tag;

use super::fake_service;

fake_service! {
    /// The fake [`ITagService`] (module [`crate::services`]).
    FakeTagService: ITagService {
        fn list_tags(
            caller: &Caller => Caller,
            project: &str => String,
            input: &PlanningListInput => PlanningListInput,
        ) -> TagListView;
        fn create_tag(
            caller: &Caller => Caller,
            project: &str => String,
            input: &NewTagInput => NewTagInput,
        ) -> Tag;
        fn get_tag(caller: &Caller => Caller, project: &str => String, tag: &str => String) -> Tag;
        fn update_tag(
            caller: &Caller => Caller,
            project: &str => String,
            tag: &str => String,
            patch: &TagPatch => TagPatch,
        ) -> Tag;
        fn delete_tag(caller: &Caller => Caller, project: &str => String, tag: &str => String) -> ();
    }
}
