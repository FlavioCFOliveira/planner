//! Fake of `ICommentService`.

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{
    CommentPatch, CommentView, NewCommentInput, PageInput, ResultPage,
};
use planner_business_contracts::error::BusinessError;
use planner_business_contracts::services::comments::ICommentService;
use planner_domain::ids::CommentId;

use super::fake_service;

fake_service! {
    /// The fake [`ICommentService`] (module [`crate::services`]).
    FakeCommentService: ICommentService {
        fn list_comments(
            caller: &Caller => Caller,
            project: &str => String,
            work_item_id: u32 => u32,
            page: &PageInput<u32> => PageInput<u32>,
        ) -> ResultPage<CommentView, CommentId>;
        fn create_comment(
            caller: &Caller => Caller,
            project: &str => String,
            work_item_id: u32 => u32,
            input: &NewCommentInput => NewCommentInput,
        ) -> CommentView;
        fn get_comment(
            caller: &Caller => Caller,
            project: &str => String,
            id: u32 => u32,
        ) -> CommentView;
        fn edit_comment_form(
            caller: &Caller => Caller,
            project: &str => String,
            id: u32 => u32,
        ) -> CommentView;
        fn update_comment(
            caller: &Caller => Caller,
            project: &str => String,
            id: u32 => u32,
            patch: &CommentPatch => CommentPatch,
        ) -> CommentView;
        fn delete_comment(caller: &Caller => Caller, project: &str => String, id: u32 => u32) -> ();
    }
}
