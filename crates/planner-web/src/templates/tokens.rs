//! The CLI token list of `/tokens` and its rows (FR-AUTH-004, FR-AUTH-005, FR-AUTH-028,
//! FR-AUTH-044, FR-AUTH-045; web-api.md W7).
//!
//! The structs borrow the business output `TokenView` as the services return it (LA28). The
//! list holds the active tokens only; revoke renders from `TokenView::can_revoke` (LA29). There
//! is no issue form: tokens are created only by a CLI login (FR-AUTH-045).

use askama::Template;
use planner_business_contracts::dto::{ResultPage, TokenView};
use planner_domain::ids::TokenId;

use super::filters;
use super::layout::PageCaller;

/// `tokens.html`: the caller's active tokens of `/tokens`: id, kind, `DEVICE-ID`, `issueddt`,
/// last use (none for a setup token) and `expiresdt` (FR-AUTH-044).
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

/// `fragments/token_row.html`: one token, also the response to `POST /tokens/{id}/revoke`,
/// marked revoked when `can_revoke` is false (LA29; FR-AUTH-004, FR-AUTH-028).
#[derive(Debug, Template)]
#[template(path = "fragments/token_row.html")]
pub struct TokenRow<'a> {
    /// The token.
    pub token: &'a TokenView,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

crate::render_size!(TokensPage<'_>, TokenRows<'_>, TokenRow<'_>);
