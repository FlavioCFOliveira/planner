//! The pages of the CLI login: consent, hand-back, code, refusal and result (FR-AUTH-032,
//! FR-AUTH-033, FR-AUTH-035, FR-AUTH-056, FR-AUTH-057; security.md, Consent; web-api.md,
//! WEBSITE routes of the login). Each renders its own minimal shell, like the error page: no
//! `layout.html`, no project switcher.

use askama::Template;
use planner_business_contracts::dto::ConsentView;

/// `oauth_consent.html`: the `DEVICE-ID`, the user's name to display, the statement of
/// FR-AUTH-032 and the requested kind; the form posting the request back with `csrf_token`
/// and `decision`.
#[derive(Debug, Template)]
#[template(path = "oauth_consent.html")]
pub struct ConsentPage<'a> {
    /// The consent view of the business layer.
    pub view: &'a ConsentView,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

/// `oauth_handback.html`: the meta refresh to the loopback listener, and a link (SE12).
#[derive(Debug, Template)]
#[template(path = "oauth_handback.html")]
pub struct HandBackPage<'a> {
    /// `redirect_uri` with `code` and `state`, or with `error` and `state`.
    pub location: &'a str,
}

/// The minutes a login code is valid (FR-AUTH-052).
pub const CODE_MINUTES: i64 = planner_domain::entities::LOGIN_CODE_LIFETIME.whole_minutes();

/// `oauth_code.html`: the value `<code>#<state>` to paste, with a copy button.
#[derive(Debug, Template)]
#[template(path = "oauth_code.html")]
pub struct CodePage<'a> {
    /// The value to paste.
    pub value: &'a str,
}

/// `oauth_refused.html`: the refusal of the pasted-code mode, with no code (FR-AUTH-035).
#[derive(Debug, Default, Template)]
#[template(path = "oauth_refused.html")]
pub struct RefusedPage;

/// The outcome named by `GET /oauth/result` (security.md, Consent, Success page).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoginOutcome {
    /// `authorized`.
    Authorized,
    /// `refused`.
    Refused,
    /// `failed`.
    Failed,
}

impl LoginOutcome {
    /// The outcome of the `outcome` parameter; `None` for any other value.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "authorized" => Some(Self::Authorized),
            "refused" => Some(Self::Refused),
            "failed" => Some(Self::Failed),
            _ => None,
        }
    }
}

/// `oauth_result.html`: a fixed text per outcome naming the `DEVICE-ID` (FR-AUTH-057).
#[derive(Debug, Template)]
#[template(path = "oauth_result.html")]
pub struct LoginResultPage<'a> {
    /// The page heading.
    pub heading: &'static str,
    /// The sentence that ends with the `DEVICE-ID`.
    pub message: &'static str,
    /// The `DEVICE-ID`.
    pub device_id: &'a str,
}

impl<'a> LoginResultPage<'a> {
    /// The page of `outcome` for `device_id`.
    #[must_use]
    pub const fn new(outcome: LoginOutcome, device_id: &'a str) -> Self {
        let (heading, message) = match outcome {
            LoginOutcome::Authorized => (
                "planner CLI authorised",
                "The planner CLI was authorised on the device with DEVICE-ID",
            ),
            LoginOutcome::Refused => (
                "Authorisation refused",
                "The planner CLI was not authorised on the device with DEVICE-ID",
            ),
            LoginOutcome::Failed => (
                "Login failed",
                "The login of the planner CLI failed on the device with DEVICE-ID",
            ),
        };
        Self {
            heading,
            message,
            device_id,
        }
    }
}

crate::render_size!(
    ConsentPage<'_>,
    HandBackPage<'_>,
    CodePage<'_>,
    RefusedPage,
    LoginResultPage<'_>,
);
