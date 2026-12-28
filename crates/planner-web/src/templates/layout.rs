//! The base layout, the project navigation, the error page and fragment, and the login page.
//!
//! Every page extends `layout.html` and therefore has a `caller: &PageCaller` field: the
//! session's `CallerContext` (to which [`PageCaller`] dereferences) and the project switcher of
//! the page ([`SwitcherView`], architecture.md A19); every project page also has a
//! `project: &ProjectContext` field, which `nav_project.html` reads.
//! The structs borrow the business outputs as the services return them (LA28). The error
//! templates take primitives only, so they do not depend on `BusinessError`: one struct serves
//! every status of web-api.md Status mapping and `CSRF_REJECTED`. The error fragment shows the
//! heading and message of the [`messages`](super::messages) catalogue (never the problem's
//! `detail`), the refused fields of a `VALIDATION_FAILED` refusal or the one entry of a
//! field-bound refusal, and the request id; `status`, `code` and `requirement` are carried in
//! `data-` attributes only (architecture.md Error display, Error messages, A18).

use std::ops::Deref;

use askama::Template;
use planner_business_contracts::dto::{CallerContext, ProjectContext, ProjectSwitcher};

/// The caller of a full page: the session's [`CallerContext`] and the page's project switcher
/// (business-outputs.md, Caller and projects; architecture.md A19).
///
/// Dereferences to the `CallerContext`, so the templates read `caller.csrf_token`,
/// `caller.user` and `caller.is_admin` as before, and a fragment that takes a
/// `&CallerContext` accepts a `&PageCaller`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageCaller {
    /// The session caller, as the Authentication unit returned it.
    pub ctx: CallerContext,
    /// The project switcher of a full page (web-api.md Project switcher targets); `None` for
    /// a request that renders no full page, such as an htmx rows request, in which case the
    /// layout renders no switcher.
    pub switcher: Option<SwitcherView>,
}

impl PageCaller {
    /// The caller without a switcher.
    #[must_use]
    pub const fn new(ctx: CallerContext) -> Self {
        Self {
            ctx,
            switcher: None,
        }
    }
}

impl Deref for PageCaller {
    type Target = CallerContext;

    fn deref(&self) -> &CallerContext {
        &self.ctx
    }
}

/// The project switcher of one page (architecture.md, Project switcher; FR-PRJ-018, FR-PRJ-022;
/// web-api.md Project switcher targets).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwitcherView {
    /// The caller's project list and current project, from
    /// `IProjectService::project_switcher`; on a project page the current project is the
    /// page's project.
    pub list: ProjectSwitcher,
    /// The path of each entry's target after `/projects/{q}` (web-api.md Project switcher
    /// targets): an entry links to `/projects/{q}{target}`, without query string.
    pub target: &'static str,
    /// True on a project page: the entry of the page's project is a non-navigating button
    /// (FR-PRJ-022); on a page outside any project every entry is a link (FR-PRJ-019 rule 3).
    pub project_page: bool,
}

impl SwitcherView {
    /// The toggle's label: the current project (the page's project on a project page), or
    /// "Projects" when the caller has none (FR-PRJ-018).
    #[must_use]
    pub fn label(&self) -> &str {
        self.list
            .current
            .as_ref()
            .map_or("Projects", |name| name.as_str())
    }
}

/// One entry of the error fragment's list: an item of the `errors` of a `VALIDATION_FAILED`
/// refusal (web-api.md Errors), or the one entry of a field-bound refusal (architecture.md
/// Field-bound refusals).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FieldError<'a> {
    /// The refused field.
    pub field: &'a str,
    /// The entry's `code`: the field error's, or the business rule's.
    pub code: &'a str,
    /// The requirement id, when one applies.
    pub requirement: Option<&'a str>,
    /// The text shown.
    pub message: &'a str,
}

impl<'a> FieldError<'a> {
    /// A field error of a `VALIDATION_FAILED` refusal that names no data, with the
    /// [`messages`](super::messages) catalogue entry for `code`, `field` and `requirement` (A18
    /// lookup order).
    #[must_use]
    pub fn new(field: &'a str, code: &'a str, requirement: Option<&'a str>) -> Self {
        Self {
            field,
            code,
            requirement,
            message: super::messages::field_message(code, field, requirement),
        }
    }
}

