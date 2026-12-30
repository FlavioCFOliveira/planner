//! The project switcher's route table and the remembered-project cookie (web-api.md Project
//! switcher targets; security.md SE8, Remembered-project cookie; architecture.md A19;
//! FR-PRJ-013…022, UC-PRJ-001).
//!
//! Every route that answers with a full page is a row of [`PAGE_ROUTES`], keyed by its route
//! template, the axum [`MatchedPath`]:
//!
//! | Page route | Kind (FR-PRJ-013) | Target in project `q` |
//! |------------|-------------------|-----------------------|
//! | `/projects/{p}` | project page (Overview) | `/projects/{q}` |
//! | `/projects/{p}/members` | project page | `/projects/{q}/members` |
//! | `/projects/{p}/workitems` | project page | `/projects/{q}/workitems` |
//! | `/projects/{p}/workitems/{id}` | item page | `/projects/{q}/workitems` |
//! | `/projects/{p}/tags` | project page | `/projects/{q}/tags` |
//! | `/projects/{p}/sprints` | project page | `/projects/{q}/sprints` |
//! | `/projects/{p}/sprints/{id}` | item page | `/projects/{q}/sprints` |
//! | `/projects/{p}/releases` | project page | `/projects/{q}/releases` |
//! | `/projects/{p}/releases/{id}` | item page | `/projects/{q}/releases` |
//! | `/projects/{p}/boards` | project page | `/projects/{q}/boards` |
//! | `/projects/{p}/boards/{id}` | item page | `/projects/{q}/boards` |
//! | `/projects/{p}/gantt` | project page | `/projects/{q}/gantt` |
//! | `/projects/{p}/audit` | project page | `/projects/{q}/audit` |
//! | `/`, `/projects`, `/profile`, `/tokens`, `/admin/projects`, `/admin/projects/{p}`, `/admin/users`, `/admin/users/{id}`, `/admin/audit` | outside any project | `/projects/{q}` |
//!
//! A request is a full-page request when it is a `GET` of a row's route: the handlers always
//! answer it with the page (web-api.md WEBSITE routes, Pages). For a full-page
//! request, [`super::extract::Web`] asks `IProjectService::project_switcher` once, with the
//! page's project on a project page and the raw remembered-project cookie elsewhere, and
//! [`remember_project`] writes the cookie on a 200 project page. No target carries a query
//! string (FR-PRJ-020); every target is a level-R `GET` page without role, which every project
//! of the project list grants, so FR-PRJ-021's fallback is reached by no target today.

use std::sync::{Arc, OnceLock};

use axum::extract::{MatchedPath, Request};
use axum::http::{HeaderValue, Method, StatusCode, Uri, header};
use axum::middleware::Next;
use axum::response::Response;
use planner_domain::values::ProjectName;

use crate::http::p8_cookies;

/// One row of the route table: a route that answers with a full page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageRoute {
    /// The route template, as the router declares it ([`MatchedPath`]).
    pub route: &'static str,
    /// True for a project page, a route under `/projects/{p}` (FR-PRJ-013).
    pub project_page: bool,
    /// The path of the target page after `/projects/{q}`: the same page, the section's list
    /// page for an item page, the Overview (`""`) for a page outside any project (FR-PRJ-019).
    pub target: &'static str,
}

/// A project page whose target is `target` (FR-PRJ-019 rules 1 and 2).
const fn project(route: &'static str, target: &'static str) -> PageRoute {
    PageRoute {
        route,
        project_page: true,
        target,
    }
}

/// A page outside any project, whose target is the Overview (FR-PRJ-019 rule 3).
const fn outside(route: &'static str) -> PageRoute {
    PageRoute {
        route,
        project_page: false,
        target: "",
    }
}

/// Every route that answers with a full page (web-api.md Project switcher targets).
pub const PAGE_ROUTES: [PageRoute; 22] = [
    project("/projects/{p}", ""),
    project("/projects/{p}/members", "/members"),
    project("/projects/{p}/workitems", "/workitems"),
    project("/projects/{p}/workitems/{id}", "/workitems"),
    project("/projects/{p}/tags", "/tags"),
    project("/projects/{p}/sprints", "/sprints"),
    project("/projects/{p}/sprints/{id}", "/sprints"),
    project("/projects/{p}/releases", "/releases"),
    project("/projects/{p}/releases/{id}", "/releases"),
    project("/projects/{p}/boards", "/boards"),
    project("/projects/{p}/boards/{id}", "/boards"),
    project("/projects/{p}/gantt", "/gantt"),
    project("/projects/{p}/audit", "/audit"),
    outside("/"),
    outside("/projects"),
    outside("/profile"),
    outside("/tokens"),
    outside("/admin/projects"),
    // An administration page, though of one project (FR-PRJ-013, FR-PRJ-036).
    outside("/admin/projects/{p}"),
    outside("/admin/users"),
    outside("/admin/users/{id}"),
    outside("/admin/audit"),
];

/// The row of `route`, when it answers with a full page.
#[must_use]
pub fn page_route(route: &str) -> Option<PageRoute> {
    PAGE_ROUTES.iter().find(|row| row.route == route).copied()
}

impl PageRoute {
    /// The target page of this route in project `q` (web-api.md Project switcher targets): a
    /// path without query string; a project name needs no percent-encoding (FR-PRJ-005).
    #[must_use]
    pub fn target_in(&self, q: &str) -> String {
        format!("/projects/{q}{}", self.target)
    }
}

