//! Fake of `IAccessService`.

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{
    AdminUserView, MemberListView, MemberPatch, NewMemberInput, PlanningListInput, ProjectMember,
    UserInput, UserSearchResult,
};
use planner_business_contracts::error::BusinessError;
use planner_business_contracts::services::access::IAccessService;

use super::fake_service;

fake_service! {
    /// The fake [`IAccessService`] (module [`crate::services`]).
    FakeAccessService: IAccessService {
        fn list_members(
            caller: &Caller => Caller,
            project: &str => String,
            input: &PlanningListInput => PlanningListInput,
        ) -> MemberListView;
        fn add_member(
            caller: &Caller => Caller,
            project: &str => String,
            input: &NewMemberInput => NewMemberInput,
        ) -> ProjectMember;
        fn get_member(
            caller: &Caller => Caller,
            project: &str => String,
            user: &UserInput => UserInput,
        ) -> ProjectMember;
        fn update_member(
            caller: &Caller => Caller,
            project: &str => String,
            user: &UserInput => UserInput,
            patch: &MemberPatch => MemberPatch,
        ) -> ProjectMember;
        fn remove_member(
            caller: &Caller => Caller,
            project: &str => String,
            user: &UserInput => UserInput,
        ) -> ();
        fn search_project_users(
            caller: &Caller => Caller,
            project: &str => String,
            q: &str => String,
        ) -> UserSearchResult;
        fn search_users(caller: &Caller => Caller, q: &str => String) -> UserSearchResult;
        fn grant_admin(caller: &Caller => Caller, user_id: u32 => u32) -> AdminUserView;
        fn remove_admin(caller: &Caller => Caller, user_id: u32 => u32) -> AdminUserView;
    }
}
