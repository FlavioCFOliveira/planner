//! The CLI token list of `/tokens` (FR-AUTH-004, FR-AUTH-005, FR-AUTH-028, FR-AUTH-044, FR-AUTH-045,
//! FR-AUTH-072…074; web-api.md W7).
//!
//! The structs borrow the business output `TokenView` as the services return it (LA28). The
//! list holds the active tokens only; revoke renders from `TokenView::can_revoke` (LA29). There
//! is no issue form: tokens are created only by a CLI login (FR-AUTH-045).

use askama::Template;
use planner_business_contracts::dto::{ResultPage, TokenView};
use planner_domain::enums::TokenKind;

use super::filters;
use super::layout::PageCaller;
use super::pagination::{ListAddress, ListAt, PageBlock};

/// What the revocation of a token of the kind `kind` does, and the command that creates another
/// (FR-AUTH-074).
#[must_use]
pub const fn revoke_effect(kind: &TokenKind) -> &'static str {
    match *kind {
        TokenKind::Login => {
            "The CLI on that device can no longer use this token. To use it again, run planner auth \
             login there."
        }
        TokenKind::SetupToken => {
            "The automation that uses this token stops working. To create another one, run planner \
             auth setup-token."
        }
    }
}

/// `tokens.html`: the caller's active tokens of `/tokens`: `DEVICE-ID`, id, kind, `issueddt`, last use
/// (none for a setup token), `expiresdt` and revoke, with the look of the other lists but no filter and
/// no order control (FR-AUTH-044, FR-AUTH-072…074).
#[derive(Debug, Template)]
#[template(path = "tokens.html")]
pub struct TokensPage<'a> {
    /// The session caller (layout).
    pub caller: &'a PageCaller,
    /// The page shown of the caller's tokens.
    pub page: &'a ResultPage<TokenView>,
    /// The page shown, its order and its size.
    pub at: ListAt,
}

impl TokensPage<'_> {
    /// The pagination block of the list (FR-PLT-027).
    #[must_use]
    pub const fn block(&self) -> PageBlock<ListAddress<&'static str, &'static str>> {
        PageBlock::list("/tokens", "", self.at, self.page)
    }
}

crate::render_size!(TokensPage<'_>);
