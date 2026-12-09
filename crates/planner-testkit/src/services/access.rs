//! Fake of `IAccessService`.

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{
    AdminUserView, MemberPatch, NewMemberInput, PageInput, ProjectMember, ResultPage,
    UserEmailPurpose, UserSearchResult,
};
use planner_business_contracts::error::BusinessError;
use planner_business_contracts::services::access::IAccessService;
use planner_domain::ids::ProjectRoleId;

use super::fake_service;

fake_service! {
    /// The fake [`IAccessService`] (module [`crate::services`]).
    FakeAccessService: IAccessService {
        fn list_members(
            caller: &Caller => Caller,
            project: &str => String,
            page: &PageInput<u32> => PageInput<u32>,
        ) -> ResultPage<ProjectMember, ProjectRoleId>;
        fn add_member(
            caller: &Caller => Caller,
            project: &str => String,
            input: &NewMemberInput => NewMemberInput,
        ) -> ProjectMember;
        fn update_member(
            caller: &Caller => Caller,
            project: &str => String,
            user_id: u32 => u32,
            patch: &MemberPatch => MemberPatch,
        ) -> ProjectMember;
        fn remove_member(
            caller: &Caller => Caller,
            project: &str => String,
            user_id: u32 => u32,
        ) -> ();
        fn resolve_user_email(
            caller: &Caller => Caller,
            project: &str => String,
            email: &str => String,
            purpose: UserEmailPurpose => UserEmailPurpose,
        ) -> u32;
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
