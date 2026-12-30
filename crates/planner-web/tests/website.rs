//! WEBSITE route tests (task #125; testing.md, Layer tests: Presentation; LA16).
//!
//! `planner_web::router()` over the `planner-testkit` contract fakes (#175): every WEBSITE
//! route renders from the business outputs and maps refusals, with the transport checks and
//! headers of the specification and no rule of its own (web-api.md W7, WEBSITE routes;
//! security.md WEBSITE sessions, CSRF, Pre-login cookie, Content Security Policy, CLI tokens;
//! layered-architecture.md P2, P4, P5, P8, LA16, LA29).

mod common;
mod harness;
#[path = "parity/routes.rs"]
#[allow(
    dead_code,
    reason = "the routes of the WEB API are read by the parity tests"
)]
mod routes;

use std::time::Duration;

use axum::body::Body;
use axum::http::{Method, StatusCode};
use harness::{
    App, CSRF, ORIGIN, PendingBody, Req, Resp, SESSION, SlowServices, TEXT_HTML, assert_csp,
    assert_no_operation, assert_no_store_absent, cookie_attributes, cookie_value, error, key,
    photo_len_for_total, session_caller,
};
use planner_business_contracts::dto::{
    ActivityShow, AppliedFilter, AppliedToken, ColumnCardsView, FilterField, FilterOp, FilterValue,
    ListOrder, LoginCallbackInput, LoginRedirect, LoginSession, NewTagInput, PageInput,
    PhotoVersion, PlanningItems, PlanningTarget, ProjectSwitcher, ResultPage, SpecialValue,
    TagPatch, UserInput, WorkItemState,
};
use planner_business_contracts::error::{BusinessError, Code, ErrorKind, FieldCode, FieldError};
use planner_business_contracts::services::registry::IServices;
use planner_domain::ids::{ReleaseId, SprintId};
use planner_domain::values::ProjectName;
use planner_testkit::services::FakeServices;
use planner_web::http::p2_rate_limit::RateLimitConfig;

/// The challenge of an unauthenticated WEBSITE request (security.md, WEBSITE sessions).
const SESSION_CHALLENGE: &str = r#"Session realm="planner""#;

/// The rate limits with the general (`ip`) or login bucket at burst 1.
fn burst_one(login: bool) -> RateLimitConfig {
    let one = std::num::NonZeroU32::MIN;
    let mut config = RateLimitConfig::default();
    if login {
        config.login_per_min = one;
        config.login_burst = one;
    } else {
        config.ip_rps = one;
        config.ip_burst = one;
    }
    config
}

/// Asserts a rendered HTML response with `status`, the SE7 header and no `no-store`.
fn assert_html(response: &Resp, status: StatusCode, what: &str) {
    assert_eq!(response.status, status, "{what}: {}", response.text());
    assert_eq!(response.header("content-type"), Some(TEXT_HTML), "{what}");
    assert_csp(response, what);
    assert_no_store_absent(response, what);
}

// ---------------------------------------------------------------------------------------------
// GET routes (W7)
// ---------------------------------------------------------------------------------------------

/// Page or fragment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shape {
    Page,
    Fragment,
}

/// Every W7 `GET` route: path, shape, a key text of its rendered fixture, paged (it shows a
/// pagination block).
const GET_ROUTES: &[(&str, Shape, &str, bool)] = &[
    ("/projects", Shape::Page, "website", true),
    ("/projects/demo", Shape::Page, "The planner project.", false),
    (
        "/projects/demo/edit",
        Shape::Fragment,
        "id=\"project-desc\"",
        false,
    ),
    (
        "/projects/demo/members",
        Shape::Page,
        "id=\"member-rows\"",
        true,
    ),
    (
        "/projects/demo/members/new",
        Shape::Fragment,
        "id=\"member-search\"",
        false,
    ),
    (
        "/projects/demo/members/3/edit",
        Shape::Fragment,
        "id=\"member-role\"",
        false,
    ),
    (
        "/projects/demo/user-search?q=ri",
        Shape::Fragment,
        "Rita Lopes",
        false,
    ),
    (
        "/projects/demo/workitems",
        Shape::Page,
        "id=\"wi-rows\"",
        true,
    ),
    (
        "/projects/demo/workitems/new",
        Shape::Fragment,
        "id=\"wi-title\"",
        false,
    ),
    (
        "/projects/demo/workitems/bulk",
        Shape::Fragment,
        "id=\"wi-bulk-state\"",
        false,
    ),
    (
        "/projects/demo/workitems/bulk/fields?kind=task",
        Shape::Fragment,
        "data-parents=\"userstory defect refactoring spike\"",
        false,
    ),
    (
        "/projects/demo/workitems/bulk/parents?kind=task&q=sign",
        Shape::Fragment,
        "data-bulk-parent=\"10\"",
        false,
    ),
    (
        "/projects/demo/workitems/10",
        Shape::Page,
        "id=\"wi-page\"",
        false,
    ),
    (
        "/projects/demo/workitems/10/links/new",
        Shape::Fragment,
        "id=\"links-search\"",
        false,
    ),
    (
        "/projects/demo/workitems/10/links/search?role=blocked_by&q=sign",
        Shape::Fragment,
        "form=\"links-form\"",
        false,
    ),
    (
        "/projects/demo/workitems/10/comments",
        Shape::Fragment,
        "Use the authorization code flow.",
        false,
    ),
    (
        "/projects/demo/workitems/10/comments/new",
        Shape::Fragment,
        "id=\"comment-text\"",
        false,
    ),
    (
        "/projects/demo/comments/1",
        Shape::Fragment,
        "Use the authorization code flow.",
        false,
    ),
    (
        "/projects/demo/comments/1/edit",
        Shape::Fragment,
        "Use the authorization code flow.",
        false,
    ),
    ("/projects/demo/tags", Shape::Page, "id=\"tag-rows\"", true),
    (
        "/projects/demo/tags/new",
        Shape::Fragment,
        "id=\"tag-dialog\"",
        false,
    ),
    ("/projects/demo/tags/2", Shape::Fragment, "priority", false),
    (
        "/projects/demo/tags/2/edit",
        Shape::Fragment,
        "id=\"tag-name\"",
        false,
    ),
    (
        "/projects/demo/sprints",
        Shape::Page,
        "id=\"sprint-rows\"",
        true,
    ),
    (
        "/projects/demo/sprints/new",
        Shape::Fragment,
        "id=\"sprint-dialog\"",
        false,
    ),
    ("/projects/demo/sprints/3", Shape::Page, "Sprint 3", false),
    (
        "/projects/demo/sprints/3/edit",
        Shape::Fragment,
        "id=\"sprint-name\"",
        false,
    ),
    (
        "/projects/demo/releases",
        Shape::Page,
        "id=\"release-rows\"",
        true,
    ),
    (
        "/projects/demo/releases/new",
        Shape::Fragment,
        "id=\"release-dialog\"",
        false,
    ),
    ("/projects/demo/releases/1", Shape::Page, "1.0.0", false),
    (
        "/projects/demo/releases/1/edit",
        Shape::Fragment,
        "id=\"release-name\"",
        false,
    ),
    (
        "/projects/demo/boards",
        Shape::Page,
        "id=\"board-rows\"",
        true,
    ),
    (
        "/projects/demo/boards/new",
        Shape::Fragment,
        "id=\"board-new-name\"",
        false,
    ),
    ("/projects/demo/boards/1", Shape::Page, "Delivery", false),
    (
        "/projects/demo/boards/1/edit",
        Shape::Fragment,
        "Delivery",
        false,
    ),
    (
        "/projects/demo/boards/1/columns/1/cards",
        Shape::Fragment,
        "Sign-in with the identity provider",
        false,
    ),
    // rmp #223: the switcher search, `Create list`, create from a column, the drawer panel and
    // the filter bar suggestions (FR-KBN-042, FR-KBN-044, FR-KBN-048, FR-KBN-054, FR-VIEW-047).
    (
        "/projects/demo/boards/switcher?current=1&q=de",
        Shape::Fragment,
        "data-board-group",
        false,
    ),
    (
        "/projects/demo/boards/1/columns/new",
        Shape::Fragment,
        "Create list",
        false,
    ),
    (
        "/projects/demo/boards/1/columns/2/new",
        Shape::Fragment,
        "New Work Item in <span class=\"badge badge-pill planner-tag\"",
        false,
    ),
    (
        "/projects/demo/workitems/10/panel",
        Shape::Fragment,
        "Sign-in with the identity provider",
        false,
    ),
    (
        "/projects/demo/workitems/10/panel/main",
        Shape::Fragment,
        "id=\"wi-panel-name\"",
        false,
    ),
    (
        "/projects/demo/workitems/10/panel/planend?edit=1",
        Shape::Fragment,
        "id=\"wi-panel-planend-value\"",
        false,
    ),
    (
        "/projects/demo/filter-values?view=board",
        Shape::Fragment,
        "dropdown-header",
        false,
    ),
    (
        "/projects/demo/tag-search?q=bug",
        Shape::Fragment,
        "data-tag-id=\"1\"",
        false,
    ),
    (
        "/projects/demo/gantt",
        Shape::Page,
        "Sign-in with the identity provider",
        false,
    ),
    ("/projects/demo/audit", Shape::Page, "Ana Silva", true),
    ("/users/3", Shape::Fragment, "Rui Costa", false),
    ("/profile", Shape::Page, "ana@example.com", false),
    (
        "/profile/edit",
        Shape::Fragment,
        "id=\"profile-email\"",
        false,
    ),
    ("/tokens", Shape::Page, "id=\"token-rows\"", true),
    (
        "/admin/projects",
        Shape::Page,
        "id=\"admin-project-rows\"",
        true,
    ),
    (
        "/admin/projects/demo",
        Shape::Page,
        "id=\"member-rows\"",
        true,
    ),
    // A project may have the name `new` (FR-PRJ-036).
    (
        "/admin/projects/new",
        Shape::Page,
        "id=\"member-rows\"",
        true,
    ),
    (
        "/admin/new-project",
        Shape::Fragment,
        "id=\"project-add-name\"",
        false,
    ),
    (
        "/admin/user-search?q=ri",
        Shape::Fragment,
        "Rita Lopes",
        false,
    ),
    ("/admin/users", Shape::Page, "Admin", true),
    ("/admin/users/3", Shape::Page, "ana@example.com", false),
    (
        "/admin/users/3/edit",
        Shape::Fragment,
        "id=\"profile-email\"",
        false,
    ),
    ("/admin/audit", Shape::Page, "Ana Silva", true),
];

/// The pagination blocks of a response.
fn block_count(html: &str) -> usize {
    html.matches("<ul class=\"pagination flex-wrap justify-content-end\">")
        .count()
}

/// The blocks of the page `path`: two on the item page, one on every other paged page.
fn expected_blocks(path: &str, paged: bool) -> usize {
    if path == "/projects/demo/workitems/10" {
        2
    } else {
        usize::from(paged)
    }
}

#[tokio::test]
async fn every_get_route_renders_for_a_session() {
    for &(path, shape, key_text, paged) in GET_ROUTES {
        let app = App::scripted();
        let response = app.send(Req::get(path).session()).await;
        assert_html(&response, StatusCode::OK, path);
        assert_eq!(response.is_page(), shape == Shape::Page, "{path}");
        assert!(
            response.text().contains(key_text),
            "{path}: `{key_text}` missing from {}",
            response.text()
        );
        assert!(
            shape == Shape::Fragment
                || block_count(response.text()) == expected_blocks(path, paged),
            "{path}: {} pagination blocks",
            block_count(response.text())
        );
        // A list page is always a full page, so no response varies with `HX-Request`.
        let vary = response.headers_all("vary");
        assert!(
            !vary.iter().any(|v| v.contains("HX-Request")),
            "{path}: Vary {vary:?}"
        );
        // The session cookie reaches the Authentication unit as sent.
        assert_eq!(
            app.services.authentication().authenticate_session.calls(),
            vec![(Some(SESSION.to_owned()),)],
            "{path}"
        );
    }
}

#[tokio::test]
async fn the_user_photo_is_webp_or_a_bare_404() {
    let app = App::scripted();
    let response = app.send(Req::get("/users/3/photo").session()).await;
    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.header("content-type"), Some("image/webp"));
    assert_eq!(&response.body[..], b"RIFF....WEBP");
    assert_csp(&response, "photo");
    // FR-IDN-034: this address stays the same when the photo changes.
    assert_eq!(
        response.header("cache-control"),
        Some("private, no-cache"),
        "without its version"
    );
    // With a version, whichever: the current photo, which the browser keeps.
    for version in ["9f86d081884c7d65", "0000000000000000"] {
        let uri = format!("/users/3/photo?v={version}");
        let response = app.send(Req::get(&uri).session()).await;
        assert_eq!(response.status, StatusCode::OK, "{uri}");
        assert_eq!(&response.body[..], b"RIFF....WEBP", "{uri}");
        assert_eq!(
            response.header("cache-control"),
            Some("private, max-age=31536000, immutable"),
            "{uri}"
        );
    }
    let calls = app.services.identity().user_photo.calls().len();
    for query in ["w=1", "v=1&w=1", "v=1&v=1"] {
        let uri = format!("/users/3/photo?{query}");
        let response = app.send(Req::get(&uri).session()).await;
        assert_html(&response, StatusCode::BAD_REQUEST, &uri);
        assert!(response.text().contains("INVALID_REQUEST"), "{uri}");
    }
    assert_eq!(app.services.identity().user_photo.calls().len(), calls);

    // FR-IDN-032: IDN_NO_PHOTO is an empty 404 on the WEBSITE route, never the error page.
    for uri in ["/users/3/photo", "/users/3/photo?v=9f86d081884c7d65"] {
        app.services.identity().user_photo.push_err(
            BusinessError::new(
                ErrorKind::NotFound,
                Code::IdnNoPhoto,
                "The user has no photo.",
            )
            .with_requirement("FR-IDN-032"),
        );
        let response = app.send(Req::get(uri).session()).await;
        assert_eq!(response.status, StatusCode::NOT_FOUND, "{uri}");
        assert!(response.body.is_empty(), "{:?}", response.body);
        assert_csp(&response, "photo 404");
        assert_eq!(response.header("cache-control"), Some("no-store"), "{uri}");
    }
}

/// FR-IDN-034: the answer to each of the four writes of a photo replaces the avatar of the header out
/// of band when the profile is that of the session user, in the version that the write gave, not in
/// the one that the request arrived with; and never for another user.
#[tokio::test]
async fn fr_idn_034_a_photo_write_updates_the_header_of_its_own_user_only() {
    let world = common::World::new(common::Variant::Typical);
    let me = world.caller.user.id.get();
    let other = me + 1;
    let before = common::photo_version();
    let after = "0123456789abcdef";
    assert_eq!(world.caller.photo.as_ref(), Some(&before));
    for (path, user) in [
        ("/profile/photo".to_owned(), me),
        (format!("/admin/users/{me}/photo"), me),
        (format!("/admin/users/{other}/photo"), other),
    ] {
        for method in [Method::PUT, Method::DELETE] {
            let what = format!("{method} {path}");
            let put = method == Method::PUT;
            let mut profile = common::profile(user, Some("Ana"), None, None, false);
            profile.photo = put.then(|| PhotoVersion::new(after.to_owned()));
            let app = App::scripted();
            let identity = app.services.identity();
            match (path.starts_with("/profile"), put) {
                (true, true) => identity.set_own_photo.push_ok(profile),
                (true, false) => identity.remove_own_photo.push_ok(profile),
                (false, true) => identity.set_user_photo.push_ok(profile),
                (false, false) => identity.remove_user_photo.push_ok(profile),
            }
            let request = Req::new(method, &path)
                .web_write()
                .header("x-csrf-token", CSRF);
            let request = if put {
                request.photo(b"x", None)
            } else {
                request
            };
            let response = app.send(request).await;
            assert_html(&response, StatusCode::OK, &what);
            let text = response.text();
            assert!(text.contains(r#"class="card mb-3 photo""#), "{what}");
            assert!(!text.contains(before.as_str()), "{what}: {text}");
            let image = format!(r#"style="background-image: url(/users/{user}/photo?v={after})""#);
            let avatar = format!(
                r#"<span class="avatar avatar-sm" id="header-avatar" hx-swap-oob="outerHTML" data-photo="/users/{user}/photo?v=""#
            );
            let own = user == me;
            assert_eq!(text.contains("header-avatar"), own, "{what}: {text}");
            assert_eq!(text.contains("hx-swap-oob"), own, "{what}: {text}");
            assert_eq!(
                text.matches(&image).count(),
                usize::from(put) + usize::from(put && own),
                "{what}: {text}"
            );
            if own {
                let icon = r#"<span class="icon ti ti-user" aria-hidden="true""#;
                let rest = if put {
                    format!(r#" data-version="{after}" {image}>{icon} hidden></span></span>"#)
                } else {
                    format!(r#" data-version="">{icon}></span></span>"#)
                };
                assert!(text.contains(&format!("{avatar}{rest}")), "{what}: {text}");
            }
        }
    }
}

#[tokio::test]
async fn a_flag_set_false_hides_its_control() {
    // LA29: ProjectContext.can_manage_settings drives the description's edit control.
    for can_manage in [true, false] {
        let app = App::scripted();
        let world = common::World::new(common::Variant::Typical);
        let mut project = world.project.clone();
        project.can_manage_settings = can_manage;
        app.services.projects().project_context.push_ok(project);
        let response = app.send(Req::get("/projects/demo").session()).await;
        assert_eq!(response.status, StatusCode::OK);
        assert_eq!(
            response.text().contains("hx-get=\"/projects/demo/edit\""),
            can_manage,
            "can_manage_settings = {can_manage}"
        );
    }
    // WorkItemDetail.can_close drives the close control.
    for can_close in [true, false] {
        let app = App::scripted();
        let mut page = common::World::new(common::Variant::Typical).page;
        page.panel.detail.can_close = can_close;
        app.services.work_items().work_item_page.push_ok(page);
        let response = app
            .send(Req::get("/projects/demo/workitems/10").session())
            .await;
        assert_eq!(response.status, StatusCode::OK);
        assert_eq!(
            response
                .text()
                .contains("/projects/demo/workitems/10/close"),
            can_close,
            "can_close = {can_close}"
        );
    }
}

// ---------------------------------------------------------------------------------------------
// List pages (web-api.md List pages; FR-PLT-027…032; testing.md Pagination tests)
// ---------------------------------------------------------------------------------------------

/// The list pages with a `page` parameter: path, the parameters every page link carries.
const LIST_PAGES: [(&str, &str); 13] = [
    ("/projects", ""),
    ("/projects/demo/workitems", ""),
    ("/projects/demo/tags", ""),
    ("/projects/demo/sprints", ""),
    ("/projects/demo/releases", ""),
    ("/projects/demo/members", ""),
    ("/projects/demo/boards", "all=1"),
    ("/projects/demo/audit", ""),
    ("/admin/audit", ""),
    ("/tokens", ""),
    ("/admin/users", ""),
    ("/admin/projects", ""),
    ("/admin/projects/demo", ""),
];

/// The order `desc`, as the business layer gives it back with a page asked for in it.
fn desc_when(asked: bool) -> Option<ListOrder> {
    asked.then_some(ListOrder::Desc)
}

/// Scripts the list of `path` to answer once with `total` records in all, in the order `order`.
fn list_of(app: &App, path: &str, total: u32, order: Option<ListOrder>) {
    let w = common::World::new(common::Variant::Typical);
    let s = &app.services;
    macro_rules! answer {
        ($method:expr, $page:expr) => {{
            let mut page = $page;
            page.total = total;
            page.order = order;
            $method.push_ok(page);
        }};
        ($method:expr, list $list:expr) => {{
            let mut list = $list;
            list.page.total = total;
            list.page.order = order;
            $method.push_ok(list);
        }};
    }
    match path {
        "/projects/demo/workitems" => s.work_items().list_work_item_rows.push_ok(
            planner_business_contracts::dto::WorkItemRowsView {
                page: ResultPage {
                    order,
                    ..common::paged(w.wi_rows.page.items, total, 1)
                },
                filter: planner_business_contracts::dto::AppliedFilter::default(),
                open: total,
                closed: 0,
                all: total,
                empty: None,
            },
        ),
        "/projects/demo/tags" => answer!(s.tags().list_tags, list w.tags),
        "/projects/demo/sprints" => answer!(s.sprints().list_sprints, list w.sprints),
        "/projects/demo/releases" => answer!(s.releases().list_releases, list w.releases),
        "/projects/demo/members" | "/admin/projects/demo" => {
            answer!(s.access().list_members, list w.members);
        }
        "/projects/demo/boards" => answer!(s.boards().list_boards, list w.boards),
        "/projects/demo/audit" => answer!(s.audit().project_audit, list w.project_audit),
        "/admin/audit" => answer!(s.audit().platform_audit, list w.platform_audit),
        "/tokens" => answer!(s.authentication().list_tokens, w.tokens),
        "/admin/users" => answer!(s.identity().list_users, list w.admin_users),
        "/admin/projects" => {
            answer!(s.projects().administered_projects, list w.administered);
        }
        "/projects" => answer!(s.projects().list_projects, list w.projects),
        other => panic!("{other} is not a list page"),
    }
}

/// The page parameters the business layer got for the one read of the list of `path`.
fn list_input(app: &App, path: &str) -> PageInput {
    let s = &app.services;
    match path {
        "/projects/demo/workitems" => s.work_items().list_work_item_rows.calls()[0].2.page.clone(),
        "/projects/demo/tags" => s.tags().list_tags.calls()[0].2.page.clone(),
        "/projects/demo/sprints" => s.sprints().list_sprints.calls()[0].2.page.clone(),
        "/projects/demo/releases" => s.releases().list_releases.calls()[0].2.page.clone(),
        "/projects/demo/members" | "/admin/projects/demo" => {
            s.access().list_members.calls()[0].2.page.clone()
        }
        "/projects/demo/boards" => s.boards().list_boards.calls()[0].2.page.clone(),
        "/projects/demo/audit" => s.audit().project_audit.calls()[0].2.page.clone(),
        "/admin/audit" => s.audit().platform_audit.calls()[0].1.page.clone(),
        "/tokens" => s.authentication().list_tokens.calls()[0].1.clone(),
        "/admin/users" => s.identity().list_users.calls()[0].1.page.clone(),
        "/admin/projects" => s.projects().administered_projects.calls()[0].1.page.clone(),
        "/projects" => s.projects().list_projects.calls()[0].1.page.clone(),
        other => panic!("{other} is not a list page"),
    }
}

/// `path` with the non-empty `parts` as its query string.
fn with_query(path: &str, parts: &[&str]) -> String {
    let query: Vec<&str> = parts.iter().copied().filter(|p| !p.is_empty()).collect();
    if query.is_empty() {
        path.to_owned()
    } else {
        format!("{path}?{}", query.join("&"))
    }
}

/// `address` as an attribute value of a rendered page.
fn attribute(name: &str, address: &str) -> String {
    format!("{name}=\"{}\"", address.replace('&', "&#38;"))
}

/// FR-PLT-030: page 2 of every list is asked for by its number, in the order of the
/// address, and its links keep the parameters of the list, page 1 carrying no `page`; an htmx
/// request gets the same full page, but from an audit log, which it asks for the address to open
/// (FR-AUD-031).
#[tokio::test]
async fn fr_plt_030_page_2_of_every_list() {
    for (path, kept) in LIST_PAGES {
        for (order, htmx) in [("", false), ("order=desc", false), ("order=desc", true)] {
            if htmx && path.ends_with("/audit") {
                continue;
            }
            let app = App::scripted();
            list_of(&app, path, 120, desc_when(!order.is_empty()));
            let uri = with_query(path, &[kept, order, "page=2"]);
            let mut request = Req::get(&uri).session();
            if htmx {
                request = request.htmx();
            }
            let response = app.send(request).await;
            assert_html(&response, StatusCode::OK, &uri);
            assert!(response.is_page(), "{uri}");
            assert_eq!(
                list_input(&app, path),
                PageInput {
                    limit: None,
                    offset: None,
                    page: Some(2),
                    order: (!order.is_empty()).then(|| "desc".to_owned()),
                },
                "{uri}"
            );
            let text = response.text();
            assert!(text.contains(">120 records, 3 pages</p>"), "{uri}");
            for (label, page) in [
                ("Previous page", ""),
                ("Page 1", ""),
                ("Page 2", "page=2"),
                ("Page 3", "page=3"),
                ("Next page", "page=3"),
            ] {
                let link = format!(
                    "{} aria-label=\"{label}\"",
                    attribute("href", &with_query(path, &[kept, order, page]))
                );
                assert!(text.contains(&link), "{uri}: {link}: {text}");
            }
        }
    }
}

/// FR-PLT-024, FR-PLT-039, FR-PLT-040 (web-api.md List pages, Size in addresses): every list takes a
/// `limit` and passes it on as given; its links carry the one that the business layer applied, beside
/// what they kept already, and the link of a size opens the first page with it; a page beyond the last
/// for that size is answered with the last one, at the same size.
#[tokio::test]
async fn fr_plt_040_every_list_keeps_the_page_size_of_its_address() {
    for (path, kept) in LIST_PAGES {
        for order in ["", "order=desc"] {
            let app = App::scripted();
            list_of(&app, path, 120, desc_when(!order.is_empty()));
            let uri = with_query(path, &[kept, order, "limit=50", "page=2"]);
            let response = app.send(Req::get(&uri).session()).await;
            assert_html(&response, StatusCode::OK, &uri);
            let input = list_input(&app, path);
            assert_eq!(input.limit.as_deref(), Some("50"), "{uri}");
            assert_eq!(page_read(&input), 2, "{uri}");
            let text = response.text();
            for (label, page) in [
                ("Page 1", ""),
                ("Page 2", "page=2"),
                ("Next page", "page=3"),
            ] {
                let address = with_query(path, &[kept, order, "limit=50", page]);
                let link = format!("{} aria-label=\"{label}\"", attribute("href", &address));
                assert!(text.contains(&link), "{uri}: {link}: {text}");
            }
            for size in ["limit=50", "limit=100", "limit=500", "limit=1000"] {
                let address = with_query(path, &[kept, order, size]);
                let link = format!("data-page-size {}", attribute("href", &address));
                assert!(text.contains(&link), "{uri}: {link}: {text}");
            }
        }
        // As given to the business layer, as applied in the addresses.
        let app = App::scripted();
        list_of(&app, path, 120, None);
        let uri = with_query(path, &[kept, "limit=050", "page=9"]);
        let response = app.send(Req::get(&uri).session()).await;
        assert_eq!(response.status, StatusCode::SEE_OTHER, "{uri}");
        assert_eq!(
            list_input(&app, path).limit.as_deref(),
            Some("050"),
            "{uri}"
        );
        assert_eq!(
            response.header("location"),
            Some(with_query(path, &[kept, "limit=50", "page=3"]).as_str()),
            "{uri}"
        );
    }
}

/// FR-PLT-040: the page sizes of the children and of the activity are asked for, kept and corrected on
/// their own.
#[tokio::test]
async fn fr_plt_040_the_item_page_has_two_page_sizes() {
    let item = "/projects/demo/workitems/10";
    let limits = |app: &App| {
        let items = app.services.work_items();
        (
            items.list_work_item_rows.calls()[0].2.page.limit.clone(),
            items.work_item_activity.calls()[0].3.page.limit.clone(),
        )
    };
    let some = |limit: &str| Some(limit.to_owned());
    for (query, want) in [
        ("", (None, None)),
        ("children_limit=50", (some("50"), None)),
        ("activity_limit=1000", (None, some("1000"))),
        (
            "children_limit=1&activity_limit=75",
            (some("1"), some("75")),
        ),
    ] {
        let app = App::scripted();
        let uri = format!("{item}?{query}");
        let response = app.send(Req::get(&uri).session()).await;
        assert_html(&response, StatusCode::OK, &uri);
        assert_eq!(limits(&app), want, "{query}");
    }
    let app = App::scripted();
    item_lists(&app, 120, 51);
    let query =
        "children_limit=50&children_page=9&activity=comments&activity_limit=50&activity_page=9";
    let response = app
        .send(Req::get(&format!("{item}?{query}")).session())
        .await;
    assert_eq!(response.status, StatusCode::SEE_OTHER);
    assert_eq!(
        response.header("location"),
        Some(
            format!(
                "{item}?children_limit=50&children_page=3&activity=comments&activity_limit=50&activity_page=2"
            )
            .as_str()
        )
    );
    // A size that a list refuses is refused by the business layer, and named.
    for name in ["children_limit", "activity_limit"] {
        for value in ["0", "1001", "-1", "abc", "1.5", ""] {
            let app = App::scripted();
            let uri = format!("{item}?{name}={value}");
            let response = app.send(Req::get(&uri).session()).await;
            assert_html(&response, StatusCode::BAD_REQUEST, &uri);
            let text = response.text();
            assert!(text.contains("data-code=\"VALIDATION_FAILED\""), "{uri}");
            assert!(text.contains("data-field=\"limit\""), "{uri}: {text}");
            assert_no_operation(&app.services, &uri);
        }
    }
}

/// The write of a comment at `uri`, sent from the page `current`: the drawer of a board, or an item page.
fn write_comment(method: &Method, uri: &str, current: &str) -> Req {
    let request = Req::new(method.clone(), uri)
        .web_write()
        .header("x-csrf-token", CSRF)
        .header("hx-current-url", &format!("{ORIGIN}{current}"));
    if *method == Method::POST {
        let place = if current.contains("boards") {
            "drawer=1"
        } else {
            "place=page"
        };
        request.form(format!("kind=note&text=T&{place}"))
    } else {
        request
    }
}

/// FR-PLT-040, FR-VIEW-084 (web-api.md List pages, Writes): the answer to a comment written keeps the
/// page size: on the item page both, in the drawer that of the section.
#[tokio::test]
async fn fr_plt_040_a_comment_written_keeps_the_page_size() {
    let item = "/projects/demo/workitems/10";
    let sized = format!("{item}?children_limit=500&children_page=2&activity_limit=50");
    let newest =
        format!("{item}?children_limit=500&children_page=2&activity_order=desc&activity_limit=50");
    let shown = format!("{sized}&activity_page=2");
    for (method, uri, shown, address) in [
        // The new comment is on the last of 3 pages, or on the first when the newest come first.
        (
            Method::POST,
            format!("{item}/comments"),
            shown.clone(),
            format!("{sized}&activity_page=3"),
        ),
        (
            Method::POST,
            format!("{item}/comments"),
            format!("{newest}&activity_page=2"),
            newest,
        ),
        (
            Method::DELETE,
            "/projects/demo/comments/1?place=page".to_owned(),
            shown.clone(),
            shown,
        ),
    ] {
        let app = App::scripted();
        app.services
            .work_items()
            .work_item_activity
            .push_ok(activity_of(120));
        let response = app.send(write_comment(&method, &uri, &shown)).await;
        assert_html(&response, StatusCode::OK, &uri);
        assert_eq!(response.header("hx-replace-url"), Some(address.as_str()));
        let read = &app.services.work_items().work_item_activity.calls()[0].3;
        assert_eq!(read.page.limit.as_deref(), Some("50"), "{uri}");
    }
    let board = "/projects/demo/boards/1";
    for (method, uri) in [
        (Method::POST, format!("{item}/comments?limit=50")),
        (
            Method::DELETE,
            "/projects/demo/comments/1?limit=50&page=3&drawer=1".to_owned(),
        ),
    ] {
        let app = App::scripted();
        let w = common::World::new(common::Variant::Typical);
        for _ in 0..2 {
            let page = common::paged(w.comments.items.clone(), 120, 1);
            let list = common::comment_list(page);
            app.services.comments().list_comments.push_ok(list);
        }
        let response = app.send(write_comment(&method, &uri, board)).await;
        assert_html(&response, StatusCode::OK, &uri);
        let calls = app.services.comments().list_comments.calls();
        assert!(
            calls
                .iter()
                .all(|call| call.3.limit.as_deref() == Some("50")),
            "{uri}"
        );
        let text = response.text();
        assert!(text.contains("aria-label=\"Page 3\" aria-current=\"page\""));
        for (name, address) in [
            ("hx-get", format!("{item}/comments?limit=50&page=2")),
            (
                "hx-delete",
                "/projects/demo/comments/1?limit=50&page=3&drawer=1".to_owned(),
            ),
        ] {
            assert!(
                text.contains(&attribute(name, &address)),
                "{address}: {text}"
            );
        }
        assert_eq!(response.header("hx-replace-url"), None);
    }
}

/// FR-PLT-024, FR-PLT-040: a page size that a list refuses, in the address of the write or in that of the
/// page it comes from, refuses the write before anything changes.
#[tokio::test]
async fn fr_plt_024_a_comment_with_a_refused_page_size_writes_nothing() {
    let item = "/projects/demo/workitems/10";
    let board = "/projects/demo/boards/1";
    for (method, uri, current) in [
        (
            Method::POST,
            format!("{item}/comments?limit=0"),
            board.to_owned(),
        ),
        (
            Method::DELETE,
            "/projects/demo/comments/1?limit=1001&drawer=1".to_owned(),
            board.to_owned(),
        ),
        (
            Method::POST,
            format!("{item}/comments"),
            format!("{item}?activity_limit=x"),
        ),
        (
            Method::DELETE,
            "/projects/demo/comments/1?place=page".to_owned(),
            format!("{item}?children_limit=0"),
        ),
    ] {
        let app = App::scripted();
        let response = app.send(write_comment(&method, &uri, &current)).await;
        assert_eq!(response.status, StatusCode::BAD_REQUEST, "{uri} {current}");
        assert!(response.text().contains("VALIDATION_FAILED"), "{uri}");
        assert_no_operation(&app.services, &uri);
    }
}

/// web-api.md List pages, Malformed: a `page` that is not a whole number of at least 1, or a
/// parameter given twice, is 400 `INVALID_REQUEST` with the error page, before any operation.
#[tokio::test]
async fn a_malformed_page_is_refused_before_any_operation() {
    let bad = |name: &str| {
        ["0", "-1", "x", "1.5"]
            .map(|value| format!("{name}={value}"))
            .into_iter()
            .chain([format!("{name}=1&{name}=1"), format!("{name}=&{name}=2")])
            .collect::<Vec<_>>()
    };
    let mut uris = Vec::new();
    for (path, _) in LIST_PAGES {
        uris.extend(bad("page").iter().map(|query| format!("{path}?{query}")));
        uris.push(format!("{path}?order=asc&order=desc"));
    }
    for name in ["children_page", "activity_page"] {
        let item = "/projects/demo/workitems/10";
        uris.extend(bad(name).iter().map(|query| format!("{item}?{query}")));
    }
    // FR-VIEW-083: no other choice, the default included, and no other order.
    uris.extend(
        [
            "activity=other",
            "activity=all",
            "activity=comments&activity=history",
            "activity_order=newest",
            "activity_order=DESC",
            "activity_order=asc&activity_order=asc",
        ]
        .map(|query| format!("/projects/demo/workitems/10?{query}")),
    );
    uris.extend(
        bad("page")
            .iter()
            .map(|query| format!("/projects/demo/workitems/10/comments?{query}")),
    );
    for uri in uris {
        let app = App::scripted();
        let response = app.send(Req::get(&uri).session()).await;
        assert_html(&response, StatusCode::BAD_REQUEST, &uri);
        assert!(response.is_page(), "{uri}: the error page");
        assert!(
            response.text().contains("data-code=\"INVALID_REQUEST\""),
            "{uri}"
        );
        assert_no_operation(&app.services, &uri);
    }
}

/// FR-PLT-032: a page beyond the last, however large, is answered with 303 to the last page of
/// the same list, or to its address without the parameter when the list is empty.
#[tokio::test]
async fn fr_plt_032_a_page_beyond_the_last_redirects_to_the_last() {
    for (path, kept) in LIST_PAGES {
        for (page, total, last) in [
            ("4", 120, "page=3"),
            ("999999999999", 120, "page=3"),
            ("2", 50, ""),
            ("2", 0, ""),
        ] {
            let app = App::scripted();
            list_of(&app, path, total, Some(ListOrder::Desc));
            let asked = format!("page={page}");
            let uri = with_query(path, &[kept, "order=desc", &asked]);
            let response = app.send(Req::get(&uri).session()).await;
            assert_eq!(response.status, StatusCode::SEE_OTHER, "{uri} of {total}");
            assert_eq!(
                response.header("location"),
                Some(with_query(path, &[kept, "order=desc", last]).as_str()),
                "{uri} of {total}"
            );
            assert!(response.body.is_empty(), "{uri}");
            if page.len() > 9 {
                assert_eq!(list_input(&app, path).page, Some(u32::MAX), "{uri}");
            }
        }
        // The first page of an empty list is a page.
        let app = App::scripted();
        list_of(&app, path, 0, None);
        let uri = with_query(path, &[kept]);
        let response = app.send(Req::get(&uri).session()).await;
        assert_html(&response, StatusCode::OK, &uri);
        assert!(response.text().contains(">0 records, 0 pages</p>"), "{uri}");
    }
}

/// FR-VIEW-048, FR-PLT-030 (web-api.md Work Item filter, Canonical form): the canonical address
/// of the list is the filter, then `order`, then `limit`, then `page` above 1; any other form, a page beyond
/// the last included, is one 303 to it, and the filter bar carries no page.
#[tokio::test]
async fn the_work_item_list_has_one_canonical_address_per_page() {
    let list = "/projects/demo/workitems";
    let filtered = |total, order| planner_business_contracts::dto::WorkItemRowsView {
        page: ResultPage {
            order,
            ..common::paged(Vec::new(), total, 1)
        },
        filter: sprint_filter(3),
        open: total,
        closed: 0,
        all: total,
        empty: Some(planner_business_contracts::dto::EmptyList::Filter),
    };
    for (query, location) in [
        ("sprint=3&order=desc&page=2", None),
        (
            "page=2&order=desc&sprint=3",
            Some("?sprint=3&order=desc&page=2"),
        ),
        ("sprint=3&page=1", Some("?sprint=3")),
        ("sprint=3&page=", Some("?sprint=3")),
        ("sprint=3&page=002", Some("?sprint=3&page=2")),
        ("page=9&sprint=3", Some("?sprint=3&page=3")),
        // The page size comes after the order, 100 written too (FR-PLT-040).
        ("sprint=3&limit=50", None),
        ("sprint=3&order=desc&limit=50&page=2", None),
        (
            "limit=50&page=2&sprint=3&order=desc",
            Some("?sprint=3&order=desc&limit=50&page=2"),
        ),
        ("sprint=3&limit=0050", Some("?sprint=3&limit=50")),
        (
            "limit=50&page=9&sprint=3",
            Some("?sprint=3&limit=50&page=3"),
        ),
        // The filter form sends the order with the tokens and an empty text (FR-VIEW-054).
        ("order=desc&sprint=3&search=", Some("?sprint=3&order=desc")),
    ] {
        let app = App::scripted();
        app.services
            .work_items()
            .list_work_item_rows
            .push_ok(filtered(120, desc_when(query.contains("order=desc"))));
        let response = app
            .send(Req::get(&format!("{list}?{query}")).session())
            .await;
        if let Some(location) = location {
            assert_eq!(response.status, StatusCode::SEE_OTHER, "{query}");
            assert_eq!(
                response.header("location"),
                Some(format!("{list}{location}").as_str()),
                "{query}"
            );
        } else {
            assert_html(&response, StatusCode::OK, query);
            let text = response.text();
            let bar = text
                .split("<form novalidate class=\"filter-bar\"")
                .nth(1)
                .and_then(|rest| rest.split("</form>").next())
                .expect("the filter bar");
            assert!(!bar.contains("page"), "{bar}");
        }
        let mut pairs = app.services.work_items().list_work_item_rows.calls()[0]
            .2
            .filter
            .pairs
            .clone();
        pairs.retain(|(name, _)| name != "search");
        assert_eq!(
            pairs,
            [("sprint".to_owned(), "3".to_owned())],
            "{query}: the page parameters are no filter elements"
        );
    }
}

/// Scripts the children and the activity of the item page to hold `children` and `activity`.
fn item_lists(app: &App, children: u32, activity: u32) {
    let w = common::World::new(common::Variant::Typical);
    let items = app.services.work_items();
    items
        .list_work_item_rows
        .push_ok(planner_business_contracts::dto::WorkItemRowsView {
            page: common::paged(w.children.items, children, 1),
            filter: planner_business_contracts::dto::AppliedFilter::default(),
            open: children,
            closed: 0,
            all: children,
            empty: None,
        });
    items.work_item_activity.push_ok(activity_of(activity));
}

/// The typical activity, of `total` items in all.
fn activity_of(total: u32) -> planner_business_contracts::dto::WorkItemActivityView {
    let mut view = common::World::new(common::Variant::Typical).activity;
    view.page.total = total;
    view
}

/// What one read of the activity asked for: the choice, the order, if any, and the page.
type ActivityRead = (ActivityShow, Option<String>, u32);

/// What each read of the activity asked for.
fn activity_reads(app: &App) -> Vec<ActivityRead> {
    app.services
        .work_items()
        .work_item_activity
        .calls()
        .iter()
        .map(|call| {
            let input = &call.3;
            (input.show, input.page.order.clone(), page_read(&input.page))
        })
        .collect()
}

/// The page that a read asked for, by its number alone: the business layer finds the offset.
fn page_read(input: &PageInput) -> u32 {
    assert_eq!(input.offset, None, "the WEBSITE computes no offset");
    input.page.unwrap_or(1)
}

/// One read of [`activity_reads`]; no order is that of the business layer.
fn read(show: ActivityShow, order: Option<&str>, page: u32) -> ActivityRead {
    (show, order.map(str::to_owned), page)
}

/// FR-PLT-030, FR-PLT-032, FR-VIEW-083: the item page shows a page of the children and one of the
/// activity, chosen independently; one 303 corrects both and keeps the choice and the order.
#[tokio::test]
async fn fr_plt_030_the_item_page_pages_children_and_activity_independently() {
    let item = "/projects/demo/workitems/10";
    let app = App::scripted();
    item_lists(&app, 120, 150);
    let uri =
        format!("{item}?children_page=2&activity=comments&activity_order=desc&activity_page=3");
    let response = app.send(Req::get(&uri).session()).await;
    assert_html(&response, StatusCode::OK, &uri);
    let children = &app.services.work_items().list_work_item_rows.calls()[0].2;
    assert_eq!(
        children.page,
        PageInput {
            limit: None,
            offset: None,
            page: Some(2),
            order: None,
        }
    );
    assert_eq!(
        children.filter.pairs,
        [("parent".to_owned(), "10".to_owned())]
    );
    assert_eq!(
        activity_reads(&app),
        [read(ActivityShow::Comments, Some("desc"), 3)]
    );
    let text = response.text();
    for address in [
        format!(
            "{item}?children_page=3&activity=comments&activity_order=desc&activity_page=3#children"
        ),
        format!(
            "{item}?children_page=2&activity=comments&activity_order=desc&activity_page=2#activity"
        ),
    ] {
        assert!(text.contains(&attribute("href", &address)), "{address}");
    }
    for (query, children, activity, location) in [
        (
            "children_page=9&activity_page=9",
            120,
            51,
            "?children_page=3&activity_page=2",
        ),
        ("children_page=9&activity_page=2", 0, 51, "?activity_page=2"),
        ("children_page=2&activity_page=2", 1, 0, ""),
        (
            "children_page=2&activity=history&activity_order=desc&activity_page=8",
            120,
            120,
            "?children_page=2&activity=history&activity_order=desc&activity_page=3",
        ),
        // The default order is left out of the addresses that the server writes.
        (
            "activity=history&activity_order=asc&activity_page=8",
            0,
            120,
            "?activity=history&activity_page=3",
        ),
    ] {
        let app = App::scripted();
        item_lists(&app, children, activity);
        let response = app
            .send(Req::get(&format!("{item}?{query}")).session())
            .await;
        assert_eq!(response.status, StatusCode::SEE_OTHER, "{query}");
        assert_eq!(
            response.header("location"),
            Some(format!("{item}{location}").as_str()),
            "{query}"
        );
    }
}

/// FR-VIEW-081 to FR-VIEW-083: what each address reads and the order that the page states; without
/// an order, the business layer is asked for none and the page is oldest first.
#[tokio::test]
async fn fr_view_083_the_address_of_the_activity() {
    let (oldest, newest) = (
        "Order: oldest first. Show newest first",
        "Order: newest first. Show oldest first",
    );
    for (query, want, order) in [
        ("", read(ActivityShow::All, None, 1), oldest),
        (
            "activity=&activity_order=",
            read(ActivityShow::All, None, 1),
            oldest,
        ),
        (
            "activity=comments",
            read(ActivityShow::Comments, None, 1),
            oldest,
        ),
        (
            "activity=history",
            read(ActivityShow::History, None, 1),
            oldest,
        ),
        (
            "activity=history&activity_order=asc",
            read(ActivityShow::History, Some("asc"), 1),
            oldest,
        ),
        (
            "activity_order=desc",
            read(ActivityShow::All, Some("desc"), 1),
            newest,
        ),
        (
            "activity=comments&activity_order=desc",
            read(ActivityShow::Comments, Some("desc"), 1),
            newest,
        ),
        ("activity_page=2", read(ActivityShow::All, None, 2), oldest),
    ] {
        let app = App::scripted();
        let uri = format!("/projects/demo/workitems/10?{query}");
        let response = app.send(Req::get(&uri).session()).await;
        assert_html(&response, StatusCode::OK, &uri);
        assert_eq!(activity_reads(&app), [want], "{query}");
        assert!(
            response.text().contains(&attribute("aria-label", order)),
            "{query}: {order}"
        );
        // The item, with its links and dates, comes from one read.
        assert_eq!(app.services.work_items().work_item_page.call_count(), 1);
        assert_eq!(app.services.work_items().get_work_item.call_count(), 0);
        assert_eq!(app.services.comments().list_comments.call_count(), 0);
    }
}

/// FR-VIEW-072: a viewer gets the page without the reads of the choices.
#[tokio::test]
async fn fr_view_072_the_page_of_a_viewer() {
    let app = App::scripted();
    viewer(&app);
    let response = app
        .send(Req::get("/projects/demo/workitems/10").session())
        .await;
    assert_html(&response, StatusCode::OK, "viewer");
    assert!(!response.text().contains("data-autosave"));
    assert_eq!(app.services.views().tag_options.call_count(), 0);
    // An unknown Work Item is the refusal of the read.
    let app = App::scripted();
    app.services
        .work_items()
        .work_item_page
        .push_err(error(ErrorKind::NotFound, Code::NotFound));
    let response = app
        .send(Req::get("/projects/demo/workitems/10").session())
        .await;
    assert_eq!(response.status, StatusCode::NOT_FOUND);
}

/// The item pages of a Sprint and of a Release, with the subject of their Work Items.
const PLANNING_PAGES: [(&str, PlanningTarget); 2] = [
    (
        "/projects/demo/sprints/3",
        PlanningTarget::Sprint(SprintId::new(3)),
    ),
    (
        "/projects/demo/releases/1",
        PlanningTarget::Release(ReleaseId::new(1)),
    ),
];

/// FR-SPR-030, FR-SPR-033, FR-REL-027: the page of a Sprint or a Release asks once for all its
/// Work Items and shows them whole; the Work Item list, which is paged, is not read, and the page
/// takes no page parameter.
#[tokio::test]
async fn fr_spr_033_fr_rel_027_an_item_page_shows_every_work_item() {
    for (path, target) in PLANNING_PAGES {
        let app = App::scripted();
        let paged = format!("{path}?page=2");
        let response = app.send(Req::get(&paged).session()).await;
        assert_html(&response, StatusCode::BAD_REQUEST, &paged);
        assert_no_operation(&app.services, &paged);
        {
            let uri = path.to_owned();
            let app = App::scripted();
            app.services.views().planning_items.push_ok(PlanningItems {
                completed: common::planning_tasks(1_000, 201),
                progress: Some(common::progress(201, 201)),
                ..PlanningItems::default()
            });
            let response = app.send(Req::get(&uri).session()).await;
            assert_html(&response, StatusCode::OK, &uri);
            let calls = app.services.views().planning_items.calls();
            assert_eq!(calls.len(), 1, "{uri}");
            assert_eq!((calls[0].1.as_str(), calls[0].2), ("demo", target), "{uri}");
            assert_eq!(app.services.work_items().list_work_items.call_count(), 0);
            assert_eq!(
                app.services.work_items().list_work_item_rows.call_count(),
                0
            );
            let text = response.text();
            assert_eq!(text.matches("<li class=\"list-group-item\">").count(), 201);
            assert!(text.contains(">201/201</span>"), "{uri}: the progress");
            assert_eq!(block_count(text), 0, "{uri}");
        }
    }
}

/// FR-SPR-036, FR-REL-029: a `viewer` gets the progress and the groups a `member` gets.
#[tokio::test]
async fn fr_spr_036_fr_rel_029_a_viewer_sees_the_groups() {
    for (path, _) in PLANNING_PAGES {
        let mut shown = Vec::new();
        for can_write in [true, false] {
            let app = App::scripted();
            let mut project = common::World::new(common::Variant::Typical).project;
            project.can_write = can_write;
            app.services.projects().project_context.push_ok(project);
            let response = app.send(Req::get(path).session()).await;
            assert_html(&response, StatusCode::OK, path);
            let (_, section) = response
                .text()
                .split_once("id=\"progress\"")
                .expect("the progress");
            shown.push(section.to_owned());
        }
        assert!(shown[0].contains(">2/4</span>"), "{path}: {}", shown[0]);
        assert_eq!(shown[0], shown[1], "{path}");
    }
}

/// web-api.md List pages, Writes: tables: a creation, and a deletion sent from the list, reload
/// the page; a deletion sent from another page, as a Sprint on its own item page, does not.
#[tokio::test]
async fn a_write_in_a_list_reloads_the_page_shown() {
    for (path, form) in [
        ("/projects/demo/workitems", "kind=task&title=T"),
        ("/projects/demo/tags", "name=t"),
        (
            "/projects/demo/sprints",
            "name=S&startdt=2026-12-01&enddt=2026-12-14",
        ),
        ("/projects/demo/releases", "name=R"),
        ("/projects/demo/members", "user=3&role=member"),
        ("/admin/projects", "name=zzx&owner=1"),
    ] {
        let app = App::scripted();
        let response = app
            .send(Req::new(Method::POST, path).web_write().form(form))
            .await;
        assert_eq!(response.status, StatusCode::OK, "{path}");
        assert_eq!(response.header("hx-refresh"), Some("true"), "{path}");
        assert!(response.body.is_empty(), "{path}");
    }
    for (path, list) in [
        ("/projects/demo/tags/2", "/projects/demo/tags"),
        ("/projects/demo/sprints/3", "/projects/demo/sprints"),
        ("/projects/demo/releases/1", "/projects/demo/releases"),
        ("/projects/demo/members/3", "/projects/demo/members"),
    ] {
        for (current, refreshed) in [
            (format!("{ORIGIN}{list}?order=desc&page=2"), Some("true")),
            (format!("{ORIGIN}{path}"), None),
        ] {
            let app = App::scripted();
            let response = app
                .send(
                    Req::new(Method::DELETE, path)
                        .web_write()
                        .header("x-csrf-token", CSRF)
                        .header("hx-current-url", &current),
                )
                .await;
            let what = format!("{path} from {current}");
            assert_eq!(response.status, StatusCode::OK, "{what}");
            assert_eq!(response.header("hx-refresh"), refreshed, "{what}");
            assert!(response.body.is_empty(), "{what}");
        }
    }
}

/// The pages of the reads of the comments, in order.
fn comment_pages(app: &App) -> Vec<u32> {
    app.services
        .comments()
        .list_comments
        .calls()
        .iter()
        .map(|call| page_read(&call.3))
        .collect()
}

/// FR-VIEW-084 (web-api.md List pages, Writes: comments): a comment created on the item page
/// answers the activity at the page that holds it, the first when the newest come first and the
/// last when the oldest do, with the address that shows it, the page of the children kept.
#[tokio::test]
async fn a_comment_created_on_the_page_answers_the_activity_and_the_address() {
    let item = "/projects/demo/workitems/10";
    let create = |current: &str| {
        Req::new(Method::POST, "/projects/demo/workitems/10/comments")
            .web_write()
            .header("hx-current-url", current)
            .form("kind=note&text=T&place=page")
    };
    // (the query of the page, the reads, the address stated)
    for (query, reads, address) in [
        (
            "?children_page=2&activity_order=desc&activity_limit=50&activity_page=2",
            vec![read(ActivityShow::All, Some("desc"), 1)],
            "?children_page=2&activity_order=desc&activity_limit=50",
        ),
        (
            "",
            vec![
                read(ActivityShow::All, None, 1),
                read(ActivityShow::All, None, 2),
            ],
            "?activity_page=2",
        ),
        (
            "?children_page=2&activity=comments&activity_order=asc&activity_limit=50#activity",
            vec![
                read(ActivityShow::Comments, Some("asc"), 1),
                read(ActivityShow::Comments, Some("asc"), 2),
            ],
            "?children_page=2&activity=comments&activity_limit=50&activity_page=2",
        ),
        // The history holds no comment; the order is kept.
        (
            "?activity=history",
            vec![
                read(ActivityShow::All, None, 1),
                read(ActivityShow::All, None, 2),
            ],
            "?activity_page=2",
        ),
        (
            "?activity=history&activity_order=desc",
            vec![read(ActivityShow::All, Some("desc"), 1)],
            "?activity_order=desc",
        ),
        // A malformed parameter of the address is its default.
        (
            "?children_page=x&activity=other&activity_order=newest",
            vec![
                read(ActivityShow::All, None, 1),
                read(ActivityShow::All, None, 2),
            ],
            "?activity_page=2",
        ),
    ] {
        let app = App::scripted();
        for _ in 0..2 {
            app.services
                .work_items()
                .work_item_activity
                .push_ok(activity_of(51));
        }
        let response = app.send(create(&format!("{ORIGIN}{item}{query}"))).await;
        assert_html(&response, StatusCode::OK, query);
        assert_eq!(activity_reads(&app), reads, "{query}");
        assert_eq!(
            response.header("hx-replace-url"),
            Some(format!("{item}{address}").as_str()),
            "{query}"
        );
        let text = response.text();
        assert!(text.trim_start().starts_with("<section"), "{text}");
        assert!(text.contains("id=\"activity\""), "{text}");
        assert!(text.contains(">51 records, 2 pages</p>"), "{text}");
    }
    // An address of another origin or page states nothing.
    for current in [
        "https://evil.example/projects/demo/workitems/10?children_page=2".to_owned(),
        format!("{ORIGIN}/projects/demo/workitems/11?children_page=2&activity_order=desc"),
    ] {
        let app = App::scripted();
        let response = app.send(create(&current)).await;
        assert_eq!(
            activity_reads(&app),
            [
                read(ActivityShow::All, None, 1),
                read(ActivityShow::All, None, 3)
            ],
            "{current}: the last of 3 pages"
        );
        assert_eq!(
            response.header("hx-replace-url"),
            Some(format!("{item}?activity_page=3").as_str()),
            "{current}"
        );
    }
}

/// FR-VIEW-079 (web-api.md List pages, Writes: comments): a comment deleted on the item page
/// answers the activity at the page shown, or at the last one left, in both orders.
#[tokio::test]
async fn a_comment_deleted_on_the_page_answers_the_page_shown() {
    let item = "/projects/demo/workitems/10";
    for (order, param) in [(None, ""), (Some("desc"), "activity_order=desc&")] {
        for (total, pages, address) in [
            (120, &[2][..], format!("{item}?{param}activity_page=2")),
            (
                50,
                &[2, 1],
                format!("{item}?{param}")
                    .trim_end_matches(['?', '&'])
                    .to_owned(),
            ),
        ] {
            let app = App::scripted();
            for _ in 0..2 {
                app.services
                    .work_items()
                    .work_item_activity
                    .push_ok(activity_of(total));
            }
            let response = app
                .send(
                    Req::new(Method::DELETE, "/projects/demo/comments/1?place=page")
                        .web_write()
                        .header("x-csrf-token", CSRF)
                        .header(
                            "hx-current-url",
                            &format!("{ORIGIN}{item}?{param}activity_page=2"),
                        ),
                )
                .await;
            let what = format!("{order:?} of {total}");
            assert_html(&response, StatusCode::OK, &what);
            assert_eq!(
                activity_reads(&app),
                pages
                    .iter()
                    .map(|page| read(ActivityShow::All, order, *page))
                    .collect::<Vec<_>>(),
                "{what}"
            );
            assert_eq!(
                response.header("hx-replace-url"),
                Some(address.as_str()),
                "{what}"
            );
            assert_eq!(app.services.comments().delete_comment.call_count(), 1);
        }
    }
}

/// FR-VIEW-084, FR-VIEW-087: a comment read, saved or edited on the item page keeps its place: its
/// controls carry `place=page`, its date-time the address of the page shown.
#[tokio::test]
async fn a_comment_of_the_page_keeps_its_place() {
    let item = "/projects/demo/workitems/10";
    let place = "/projects/demo/comments/1";
    let current = format!("{ORIGIN}{item}?activity_order=desc&activity_page=2");
    for request in [
        Req::get(&format!("{place}?place=page")).session().htmx(),
        Req::new(Method::PATCH, &format!("{place}?place=page"))
            .web_write()
            .form("text=T"),
    ] {
        let app = App::scripted();
        let response = app.send(request.header("hx-current-url", &current)).await;
        assert_html(&response, StatusCode::OK, "comment");
        let text = response.text();
        for (name, address) in [
            ("hx-get", format!("{place}/edit?place=page")),
            ("hx-delete", format!("{place}?place=page")),
            (
                "href",
                format!("{item}?activity_order=desc&activity_page=2#comment-1"),
            ),
        ] {
            assert!(
                text.contains(&attribute(name, &address)),
                "{address}: {text}"
            );
        }
        assert!(text.contains("wi-activity-comment"), "{text}");
        // The photo of the author, which the comment does not state (FR-IDN-006).
        assert_eq!(app.services.identity().user_card.call_count(), 1);
    }
    let app = App::scripted();
    let edit = app
        .send(
            Req::get(&format!("{place}/edit?place=page"))
                .session()
                .htmx()
                .header("hx-current-url", &current),
        )
        .await;
    assert!(
        edit.text()
            .contains(&attribute("hx-patch", &format!("{place}?place=page"))),
        "{}",
        edit.text()
    );
}

/// web-api.md List pages, Writes: comments, Drawer: a creation in the drawer answers its comments
/// at the last page and a deletion the page shown, or the last one left, with links that swap the
/// section and no address.
#[tokio::test]
async fn a_comment_write_in_the_drawer_answers_its_comments() {
    let item = "/projects/demo/workitems/10";
    let comments = |total| {
        let w = common::World::new(common::Variant::Typical);
        common::comment_list(common::paged(w.comments.items, total, 1))
    };
    let app = App::scripted();
    app.services.comments().list_comments.push_ok(comments(51));
    app.services.comments().list_comments.push_ok(comments(51));
    let response = app
        .send(
            Req::new(Method::POST, "/projects/demo/workitems/10/comments")
                .web_write()
                .header(
                    "hx-current-url",
                    &format!("{ORIGIN}/projects/demo/boards/1"),
                )
                .form("kind=note&text=T&drawer=1"),
        )
        .await;
    assert_html(&response, StatusCode::OK, "drawer");
    assert_eq!(comment_pages(&app), [1, 2]);
    assert_eq!(response.header("hx-replace-url"), None);
    let text = response.text();
    assert!(text.contains("id=\"comments\""), "{text}");
    assert!(
        text.contains(&attribute("hx-get", &format!("{item}/comments?page=2"))),
        "{text}"
    );
    assert_eq!(app.services.work_items().work_item_activity.call_count(), 0);
    // The only comment of page 2 deleted: page 1.
    let delete = |query: &str| {
        Req::new(
            Method::DELETE,
            &format!("/projects/demo/comments/1?{query}"),
        )
        .web_write()
        .header("x-csrf-token", CSRF)
    };
    let app = App::scripted();
    app.services.comments().list_comments.push_ok(comments(50));
    app.services.comments().list_comments.push_ok(comments(50));
    let response = app.send(delete("page=2&drawer=1")).await;
    assert_html(&response, StatusCode::OK, "delete");
    assert_eq!(comment_pages(&app), [2, 1]);
    assert_eq!(response.header("hx-replace-url"), None);
    assert!(response.text().contains(">50 records, 1 page</p>"));
    // A malformed page deletes nothing.
    let app = App::scripted();
    let response = app.send(delete("page=0&drawer=1")).await;
    assert_eq!(response.status, StatusCode::BAD_REQUEST);
    assert_no_operation(&app.services, "page=0");
}

/// web-api.md List pages, Drawer: the section route is rendered for the drawer, a page beyond
/// the last gives the last without a redirect; a comment keeps its place through its edit.
#[tokio::test]
async fn the_drawer_pages_the_comments_in_place() {
    let app = App::scripted();
    let w = common::World::new(common::Variant::Typical);
    for _ in 0..2 {
        let page = common::paged(w.comments.items.clone(), 120, 1);
        let list = common::comment_list(page);
        app.services.comments().list_comments.push_ok(list);
    }
    let response = app
        .send(
            Req::get("/projects/demo/workitems/10/comments?page=9")
                .session()
                .htmx(),
        )
        .await;
    assert_html(&response, StatusCode::OK, "page 9 of 3");
    assert_eq!(comment_pages(&app), [9, 3]);
    let text = response.text();
    assert!(
        text.contains("aria-label=\"Page 3\" aria-current=\"page\""),
        "{text}"
    );
    let place = "/projects/demo/comments/1";
    assert!(
        text.contains(&attribute("hx-delete", &format!("{place}?page=3&drawer=1"))),
        "{text}"
    );
    let app = App::scripted();
    let edit = app
        .send(
            Req::get(&format!("{place}/edit?page=3&drawer=1"))
                .session()
                .htmx(),
        )
        .await;
    assert!(
        edit.text()
            .contains(&attribute("hx-patch", &format!("{place}?page=3&drawer=1"))),
        "{}",
        edit.text()
    );
    let saved = app
        .send(
            Req::new(Method::PATCH, &format!("{place}?page=3&drawer=1"))
                .web_write()
                .form("text=T"),
        )
        .await;
    assert!(
        saved
            .text()
            .contains(&attribute("hx-delete", &format!("{place}?page=3&drawer=1"))),
        "{}",
        saved.text()
    );
    let form = app
        .send(
            Req::get("/projects/demo/workitems/10/comments/new?drawer=1")
                .session()
                .htmx(),
        )
        .await;
    assert!(form.text().contains("name=\"drawer\" value=\"1\""));
    // FR-PLT-031: without comments, a text in the place of the list and its block.
    let app = App::scripted();
    app.services
        .comments()
        .list_comments
        .push_ok(common::comment_list(common::whole(Vec::new())));
    let empty = app
        .send(
            Req::get("/projects/demo/workitems/10/comments")
                .session()
                .htmx(),
        )
        .await;
    assert_html(&empty, StatusCode::OK, "no comments");
    assert!(empty.text().contains("No comments yet"), "{}", empty.text());
    assert_eq!(block_count(empty.text()), 0);
}

/// FR-KBN-050, FR-PLT-033 (testing.md Pagination tests, WEBSITE, column): a load of a column of
/// 120 cards passes its offset as given, and the pager item it ends with carries the offset of
/// the following cards and the filter; the last load ends with the end line.
#[tokio::test]
async fn fr_plt_033_a_column_loads_by_offset() {
    let cards = |from: usize, count: usize| {
        let w = common::World::new(common::Variant::Typical);
        let card = w.column_cards.items[0].clone();
        planner_business_contracts::dto::ResultPage {
            items: vec![card; count],
            total: 120,
            limit: 50,
            offset: from as u64,
            order: None,
        }
    };
    for (offset, count, next) in [
        ("50", 50, Some(r#"hx-vals='{"offset": "100"}'"#)),
        ("100", 20, None),
        ("120", 0, None),
    ] {
        let app = App::scripted();
        app.services.boards().column_cards.push_ok(ColumnCardsView {
            page: cards(offset.parse().expect("offset"), count),
            filter: sprint_filter(3),
            can_move: count == 20,
        });
        let base = "/projects/demo/boards/1/columns/1/cards?sprint=3";
        let response = app
            .send(
                Req::get(&format!("{base}&offset={offset}"))
                    .session()
                    .htmx(),
            )
            .await;
        assert_html(&response, StatusCode::OK, offset);
        let input = &app.services.boards().column_cards.calls()[0].4;
        assert_eq!(input.offset.as_deref(), Some(offset));
        assert_eq!(input.limit, None, "the page size is the business layer's");
        assert_eq!(app.services.views().resolve_filter.call_count(), 0);
        assert_eq!(input.filter.pairs, [("sprint".to_owned(), "3".to_owned())]);
        let text = response.text();
        assert_eq!(text.matches("<li class=\"card ").count(), count, "{offset}");
        // `Move to start` and `Move to end` by the right the read gives.
        let moves = if count == 20 { count } else { 0 };
        assert_eq!(text.matches("data-card-move=\"start\"").count(), moves);
        assert_eq!(block_count(text), 0, "{offset}: no pagination block");
        if let Some(next) = next {
            assert!(text.contains(next), "{offset}: {text}");
            assert!(text.contains(&attribute("hx-get", base)), "{offset}");
        } else {
            assert!(!text.contains("Load more"), "{offset}");
            assert!(text.contains("Showing all Work Items"), "{offset}");
        }
    }
    let app = App::scripted();
    let uri = "/projects/demo/boards/1/columns/1/cards?offset=1&offset=2";
    let response = app.send(Req::get(uri).session().htmx()).await;
    assert_eq!(response.status, StatusCode::BAD_REQUEST);
    assert_no_operation(&app.services, uri);
}

/// FR-AUD-028: the order control of both audit logs shows the order that the business layer applied,
/// which an address without one does not state, and asks for the other one, at page 1.
#[tokio::test]
async fn fr_aud_028_the_audit_logs_show_the_order_applied() {
    for (path, first_row) in [
        ("/projects/demo/audit", "created work item #123"),
        ("/admin/audit", "created project #1"),
    ] {
        for query in ["", "?order=desc&page=2"] {
            let app = App::scripted();
            list_of(&app, path, 120, desc_when(!query.is_empty()));
            let uri = format!("{path}{query}");
            let response = app.send(Req::get(&uri).session()).await;
            assert_html(&response, StatusCode::OK, &uri);
            let text = response.text();
            let control = format!(
                "data-wi-order=\"desc\" {}",
                attribute("href", &format!("{path}?order=asc"))
            );
            assert!(text.contains(&control), "{uri}: {control}: {text}");
            assert!(text.contains(first_row), "{uri}: {text}");
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Write routes (W7 Write responses, Refusals)
// ---------------------------------------------------------------------------------------------

/// The W7 success response of a write.
#[derive(Debug, Clone, Copy)]
enum Expect {
    /// 200 with a fragment containing the text.
    Fragment(&'static str),
    /// 200 with a full page containing the text: the consent decision, answered with its own
    /// page (security.md SE12).
    Page(&'static str),
    /// 200 with an empty body and `HX-Refresh: true`: the list shown is loaded again (web-api.md
    /// List pages, Writes: tables).
    Refresh,
    /// 204 without a body.
    NoContent,
    /// 200 with `HX-Redirect` to the path and an empty body.
    Redirect(&'static str),
}

/// Makes the route's operation refuse with the given error.
type Fail = fn(&FakeServices, BusinessError);

/// A write route: method, path, form body, success response, operation refusal.
struct Write {
    method: Method,
    path: &'static str,
    form: &'static str,
    expect: Expect,
    fail: Fail,
}

/// The photo body marker: the route sends `multipart/form-data`.
const PHOTO: &str = "<photo>";

#[allow(clippy::too_many_lines, reason = "one entry per W7 write route")]
fn write_routes() -> Vec<Write> {
    use Expect::{Fragment, NoContent, Page, Redirect, Refresh};
    let w = |method: Method, path, form, expect, fail: Fail| Write {
        method,
        path,
        form,
        expect,
        fail,
    };
    vec![
        w(
            Method::PATCH,
            "/projects/demo",
            "desc=New",
            Fragment("The planner project."),
            |s, e| {
                s.projects().update_settings.push_err(e);
            },
        ),
        w(
            Method::POST,
            "/projects/demo/members",
            "user=3&role=member",
            Refresh,
            |s, e| {
                s.access().add_member.push_err(e);
            },
        ),
        w(
            Method::PATCH,
            "/projects/demo/members/3",
            "role=owner",
            Refresh,
            |s, e| {
                s.access().update_member.push_err(e);
            },
        ),
        w(
            Method::DELETE,
            "/projects/demo/members/3",
            "",
            Refresh,
            |s, e| {
                s.access().remove_member.push_err(e);
            },
        ),
        w(
            Method::POST,
            "/projects/demo/workitems",
            "kind=defect&title=T",
            Refresh,
            |s, e| {
                s.work_items().create_work_item.push_err(e);
            },
        ),
        w(
            Method::POST,
            "/projects/demo/workitems/bulk",
            "wiid=10&state=closed",
            Fragment("data-bulk-left=\"24\""),
            |s, e| {
                s.work_items().bulk_update_work_items.push_err(e);
            },
        ),
        w(
            Method::PATCH,
            "/projects/demo/workitems/10",
            "title=T&sprint=&section=main&place=page",
            Fragment("id=\"wi-panel-main\""),
            |s, e| {
                s.work_items().update_work_item.push_err(e);
            },
        ),
        w(
            Method::DELETE,
            "/projects/demo/workitems/10?place=page",
            "",
            Redirect("/projects/demo/workitems?state=open&order=desc"),
            |s, e| {
                s.work_items().delete_work_item.push_err(e);
            },
        ),
        w(
            Method::POST,
            "/projects/demo/workitems/10/close",
            "place=page",
            Fragment("id=\"wi-panel-main\""),
            |s, e| {
                s.work_items().close_work_item.push_err(e);
            },
        ),
        w(
            Method::POST,
            "/projects/demo/workitems/10/reopen",
            "place=page",
            Fragment("id=\"wi-panel-main\""),
            |s, e| {
                s.work_items().reopen_work_item.push_err(e);
            },
        ),
        w(
            Method::PUT,
            "/projects/demo/workitems/10/tags/1",
            "",
            Fragment("bug"),
            |s, e| {
                s.work_items().apply_tag.push_err(e);
            },
        ),
        w(
            Method::DELETE,
            "/projects/demo/workitems/10/tags/1",
            "",
            Fragment("bug"),
            |s, e| {
                s.work_items().remove_tag.push_err(e);
            },
        ),
        // #108: blocking links carry `shown` (web-api.md, Blocking-link requests).
        w(
            Method::PUT,
            "/projects/demo/workitems/12/blocks/10",
            "shown=10",
            Fragment("id=\"links\""),
            |s, e| {
                s.work_items().add_blocking.push_err(e);
            },
        ),
        w(
            Method::DELETE,
            "/projects/demo/workitems/12/blocks/10?shown=10",
            "",
            Fragment("id=\"links\""),
            |s, e| {
                s.work_items().remove_blocking.push_err(e);
            },
        ),
        w(
            Method::POST,
            "/projects/demo/workitems/10/comments",
            "kind=decision&text=T&place=page",
            Fragment("id=\"activity\""),
            |s, e| {
                s.comments().create_comment.push_err(e);
            },
        ),
        w(
            Method::PATCH,
            "/projects/demo/comments/1",
            "text=T",
            Fragment("Use the authorization code flow."),
            |s, e| {
                s.comments().update_comment.push_err(e);
            },
        ),
        w(
            Method::DELETE,
            "/projects/demo/comments/1",
            "",
            Fragment("id=\"comments\""),
            |s, e| {
                s.comments().delete_comment.push_err(e);
            },
        ),
        w(
            Method::POST,
            "/projects/demo/tags",
            "name=priority&value=high",
            Refresh,
            |s, e| {
                s.tags().create_tag.push_err(e);
            },
        ),
        w(
            Method::PATCH,
            "/projects/demo/tags/2",
            "desc=",
            Refresh,
            |s, e| {
                s.tags().update_tag.push_err(e);
            },
        ),
        w(
            Method::DELETE,
            "/projects/demo/tags/2",
            "",
            Refresh,
            |s, e| {
                s.tags().delete_tag.push_err(e);
            },
        ),
        w(
            Method::POST,
            "/projects/demo/sprints",
            "name=S&startdt=2026-12-01&enddt=2026-12-14",
            Refresh,
            |s, e| {
                s.sprints().create_sprint.push_err(e);
            },
        ),
        w(
            Method::PATCH,
            "/projects/demo/sprints/3",
            "goal=G",
            Fragment("Sprint 3"),
            |s, e| {
                s.sprints().update_sprint.push_err(e);
            },
        ),
        w(
            Method::DELETE,
            "/projects/demo/sprints/3",
            "",
            Refresh,
            |s, e| {
                s.sprints().delete_sprint.push_err(e);
            },
        ),
        w(
            Method::POST,
            "/projects/demo/sprints/3/activate",
            "",
            Fragment("Sprint 3"),
            |s, e| {
                s.sprints().activate_sprint.push_err(e);
            },
        ),
        w(
            Method::POST,
            "/projects/demo/sprints/3/close",
            "",
            Fragment("Sprint 3"),
            |s, e| {
                s.sprints().close_sprint.push_err(e);
            },
        ),
        w(
            Method::POST,
            "/projects/demo/releases",
            "name=R",
            Refresh,
            |s, e| {
                s.releases().create_release.push_err(e);
            },
        ),
        w(
            Method::PATCH,
            "/projects/demo/releases/1",
            "desc=D",
            Fragment("1.0.0"),
            |s, e| {
                s.releases().update_release.push_err(e);
            },
        ),
        w(
            Method::DELETE,
            "/projects/demo/releases/1",
            "",
            Refresh,
            |s, e| {
                s.releases().delete_release.push_err(e);
            },
        ),
        w(
            Method::POST,
            "/projects/demo/releases/1/release",
            "releaseddt=2026-12-15",
            Fragment("1.0.0"),
            |s, e| {
                s.releases().release_release.push_err(e);
            },
        ),
        w(
            Method::POST,
            "/projects/demo/boards",
            "name=Delivery&tag=1&tag=2",
            Redirect("/projects/demo/boards/1"),
            |s, e| {
                s.boards().create_board.push_err(e);
            },
        ),
        w(
            Method::PATCH,
            "/projects/demo/boards/1",
            "name=Delivery&tag=2&tag=1&context=board&base=1&base_name=Delivery&base_tag=1&base_tag=2",
            Redirect("/projects/demo/boards/1"),
            |s, e| {
                s.boards().update_board.push_err(e);
            },
        ),
        w(
            Method::POST,
            "/projects/demo/boards/1/columns",
            "tag=3",
            Redirect("/projects/demo/boards/1"),
            |s, e| {
                s.boards().add_column.push_err(e);
            },
        ),
        w(
            Method::DELETE,
            "/projects/demo/boards/1/columns/2",
            "",
            Redirect("/projects/demo/boards/1"),
            |s, e| {
                s.boards().remove_column.push_err(e);
            },
        ),
        w(
            Method::PUT,
            "/projects/demo/boards/1/columns/2/place",
            "anchor=3&place=after",
            Fragment("data-column-order"),
            |s, e| {
                s.boards().place_column.push_err(e);
            },
        ),
        w(
            Method::DELETE,
            "/projects/demo/boards/1",
            "",
            // The list, never the remembered board (FR-KBN-057; web-api.md Write responses).
            Redirect("/projects/demo/boards?all=1"),
            |s, e| {
                s.boards().delete_board.push_err(e);
            },
        ),
        w(
            Method::POST,
            "/projects/demo/boards/1/moves",
            "wiid=10&from=1&to=2",
            NoContent,
            |s, e| {
                s.boards().move_card.push_err(e);
            },
        ),
        w(
            Method::PUT,
            "/projects/demo/boards/1/columns/1/order",
            "wiid=11&wiid=10",
            NoContent,
            |s, e| {
                s.boards().reorder_column.push_err(e);
            },
        ),
        w(
            Method::PATCH,
            "/profile",
            "displayname=Ana",
            Fragment("ana@example.com"),
            |s, e| {
                s.identity().update_own_profile.push_err(e);
            },
        ),
        w(
            Method::PUT,
            "/profile/photo",
            PHOTO,
            Fragment("class=\"card mb-3 photo\""),
            |s, e| {
                s.identity().set_own_photo.push_err(e);
            },
        ),
        w(
            Method::DELETE,
            "/profile/photo",
            "",
            Fragment("class=\"card mb-3 photo\""),
            |s, e| {
                s.identity().remove_own_photo.push_err(e);
            },
        ),
        w(
            Method::POST,
            "/oauth/authorize",
            "client_id=planner&decision=approve",
            Page("plnr_ac_AbCdEfGhIjKlMnOpQrStUvWxYz0123456789_-abcde"),
            |s, e| {
                s.authentication().consent.push_err(e);
            },
        ),
        w(Method::POST, "/tokens/5/revoke", "", Refresh, |s, e| {
            s.authentication().revoke_token.push_err(e);
        }),
        w(
            Method::POST,
            "/admin/projects",
            "name=website&owner=3&owner=4",
            Refresh,
            |s, e| {
                s.projects().create_project.push_err(e);
            },
        ),
        w(
            Method::DELETE,
            "/admin/projects/demo",
            "",
            Refresh,
            |s, e| {
                s.projects().delete_project.push_err(e);
            },
        ),
        w(
            Method::PATCH,
            "/admin/users/3",
            "name=Ana",
            Fragment("ana@example.com"),
            |s, e| {
                s.identity().update_user_profile.push_err(e);
            },
        ),
        w(
            Method::PUT,
            "/admin/users/3/photo",
            PHOTO,
            Fragment("class=\"card mb-3 photo\""),
            |s, e| {
                s.identity().set_user_photo.push_err(e);
            },
        ),
        w(
            Method::DELETE,
            "/admin/users/3/photo",
            "",
            Fragment("class=\"card mb-3 photo\""),
            |s, e| {
                s.identity().remove_user_photo.push_err(e);
            },
        ),
        w(
            Method::POST,
            "/admin/users/3/deactivate",
            "",
            Refresh,
            |s, e| {
                s.identity().deactivate_user.push_err(e);
            },
        ),
        w(
            Method::POST,
            "/admin/users/3/reactivate",
            "",
            Refresh,
            |s, e| {
                s.identity().reactivate_user.push_err(e);
            },
        ),
        w(Method::PUT, "/admin/users/3/admin", "", Refresh, |s, e| {
            s.access().grant_admin.push_err(e);
        }),
        w(
            Method::DELETE,
            "/admin/users/3/admin",
            "",
            Refresh,
            |s, e| {
                s.access().remove_admin.push_err(e);
            },
        ),
    ]
}

/// The request of a write route, authenticated, same-origin, htmx, CSRF in the header.
fn write_request(route: &Write) -> Req {
    let request = Req::new(route.method.clone(), route.path)
        .web_write()
        .header("x-csrf-token", CSRF);
    if route.form == PHOTO {
        request.photo(b"RIFF....WEBP", None)
    } else if route.method == Method::DELETE {
        request
    } else {
        request.form(route.form)
    }
}

#[tokio::test]
async fn every_write_route_returns_its_w7_response() {
    for route in write_routes() {
        let app = App::scripted();
        let what = format!("{} {}", route.method, route.path);
        let response = app.send(write_request(&route)).await;
        assert_csp(&response, &what);
        match route.expect {
            Expect::Fragment(text) => {
                assert_eq!(
                    response.status,
                    StatusCode::OK,
                    "{what}: {}",
                    response.text()
                );
                assert_eq!(
                    response.header("content-type"),
                    Some(harness::TEXT_HTML),
                    "{what}"
                );
                assert!(!response.is_page(), "{what}: a fragment");
                assert!(
                    response.text().contains(text),
                    "{what}: `{text}` missing from {}",
                    response.text()
                );
            }
            Expect::Page(text) => {
                assert_eq!(
                    response.status,
                    StatusCode::OK,
                    "{what}: {}",
                    response.text()
                );
                assert!(response.is_page(), "{what}: a page");
                assert!(response.text().contains(text), "{what}: `{text}` missing");
            }
            Expect::Refresh => {
                assert_eq!(response.header("hx-refresh"), Some("true"), "{what}");
                assert_eq!(
                    response.status,
                    StatusCode::OK,
                    "{what}: {}",
                    response.text()
                );
                assert!(response.body.is_empty(), "{what}");
            }
            Expect::NoContent => {
                assert_eq!(
                    response.status,
                    StatusCode::NO_CONTENT,
                    "{what}: {}",
                    response.text()
                );
                assert!(response.body.is_empty(), "{what}");
            }
            Expect::Redirect(location) => {
                assert_eq!(
                    response.status,
                    StatusCode::OK,
                    "{what}: {}",
                    response.text()
                );
                assert_eq!(response.header("hx-redirect"), Some(location), "{what}");
                assert!(response.body.is_empty(), "{what}");
            }
        }
        // Cache-Control: no-store on the login pages only (security.md, Consent).
        if route.path == "/oauth/authorize" {
            assert_eq!(response.header("cache-control"), Some("no-store"), "{what}");
        } else {
            assert_no_store_absent(&response, &what);
        }
        // The session and the CSRF header reach the Authentication unit.
        assert_eq!(
            app.services
                .authentication()
                .authenticate_session_write
                .calls(),
            vec![(Some(SESSION.to_owned()), Some(CSRF.to_owned()))],
            "{what}"
        );
    }
}

#[tokio::test]
async fn a_refused_write_is_the_error_fragment_retargeted_to_errors() {
    for route in write_routes() {
        let app = App::scripted();
        let what = format!("{} {}", route.method, route.path);
        (route.fail)(
            &app.services,
            error(ErrorKind::Conflict, Code::InUse).with_requirement("FR-TEST-001"),
        );
        let response = app.send(write_request(&route)).await;
        assert_html(&response, StatusCode::CONFLICT, &what);
        assert!(!response.is_page(), "{what}: the error fragment");
        assert_eq!(response.header("hx-retarget"), Some("#errors"), "{what}");
        assert_eq!(response.header("hx-reswap"), Some("innerHTML"), "{what}");
        let text = response.text();
        assert!(text.contains("IN_USE"), "{what}: {text}");
        assert!(text.contains("FR-TEST-001"), "{what}: {text}");
        // The catalogue's heading and message, never the problem's detail (A18).
        assert!(
            text.contains("Could not make this change")
                && text.contains("This item is still in use and cannot be deleted."),
            "{what}: {text}"
        );
        assert!(
            !text.contains("The operation was refused."),
            "{what}: {text}"
        );
        assert!(text.contains("data-status=\"409\""), "{what}: {text}");
        let id = response.header("x-request-id").expect("X-Request-Id");
        assert!(text.contains(id), "{what}: request id {id} in {text}");
    }
}

/// architecture.md Field-bound refusals: (code, method, path of `write_routes`, field). On
/// these routes the business-rule refusal is rendered with the heading of its status, the
/// `VALIDATION_FAILED` message and one entry carrying the code; status and `data-code` stay.
const FIELD_BOUND: &[(Code, Method, &str, &str)] = &[
    (
        Code::TagDuplicate,
        Method::POST,
        "/projects/demo/tags",
        "name",
    ),
    (
        Code::TagDuplicate,
        Method::PATCH,
        "/projects/demo/tags/2",
        "name",
    ),
    (
        Code::TagNameConflict,
        Method::PATCH,
        "/projects/demo/tags/2",
        "name",
    ),
    (
        Code::SprNameTaken,
        Method::POST,
        "/projects/demo/sprints",
        "name",
    ),
    (
        Code::SprNameTaken,
        Method::PATCH,
        "/projects/demo/sprints/3",
        "name",
    ),
    (
        Code::RelNameTaken,
        Method::POST,
        "/projects/demo/releases",
        "name",
    ),
    (
        Code::RelNameTaken,
        Method::PATCH,
        "/projects/demo/releases/1",
        "name",
    ),
    (
        Code::KbnNameTaken,
        Method::POST,
        "/projects/demo/boards",
        "name",
    ),
    (
        Code::KbnNameTaken,
        Method::PATCH,
        "/projects/demo/boards/1",
        "name",
    ),
    (
        Code::KbnDuplicateColumn,
        Method::POST,
        "/projects/demo/boards",
        "tags",
    ),
    (
        Code::KbnDuplicateColumn,
        Method::PATCH,
        "/projects/demo/boards/1",
        "tags",
    ),
    (
        Code::KbnDuplicateColumn,
        Method::POST,
        "/projects/demo/boards/1/columns",
        "tags",
    ),
    (
        Code::KbnTooManyColumns,
        Method::POST,
        "/projects/demo/boards/1/columns",
        "tags",
    ),
    (
        Code::KbnTooManyColumns,
        Method::POST,
        "/projects/demo/boards",
        "tags",
    ),
    (
        Code::KbnTooManyColumns,
        Method::PATCH,
        "/projects/demo/boards/1",
        "tags",
    ),
    (
        Code::AccAlreadyMember,
        Method::POST,
        "/projects/demo/members",
        "user",
    ),
    (
        Code::AccUserDeactivated,
        Method::POST,
        "/projects/demo/members",
        "user",
    ),
    (
        Code::AccNoProfile,
        Method::POST,
        "/admin/projects",
        "owners",
    ),
    (
        Code::AccUserDeactivated,
        Method::POST,
        "/admin/projects",
        "owners",
    ),
    (
        Code::AccLastOwner,
        Method::PATCH,
        "/projects/demo/members/3",
        "role",
    ),
    (Code::Duplicate, Method::POST, "/admin/projects", "name"),
    (
        Code::WiLinkExists,
        Method::PUT,
        "/projects/demo/workitems/12/blocks/10",
        "wiid",
    ),
    (
        Code::WiSelfBlock,
        Method::PUT,
        "/projects/demo/workitems/12/blocks/10",
        "wiid",
    ),
    (
        Code::WiBlockingCycle,
        Method::PUT,
        "/projects/demo/workitems/12/blocks/10",
        "wiid",
    ),
    (
        Code::ClsLinkToClosedItem,
        Method::PUT,
        "/projects/demo/workitems/12/blocks/10",
        "wiid",
    ),
    (
        Code::WiBlockerNotIssue,
        Method::PUT,
        "/projects/demo/workitems/12/blocks/10",
        "wiid",
    ),
    (
        Code::ClsParentClosed,
        Method::POST,
        "/projects/demo/workitems",
        "parent",
    ),
    (
        Code::ClsNewParentClosed,
        Method::POST,
        "/projects/demo/workitems",
        "parent",
    ),
    (
        Code::ClsNewParentClosed,
        Method::PATCH,
        "/projects/demo/workitems/10",
        "parent",
    ),
    (
        Code::WiParentNotAllowed,
        Method::PATCH,
        "/projects/demo/workitems/10",
        "parent",
    ),
    (
        Code::SprKindNotAllowed,
        Method::PATCH,
        "/projects/demo/workitems/10",
        "sprint",
    ),
    (
        Code::RelKindNotAllowed,
        Method::PATCH,
        "/projects/demo/workitems/10",
        "release",
    ),
    (
        Code::SprAssignmentFrozen,
        Method::POST,
        "/projects/demo/workitems",
        "sprint",
    ),
    (
        Code::SprAssignmentFrozen,
        Method::PATCH,
        "/projects/demo/workitems/10",
        "sprint",
    ),
    (
        Code::RelAssignmentFrozen,
        Method::POST,
        "/projects/demo/workitems",
        "release",
    ),
    (
        Code::RelAssignmentFrozen,
        Method::PATCH,
        "/projects/demo/workitems/10",
        "release",
    ),
    (
        Code::WiAssigneeIneligible,
        Method::POST,
        "/projects/demo/workitems/bulk",
        "assignee",
    ),
    (
        Code::TagNameConflict,
        Method::POST,
        "/projects/demo/workitems/bulk",
        "add_tags",
    ),
    (
        Code::WiAssigneeIneligible,
        Method::POST,
        "/projects/demo/workitems",
        "assignee",
    ),
    (
        Code::WiAssigneeIneligible,
        Method::PATCH,
        "/projects/demo/workitems/10",
        "assignee",
    ),
    (
        Code::RelDateInFuture,
        Method::POST,
        "/projects/demo/releases/1/release",
        "releaseddt",
    ),
];

/// Every write route refused with every code of [`FIELD_BOUND`] (a requirement attached): the
/// listed pairs render one entry on the listed field, every other pair stays a general error
/// without a list; the status and the alert's `data-code` are the refusal's.
#[tokio::test]
async fn field_bound_refusals_are_one_field_entry_on_their_routes_only() {
    let mut codes: Vec<Code> = Vec::new();
    for row in FIELD_BOUND {
        if !codes.contains(&row.0) {
            codes.push(row.0);
        }
    }
    let mut seen = 0;
    for route in write_routes() {
        if route.form == PHOTO {
            continue;
        }
        for &code in &codes {
            let app = App::scripted();
            let what = format!("{code} {} {}", route.method, route.path);
            (route.fail)(
                &app.services,
                error(ErrorKind::Conflict, code).with_requirement("FR-TEST-001"),
            );
            let response = app.send(write_request(&route)).await;
            assert_eq!(response.status, StatusCode::CONFLICT, "{what}");
            let text = response.text();
            assert!(
                text.contains(&format!(
                    "data-status=\"409\" data-code=\"{code}\" data-requirement=\"FR-TEST-001\""
                )),
                "{what}: {text}"
            );
            assert!(
                text.contains("Could not make this change"),
                "{what}: {text}"
            );
            let want = FIELD_BOUND
                .iter()
                .find(|(c, m, p, _)| *c == code && *m == route.method && *p == route.path)
                .map(|row| row.3);
            if let Some(field) = want {
                seen += 1;
                assert_eq!(
                    field_entries(text),
                    [(field.to_owned(), code.to_string(), "FR-TEST-001".to_owned())],
                    "{what}"
                );
                assert!(
                    text.contains("Some values were not accepted. Correct them and try again."),
                    "{what}: {text}"
                );
            } else {
                assert!(field_entries(text).is_empty(), "{what}: {text}");
                assert!(
                    !text.contains("Some values were not accepted"),
                    "{what}: {text}"
                );
            }
        }
    }
    assert_eq!(
        seen,
        FIELD_BOUND.len(),
        "every field-bound row was exercised"
    );
}

/// The entry's message is the code's business-rule message; `DUPLICATE` on `POST
/// /admin/projects` names the project (architecture.md Error messages).
#[tokio::test]
async fn field_bound_entries_carry_the_business_rule_message() {
    let cases: &[(Code, Method, &str, &str)] = &[
        (
            Code::TagDuplicate,
            Method::POST,
            "/projects/demo/tags",
            "A tag with this name and value already exists in this project.",
        ),
        (
            Code::Duplicate,
            Method::POST,
            "/admin/projects",
            "A project with this name already exists.",
        ),
        (
            Code::WiSelfBlock,
            Method::PUT,
            "/projects/demo/workitems/12/blocks/10",
            "A Work Item cannot block itself.",
        ),
    ];
    for (code, method, path, message) in cases {
        let app = App::scripted();
        let failing = write_routes()
            .into_iter()
            .find(|r| r.method == *method && r.path == *path)
            .expect("a write route");
        (failing.fail)(&app.services, error(ErrorKind::Conflict, *code));
        let response = app.send(write_request(&failing)).await;
        let text = response.text();
        assert!(
            text.contains(&format!("<span class=\"message\">{message}</span>")),
            "{code}: {text}"
        );
        assert!(
            !text.contains("The operation was refused."),
            "{code}: {text}"
        );
    }
}

#[tokio::test]
async fn logout_expires_the_session_cookie_and_redirects_with_303() {
    let app = App::scripted();
    let response = app
        .send(
            Req::new(Method::POST, "/auth/logout")
                .session()
                .origin()
                .form(format!("csrf_token={CSRF}")),
        )
        .await;
    assert_eq!(response.status, StatusCode::SEE_OTHER);
    assert_eq!(response.header("location"), Some("/"));
    assert!(response.body.is_empty());
    assert_csp(&response, "logout");
    // The remembered project survives the logout (security.md, Remembered-project cookie).
    assert_eq!(response.set_cookie("__Host-planner_project"), None);
    let cookie = response
        .set_cookie("__Host-planner_session")
        .expect("the session cookie is expired");
    assert_eq!(cookie_value(cookie), "");
    let attributes = cookie_attributes(cookie);
    for attribute in ["httponly", "secure", "samesite=lax", "path=/", "max-age=0"] {
        assert!(
            attributes.iter().any(|a| a == attribute),
            "{attribute}: {cookie}"
        );
    }
    assert!(
        !attributes.iter().any(|a| a.starts_with("domain")),
        "{cookie}"
    );
    assert_eq!(
        app.services.authentication().logout.calls(),
        vec![(session_caller(),)]
    );
    assert_eq!(
        app.services
            .authentication()
            .authenticate_session_write
            .calls(),
        vec![(Some(SESSION.to_owned()), Some(CSRF.to_owned()))]
    );
}

// ---------------------------------------------------------------------------------------------
// Blocking links carry `shown` (#108; web-api.md WEBSITE routes, Blocking-link requests)
//
// Written against the specification of 2026-12-02 while #108 is implemented by another
// agent: these tests fail on a tree without that implementation.
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn blocking_link_answers_the_links_of_the_work_item_shown() {
    // (method, uri, form, shown)
    let cases: &[(Method, &str, &str, u32)] = &[
        (
            Method::PUT,
            "/projects/demo/workitems/12/blocks/10",
            "shown=12",
            12,
        ),
        (
            Method::PUT,
            "/projects/demo/workitems/12/blocks/10",
            "shown=10",
            10,
        ),
        (
            Method::PUT,
            "/projects/demo/workitems/12/blocks/10?shown=10",
            "",
            10,
        ),
        (
            Method::DELETE,
            "/projects/demo/workitems/12/blocks/10?shown=12",
            "",
            12,
        ),
        (
            Method::DELETE,
            "/projects/demo/workitems/12/blocks/10?shown=10",
            "",
            10,
        ),
    ];
    for (method, uri, form, shown) in cases {
        let app = App::scripted();
        let mut request = Req::new(method.clone(), uri)
            .web_write()
            .header("x-csrf-token", CSRF);
        if *method != Method::DELETE {
            request = request.form(*form);
        }
        let response = app.send(request).await;
        let what = format!("{method} {uri} {form}");
        assert_html(&response, StatusCode::OK, &what);
        assert!(!response.is_page(), "{what}");
        let wi = app.services.work_items();
        let link_calls = if *method == Method::PUT {
            wi.add_blocking.calls()
        } else {
            wi.remove_blocking.calls()
        };
        assert_eq!(link_calls.len(), 1, "{what}");
        assert_eq!((link_calls[0].2, link_calls[0].3), (12, 10), "{what}");
        let reads: Vec<u32> = wi.work_item_page.calls().iter().map(|c| c.2).collect();
        assert_eq!(
            reads,
            vec![*shown],
            "{what}: the fragment of the Work Item shown"
        );
    }
}

#[tokio::test]
async fn blocking_link_without_a_valid_shown_is_invalid_request_without_the_operation() {
    let cases: &[(Method, &str, &str)] = &[
        (Method::PUT, "/projects/demo/workitems/12/blocks/10", ""),
        (
            Method::PUT,
            "/projects/demo/workitems/12/blocks/10",
            "shown=99",
        ),
        (
            Method::PUT,
            "/projects/demo/workitems/12/blocks/10",
            "shown=abc",
        ),
        (Method::DELETE, "/projects/demo/workitems/12/blocks/10", ""),
        (
            Method::DELETE,
            "/projects/demo/workitems/12/blocks/10?shown=7",
            "",
        ),
    ];
    for (method, uri, form) in cases {
        let app = App::scripted();
        let mut request = Req::new(method.clone(), uri)
            .web_write()
            .header("x-csrf-token", CSRF);
        if *method != Method::DELETE {
            request = request.form(*form);
        }
        let response = app.send(request).await;
        let what = format!("{method} {uri} {form}");
        assert_html(&response, StatusCode::BAD_REQUEST, &what);
        assert!(response.text().contains("INVALID_REQUEST"), "{what}");
        assert_eq!(response.header("hx-retarget"), Some("#errors"), "{what}");
        assert_no_operation(&app.services, &what);
    }
}

// ---------------------------------------------------------------------------------------------
// CSRF (security.md CSRF; P4)
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn a_write_without_the_public_origin_is_csrf_rejected_without_a_service_call() {
    let origins: &[Option<&str>] = &[
        None,
        Some("https://evil.example"),
        Some("null"),
        Some("http://planner.example"),
        Some("https://planner.example:8443"),
        Some("https://planner.example.evil.example"),
    ];
    for origin in origins {
        for htmx in [true, false] {
            let app = App::scripted();
            let mut request = Req::new(Method::POST, "/projects/demo/members")
                .session()
                .form(format!("user=3&role=member&csrf_token={CSRF}"));
            if let Some(origin) = origin {
                request = request.header("origin", origin);
            }
            if htmx {
                request = request.htmx();
            }
            let response = app.send(request).await;
            let what = format!("Origin {origin:?}, htmx {htmx}");
            assert_html(&response, StatusCode::FORBIDDEN, &what);
            assert!(response.text().contains("CSRF_REJECTED"), "{what}");
            assert_eq!(response.is_page(), !htmx, "{what}");
            assert_eq!(
                app.services.authentication().calls(),
                Vec::<&str>::new(),
                "{what}: refused before the session lookup"
            );
            assert_no_operation(&app.services, &what);
        }
    }
    // Two Origin headers.
    let app = App::scripted();
    let response = app
        .send(
            Req::new(Method::DELETE, "/projects/demo/members/3")
                .web_write()
                .header("origin", ORIGIN),
        )
        .await;
    assert_eq!(response.status, StatusCode::FORBIDDEN);
    // The default port is part of the same origin (RFC 6454).
    let app = App::scripted();
    let response = app
        .send(
            Req::new(Method::DELETE, "/projects/demo/members/3")
                .session()
                .htmx()
                .header("origin", "https://planner.example:443"),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK);
}

#[tokio::test]
async fn the_csrf_token_is_handed_to_the_authentication_unit() {
    let session = Some(SESSION.to_owned());
    // (request, token handed over)
    let cases: Vec<(Req, Option<&str>)> = vec![
        // The form field.
        (
            Req::new(Method::POST, "/projects/demo/members")
                .web_write()
                .form("user=3&role=member&csrf_token=FIELD"),
            Some("FIELD"),
        ),
        // The header wins over the field.
        (
            Req::new(Method::POST, "/projects/demo/members")
                .web_write()
                .header("x-csrf-token", "HEADER")
                .form("user=3&role=member&csrf_token=FIELD"),
            Some("HEADER"),
        ),
        // Neither.
        (
            Req::new(Method::PATCH, "/projects/demo")
                .web_write()
                .form("desc=x"),
            None,
        ),
        // DELETE: the header only.
        (
            Req::new(Method::DELETE, "/projects/demo/members/3")
                .web_write()
                .header("x-csrf-token", "HEADER"),
            Some("HEADER"),
        ),
        // The photo upload: the multipart field.
        (
            Req::new(Method::PUT, "/profile/photo")
                .web_write()
                .photo(b"RIFF....WEBP", Some("MULTIPART")),
            Some("MULTIPART"),
        ),
    ];
    // One in the query string is not read, and is a parameter that the route does not have.
    let app = App::scripted();
    let in_query = "/projects/demo/members/3?csrf_token=QUERY";
    let response = app
        .send(Req::new(Method::DELETE, in_query).web_write())
        .await;
    assert_eq!(response.status, StatusCode::BAD_REQUEST);
    let asked = app
        .services
        .authentication()
        .authenticate_session_write
        .calls();
    assert_eq!(asked[0].1, None);
    assert_no_operation(&app.services, in_query);
    for (request, token) in cases {
        let app = App::scripted();
        let response = app.send(request).await;
        assert!(response.status.is_success(), "{}", response.text());
        assert_eq!(
            app.services
                .authentication()
                .authenticate_session_write
                .calls(),
            vec![(session.clone(), token.map(str::to_owned))]
        );
        assert_eq!(
            app.services
                .authentication()
                .authenticate_session
                .call_count(),
            0,
            "a write authenticates with the CSRF token"
        );
    }
}

#[tokio::test]
async fn a_csrf_token_refused_by_the_unit_is_403_without_the_operation() {
    let app = App::scripted();
    app.services
        .authentication()
        .authenticate_session_write
        .push_err(error(ErrorKind::Forbidden, Code::CsrfRejected));
    let response = app
        .send(
            Req::new(Method::POST, "/projects/demo/members")
                .web_write()
                .form("user=3&role=member&csrf_token=WRONG"),
        )
        .await;
    assert_html(&response, StatusCode::FORBIDDEN, "token refused");
    assert!(response.text().contains("CSRF_REJECTED"));
    assert_no_operation(&app.services, "");
}

// ---------------------------------------------------------------------------------------------
// Unauthenticated requests (security.md WEBSITE sessions)
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn a_plain_request_without_session_gets_401_and_the_login_page() {
    for (request, cookie) in [
        (Req::get("/projects"), None),
        (
            Req::get("/projects/demo/workitems").session(),
            Some(SESSION),
        ),
        (Req::get("/profile"), None),
    ] {
        let app = App::bare();
        app.services
            .authentication()
            .authenticate_session
            .push_ok(None);
        let response = app.send(request).await;
        assert_html(&response, StatusCode::UNAUTHORIZED, "no session");
        assert_eq!(response.header("www-authenticate"), Some(SESSION_CHALLENGE));
        assert!(response.is_page());
        assert!(
            response.text().contains("href=\"/auth/login\""),
            "{}",
            response.text()
        );
        assert_eq!(
            app.services.authentication().authenticate_session.calls(),
            vec![(cookie.map(str::to_owned),)]
        );
        assert_no_operation(&app.services, "");
    }
    // A write without a valid session, after P4.
    let app = App::bare();
    app.services
        .authentication()
        .authenticate_session_write
        .push_ok(None);
    let response = app
        .send(
            Req::new(Method::PATCH, "/projects/demo")
                .origin()
                .form("desc=x"),
        )
        .await;
    assert_html(&response, StatusCode::UNAUTHORIZED, "write without session");
    assert_eq!(response.header("www-authenticate"), Some(SESSION_CHALLENGE));
    assert_no_operation(&app.services, "");
}

#[tokio::test]
async fn an_htmx_request_without_session_is_redirected_to_a_same_origin_path() {
    // (HX-Current-URL, HX-Redirect)
    let cases: &[(Option<&str>, &str)] = &[
        (
            Some("https://planner.example/projects/demo/workitems?sprint=2"),
            "/projects/demo/workitems?sprint=2",
        ),
        (Some("https://PLANNER.example:443/profile#top"), "/profile"),
        (Some("https://evil.example/projects"), "/"),
        (Some("http://planner.example/projects"), "/"),
        (Some("https://planner.example//evil.example/x"), "/"),
        (Some("https://planner.example/\\evil.example"), "/"),
        (Some("/projects"), "/"),
        (None, "/"),
    ];
    for (current, target) in cases {
        let app = App::bare();
        app.services
            .authentication()
            .authenticate_session
            .push_ok(None);
        let mut request = Req::get("/projects/demo/workitems?page=5").htmx();
        if let Some(current) = current {
            request = request.header("hx-current-url", current);
        }
        let response = app.send(request).await;
        assert_eq!(response.status, StatusCode::OK, "{current:?}");
        assert_eq!(response.header("hx-redirect"), Some(*target), "{current:?}");
        assert!(response.body.is_empty(), "{current:?}");
        assert_csp(&response, "htmx redirect");
        assert_no_operation(&app.services, "");
    }
}

#[tokio::test]
async fn a_token_caller_cannot_use_the_website() {
    // W5, FR-AUTH-024: the WEBSITE authenticates with the session cookie only.
    for (method, path) in [
        (Method::GET, "/tokens"),
        (Method::GET, "/admin/users"),
        (Method::GET, "/profile"),
    ] {
        let app = App::bare();
        app.services
            .authentication()
            .authenticate_session
            .push_ok(None);
        let response = app.send(Req::new(method, path).bearer()).await;
        assert_eq!(response.status, StatusCode::UNAUTHORIZED, "{path}");
        assert_eq!(response.header("www-authenticate"), Some(SESSION_CHALLENGE));
        assert_eq!(
            app.services
                .authentication()
                .authenticate_token
                .call_count(),
            0,
            "{path}"
        );
        assert_no_operation(&app.services, "");
    }
}

// ---------------------------------------------------------------------------------------------
// Login, callback and cookies (security.md OIDC login, Pre-login cookie; P8)
// ---------------------------------------------------------------------------------------------

/// The prelogin payload the fake Identity unit returns.
const PRELOGIN: &str = "state=s1;nonce=n1;verifier=v1;exp=1800000000";

/// Starts a login on `app` and returns the sealed pre-login cookie value.
async fn login(app: &App) -> String {
    app.services.identity().login_start.push_ok(LoginRedirect {
        authorization_url: "https://idp.example/authorize?state=s1".to_owned(),
        prelogin: PRELOGIN.to_owned(),
        max_age: 321,
    });
    let response = app.send(Req::get("/auth/login")).await;
    assert_eq!(
        response.status,
        StatusCode::SEE_OTHER,
        "{}",
        response.text()
    );
    assert_eq!(
        response.header("location"),
        Some("https://idp.example/authorize?state=s1")
    );
    assert_csp(&response, "login");
    let cookie = response
        .set_cookie("__Host-planner_login")
        .expect("the pre-login cookie");
    let attributes = cookie_attributes(cookie);
    for attribute in [
        "httponly",
        "secure",
        "samesite=lax",
        "path=/",
        // As the Identity unit gives it.
        "max-age=321",
    ] {
        assert!(
            attributes.iter().any(|a| a == attribute),
            "{attribute}: {cookie}"
        );
    }
    assert!(
        !attributes.iter().any(|a| a.starts_with("domain")),
        "{cookie}"
    );
    let value = cookie_value(cookie).to_owned();
    assert!(
        !value.contains("verifier"),
        "the payload is encrypted: {value}"
    );
    value
}

/// Sends the callback with the pre-login cookie `cookie` and returns the response and the
/// input the Identity unit received.
async fn callback(app: &App, cookie: Option<&str>) -> (Resp, LoginCallbackInput) {
    app.services
        .identity()
        .login_callback
        .push_ok(LoginSession {
            session_id: "new-session-id".to_owned(),
            max_age: 604_800,
            return_to: None,
        });
    let mut request = Req::get("/auth/callback?state=s1&code=c1");
    if let Some(cookie) = cookie {
        request = request.header("cookie", &format!("__Host-planner_login={cookie}"));
    }
    let response = app.send(request).await;
    let input = app
        .services
        .identity()
        .login_callback
        .calls()
        .pop()
        .expect("the callback reached the Identity unit")
        .0;
    (response, input)
}

#[tokio::test]
async fn the_login_round_trip_seals_and_unseals_the_pre_login_cookie() {
    let app = App::bare();
    let sealed = login(&app).await;
    let (response, input) = callback(&app, Some(&sealed)).await;
    assert_eq!(
        input,
        LoginCallbackInput {
            prelogin: Some(PRELOGIN.to_owned()),
            state: Some("s1".to_owned()),
            code: Some("c1".to_owned()),
            error: None,
        }
    );
    assert_eq!(response.status, StatusCode::SEE_OTHER);
    assert_eq!(response.header("location"), Some("/"));
    assert_csp(&response, "callback");
    // The session cookie: P8 attributes, Max-Age the remaining absolute lifetime.
    let session = response
        .set_cookie("__Host-planner_session")
        .expect("the session cookie");
    assert_eq!(cookie_value(session), "new-session-id");
    let attributes = cookie_attributes(session);
    for attribute in [
        "httponly",
        "secure",
        "samesite=lax",
        "path=/",
        "max-age=604800",
    ] {
        assert!(
            attributes.iter().any(|a| a == attribute),
            "{attribute}: {session}"
        );
    }
    assert!(
        !attributes.iter().any(|a| a.starts_with("domain")),
        "{session}"
    );
    // The pre-login cookie is expired, with its attributes kept.
    let expired = response
        .set_cookie("__Host-planner_login")
        .expect("the pre-login cookie is expired");
    assert_eq!(cookie_value(expired), "");
    let attributes = cookie_attributes(expired);
    for attribute in ["httponly", "secure", "samesite=lax", "path=/", "max-age=0"] {
        assert!(
            attributes.iter().any(|a| a == attribute),
            "{attribute}: {expired}"
        );
    }
}

#[tokio::test]
async fn a_tampered_or_absent_pre_login_cookie_is_passed_as_absent() {
    let app = App::bare();
    let sealed = login(&app).await;
    let mut tampered = sealed.into_bytes();
    let last = tampered.len() - 2;
    tampered[last] = if tampered[last] == b'A' { b'B' } else { b'A' };
    let tampered = String::from_utf8(tampered).expect("ASCII");
    let (_, input) = callback(&app, Some(&tampered)).await;
    assert_eq!(input.prelogin, None);
    let (_, input) = callback(&app, None).await;
    assert_eq!(input.prelogin, None);
    let (_, input) = callback(&app, Some(PRELOGIN)).await;
    assert_eq!(input.prelogin, None, "an unsealed value is not believed");
}

#[tokio::test]
async fn the_previous_cookie_key_still_decrypts() {
    let old = App::build(
        FakeServices::new(),
        &RateLimitConfig::default(),
        key(1),
        None,
    );
    let sealed = login(&old).await;
    // Rotated: key 2 current, key 1 previous.
    let rotated = App::build(
        FakeServices::new(),
        &RateLimitConfig::default(),
        key(2),
        Some(key(1)),
    );
    let (_, input) = callback(&rotated, Some(&sealed)).await;
    assert_eq!(input.prelogin.as_deref(), Some(PRELOGIN));
    // Without the previous key the cookie is absent.
    let fresh = App::build(
        FakeServices::new(),
        &RateLimitConfig::default(),
        key(2),
        None,
    );
    let (_, input) = callback(&fresh, Some(&sealed)).await;
    assert_eq!(input.prelogin, None);
}

#[tokio::test]
async fn a_refused_callback_renders_the_error_page_and_expires_the_pre_login_cookie() {
    // An expired payload, a state mismatch and the like are the Identity unit's refusals.
    for (kind, code, status) in [
        (
            ErrorKind::Validation,
            Code::AuthLoginInvalid,
            StatusCode::BAD_REQUEST,
        ),
        (
            ErrorKind::Forbidden,
            Code::IdnDeactivated,
            StatusCode::FORBIDDEN,
        ),
        (
            ErrorKind::Unavailable,
            Code::AuthIdpUnavailable,
            StatusCode::SERVICE_UNAVAILABLE,
        ),
    ] {
        let app = App::bare();
        let sealed = login(&app).await;
        app.services
            .identity()
            .login_callback
            .push_err(error(kind, code));
        let response = app
            .send(
                Req::get("/auth/callback?state=s1&error=access_denied")
                    .header("cookie", &format!("__Host-planner_login={sealed}")),
            )
            .await;
        assert_html(&response, status, code.as_str());
        assert!(response.is_page());
        assert!(response.text().contains(code.as_str()));
        let expired = response
            .set_cookie("__Host-planner_login")
            .expect("the pre-login cookie is expired");
        assert!(cookie_attributes(expired).iter().any(|a| a == "max-age=0"));
        assert!(response.set_cookie("__Host-planner_session").is_none());
    }
    // A refused login start.
    let app = App::bare();
    app.services
        .identity()
        .login_start
        .push_err(error(ErrorKind::Unavailable, Code::AuthIdpUnavailable));
    let response = app.send(Req::get("/auth/login")).await;
    assert_html(&response, StatusCode::SERVICE_UNAVAILABLE, "login start");
    assert!(response.set_cookie("__Host-planner_login").is_none());
}

#[tokio::test]
async fn the_login_bucket_refuses_login_and_callback() {
    let app = App::build(FakeServices::new(), &burst_one(true), key(1), None);
    login(&app).await;
    let response = app.send(Req::get("/auth/callback?state=s1&code=c1")).await;
    assert_html(
        &response,
        StatusCode::TOO_MANY_REQUESTS,
        "callback after login",
    );
    assert!(response.header("retry-after").is_some());
    assert!(response.text().contains("RATE_LIMITED"));
    assert_eq!(app.services.identity().login_callback.call_count(), 0);
}

// ---------------------------------------------------------------------------------------------
// Errors: error page and fragment (W7 Refusals)
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn an_error_without_htmx_is_the_error_page_with_its_status() {
    let app = App::scripted();
    app.services
        .projects()
        .get_settings
        .push_err(error(ErrorKind::NotFound, Code::NotFound).with_requirement("FR-PRJ-010"));
    let response = app.send(Req::get("/projects/demo").session()).await;
    assert_html(&response, StatusCode::NOT_FOUND, "error page");
    assert!(response.is_page(), "error.html is a full page");
    let text = response.text();
    for part in [
        "NOT_FOUND",
        "FR-PRJ-010",
        "<h3 class=\"alert-heading\">Not found</h3>",
        "This item was not found. It may have been deleted, or you may not have access to it.",
    ] {
        assert!(text.contains(part), "{part}: {text}");
    }
    assert!(!text.contains("The operation was refused."), "{text}");
    assert!(text.contains(response.header("x-request-id").expect("id")));

    // The same refusal on an htmx request: the fragment, retargeted.
    app.services
        .projects()
        .get_settings
        .push_err(error(ErrorKind::NotFound, Code::NotFound));
    let response = app.send(Req::get("/projects/demo").session().htmx()).await;
    assert_html(&response, StatusCode::NOT_FOUND, "error fragment");
    assert!(!response.is_page());
    assert_eq!(response.header("hx-retarget"), Some("#errors"));
    assert_eq!(response.header("hx-reswap"), Some("innerHTML"));
}

/// web-api.md WEBSITE routes, Refusals: the error page is "the layout with the error fragment
/// in `#errors`", the fixed error area of every page.
#[tokio::test]
async fn the_error_page_puts_the_error_fragment_in_the_errors_area() {
    let app = App::scripted();
    app.services
        .projects()
        .get_settings
        .push_err(error(ErrorKind::NotFound, Code::NotFound));
    let response = app.send(Req::get("/projects/demo").session()).await;
    assert_eq!(response.status, StatusCode::NOT_FOUND);
    let text = response.text();
    let area = text.find("id=\"errors\"").expect("the layout's error area");
    let fragment = text.find("NOT_FOUND").expect("the error fragment");
    assert!(
        area < fragment,
        "the error fragment is inside #errors: {text}"
    );
    assert_eq!(text.matches("id=\"errors\"").count(), 1, "one error area");
    let inside = text
        .split_once("<div id=\"errors\">")
        .map(|(_, rest)| rest.trim_start())
        .expect("the layout's error area");
    assert!(
        inside.starts_with(
            "<div class=\"alert alert-danger\" role=\"alert\" data-status=\"404\" data-code=\"NOT_FOUND\">"
        ),
        "the error fragment is the content of the layout's error area: {text}"
    );
}

#[tokio::test]
async fn website_refusals_take_the_status_mapping() {
    // (kind, code, status, Retry-After)
    let rows: &[(ErrorKind, Code, u16, Option<&str>)] = &[
        (ErrorKind::Conflict, Code::ReferenceNotFound, 422, None),
        (ErrorKind::Forbidden, Code::Forbidden, 403, None),
        (ErrorKind::Conflict, Code::SprAlreadyActive, 409, None),
        (ErrorKind::Unavailable, Code::RetryExhausted, 503, Some("1")),
        (ErrorKind::Unavailable, Code::PoolExhausted, 503, Some("1")),
        (ErrorKind::Internal, Code::Internal, 500, None),
    ];
    for &(kind, code, status, retry_after) in rows {
        for htmx in [false, true] {
            let app = App::scripted();
            app.services
                .sprints()
                .activate_sprint
                .push_err(error(kind, code));
            let mut request = Req::new(Method::POST, "/projects/demo/sprints/3/activate")
                .session()
                .origin()
                .form(format!("csrf_token={CSRF}"));
            if htmx {
                request = request.htmx();
            }
            let response = app.send(request).await;
            let what = format!("{code}, htmx {htmx}");
            assert_eq!(response.status.as_u16(), status, "{what}");
            assert_eq!(response.header("retry-after"), retry_after, "{what}");
            assert_eq!(response.is_page(), !htmx, "{what}");
            assert!(response.text().contains(code.as_str()), "{what}");
            assert_csp(&response, &what);
        }
    }
}

#[tokio::test]
async fn validation_errors_show_each_refused_field() {
    let app = App::scripted();
    app.services
        .sprints()
        .create_sprint
        .push_err(BusinessError::validation(
            "The Sprint is not valid.",
            vec![FieldError::new(
                "enddt",
                FieldCode::EndBeforeStart,
                "FR-SPR-017",
            )],
        ));
    let response = app
        .send(
            Req::new(Method::POST, "/projects/demo/sprints")
                .web_write()
                .form("name=S&startdt=2026-12-14&enddt=2026-12-01"),
        )
        .await;
    assert_html(&response, StatusCode::BAD_REQUEST, "validation");
    let text = response.text();
    for part in [
        "VALIDATION_FAILED",
        "enddt",
        "FR-SPR-017",
        "Check your input",
        "Some values were not accepted. Correct them and try again.",
        "The end date must be on or after the start date.",
    ] {
        assert!(text.contains(part), "{part}: {text}");
    }
    assert!(!text.contains("The Sprint is not valid."), "{text}");
}

#[tokio::test]
async fn a_number_field_that_does_not_parse_is_invalid_request() {
    // P6: `page` is a number (web-api.md List pages, Malformed).
    for htmx in [false, true] {
        let app = App::scripted();
        let mut request = Req::get("/admin/projects?page=abc").session();
        if htmx {
            request = request.htmx();
        }
        let response = app.send(request).await;
        assert_html(&response, StatusCode::BAD_REQUEST, "page=abc");
        assert_eq!(response.is_page(), !htmx);
        assert!(response.text().contains("INVALID_REQUEST"));
        assert_no_operation(&app.services, "");
    }
    // A list page without a filter takes no name it does not have (D24 of the layer audit), an `offset` included, and
    // none twice; without a `limit` it gives none: the default is the business layer's.
    for query in ["offset=10", "bogus=1", "page=1&page=2", "limit=1&limit=2"] {
        let app = App::scripted();
        let response = app
            .send(Req::get(&format!("/tokens?{query}")).session())
            .await;
        assert_html(&response, StatusCode::BAD_REQUEST, query);
        assert!(response.text().contains("INVALID_REQUEST"), "{query}");
        assert_no_operation(&app.services, query);
    }
    let app = App::scripted();
    app.send(Req::get("/tokens").session()).await;
    assert_eq!(
        app.services.authentication().list_tokens.calls()[0].1.limit,
        None
    );
}

/// D24 of the layer audit: a form with a field that the route does not have, or with one that takes
/// one value given twice, is refused as the WEB API refuses the same body, with no operation; the
/// token of the form is no field of it.
#[tokio::test]
async fn a_form_with_an_unknown_or_a_repeated_field_is_invalid_request() {
    for (method, uri, form) in [
        (
            Method::POST,
            "/projects/demo/workitems",
            "kind=task&title=T&bogus=1",
        ),
        (
            Method::POST,
            "/projects/demo/workitems",
            "kind=task&title=T&title=U",
        ),
        (
            Method::PATCH,
            "/projects/demo/workitems/10",
            "parent=1&parent=2",
        ),
        (Method::PATCH, "/projects/demo", "desc=D&name=other"),
        (
            Method::POST,
            "/projects/demo/members",
            "user=3&user=4&role=member",
        ),
        (Method::POST, "/projects/demo/tags", "name=a&colour=red"),
        (Method::POST, "/projects/demo/sprints", "name=S&name=T"),
        (
            Method::POST,
            "/projects/demo/boards/1/moves",
            "wiid=10&to=2&to=3",
        ),
        (
            Method::PATCH,
            "/projects/demo/boards/1/columns/2",
            "wip_limit=5&wip_limit=6",
        ),
        (Method::POST, "/admin/projects", "name=a&owner=1&bogus=1"),
    ] {
        let app = App::scripted();
        let response = app.send(Req::new(method, uri).web_write().form(form)).await;
        let what = format!("{uri} {form}");
        assert_html(&response, StatusCode::BAD_REQUEST, &what);
        assert!(response.text().contains("INVALID_REQUEST"), "{what}");
        assert_no_operation(&app.services, &what);
    }
    let app = App::scripted();
    let response = app
        .send(
            Req::new(Method::POST, "/projects/demo/tags")
                .web_write()
                .form(format!("csrf_token={CSRF}&name=a")),
        )
        .await;
    assert!(response.status.is_success(), "{}", response.text());
}

/// One field entry of an error fragment: `(data-field, data-code, data-requirement)`.
type Entry = (String, String, String);

/// The entries of each field of an error fragment, in order.
fn field_entries(html: &str) -> Vec<Entry> {
    let value = |item: &str, name: &str| {
        item.split_once(&format!("{name}=\""))
            .and_then(|(_, rest)| rest.split_once('"'))
            .map_or_else(String::new, |(value, _)| value.to_owned())
    };
    html.split("<li ")
        .skip(1)
        .map(|item| {
            (
                value(item, "data-field"),
                value(item, "data-code"),
                value(item, "data-requirement"),
            )
        })
        .collect()
}

/// FR-PLT-034, FR-PLT-036 (web-api.md, Field numbers): the numbers of a form reach the business layer
/// as given, whatever they are; its refusal is shown beside each field, retargeted to `#errors` on an
/// htmx request.
#[tokio::test]
async fn the_numbers_of_a_form_are_the_business_layers_to_refuse() {
    let app = App::scripted();
    app.send(
        Req::new(Method::POST, "/projects/demo/workitems")
            .web_write()
            .form("kind=task&title=T&parent=ten&sprint=%201x%20&release=-1&tag=1&tag=two&tag="),
    )
    .await;
    let input = app.services.work_items().create_work_item.calls()[0]
        .2
        .clone();
    assert_eq!(
        (
            input.parent.as_deref(),
            input.sprint.as_deref(),
            input.release.as_deref()
        ),
        (Some("ten"), Some(" 1x "), Some("-1"))
    );
    assert_eq!(input.tags, ["1", "two", ""]);
    let app = App::scripted();
    app.send(
        Req::new(Method::POST, "/admin/projects")
            .web_write()
            .form("name=zzx&owner=1&owner=a"),
    )
    .await;
    assert_eq!(
        app.services.projects().create_project.calls()[0].1.owners,
        ["1", "a"]
    );
    let app = App::scripted();
    app.send(
        Req::new(Method::PATCH, "/projects/demo/boards/1")
            .web_write()
            .form("name=B&tag=x&base=1&base_name=B&base_tag=y"),
    )
    .await;
    let patch = app.services.boards().update_board.calls()[0].3.clone();
    assert_eq!(patch.tags, Some(vec!["x".to_owned()]));
    assert_eq!(
        patch.base.flatten().expect("base").tags,
        Some(vec!["y".to_owned()])
    );
    let app = App::scripted();
    app.send(
        Req::new(Method::PUT, "/projects/demo/boards/1/columns/2/place")
            .web_write()
            .form("anchor=x&place=after"),
    )
    .await;
    assert_eq!(
        app.services.boards().place_column.calls()[0]
            .4
            .anchor
            .as_deref(),
        Some("x")
    );
}

/// The refusal of those numbers: one entry for each field.
#[tokio::test]
async fn the_refusal_of_the_numbers_of_a_form_names_each_field() {
    let entries = [
        ("wiid", "UC-KBN-001"),
        ("from", "UC-KBN-001"),
        ("to", "UC-KBN-001"),
        ("anchor", "FR-KBN-026"),
    ];
    for htmx in [false, true] {
        let app = App::scripted();
        app.services
            .boards()
            .move_card
            .push_err(BusinessError::validation(
                "One or more fields are invalid.",
                entries
                    .iter()
                    .map(|(field, requirement)| {
                        FieldError::new(*field, FieldCode::Malformed, requirement)
                    })
                    .collect(),
            ));
        let mut request = Req::new(Method::POST, "/projects/demo/boards/1/moves")
            .session()
            .origin()
            .form("wiid=ten&from=one&to=2.5&anchor=x&place=before");
        if htmx {
            request = request.htmx();
        }
        let response = app.send(request).await;
        assert_html(&response, StatusCode::BAD_REQUEST, "move");
        let input = app.services.boards().move_card.calls()[0].3.clone();
        assert_eq!(
            [input.wiid, input.from, input.to, input.anchor],
            ["ten", "one", "2.5", "x"].map(|text| Some(text.to_owned()))
        );
        let text = response.text();
        assert_eq!(
            field_entries(text),
            entries.map(|(field, requirement)| (
                field.to_owned(),
                "MALFORMED".to_owned(),
                requirement.to_owned()
            ))
        );
        for message in [
            "Enter a Work Item id (a whole number above 0).",
            "Enter a column id (a whole number above 0).",
        ] {
            assert!(text.contains(message), "{message}: {text}");
        }
        assert_eq!(response.is_page(), !htmx);
        if htmx {
            assert_eq!(response.header("hx-retarget"), Some("#errors"));
            assert_eq!(response.header("hx-reswap"), Some("innerHTML"));
        }
    }
}

/// W21, P6: the page parameters of the WEBSITE are its own to refuse; a filter value is the business
/// layer's.
#[tokio::test]
async fn a_page_is_refused_by_the_website_and_a_filter_value_by_business() {
    let app = App::scripted();
    let response = app
        .send(Req::get("/projects/demo/workitems?page=x").session())
        .await;
    assert_html(&response, StatusCode::BAD_REQUEST, "query page");
    assert!(response.text().contains("INVALID_REQUEST"));
    assert_no_operation(&app.services, "query page");
    // A filter value is the business layer's to judge (W21; `parent=x` is its MALFORMED,
    // FR-VIEW-036): passed as given.
    let app = App::scripted();
    app.services
        .work_items()
        .list_work_item_rows
        .push_err(BusinessError::validation(
            "The filter is invalid.",
            vec![FieldError::new("parent", FieldCode::Malformed, "FR-VIEW-036").with_value("x")],
        ));
    let response = app
        .send(Req::get("/projects/demo/workitems?parent=x").session())
        .await;
    assert_html(&response, StatusCode::BAD_REQUEST, "query parent");
    assert!(response.text().contains("data-code=\"VALIDATION_FAILED\""));
    let calls = app.services.work_items().list_work_item_rows.calls();
    assert_eq!(
        calls[0].2.filter.pairs,
        [("parent".to_owned(), "x".to_owned())]
    );
}

#[tokio::test]
async fn a_card_move_form_carries_its_position() {
    // `anchor` and `place` reach the service as sent.
    let app = App::scripted();
    let response = app
        .send(
            Req::new(Method::POST, "/projects/demo/boards/1/moves")
                .web_write()
                .form("wiid=10&from=1&to=2&anchor=11&place=after"),
        )
        .await;
    assert_eq!(
        response.status,
        StatusCode::NO_CONTENT,
        "{}",
        response.text()
    );
    let calls = app.services.boards().move_card.calls();
    let input = &calls[0].3;
    assert_eq!(
        (input.anchor.as_deref(), input.place.as_deref()),
        (Some("11"), Some("after"))
    );
}

#[tokio::test]
async fn a_session_lookup_failure_is_rendered() {
    let app = App::bare();
    app.services
        .authentication()
        .authenticate_session
        .push_err(error(ErrorKind::Unavailable, Code::PoolExhausted));
    let response = app.send(Req::get("/projects").session()).await;
    assert_html(&response, StatusCode::SERVICE_UNAVAILABLE, "session lookup");
    assert_eq!(response.header("retry-after"), Some("1"));
    assert!(response.text().contains("POOL_EXHAUSTED"));
}

// ---------------------------------------------------------------------------------------------
// P2 and P5 on the WEBSITE
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn the_general_bucket_refusal_is_rendered() {
    let app = App::scripted_with_limits(&burst_one(false));
    assert_eq!(
        app.send(Req::get("/projects").session()).await.status,
        StatusCode::OK
    );
    let response = app.send(Req::get("/").session()).await;
    assert_html(&response, StatusCode::TOO_MANY_REQUESTS, "general bucket");
    assert!(response.header("retry-after").is_some());
    assert!(response.is_page());
    assert!(response.text().contains("RATE_LIMITED"));
    let response = app.send(Req::get("/").session().htmx()).await;
    assert_eq!(response.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(response.header("hx-retarget"), Some("#errors"));
}

#[tokio::test]
async fn a_photo_over_its_limit_is_413() {
    // P5: 2,162,688 bytes on the photo routes; one byte more is refused.
    let over = vec![0_u8; photo_len_for_total(2_162_689)];
    for (path, htmx) in [("/profile/photo", true), ("/admin/users/3/photo", false)] {
        let app = App::scripted();
        let mut request = Req::new(Method::PUT, path)
            .session()
            .origin()
            .header("x-csrf-token", CSRF)
            .photo(&over, None);
        if htmx {
            request = request.htmx();
        }
        let response = app.send(request).await;
        assert_html(&response, StatusCode::PAYLOAD_TOO_LARGE, path);
        assert!(response.text().contains("PAYLOAD_TOO_LARGE"), "{path}");
        assert_eq!(response.is_page(), !htmx, "{path}");
        if htmx {
            assert_eq!(response.header("hx-retarget"), Some("#errors"));
        }
        assert_no_operation(&app.services, path);
    }
    // Exactly the limit reaches the Identity unit, which judges the file.
    let at_limit = vec![0_u8; photo_len_for_total(2_162_688)];
    let app = App::scripted();
    let response = app
        .send(
            Req::new(Method::PUT, "/profile/photo")
                .web_write()
                .header("x-csrf-token", CSRF)
                .photo(&at_limit, None),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK, "{}", response.text());
    let calls = app.services.identity().set_own_photo.calls();
    assert_eq!(calls[0].1.content.len(), at_limit.len());
}

#[tokio::test]
async fn a_form_over_one_mebibyte_is_413() {
    let app = App::scripted();
    let body = format!("desc={}", "a".repeat(1_048_577 - "desc=".len()));
    let response = app
        .send(
            Req::new(Method::PATCH, "/projects/demo")
                .web_write()
                .form(body),
        )
        .await;
    assert_html(&response, StatusCode::PAYLOAD_TOO_LARGE, "form");
    assert_eq!(response.header("hx-retarget"), Some("#errors"));
    assert_no_operation(&app.services, "");
}

#[tokio::test(start_paused = true)]
async fn an_incomplete_form_at_30_seconds_is_408() {
    let app = App::scripted();
    let response = app
        .send(
            Req::new(Method::PATCH, "/projects/demo")
                .session()
                .origin()
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::new(PendingBody)),
        )
        .await;
    assert_html(&response, StatusCode::REQUEST_TIMEOUT, "408");
    assert!(response.is_page());
    assert!(response.text().contains("REQUEST_TIMEOUT"));
    assert_eq!(response.header("retry-after"), None);
    assert_no_operation(&app.services, "");
}

#[tokio::test(start_paused = true)]
async fn a_page_not_ready_at_30_seconds_is_503() {
    let app = App::build(
        SlowServices::new(Duration::from_secs(31)),
        &RateLimitConfig::default(),
        key(1),
        None,
    );
    for htmx in [false, true] {
        let mut request = Req::get("/projects").session();
        if htmx {
            request = request.htmx();
        }
        let response = app.send(request).await;
        assert_html(&response, StatusCode::SERVICE_UNAVAILABLE, "503");
        assert!(response.text().contains("PROCESSING_TIMEOUT"));
        assert_eq!(response.header("retry-after"), None);
        assert_eq!(response.is_page(), !htmx);
        if htmx {
            assert_eq!(response.header("hx-retarget"), Some("#errors"));
        }
    }
}

// ---------------------------------------------------------------------------------------------
// SE7 on every response
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn every_website_response_carries_the_csp_header() {
    let app = App::scripted();
    app.services.maintenance().readiness.push_ok(true);
    let css = planner_web::assets::asset_url("css/planner.css").expect("planner.css");
    let requests = [
        Req::get("/health"),
        Req::get("/ready"),
        Req::get(css),
        Req::get("/static/missing.00000000.css"),
        // An existing route with a method it does not have (axum's 405).
        Req::new(Method::PUT, "/profile/edit").session(),
        // An unknown WEBSITE path.
        Req::get("/no-such-page").session(),
    ];
    for request in requests {
        let response = app.send(request).await;
        assert_csp(&response, &format!("{}", response.status));
        assert_no_store_absent(&response, "infrastructure");
    }
}

// ---------------------------------------------------------------------------------------------
// Tag forms (task #193): blank value, colour well and "No colour"
// ---------------------------------------------------------------------------------------------

/// The `POST …/tags` body a browser sends from the create form: every field, `value` empty,
/// the colour well's value, and `color_none` when "No colour" is checked.
fn tag_create_body(value: &str, color_none: bool) -> String {
    let mut body = format!("csrf_token={CSRF}&name=backend&value={value}&color=%23336699&desc=");
    if color_none {
        body.push_str("&color_none=1");
    }
    body
}

/// FR-TAG-002, FR-TAG-014: the create form submits an empty or blank `value` as it is, and the
/// business layer, not the presentation, makes the tag simple; web-api.md W7 Tag colour:
/// `color_none` makes `color` absent whatever the well holds, otherwise `color` is the well's
/// value.
#[tokio::test]
async fn the_tag_create_form_maps_value_and_the_colour_pair() {
    let cases = [
        ("", true, None),
        ("%20%20", true, None),
        ("", false, Some("#336699")),
        ("high", false, Some("#336699")),
    ];
    for (value, color_none, color) in cases {
        let app = App::scripted();
        let response = app
            .send(
                Req::new(Method::POST, "/projects/demo/tags")
                    .web_write()
                    .form(tag_create_body(value, color_none)),
            )
            .await;
        assert_eq!(response.status, StatusCode::OK, "{value:?} {color_none}");
        let calls = app.services.tags().create_tag.calls();
        let (_, project, input) = calls.last().expect("one create_tag call");
        assert_eq!(project, "demo");
        assert_eq!(
            input,
            &NewTagInput {
                name: Some("backend".to_owned()),
                desc: Some(String::new()),
                color: color.map(str::to_owned),
                value: Some(value.replace("%20", " ")),
            },
            "{value:?} {color_none}"
        );
    }
}

/// web-api.md W7 Tag colour: on the edit form, `color_none` clears the colour (`null` in a
/// `PATCH`), whatever the well holds; without it the colour is the well's value; an empty
/// `value` reaches the business layer as a clearing change (FR-TAG-009, FR-TAG-014).
#[tokio::test]
async fn the_tag_edit_form_clears_or_sets_the_colour() {
    for (color_none, color) in [(true, Some(None)), (false, Some(Some("#336699")))] {
        let app = App::scripted();
        let mut body = format!("csrf_token={CSRF}&name=backend&value=&color=%23336699&desc=");
        if color_none {
            body.push_str("&color_none=1");
        }
        let response = app
            .send(
                Req::new(Method::PATCH, "/projects/demo/tags/2")
                    .web_write()
                    .form(body),
            )
            .await;
        assert_eq!(response.status, StatusCode::OK, "{color_none}");
        let calls = app.services.tags().update_tag.calls();
        let (_, project, id, patch) = calls.last().expect("one update_tag call");
        assert_eq!((project.as_str(), id.as_str()), ("demo", "2"));
        assert_eq!(
            patch,
            &TagPatch {
                name: Some(Some("backend".to_owned())),
                desc: Some(Some(String::new())),
                color: color.map(|c| c.map(str::to_owned)),
                value: Some(Some(String::new())),
            },
            "{color_none}"
        );
    }
}

// ---------------------------------------------------------------------------------------------
// Project switcher and remembered project (FR-PRJ-011…023, UC-PRJ-001; web-api.md Project
// switcher targets; security.md, Remembered-project cookie; architecture.md A19)
// ---------------------------------------------------------------------------------------------

/// The marker of the switcher's toggle in the layout.
const SWITCHER: &str = r#"aria-label="Switch project""#;

/// The WEBSITE `GET` routes that answer with a fragment or no HTML at all: every `GET` route of
/// the WEBSITE router is either here or a row of the route table, never both.
const NOT_PAGE_ROUTES: &[&str] = &[
    "/auth/login",
    "/auth/callback",
    "/projects/{p}/edit",
    "/projects/{p}/members/new",
    "/projects/{p}/members/{user_id}/edit",
    "/projects/{p}/user-search",
    "/projects/{p}/workitems/new",
    "/projects/{p}/workitems/bulk",
    "/projects/{p}/workitems/bulk/fields",
    "/projects/{p}/workitems/bulk/parents",
    "/projects/{p}/workitems/{id}/links/new",
    "/projects/{p}/workitems/{id}/links/search",
    "/projects/{p}/workitems/{id}/comments",
    "/projects/{p}/workitems/{id}/comments/new",
    "/projects/{p}/comments/{id}",
    "/projects/{p}/comments/{id}/edit",
    "/projects/{p}/tags/new",
    "/projects/{p}/tags/{id}",
    "/projects/{p}/tags/{id}/edit",
    "/projects/{p}/sprints/new",
    "/projects/{p}/sprints/{id}/edit",
    "/projects/{p}/releases/new",
    "/projects/{p}/releases/{id}/edit",
    "/projects/{p}/boards/new",
    "/projects/{p}/boards/{id}/edit",
    "/projects/{p}/boards/{id}/columns/{column_id}/cards",
    "/projects/{p}/boards/switcher",
    "/projects/{p}/boards/{id}/columns/new",
    "/projects/{p}/boards/{id}/columns/{column_id}/new",
    "/projects/{p}/workitems/{id}/panel",
    "/projects/{p}/workitems/{id}/panel/{section}",
    "/projects/{p}/filter-values",
    "/projects/{p}/tag-search",
    "/users/{id}",
    "/users/{id}/photo",
    "/profile/edit",
    "/oauth/authorize",
    "/oauth/result",
    "/admin/new-project",
    "/admin/user-search",
    "/admin/users/{id}/edit",
];

/// The `GET` routes declared in the WEBSITE route modules, read from their source (axum has no
/// route-listing API): the path of every `.route(…)` whose method router holds `get(`.
fn website_get_routes() -> Vec<String> {
    let sources = [
        include_str!("../src/website/auth.rs"),
        include_str!("../src/website/oauth.rs"),
        include_str!("../src/website/projects.rs"),
        include_str!("../src/website/work_items.rs"),
        include_str!("../src/website/planning.rs"),
        include_str!("../src/website/boards.rs"),
        include_str!("../src/website/views.rs"),
        include_str!("../src/website/identity.rs"),
        include_str!("../src/website/admin.rs"),
    ];
    let mut routes = Vec::new();
    for source in sources {
        for chunk in source.split(".route(").skip(1) {
            // The arguments of this `.route(…)` call: up to its balanced closing parenthesis.
            let mut depth = 1_u32;
            let end = chunk
                .char_indices()
                .find(|&(_, c)| {
                    match c {
                        '(' => depth += 1,
                        ')' => depth -= 1,
                        _ => {}
                    }
                    depth == 0
                })
                .map_or(chunk.len(), |(i, _)| i);
            let call = &chunk[..end];
            let path = call.split('"').nth(1).expect("a route path literal");
            if call.contains("get(") {
                routes.push(path.to_owned());
            }
        }
    }
    routes
}

#[test]
fn the_route_table_holds_every_full_page_route() {
    use planner_web::website::switcher::{PAGE_ROUTES, page_route};
    let routes = website_get_routes();
    assert!(routes.len() > 40, "{routes:?}");
    for route in &routes {
        let page = page_route(route).is_some();
        let other = NOT_PAGE_ROUTES.contains(&route.as_str());
        assert!(page != other, "{route}: page {page}, not a page {other}");
    }
    for row in PAGE_ROUTES {
        assert!(
            routes.iter().any(|r| r == row.route),
            "{} not declared",
            row.route
        );
    }
}

#[tokio::test]
async fn every_full_page_carries_the_switcher_and_no_fragment_does() {
    for &(path, shape, _, _) in GET_ROUTES {
        let app = App::scripted();
        let response = app.send(Req::get(path).session()).await;
        assert_eq!(
            response.text().contains(SWITCHER),
            shape == Shape::Page,
            "{path}"
        );
        assert_eq!(
            app.services.projects().project_switcher.call_count(),
            usize::from(shape == Shape::Page),
            "{path}: one switcher call per full page"
        );
    }
    // `/` without a current project is the project list page, with the switcher.
    let app = App::scripted();
    app.services
        .projects()
        .project_switcher
        .push_ok(ProjectSwitcher {
            projects: Vec::new(),
            current: None,
        });
    let response = app.send(Req::get("/").session()).await;
    assert_html(&response, StatusCode::OK, "/ without project");
    assert!(response.text().contains(SWITCHER));
}

/// The markup of the switcher's menu, up to its last entry, "All projects".
fn switcher_menu(html: &str) -> String {
    html.split(r#"<div class="dropdown-menu dropdown-menu-end dropdown-menu-scrollable">"#)
        .nth(1)
        .and_then(|rest| rest.split("All projects</a>").next())
        .map(|menu| format!("{menu}All projects</a>"))
        .expect("the switcher menu")
}

/// The switcher's entries of a rendered page: `(element:text, href, active)` per entry, in
/// order.
fn switcher_entries(html: &str) -> Vec<(String, Option<String>, bool)> {
    switcher_menu(html)
        .split('<')
        .filter(|tag| {
            tag.starts_with("a class=\"dropdown-item")
                || tag.starts_with("button type=\"button\" class=\"dropdown-item")
        })
        .map(|tag| {
            let (attributes, text) = tag.split_once('>').expect("a start tag");
            let element = attributes.split(' ').next().unwrap_or_default();
            let href = attributes
                .split("href=\"")
                .nth(1)
                .and_then(|rest| rest.split('"').next())
                .map(str::to_owned);
            (
                format!("{element}:{text}"),
                href,
                attributes.contains(" active") && attributes.contains(r#"aria-current="true""#),
            )
        })
        .collect()
}

#[tokio::test]
async fn uc_prj_001_each_entry_targets_its_page_in_the_chosen_project() {
    // The typical switcher: `demo` (current), `ops`, `website` (web-api.md Project switcher
    // targets, FR-PRJ-019…022).
    let cases = [
        ("/projects", "/projects/{q}", false),
        ("/projects/demo", "/projects/{q}", true),
        ("/projects/demo/members", "/projects/{q}/members", true),
        (
            "/projects/demo/workitems?sprint=3&page=2",
            "/projects/{q}/workitems",
            true,
        ),
        (
            "/projects/demo/workitems/10",
            "/projects/{q}/workitems",
            true,
        ),
        ("/projects/demo/tags", "/projects/{q}/tags", true),
        ("/projects/demo/sprints", "/projects/{q}/sprints", true),
        ("/projects/demo/sprints/3", "/projects/{q}/sprints", true),
        ("/projects/demo/releases", "/projects/{q}/releases", true),
        ("/projects/demo/releases/1", "/projects/{q}/releases", true),
        ("/projects/demo/boards", "/projects/{q}/boards", true),
        ("/projects/demo/boards/1", "/projects/{q}/boards", true),
        ("/projects/demo/gantt?sprint=3", "/projects/{q}/gantt", true),
        ("/projects/demo/audit", "/projects/{q}/audit", true),
        ("/profile", "/projects/{q}", false),
        ("/tokens", "/projects/{q}", false),
        ("/admin/projects", "/projects/{q}", false),
        ("/admin/projects/demo", "/projects/{q}", false),
        ("/admin/users", "/projects/{q}", false),
        ("/admin/users/3", "/projects/{q}", false),
        ("/admin/audit", "/projects/{q}", false),
    ];
    for (path, target, project_page) in cases {
        let app = App::scripted();
        if path.starts_with("/projects/demo/workitems?") {
            // The list read applies `sprint=3`, so the address is canonical (FR-VIEW-048).
            app.services
                .work_items()
                .list_work_item_rows
                .push_ok(list_with(sprint_filter(3)));
        }
        let response = app.send(Req::get(path).session()).await;
        assert_html(&response, StatusCode::OK, path);
        let target_of = |q: &str| Some(target.replace("{q}", q));
        let own = if project_page {
            ("button:demo".to_owned(), None, true)
        } else {
            ("a:demo".to_owned(), target_of("demo"), true)
        };
        assert_eq!(
            switcher_entries(response.text()),
            vec![
                own,
                ("a:ops".to_owned(), target_of("ops"), false),
                ("a:website".to_owned(), target_of("website"), false),
                (
                    "a:All projects".to_owned(),
                    Some("/projects".to_owned()),
                    false
                ),
            ],
            "{path}"
        );
        // "All projects" comes last, after a divider.
        assert!(
            switcher_menu(response.text())
                .ends_with(r#"<div class="dropdown-divider"></div><a class="dropdown-item" href="/projects">All projects</a>"#),
            "{path}: {}",
            switcher_menu(response.text())
        );
        // The toggle shows the current project.
        assert!(
            response
                .text()
                .contains(r#"<span class="nav-link-title">demo</span></a>"#),
            "{path}"
        );
        // `remembered`: the page's project on a project page, the cookie elsewhere (none here).
        let remembered = app.services.projects().project_switcher.calls()[0]
            .1
            .clone();
        assert_eq!(
            remembered.as_deref(),
            project_page.then_some("demo"),
            "{path}"
        );
    }
}

#[tokio::test]
async fn the_remembered_project_cookie_is_read_on_outside_pages_only() {
    for (path, expected) in [
        ("/", "ops"),
        ("/profile", "ops"),
        ("/admin/projects/demo", "ops"),
        ("/projects/demo/tags", "demo"),
    ] {
        let app = App::scripted();
        app.send(
            Req::get(path)
                .session()
                .header("cookie", "__Host-planner_project=ops"),
        )
        .await;
        assert_eq!(
            app.services.projects().project_switcher.calls()[0]
                .1
                .as_deref(),
            Some(expected),
            "{path}"
        );
    }
}

#[tokio::test]
async fn fr_prj_017_home_redirects_to_the_current_project() {
    // A cookie naming a project of the list, or one the business layer replaces with the first
    // project (malformed or foreign): 303 to the current project's Overview.
    for (cookie, current) in [("web", "web"), ("9x", "api"), ("gamma", "api")] {
        let app = App::scripted();
        app.services
            .projects()
            .project_switcher
            .push_ok(ProjectSwitcher {
                projects: Vec::new(),
                current: Some(ProjectName::new(current).expect("name")),
            });
        let response = app
            .send(
                Req::get("/")
                    .session()
                    .header("cookie", &format!("__Host-planner_project={cookie}")),
            )
            .await;
        assert_eq!(response.status, StatusCode::SEE_OTHER, "{cookie}");
        assert_eq!(
            response.header("location"),
            Some(format!("/projects/{current}").as_str())
        );
        assert!(response.body.is_empty());
        assert_csp(&response, "/");
        assert_eq!(
            app.services.projects().project_switcher.calls()[0]
                .1
                .as_deref(),
            Some(cookie)
        );
        assert_eq!(response.set_cookie("__Host-planner_project"), None);
    }
    // No current project: the project list page with "No projects", the toggle "Projects" and
    // "All projects" alone, without divider (FR-PRJ-012, FR-PRJ-018).
    let app = App::scripted();
    app.services
        .projects()
        .project_switcher
        .push_ok(ProjectSwitcher {
            projects: Vec::new(),
            current: None,
        });
    app.services
        .projects()
        .list_projects
        .push_ok(common::project_list(common::whole(Vec::new())));
    let response = app.send(Req::get("/").session()).await;
    assert_html(&response, StatusCode::OK, "/ empty");
    let text = response.text();
    assert!(text.contains("No projects"), "{text}");
    assert!(
        text.contains(r#"<span class="nav-link-title">Projects</span></a>"#),
        "{text}"
    );
    assert_eq!(
        switcher_entries(text),
        vec![(
            "a:All projects".to_owned(),
            Some("/projects".to_owned()),
            false
        )]
    );
    assert!(!switcher_menu(text).contains("dropdown-divider"), "{text}");
}

/// FR-PRJ-012, FR-PRJ-033, FR-PRJ-034: the project list page is the list that the WEB API gives, one page
/// at a time, a row each; no "Projects" entry in the menu of the page headers (A19).
#[tokio::test]
async fn fr_prj_012_the_project_list_page_lists_the_projects() {
    let app = App::scripted();
    let response = app.send(Req::get("/projects").session()).await;
    assert_html(&response, StatusCode::OK, "/projects");
    let text = response.text();
    for name in ["demo", "ops", "website"] {
        assert!(
            text.contains(&format!("<a href=\"/projects/{name}\">{name}</a></h2>")),
            "{name}"
        );
    }
    assert_eq!(block_count(text), 1, "a paged list (FR-PLT-023)");
    assert!(!text.contains("data-wi-empty"));
    assert_eq!(app.services.projects().list_projects.call_count(), 1);
}

/// FR-PRJ-033: the home page of a user without a current project is the first page of the same list,
/// whose links go to `/projects`.
#[tokio::test]
async fn fr_prj_033_the_home_page_without_a_project_is_the_project_list() {
    let app = App::scripted();
    app.services
        .projects()
        .project_switcher
        .push_ok(ProjectSwitcher {
            projects: Vec::new(),
            current: None,
        });
    let response = app.send(Req::get("/").session()).await;
    assert_html(&response, StatusCode::OK, "/");
    let calls = app.services.projects().list_projects.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        planner_business_contracts::dto::PlanningListInput::default()
    );
    let text = response.text();
    for link in ["/projects?order=desc", "/projects?page=2"] {
        assert!(text.contains(&attribute("href", link)), "{link}: {text}");
    }
    assert!(text.contains("action=\"/projects\""), "{text}");
}

#[tokio::test]
async fn fr_prj_015_a_full_project_page_writes_the_remembered_project() {
    let project_pages = [
        "/projects/demo",
        "/projects/demo/members",
        "/projects/demo/workitems",
        "/projects/demo/workitems/10",
        "/projects/demo/tags",
        "/projects/demo/sprints",
        "/projects/demo/sprints/3",
        "/projects/demo/releases",
        "/projects/demo/releases/1",
        "/projects/demo/boards",
        "/projects/demo/boards/1",
        "/projects/demo/gantt",
        "/projects/demo/audit",
    ];
    for path in project_pages {
        let app = App::scripted();
        // Even when the request already carries the same value: each write renews Max-Age.
        let response = app
            .send(
                Req::get(path)
                    .session()
                    .header("cookie", "__Host-planner_project=demo"),
            )
            .await;
        assert_eq!(response.status, StatusCode::OK, "{path}");
        let cookie = response
            .set_cookie("__Host-planner_project")
            .unwrap_or_else(|| panic!("{path}: no remembered-project cookie"));
        assert_eq!(cookie_value(cookie), "demo", "{path}");
        let attributes = cookie_attributes(cookie);
        for attribute in [
            "httponly",
            "secure",
            "samesite=lax",
            "path=/",
            "max-age=31536000",
        ] {
            assert!(
                attributes.iter().any(|a| a == attribute),
                "{path}: {attribute}: {cookie}"
            );
        }
        assert!(
            !attributes.iter().any(|a| a.starts_with("domain")),
            "{cookie}"
        );
        // The board page also writes the remembered-board cookie (FR-KBN-060, SE13).
        let board_page = path == "/projects/demo/boards/1";
        assert_eq!(
            response.headers_all("set-cookie").len(),
            1 + usize::from(board_page),
            "{path}"
        );
        assert_eq!(
            response.set_cookie("__Secure-planner_board").is_some(),
            board_page,
            "{path}"
        );
    }
}

/// FR-PRJ-014: the cookie holds the name that the business layer gave, whatever the address says.
#[tokio::test]
async fn fr_prj_014_the_remembered_project_is_the_one_the_business_layer_named() {
    let app = App::scripted();
    let response = app.send(Req::get("/projects/%64emo/tags").session()).await;
    assert_eq!(response.status, StatusCode::OK);
    let cookie = response
        .set_cookie("__Host-planner_project")
        .expect("cookie");
    assert_eq!(cookie_value(cookie), "demo");
}

#[tokio::test]
async fn fr_prj_015_no_other_response_writes_the_remembered_project() {
    let app = App::scripted();
    let none = |response: &Resp, what: &str| {
        assert_eq!(
            response.set_cookie("__Host-planner_project"),
            None,
            "{what}"
        );
    };
    // The comments section and a form fragment.
    let section = app
        .send(
            Req::get("/projects/demo/workitems/10/comments?page=2")
                .session()
                .htmx(),
        )
        .await;
    assert_eq!(section.status, StatusCode::OK);
    assert!(!section.is_page());
    none(&section, "section");
    none(
        &app.send(Req::get("/projects/demo/edit").session()).await,
        "fragment",
    );
    // Pages outside any project and the home.
    for path in GET_ROUTES
        .iter()
        .filter(|(path, shape, _, _)| *shape == Shape::Page && !path.starts_with("/projects/"))
        .map(|(path, ..)| *path)
        .chain(["/"])
    {
        none(&app.send(Req::get(path).session()).await, path);
    }
    // An error response of a project page.
    let app = App::scripted();
    app.services
        .projects()
        .get_settings
        .push_err(error(ErrorKind::NotFound, Code::NotFound));
    let response = app.send(Req::get("/projects/demo").session()).await;
    assert_eq!(response.status, StatusCode::NOT_FOUND);
    none(&response, "error page");
    // A write and the WEB API.
    let app = App::scripted();
    none(
        &app.send(
            Req::new(Method::PATCH, "/projects/demo")
                .web_write()
                .form("desc=x"),
        )
        .await,
        "write",
    );
    let response = app.send(Req::get("/api/v1/projects/demo").bearer()).await;
    assert_eq!(response.status, StatusCode::OK);
    none(&response, "/api/v1");
}

#[tokio::test]
async fn fr_prj_018_the_error_page_carries_no_switcher() {
    let app = App::scripted();
    app.services
        .projects()
        .get_settings
        .push_err(error(ErrorKind::NotFound, Code::NotFound));
    let response = app.send(Req::get("/projects/demo").session()).await;
    assert_eq!(response.status, StatusCode::NOT_FOUND);
    assert!(response.is_page());
    assert!(!response.text().contains(SWITCHER));
    // A refused switcher is an error page too.
    let app = App::scripted();
    app.services
        .projects()
        .project_switcher
        .push_err(error(ErrorKind::Unavailable, Code::PoolExhausted));
    let response = app.send(Req::get("/profile").session()).await;
    assert_eq!(response.status, StatusCode::SERVICE_UNAVAILABLE);
    assert!(!response.text().contains(SWITCHER));
    // A P6 refusal calls no business operation, the switcher included.
    let app = App::scripted();
    let response = app
        .send(Req::get("/admin/projects?page=abc").session())
        .await;
    assert_eq!(response.status, StatusCode::BAD_REQUEST);
    assert_eq!(app.services.projects().project_switcher.call_count(), 0);
}

// ---------------------------------------------------------------------------------------------
// CLI login pages (security.md, Authorization request, Consent; FR-AUTH-031…035, FR-AUTH-057)
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn fr_auth_031_consent_without_a_session_links_the_sign_in_back_here() {
    let app = App::bare();
    app.services
        .authentication()
        .authenticate_session
        .push_ok(None);
    let response = app
        .send(Req::get("/oauth/authorize?client_id=planner&state=abc"))
        .await;
    assert_eq!(response.status, StatusCode::UNAUTHORIZED);
    assert_eq!(response.header("www-authenticate"), Some(SESSION_CHALLENGE));
    assert!(
        response.text().contains(
            "href=\"/auth/login?return=%2Foauth%2Fauthorize%3Fclient_id%3Dplanner%26state%3Dabc\""
        ),
        "{}",
        response.text()
    );
    assert_eq!(app.services.authentication().authorize.call_count(), 0);
}

#[tokio::test]
async fn fr_auth_032_consent_page_and_the_loopback_redirect() {
    let app = App::scripted();
    let response = app
        .send(Req::get("/oauth/authorize?client_id=planner&device_id=x").session())
        .await;
    assert_eq!(response.status, StatusCode::OK, "{}", response.text());
    assert!(response.is_page());
    assert_eq!(response.header("cache-control"), Some("no-store"));
    assert!(
        response
            .text()
            .contains("name=\"decision\" value=\"approve\"")
    );
    // FR-PLT-022: the refusal is the page's Cancel action, labelled `Cancel`.
    assert!(
        response
            .text()
            .contains(r#"name="decision" value="deny" class="btn">Cancel</button>"#)
    );
    assert!(!response.text().contains("Refuse"));
    assert!(!response.text().contains(SWITCHER), "its own minimal shell");
    let calls = app.services.authentication().authorize.calls();
    assert_eq!(
        calls[0].1.params,
        [
            ("client_id".to_owned(), "planner".to_owned()),
            ("device_id".to_owned(), "x".to_owned())
        ]
    );
    let app = App::scripted();
    app.services.authentication().authorize.push_ok(
        planner_business_contracts::dto::AuthorizeOutcome::Redirect {
            location: "http://127.0.0.1:1/callback?error=invalid_request".to_owned(),
        },
    );
    let response = app.send(Req::get("/oauth/authorize").session()).await;
    assert_eq!(response.status, StatusCode::SEE_OTHER);
    assert_eq!(
        response.header("location"),
        Some("http://127.0.0.1:1/callback?error=invalid_request")
    );
}

#[tokio::test]
async fn se12_the_consent_decision_answers_with_a_hand_back_page_never_a_redirect() {
    let app = App::scripted();
    app.services.authentication().consent.push_ok(
        planner_business_contracts::dto::ConsentOutcome::HandBack {
            location: "http://127.0.0.1:53682/callback?code=c&state=s".to_owned(),
        },
    );
    let response = app
        .send(
            Req::new(Method::POST, "/oauth/authorize")
                .web_write()
                .form("client_id=planner&decision=approve"),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK, "{}", response.text());
    assert_eq!(response.header("referrer-policy"), Some("no-referrer"));
    assert_eq!(response.header("cache-control"), Some("no-store"));
    assert!(response.text().contains(
        "<meta http-equiv=\"refresh\" content=\"0; url=http://127.0.0.1:53682/callback?code=c&#38;state=s\">"
    ));
    // The synchronizer token is not passed on as a request parameter.
    let calls = app.services.authentication().consent.calls();
    assert!(
        calls[0]
            .1
            .params
            .iter()
            .all(|(name, _)| name != "csrf_token")
    );
    // Without the Origin check passing, nothing runs (P4).
    let app = App::scripted();
    let response = app
        .send(
            Req::new(Method::POST, "/oauth/authorize")
                .session()
                .form("decision=approve"),
        )
        .await;
    assert_eq!(response.status, StatusCode::FORBIDDEN);
    assert_eq!(app.services.authentication().consent.call_count(), 0);
}

#[tokio::test]
async fn fr_auth_057_the_result_page_names_the_device() {
    let app = App::bare();
    let results = &app.services.authentication().login_result_device;
    results.push_ok(common::device());
    let response = app
        .send(Req::get(
            "/oauth/result?outcome=authorized&device_id=Ab3dEf6hIj9kLm2nOp5qRs8t",
        ))
        .await;
    assert_eq!(response.status, StatusCode::OK);
    assert!(
        response
            .text()
            .contains("<code>Ab3dEf6hIj9kLm2nOp5qRs8t</code>")
    );
    assert_eq!(
        results.calls(),
        [(Some("Ab3dEf6hIj9kLm2nOp5qRs8t".to_owned()),)]
    );
    // The outcome is the page's own; the device is the business layer's to judge.
    let refusal = || {
        BusinessError::new(
            ErrorKind::Validation,
            Code::AuthRequestInvalid,
            "The device_id is not one.",
        )
    };
    for query in [
        "outcome=done&device_id=Ab3dEf6hIj9kLm2nOp5qRs8t",
        "outcome=refused&device_id=GUI",
        "outcome=refused",
    ] {
        let app = App::bare();
        app.services
            .authentication()
            .login_result_device
            .push_err(refusal());
        let response = app.send(Req::get(&format!("/oauth/result?{query}"))).await;
        assert_eq!(response.status, StatusCode::BAD_REQUEST, "{query}");
    }
}

// ---------------------------------------------------------------------------------------------
// TOQ-050: the stored start date-time of the Work Item edit form (FR-WI-026, FR-AUD-017)
// ---------------------------------------------------------------------------------------------

/// TOQ-050: the value of the control and the value it was opened with go to the business layer as
/// given, which compares them.
#[tokio::test]
async fn toq_050_the_start_and_the_value_it_was_edited_from_are_passed_as_given() {
    for (form, starteddt, stored) in [
        (
            "starteddt=2026-12-07T09%3A00%3A00&starteddt_stored=2026-12-07T09%3A00%3A00.250Z",
            Some("2026-12-07T09:00:00"),
            Some("2026-12-07T09:00:00.250Z"),
        ),
        ("starteddt=&starteddt_stored=junk", Some(""), Some("junk")),
        ("starteddt_stored=", None, Some("")),
        ("starteddt=x", Some("x"), None),
    ] {
        let app = App::scripted();
        let response = app
            .send(
                Req::new(Method::PATCH, "/projects/demo/workitems/10")
                    .web_write()
                    .form(form),
            )
            .await;
        assert_eq!(response.status, StatusCode::OK, "{form}");
        let patch = &app.services.work_items().update_work_item.calls()[0].3;
        assert_eq!(
            patch.starteddt,
            starteddt.map(|text| Some(text.to_owned())),
            "{form}"
        );
        assert_eq!(patch.starteddt_stored.as_deref(), stored, "{form}");
    }
}

#[tokio::test]
async fn fr_kbn_028_the_website_move_keeps_204() {
    let app = App::scripted();
    let response = app
        .send(
            Req::new(Method::POST, "/projects/demo/boards/1/moves")
                .web_write()
                .form("wiid=10&from=1&to=2"),
        )
        .await;
    assert_eq!(
        response.status,
        StatusCode::NO_CONTENT,
        "{}",
        response.text()
    );
    assert!(response.body.is_empty());
}

// ---------------------------------------------------------------------------------------------
// Work Item assignee (testing.md, Assignee filter, planner-web; web-api.md WEBSITE routes,
// Assignee controls; FR-WI-028, FR-WI-030, FR-WI-038, FR-VIEW-040, FR-KBN-034; rmp #217, #221)
// ---------------------------------------------------------------------------------------------

/// W21 (web-api.md Work Item filter, Keys; FR-VIEW-036, FR-VIEW-040, FR-VIEW-046; superseding
/// FR-VIEW-034 and FR-KBN-032): the WEBSITE passes every `assignee` value of the list, the
/// board and a card page to the business layer as given, decoded once, whatever it is (an
/// alias, digits beyond 32 bits, an `email`, which the WEBSITE never resolves, FR-IDN-026):
/// the business layer refuses what is invalid (`MALFORMED`, FR-VIEW-036).
#[tokio::test]
async fn w21_the_website_passes_assignee_values_as_given() {
    for (raw, decoded) in [
        ("", ""),
        ("none", "none"),
        ("None", "None"),
        ("7", "7"),
        ("4294967296", "4294967296"),
        ("x", "x"),
        ("ana%40example.com", "ana@example.com"),
        ("-1", "-1"),
        ("%207", " 7"),
        ("a+b", "a b"),
    ] {
        let want = vec![("assignee".to_owned(), decoded.to_owned())];
        let app = App::scripted();
        let path = format!("/projects/demo/workitems?assignee={raw}");
        // The fake applies no filter, so the canonical address of its answer has none.
        let response = app.send(Req::get(&path).session()).await;
        assert_eq!(response.status, StatusCode::SEE_OTHER, "{path}");
        assert_eq!(
            app.services.work_items().list_work_item_rows.calls()[0]
                .2
                .filter
                .pairs,
            want,
            "{path}"
        );
        let app = App::scripted();
        let path = format!("/projects/demo/boards/1?assignee={raw}");
        let response = app.send(Req::get(&path).session().htmx()).await;
        assert_html(&response, StatusCode::OK, &path);
        assert_eq!(
            app.services.boards().get_board.calls()[0].3.filter.pairs,
            want,
            "{path}"
        );
        let app = App::scripted();
        let path = format!("/projects/demo/boards/1/columns/2/cards?assignee={raw}&offset=10");
        let response = app.send(Req::get(&path).session().htmx()).await;
        assert_eq!(
            response.status,
            StatusCode::OK,
            "{path}: {}",
            response.text()
        );
        assert_eq!(
            app.services.boards().column_cards.calls()[0].4.filter.pairs,
            want,
            "{path}"
        );
    }
    // The business layer's refusal of a WEBSITE e-mail is shown as a field error, not
    // redirected.
    let app = App::scripted();
    app.services
        .work_items()
        .list_work_item_rows
        .push_err(BusinessError::validation(
            "The filter is invalid.",
            vec![
                FieldError::new("assignee", FieldCode::Malformed, "FR-VIEW-036")
                    .with_value("ana@example.com"),
            ],
        ));
    let response = app
        .send(Req::get("/projects/demo/workitems?assignee=ana%40example.com").session())
        .await;
    assert_html(&response, StatusCode::BAD_REQUEST, "e-mail");
    assert!(response.text().contains("data-code=\"VALIDATION_FAILED\""));
}

/// The `assignee` member the business layer receives for a WEBSITE Work Item `PATCH` `body`.
async fn assignee_patched(body: &str) -> (StatusCode, Option<Option<UserInput>>, String) {
    let app = App::scripted();
    let response = app
        .send(
            Req::new(Method::PATCH, "/projects/demo/workitems/10")
                .web_write()
                .form(body),
        )
        .await;
    let calls = app.services.work_items().update_work_item.calls();
    (
        response.status,
        calls.first().and_then(|c| c.3.assignee.clone()),
        response.text().to_owned(),
    )
}

/// FR-WI-028, FR-WI-034, FR-WI-038 (web-api.md WEBSITE routes, Assignee controls): the `assignee` of
/// a form is always an id, which reaches the business layer as given: empty for no assignee, and an
/// e-mail address too, which the WEBSITE does not take (FR-IDN-026). A form without it leaves the
/// assignee unchanged.
#[tokio::test]
async fn fr_wi_028_038_the_website_assignee_form_values() {
    let (status, sent, _) = assignee_patched("title=T").await;
    assert_eq!((status, sent), (StatusCode::OK, None), "absent: unchanged");
    for (form, given) in [
        ("", ""),
        ("7", "7"),
        ("ana%40example.com", "ana@example.com"),
        ("-1", "-1"),
        ("4294967296", "4294967296"),
    ] {
        let want = UserInput::Id(given.to_owned());
        let (status, sent, _) = assignee_patched(&format!("assignee={form}")).await;
        assert_eq!(
            (status, sent),
            (StatusCode::OK, Some(Some(want.clone()))),
            "{form}"
        );
        let app = App::scripted();
        let response = app
            .send(
                Req::new(Method::POST, "/projects/demo/workitems")
                    .web_write()
                    .form(format!("kind=task&title=T&desc=D&assignee={form}")),
            )
            .await;
        assert!(response.status.is_success(), "{form}: {}", response.text());
        assert_eq!(
            app.services.work_items().create_work_item.calls()[0]
                .2
                .assignee,
            Some(want),
            "{form}"
        );
    }

    // The refusal of the business layer is shown beside the field, on both forms.
    for (method, address, form, requirement) in [
        (
            Method::PATCH,
            "/projects/demo/workitems/10",
            "assignee=ana",
            "FR-WI-028",
        ),
        (
            Method::POST,
            "/projects/demo/workitems",
            "kind=task&title=T&desc=D&assignee=ana",
            "FR-WI-038",
        ),
    ] {
        let app = App::scripted();
        let refusal = || {
            BusinessError::validation(
                "One or more fields are invalid.",
                vec![FieldError::new(
                    "assignee",
                    FieldCode::Malformed,
                    requirement,
                )],
            )
        };
        let work_items = app.services.work_items();
        work_items.update_work_item.push_err(refusal());
        work_items.create_work_item.push_err(refusal());
        let response = app
            .send(Req::new(method, address).web_write().form(form))
            .await;
        assert_html(&response, StatusCode::BAD_REQUEST, address);
        assert_eq!(
            field_entries(response.text()),
            [(
                "assignee".to_owned(),
                "MALFORMED".to_owned(),
                requirement.to_owned()
            )],
            "{address}"
        );
        assert!(
            response.text().contains("Choose a value from the list."),
            "{address}"
        );
    }
}

/// FR-WI-030 (architecture.md Field-bound refusals): `WI_ASSIGNEE_INELIGIBLE` of the assignee
/// form and of the create form renders as one field entry on `assignee` with the catalogue
/// message, 409.
#[tokio::test]
async fn fr_wi_030_the_ineligible_refusal_shows_next_to_the_assignee_select() {
    let ineligible =
        || error(ErrorKind::Conflict, Code::WiAssigneeIneligible).with_requirement("FR-WI-030");
    let app = App::scripted();
    app.services
        .work_items()
        .update_work_item
        .push_err(ineligible());
    let response = app
        .send(
            Req::new(Method::PATCH, "/projects/demo/workitems/10")
                .web_write()
                .htmx()
                .form("assignee=9"),
        )
        .await;
    let app_create = App::scripted();
    app_create
        .services
        .work_items()
        .create_work_item
        .push_err(ineligible());
    let created = app_create
        .send(
            Req::new(Method::POST, "/projects/demo/workitems")
                .web_write()
                .htmx()
                .form("kind=task&title=T&desc=D&assignee=9"),
        )
        .await;
    for (what, response) in [("PATCH", &response), ("POST", &created)] {
        assert_eq!(response.status, StatusCode::CONFLICT, "{what}");
        let text = response.text();
        assert_eq!(
            field_entries(text),
            [(
                "assignee".to_owned(),
                "WI_ASSIGNEE_INELIGIBLE".to_owned(),
                "FR-WI-030".to_owned()
            )],
            "{what}: {text}"
        );
        assert!(
            text.contains(
                "Only an owner or member of this project can be assigned. Choose another user, \
                 or No assignee."
            ),
            "{what}: {text}"
        );
        assert_eq!(response.header("hx-retarget"), Some("#errors"), "{what}");
    }
}

/// FR-VIEW-073: the forms of eight fields and of the assignee are gone.
#[tokio::test]
async fn fr_view_073_the_former_forms_have_no_route() {
    for form in ["edit", "assign"] {
        let app = App::scripted();
        let uri = format!("/projects/demo/workitems/10/{form}");
        let response = app.send(Req::get(&uri).session().htmx()).await;
        assert_eq!(response.status, StatusCode::NOT_FOUND, "{uri}");
    }
}

// ---------------------------------------------------------------------------------------------
// The board page of rmp #223 (testing.md: Work Item filter, Board switcher and remembered board,
// Column counts and WIP limits, Reorder to an end, Creation with tags; web-api.md Work Item
// filter, WEBSITE routes; security.md SE13)
// ---------------------------------------------------------------------------------------------

/// The filter `sprint` `=` Sprint `id`, as applied.
fn sprint_filter(id: u16) -> planner_business_contracts::dto::AppliedFilter {
    use planner_business_contracts::dto::{
        AppliedFilter, FilterField, FilterOp, FilterValue, SprintOption,
    };
    AppliedFilter {
        tokens: vec![common::token(
            FilterField::Sprint,
            FilterOp::Is,
            vec![FilterValue::Sprint(SprintOption {
                id: planner_domain::ids::SprintId::new(id),
                name: common::name200(&format!("Sprint {id}")),
            })],
        )],
        search: None,
    }
}

/// The filter `assignee` `=` `None`, `sprint` `=` 3 and the free text `search`, as applied.
fn none_sprint_search(search: Option<&str>) -> planner_business_contracts::dto::AppliedFilter {
    use planner_business_contracts::dto::{FilterField, FilterOp, FilterValue, SpecialValue};
    let mut filter = sprint_filter(3);
    filter.tokens.insert(
        0,
        common::token(
            FilterField::Assignee,
            FilterOp::Is,
            vec![FilterValue::Special(SpecialValue::None)],
        ),
    );
    filter.search = search.map(str::to_owned);
    filter
}

/// The typical board read, with `filter` as applied.
fn board_with(
    filter: planner_business_contracts::dto::AppliedFilter,
) -> planner_business_contracts::dto::BoardView {
    planner_business_contracts::dto::BoardView {
        filter,
        ..common::World::new(common::Variant::Typical).board_view
    }
}

/// The typical list read, with `filter` as applied.
fn list_with(
    filter: planner_business_contracts::dto::AppliedFilter,
) -> planner_business_contracts::dto::WorkItemRowsView {
    planner_business_contracts::dto::WorkItemRowsView {
        filter,
        ..common::World::new(common::Variant::Typical).wi_rows
    }
}

/// `view`, asked for with `order=desc`.
fn newest_first(
    mut view: planner_business_contracts::dto::WorkItemRowsView,
) -> planner_business_contracts::dto::WorkItemRowsView {
    view.page.order = Some(ListOrder::Desc);
    view
}

/// FR-VIEW-048 (web-api.md Work Item filter, WEBSITE canonical redirect): a full-page `GET` of
/// the list or a board whose query string is not byte-identical to the canonical form of the
/// filter applied (field order, an alias, a `+`, encoded brackets) is answered 303 to the
/// canonical address, without the remembered-board cookie; the canonical address is 200; an
/// htmx request is never redirected; an invalid filter is refused, not redirected.
#[tokio::test]
#[allow(
    clippy::too_many_lines,
    reason = "one case per row of the canonical redirect rule"
)]
async fn fr_view_048_a_non_canonical_full_page_is_redirected_to_the_canonical_address() {
    let canonical = "assignee=None&sprint=3&search=a%20b";
    for query in [
        "sprint=3&assignee=None&search=a%20b",
        "assignee=none&sprint=3&search=a%20b",
        "assignee=none&sprint=3&search=a+b",
        "assignee=None&sprint=3&search=a+b",
    ] {
        for (base, board) in [
            ("/projects/demo/workitems", false),
            ("/projects/demo/boards/1", true),
        ] {
            let app = App::scripted();
            let applied = none_sprint_search(Some("a b"));
            if board {
                app.services.boards().get_board.push_ok(board_with(applied));
            } else {
                app.services
                    .work_items()
                    .list_work_item_rows
                    .push_ok(list_with(applied));
            }
            let what = format!("{base}?{query}");
            let response = app.send(Req::get(&what).session()).await;
            assert_eq!(response.status, StatusCode::SEE_OTHER, "{what}");
            assert_eq!(
                response.header("location"),
                Some(format!("{base}?{canonical}").as_str()),
                "{what}"
            );
            assert_eq!(
                response.set_cookie("__Secure-planner_board"),
                None,
                "{what}"
            );
            // The `+` reached the business layer as a space; the alias as given.
            let pairs = if board {
                app.services.boards().get_board.calls()[0]
                    .3
                    .filter
                    .pairs
                    .clone()
            } else {
                app.services.work_items().list_work_item_rows.calls()[0]
                    .2
                    .filter
                    .pairs
                    .clone()
            };
            assert!(
                pairs.contains(&("search".to_owned(), "a b".to_owned())),
                "{what}: {pairs:?}"
            );
            // The same request from htmx: no redirect of the board; the list is always a page.
            let app = App::scripted();
            let applied = none_sprint_search(Some("a b"));
            if board {
                app.services.boards().get_board.push_ok(board_with(applied));
            } else {
                app.services
                    .work_items()
                    .list_work_item_rows
                    .push_ok(list_with(applied));
            }
            let response = app.send(Req::get(&what).session().htmx()).await;
            let status = if board {
                StatusCode::OK
            } else {
                StatusCode::SEE_OTHER
            };
            assert_eq!(response.status, status, "{what}");
        }
    }
    // The canonical addresses: 200.
    let app = App::scripted();
    app.services
        .work_items()
        .list_work_item_rows
        .push_ok(list_with(none_sprint_search(Some("a b"))));
    let what = format!("/projects/demo/workitems?{canonical}");
    let response = app.send(Req::get(&what).session()).await;
    assert_html(&response, StatusCode::OK, &what);
    let app = App::scripted();
    app.services
        .boards()
        .get_board
        .push_ok(board_with(none_sprint_search(Some("a b"))));
    let what = format!("/projects/demo/boards/1?{canonical}");
    let response = app.send(Req::get(&what).session()).await;
    assert_html(&response, StatusCode::OK, &what);
    // Keys decoded once: `not%5Btag%5D` is `not[tag]`.
    let app = App::scripted();
    app.send(
        Req::get("/projects/demo/workitems?not%5btag%5D=a%3A%3Ab&or%5Bkind%5D=task")
            .session()
            .htmx(),
    )
    .await;
    assert_eq!(
        app.services.work_items().list_work_item_rows.calls()[0]
            .2
            .filter
            .pairs,
        [
            ("not[tag]".to_owned(), "a::b".to_owned()),
            ("or[kind]".to_owned(), "task".to_owned())
        ]
    );
    // An invalid filter: the refusal, no redirect.
    let app = App::scripted();
    app.services
        .boards()
        .get_board
        .push_err(BusinessError::validation(
            "The filter is invalid.",
            vec![FieldError::new("sprint", FieldCode::Malformed, "FR-VIEW-036").with_value("x")],
        ));
    let response = app
        .send(Req::get("/projects/demo/boards/1?sprint=x").session())
        .await;
    assert_html(&response, StatusCode::BAD_REQUEST, "invalid");
    assert_eq!(response.set_cookie("__Secure-planner_board"), None);
}

/// The attributes of the remembered-board cookie of project `p` (security.md SE13).
fn assert_board_cookie_attributes(cookie: &str, p: &str) {
    let attributes = cookie_attributes(cookie);
    for attribute in [
        "secure".to_owned(),
        "httponly".to_owned(),
        "samesite=lax".to_owned(),
        format!("path=/projects/{p}/boards"),
        "max-age=31536000".to_owned(),
    ] {
        assert!(attributes.contains(&attribute), "{attribute}: {cookie}");
    }
    assert!(
        !attributes.iter().any(|a| a.starts_with("domain")),
        "{cookie}"
    );
}

/// FR-KBN-058, FR-KBN-060, FR-KBN-062, FR-KBN-064 (security.md SE13, Written): a 200 full board
/// page writes `__Secure-planner_board` with the board, its canonical filter encoded again for
/// the cookie, and the recent list (the incoming board then its `r` ids, the board shown
/// removed, 3 kept), and hands the `Recent` section to the business layer; a filter over 2,048
/// bytes is remembered as the board alone; a fragment, a 303, an error, a move and `/api/v1`
/// write none.
#[tokio::test]
#[allow(clippy::too_many_lines, reason = "one case per row of SE13, Written")]
async fn fr_kbn_060_064_the_board_page_writes_the_remembered_board_cookie() {
    // No cookie yet, no filter.
    let app = App::scripted();
    let response = app
        .send(Req::get("/projects/demo/boards/1").session())
        .await;
    assert_html(&response, StatusCode::OK, "unfiltered");
    let cookie = response
        .set_cookie("__Secure-planner_board")
        .expect("the remembered board");
    assert_eq!(cookie_value(cookie), "v1.1.");
    assert_board_cookie_attributes(cookie, "demo");
    assert_eq!(
        app.services.boards().get_board.calls()[0].3.recent,
        Vec::<u16>::new()
    );
    // A filter with `.`, `;`, `,`, a space and non-ASCII text, and an incoming cookie whose
    // board and `r` ids rotate; the request's single Cookie header holds both cookies.
    let app = App::scripted();
    let applied = none_sprint_search(Some("v1.2; a,b é"));
    let query = planner_web::filter::canonical_query(&applied);
    app.services.boards().get_board.push_ok(board_with(applied));
    let response = app
        .send(
            Req::get(&format!("/projects/demo/boards/1?{query}")).header(
                "cookie",
                &format!(
                    "__Host-planner_session={SESSION}; __Secure-planner_board=v1.2.tag%3Dbug.r=1-3-4"
                ),
            ),
        )
        .await;
    assert_html(&response, StatusCode::OK, &query);
    assert_eq!(
        app.services.boards().get_board.calls()[0].3.recent,
        [2, 1, 3, 4],
        "the Recent section: the remembered board, then `r` (FR-KBN-058)"
    );
    let cookie = response
        .set_cookie("__Secure-planner_board")
        .expect("the remembered board");
    let value = cookie_value(cookie);
    assert!(
        value.starts_with("v1.1.assignee%3DNone%26sprint%3D3%26search%3D"),
        "{value}"
    );
    assert!(value.ends_with(".r=2-3-4"), "{value}");
    assert!(
        value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_~%.=".contains(&b)),
        "cookie-octets only: {value}"
    );
    let parsed = planner_web::http::p8_cookies::parse_board_cookie(value).expect("parses");
    assert_eq!(parsed.query, query, "the canonical query round-trips");
    // Over 2,048 bytes: the board alone, never a shortened filter (FR-KBN-064).
    let app = App::scripted();
    let long = "x".repeat(2_100);
    let applied = planner_business_contracts::dto::AppliedFilter {
        tokens: Vec::new(),
        search: Some(long.clone()),
    };
    app.services.boards().get_board.push_ok(board_with(applied));
    let response = app
        .send(Req::get(&format!("/projects/demo/boards/1?search={long}")).session())
        .await;
    assert_html(&response, StatusCode::OK, "long");
    let cookie = response
        .set_cookie("__Secure-planner_board")
        .expect("cookie");
    assert_eq!(cookie_value(cookie), "v1.1.");
    // An htmx request, an error, a card page, a move and `/api/v1`: no cookie.
    let app = App::scripted();
    let response = app
        .send(Req::get("/projects/demo/boards/1").session().htmx())
        .await;
    assert_eq!(response.set_cookie("__Secure-planner_board"), None, "htmx");
    let app = App::scripted();
    app.services.boards().get_board.push_err(BusinessError::new(
        ErrorKind::NotFound,
        Code::NotFound,
        "No board.",
    ));
    let response = app
        .send(Req::get("/projects/demo/boards/9").session())
        .await;
    assert_eq!(response.status, StatusCode::NOT_FOUND);
    assert_eq!(response.set_cookie("__Secure-planner_board"), None, "error");
    let app = App::scripted();
    let response = app
        .send(
            Req::get("/projects/demo/boards/1/columns/1/cards?offset=10")
                .session()
                .htmx(),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(
        response.set_cookie("__Secure-planner_board"),
        None,
        "card page"
    );
    let app = App::scripted();
    let response = app
        .send(
            Req::new(Method::POST, "/projects/demo/boards/1/moves")
                .web_write()
                .form("wiid=10&from=1&to=2"),
        )
        .await;
    assert_eq!(response.status, StatusCode::NO_CONTENT);
    assert_eq!(response.set_cookie("__Secure-planner_board"), None, "move");
    let app = App::scripted();
    let response = app
        .send(Req::get("/api/v1/projects/demo/boards/1").bearer())
        .await;
    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.set_cookie("__Secure-planner_board"), None, "api");
}

/// FR-KBN-057, FR-KBN-061, FR-KBN-063, BR-KBN-007 (security.md SE13, Read for the redirect): a
/// full-page `GET /projects/{p}/boards` with an empty query string and a remembered board the
/// business layer accepts answers 303 to that board with the canonical form of the filter it
/// resolved leniently (stale tokens dropped); `all=1`, an htmx request, no cookie and a malformed
/// cookie read nothing and give the list (200), and so does any other parameter, by the address of the
/// list, which has `all=1`; a board the business layer no
/// longer gives (deleted, or not openable) gives the list.
#[tokio::test]
async fn fr_kbn_061_063_the_board_list_redirects_to_the_remembered_board() {
    use planner_business_contracts::dto::RememberedBoard;
    let with_cookie = |path: &str, value: &str| {
        Req::get(path).header(
            "cookie",
            &format!("__Host-planner_session={SESSION}; __Secure-planner_board={value}"),
        )
    };
    let app = App::scripted();
    app.services
        .boards()
        .remembered_board
        .push_ok(Some(RememberedBoard {
            board: planner_domain::ids::BoardId::new(2),
            filter: sprint_filter(3),
        }));
    let response = app
        .send(with_cookie(
            "/projects/demo/boards",
            "v1.2.sprint%3D3%26sprint%3D99%26release%3D7.r=1",
        ))
        .await;
    assert_eq!(
        response.status,
        StatusCode::SEE_OTHER,
        "{}",
        response.text()
    );
    assert_eq!(
        response.header("location"),
        Some("/projects/demo/boards/2?sprint=3")
    );
    let calls = app.services.boards().remembered_board.calls();
    assert_eq!(calls[0].2, 2);
    assert_eq!(
        calls[0].3.pairs,
        [
            ("sprint".to_owned(), "3".to_owned()),
            ("sprint".to_owned(), "99".to_owned()),
            ("release".to_owned(), "7".to_owned())
        ],
        "the remembered filter, decoded, for the lenient resolution"
    );
    assert_eq!(app.services.boards().list_boards.call_count(), 0);
    // No redirect: the list page.
    for (req, what) in [
        (with_cookie("/projects/demo/boards?all=1", "v1.2."), "all=1"),
        (with_cookie("/projects/demo/boards", "v1.2.").htmx(), "htmx"),
        (Req::get("/projects/demo/boards").session(), "no cookie"),
        (with_cookie("/projects/demo/boards", "v2.2."), "v2"),
        (
            with_cookie("/projects/demo/boards", "v1.70000."),
            "not a u16",
        ),
        (
            with_cookie("/projects/demo/boards", "v1.2.%FF"),
            "not UTF-8",
        ),
    ] {
        let app = App::scripted();
        let response = app.send(req).await;
        assert_html(&response, StatusCode::OK, what);
        assert!(
            app.services.boards().remembered_board.calls().is_empty(),
            "{what}: the cookie is not read"
        );
    }
    for (query, canonical) in [("page=1", "?all=1"), ("order=desc", "?all=1&order=desc")] {
        let app = App::scripted();
        list_of(
            &app,
            "/projects/demo/boards",
            2,
            desc_when(query.contains("desc")),
        );
        let response = app
            .send(with_cookie(
                &format!("/projects/demo/boards?{query}"),
                "v1.2.",
            ))
            .await;
        assert_eq!(response.status, StatusCode::SEE_OTHER, "{query}");
        assert_eq!(
            response.header("location"),
            Some(format!("/projects/demo/boards{canonical}").as_str())
        );
        assert_eq!(app.services.boards().remembered_board.calls().len(), 0);
    }
    // The board no longer exists, or the caller may not open it.
    let app = App::scripted();
    app.services.boards().remembered_board.push_ok(None);
    let response = app
        .send(with_cookie("/projects/demo/boards", "v1.9."))
        .await;
    assert_html(&response, StatusCode::OK, "stale board");
    assert!(response.is_page());
    assert_eq!(app.services.boards().list_boards.call_count(), 1);
}

/// FR-KBN-053…055, FR-KBN-058 (web-api.md WEBSITE routes, `/projects/{p}/boards/switcher`): the
/// switcher search fragment resolves the filter leniently on the board view, asks the business
/// layer for the boards matching `q` (the `Recent` section only without a search) and links
/// each with the canonical filter.
#[tokio::test]
async fn fr_kbn_053_055_the_switcher_search_keeps_the_filter() {
    use planner_business_contracts::dto::{FilterMode, FilterView};
    let app = App::scripted();
    app.services
        .views()
        .resolve_filter
        .push_ok(sprint_filter(3));
    let response = app
        .send(
            Req::get("/projects/demo/boards/switcher?current=1&q=Su&sprint=3&sprint=99")
                .header(
                    "cookie",
                    &format!("__Host-planner_session={SESSION}; __Secure-planner_board=v1.2..r=3"),
                )
                .htmx(),
        )
        .await;
    assert_html(&response, StatusCode::OK, "switcher");
    let resolve = app.services.views().resolve_filter.calls();
    assert_eq!(
        (resolve[0].2, resolve[0].4),
        (FilterView::Board, FilterMode::Remembered)
    );
    assert_eq!(
        resolve[0].3.pairs,
        [
            ("sprint".to_owned(), "3".to_owned()),
            ("sprint".to_owned(), "99".to_owned())
        ]
    );
    let switcher = app.services.boards().board_switcher.calls();
    assert_eq!(
        (switcher[0].2.clone(), switcher[0].3.as_deref()),
        (vec![2, 3], Some("Su")),
        "the business layer decides whether the recent boards show"
    );
    assert!(
        response
            .text()
            .contains(r#"href="/projects/demo/boards/2?sprint=3""#),
        "{}",
        response.text()
    );
    assert!(response.text().contains(r#"aria-current="true""#));
    // The text goes as typed, spaces included, and so does the rest without one.
    let app = App::scripted();
    let spaced = Req::get("/projects/demo/boards/switcher?current=1&q=%20Su%20");
    app.send(spaced.session().htmx()).await;
    assert_eq!(
        app.services.boards().board_switcher.calls()[0].3.as_deref(),
        Some(" Su ")
    );
    let app = App::scripted();
    app.send(
        Req::get("/projects/demo/boards/switcher?current=1")
            .header(
                "cookie",
                &format!("__Host-planner_session={SESSION}; __Secure-planner_board=v1.2..r=3"),
            )
            .htmx(),
    )
    .await;
    assert_eq!(app.services.boards().board_switcher.calls()[0].2, [2, 3]);
}

/// FR-VIEW-047 (web-api.md WEBSITE routes, `/projects/{p}/filter-values`): the suggestions
/// fragment passes the view, the field, the operator and the text to the business layer; a
/// `view` other than `list` or `board` is 400 `INVALID_REQUEST` with no operation.
#[tokio::test]
async fn fr_view_047_the_filter_values_fragment() {
    use planner_business_contracts::dto::FilterView;
    let app = App::scripted();
    let response = app
        .send(
            Req::get("/projects/demo/filter-values?view=board&field=assignee&op=not&q=an")
                .session()
                .htmx(),
        )
        .await;
    assert_html(&response, StatusCode::OK, "filter-values");
    let calls = app.services.views().filter_suggestions.calls();
    assert_eq!(
        (
            calls[0].2,
            calls[0].3.as_deref(),
            calls[0].4.as_deref(),
            calls[0].5.as_deref()
        ),
        (FilterView::Board, Some("assignee"), Some("not"), Some("an"))
    );
    // An empty name is no absence: the business layer refuses it.
    let app = App::scripted();
    app.services
        .views()
        .filter_suggestions
        .push_err(BusinessError::validation(
            "One or more fields are invalid.",
            vec![FieldError::new(
                "field",
                FieldCode::UnknownField,
                "FR-VIEW-036",
            )],
        ));
    let response = app
        .send(
            Req::get("/projects/demo/filter-values?view=list&field=&op=")
                .session()
                .htmx(),
        )
        .await;
    assert_eq!(response.status, StatusCode::BAD_REQUEST);
    let calls = app.services.views().filter_suggestions.calls();
    assert_eq!(
        (calls[0].3.as_deref(), calls[0].4.as_deref()),
        (Some(""), Some(""))
    );
    for view in ["", "?view=gantt"] {
        let app = App::scripted();
        let what = format!("/projects/demo/filter-values{view}");
        let response = app.send(Req::get(&what).session().htmx()).await;
        assert_html(&response, StatusCode::BAD_REQUEST, &what);
        assert!(response.text().contains("INVALID_REQUEST"), "{what}");
        assert_no_operation(&app.services, &what);
    }
}

/// FR-KBN-076, FR-VIEW-073, FR-VIEW-095 (web-api.md WEBSITE routes, `/projects/{p}/tag-search`): the
/// text goes to the business layer as typed, the answer names the tags that it finds and no other,
/// and its refusal is shown; an unknown or repeated parameter is 400 with no operation.
#[tokio::test]
async fn fr_kbn_076_the_search_of_the_tags_is_the_business_layers() {
    use planner_business_contracts::dto::TagOptions;
    let search = "/projects/demo/tag-search";
    let tags = common::World::new(common::Variant::Typical)
        .tag_options
        .tags;
    for (query, text, found) in [
        ("?q=%20Pri%20", Some(" Pri "), &tags[1..2]),
        ("?q=zzz", Some("zzz"), &[]),
        ("?q=", Some(""), &tags[..]),
        ("", None, &tags[..]),
    ] {
        let app = App::scripted();
        app.services.views().search_tags.push_ok(TagOptions {
            tags: found.to_vec(),
        });
        let uri = format!("{search}{query}");
        let response = app.send(Req::get(&uri).session().htmx()).await;
        assert_html(&response, StatusCode::OK, &uri);
        let calls = app.services.views().search_tags.calls();
        assert_eq!((calls[0].1.as_str(), calls[0].2.as_deref()), ("demo", text));
        for tag in &tags {
            assert_eq!(
                response
                    .text()
                    .contains(&format!("data-tag-id=\"{}\"", tag.id.get())),
                found.contains(tag),
                "{uri}: {tag:?}"
            );
        }
    }
    for (kind, code, status) in [
        (ErrorKind::Forbidden, Code::Forbidden, StatusCode::FORBIDDEN),
        (ErrorKind::NotFound, Code::NotFound, StatusCode::NOT_FOUND),
    ] {
        let app = App::scripted();
        app.services.views().search_tags.push_err(error(kind, code));
        let response = app
            .send(Req::get(&format!("{search}?q=a")).session().htmx())
            .await;
        assert_html(&response, status, code.as_str());
        assert!(response.text().contains(code.as_str()), "{code}");
    }
    for query in ["?q=a&limit=5", "?q=a&q=b"] {
        let app = App::scripted();
        let response = app
            .send(Req::get(&format!("{search}{query}")).session().htmx())
            .await;
        assert_html(&response, StatusCode::BAD_REQUEST, query);
        assert!(response.text().contains("INVALID_REQUEST"), "{query}");
        assert_no_operation(&app.services, query);
    }
}

/// The start of the out-of-band card body of Work Item 10.
const CARD_OOB: &str = r#"hx-swap-oob="outerHTML:.planner-card-body[data-wiid='10']""#;

/// A write from the drawer of Work Item 10, open on board 1.
fn drawer_write(method: Method, path: &str) -> Req {
    Req::new(method, &format!("/projects/demo/workitems/10{path}"))
        .web_write()
        .header("x-csrf-token", CSRF)
        .header(
            "hx-current-url",
            &format!("{ORIGIN}/projects/demo/boards/1"),
        )
}

/// The user of the typical fixture as a `viewer`.
fn viewer(app: &App) {
    let mut project = common::World::new(common::Variant::Typical).project;
    project.can_write = false;
    app.services.projects().project_context.push_ok(project);
}

/// FR-KBN-044, FR-KBN-073, FR-KBN-079 (web-api.md WEBSITE routes, Write responses, Drawer
/// context): the panel comes from the one read of the drawer, with the choices of a caller who may
/// write only; a write from the drawer on a board page appends the out-of-band card body of the
/// Work Item, read under `search=#<id>`; the same write elsewhere appends none.
#[tokio::test]
async fn fr_kbn_044_the_drawer_panel_and_its_card_updates() {
    for can_write in [true, false] {
        let app = App::scripted();
        if !can_write {
            viewer(&app);
        }
        let response = app
            .send(
                Req::get("/projects/demo/workitems/10/panel")
                    .session()
                    .htmx(),
            )
            .await;
        assert_html(&response, StatusCode::OK, "panel");
        assert!(!response.is_page());
        let text = response.text();
        assert!(
            text.contains(r#"<div id="wi-panel-head" hx-swap-oob="innerHTML">"#),
            "{text}"
        );
        assert_eq!(text.contains("data-autosave"), can_write, "{text}");
        assert_eq!(app.services.work_items().work_item_panel.calls()[0].2, 10);
        assert_eq!(app.services.work_items().get_work_item.call_count(), 0);
        let views = app.services.views();
        for reads in [
            views.assignee_options.call_count(),
            views.filter_options.call_count(),
            views.tag_options.call_count(),
        ] {
            assert_eq!(reads, usize::from(can_write));
        }
    }
    let oob = CARD_OOB;
    let app = App::scripted();
    let response = app
        .send(
            Req::new(Method::PATCH, "/projects/demo/workitems/10")
                .web_write()
                .header(
                    "hx-current-url",
                    &format!("{ORIGIN}/projects/demo/boards/1?tag=bug"),
                )
                .form("title=T&drawer=1"),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK, "{}", response.text());
    assert!(response.text().contains(oob), "{}", response.text());
    // One body for the cards of every column, so it shows every tag (FR-KBN-040).
    let body = &response.text()[response.text().find(oob).expect("the card body")..];
    for link in [
        r#"class="text-reset" data-card-tag="1"><"#,
        r#"class="text-reset" data-card-tag="2"><"#,
    ] {
        assert!(body.contains(link), "{link}: {body}");
    }
    let read = app.services.boards().get_board.calls();
    assert_eq!(read[0].2, 1);
    assert_eq!(
        read[0].3.filter.pairs,
        [("search".to_owned(), "#10".to_owned())]
    );
    for (current, form) in [
        (
            format!("{ORIGIN}/projects/demo/boards/1"),
            "title=T&place=page",
        ),
        (
            format!("{ORIGIN}/projects/demo/workitems/10"),
            "title=T&drawer=1",
        ),
        (
            "https://evil.example/projects/demo/boards/1".to_owned(),
            "title=T&drawer=1",
        ),
    ] {
        let app = App::scripted();
        let response = app
            .send(
                Req::new(Method::PATCH, "/projects/demo/workitems/10")
                    .web_write()
                    .header("hx-current-url", &current)
                    .form(form),
            )
            .await;
        assert_eq!(response.status, StatusCode::OK, "{current}");
        assert!(!response.text().contains("hx-swap-oob"), "{current} {form}");
    }
}

/// FR-KBN-076, FR-KBN-077: each section of the drawer is read on its own; `edit=1` gives its form
/// with the level of the `PATCH`; an unknown section, or `edit=1` on one without a form, is 404
/// before any read.
#[tokio::test]
async fn fr_kbn_077_each_section_of_the_drawer() {
    let path = |section: &str| format!("/projects/demo/workitems/10/panel/{section}");
    let forms = ["main", "planend", "planstart", "starteddt", "parent"];
    let choices = ["assignee", "tags", "sprint", "release"];
    for section in forms.iter().chain(&choices) {
        let app = App::scripted();
        let response = app.send(Req::get(&path(section)).session().htmx()).await;
        assert_html(&response, StatusCode::OK, section);
        let text = response.text();
        assert!(
            text.contains(&format!("id=\"wi-panel-{section}\"")),
            "{section}: {text}"
        );
        assert!(!text.contains("data-restore"), "{section}: {text}");
        assert!(!text.contains("hx-swap-oob"), "{section}: {text}");
        assert_eq!(
            app.services.views().tag_options.call_count(),
            usize::from(choices.contains(section)),
            "{section}: the choices are read only for a section that shows them"
        );
    }
    for section in forms {
        let edit = format!("{}?edit=1", path(section));
        let app = App::scripted();
        let response = app.send(Req::get(&edit).session().htmx()).await;
        assert_html(&response, StatusCode::OK, &edit);
        let field = format!(r#"<input type="hidden" name="section" value="{section}">"#);
        assert!(response.text().contains(&field), "{}", response.text());
        assert_eq!(app.services.projects().write_context.call_count(), 1);
        // A viewer reads the section but gets no form.
        let app = App::scripted();
        app.services
            .projects()
            .write_context
            .push_err(error(ErrorKind::Forbidden, Code::Forbidden).with_requirement("FR-ACC-024"));
        let response = app.send(Req::get(&edit).session().htmx()).await;
        assert_eq!(response.status, StatusCode::FORBIDDEN, "{edit}");
        assert!(!response.text().contains("data-restore"), "{edit}");
    }
    let unknown = ["title", "Main", "blocks"].map(path);
    let formless = choices.map(|section| format!("{}?edit=1", path(section)));
    for missing in unknown.iter().chain(&formless) {
        let app = App::scripted();
        let response = app.send(Req::get(missing).session().htmx()).await;
        assert_eq!(response.status, StatusCode::NOT_FOUND, "{missing}");
        assert_no_operation(&app.services, missing);
    }
    // An unknown Work Item is the refusal of the read.
    let app = App::scripted();
    app.services
        .work_items()
        .work_item_panel
        .push_err(error(ErrorKind::NotFound, Code::NotFound));
    let response = app.send(Req::get(&path("main")).session().htmx()).await;
    assert_eq!(response.status, StatusCode::NOT_FOUND);
}

/// FR-KBN-076, FR-KBN-077: a save of the drawer passes its own field only; the answer is the
/// section named, as now stored, or nothing but the cards for a value saved on the choice; a
/// parent also refreshes the link at the top of the drawer.
#[tokio::test]
#[allow(clippy::too_many_lines, reason = "one case per field of the drawer")]
async fn fr_kbn_076_077_a_save_changes_its_field_only() {
    use planner_business_contracts::dto::WorkItemPatch;
    let date = || Some(Some("2026-12-31".to_owned()));
    let cases: [(&str, Option<&str>, WorkItemPatch); 9] = [
        (
            "title=T",
            Some("main"),
            WorkItemPatch {
                title: Some(Some("T".to_owned())),
                ..WorkItemPatch::default()
            },
        ),
        (
            "desc=D",
            Some("main"),
            WorkItemPatch {
                desc: Some(Some("D".to_owned())),
                ..WorkItemPatch::default()
            },
        ),
        (
            "planend=2026-12-31",
            Some("planend"),
            WorkItemPatch {
                planend: date(),
                ..WorkItemPatch::default()
            },
        ),
        (
            "planstart=2026-12-31",
            Some("planstart"),
            WorkItemPatch {
                planstart: date(),
                ..WorkItemPatch::default()
            },
        ),
        (
            "starteddt=&starteddt_stored=",
            Some("starteddt"),
            WorkItemPatch {
                starteddt: Some(Some(String::new())),
                starteddt_stored: Some(String::new()),
                ..WorkItemPatch::default()
            },
        ),
        (
            "parent=2",
            Some("parent"),
            WorkItemPatch {
                parent: Some(Some("2".to_owned())),
                ..WorkItemPatch::default()
            },
        ),
        (
            "assignee=3",
            None,
            WorkItemPatch {
                assignee: Some(Some(UserInput::from(3))),
                ..WorkItemPatch::default()
            },
        ),
        (
            "sprint=",
            None,
            WorkItemPatch {
                sprint: Some(Some(String::new())),
                ..WorkItemPatch::default()
            },
        ),
        (
            "release=2",
            None,
            WorkItemPatch {
                release: Some(Some("2".to_owned())),
                ..WorkItemPatch::default()
            },
        ),
    ];
    for (field, section, patch) in cases {
        let app = App::scripted();
        let form = section.map_or_else(
            || format!("{field}&drawer=1"),
            |section| format!("{field}&drawer=1&section={section}"),
        );
        let response = app.send(drawer_write(Method::PATCH, "").form(form)).await;
        assert_html(&response, StatusCode::OK, field);
        assert_eq!(
            app.services.work_items().update_work_item.calls()[0].3,
            patch,
            "{field}"
        );
        let text = response.text();
        assert!(text.contains(CARD_OOB), "{field}: {text}");
        match section {
            Some(section) => assert!(
                text.contains(&format!("id=\"wi-panel-{section}\""))
                    && !text.contains("data-restore"),
                "{field}: {text}"
            ),
            None => assert!(
                text.trim_start()
                    .starts_with("<div class=\"card-body planner-card-body\""),
                "{field}: {text}"
            ),
        }
        assert_eq!(
            text.contains(r#"<div id="wi-panel-parent-link" hx-swap-oob="innerHTML">"#),
            section == Some("parent"),
            "{field}: {text}"
        );
    }
    // A section that is unknown or has no form changes nothing.
    for section in ["", "title", "sprint", "tags"] {
        let app = App::scripted();
        let response = app
            .send(
                drawer_write(Method::PATCH, "").form(format!("title=T&drawer=1&section={section}")),
            )
            .await;
        assert_eq!(response.status, StatusCode::BAD_REQUEST, "{section:?}");
        assert!(response.text().contains("INVALID_REQUEST"), "{section:?}");
        assert_no_operation(&app.services, section);
    }
}

/// FR-KBN-076, FR-KBN-079: a tag applied or removed in the drawer answers with the tags shown and
/// the cards; closing and reopening answer with the section `main` and the cards; a deletion
/// answers nothing.
#[tokio::test]
async fn fr_kbn_076_079_the_other_writes_of_the_drawer() {
    for method in [Method::PUT, Method::DELETE] {
        let app = App::scripted();
        let mut request = drawer_write(method.clone(), "/tags/1?drawer=1");
        if method == Method::PUT {
            request = request.form("");
        }
        let response = app.send(request).await;
        assert_html(&response, StatusCode::OK, method.as_str());
        let text = response.text();
        assert!(
            text.trim_start()
                .starts_with(r#"<span data-panel-tag="1">"#),
            "{text}"
        );
        assert!(text.contains(CARD_OOB), "{text}");
        assert_eq!(app.services.views().tag_options.call_count(), 0);
    }
    for action in ["close", "reopen"] {
        let app = App::scripted();
        let response = app
            .send(drawer_write(Method::POST, &format!("/{action}")).form("drawer=1"))
            .await;
        assert_html(&response, StatusCode::OK, action);
        let text = response.text();
        assert!(text.contains(r#"id="wi-panel-main""#), "{action}: {text}");
        assert!(text.contains(CARD_OOB), "{action}: {text}");
    }
    let app = App::scripted();
    let response = app.send(drawer_write(Method::DELETE, "?drawer=1")).await;
    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.text(), "");
    assert_eq!(response.header("hx-refresh"), None);
}

/// FR-KBN-042, FR-WI-039 (web-api.md WEBSITE routes, Board page context): the dialog of a
/// column, read without the options of the other fields, posts the column's tag and
/// `context=board`; the creation passes the tags and answers
/// 200 with `HX-Redirect` to the board as shown (`HX-Current-URL`, same origin, the filter
/// kept), or to the plain board address otherwise. `closed`, or a column of no board, gives no
/// form (404).
#[tokio::test]
async fn fr_kbn_042_create_from_a_column() {
    let app = App::scripted();
    let response = app
        .send(
            Req::get("/projects/demo/boards/1/columns/2/new")
                .session()
                .htmx(),
        )
        .await;
    assert_html(&response, StatusCode::OK, "column form");
    let views = app.services.views();
    assert_eq!(views.filter_options.calls().len(), 0);
    assert_eq!(views.assignee_options.calls().len(), 0);
    let text = response.text();
    assert!(text.contains(r#"id="board-dialog""#), "a dialog: {text}");
    assert!(text.contains(r#"name="context" value="board""#), "{text}");
    assert!(
        text.contains(r#"name="tag" value="1""#),
        "the column's tag: {text}"
    );
    let calls = app.services.boards().creation_column.calls();
    assert_eq!((calls[0].2, calls[0].3), (1, 2));
    let app = App::scripted();
    let open = common::World::new(common::Variant::Typical).board.columns[0].clone();
    app.services.boards().creation_column.push_ok(
        planner_business_contracts::dto::CreationColumn {
            column: open,
            kinds: vec![planner_domain::enums::WorkItemKind::Spike],
        },
    );
    let response = app
        .send(
            Req::get("/projects/demo/boards/1/columns/1/new")
                .session()
                .htmx(),
        )
        .await;
    assert_html(&response, StatusCode::OK, "open form");
    assert!(!response.text().contains(r#"name="tag""#), "open: no tag");
    assert_eq!(
        response.text().matches("<option value=").count(),
        2,
        "the empty choice and the kind given: {}",
        response.text()
    );
    // Which columns take a Work Item is the business layer's.
    let app = App::scripted();
    app.services
        .boards()
        .creation_column
        .push_err(error(ErrorKind::NotFound, Code::NotFound));
    let what = "/projects/demo/boards/1/columns/4/new";
    let response = app.send(Req::get(what).session().htmx()).await;
    assert_eq!(response.status, StatusCode::NOT_FOUND, "{what}");
    for (current, location) in [
        (
            format!("{ORIGIN}/projects/demo/boards/1?tag=bug"),
            "/projects/demo/boards/1?tag=bug",
        ),
        (
            "https://evil.example/projects/demo/boards/1?tag=bug".to_owned(),
            "/projects/demo/boards",
        ),
    ] {
        let app = App::scripted();
        let response = app
            .send(
                Req::new(Method::POST, "/projects/demo/workitems")
                    .web_write()
                    .header("hx-current-url", &current)
                    .form("kind=task&title=T&desc=D&tag=1&tag=3&context=board"),
            )
            .await;
        assert_eq!(response.status, StatusCode::OK, "{}", response.text());
        assert_eq!(response.header("hx-redirect"), Some(location), "{current}");
        assert_eq!(
            app.services.work_items().create_work_item.calls()[0].2.tags,
            ["1", "3"]
        );
    }
}

/// FR-KBN-036, FR-KBN-037 (W22; web-api.md WEBSITE routes): the WIP limit form passes the
/// value as given, empty included, and answers the column header, read under the filter of
/// the board shown; `Move to start` / `Move to end` pass `wiid` and `place` (FR-KBN-043).
#[tokio::test]
async fn fr_kbn_036_043_the_column_controls() {
    for (form, want) in [
        ("wip_limit=5&context=board", Some(Some("5".to_owned()))),
        (
            "wip_limit=%205%20&context=board",
            Some(Some(" 5 ".to_owned())),
        ),
        ("wip_limit=&context=board", Some(Some(String::new()))),
        ("wip_limit=abc&context=board", Some(Some("abc".to_owned()))),
        ("wip_limit=1.5&context=board", Some(Some("1.5".to_owned()))),
        ("context=board", None),
    ] {
        let app = App::scripted();
        let response = app
            .send(
                Req::new(Method::PATCH, "/projects/demo/boards/1/columns/2")
                    .web_write()
                    .header(
                        "hx-current-url",
                        &format!("{ORIGIN}/projects/demo/boards/1?tag=bug"),
                    )
                    .form(form),
            )
            .await;
        assert_eq!(
            response.status,
            StatusCode::OK,
            "{form}: {}",
            response.text()
        );
        assert!(response.text().contains(r#"id="col-2-header""#), "{form}");
        assert!(
            response.text().contains(r#"id="col-2-title">Bug</h2>"#),
            "{form}: the capitalised name of the tag (FR-KBN-065)"
        );
        assert_eq!(
            app.services.boards().set_wip_limit.calls()[0].4.wip_limit,
            want,
            "{form}"
        );
        assert_eq!(
            app.services.boards().get_board.calls()[0].3.filter.pairs,
            [("tag".to_owned(), "bug".to_owned())],
            "{form}: the count under the board's filter"
        );
    }
    for (form, wiid, place) in [
        ("wiid=10&place=start", Some("10"), Some("start")),
        ("wiid=11&place=end", Some("11"), Some("end")),
    ] {
        let app = App::scripted();
        let response = app
            .send(
                Req::new(Method::PUT, "/projects/demo/boards/1/columns/2/order")
                    .web_write()
                    .form(form),
            )
            .await;
        assert_eq!(response.status, StatusCode::NO_CONTENT, "{form}");
        let call = &app.services.boards().reorder_column.calls()[0].4;
        assert_eq!(
            (call.wiid.as_deref(), call.place.as_deref()),
            (wiid, place),
            "{form}"
        );
        assert!(call.wiids.is_empty(), "{form}");
    }
}

/// FR-KBN-043: after a card moved to an end, the page shows the places of the card that the business
/// layer names, whatever the text of the request; the other form names none.
#[tokio::test]
async fn a_card_moved_to_an_end_is_the_one_the_business_layer_names() {
    let shown = format!("{ORIGIN}/projects/demo/boards/1");
    for (form, moved, status) in [
        ("wiid=x&place=end", Some(common::wid(10)), StatusCode::OK),
        ("wiid=10&wiid=11", None, StatusCode::NO_CONTENT),
    ] {
        let app = App::scripted();
        app.services.boards().reorder_column.push_ok(moved);
        let response = app
            .send(
                Req::new(Method::PUT, "/projects/demo/boards/1/columns/2/order")
                    .web_write()
                    .header("hx-current-url", &shown)
                    .form(form),
            )
            .await;
        assert_eq!(response.status, status, "{form}");
        let places = app.services.boards().card_places.calls();
        let asked: Vec<u32> = places.iter().map(|call| call.3).collect();
        let named: Vec<u32> = moved.iter().map(|id| id.get()).collect();
        assert_eq!(asked, named, "{form}");
    }
}

/// web-api.md Pagination, `order`; FR-PLT-034: the links of a list, and the address of its last page,
/// carry the order that the business layer read and gives with the page, not one read again from the
/// address.
#[tokio::test]
async fn the_links_of_a_list_carry_the_order_the_business_layer_read() {
    let w = common::World::new(common::Variant::Typical);
    let page = |order| {
        let mut page = common::paged(w.tokens.items.clone(), 120, 1);
        page.order = order;
        page
    };
    for (query, order, carried) in [
        ("order=%20desc%20", Some(ListOrder::Desc), "order=desc"),
        ("order=asc", Some(ListOrder::Asc), "order=asc"),
        ("", None, ""),
    ] {
        let app = App::scripted();
        app.services
            .authentication()
            .list_tokens
            .push_ok(page(order));
        let uri = format!("/tokens?{query}");
        let response = app.send(Req::get(&uri).session()).await;
        assert_html(&response, StatusCode::OK, &uri);
        let separator = if carried.is_empty() { "" } else { "&amp;" };
        let next = format!("/tokens?{carried}{separator}page=2\"");
        assert!(
            response.text().replace("&#38;", "&amp;").contains(&next),
            "{uri}: no link {next}"
        );

        let app = App::scripted();
        app.services
            .authentication()
            .list_tokens
            .push_ok(page(order));
        let beyond = format!("/tokens?page=9&{query}");
        let response = app.send(Req::get(&beyond).session()).await;
        assert_eq!(response.status, StatusCode::SEE_OTHER, "{beyond}");
        let mark = if carried.is_empty() { "" } else { "&" };
        assert_eq!(
            response.header("location"),
            Some(format!("/tokens?{carried}{mark}page=3").as_str()),
            "{beyond}"
        );
    }
    // The Work Item list has one address for each content: that of the order read (FR-VIEW-048).
    let app = App::scripted();
    let mut rows = w.wi_rows.clone();
    rows.filter = planner_business_contracts::dto::AppliedFilter::default();
    rows.page.order = Some(ListOrder::Desc);
    app.services.work_items().list_work_item_rows.push_ok(rows);
    let response = app
        .send(Req::get("/projects/demo/workitems?order=%20desc").session())
        .await;
    assert_eq!(response.status, StatusCode::SEE_OTHER);
    assert_eq!(
        response.header("location"),
        Some("/projects/demo/workitems?order=desc")
    );
    // The comments of the drawer.
    let app = App::scripted();
    let mut comments = common::paged(w.comments.items.clone(), 120, 1);
    comments.order = Some(ListOrder::Desc);
    let list = common::comment_list(comments);
    app.services.comments().list_comments.push_ok(list);
    let response = app
        .send(
            Req::get("/projects/demo/workitems/10/comments?order=%20desc")
                .session()
                .htmx(),
        )
        .await;
    assert_html(&response, StatusCode::OK, "comments");
    assert!(
        response.text().contains(&attribute(
            "hx-get",
            "/projects/demo/workitems/10/comments?order=desc&page=2"
        )),
        "{}",
        response.text()
    );
}

/// A reorder reaches the business layer as given on both paths, the two forms together included
/// (FR-KBN-025, FR-KBN-043): the form and the body that say the same give the same input.
#[tokio::test]
async fn a_reorder_is_passed_on_as_given_by_both_paths() {
    use planner_business_contracts::dto::ColumnOrderInput;
    let order = |wiids: &[u32], wiid: Option<u32>, place: Option<&str>| ColumnOrderInput {
        wiids: wiids.iter().map(ToString::to_string).collect(),
        wiid: wiid.map(|id| id.to_string()),
        place: place.map(str::to_owned),
    };
    for (form, body, want) in [
        (
            "wiid=11&wiid=10",
            r#"{"wiids": [11, 10]}"#,
            order(&[11, 10], None, None),
        ),
        (
            "wiid=11&wiid=10&place=start",
            r#"{"wiids": [11, 10], "place": "start"}"#,
            order(&[11, 10], None, Some("start")),
        ),
        (
            "wiid=11&place=end",
            r#"{"wiid": 11, "place": "end"}"#,
            order(&[], Some(11), Some("end")),
        ),
        (
            "place=end",
            r#"{"place": "end"}"#,
            order(&[], None, Some("end")),
        ),
        ("", r#"{"wiids": []}"#, order(&[], None, None)),
    ] {
        let path = "/projects/demo/boards/1/columns/2/order";
        for request in [
            Req::new(Method::PUT, path).web_write().form(form),
            Req::new(Method::PUT, &format!("/api/v1{path}"))
                .bearer()
                .json(body),
        ] {
            let app = App::scripted();
            let response = app.send(request).await;
            assert_eq!(response.status, StatusCode::NO_CONTENT, "{form}");
            let calls = app.services.boards().reorder_column.calls();
            assert_eq!(calls[0].4, want, "{form}");
        }
    }
}

/// FR-KBN-034, FR-KBN-035 (web-api.md WEBSITE routes, Board drag and drop): a move sent from
/// the page of the board answers where the business layer says the cards now are, under the
/// filter of that page; sent from anywhere else, or when that read fails, it answers 204: the
/// move is applied all the same.
#[tokio::test]
async fn a_card_move_answers_the_places_the_business_layer_gives() {
    let send = async |app: &App, current: Option<&str>| {
        let mut request = Req::new(Method::POST, "/projects/demo/boards/1/moves")
            .web_write()
            .form("wiid=10&from=1&to=2");
        if let Some(current) = current {
            request = request.header("hx-current-url", current);
        }
        app.send(request).await
    };
    let shown = format!("{ORIGIN}/projects/demo/boards/1?tag=bug&search=a%20b");
    let app = App::scripted();
    let response = send(&app, Some(&shown)).await;
    assert_html(&response, StatusCode::OK, "places");
    let text = response.text();
    assert!(text.contains("data-card-places"), "{text}");
    assert!(text.contains(r#"<ul data-after="7">"#), "{text}");
    let calls = app.services.boards().card_places.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!((calls[0].2, calls[0].3), (1, 10));
    assert_eq!(
        calls[0].4.pairs,
        [
            ("tag".to_owned(), "bug".to_owned()),
            ("search".to_owned(), "a b".to_owned())
        ]
    );
    assert_eq!(app.services.boards().get_board.call_count(), 0);

    let other = format!("{ORIGIN}/projects/demo/boards/2");
    for current in [
        None,
        Some(other.as_str()),
        Some("https://evil.example/projects/demo/boards/1"),
    ] {
        let app = App::scripted();
        let response = send(&app, current).await;
        assert_eq!(response.status, StatusCode::NO_CONTENT, "{current:?}");
        assert_eq!(app.services.boards().card_places.call_count(), 0);
    }
    let app = App::scripted();
    app.services
        .boards()
        .card_places
        .push_err(error(ErrorKind::NotFound, Code::NotFound));
    assert_eq!(
        send(&app, Some(&shown)).await.status,
        StatusCode::NO_CONTENT
    );
    let app = App::scripted();
    app.services
        .boards()
        .move_card
        .push_err(error(ErrorKind::NotFound, Code::NotFound));
    assert_eq!(send(&app, Some(&shown)).await.status, StatusCode::NOT_FOUND);
    assert_eq!(app.services.boards().card_places.call_count(), 0);
}

/// FR-KBN-066, FR-KBN-068 (web-api.md WEBSITE routes): `Save` of the configuration form passes
/// the new configuration and, with `base=1`, the one the form was opened with, a board without
/// tag columns included; a form that states no columns (`columns=1`) leaves them; it answers 200 with `HX-Redirect` to the board as shown. A stale form
/// is the 409 error fragment asking to reload.
#[tokio::test]
async fn fr_kbn_068_the_configuration_form_states_its_base() {
    use planner_business_contracts::dto::BoardBase;
    let base = |name: &str, tags: &[u16]| {
        Some(Some(BoardBase {
            name: Some(name.to_owned()),
            tags: Some(tags.iter().map(ToString::to_string).collect()),
        }))
    };
    let save = |form: &str| {
        Req::new(Method::PATCH, "/projects/demo/boards/1")
            .web_write()
            .header(
                "hx-current-url",
                &format!("{ORIGIN}/projects/demo/boards/1?sprint=3"),
            )
            .form(form)
    };
    let tags = |tags: &[&str]| Some(tags.iter().map(|tag| (*tag).to_owned()).collect::<Vec<_>>());
    for (form, tags, want) in [
        (
            "name=B&columns=1&tag=2&tag=1&context=board&base=1&base_name=A&base_tag=1&base_tag=2",
            tags(&["2", "1"]),
            base("A", &[1, 2]),
        ),
        (
            "name=B&columns=1&context=board&base=1&base_name=A",
            tags(&[]),
            base("A", &[]),
        ),
        ("name=B&tag=1&context=board", tags(&["1"]), None),
        ("name=B&context=board", None, None),
        (
            "name=B&context=board&base=1&base_name=A",
            None,
            base("A", &[]),
        ),
        // A field of the starting configuration states it, without the marker.
        (
            "name=B&base=0&base_name=A&base_tag=1",
            None,
            base("A", &[1]),
        ),
        (
            "name=B&base_tag=1",
            None,
            Some(Some(BoardBase {
                name: None,
                tags: Some(vec!["1".to_owned()]),
            })),
        ),
    ] {
        let app = App::scripted();
        let response = app.send(save(form)).await;
        assert_eq!(response.status, StatusCode::OK, "{form}");
        assert_eq!(
            response.header("hx-redirect"),
            Some("/projects/demo/boards/1?sprint=3"),
            "{form}"
        );
        let calls = app.services.boards().update_board.calls();
        let patch = &calls[0].3;
        assert_eq!(patch.name, Some(Some("B".to_owned())), "{form}");
        assert_eq!(patch.tags, tags, "{form}");
        assert_eq!(patch.base, want, "{form}");
    }
    let app = App::scripted();
    app.services
        .boards()
        .update_board
        .push_err(error(ErrorKind::Conflict, Code::KbnBoardChanged).with_requirement("FR-KBN-068"));
    let response = app
        .send(save("name=B&context=board&base=1&base_name=A"))
        .await;
    assert_html(&response, StatusCode::CONFLICT, "stale");
    assert_eq!(response.header("hx-retarget"), Some("#errors"));
    let text = response.text();
    assert!(text.contains("KBN_BOARD_CHANGED"), "{text}");
    assert!(text.contains("Reload the page"), "{text}");
}

/// FR-KBN-047…049, FR-KBN-070 (web-api.md WEBSITE routes): `Create list` and `Remove list` name
/// their own column and answer 200 with `HX-Redirect` to the board as shown; the drag names the
/// column and its neighbour and answers the columns in the order of the business layer, with and
/// without `HX-Request`.
#[tokio::test]
async fn fr_kbn_070_each_column_write_names_its_own_column() {
    let shown = format!("{ORIGIN}/projects/demo/boards/1?sprint=3");
    let app = App::scripted();
    let response = app
        .send(
            Req::new(Method::POST, "/projects/demo/boards/1/columns")
                .web_write()
                .header("hx-current-url", &shown)
                .form("tag=3"),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(
        response.header("hx-redirect"),
        Some("/projects/demo/boards/1?sprint=3")
    );
    let calls = app.services.boards().add_column.calls();
    assert_eq!((calls[0].2, calls[0].3.tag.as_deref()), (1, Some("3")));
    // An empty choice reaches the business layer as given: its `REQUIRED` on `tags`.
    for (form, tag) in [("", None), ("tag=", Some(""))] {
        let app = App::scripted();
        app.services
            .boards()
            .add_column
            .push_err(BusinessError::validation(
                "One or more fields are invalid.",
                vec![FieldError::new("tags", FieldCode::Required, "FR-KBN-048")],
            ));
        let response = app
            .send(
                Req::new(Method::POST, "/projects/demo/boards/1/columns")
                    .web_write()
                    .form(form),
            )
            .await;
        assert_html(&response, StatusCode::BAD_REQUEST, form);
        assert_eq!(
            app.services.boards().add_column.calls()[0].3.tag.as_deref(),
            tag
        );
        assert_eq!(
            field_entries(response.text()),
            [(
                "tags".to_owned(),
                "REQUIRED".to_owned(),
                "FR-KBN-048".to_owned()
            )]
        );
    }

    let app = App::scripted();
    let response = app
        .send(
            Req::new(Method::DELETE, "/projects/demo/boards/1/columns/2")
                .web_write()
                .header("x-csrf-token", CSRF)
                .header("hx-current-url", &shown),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(
        response.header("hx-redirect"),
        Some("/projects/demo/boards/1?sprint=3")
    );
    let calls = app.services.boards().remove_column.calls();
    assert_eq!((calls[0].2, calls[0].3), (1, 2));

    for htmx in [false, true] {
        let app = App::scripted();
        let mut request = Req::new(Method::PUT, "/projects/demo/boards/1/columns/2/place")
            .session()
            .origin()
            .header("x-csrf-token", CSRF)
            .form("anchor=3&place=before");
        if htmx {
            request = request.htmx();
        }
        let response = app.send(request).await;
        assert_html(&response, StatusCode::OK, "order");
        let order: Vec<&str> = response
            .text()
            .split("data-column-id=\"")
            .skip(1)
            .filter_map(|rest| rest.split('"').next())
            .collect();
        let board = common::World::new(common::Variant::Typical).board;
        let given: Vec<String> = board
            .columns
            .iter()
            .map(|c| c.id.get().to_string())
            .collect();
        assert_eq!(order, given, "htmx {htmx}");
        let calls = app.services.boards().place_column.calls();
        let (_, _, board, column, input) = &calls[0];
        assert_eq!((*board, *column), (1, 2));
        assert_eq!(
            (input.anchor.as_deref(), input.place.as_deref()),
            (Some("3"), Some("before"))
        );
    }
}

/// FR-KBN-070, FR-PLT-010: the refusal of a drag or a removal whose column is gone says so.
#[tokio::test]
async fn fr_kbn_070_a_missing_column_is_named_in_the_refusal() {
    let gone = || error(ErrorKind::NotFound, Code::NotFound).with_requirement("FR-KBN-070");
    let app = App::scripted();
    app.services.boards().remove_column.push_err(gone());
    app.services.boards().place_column.push_err(gone());
    for request in [
        Req::new(Method::DELETE, "/projects/demo/boards/1/columns/9"),
        Req::new(Method::PUT, "/projects/demo/boards/1/columns/9/place")
            .form("anchor=3&place=before"),
    ] {
        let response = app
            .send(request.web_write().header("x-csrf-token", CSRF))
            .await;
        assert_html(&response, StatusCode::NOT_FOUND, "gone");
        assert!(!response.is_page());
        assert!(
            response.text().contains("no longer on the board"),
            "{}",
            response.text()
        );
    }
}

/// FR-KBN-043, LA36: `Move to start` and `Move to end` from the page of the board answer where the
/// business layer says the card is, under the filter of the page, as a move does; the order of a
/// drag, which names no card apart, and a request from elsewhere, 204.
#[tokio::test]
async fn fr_kbn_043_a_card_sent_to_an_end_answers_its_place() {
    let path = "/projects/demo/boards/1/columns/2/order";
    let shown = format!("{ORIGIN}/projects/demo/boards/1?tag=bug");
    for (form, current, places) in [
        ("wiid=10&place=end", Some(shown.as_str()), 1),
        ("wiid=10&wiid=11", Some(shown.as_str()), 0),
        ("wiid=10&place=end", None, 0),
    ] {
        let app = App::scripted();
        // The card named, which the first form has and the order of a drag has not.
        let moved = form.contains("place").then(|| common::wid(10));
        app.services.boards().reorder_column.push_ok(moved);
        let mut request = Req::new(Method::PUT, path).web_write().form(form);
        if let Some(current) = current {
            request = request.header("hx-current-url", current);
        }
        let response = app.send(request).await;
        let calls = app.services.boards().card_places.calls();
        assert_eq!(calls.len(), places, "{form} {current:?}");
        let Some(call) = calls.first() else {
            assert_eq!(response.status, StatusCode::NO_CONTENT, "{form}");
            continue;
        };
        assert_html(&response, StatusCode::OK, form);
        assert!(response.text().contains("data-card-places"));
        assert_eq!((call.2, call.3), (1, 10));
        assert_eq!(call.4.pairs, [("tag".to_owned(), "bug".to_owned())]);
    }
}

/// The routes whose query string is the filter: the business layer reads every name of it, and refuses
/// one that it does not know. The switcher asks for it leniently (FR-KBN-063).
const FILTERED: [&str; 15] = [
    "/admin/projects",
    "/admin/projects/{}",
    "/admin/users",
    "/admin/audit",
    "/projects",
    "/projects/{}/audit",
    "/projects/{}/boards",
    "/projects/{}/members",
    "/projects/{}/tags",
    "/projects/{}/workitems",
    "/projects/{}/sprints",
    "/projects/{}/releases",
    "/projects/{}/boards/switcher",
    "/projects/{}/boards/{}",
    "/projects/{}/boards/{}/columns/{}/cards",
];

/// The routes that another party calls, whose unknown parameters OAuth 2.0 says to ignore (RFC 6749,
/// 3.1 and 4.1.2).
const OF_ANOTHER_PARTY: [&str; 2] = ["/oauth/authorize", "/auth/callback"];

/// The address of the route `path`, whose parameters have no name.
fn address_of(path: &str) -> String {
    let mut before = "";
    path.split('/')
        .map(|segment| {
            let value = match (segment, before) {
                ("{}", "projects") => "demo",
                ("{}", "panel") => "main",
                ("{}", _) => "1",
                _ => segment,
            };
            before = segment;
            value
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// D12, D13 of the presentation audit; web-api.md WEBSITE routes, Request bodies (P6): every route
/// of the WEBSITE, read from its source, refuses a parameter, and every write a field, that it does
/// not have, before any operation.
#[tokio::test]
async fn every_route_refuses_what_it_does_not_have() {
    let mut checked = 0;
    for route in routes::website() {
        let method = Method::from_bytes(route.method.as_bytes()).expect("a method");
        let address = address_of(&route.path);
        if OF_ANOTHER_PARTY.contains(&route.path.as_str()) {
            continue;
        }
        let request = |uri: &str| {
            let request = Req::new(method.clone(), uri)
                .web_write()
                .header("x-csrf-token", CSRF);
            match (&method, route.path.ends_with("/photo")) {
                (&Method::GET | &Method::DELETE, _) => request,
                (_, true) => request.photo(b"x", None),
                _ => request.form(""),
            }
        };
        let mut tried = Vec::new();
        if method != Method::GET || !FILTERED.contains(&route.path.as_str()) {
            let uri = format!("{address}?zzz=1");
            tried.push((format!("{route} query"), request(&uri)));
        }
        if !matches!(method, Method::GET | Method::DELETE) {
            let mut body = Req::new(method.clone(), &address)
                .web_write()
                .header("x-csrf-token", CSRF);
            body = if route.path.ends_with("/photo") {
                multipart_of(body, &[("photo", "x"), ("zzz", "1")])
            } else {
                body.form("zzz=1")
            };
            tried.push((format!("{route} body"), body));
        }
        for (what, request) in tried {
            let app = App::scripted();
            let response = app.send(request).await;
            assert_html(&response, StatusCode::BAD_REQUEST, &what);
            assert!(response.text().contains("INVALID_REQUEST"), "{what}");
            assert_no_operation(&app.services, &what);
            checked += 1;
        }
    }
    assert!(checked > 100, "{checked}");
}

/// `request` with a multipart body of `parts`.
fn multipart_of(request: Req, parts: &[(&str, &str)]) -> Req {
    use std::fmt::Write as _;
    let mut body = String::new();
    for (name, value) in parts {
        write!(
            body,
            "--X\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
        )
        .expect("write");
    }
    body.push_str("--X--\r\n");
    request
        .header("content-type", "multipart/form-data; boundary=X")
        .body(Body::from(body))
}

/// The same for a parameter that takes one value, given twice, on every route that takes a query
/// string ([`QUERY_ROUTES`]) or none of its own; and for the parts of a photo.
#[tokio::test]
async fn every_route_refuses_a_parameter_given_twice() {
    use planner_web::website::extract::QUERY_ROUTES;
    let single = |method: &str, path: &str| -> &'static [&'static str] {
        match (method, path) {
            // None, `kind`, which repeats, and the filter, whose keys do.
            ("GET", "/projects/{p}/workitems/bulk/fields" | "/projects/{p}/boards/{id}") => &[],
            (
                "GET",
                "/projects/{p}/user-search"
                | "/admin/user-search"
                | "/projects/{p}/workitems/bulk/parents"
                | "/projects/{p}/tag-search",
            ) => &["q"],
            ("GET", "/projects/{p}/workitems/new") => &["parent"],
            ("GET", "/users/{id}/photo") => &["v"],
            ("GET", "/projects/{p}/workitems/{id}") => &[
                "children_limit",
                "children_page",
                "activity",
                "activity_order",
                "activity_limit",
                "activity_page",
            ],
            ("GET", "/projects/{p}/workitems/{id}/panel/{section}") => &["edit", "place"],
            (_, "/projects/{p}/workitems/{id}/blocks/{blocked_id}") => &["shown", "place"],
            ("GET", "/projects/{p}/workitems/{id}/links/search") => &["role", "q"],
            ("GET", "/projects/{p}/workitems/{id}/comments/new") => &["limit", "drawer"],
            ("POST", "/projects/{p}/workitems/{id}/comments") => &["limit"],
            (_, "/projects/{p}/comments/{id}" | "/projects/{p}/comments/{id}/edit") => {
                &["page", "limit", "drawer", "place"]
            }
            ("GET", "/projects/{p}/boards") => &["all", "page", "limit", "order"],
            ("GET", "/projects/{p}/boards/switcher") => &["q", "current"],
            ("GET", "/projects/{p}/boards/{id}/columns/{column_id}/cards") => &["offset"],
            ("GET", "/projects/{p}/gantt") => &["sprint", "release"],
            ("GET", "/projects/{p}/filter-values") => &["view", "field", "op", "q"],
            ("DELETE", "/projects/{p}/workitems/{id}")
            | (_, "/projects/{p}/workitems/{id}/tags/{tag_id}") => &["place", "drawer"],
            _ => &["page", "limit", "order"],
        }
    };
    for (method, path) in QUERY_ROUTES {
        for name in single(method, path) {
            let route = routes::key(method, path);
            let uri = format!("{}?{name}=1&{name}=1", address_of(&route.path));
            let app = App::scripted();
            let request = Req::new(Method::from_bytes(method.as_bytes()).expect("method"), &uri)
                .web_write()
                .header("x-csrf-token", CSRF);
            let request = match *method {
                "GET" | "DELETE" => request,
                _ => request.form(""),
            };
            let what = format!("{method} {uri}");
            let response = app.send(request).await;
            assert_html(&response, StatusCode::BAD_REQUEST, &what);
            assert!(response.text().contains("INVALID_REQUEST"), "{what}");
            assert_no_operation(&app.services, &what);
        }
    }
    for uri in [
        "/auth/login?return=/a&return=/b",
        "/oauth/result?outcome=completed&device_id=a&device_id=b",
    ] {
        let app = App::scripted();
        let response = app.send(Req::get(uri)).await;
        assert_html(&response, StatusCode::BAD_REQUEST, uri);
        assert_no_operation(&app.services, uri);
    }
    for path in ["/profile/photo", "/admin/users/3/photo"] {
        for parts in [
            [("photo", "a"), ("photo", "b")],
            [("csrf_token", CSRF), ("csrf_token", CSRF)],
        ] {
            let app = App::scripted();
            let request = Req::new(Method::PUT, path)
                .web_write()
                .header("x-csrf-token", CSRF);
            let response = app.send(multipart_of(request, &parts)).await;
            assert_html(&response, StatusCode::BAD_REQUEST, path);
            assert_no_operation(&app.services, path);
        }
    }
}

/// Every parameter that the pages, the forms and `planner.js` send is one that its route takes.
#[tokio::test]
#[allow(clippy::too_many_lines, reason = "one line per address")]
async fn every_address_of_the_website_is_taken() {
    for (method, uri) in [
        (
            Method::GET,
            "/projects/demo/workitems/10/comments/new?drawer=1",
        ),
        (Method::GET, "/projects/demo/workitems/10/comments?page=1"),
        (
            Method::GET,
            "/projects/demo/workitems/10/comments?limit=50&page=2",
        ),
        (
            Method::GET,
            "/projects/demo/workitems/10/comments/new?limit=50&drawer=1",
        ),
        (
            Method::GET,
            "/projects/demo/comments/1/edit?limit=50&page=2&drawer=1",
        ),
        (
            Method::DELETE,
            "/projects/demo/comments/1?limit=50&page=2&drawer=1",
        ),
        (Method::GET, "/projects/demo/comments/1/edit?drawer=1"),
        (
            Method::GET,
            "/projects/demo/comments/1/edit?page=2&drawer=1",
        ),
        (Method::GET, "/projects/demo/comments/1/edit?place=page"),
        (
            Method::GET,
            "/projects/demo/workitems/10/panel/main?edit=1&place=page",
        ),
        (
            Method::GET,
            "/projects/demo/workitems/10/panel/tags?place=page",
        ),
        (Method::GET, "/projects/demo/workitems/new?parent=10"),
        (
            Method::GET,
            "/projects/demo/workitems/bulk/fields?kind=task&kind=epic",
        ),
        (
            Method::GET,
            "/projects/demo/workitems/bulk/parents?q=a&kind=task&kind=epic",
        ),
        (
            Method::GET,
            "/projects/demo/workitems/10/links/search?role=blocks&q=a",
        ),
        (Method::DELETE, "/projects/demo/workitems/10?drawer=1"),
        (Method::DELETE, "/projects/demo/workitems/10?place=page"),
        (
            Method::DELETE,
            "/projects/demo/workitems/10/tags/1?place=page",
        ),
        (
            Method::DELETE,
            "/projects/demo/workitems/10/tags/1?drawer=1",
        ),
        (
            Method::DELETE,
            "/projects/demo/workitems/10/blocks/11?shown=10&place=page",
        ),
        (Method::DELETE, "/projects/demo/comments/1?page=2&drawer=1"),
    ] {
        let app = App::scripted();
        let request = Req::new(method.clone(), uri)
            .web_write()
            .header("x-csrf-token", CSRF);
        let response = app.send(request).await;
        assert!(
            response.status.is_success(),
            "{method} {uri}: {} {}",
            response.status,
            response.text()
        );
    }
    for (method, uri, form) in [
        (
            Method::PUT,
            "/projects/demo/workitems/10/tags/1",
            "drawer=1",
        ),
        (
            Method::PUT,
            "/projects/demo/workitems/10/tags/1",
            "place=page",
        ),
        (
            Method::POST,
            "/projects/demo/workitems/10/close",
            "csrf_token=x&drawer=1",
        ),
        (
            Method::POST,
            "/projects/demo/workitems/10/reopen",
            "csrf_token=x&place=page",
        ),
        (
            Method::PUT,
            "/projects/demo/workitems/11/blocks/10?shown=10&place=page",
            "csrf_token=x&wiid=11",
        ),
    ] {
        let app = App::scripted();
        let request = Req::new(method.clone(), uri)
            .web_write()
            .header("x-csrf-token", CSRF)
            .form(form);
        let response = app.send(request).await;
        assert!(
            response.status.is_success(),
            "{method} {uri} {form}: {} {}",
            response.status,
            response.text()
        );
    }
}

/// The card move, outside a board page, and the card order of a drag answer 204 with `HX-Request` and without it, so
/// `planner.js` may send the header to get the error fragment of a refusal.
#[tokio::test]
async fn card_writes_answer_204_with_and_without_htmx() {
    for (method, path, form) in [
        (
            Method::POST,
            "/projects/demo/boards/1/moves",
            "wiid=10&from=1&to=2",
        ),
        (
            Method::PUT,
            "/projects/demo/boards/1/columns/1/order",
            "wiid=11&wiid=10",
        ),
    ] {
        for htmx in [false, true] {
            let app = App::scripted();
            let mut request = Req::new(method.clone(), path)
                .session()
                .origin()
                .header("x-csrf-token", CSRF)
                .form(form);
            if htmx {
                request = request.htmx();
            }
            let response = app.send(request).await;
            assert_eq!(response.status, StatusCode::NO_CONTENT, "{path} {htmx}");
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The Work Item list (FR-VIEW-049 to FR-VIEW-063)
// ---------------------------------------------------------------------------------------------

/// The filter `state` `=` `open`.
fn open_filter() -> planner_business_contracts::dto::AppliedFilter {
    use planner_business_contracts::dto::{
        AppliedFilter, FilterField, FilterOp, FilterValue, WorkItemState,
    };
    AppliedFilter {
        tokens: vec![common::token(
            FilterField::State,
            FilterOp::Is,
            vec![FilterValue::State(WorkItemState::Open)],
        )],
        search: None,
    }
}

/// The address of the list that the navigation opens (FR-VIEW-055).
const NAV_LIST: &str = "/projects/demo/workitems?state=open&order=desc";

/// FR-VIEW-055: the navigation of every project page opens the list on the open Work Items,
/// newest first; that address is canonical, and the entry is the current one there.
#[tokio::test]
async fn fr_view_055_the_navigation_opens_the_open_work_items() {
    let entry = |text: &str| -> String {
        let at = text
            .find("<span class=\"nav-link-title\">Work Items</span>")
            .expect("the entry");
        let link = text[..at].rfind("<a ").expect("its link");
        text[link..at].to_owned()
    };
    let app = App::scripted();
    let response = app.send(Req::get("/projects/demo").session()).await;
    assert_html(&response, StatusCode::OK, "overview");
    let link = entry(response.text());
    assert!(
        link.contains("href=\"/projects/demo/workitems?state=open&amp;order=desc\""),
        "{link}"
    );
    assert!(!link.contains("aria-current"), "{link}");
    let app = App::scripted();
    app.services
        .work_items()
        .list_work_item_rows
        .push_ok(newest_first(list_with(open_filter())));
    let response = app.send(Req::get(NAV_LIST).session()).await;
    assert_html(&response, StatusCode::OK, NAV_LIST);
    assert!(entry(response.text()).contains("aria-current=\"page\""));
    let input = &app.services.work_items().list_work_item_rows.calls()[0].2;
    assert_eq!(
        input.filter.pairs,
        [("state".to_owned(), "open".to_owned())]
    );
    assert_eq!(input.page.order.as_deref(), Some("desc"));
}

/// FR-VIEW-055, FR-VIEW-062: a project without Work Items says so at the address of the
/// navigation, and not that the filter has no result.
#[tokio::test]
async fn fr_view_062_a_new_project_at_the_navigation_address() {
    let app = App::scripted();
    app.services.work_items().list_work_item_rows.push_ok(
        planner_business_contracts::dto::WorkItemRowsView {
            page: ResultPage {
                order: Some(ListOrder::Desc),
                ..common::whole(Vec::new())
            },
            filter: open_filter(),
            open: 0,
            closed: 0,
            all: 0,
            empty: Some(planner_business_contracts::dto::EmptyList::Project),
        },
    );
    let response = app.send(Req::get(NAV_LIST).session()).await;
    assert_html(&response, StatusCode::OK, NAV_LIST);
    let text = response.text();
    assert!(text.contains("No Work Items yet"), "{text}");
    assert!(!text.contains("No Work Items match this filter"), "{text}");
    assert!(text.contains(">0 records, 0 pages</p>"), "{text}");
}

/// FR-VIEW-063: the create form is answered as a dialog.
#[tokio::test]
async fn fr_view_063_the_create_form_is_a_dialog() {
    let app = App::scripted();
    let response = app
        .send(Req::get("/projects/demo/workitems/new").session().htmx())
        .await;
    assert_html(&response, StatusCode::OK, "create");
    let text = response.text();
    assert!(text.starts_with("<div class=\"modal "), "{text}");
    assert!(text.contains("id=\"wi-dialog\""), "{text}");
}

/// The start of the out-of-band row body of Work Item 10.
const ROW_OOB: &str = r#"hx-swap-oob="outerHTML:.wi-row-body[data-wiid='10']""#;

/// A write on Work Item 10 from the drawer, sent from the page `current`.
fn write_from(method: Method, path: &str, current: &str) -> Req {
    Req::new(method, &format!("/projects/demo/workitems/10{path}"))
        .web_write()
        .header("x-csrf-token", CSRF)
        .header("hx-current-url", current)
}

/// FR-VIEW-060, FR-VIEW-057: every write from the drawer opened on the list appends the body of
/// the row, whose tag links keep the filter, the order and the page size of the list; no board is read.
#[tokio::test]
async fn fr_view_060_a_write_from_the_list_updates_the_row() {
    use planner_business_contracts::dto::{FilterMode, FilterView};
    let current = format!("{ORIGIN}{NAV_LIST}&limit=50&page=2");
    for (method, path, form) in [
        (Method::PATCH, "", Some("title=T&section=main&drawer=1")),
        (Method::PATCH, "", Some("sprint=2&drawer=1")),
        (Method::POST, "/close", Some("drawer=1")),
        (Method::POST, "/reopen", Some("drawer=1")),
        (Method::PUT, "/tags/1", Some("drawer=1")),
        (Method::DELETE, "/tags/1?drawer=1", None),
    ] {
        let what = format!("{method} {path} {form:?}");
        let app = App::scripted();
        app.services.views().resolve_filter.push_ok(open_filter());
        let mut request = write_from(method, path, &current);
        if let Some(form) = form {
            request = request.form(form);
        }
        let response = app.send(request).await;
        assert_eq!(response.status, StatusCode::OK, "{what}");
        let text = response.text();
        assert_eq!(text.matches(ROW_OOB).count(), 1, "{what}: {text}");
        assert!(!text.contains("planner-card-body"), "{what}: {text}");
        assert!(
            text.contains(&attribute(
                "href",
                "/projects/demo/workitems?tag=bug&state=open&order=desc&limit=50"
            )),
            "{what}: {text}"
        );
        let rows = app.services.work_items().work_item_row.calls();
        assert_eq!(rows.len(), 1, "{what}");
        assert_eq!((rows[0].1.as_str(), rows[0].2), ("demo", 10), "{what}");
        assert_eq!(app.services.boards().get_board.call_count(), 0, "{what}");
        let resolved = app.services.views().resolve_filter.calls();
        assert_eq!(
            (resolved[0].2, resolved[0].4),
            (FilterView::List, FilterMode::Remembered),
            "{what}"
        );
        assert_eq!(
            resolved[0].3.pairs,
            [("state".to_owned(), "open".to_owned())],
            "{what}: the order and the page are no filter elements"
        );
    }
}

/// FR-VIEW-060: a write appends no row from another page or another origin, nor outside the
/// drawer; a row that cannot be read leaves the saved write as it is.
#[tokio::test]
async fn fr_view_060_no_row_from_elsewhere() {
    let list = format!("{ORIGIN}{NAV_LIST}");
    for (current, form) in [
        (list.clone(), "title=T&place=page"),
        (
            format!("{ORIGIN}/projects/demo/workitems/10"),
            "title=T&drawer=1",
        ),
        (
            format!("{ORIGIN}/projects/demo/workitems/"),
            "title=T&drawer=1",
        ),
        (
            format!("{ORIGIN}/projects/other/workitems"),
            "title=T&drawer=1",
        ),
        (
            "https://evil.example/projects/demo/workitems".to_owned(),
            "title=T&drawer=1",
        ),
    ] {
        let app = App::scripted();
        let response = app
            .send(write_from(Method::PATCH, "", &current).form(form))
            .await;
        assert_eq!(response.status, StatusCode::OK, "{current}");
        assert!(!response.text().contains("hx-swap-oob"), "{current} {form}");
        assert_eq!(app.services.work_items().work_item_row.call_count(), 0);
    }
    let app = App::scripted();
    app.services
        .work_items()
        .work_item_row
        .push_err(error(ErrorKind::NotFound, Code::NotFound));
    let response = app
        .send(write_from(Method::PATCH, "", &list).form("title=T&drawer=1"))
        .await;
    assert_eq!(response.status, StatusCode::OK);
    assert!(response.body.is_empty(), "{}", response.text());
}

/// FR-VIEW-060: a deletion from the drawer does not reload the list, whose row `planner.js`
/// removes.
#[tokio::test]
async fn fr_view_060_a_deletion_from_the_drawer_does_not_reload_the_list() {
    let app = App::scripted();
    let response = app
        .send(write_from(
            Method::DELETE,
            "?drawer=1",
            &format!("{ORIGIN}{NAV_LIST}"),
        ))
        .await;
    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.header("hx-refresh"), None);
    assert!(response.body.is_empty());
    assert_eq!(app.services.work_items().delete_work_item.call_count(), 1);
}

// ---------------------------------------------------------------------------------------------
// The Work Item page (FR-VIEW-065 to FR-VIEW-088)
// ---------------------------------------------------------------------------------------------

/// A write from the page of Work Item 10.
fn page_write(method: Method, path: &str) -> Req {
    write_from(
        method,
        path,
        &format!("{ORIGIN}/projects/demo/workitems/10"),
    )
}

/// FR-VIEW-073, FR-VIEW-075: a save on the item page answers the section named, with the markup of
/// the page, or nothing for a value saved on the choice; no card, no row and no link out of band.
#[tokio::test]
async fn fr_view_073_the_writes_of_the_page() {
    for section in ["main", "planend", "planstart", "starteddt", "parent"] {
        let app = App::scripted();
        let field = match section {
            "main" => "title=T",
            "parent" => "parent=2",
            "starteddt" => "starteddt=&starteddt_stored=",
            _ => "planend=2026-12-31",
        };
        let response = app
            .send(
                page_write(Method::PATCH, "").form(format!("{field}&place=page&section={section}")),
            )
            .await;
        assert_html(&response, StatusCode::OK, section);
        let text = response.text();
        assert!(
            text.contains(&format!("id=\"wi-panel-{section}\"")),
            "{section}: {text}"
        );
        assert!(!text.contains("hx-swap-oob"), "{section}: {text}");
        assert!(!text.contains("wi-panel-section"), "{section}: {text}");
        assert_eq!(app.services.work_items().work_item_page.call_count(), 1);
        assert_eq!(app.services.work_items().work_item_panel.call_count(), 0);
    }
    let app = App::scripted();
    let response = app
        .send(page_write(Method::PATCH, "").form("assignee=3&place=page"))
        .await;
    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.text(), "");
    for action in ["close", "reopen"] {
        let app = App::scripted();
        let response = app
            .send(page_write(Method::POST, &format!("/{action}")).form("place=page"))
            .await;
        assert_html(&response, StatusCode::OK, action);
        let text = response.text();
        assert!(text.contains("wi-page-desc"), "{action}: {text}");
        assert!(!text.contains("hx-swap-oob"), "{action}: {text}");
    }
    for method in [Method::PUT, Method::DELETE] {
        let app = App::scripted();
        let mut request = page_write(method.clone(), "/tags/1?place=page");
        if method == Method::PUT {
            request = request.form("");
        }
        let response = app.send(request).await;
        assert_html(&response, StatusCode::OK, method.as_str());
        let text = response.text();
        assert!(
            text.trim_start()
                .starts_with(r#"<span data-panel-tag="1">"#),
            "{text}"
        );
        assert!(!text.contains("hx-swap-oob"), "{text}");
    }
    // FR-VIEW-068: after a deletion, the list as the navigation opens it.
    let app = App::scripted();
    let response = app.send(page_write(Method::DELETE, "?place=page")).await;
    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(
        response.header("hx-redirect"),
        Some("/projects/demo/workitems?state=open&order=desc")
    );
}

/// FR-VIEW-073: each section is read with the markup of the page.
#[tokio::test]
async fn fr_view_073_each_section_of_the_page() {
    let path = "/projects/demo/workitems/10/panel";
    for (section, mark) in [
        ("main", "wi-page-desc"),
        ("assignee", "wi-panel-control"),
        ("release", "data-item-link"),
        ("planend", "aria-label=\"Edit Planned end\""),
        ("tags", "aria-label=\"Edit tags\""),
    ] {
        for (query, shown) in [("?place=page", true), ("", false)] {
            let app = App::scripted();
            let uri = format!("{path}/{section}{query}");
            let response = app.send(Req::get(&uri).session().htmx()).await;
            assert_html(&response, StatusCode::OK, &uri);
            assert_eq!(response.text().contains(mark), shown, "{uri}");
        }
    }
    let app = App::scripted();
    let response = app
        .send(
            Req::get(&format!("{path}/main?edit=1&place=page"))
                .session()
                .htmx(),
        )
        .await;
    let text = response.text();
    assert!(
        text.contains(r#"<input type="hidden" name="place" value="page">"#),
        "{text}"
    );
    assert!(!text.contains("name=\"drawer\""), "{text}");
}

/// FR-VIEW-076, FR-VIEW-063: the create dialog shows what one read of the business layer offers for
/// the parent, whose refusals it renders.
#[tokio::test]
async fn fr_view_076_the_dialog_of_a_new_child() {
    let new = "/projects/demo/workitems/new";
    for (query, parent) in [("", None), ("?parent=10", Some(10))] {
        let app = App::scripted();
        let mut options = common::World::new(common::Variant::Typical).creation;
        options.parent = parent.map(common::wid);
        options.kinds = vec![planner_domain::enums::WorkItemKind::UserStory];
        app.services.views().creation_options.push_ok(options);
        let response = app
            .send(Req::get(&format!("{new}{query}")).session().htmx())
            .await;
        assert_html(&response, StatusCode::OK, query);
        let text = response.text();
        let value = parent.map_or(String::new(), |id: u32| id.to_string());
        assert!(
            text.contains(&format!(
                "name=\"parent\" inputmode=\"numeric\" value=\"{value}\""
            )),
            "{text}"
        );
        assert!(text.contains("<option value=\"userstory\">"));
        assert!(!text.contains("<option value=\"task\">"), "{text}");
        let calls = app.services.views().creation_options.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            (calls[0].1.as_str(), calls[0].2.clone()),
            ("demo", parent.map(|id| id.to_string()))
        );
        assert_eq!(app.services.work_items().get_work_item.call_count(), 0);
        assert_eq!(app.services.projects().write_context.call_count(), 0);
    }
    for (refusal, status) in [
        (
            error(ErrorKind::Conflict, Code::WiParentNotAllowed).with_requirement("FR-WI-016"),
            StatusCode::CONFLICT,
        ),
        (
            error(ErrorKind::NotFound, Code::NotFound),
            StatusCode::NOT_FOUND,
        ),
        (
            error(ErrorKind::Forbidden, Code::Forbidden).with_requirement("FR-ACC-024"),
            StatusCode::FORBIDDEN,
        ),
    ] {
        let app = App::scripted();
        app.services.views().creation_options.push_err(refusal);
        let response = app
            .send(Req::get(&format!("{new}?parent=10")).session().htmx())
            .await;
        assert_eq!(response.status, status);
    }
    // What it says is the business layer's to judge; twice is no parameter (P6).
    let app = App::scripted();
    app.send(Req::get(&format!("{new}?parent=x")).session().htmx())
        .await;
    assert_eq!(
        app.services.views().creation_options.calls()[0]
            .2
            .as_deref(),
        Some("x")
    );
    let app = App::scripted();
    let response = app
        .send(
            Req::get(&format!("{new}?parent=1&parent=2"))
                .session()
                .htmx(),
        )
        .await;
    assert_eq!(response.status, StatusCode::BAD_REQUEST);
    assert_no_operation(&app.services, "two parents");
}

/// FR-VIEW-078, FR-VIEW-041: the search passes the role and the text as given and shows what the
/// business layer found; without a text there is nothing to show.
#[tokio::test]
async fn fr_view_078_the_search_of_a_blocking_link() {
    use planner_business_contracts::dto::{LinkRole, WorkItemCandidates};
    let search = "/projects/demo/workitems/10/links/search";
    for (query, role, text, more) in [
        (
            "role=blocked_by&q=%20issue%20",
            LinkRole::BlockedBy,
            " issue ",
            true,
        ),
        ("role=blocks&q=%2354", LinkRole::Blocks, "#54", false),
    ] {
        let app = App::scripted();
        app.services
            .work_items()
            .link_candidates
            .push_ok(Some(WorkItemCandidates {
                items: vec![common::issue_row(54, "Issue 54", true).item],
                more,
            }));
        let response = app
            .send(Req::get(&format!("{search}?{query}")).session().htmx())
            .await;
        assert_html(&response, StatusCode::OK, query);
        let shown = response.text();
        assert!(shown.contains("name=\"wiid\" value=\"54\""), "{shown}");
        assert_eq!(shown.contains("More match"), more, "{shown}");
        let calls = app.services.work_items().link_candidates.calls();
        assert_eq!(
            (calls[0].2, calls[0].3, calls[0].4.as_str()),
            (10, role, text)
        );
        // One read of the business layer, whatever is left out.
        assert_eq!(calls.len(), 1);
        assert_eq!(
            app.services.work_items().list_work_item_rows.call_count(),
            0
        );
    }
    for query in ["role=blocked_by&q=%20", "role=blocked_by"] {
        let app = App::scripted();
        app.services.work_items().link_candidates.push_ok(None);
        let response = app
            .send(Req::get(&format!("{search}?{query}")).session().htmx())
            .await;
        assert_eq!(response.status, StatusCode::OK);
        assert_eq!(response.text(), "");
    }
}

/// FR-VIEW-078, FR-WI-009: a role that is missing, unknown or repeated cannot be read; every other
/// refusal is the one of the business layer; the form has the level of the write.
#[tokio::test]
async fn fr_view_078_the_refusals_of_the_search() {
    let links = "/projects/demo/workitems/10/links";
    for query in ["q=a", "q=a&role=parent", "q=a&role=blocks&role=blocks"] {
        let app = App::scripted();
        let response = app
            .send(
                Req::get(&format!("{links}/search?{query}"))
                    .session()
                    .htmx(),
            )
            .await;
        assert_eq!(response.status, StatusCode::BAD_REQUEST, "{query}");
        assert!(response.text().contains("INVALID_REQUEST"), "{query}");
        assert_no_operation(&app.services, query);
    }
    for (refusal, status) in [
        (
            error(ErrorKind::Conflict, Code::WiBlockerNotIssue).with_requirement("FR-WI-009"),
            StatusCode::CONFLICT,
        ),
        (
            error(ErrorKind::Forbidden, Code::Forbidden).with_requirement("FR-ACC-024"),
            StatusCode::FORBIDDEN,
        ),
    ] {
        let app = App::scripted();
        app.services.work_items().link_candidates.push_err(refusal);
        let response = app
            .send(
                Req::get(&format!("{links}/search?q=a&role=blocks"))
                    .session()
                    .htmx(),
            )
            .await;
        assert_eq!(response.status, status);
    }
    let app = App::scripted();
    app.services
        .projects()
        .write_context
        .push_err(error(ErrorKind::Forbidden, Code::Forbidden).with_requirement("FR-ACC-024"));
    let response = app
        .send(Req::get(&format!("{links}/new")).session().htmx())
        .await;
    assert_eq!(response.status, StatusCode::FORBIDDEN);
    assert_eq!(app.services.work_items().get_work_item.call_count(), 0);
}

// ---------------------------------------------------------------------------------------------
// Bulk edit of the Work Item list (FR-VIEW-090 to FR-VIEW-103; web-api.md, Bulk edit)
// ---------------------------------------------------------------------------------------------

const BULK: &str = "/projects/demo/workitems/bulk";

/// The answer to a bulk edit with the body `form`.
async fn bulk_post(app: &App, form: &str) -> harness::Resp {
    app.send(
        Req::new(Method::POST, BULK)
            .web_write()
            .header("x-csrf-token", CSRF)
            .form(form),
    )
    .await
}

/// FR-VIEW-095, FR-VIEW-096: an empty field is no change, `none` clears it, and the repeated
/// fields keep their order; a field left out, as a disabled one is, is no change either.
#[tokio::test]
async fn fr_view_095_the_changes_of_a_bulk_edit() {
    use planner_business_contracts::dto::{BulkEditInput, UserInput};
    let app = App::scripted();
    let response = bulk_post(
        &app,
        "wiid=20&wiid=10&state=closed&assignee=3&add_tags=2&add_tags=1&remove_tags=3&sprint=2&release=1&parent=7&q=x",
    )
    .await;
    assert_html(&response, StatusCode::OK, "every field");
    bulk_post(
        &app,
        "wiid=10&state=&assignee=none&sprint=none&release=none&parent=none",
    )
    .await;
    bulk_post(&app, "wiid=10&state=open&assignee=&sprint=&release=").await;
    let inputs: Vec<BulkEditInput> = app
        .services
        .work_items()
        .bulk_update_work_items
        .calls()
        .into_iter()
        .map(|(_, project, input)| {
            assert_eq!(project, "demo");
            input
        })
        .collect();
    assert_eq!(
        inputs,
        [
            BulkEditInput {
                wiids: vec!["20".to_owned(), "10".to_owned()],
                state: Some(Some("closed".to_owned())),
                assignee: Some(Some(UserInput::Id("3".to_owned()))),
                add_tags: vec!["2".to_owned(), "1".to_owned()],
                remove_tags: vec!["3".to_owned()],
                sprint: Some(Some("2".to_owned())),
                release: Some(Some("1".to_owned())),
                parent: Some(Some("7".to_owned())),
            },
            BulkEditInput {
                wiids: vec!["10".to_owned()],
                state: Some(Some(String::new())),
                assignee: Some(None),
                sprint: Some(None),
                release: Some(None),
                parent: Some(None),
                ..BulkEditInput::default()
            },
            BulkEditInput {
                wiids: vec!["10".to_owned()],
                state: Some(Some("open".to_owned())),
                assignee: Some(Some(UserInput::Id(String::new()))),
                sprint: Some(Some(String::new())),
                release: Some(Some(String::new())),
                ..BulkEditInput::default()
            },
        ]
    );
    // Another text is the business layer's to refuse.
    let app = App::scripted();
    bulk_post(&app, "wiid=x&sprint=x&parent=find").await;
    let input = app.services.work_items().bulk_update_work_items.calls()[0]
        .2
        .clone();
    assert_eq!(
        (input.wiids, input.sprint, input.parent),
        (
            vec!["x".to_owned()],
            Some(Some("x".to_owned())),
            Some(Some("find".to_owned()))
        )
    );
}

/// FR-VIEW-095, FR-VIEW-096: what the kinds selected admit, and the parents found for them, are
/// asked of the business layer with the kinds and the text as given.
#[tokio::test]
async fn fr_view_095_096_the_kinds_are_judged_by_the_business_layer() {
    let app = App::scripted();
    let response = app
        .send(
            Req::get(&format!("{BULK}/fields?kind=task&kind=x&kind="))
                .session()
                .htmx(),
        )
        .await;
    assert_html(&response, StatusCode::OK, "fields");
    let kinds = |list: &[&str]| -> Vec<String> { list.iter().map(|k| (*k).to_owned()).collect() };
    assert_eq!(
        app.services.work_items().bulk_edit_fields.calls()[0].2,
        kinds(&["task", "x", ""])
    );
    let response = app
        .send(
            Req::get(&format!("{BULK}/parents?q=%20a&kind=task&kind=feature"))
                .session()
                .htmx(),
        )
        .await;
    assert_html(&response, StatusCode::OK, "parents");
    let calls = app.services.work_items().parent_candidates.calls();
    assert_eq!(calls[0].2, kinds(&["task", "feature"]));
    assert_eq!(calls[0].3, " a");
    app.services.work_items().parent_candidates.push_ok(None);
    let response = app
        .send(
            Req::get(&format!("{BULK}/parents?kind=task"))
                .session()
                .htmx(),
        )
        .await;
    assert_eq!((response.status, response.text()), (StatusCode::OK, ""));
    for path in ["fields", "parents"] {
        let app = App::scripted();
        let refusal = || {
            BusinessError::validation(
                "Kinds.",
                vec![FieldError::new("kind", FieldCode::Required, "FR-VIEW-096")],
            )
        };
        let items = app.services.work_items();
        items.bulk_edit_fields.push_err(refusal());
        items.parent_candidates.push_err(refusal());
        let response = app
            .send(Req::get(&format!("{BULK}/{path}")).session().htmx())
            .await;
        assert_eq!(response.status, StatusCode::BAD_REQUEST, "{path}");
        assert!(response.text().contains("VALIDATION_FAILED"), "{path}");
    }
}

/// FR-VIEW-099, FR-VIEW-103: the outcome is 200 whether or not some Work Items were refused: the
/// message alone, or those refused with their reason and what it names.
#[tokio::test]
async fn fr_view_103_the_outcome_of_a_bulk_edit() {
    let app = App::scripted();
    let response = bulk_post(&app, "wiid=10&wiid=20&wiid=24&wiid=27&state=closed").await;
    assert_html(&response, StatusCode::OK, "partial");
    let text = response.text();
    assert!(text.contains("2 Work Items updated, 2 refused"), "{text}");
    assert!(text.contains("#24 Pay by card</a>: This Work Item is blocked"));
    assert!(text.contains("/projects/demo/workitems/25\">#25</a>"));
    assert!(!text.contains("data-bulk-done"));
    let app = App::scripted();
    app.services
        .work_items()
        .bulk_update_work_items
        .push_ok(common::World::new(common::Variant::Empty).bulk_result);
    let response = bulk_post(&app, "wiid=10&state=closed").await;
    assert!(
        response
            .text()
            .contains("<p data-bulk-done>1 Work Item updated</p>"),
        "{}",
        response.text()
    );
}

/// FR-VIEW-102: a value that no longer exists is shown at its field; too many Work Items state the
/// limit; a viewer is refused.
#[tokio::test]
async fn fr_view_102_the_whole_refusals_at_their_field() {
    use planner_business_contracts::error::{ErrorExtension, FieldCode, FieldError};
    for (field, message) in [
        ("sprint", "This Sprint no longer exists. Choose another."),
        ("release", "This Release no longer exists. Choose another."),
        ("parent", "This Work Item no longer exists. Choose another."),
        ("add_tags", "One of these tags no longer exists."),
        ("remove_tags", "One of these tags no longer exists."),
    ] {
        let app = App::scripted();
        // A tag that does not exist is refused as in every other request (FR-TAG-021).
        let (refusal, status) = if field.ends_with("_tags") {
            (
                error(ErrorKind::NotFound, Code::NotFound).with_requirement("FR-TAG-021"),
                StatusCode::NOT_FOUND,
            )
        } else {
            (
                error(ErrorKind::Conflict, Code::ReferenceNotFound).with_requirement("FR-VIEW-102"),
                StatusCode::UNPROCESSABLE_ENTITY,
            )
        };
        app.services
            .work_items()
            .bulk_update_work_items
            .push_err(refusal.with_extension(ErrorExtension::MissingReference {
                field,
                given: vec!["9".to_owned()],
            }));
        let response = bulk_post(&app, "wiid=10&state=closed").await;
        assert_eq!(response.status, status);
        let text = response.text();
        assert!(text.contains(&format!("data-field=\"{field}\"")), "{text}");
        assert!(text.contains(message), "{text}");
    }
    let app = App::scripted();
    app.services
        .work_items()
        .bulk_update_work_items
        .push_err(BusinessError::validation(
            "Too many.",
            vec![FieldError::new(
                "wiids",
                FieldCode::LimitExceeded,
                "FR-VIEW-098",
            )],
        ));
    let response = bulk_post(&app, "wiid=10&state=closed").await;
    assert_eq!(response.status, StatusCode::BAD_REQUEST);
    assert!(response.text().contains("at most 100 Work Items"));
    let app = App::scripted();
    app.services
        .work_items()
        .bulk_update_work_items
        .push_err(error(ErrorKind::Forbidden, Code::Forbidden).with_requirement("FR-ACC-024"));
    let response = bulk_post(&app, "wiid=10&state=closed").await;
    assert_eq!(response.status, StatusCode::FORBIDDEN);
}

/// FR-PLT-010, FR-PLT-034: the alert names the data of the refusal after its message, the entry of
/// a field-bound refusal and of a refused field after theirs, and the error page as the alert.
#[tokio::test]
async fn fr_plt_034_every_refusal_names_its_data() {
    use planner_business_contracts::error::ErrorExtension;
    use planner_domain::enums::Role;
    let write = |method, address: &str, body: &str| {
        Req::new(method, address)
            .session()
            .origin()
            .htmx()
            .form(format!("csrf_token={CSRF}&{body}"))
    };

    // A general error.
    let app = App::scripted();
    app.services.work_items().close_work_item.push_err(
        error(ErrorKind::Conflict, Code::ClsOpenChildren)
            .with_extension(ErrorExtension::OpenChildren(vec![11, 12])),
    );
    let response = app
        .send(write(Method::POST, "/projects/demo/workitems/10/close", ""))
        .await;
    assert_eq!(response.status, StatusCode::CONFLICT);
    let text = response.text();
    assert!(
        text.contains(
            "<p>This Work Item has open children. Close them first. Open children: #11, #12.</p>"
        ),
        "{text}"
    );

    // A refusal shown at its field.
    let app = App::scripted();
    app.services.work_items().update_work_item.push_err(
        error(ErrorKind::Conflict, Code::SprAssignmentFrozen)
            .with_extension(ErrorExtension::ClosedSprint(Some(3))),
    );
    let response = app
        .send(write(
            Method::PATCH,
            "/projects/demo/workitems/10",
            "sprint=2",
        ))
        .await;
    let text = response.text();
    assert_eq!(field_entries(text)[0].0, "sprint");
    assert!(
        text.contains("or moved out of it. Closed Sprint: #3.</span>"),
        "{text}"
    );

    // A refused field.
    let app = App::scripted();
    app.services
        .boards()
        .reorder_column
        .push_err(BusinessError::validation(
            "Refused.",
            vec![
                FieldError::new("wiid", FieldCode::NotInColumn, "FR-KBN-025")
                    .with_work_items([12, 9]),
            ],
        ));
    let response = app
        .send(write(
            Method::PUT,
            "/projects/demo/boards/1/columns/2/order",
            "wiid=9&wiid=12",
        ))
        .await;
    let text = response.text();
    assert!(
        text.contains("A card named is not in this column. Work Items: #9, #12.</span>"),
        "{text}"
    );

    // The error page.
    let app = App::scripted();
    app.services.projects().get_settings.push_err(
        error(ErrorKind::Forbidden, Code::Forbidden)
            .with_requirement("FR-ACC-024")
            .with_extension(ErrorExtension::RoleRefusal {
                caller_role: None,
                required_role: Role::Viewer,
            }),
    );
    let response = app
        .send(Req::new(Method::GET, "/projects/demo").session())
        .await;
    assert_eq!(response.status, StatusCode::FORBIDDEN);
    let text = response.text();
    assert!(
        text.contains(
            "You do not have permission to do this. Your role: none. Role needed: viewer."
        ),
        "{text}"
    );
}

/// FR-TAG-017, FR-VIEW-102: two tags to add of one name refuse the whole bulk edit at the field
/// `Add tags`, with the rule and both tags; the refusal of one Work Item, after a rename, names
/// them in its line. FR-TAG-018: a refused new name of a tag is shown at `name` with the rule and
/// every Work Item. A creation, whose forms have no list of tags, names them in the alert.
#[tokio::test]
async fn fr_tag_017_018_the_conflicts_of_names_state_the_rule_and_the_data() {
    use planner_business_contracts::dto::{BulkEditItem, BulkEditRefusal, BulkEditResult};
    use planner_business_contracts::error::ErrorExtension;
    let tags = || {
        error(ErrorKind::Conflict, Code::TagNameConflict)
            .with_requirement("FR-TAG-017")
            .with_extension(ErrorExtension::ConflictingTags(vec![
                "prioridade::2-alta".to_owned(),
                "prioridade::3-baixa".to_owned(),
            ]))
    };
    let same = "A Work Item can have only one tag of each name, whatever the value. \
                Choose one tag of each name. \
                Tags with the same name: prioridade::2-alta, prioridade::3-baixa.";
    let app = App::scripted();
    app.services
        .work_items()
        .bulk_update_work_items
        .push_err(tags());
    let response = bulk_post(&app, "wiid=10&add_tags=1&add_tags=2").await;
    assert_eq!(response.status, StatusCode::CONFLICT);
    let text = response.text();
    assert_eq!(
        field_entries(text),
        [(
            "add_tags".to_owned(),
            "TAG_NAME_CONFLICT".to_owned(),
            "FR-TAG-017".to_owned()
        )]
    );
    assert!(text.contains(same), "{text}");

    let app = App::scripted();
    app.services
        .work_items()
        .bulk_update_work_items
        .push_ok(BulkEditResult {
            refused: vec![BulkEditRefusal {
                item: BulkEditItem {
                    wiid: 10,
                    title: None,
                },
                error: tags(),
            }],
            ..BulkEditResult::default()
        });
    let response = bulk_post(&app, "wiid=10&add_tags=1&add_tags=2").await;
    assert_eq!(response.status, StatusCode::OK);
    assert!(response.text().contains(same), "{}", response.text());

    let app = App::scripted();
    app.services.tags().update_tag.push_err(
        error(ErrorKind::Conflict, Code::TagNameConflict)
            .with_requirement("FR-TAG-018")
            .with_extension(ErrorExtension::ConflictingItems(vec![7, 9])),
    );
    let response = app
        .send(
            Req::new(Method::PATCH, "/projects/demo/tags/2")
                .session()
                .origin()
                .htmx()
                .form(format!("csrf_token={CSRF}&name=prioridade")),
        )
        .await;
    assert_eq!(response.status, StatusCode::CONFLICT);
    let text = response.text();
    assert_eq!(field_entries(text)[0].0, "name");
    assert!(
        text.contains("With this name, some Work Items would have two. Work Items: #7, #9.</span>"),
        "{text}"
    );

    let app = App::scripted();
    app.services.work_items().create_work_item.push_err(tags());
    let response = app
        .send(
            Req::new(Method::POST, "/projects/demo/workitems")
                .session()
                .origin()
                .htmx()
                .form(format!(
                    "csrf_token={CSRF}&kind=task&title=T&desc=D&tag=1&tag=2"
                )),
        )
        .await;
    assert_eq!(response.status, StatusCode::CONFLICT);
    let text = response.text();
    assert_eq!(field_entries(text).len(), 0);
    assert!(text.contains(same), "{text}");
}

/// FR-KBN-076, FR-VIEW-073: the answer to a tag applied is the tags as they stand after it, each
/// with its id, from which `planner.js` clears the tags replaced in the open list; the tag
/// replaced is not among them.
#[tokio::test]
async fn fr_kbn_076_the_answer_to_a_tag_applied_has_no_replaced_tag() {
    use planner_business_contracts::dto::TagApplication;
    let app = App::scripted();
    let mut detail = common::World::new(common::Variant::Typical).detail;
    detail.tags = vec![common::tag(2, "prioridade", Some("2-alta"), None, None)];
    let replaced = vec![common::tag(1, "prioridade", None, None, None)];
    let (gone, kept) = (replaced[0].id.get(), detail.tags[0].id.get());
    app.services
        .work_items()
        .apply_tag
        .push_ok(TagApplication { detail, replaced });
    let response = app
        .send(
            Req::new(
                Method::PUT,
                &format!("/projects/demo/workitems/10/tags/{kept}"),
            )
            .session()
            .origin()
            .htmx()
            .form(format!("csrf_token={CSRF}&place=page")),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK);
    let text = response.text();
    assert!(
        text.contains(&format!("data-panel-tag=\"{kept}\"")),
        "{text}"
    );
    assert!(
        !text.contains(&format!("data-panel-tag=\"{gone}\"")),
        "{text}"
    );
}

/// FR-VIEW-095: the parents found are shown with their kind, and that more match; a repeated text
/// cannot be read.
#[tokio::test]
async fn fr_view_095_the_search_of_the_parent() {
    use planner_business_contracts::dto::WorkItemCandidates;
    let story = common::Wi {
        kind: planner_domain::enums::WorkItemKind::UserStory,
        ..common::Wi::minimal(54, "Pay by card")
    };
    for (items, more, shown) in [
        (vec![story.build()], true, "More match"),
        (Vec::new(), false, "No Work Item found"),
    ] {
        let app = App::scripted();
        let count = items.len();
        app.services
            .work_items()
            .parent_candidates
            .push_ok(Some(WorkItemCandidates { items, more }));
        let response = app
            .send(
                Req::get(&format!("{BULK}/parents?kind=task&q=pay"))
                    .session()
                    .htmx(),
            )
            .await;
        let text = response.text();
        let found = "data-bulk-parent=\"54\" data-kind=\"userstory\" data-title=\"Pay by card\"";
        assert_eq!(text.matches(found).count(), count, "{text}");
        assert!(text.contains(shown), "{text}");
    }
    let app = App::scripted();
    let response = app
        .send(
            Req::get(&format!("{BULK}/parents?kind=task&q=a&q=b"))
                .session()
                .htmx(),
        )
        .await;
    assert_eq!(response.status, StatusCode::BAD_REQUEST);
    assert_no_operation(&app.services, "a repeated text");
}

/// FR-VIEW-098: the fields and the search have the level of the write.
#[tokio::test]
async fn fr_view_098_a_viewer_gets_no_bulk_edit() {
    for uri in [
        BULK.to_owned(),
        format!("{BULK}/fields?kind=task"),
        format!("{BULK}/parents?kind=task&q=a"),
    ] {
        let app = App::scripted();
        let refusal =
            || error(ErrorKind::Forbidden, Code::Forbidden).with_requirement("FR-ACC-024");
        app.services.projects().write_context.push_err(refusal());
        let items = app.services.work_items();
        items.bulk_edit_fields.push_err(refusal());
        items.parent_candidates.push_err(refusal());
        let response = app.send(Req::get(&uri).session().htmx()).await;
        assert_eq!(response.status, StatusCode::FORBIDDEN, "{uri}");
    }
    let app = App::scripted();
    viewer(&app);
    let response = app
        .send(Req::get("/projects/demo/workitems").session())
        .await;
    for control in ["data-bulk-open", "data-wi-bulk", "data-bulk-item"] {
        assert!(!response.text().contains(control), "{control}");
    }
}

/// LA28: the addresses that an answer gives have the name of the project as the business layer reads
/// it, not the text of the request's address.
#[tokio::test]
async fn an_answer_gives_addresses_with_the_name_of_the_project() {
    for (request, header, starts) in [
        (
            Req::new(Method::POST, "/projects/%20demo%0A/boards").form("name=B"),
            "hx-redirect",
            "/projects/demo/boards/",
        ),
        (
            Req::new(Method::DELETE, "/projects/%20demo%0A/boards/1"),
            "hx-redirect",
            "/projects/demo/boards?all=1",
        ),
        (
            Req::new(Method::PATCH, "/projects/%20demo%0A/boards/1").form("name=B"),
            "hx-redirect",
            "/projects/demo/boards/1",
        ),
        (
            Req::new(
                Method::DELETE,
                "/projects/%20demo%0A/workitems/10?place=page",
            ),
            "hx-redirect",
            "/projects/demo/workitems?",
        ),
        (
            Req::get("/projects/%20demo%0A/tags?page=9999"),
            "location",
            "/projects/demo/tags",
        ),
        (
            Req::get("/projects/%20demo%0A/workitems/10?children_page=9999"),
            "location",
            "/projects/demo/workitems/10",
        ),
    ] {
        let app = App::scripted();
        let request = match header {
            "location" => request.session(),
            _ => request.web_write(),
        };
        let response = app.send(request).await;
        let address = response.header(header).unwrap_or_default();
        assert!(
            address.starts_with(starts),
            "{starts}: {address:?}, {}",
            response.text()
        );
    }
}

// ---------------------------------------------------------------------------------------------
// The Overview page (FR-VIEW-019, FR-VIEW-106 to FR-VIEW-121)
// ---------------------------------------------------------------------------------------------

/// The page asks for the project with the operation that the WEB API shares (LA35), then for its
/// blocks, both under the name of the address, and for nothing of the audit log. A refusal of either
/// is the error page.
#[tokio::test]
async fn the_overview_asks_for_the_project_then_for_its_blocks() {
    let app = App::scripted();
    let response = app.send(Req::get("/projects/demo").session()).await;
    assert_html(&response, StatusCode::OK, "overview");
    let settings = app.services.projects().get_settings.calls();
    assert_eq!(settings.len(), 1);
    assert_eq!(settings[0].1, "demo");
    let blocks = app.services.views().project_overview.calls();
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0].1, "demo");
    assert_eq!(app.services.audit().project_audit.call_count(), 0);

    // Refused by the first, the second is never asked.
    let app = App::scripted();
    app.services
        .projects()
        .get_settings
        .push_err(error(ErrorKind::NotFound, Code::NotFound));
    let response = app.send(Req::get("/projects/demo").session()).await;
    assert_eq!(response.status, StatusCode::NOT_FOUND);
    assert_eq!(app.services.views().project_overview.call_count(), 0);

    let app = App::scripted();
    app.services
        .views()
        .project_overview
        .push_err(error(ErrorKind::NotFound, Code::NotFound));
    let response = app.send(Req::get("/projects/demo").session()).await;
    assert_html(&response, StatusCode::NOT_FOUND, "refused");
    assert!(!response.text().contains("planner-overview"));
}

/// FR-VIEW-115: opening the form of the description gives the focus to its text, and saving gives it
/// back to "Edit description"; the page itself, when it loads, gives it to neither.
#[tokio::test]
async fn the_description_keeps_the_focus_through_an_edit() {
    let mut project = common::World::new(common::Variant::Typical).project;
    project.can_manage_settings = true;
    let app = App::scripted();
    app.services
        .projects()
        .project_context
        .push_ok(project.clone());
    let page = app.send(Req::get("/projects/demo").session()).await;
    assert!(page.text().contains("Edit description"));
    assert!(!page.text().contains("autofocus"));

    let form = app.send(Req::get("/projects/demo/edit").session()).await;
    assert_html(&form, StatusCode::OK, "form");
    assert!(form.text().contains(r#"name="desc" rows="6" autofocus>"#));

    app.services.projects().project_context.push_ok(project);
    let saved = app
        .send(
            Req::new(Method::PATCH, "/projects/demo")
                .web_write()
                .form("desc=x&csrf_token=FIELD"),
        )
        .await;
    assert_html(&saved, StatusCode::OK, "saved");
    assert!(saved.text().contains("autofocus>Edit description<"));
}

/// FR-PRJ-010, FR-VIEW-107 (U, 2026-12-29): the page of an administrator without a role has "Edit
/// description" and no My work; that of one who is `owner` has both. The output decides, and not
/// the role.
#[tokio::test]
async fn an_administrator_has_the_overview_that_the_business_layer_gives() {
    let world = common::World::new(common::Variant::Typical);
    for (role, my_work) in [
        (None, None),
        (
            Some(planner_domain::enums::Role::Owner),
            world.overview.my_work.clone(),
        ),
    ] {
        let has_work = my_work.is_some();
        let app = App::scripted();
        let mut admin = world.caller.ctx.clone();
        admin.is_admin = true;
        app.services
            .authentication()
            .authenticate_session
            .push_ok(Some((session_caller(), admin)));
        let mut project = world.project.clone();
        project.role = role;
        project.can_write = true;
        project.can_manage_settings = true;
        app.services.projects().project_context.push_ok(project);
        let mut overview = world.overview.clone();
        overview.my_work = my_work;
        app.services.views().project_overview.push_ok(overview);
        let response = app.send(Req::get("/projects/demo").session()).await;
        assert_html(&response, StatusCode::OK, "administrator");
        let text = response.text();
        assert!(text.contains("hx-get=\"/projects/demo/edit\""), "{role:?}");
        assert_eq!(text.contains("id=\"my-work\""), has_work, "{role:?}");
        assert_eq!(text.contains("My work"), has_work, "{role:?}");
        for block in ["totals", "current-sprint", "open-issues"] {
            assert!(
                text.contains(&format!("id=\"{block}\"")),
                "{role:?}: {block}"
            );
        }
    }
}

/// The filter that the business layer applies to the query of `href`, an address of the Work Item
/// list on the Overview page, and its order. The words are read here on purpose: the page writes
/// them, and a filter that applies to other ones has another canonical address.
fn applied(href: &str, world: &common::World) -> (AppliedFilter, Option<ListOrder>) {
    let mut order = None;
    let mut tokens = Vec::new();
    let query = href
        .split_once('?')
        .expect("a query")
        .1
        .replace("&amp;", "&");
    for pair in query.split('&') {
        let (key, value) = pair.split_once('=').expect("a pair");
        let special = |field, value| (field, FilterValue::Special(value));
        let (field, value) = match (key, value) {
            ("order", "asc") => {
                order = Some(ListOrder::Asc);
                continue;
            }
            ("assignee", "Me") => special(FilterField::Assignee, SpecialValue::Me),
            ("assignee", "None") => special(FilterField::Assignee, SpecialValue::None),
            ("sprint", "Current") => special(FilterField::Sprint, SpecialValue::Current),
            ("state", "closed") => (
                FilterField::State,
                FilterValue::State(WorkItemState::Closed),
            ),
            ("sprint", "None") => special(FilterField::Sprint, SpecialValue::None),
            ("or%5Bkind%5D", _) => {
                let kinds = &world.overview.totals.backlog_kinds;
                let kind = kinds.iter().find(|kind| kind.as_str() == value);
                let value = FilterValue::Kind(*kind.expect("a kind of the backlog"));
                match tokens.last_mut() {
                    Some(AppliedToken {
                        op: FilterOp::IsOneOf,
                        values,
                        ..
                    }) => values.push(value),
                    _ => tokens.push(common::token(
                        FilterField::Kind,
                        FilterOp::IsOneOf,
                        vec![value],
                    )),
                }
                continue;
            }
            ("state", "open") => (FilterField::State, FilterValue::State(WorkItemState::Open)),
            ("kind", "issue") => (
                FilterField::Kind,
                FilterValue::Kind(planner_domain::enums::WorkItemKind::Issue),
            ),
            ("tag", _) => {
                let tag = world.tag_options.tags.iter().find(|tag| {
                    planner_web::filter::canonical_query(&AppliedFilter {
                        tokens: vec![common::token(
                            FilterField::Tag,
                            FilterOp::Is,
                            vec![FilterValue::Tag((*tag).clone())],
                        )],
                        ..AppliedFilter::default()
                    }) == pair
                });
                (
                    FilterField::Tag,
                    FilterValue::Tag(tag.expect("a tag of the project").clone()),
                )
            }
            _ => panic!("{href}: {pair}"),
        };
        tokens.push(AppliedToken {
            field,
            op: FilterOp::Is,
            values: vec![value],
        });
    }
    // The business layer gives the tokens in the canonical order of the fields (FR-VIEW-048).
    tokens.sort_by_key(|token| {
        FilterField::ALL
            .iter()
            .position(|field| *field == token.field)
    });
    let filter = AppliedFilter {
        tokens,
        ..AppliedFilter::default()
    };
    (filter, order)
}

/// FR-VIEW-109 to FR-VIEW-121: every link of the page answers 200, those to the Work Item list
/// included, which redirects an address that is not canonical (FR-VIEW-048).
#[tokio::test]
async fn every_link_of_the_overview_answers_without_a_redirect() {
    use planner_business_contracts::dto::{MyWork, OverviewSprint, UnassignedWork};
    let world = common::World::new(common::Variant::Typical);
    let empty = |unassigned| {
        let mut overview = world.overview.clone();
        overview.my_work = Some(MyWork {
            unassigned: Some(unassigned),
            ..MyWork::default()
        });
        overview
    };
    let mut no_sprint = world.overview.clone();
    no_sprint.sprint = OverviewSprint::None;
    let mut links = std::collections::BTreeSet::new();
    for overview in [
        world.overview.clone(),
        empty(UnassignedWork::CurrentSprint),
        empty(UnassignedWork::Project),
        no_sprint,
    ] {
        let app = App::scripted();
        app.services.views().project_overview.push_ok(overview);
        let response = app.send(Req::get("/projects/demo").session()).await;
        assert_eq!(response.status, StatusCode::OK);
        let (_, content) = response
            .text()
            .split_once("planner-overview")
            .expect("the blocks");
        links.extend(
            content
                .split("href=\"")
                .skip(1)
                .filter_map(|rest| rest.split('"').next())
                .filter(|href| href.starts_with("/projects/demo"))
                .map(ToOwned::to_owned),
        );
    }
    for query in [
        "state=open",
        "state=closed",
        "sprint=None&amp;or%5Bkind%5D=userstory&amp;or%5Bkind%5D=task&amp;or%5Bkind%5D=defect&amp;or%5Bkind%5D=refactoring&amp;or%5Bkind%5D=spike&amp;or%5Bkind%5D=issue&amp;state=open",
        "assignee=Me&amp;state=open",
        "assignee=None&amp;sprint=Current&amp;state=open",
        "assignee=None&amp;state=open",
        "kind=issue&amp;state=open&amp;order=asc",
    ] {
        let href = format!("/projects/demo/workitems?{query}");
        assert!(links.contains(&href), "{href}: {links:?}");
    }
    assert!(links.contains("/projects/demo/sprints"), "{links:?}");
    for href in &links {
        let app = App::scripted();
        if href.contains("/workitems?") {
            let (filter, order) = applied(href, &world);
            let mut view = list_with(filter);
            view.page.order = order;
            app.services.work_items().list_work_item_rows.push_ok(view);
        }
        let response = app
            .send(Req::get(&href.replace("&amp;", "&")).session())
            .await;
        assert_eq!(
            response.status,
            StatusCode::OK,
            "{href}: {:?}",
            response.header("location")
        );
    }
}

/// The Sprint list as the business layer answers it under the filter `state`, `search`.
fn sprints_under(
    state: Option<planner_domain::enums::SprintState>,
    search: Option<&str>,
    total: u32,
    order: Option<ListOrder>,
) -> planner_business_contracts::dto::SprintListView {
    let w = common::World::new(common::Variant::Typical);
    let mut list = w.sprints;
    list.page.total = total;
    list.page.order = order;
    list.state = state;
    list.search = search.map(str::to_owned);
    list
}

/// FR-SPR-044, FR-REL-032, FR-PLT-032: the lists have one canonical address per filter, order, page
/// size and page; any other one of the same page is sent to it, the submission of the filter form
/// among them.
#[tokio::test]
async fn fr_spr_044_the_planning_lists_have_one_canonical_address() {
    use planner_domain::enums::{ReleaseState, SprintState};
    let list = "/projects/demo/sprints";
    for (query, location) in [
        ("state=active&search=a%20b&order=desc&page=2", None),
        (
            "page=2&order=desc&search=a+b&state=active",
            Some("?state=active&search=a%20b&order=desc&page=2"),
        ),
        (
            "state=active&search=a%20b&page=1",
            Some("?state=active&search=a%20b"),
        ),
        (
            "state=active&search=a%20b&limit=0050",
            Some("?state=active&search=a%20b&limit=50"),
        ),
        (
            "state=active&search=a%20b&order=%20desc",
            Some("?state=active&search=a%20b&order=desc"),
        ),
        (
            "state=active&search=%20a%20b%20&page=9",
            Some("?state=active&search=a%20b&page=3"),
        ),
    ] {
        let app = App::scripted();
        app.services.sprints().list_sprints.push_ok(sprints_under(
            Some(SprintState::Active),
            Some("a b"),
            120,
            desc_when(query.contains("desc")),
        ));
        let response = app
            .send(Req::get(&format!("{list}?{query}")).session())
            .await;
        if let Some(location) = location {
            assert_eq!(response.status, StatusCode::SEE_OTHER, "{query}");
            assert_eq!(
                response.header("location"),
                Some(format!("{list}{location}").as_str()),
                "{query}"
            );
        } else {
            assert_html(&response, StatusCode::OK, query);
        }
    }
    let app = App::scripted();
    let w = common::World::new(common::Variant::Typical);
    app.services.releases().list_releases.push_ok(
        planner_business_contracts::dto::ReleaseListView {
            state: Some(ReleaseState::Released),
            ..w.releases
        },
    );
    let response = app
        .send(Req::get("/projects/demo/releases?search=&state=released").session())
        .await;
    assert_eq!(response.status, StatusCode::SEE_OTHER);
    assert_eq!(
        response.header("location"),
        Some("/projects/demo/releases?state=released")
    );
}

/// FR-TAG-023, FR-ACC-029: so do the lists of tags and members, under `type` and `role`.
#[tokio::test]
async fn fr_tag_023_fr_acc_029_the_lists_have_one_canonical_address() {
    use planner_domain::enums::{Role, TagType};
    let w = common::World::new(common::Variant::Typical);
    for (list, field) in [
        ("/projects/demo/tags", "type=scoped"),
        ("/projects/demo/members", "role=viewer"),
        ("/admin/projects/demo", "role=viewer"),
    ] {
        let written = format!("{field}&search=a%20b&order=desc&page=2");
        for (query, moved) in [
            (written.clone(), false),
            (format!("page=2&order=desc&search=+a+b&{field}"), true),
            (format!("{field}&search=a%20b&order=%20desc&page=2"), true),
            (format!("{field}&search=a%20b&order=desc&page=02"), true),
        ] {
            let app = App::scripted();
            let mut tags = w.tags.clone();
            tags.tag_type = Some(TagType::Scoped);
            tags.search = Some("a b".to_owned());
            tags.page = common::paged(tags.page.items, 120, 2);
            tags.page.order = Some(ListOrder::Desc);
            let mut members = w.members.clone();
            members.role = Some(Role::Viewer);
            members.search = Some("a b".to_owned());
            members.page = common::paged(members.page.items, 120, 2);
            members.page.order = Some(ListOrder::Desc);
            app.services.tags().list_tags.push_ok(tags);
            app.services.access().list_members.push_ok(members);
            let uri = format!("{list}?{query}");
            let response = app.send(Req::get(&uri).session()).await;
            if moved {
                assert_eq!(response.status, StatusCode::SEE_OTHER, "{uri}");
                assert_eq!(
                    response.header("location"),
                    Some(format!("{list}?{written}").as_str()),
                    "{uri}"
                );
            } else {
                assert_html(&response, StatusCode::OK, &uri);
            }
        }
    }
}

/// FR-SPR-038, FR-SPR-039, FR-REL-031, FR-TAG-022, FR-ACC-028, FR-AUD-024, FR-IDN-035 (LA10): every
/// parameter that is no page parameter is passed
/// on as given, an unknown one, an empty one and a repeated one included, and the business layer
/// refuses it; the refusal of a `state`, a `type` or a `role` shows the values accepted.
#[tokio::test]
#[allow(clippy::too_many_lines, reason = "one row for each list")]
async fn fr_spr_039_the_filter_is_the_business_layers_to_refuse() {
    let given = |pairs: &[(&str, &str)]| -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect()
    };
    for (path, field, requirement, message) in [
        (
            "/projects/demo/sprints",
            "state",
            "FR-SPR-039",
            "Use one of these values: planned, active, closed.",
        ),
        (
            "/projects/demo/releases",
            "state",
            "FR-REL-031",
            "Use one of these values: unreleased, released.",
        ),
        (
            "/projects/demo/tags",
            "type",
            "FR-TAG-022",
            "Use one of these values: simple, scoped.",
        ),
        (
            "/projects/demo/members",
            "role",
            "FR-ACC-028",
            "Use one of these values: owner, member, viewer.",
        ),
        (
            "/admin/projects/demo",
            "role",
            "FR-ACC-028",
            "Use one of these values: owner, member, viewer.",
        ),
        (
            "/projects/demo/audit",
            "action",
            "FR-AUD-024",
            "Use one of these values: create, modify, delete.",
        ),
        (
            "/admin/audit",
            "action",
            "FR-AUD-024",
            "Use one of these values: create, modify, delete.",
        ),
        (
            "/admin/users",
            "state",
            "FR-IDN-035",
            "Use one of these values: active, deactivated.",
        ),
    ] {
        for (query, pairs) in [
            (format!("{field}=Active"), given(&[(field, "Active")])),
            (format!("{field}="), given(&[(field, "")])),
            (
                format!("{field}=a&{field}=b&order=desc"),
                given(&[(field, "a"), (field, "b")]),
            ),
            (
                format!("{field}%5B!%5D=a&search=%20x&bogus=1"),
                given(&[
                    (format!("{field}[!]").as_str(), "a"),
                    ("search", " x"),
                    ("bogus", "1"),
                ]),
            ),
        ] {
            let app = App::scripted();
            let refusal = || {
                BusinessError::validation(
                    "The filter is invalid.",
                    vec![FieldError::new(field, FieldCode::Malformed, requirement).with_value("x")],
                )
            };
            app.services.sprints().list_sprints.push_err(refusal());
            app.services.releases().list_releases.push_err(refusal());
            app.services.tags().list_tags.push_err(refusal());
            app.services.access().list_members.push_err(refusal());
            app.services.audit().project_audit.push_err(refusal());
            app.services.audit().platform_audit.push_err(refusal());
            app.services.identity().list_users.push_err(refusal());
            let what = format!("{path}?{query}");
            let response = app.send(Req::get(&what).session()).await;
            assert_html(&response, StatusCode::BAD_REQUEST, &what);
            assert_eq!(
                field_entries(response.text()),
                [(
                    field.to_owned(),
                    "MALFORMED".to_owned(),
                    requirement.to_owned()
                )],
                "{what}"
            );
            assert!(response.text().contains(message), "{what}");
            let sprints = app.services.sprints().list_sprints.calls();
            let releases = app.services.releases().list_releases.calls();
            let tags = app.services.tags().list_tags.calls();
            let members = app.services.access().list_members.calls();
            let entries = app.services.audit().project_audit.calls();
            let central = app.services.audit().platform_audit.calls();
            let users = app.services.identity().list_users.calls();
            let input = sprints
                .first()
                .map(|call| &call.2)
                .or_else(|| releases.first().map(|call| &call.2))
                .or_else(|| tags.first().map(|call| &call.2))
                .or_else(|| members.first().map(|call| &call.2))
                .or_else(|| entries.first().map(|call| &call.2))
                .or_else(|| central.first().map(|call| &call.1))
                .or_else(|| users.first().map(|call| &call.1))
                .expect("one read");
            assert_eq!(input.filter.pairs, pairs, "{what}");
        }
    }
}

/// FR-SPR-049, FR-SPR-050, FR-SPR-051, FR-REL-032, FR-REL-035: from the list the edit form is a
/// dialog and a change reloads the list; from the item page, and without `HX-Current-URL`, the form
/// takes the place of the values and a change answers with the fragment.
#[tokio::test]
async fn fr_spr_050_a_change_from_the_list_shows_the_list_again() {
    for (list, item, dialog, writes) in [
        (
            "/projects/demo/sprints",
            "/projects/demo/sprints/3",
            "id=\"sprint-dialog\"",
            vec![
                (Method::PATCH, "", "goal=G"),
                (Method::POST, "/activate", ""),
                (Method::POST, "/close", ""),
            ],
        ),
        (
            "/projects/demo/releases",
            "/projects/demo/releases/1",
            "id=\"release-dialog\"",
            vec![
                (Method::PATCH, "", "desc=D"),
                (Method::POST, "/release", "releaseddt=2026-12-15"),
            ],
        ),
    ] {
        for (current, of_list) in [
            (Some(format!("{ORIGIN}{list}")), true),
            (Some(format!("{ORIGIN}{list}?order=desc&page=2")), true),
            (Some(format!("{ORIGIN}{item}")), false),
            (Some(format!("https://other.example{list}")), false),
            (None, false),
        ] {
            let from = |request: Req| match &current {
                Some(url) => request.header("hx-current-url", url),
                None => request,
            };
            let app = App::scripted();
            let response = app
                .send(from(Req::get(&format!("{item}/edit")).session().htmx()))
                .await;
            let what = format!("{item} from {current:?}");
            assert_html(&response, StatusCode::OK, &what);
            assert_eq!(response.text().contains(dialog), of_list, "{what}");
            assert_eq!(
                response.text().contains("data-cancel=\"restore\""),
                !of_list,
                "{what}"
            );
            for (method, path, form) in &writes {
                let app = App::scripted();
                let response = app
                    .send(from(
                        Req::new(method.clone(), &format!("{item}{path}"))
                            .web_write()
                            .header("x-csrf-token", CSRF)
                            .form(*form),
                    ))
                    .await;
                let what = format!("{method} {what}{path}");
                assert_eq!(response.status, StatusCode::OK, "{what}");
                assert_eq!(
                    response.header("hx-refresh"),
                    of_list.then_some("true"),
                    "{what}"
                );
                assert_eq!(response.body.is_empty(), of_list, "{what}");
            }
        }
    }
}

/// FR-SPR-050: a refused change of the list shows its reason and leaves the list as it is: no
/// reload.
#[tokio::test]
async fn a_refused_change_leaves_the_list_as_it_is() {
    let app = App::scripted();
    app.services
        .sprints()
        .activate_sprint
        .push_err(BusinessError::new(
            ErrorKind::Conflict,
            Code::SprAlreadyActive,
            "Another Sprint is active.",
        ));
    let response = app
        .send(
            Req::new(Method::POST, "/projects/demo/sprints/3/activate")
                .web_write()
                .header("x-csrf-token", CSRF)
                .header("hx-current-url", &format!("{ORIGIN}/projects/demo/sprints"))
                .form(""),
        )
        .await;
    assert_html(&response, StatusCode::CONFLICT, "refused");
    assert_eq!(response.header("hx-refresh"), None);
    assert_eq!(response.header("hx-retarget"), Some("#errors"));
    assert!(response.text().contains("data-code=\"SPR_ALREADY_ACTIVE\""));
}

/// FR-TAG-023, FR-ACC-034: a change of a tag or of a member shows the list again, wherever the
/// request comes from, since neither has another page; a refused one keeps the dialog and the list.
#[tokio::test]
async fn fr_acc_034_a_change_of_a_tag_or_of_a_member_shows_the_list_again() {
    for (item, form) in [
        ("/projects/demo/tags/2", "name=priority"),
        ("/projects/demo/members/3", "role=viewer"),
    ] {
        let write = || {
            Req::new(Method::PATCH, item)
                .web_write()
                .header("x-csrf-token", CSRF)
                .form(form)
        };
        let app = App::scripted();
        let response = app.send(write()).await;
        assert_eq!(response.status, StatusCode::OK, "{item}");
        assert_eq!(response.header("hx-refresh"), Some("true"), "{item}");
        assert!(response.body.is_empty(), "{item}");

        let app = App::scripted();
        let refusal = |code| BusinessError::new(ErrorKind::Conflict, code, "Refused.");
        app.services
            .tags()
            .update_tag
            .push_err(refusal(Code::TagDuplicate));
        app.services
            .access()
            .update_member
            .push_err(refusal(Code::AccLastOwner));
        let response = app.send(write()).await;
        assert_html(&response, StatusCode::CONFLICT, item);
        assert_eq!(response.header("hx-refresh"), None, "{item}");
    }
}

/// FR-ACC-033, FR-ACC-009: the dialog of a member asks the business layer for the right to manage the
/// membership and then for the member, named by the user id of the address; what it refuses is shown.
#[tokio::test]
async fn fr_acc_033_the_edit_dialog_reads_the_member() {
    let path = "/projects/demo/members/3/edit";
    let app = App::scripted();
    let response = app.send(Req::get(path).session().htmx()).await;
    assert_html(&response, StatusCode::OK, path);
    assert_eq!(app.services.projects().settings_context.call_count(), 1);
    let calls = app.services.access().get_member.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        (calls[0].1.as_str(), &calls[0].2),
        ("demo", &UserInput::from(3))
    );

    let app = App::scripted();
    app.services
        .access()
        .get_member
        .push_err(BusinessError::new(
            ErrorKind::NotFound,
            Code::NotFound,
            "The user is no member of the project.",
        ));
    let response = app.send(Req::get(path).session().htmx()).await;
    assert_html(&response, StatusCode::NOT_FOUND, path);

    let app = App::scripted();
    let path = "/projects/demo/members/ana/edit";
    let response = app.send(Req::get(path).session().htmx()).await;
    assert_html(&response, StatusCode::BAD_REQUEST, path);
    assert_eq!(app.services.access().get_member.call_count(), 0);
}

// ---------------------------------------------------------------------------------------------
// Administration lists, and lists of projects, boards and tokens (architecture.md)
// ---------------------------------------------------------------------------------------------

/// Scripts the lists of the administration, of projects and of boards to answer once each, as read
/// under every filter that they have, with 120 records and in descending order.
fn filtered_lists(app: &App) {
    let w = common::World::new(common::Variant::Typical);
    let s = &app.services;
    macro_rules! answer {
        ($method:expr, $list:expr, {$($field:ident: $value:expr),*}) => {{
            let mut list = $list;
            list.page.total = 120;
            list.page.order = Some(ListOrder::Desc);
            list.search = Some("a b".to_owned());
            $(list.$field = $value;)*
            $method.push_ok(list);
        }};
    }
    let (create, first, last) = (
        Some(planner_domain::enums::AuditAction::Create),
        Some(common::date(2026, 12, 1)),
        Some(common::date(2026, 12, 7)),
    );
    answer!(s.projects().list_projects, w.projects, {});
    answer!(s.projects().administered_projects, w.administered, {});
    answer!(s.boards().list_boards, w.boards, {});
    answer!(s.identity().list_users, w.admin_users, {
        state: Some(planner_domain::enums::UserState::Deactivated)
    });
    answer!(s.audit().project_audit, w.project_audit, {action: create, from: first, to: last});
    answer!(s.audit().platform_audit, w.platform_audit, {action: create, from: first, to: last});
}

/// The filter of each of these lists as its canonical address writes it.
const FILTERED_LISTS: [(&str, &str); 6] = [
    ("/projects", "search=a%20b"),
    ("/projects/demo/boards", "all=1&search=a%20b"),
    ("/admin/projects", "search=a%20b"),
    ("/admin/users", "state=deactivated&search=a%20b"),
    (
        "/projects/demo/audit",
        "action=create&from=2026-12-01&to=2026-12-07&search=a%20b",
    ),
    (
        "/admin/audit",
        "action=create&from=2026-12-01&to=2026-12-07&search=a%20b",
    ),
];

/// FR-PRJ-027, FR-PRJ-033, FR-IDN-037, FR-AUD-026, FR-KBN-086: each of these lists has one address for
/// its filter, its order, its size and its page; any other is answered with 303 to it. Every address of
/// the list of boards has `all=1` (FR-KBN-061).
#[tokio::test]
async fn the_other_lists_have_one_canonical_address() {
    for (list, filter) in FILTERED_LISTS {
        let written = format!("{filter}&order=desc&page=2");
        let mut backwards: Vec<&str> = written.split('&').collect();
        backwards.reverse();
        for (query, moved) in [
            (written.clone(), false),
            (backwards.join("&"), true),
            (written.replace("a%20b", "+a+b"), true),
            (written.replace("page=2", "page=02"), true),
        ] {
            let app = App::scripted();
            filtered_lists(&app);
            let uri = format!("{list}?{query}");
            let response = app.send(Req::get(&uri).session()).await;
            if moved {
                assert_eq!(response.status, StatusCode::SEE_OTHER, "{uri}");
                assert_eq!(
                    response.header("location"),
                    Some(format!("{list}?{written}").as_str()),
                    "{uri}"
                );
                continue;
            }
            assert_html(&response, StatusCode::OK, &uri);
            for (label, page) in [("Page 1", ""), ("Page 3", "page=3")] {
                let link = format!(
                    "{} aria-label=\"{label}\"",
                    attribute("href", &with_query(list, &[filter, "order=desc", page]))
                );
                assert!(response.text().contains(&link), "{uri}: {link}");
            }
        }
    }
}

/// FR-KBN-061: `all` says which page is meant and is no key of the filter: the business layer does not
/// get it.
#[tokio::test]
async fn fr_kbn_061_all_is_no_key_of_the_filter() {
    let app = App::scripted();
    let uri = "/projects/demo/boards?all=1&search=x&bogus=2";
    app.send(Req::get(uri).session()).await;
    assert_eq!(
        app.services.boards().list_boards.calls()[0].2.filter.pairs,
        [
            ("search".to_owned(), "x".to_owned()),
            ("bogus".to_owned(), "2".to_owned())
        ]
    );
}

/// FR-AUD-031: the filter bar of an audit log asks before it leaves the page. An accepted filter is
/// answered with the canonical address to open, a refused one with the refusal alone, whose status and
/// fields are those of the same request without htmx.
#[tokio::test]
async fn fr_aud_031_the_audit_filter_is_asked_before_the_page_is_left() {
    for (list, filter) in &FILTERED_LISTS[4..] {
        let app = App::scripted();
        filtered_lists(&app);
        let uri =
            format!("{list}?search=+a+b&to=2026-12-07&from=2026-12-01&action=create&order=desc");
        let response = app.send(Req::get(&uri).session().htmx()).await;
        assert_eq!(response.status, StatusCode::OK, "{uri}");
        assert_eq!(
            response.header("hx-redirect"),
            Some(format!("{list}?{filter}&order=desc").as_str())
        );
        assert!(response.body.is_empty(), "{uri}");

        for htmx in [true, false] {
            let app = App::scripted();
            let refusal = || {
                BusinessError::validation(
                    "The filter is invalid.",
                    ["from", "to"]
                        .map(|field| {
                            FieldError::new(field, FieldCode::EndBeforeStart, "FR-AUD-024")
                                .with_value("2026-12-01")
                        })
                        .to_vec(),
                )
            };
            app.services.audit().project_audit.push_err(refusal());
            app.services.audit().platform_audit.push_err(refusal());
            let uri = format!("{list}?from=2026-12-07&to=2026-12-01");
            let request = Req::get(&uri).session();
            let request = if htmx { request.htmx() } else { request };
            let response = app.send(request).await;
            assert_html(&response, StatusCode::BAD_REQUEST, &uri);
            assert_eq!(response.is_page(), !htmx, "{uri}");
            assert_eq!(
                field_entries(response.text()),
                ["from", "to"].map(|field| (
                    field.to_owned(),
                    "END_BEFORE_START".to_owned(),
                    "FR-AUD-024".to_owned()
                )),
                "{uri}"
            );
            assert!(
                response
                    .text()
                    .contains("The day of From must not be later than the day of To."),
                "{uri}: {}",
                response.text()
            );
        }
    }
}

/// BR-PRJ-002, FR-PRJ-024: the administration pages show the refusal of the business layer to a caller
/// that is no administrator, and nothing of the list.
#[tokio::test]
async fn the_administration_lists_are_refused_to_others() {
    for path in ["/admin/projects", "/admin/users", "/admin/audit"] {
        let app = App::scripted();
        let refused = || error(ErrorKind::Forbidden, Code::Forbidden);
        app.services
            .projects()
            .administered_projects
            .push_err(refused());
        app.services.identity().list_users.push_err(refused());
        app.services.audit().platform_audit.push_err(refused());
        let response = app.send(Req::get(path).session()).await;
        assert_html(&response, StatusCode::FORBIDDEN, path);
        assert!(response.is_page(), "{path}");
        assert!(!response.text().contains("data-plan-list"), "{path}");
        assert_eq!(app.services.projects().list_projects.call_count(), 0);
    }
}

// ---------------------------------------------------------------------------------------------
// Administration page of a project (FR-PRJ-036…041; architecture.md)
// ---------------------------------------------------------------------------------------------

/// FR-PRJ-036: the business layer says who opens the page, before anything of the project is read and
/// whatever else the address has; its refusal is shown, and no list.
#[tokio::test]
async fn fr_prj_036_the_page_asks_first_who_may_open_it() {
    for (kind, code, status) in [
        (ErrorKind::Forbidden, Code::Forbidden, StatusCode::FORBIDDEN),
        (ErrorKind::NotFound, Code::NotFound, StatusCode::NOT_FOUND),
    ] {
        for uri in [
            "/admin/projects/demo",
            "/admin/projects/demo?role=Owner&bogus=1",
            "/admin/projects/demo?limit=0&page=2",
            "/admin/projects/Bad%20Name",
        ] {
            let app = App::scripted();
            app.services
                .projects()
                .administered_project
                .push_err(error(kind, code));
            let response = app.send(Req::get(uri).session()).await;
            assert_html(&response, status, uri);
            assert!(response.is_page(), "{uri}");
            assert!(!response.text().contains("data-plan-list"), "{uri}");
            assert_eq!(app.services.access().list_members.call_count(), 0, "{uri}");
            assert_eq!(app.services.projects().get_settings.call_count(), 0);
        }
    }
    let app = App::scripted();
    let response = app
        .send(Req::get("/admin/projects/new?role=viewer&search=x").session())
        .await;
    assert_eq!(response.status, StatusCode::SEE_OTHER, "as applied: none");
    let calls = app.services.projects().administered_project.calls();
    assert_eq!(calls[0].1, "new");
    let calls = app.services.access().list_members.calls();
    assert_eq!(calls[0].1, "new");
    assert_eq!(
        calls[0].2.filter.pairs,
        [("role", "viewer"), ("search", "x")]
            .map(|(key, value)| (key.to_owned(), value.to_owned()))
    );
}

/// FR-PRJ-038, FR-PRJ-039, FR-VIEW-115: the description and the members are those of the project's own
/// pages, by the same operations. The page that sends the request chooses only what is shown: the
/// administration page gets a dialog, the block of three lines and itself again.
#[tokio::test]
async fn fr_prj_038_039_the_answers_follow_the_page_that_asks() {
    for (current, administration) in [
        (Some("/admin/projects/demo"), true),
        (Some("/admin/projects/demo?role=owner&page=2"), true),
        (Some("/admin/projects/other"), false),
        (Some("/admin/projects"), false),
        (Some("/projects/demo"), false),
        (None, false),
    ] {
        let from = |request: Req| match current {
            Some(path) => request.header("hx-current-url", &format!("{ORIGIN}{path}")),
            None => request,
        };
        let app = App::scripted();
        let response = app
            .send(from(Req::get("/projects/demo/edit").session().htmx()))
            .await;
        assert_html(&response, StatusCode::OK, "the form");
        let shown = response.text();
        assert_eq!(
            shown.contains("id=\"project-desc-dialog\""),
            administration,
            "{current:?}"
        );
        assert_eq!(app.services.projects().settings_context.call_count(), 1);

        let app = App::scripted();
        let mut project = common::World::new(common::Variant::Typical).project;
        project.can_manage_settings = true;
        app.services.projects().project_context.push_ok(project);
        let save = Req::new(Method::PATCH, "/projects/demo")
            .web_write()
            .form("desc=D");
        let response = app.send(from(save)).await;
        assert_html(&response, StatusCode::OK, "the block");
        let shown = response.text();
        assert_eq!(
            (
                shown.contains("planner-long-3"),
                shown.contains("planner-long-6"),
                shown.contains("hx-target=\"#project-dialog-slot\""),
            ),
            (administration, !administration, administration),
            "{current:?}"
        );
        assert!(shown.contains(" autofocus>Edit description"), "{current:?}");
        let calls = app.services.projects().update_settings.calls();
        assert_eq!((calls.len(), calls[0].1.as_str()), (1, "demo"));
        assert_eq!(calls[0].2.desc, Some(Some("D".to_owned())));

        let app = App::scripted();
        let remove = Req::new(Method::DELETE, "/projects/demo/members/3")
            .web_write()
            .header("x-csrf-token", CSRF);
        let response = app.send(from(remove)).await;
        assert_eq!(response.status, StatusCode::OK, "{current:?}");
        assert_eq!(
            response.header("hx-refresh"),
            (administration || current.is_none()).then_some("true"),
            "{current:?}"
        );
    }
}

/// FR-PRJ-039, FR-ACC-014: the refusal of the last owner is shown and the page stays.
#[tokio::test]
async fn fr_prj_039_the_last_owner_is_refused_on_the_page() {
    let current = format!("{ORIGIN}/admin/projects/demo");
    for (method, form) in [(Method::PATCH, "role=viewer"), (Method::DELETE, "")] {
        let app = App::scripted();
        let refusal = || error(ErrorKind::Conflict, Code::AccLastOwner);
        app.services.access().update_member.push_err(refusal());
        app.services.access().remove_member.push_err(refusal());
        let mut request = Req::new(method.clone(), "/projects/demo/members/3")
            .web_write()
            .header("x-csrf-token", CSRF)
            .header("hx-current-url", &current);
        if method == Method::PATCH {
            request = request.form(form);
        }
        let response = app.send(request).await;
        assert_html(&response, StatusCode::CONFLICT, method.as_str());
        assert_eq!(response.header("hx-refresh"), None, "{method}");
        assert!(
            response.text().contains(
                "A project must keep at least one owner. Make another member an owner first."
            ),
            "{method}: {}",
            response.text()
        );
    }
}

/// FR-PRJ-031, FR-PRJ-040: a project deleted in the list shows the list again; one deleted on its own
/// administration page, which is gone, opens the list without a filter; a refusal does neither.
#[tokio::test]
async fn fr_prj_040_a_project_deleted_on_its_page_opens_the_list() {
    for project in ["demo", "new"] {
        for (current, refresh, redirect) in [
            ("/admin/projects?search=d&page=2", Some("true"), None),
            (
                "/admin/projects/demo?role=owner",
                None,
                Some("/admin/projects"),
            ),
        ] {
            let request = || {
                Req::new(Method::DELETE, &format!("/admin/projects/{project}"))
                    .web_write()
                    .header("x-csrf-token", CSRF)
                    .header("hx-current-url", &format!("{ORIGIN}{current}"))
            };
            let app = App::scripted();
            let response = app.send(request()).await;
            assert_eq!(response.status, StatusCode::OK, "{project} {current}");
            assert_eq!(response.header("hx-refresh"), refresh, "{current}");
            assert_eq!(response.header("hx-redirect"), redirect, "{current}");
            assert!(response.body.is_empty(), "{current}");
            let calls = app.services.projects().delete_project.calls();
            assert_eq!(calls[0].1, project);

            let app = App::scripted();
            app.services
                .projects()
                .delete_project
                .push_err(error(ErrorKind::NotFound, Code::NotFound));
            let response = app.send(request()).await;
            assert_html(&response, StatusCode::NOT_FOUND, current);
            assert_eq!(response.header("hx-refresh"), None, "{current}");
            assert_eq!(response.header("hx-redirect"), None, "{current}");
        }
    }
}