/// The row of a full-page request: a `GET` of a route of [`PAGE_ROUTES`] (`route`, the
/// request's [`MatchedPath`]), each always answered with the page (web-api.md WEBSITE routes,
/// Pages).
#[must_use]
pub fn full_page(method: &Method, route: Option<&str>) -> Option<PageRoute> {
    if method == Method::GET {
        page_route(route?)
    } else {
        None
    }
}

/// The `{p}` segment of a project page's path, `/projects/{p}…`, as the request carries it.
#[must_use]
pub fn page_project(uri: &Uri) -> Option<&str> {
    uri.path()
        .strip_prefix("/projects/")
        .and_then(|rest| rest.split('/').next())
        .filter(|segment| !segment.is_empty())
}

/// The project that a project page shows, `ProjectContext::name` as the business layer gave it to
/// the handler ([`super::extract::Web::project`]).
#[derive(Debug, Clone, Default)]
pub struct ShownProject(Arc<OnceLock<ProjectName>>);

impl ShownProject {
    /// Records `name`; a page shows one project, so the first one stays.
    pub fn set(&self, name: &ProjectName) {
        self.0.get_or_init(|| name.clone());
    }
}

/// P8: writes the remembered-project cookie on every 200 full-page response of a project page,
/// with the page's project (security.md, Remembered-project cookie, Written). A 200 render
/// proves the user may open the page (FR-PRJ-015). Fragments, error responses and pages
/// outside any project write none; the write renews `Max-Age` each time (FR-PRJ-014).
pub async fn remember_project(mut request: Request, next: Next) -> Response {
    let route = request.extensions().get::<MatchedPath>();
    let shown = full_page(request.method(), route.map(MatchedPath::as_str))
        .filter(|row| row.project_page)
        .map(|_| ShownProject::default());
    if let Some(shown) = &shown {
        request.extensions_mut().insert(shown.clone());
    }
    let mut response = next.run(request).await;
    if let Some(name) = shown.as_ref().and_then(|shown| shown.0.get())
        && response.status() == StatusCode::OK
        && let Ok(value) =
            HeaderValue::from_str(&p8_cookies::remember_project(name.as_str()).to_string())
    {
        response.headers_mut().append(header::SET_COOKIE, value);
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_row_maps_as_web_api_md_lists() {
        let cases = [
            ("/projects/{p}", "/projects/beta"),
            ("/projects/{p}/members", "/projects/beta/members"),
            ("/projects/{p}/workitems", "/projects/beta/workitems"),
            ("/projects/{p}/workitems/{id}", "/projects/beta/workitems"),
            ("/projects/{p}/tags", "/projects/beta/tags"),
            ("/projects/{p}/sprints", "/projects/beta/sprints"),
            ("/projects/{p}/sprints/{id}", "/projects/beta/sprints"),
            ("/projects/{p}/releases", "/projects/beta/releases"),
            ("/projects/{p}/releases/{id}", "/projects/beta/releases"),
            ("/projects/{p}/boards", "/projects/beta/boards"),
            ("/projects/{p}/boards/{id}", "/projects/beta/boards"),
            ("/projects/{p}/gantt", "/projects/beta/gantt"),
            ("/projects/{p}/audit", "/projects/beta/audit"),
            ("/", "/projects/beta"),
            ("/projects", "/projects/beta"),
            ("/profile", "/projects/beta"),
            ("/tokens", "/projects/beta"),
            ("/admin/projects", "/projects/beta"),
            ("/admin/projects/{p}", "/projects/beta"),
            ("/admin/users", "/projects/beta"),
            ("/admin/users/{id}", "/projects/beta"),
            ("/admin/audit", "/projects/beta"),
        ];
        assert_eq!(cases.len(), PAGE_ROUTES.len());
        for (route, target) in cases {
            let row = page_route(route).unwrap_or_else(|| panic!("{route} missing"));
            assert_eq!(row.target_in("beta"), target, "{route}");
            assert_eq!(
                row.project_page,
                route.starts_with("/projects/{p}"),
                "{route}"
            );
            assert!(!row.target_in("beta").contains('?'), "{route}");
        }
        assert_eq!(page_route("/projects/{p}/workitems/new"), None);
    }

    #[test]
    fn page_project_reads_the_path_segment() {
        let uri = |s: &str| s.parse::<Uri>().unwrap();
        assert_eq!(page_project(&uri("/projects/alpha")), Some("alpha"));
        assert_eq!(
            page_project(&uri("/projects/alpha/workitems/4?x=1")),
            Some("alpha")
        );
        assert_eq!(page_project(&uri("/projects")), None);
        assert_eq!(page_project(&uri("/projects/")), None);
        assert_eq!(page_project(&uri("/profile")), None);
        assert_eq!(page_project(&uri("/admin/projects/alpha")), None);
    }

    #[test]
    fn a_full_page_is_a_get_of_a_page_route() {
        let route = Some("/projects/{p}/workitems");
        assert!(full_page(&Method::GET, route).is_some());
        assert!(full_page(&Method::POST, route).is_none());
        assert!(full_page(&Method::GET, Some("/projects/{p}/workitems/new")).is_none());
        assert!(full_page(&Method::GET, None).is_none());
    }
}
