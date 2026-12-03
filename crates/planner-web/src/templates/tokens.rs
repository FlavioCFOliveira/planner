//! The CLI token list of `/tokens`, its rows, the issue form of `/tokens/new` and the one-time
//! display of a new token's secret (FR-AUTH-001…009, FR-AUTH-017, FR-AUTH-026, FR-AUTH-028,
//! UC-AUTH-001; web-api.md W7).
//!
//! The structs borrow the business outputs `TokenView` and `TokenIssueChoices` as the services
//! return them (LA28). Revoke renders from `TokenView::can_revoke` (LA29). The issue form
//! carries no rule attribute: the `DEVICE-ID` syntax (FR-AUTH-023), the expiry range
//! (FR-AUTH-003) and the grants are checked by the business layer (LA29).

use askama::Template;
use planner_business_contracts::dto::{ResultPage, TokenIssueChoices, TokenView};
use planner_domain::ids::TokenId;
use planner_domain::values::TokenSecret;

use super::filters;
use super::layout::PageCaller;

/// `tokens.html`: the caller's tokens of `/tokens`: id, `deviceid`, `issueddt`, `expiresdt`,
/// the revoked or expired state and the grants; "New token" loading `/tokens/new`
/// (FR-AUTH-001, FR-AUTH-005, FR-AUTH-017).
#[derive(Debug, Template)]
#[template(path = "tokens.html")]
pub struct TokensPage<'a> {
    /// The session caller (layout).
    pub caller: &'a PageCaller,
    /// The first page of the caller's tokens.
    pub page: &'a ResultPage<TokenView, TokenId>,
}

/// `fragments/token_rows.html`: the rows of a following page, with the pager row
/// (web-api.md W7 Pages); `tokens.html` includes it for the first page.
#[derive(Debug, Template)]
#[template(path = "fragments/token_rows.html")]
pub struct TokenRows<'a> {
    /// A page of the caller's tokens.
    pub page: &'a ResultPage<TokenView, TokenId>,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

/// `fragments/token_row.html`: one token, the response to `POST /tokens/{id}/revoke`; revoke
/// when `can_revoke` (LA29; FR-AUTH-004, FR-AUTH-028).
#[derive(Debug, Template)]
#[template(path = "fragments/token_row.html")]
pub struct TokenRow<'a> {
    /// The token.
    pub token: &'a TokenView,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

/// `fragments/token_form.html`: the issue form of `/tokens/new`: the `DEVICE-ID`
/// (FR-AUTH-009), one level per readable project, `none`, `read` or `read+write`
/// (FR-AUTH-006), and the expiry in days, prefilled with `default_expiry` (FR-AUTH-002,
/// FR-AUTH-003); posted to `/tokens` as `deviceid`, `expiry` and the repeated pair `project`,
/// `level` in project order (web-api.md Request bodies), replaced by the one-time secret.
#[derive(Debug, Template)]
#[template(path = "fragments/token_form.html")]
pub struct TokenForm<'a> {
    /// The projects the caller can read and the default expiry.
    pub choices: &'a TokenIssueChoices,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

/// `fragments/token_secret.html`: the response to `POST /tokens`: the new token's secret in
/// `<code>` and the warning that it is shown once (FR-AUTH-017, UC-AUTH-001).
#[derive(Debug, Template)]
#[template(path = "fragments/token_secret.html")]
pub struct TokenSecretFragment<'a> {
    /// The secret of the token just issued.
    pub secret: &'a TokenSecret,
}

crate::render_size!(
    TokensPage<'_>,
    TokenRows<'_>,
    TokenRow<'_>,
    TokenForm<'_>,
    TokenSecretFragment<'_>,
);
