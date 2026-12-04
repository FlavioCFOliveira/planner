//! Smoke test of the in-process test server harness (`support`): the production Container is
//! built against a fresh test database set, the startup sequence runs, `/ready` answers 200 and
//! one token request to `/api/v1/projects` answers 200 (testing.md › Integration tests,
//! Layer tests › Architecture: "One test builds the `Container` against the test database and
//! serves a request").
//!
//! The two other tests prove the harness's WEBSITE credentials (session cookie, CSRF token and
//! `Origin`) and its backdated rows (T10), which the rule tests build on.

#[path = "../src/config.rs"]
#[allow(dead_code)]
mod config;
#[path = "../src/container.rs"]
#[allow(dead_code)]
mod container;
#[path = "../src/listener.rs"]
#[allow(dead_code)]
mod listener;
mod support;

use planner_business_contracts::dto::PageInput;
use planner_business_contracts::services::projects::IProjectService;
use planner_business_contracts::services::registry::IServices;
use planner_web::http::p8_cookies::SESSION_COOKIE;
use support::{GrantLevel, Method, NewSession, StatusCode, TestServer, set_cookie};

#[tokio::test(flavor = "multi_thread")]
async fn harness_boots_and_serves_one_token_request() {
    let server = TestServer::start().await;
    let client = server.client();

    let health = client.get("/health").send().await.expect("GET /health");
    assert_eq!(health.status(), StatusCode::OK);
    let ready = client.get("/ready").send().await.expect("GET /ready");
    assert_eq!(ready.status(), StatusCode::OK);

    // A project created through the Projects unit by an administrator session, and a token of
    // its owner granted `read` on it.
    let admin = server.admin("admin-1").await;
    let owner = server.user("owner-1").await;
    let admin_session = server.session(admin).await;
    let project = server
        .create_project(&admin_session, "smoke", &[owner])
        .await;
    assert_eq!(project.name.as_str(), "smoke");
    let token = server.token(owner, &[("smoke", GrantLevel::Read)]).await;

    let response = client
        .api(Method::GET, "/api/v1/projects", &token)
        .send()
        .await
        .expect("GET /api/v1/projects");
    assert_eq!(response.status(), StatusCode::OK);
    let body: serde_json::Value = response.json().await.expect("JSON body");
    assert!(body.to_string().contains("\"smoke\""), "{body}");

    // The same list in process, through the built services.
    let caller = server.token_caller(&token).await;
    let page = server
        .services()
        .projects()
        .list_projects(&caller, &PageInput::default())
        .await
        .expect("list_projects");
    let names: Vec<&str> = page.items.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["smoke"]);

    // Without the device header the token is refused (the client adds it by default).
    let refused = client
        .get("/api/v1/projects")
        .header("authorization", format!("Bearer {}", token.secret))
        .send()
        .await
        .expect("GET /api/v1/projects without X-Device-Id");
    assert_eq!(refused.status(), StatusCode::UNAUTHORIZED);

    server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn harness_presents_the_session_cookie_csrf_token_and_origin() {
    let server = TestServer::start().await;
    let client = server.client();
    let admin = server.admin("admin-2").await;
    let session = server.session(admin).await;

    let page = client
        .web(Method::GET, "/", &session)
        .send()
        .await
        .expect("GET /");
    assert_eq!(page.status(), StatusCode::OK);

    // A state-changing request without the CSRF token is refused (security.md, CSRF).
    let refused = client
        .request(Method::POST, "/auth/logout")
        .header("cookie", support::session_cookie(&session))
        .header("origin", support::PUBLIC_URL)
        .header("content-type", "application/x-www-form-urlencoded")
        .body("")
        .send()
        .await
        .expect("POST /auth/logout without CSRF");
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);

    // With the harness's credentials: 303 to `/` and the cookie expired.
    let logout = client
        .web_form(Method::POST, "/auth/logout", &session, &[])
        .send()
        .await
        .expect("POST /auth/logout");
    assert_eq!(logout.status(), StatusCode::SEE_OTHER);
    assert_eq!(
        logout
            .headers()
            .get("location")
            .map(reqwest::header::HeaderValue::as_bytes),
        Some(&b"/"[..])
    );
    let expired = set_cookie(&logout, SESSION_COOKIE).expect("the session cookie is expired");
    assert!(expired.contains("Max-Age=0"), "{expired}");

    let after = client
        .web(Method::GET, "/", &session)
        .send()
        .await
        .expect("GET / after logout");
    assert_eq!(after.status(), StatusCode::UNAUTHORIZED);

    server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn harness_backdates_rows_instead_of_controlling_the_clock() {
    let server = TestServer::start().await;
    let client = server.client();
    let user = server.user("user-3").await;

    // T10: last seen 8 h + 1 min ago, past the default idle timeout (SE2).
    let idle = server
        .insert_session(&NewSession::new(user).at(-9 * 3600, -(8 * 3600 + 60)))
        .await;
    let response = client
        .web(Method::GET, "/", &idle)
        .send()
        .await
        .expect("GET / with an idle session");
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    // Last seen 7 h 59 min ago: still valid.
    let fresh = server
        .insert_session(&NewSession::new(user).at(-9 * 3600, -(8 * 3600 - 60)))
        .await;
    let response = client
        .web(Method::GET, "/", &fresh)
        .send()
        .await
        .expect("GET / with a recent session");
    assert_eq!(response.status(), StatusCode::OK);

    server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_dropped_without_stop_releases_the_instance_guard() {
    // The `Drop` of a server that was not stopped (a panicking test) shuts it down before the
    // database set is released, so the next server's instance guard (A1) is free.
    let first = TestServer::start().await;
    drop(first);
    let second = TestServer::start().await;
    let ready = second
        .client()
        .get("/ready")
        .send()
        .await
        .expect("GET /ready");
    assert_eq!(ready.status(), StatusCode::OK);
    second.stop().await;
}
