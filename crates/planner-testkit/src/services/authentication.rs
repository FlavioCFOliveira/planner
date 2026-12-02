//! Fake of `IAuthenticationService`.

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{
    CallerContext, PageInput, ResultPage, TokenIssueChoices, TokenIssueInput, TokenView,
};
use planner_business_contracts::error::BusinessError;
use planner_business_contracts::services::authentication::IAuthenticationService;
use planner_domain::ids::TokenId;
use planner_domain::values::TokenSecret;

use super::fake_service;

fake_service! {
    /// The fake [`IAuthenticationService`] (module [`crate::services`]). `TokenSecret` is not
    /// `Clone`: a default for `issue_token` is set with [`super::FakeMethod::set_default_with`].
    FakeAuthenticationService: IAuthenticationService {
        fn authenticate_session(
            session_cookie: Option<&str> => Option<String>,
        ) -> Option<(Caller, CallerContext)>;
        fn authenticate_session_write(
            session_cookie: Option<&str> => Option<String>,
            csrf_token: Option<&str> => Option<String>,
        ) -> Option<(Caller, CallerContext)>;
        fn authenticate_token(
            bearer: Option<&str> => Option<String>,
            device_id: Option<&str> => Option<String>,
        ) -> Caller;
        fn logout(caller: &Caller => Caller) -> ();
        fn list_tokens(
            caller: &Caller => Caller,
            page: &PageInput<u32> => PageInput<u32>,
        ) -> ResultPage<TokenView, TokenId>;
        fn token_issue_choices(caller: &Caller => Caller) -> TokenIssueChoices;
        fn issue_token(
            caller: &Caller => Caller,
            input: &TokenIssueInput => TokenIssueInput,
        ) -> TokenSecret;
        fn revoke_token(caller: &Caller => Caller, token_id: u32 => u32) -> TokenView;
    }
}
