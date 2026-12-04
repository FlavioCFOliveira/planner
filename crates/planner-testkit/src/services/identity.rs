//! Fake of `IIdentityService`.

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{
    AdminUserView, LoginCallbackInput, LoginRedirect, LoginSession, PageInput, PhotoInput,
    ProfilePatch, ProfileView, ResultPage, UserCard,
};
use planner_business_contracts::error::BusinessError;
use planner_business_contracts::services::identity::IIdentityService;
use planner_domain::ids::UserId;

use super::fake_service;

fake_service! {
    /// The fake [`IIdentityService`] (module [`crate::services`]).
    FakeIdentityService: IIdentityService {
        fn login_start(return_to: Option<&str> => Option<String>) -> LoginRedirect;
        fn login_callback(input: &LoginCallbackInput => LoginCallbackInput) -> LoginSession;
        fn user_card(caller: &Caller => Caller, user_id: u32 => u32) -> UserCard;
        fn user_photo(caller: &Caller => Caller, user_id: u32 => u32) -> Option<Vec<u8>>;
        fn own_profile(caller: &Caller => Caller) -> ProfileView;
        fn update_own_profile(
            caller: &Caller => Caller,
            patch: &ProfilePatch => ProfilePatch,
        ) -> ProfileView;
        fn set_own_photo(
            caller: &Caller => Caller,
            input: &PhotoInput => PhotoInput,
        ) -> ProfileView;
        fn remove_own_photo(caller: &Caller => Caller) -> ProfileView;
        fn list_users(
            caller: &Caller => Caller,
            page: &PageInput<u32> => PageInput<u32>,
        ) -> ResultPage<AdminUserView, UserId>;
        fn user_profile(caller: &Caller => Caller, user_id: u32 => u32) -> ProfileView;
        fn update_user_profile(
            caller: &Caller => Caller,
            user_id: u32 => u32,
            patch: &ProfilePatch => ProfilePatch,
        ) -> ProfileView;
        fn set_user_photo(
            caller: &Caller => Caller,
            user_id: u32 => u32,
            input: &PhotoInput => PhotoInput,
        ) -> ProfileView;
        fn remove_user_photo(caller: &Caller => Caller, user_id: u32 => u32) -> ProfileView;
        fn deactivate_user(caller: &Caller => Caller, user_id: u32 => u32) -> AdminUserView;
        fn reactivate_user(caller: &Caller => Caller, user_id: u32 => u32) -> AdminUserView;
    }
}
