//! Fake of `IAuthenticationService`.

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{
    AuthorizeInput, AuthorizeOutcome, CallerContext, CodeExchangeInput, ConsentOutcome,
    IssuedToken, MeView, PageInput, RefreshInput, ResultPage, TokenView,
};
use planner_business_contracts::error::BusinessError;
use planner_business_contracts::services::authentication::IAuthenticationService;

use planner_domain::values::CliDeviceId;

use super::fake_service;

fake_service! {
    /// The fake [`IAuthenticationService`] (module [`crate::services`]).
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
        fn login_result_device(device_id: Option<&str> => Option<String>) -> CliDeviceId;
        fn logout(caller: &Caller => Caller) -> ();
        fn list_tokens(
            caller: &Caller => Caller,
            page: &PageInput => PageInput,
        ) -> ResultPage<TokenView>;
        fn revoke_token(caller: &Caller => Caller, token_id: u32 => u32) -> TokenView;
        fn authorize(
            caller: &Caller => Caller,
            input: &AuthorizeInput => AuthorizeInput,
        ) -> AuthorizeOutcome;
        fn consent(
            caller: &Caller => Caller,
            input: &AuthorizeInput => AuthorizeInput,
        ) -> ConsentOutcome;
        fn exchange_code(input: &CodeExchangeInput => CodeExchangeInput) -> IssuedToken;
        fn refresh(input: &RefreshInput => RefreshInput) -> IssuedToken;
        fn me(caller: &Caller => Caller) -> MeView;
        fn revoke_own_token(caller: &Caller => Caller) -> ();
    }
}
