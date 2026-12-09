//! Fake of `ITagService`.

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{NewTagInput, PageInput, ResultPage, TagPatch};
use planner_business_contracts::error::BusinessError;
use planner_business_contracts::services::tags::ITagService;
use planner_domain::entities::Tag;
use planner_domain::ids::TagId;

use super::fake_service;

fake_service! {
    /// The fake [`ITagService`] (module [`crate::services`]).
    FakeTagService: ITagService {
        fn list_tags(
            caller: &Caller => Caller,
            project: &str => String,
            page: &PageInput<u16> => PageInput<u16>,
        ) -> ResultPage<Tag, TagId>;
        fn create_tag(
            caller: &Caller => Caller,
            project: &str => String,
            input: &NewTagInput => NewTagInput,
        ) -> Tag;
        fn get_tag(caller: &Caller => Caller, project: &str => String, id: u16 => u16) -> Tag;
        fn update_tag(
            caller: &Caller => Caller,
            project: &str => String,
            id: u16 => u16,
            patch: &TagPatch => TagPatch,
        ) -> Tag;
        fn delete_tag(caller: &Caller => Caller, project: &str => String, id: u16 => u16) -> ();
    }
}
