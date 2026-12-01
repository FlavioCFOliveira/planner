//! The base layout, the project navigation, the error page and fragment, and the login page.
//!
//! Every page extends `layout.html` and therefore has a `caller: &CallerContext` field; every
//! project page also has a `project: &ProjectContext` field, which `nav_project.html` reads.
//! The structs borrow the business outputs as the services return them (LA28). The error
//! templates take primitives only, so they do not depend on `BusinessError`: one struct serves
//! every status of web-api.md Status mapping and `CSRF_REJECTED`.

use askama::Template;
use planner_business_contracts::dto::{CallerContext, ProjectContext};

/// `layout.html`: the document shell of every page (security.md CSRF step 2 and SE7;
/// architecture.md A5).
///
/// Carries the CSRF token in `<meta name="csrf-token">`, in `hx-headers:inherited` on `<body>`
/// and in the logout form; disables htmx's injected indicator CSS; loads the stylesheet and the
/// scripts from their hashed `/static/{name}` URLs; shows the caller (LA32), the links to
/// `/profile` and `/tokens` (FR-IDN-007, FR-AUTH-017) and, when `is_admin` is set, the
/// administration links (FR-ACC-007; business-outputs.md Caller and projects); holds the page's one error area,
/// `<div id="errors">`, which refusals are retargeted to (web-api.md WEBSITE routes, Refusals).
/// Rendered alone, its blocks are empty.
#[derive(Debug, Template)]
#[template(path = "layout.html")]
pub struct Layout<'a> {
    /// The session caller (business-outputs.md, Caller and projects).
    pub caller: &'a CallerContext,
}

/// `nav_project.html`: the navigation of a project page (FR-VIEW-001; web-api.md W7).
///
/// The three views (Work Item list, boards, Gantt chart), Sprints, Releases, tags, the audit log
/// and the members, each at its W7 page route.
#[derive(Debug, Template)]
#[template(path = "nav_project.html")]
pub struct NavProject<'a> {
    /// The project of the page and the caller's rights on it (LA29).
    pub project: &'a ProjectContext,
}

/// `error.html`: a refusal or failure rendered as a full page (web-api.md Status mapping; LA13).
#[derive(Debug, Template)]
#[template(path = "error.html")]
pub struct ErrorPage<'a> {
    /// The HTTP status.
    pub status: u16,
    /// The problem `code` (web-api.md Errors).
    pub code: &'a str,
    /// The requirement id, when one applies (web-api.md Errors).
    pub requirement: Option<&'a str>,
    /// The request id (P7).
    pub request_id: &'a str,
}

/// `fragments/error.html`: a refusal or failure as the fragment htmx 4 swaps for a 4xx or 5xx
/// response (web-api.md WEBSITE routes, Write responses).
#[derive(Debug, Template)]
#[template(path = "fragments/error.html")]
pub struct ErrorFragment<'a> {
    /// The HTTP status.
    pub status: u16,
    /// The problem `code` (web-api.md Errors).
    pub code: &'a str,
    /// The requirement id, when one applies (web-api.md Errors).
    pub requirement: Option<&'a str>,
    /// The request id (P7).
    pub request_id: &'a str,
}

/// `login.html`: one "Sign in" link to `GET /auth/login`, the start of the OIDC login
/// (security.md OIDC login; FR-IDN-001).
#[derive(Debug, Default, Template)]
#[template(path = "login.html")]
pub struct Login;

crate::render_size!(
    Layout<'_>,
    NavProject<'_>,
    ErrorPage<'_>,
    ErrorFragment<'_>,
    Login
);