/// `layout.html`: the document shell of every page (security.md CSRF step 2 and SE7;
/// architecture.md A5).
///
/// Carries the CSRF token in `<meta name="csrf-token">`, in `hx-headers:inherited` on `<body>`
/// and in the logout form; disables htmx's injected indicator CSS; loads the stylesheet and the
/// scripts from their hashed `/static/{name}` URLs; shows the caller (LA32), the links to
/// `/profile` and `/tokens` (FR-IDN-007, FR-AUTH-044), the project switcher before the user
/// block (architecture.md A19, Project switcher: the toggle labelled with the current project
/// or "Projects", one entry per project of the project list, then "All projects" after a
/// divider) and, when `is_admin` is set, the administration links (FR-ACC-007;
/// business-outputs.md Caller and projects); holds the page's one error area,
/// `<div id="errors">`, which refusals are retargeted to (web-api.md WEBSITE routes, Refusals).
/// Rendered alone, its blocks are empty.
#[derive(Debug, Template)]
#[template(path = "layout.html")]
pub struct Layout<'a> {
    /// The session caller and the page's project switcher (business-outputs.md, Caller and
    /// projects; architecture.md A19).
    pub caller: &'a PageCaller,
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
    /// The menu item of the page, marked active (`overview`, `workitems`, `boards`, `gantt`,
    /// `sprints`, `releases`, `tags`, `audit`, `members`); a page that includes the template
    /// declares it with `let section`.
    pub section: &'a str,
}

/// `error.html`: a refusal or failure rendered as a full page (web-api.md Status mapping; LA13):
/// the document shell of `layout.html` with the error fragment in the page's one error area,
/// `<div id="errors">` (web-api.md WEBSITE routes, Refusals).
///
/// The error page has no `CallerContext`: it also answers requests refused before or without a
/// session (P2, P4, P5, a missing session). So it carries none of the layout's session parts
/// (CSRF token, caller, account and administration links), only the brand link home.
#[derive(Debug, Template)]
#[template(path = "error.html")]
pub struct ErrorPage<'a> {
    /// The HTTP status, in `data-status`.
    pub status: u16,
    /// The alert's heading (architecture.md Error messages, Headings).
    pub heading: &'a str,
    /// The alert's message (architecture.md Error messages); the problem's `detail` is not
    /// shown.
    pub message: &'a str,
    /// The refused fields of a `VALIDATION_FAILED` refusal, or the one entry of a field-bound
    /// refusal, in order; empty otherwise (web-api.md Errors; architecture.md Field-bound
    /// refusals).
    pub fields: &'a [FieldError<'a>],
    /// The problem `code` (web-api.md Errors).
    pub code: &'a str,
    /// The requirement id, when one applies (web-api.md Errors).
    pub requirement: Option<&'a str>,
    /// The request id (P7).
    pub request_id: &'a str,
}

impl ErrorPage<'_> {
    /// False: the error page loads no script, so its alert has no close button (A18).
    #[must_use]
    pub const fn dismissible(&self) -> bool {
        false
    }
}

/// `fragments/error.html`: a refusal or failure as the fragment htmx 4 swaps for a 4xx or 5xx
/// response (web-api.md WEBSITE routes, Write responses): Tabler's dismissible danger alert
/// (architecture.md Error display, A18).
#[derive(Debug, Template)]
#[template(path = "fragments/error.html")]
pub struct ErrorFragment<'a> {
    /// The HTTP status, in `data-status`.
    pub status: u16,
    /// The alert's heading (architecture.md Error messages, Headings).
    pub heading: &'a str,
    /// The alert's message (architecture.md Error messages); the problem's `detail` is not
    /// shown.
    pub message: &'a str,
    /// The refused fields of a `VALIDATION_FAILED` refusal, or the one entry of a field-bound
    /// refusal, in order; empty otherwise (web-api.md Errors; architecture.md Field-bound
    /// refusals).
    pub fields: &'a [FieldError<'a>],
    /// The problem `code` (web-api.md Errors).
    pub code: &'a str,
    /// The requirement id, when one applies (web-api.md Errors).
    pub requirement: Option<&'a str>,
    /// The request id (P7).
    pub request_id: &'a str,
}

impl ErrorFragment<'_> {
    /// True: the alert carries Tabler's close button (A18).
    #[must_use]
    pub const fn dismissible(&self) -> bool {
        true
    }
}

/// `login.html`: one "Sign in" link to `GET /auth/login`, the start of the OIDC login
/// (security.md OIDC login; FR-IDN-001). On `GET /oauth/authorize` the link carries `return`
/// = that request's path and query, so the consent page follows the sign-in (FR-AUTH-031).
#[derive(Debug, Default, Template)]
#[template(path = "login.html")]
pub struct Login<'a> {
    /// The `return` value, already percent-encoded for a query string; `None` for none.
    pub return_to: Option<&'a str>,
}

crate::render_size!(
    Layout<'_>,
    NavProject<'_>,
    ErrorPage<'_>,
    ErrorFragment<'_>,
    Login<'_>
);
