//! WEB API contract tests (task #121; testing.md, Layer tests: Presentation; LA16).
//!
//! `planner_web::router()` over the `planner-testkit` contract fakes (#175): the API honours
//! its authentication, representation, error and rate-limit contract with no rule of its own
//! (web-api.md W1–W8, Errors, Status mapping, Pagination; security.md CLI tokens, Rate
//! limiting, Reverse proxy and client address; layered-architecture.md P1–P3, P5–P7, LA13,
//! LA33).

mod common;
mod harness;
#[path = "parity/routes.rs"]
#[allow(
    dead_code,
    reason = "the routes of the WEBSITE are read by its own tests"
)]
mod routes;

use std::time::Duration;

use axum::body::Body;
use axum::http::{Method, StatusCode};
use harness::{
    App, DEVICE, LOOPBACK, PendingBody, Req, SECRET, SlowServices, assert_no_operation, error, key,
    operations_called, token_caller,
};
use planner_business_contracts::dto::{PageInput, UserInput};
use planner_business_contracts::error::{BusinessError, Code, ErrorKind, FieldCode, FieldError};
use planner_business_contracts::services::registry::IServices;
use planner_web::http::p2_rate_limit::RateLimitConfig;

/// The `WWW-Authenticate` of every `/api/v1` 401 (security.md, CLI tokens; RFC 6750 §3.1).
const BEARER_CHALLENGE: &str = r#"Bearer error="invalid_token""#;

/// The default rate limits with the general bucket at 1 request per second, burst 1.
fn general_burst_one() -> RateLimitConfig {
    RateLimitConfig {
        ip_rps: std::num::NonZeroU32::MIN,
        ip_burst: std::num::NonZeroU32::MIN,
        ..RateLimitConfig::default()
    }
}

/// Request headers of a table row.
type Headers = &'static [(&'static str, &'static str)];

/// True when `id` is 32 lowercase hex characters (P7).
fn is_generated_id(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

// ---------------------------------------------------------------------------------------------
// Token authentication (P6, security.md CLI tokens)
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn missing_authorization_is_token_missing_without_a_service_call() {
    let app = App::bare();
    let response = app.send(Req::get("/api/v1/projects")).await;
    assert_eq!(response.status, StatusCode::UNAUTHORIZED);
    assert_eq!(response.header("www-authenticate"), Some(BEARER_CHALLENGE));
    let problem = response.problem();
    assert_eq!(problem["code"], "TOKEN_MISSING");
    assert!(
        problem.get("requirement").is_none(),
        "a presentation code carries no requirement: {problem}"
    );
    assert_eq!(app.services.authentication().calls(), Vec::<&str>::new());
    assert_no_operation(&app.services, "");
}

#[tokio::test]
async fn malformed_authorization_is_token_invalid_without_a_service_call() {
    for value in [
        "Basic dXNlcjpwYXNz",
        "Bearer",
        "Bearer a b",
        "Token plnr_x",
        "Bearer ===",
    ] {
        let app = App::bare();
        let response = app
            .send(
                Req::get("/api/v1/projects")
                    .header("authorization", value)
                    .header("x-device-id", DEVICE),
            )
            .await;
        assert_eq!(response.status, StatusCode::UNAUTHORIZED, "{value}");
        assert_eq!(response.header("www-authenticate"), Some(BEARER_CHALLENGE));
        let problem = response.problem();
        assert_eq!(problem["code"], "TOKEN_INVALID", "{value}");
        assert!(problem.get("requirement").is_none());
        assert_eq!(app.services.authentication().calls(), Vec::<&str>::new());
    }
    // Two Authorization headers.
    let app = App::bare();
    let response = app
        .send(
            Req::get("/api/v1/projects")
                .bearer()
                .header("authorization", "Bearer x"),
        )
        .await;
    assert_eq!(response.problem()["code"], "TOKEN_INVALID");
    assert_eq!(app.services.authentication().calls(), Vec::<&str>::new());
}

#[tokio::test]
async fn the_raw_credentials_reach_the_authentication_unit() {
    let app = App::scripted();
    let response = app.send(Req::get("/api/v1/projects").bearer()).await;
    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(
        app.services.authentication().authenticate_token.calls(),
        vec![(Some(SECRET.to_owned()), Some(DEVICE.to_owned()))]
    );
    // The Caller of the token reaches the operation unchanged.
    let calls = app.services.projects().list_projects.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, token_caller(7));

    // No X-Device-Id: passed as absent, the business layer decides (FR-AUTH-014).
    let app = App::scripted();
    app.send(Req::get("/api/v1/projects").header("authorization", &format!("bearer  {SECRET}")))
        .await;
    assert_eq!(
        app.services.authentication().authenticate_token.calls(),
        vec![(Some(SECRET.to_owned()), None)]
    );
}

#[tokio::test]
async fn token_refusals_of_the_unit_are_401_with_the_bearer_challenge() {
    for code in [
        Code::TokenInvalid,
        Code::TokenExpired,
        Code::TokenRevoked,
        Code::DeviceMismatch,
    ] {
        let app = App::bare();
        app.services
            .authentication()
            .authenticate_token
            .push_err(error(ErrorKind::Unauthenticated, code).with_requirement("FR-AUTH-011"));
        let response = app.send(Req::get("/api/v1/projects").bearer()).await;
        assert_eq!(response.status, StatusCode::UNAUTHORIZED, "{code}");
        assert_eq!(
            response.header("www-authenticate"),
            Some(BEARER_CHALLENGE),
            "{code}"
        );
        let problem = response.problem();
        assert_eq!(problem["code"], code.as_str());
        assert_eq!(problem["requirement"], "FR-AUTH-011");
        assert_no_operation(&app.services, "");
    }
}

#[tokio::test]
async fn a_non_401_refusal_of_the_unit_keeps_its_status_and_no_challenge() {
    let app = App::bare();
    app.services
        .authentication()
        .authenticate_token
        .push_err(error(ErrorKind::Unavailable, Code::PoolExhausted));
    let response = app.send(Req::get("/api/v1/projects").bearer()).await;
    assert_eq!(response.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(response.header("retry-after"), Some("1"));
    assert_eq!(response.header("www-authenticate"), None);
    assert_eq!(response.problem()["code"], "POOL_EXHAUSTED");
}

/// security.md CLI tokens: a token refusal is "401 with `WWW-Authenticate: Bearer
/// error=\"invalid_token\"`"; data-integrity-and-concurrency.md, Permission check in writes:
/// every write re-checks the token row under its lock, so an operation can itself refuse a
/// token that was revoked or expired after `authenticate_token` passed.
#[tokio::test]
async fn a_token_refusal_raised_by_an_operation_also_carries_the_bearer_challenge() {
    for code in [Code::TokenRevoked, Code::TokenExpired, Code::DeviceMismatch] {
        let app = App::scripted();
        app.services
            .access()
            .remove_member
            .push_err(error(ErrorKind::Unauthenticated, code));
        let response = app
            .send(Req::new(Method::DELETE, "/api/v1/projects/demo/members/3").bearer())
            .await;
        assert_eq!(response.status, StatusCode::UNAUTHORIZED, "{code}");
        assert_eq!(response.problem()["code"], code.as_str());
        assert_eq!(
            response.header("www-authenticate"),
            Some(BEARER_CHALLENGE),
            "RFC 9110 §15.5.2 and security.md: every 401 of /api/v1 carries the challenge"
        );
    }
}

/// security.md Rate limiting (#184 DECISION): a 401 raised by an operation is charged to the
/// failed-authentication bucket like a 401 of the token authentication, once.
#[tokio::test]
async fn a_token_refusal_raised_by_an_operation_charges_the_failed_authentication_bucket() {
    let two = std::num::NonZeroU32::new(2).expect("2");
    let config = RateLimitConfig {
        authfail_per_min: two,
        authfail_burst: two,
        ..RateLimitConfig::default()
    };
    let app = App::scripted_with_limits(&config);
    for code in [Code::TokenRevoked, Code::DeviceMismatch] {
        app.services
            .access()
            .remove_member
            .push_err(error(ErrorKind::Unauthenticated, code));
        let response = app
            .send(Req::new(Method::DELETE, "/api/v1/projects/demo/members/3").bearer())
            .await;
        assert_eq!(response.status, StatusCode::UNAUTHORIZED, "{code}");
    }
    // Two charges of a burst of two: the next request is refused before the lookup.
    let calls = app
        .services
        .authentication()
        .authenticate_token
        .call_count();
    let refused = app.send(Req::get("/api/v1/projects").bearer()).await;
    assert_eq!(refused.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(refused.problem()["code"], "RATE_LIMITED");
    assert_eq!(
        app.services
            .authentication()
            .authenticate_token
            .call_count(),
        calls,
        "refused before the token lookup"
    );
}

/// A non-401 refusal by an operation is not charged: the bucket stays full.
#[tokio::test]
async fn a_non_401_refusal_of_an_operation_is_not_charged() {
    let one = std::num::NonZeroU32::new(1).expect("1");
    let config = RateLimitConfig {
        authfail_per_min: one,
        authfail_burst: one,
        ..RateLimitConfig::default()
    };
    let app = App::scripted_with_limits(&config);
    app.services
        .access()
        .remove_member
        .push_err(error(ErrorKind::Forbidden, Code::Forbidden));
    let response = app
        .send(Req::new(Method::DELETE, "/api/v1/projects/demo/members/3").bearer())
        .await;
    assert_eq!(response.status, StatusCode::FORBIDDEN);
    assert_eq!(response.header("www-authenticate"), None);
    let response = app.send(Req::get("/api/v1/projects").bearer()).await;
    assert_eq!(response.status, StatusCode::OK);
}

#[tokio::test]
async fn cookies_are_ignored_by_the_api() {
    let app = App::bare();
    let response = app.send(Req::get("/api/v1/projects").session()).await;
    assert_eq!(response.status, StatusCode::UNAUTHORIZED);
    assert_eq!(response.problem()["code"], "TOKEN_MISSING");
    assert_eq!(app.services.authentication().calls(), Vec::<&str>::new());
}

// ---------------------------------------------------------------------------------------------
// P3 and P1: HTTPS, loopback, trusted proxies
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn https_is_required_unless_direct_loopback() {
    // (peer, headers, accepted)
    let cases: &[(&str, Headers, bool)] = &[
        // Direct loopback, IPv4 and IPv6: the P3 exception.
        (LOOPBACK, &[], true),
        ("::1", &[], true),
        // Loopback peer with X-Forwarded-For is a proxied request, not direct.
        (LOOPBACK, &[("x-forwarded-for", "198.51.100.1")], false),
        // Non-loopback peer over plain HTTP.
        ("203.0.113.5", &[], false),
        // Untrusted peer: X-Forwarded-Proto is ignored.
        ("203.0.113.5", &[("x-forwarded-proto", "https")], false),
        // Trusted proxy: the last X-Forwarded-Proto decides.
        ("10.0.0.2", &[("x-forwarded-proto", "https")], true),
        ("10.0.0.2", &[("x-forwarded-proto", "HTTPS")], true),
        ("10.0.0.2", &[("x-forwarded-proto", "http")], false),
        ("10.0.0.2", &[("x-forwarded-proto", "https, http")], false),
        ("10.0.0.2", &[("x-forwarded-proto", "http, https")], true),
        (
            "10.0.0.2",
            &[
                ("x-forwarded-proto", "https"),
                ("x-forwarded-proto", "http"),
            ],
            false,
        ),
        ("10.0.0.2", &[], false),
        (
            "10.0.0.2",
            &[
                ("x-forwarded-for", "198.51.100.1"),
                ("x-forwarded-proto", "https"),
            ],
            true,
        ),
    ];
    for (peer, headers, accepted) in cases {
        let app = App::scripted();
        let mut request = Req::get("/api/v1/projects").peer(peer).bearer();
        for (name, value) in *headers {
            request = request.header(name, value);
        }
        let response = app.send(request).await;
        let what = format!("{peer} {headers:?}");
        let token_calls = app
            .services
            .authentication()
            .authenticate_token
            .call_count();
        if *accepted {
            assert_eq!(response.status, StatusCode::OK, "{what}");
            assert_eq!(token_calls, 1, "{what}");
        } else {
            assert_eq!(response.status, StatusCode::FORBIDDEN, "{what}");
            let problem = response.problem();
            assert_eq!(problem["code"], "HTTPS_REQUIRED", "{what}");
            assert!(problem.get("requirement").is_none());
            assert_eq!(token_calls, 0, "refused before the token lookup: {what}");
            assert_no_operation(&app.services, "");
        }
    }
}

/// P1 through the general bucket (burst 1): the bucket key is the client IP that P1
/// resolves.
#[tokio::test]
async fn the_client_ip_is_resolved_from_trusted_proxies_only() {
    let app = App::scripted_with_limits(&general_burst_one());
    let via = |proxy: &str, forwarded: &str| {
        Req::get("/api/v1/projects")
            .peer(proxy)
            .bearer()
            .header("x-forwarded-for", forwarded)
            .header("x-forwarded-proto", "https")
    };
    let status = |response: &harness::Resp| response.status;

    // Client 198.51.100.1 behind the trusted proxy: one request, then 429.
    assert_eq!(
        status(&app.send(via("10.0.0.2", "198.51.100.1")).await),
        StatusCode::OK
    );
    let refused = app.send(via("10.0.0.3", "198.51.100.1")).await;
    assert_eq!(refused.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(refused.problem()["code"], "RATE_LIMITED");
    // Another client behind the same proxy has its own bucket.
    assert_eq!(
        status(&app.send(via("10.0.0.2", "198.51.100.2")).await),
        StatusCode::OK
    );
    // Multi-hop: walked right to left, trusted hops skipped; the client is 198.51.100.3.
    assert_eq!(
        status(
            &app.send(via("10.0.0.2", "6.6.6.6, 198.51.100.3, 10.0.0.7"))
                .await
        ),
        StatusCode::OK
    );
    assert_eq!(
        status(&app.send(via("10.0.0.4", "198.51.100.3")).await),
        StatusCode::TOO_MANY_REQUESTS,
        "same client 198.51.100.3"
    );
    // 6.6.6.6, left of the client, was not believed: it still has its burst.
    assert_eq!(
        status(&app.send(via("10.0.0.2", "6.6.6.6")).await),
        StatusCode::OK
    );
    // Every hop trusted: the client is the peer.
    assert_eq!(
        status(&app.send(via("10.0.0.5", "10.0.0.6")).await),
        StatusCode::OK
    );
    assert_eq!(
        status(&app.send(Req::get("/health").peer("10.0.0.5")).await),
        StatusCode::TOO_MANY_REQUESTS,
        "peer 10.0.0.5 was the client"
    );
    // A malformed entry stops the walk: the client is the peer.
    assert_eq!(
        status(&app.send(via("10.0.0.8", "198.51.100.9, garbage")).await),
        StatusCode::OK
    );
    assert_eq!(
        status(&app.send(Req::get("/health").peer("10.0.0.8")).await),
        StatusCode::TOO_MANY_REQUESTS,
        "peer 10.0.0.8 was the client"
    );
    assert_eq!(
        status(&app.send(via("10.0.0.2", "198.51.100.9")).await),
        StatusCode::OK,
        "198.51.100.9 was not charged"
    );

    // An untrusted peer: X-Forwarded-For is ignored, the peer is the client.
    let first = app.send(via("203.0.113.9", "198.51.100.20")).await;
    assert_eq!(
        first.problem()["code"],
        "HTTPS_REQUIRED",
        "charged, then refused by P3"
    );
    let second = app.send(via("203.0.113.9", "198.51.100.21")).await;
    assert_eq!(second.status, StatusCode::TOO_MANY_REQUESTS);
}

// ---------------------------------------------------------------------------------------------
// P2 rate limiting
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn the_general_bucket_refuses_with_429_and_retry_after() {
    let app = App::scripted_with_limits(&general_burst_one());
    assert_eq!(
        app.send(Req::get("/api/v1/projects").bearer()).await.status,
        StatusCode::OK
    );
    let refused = app.send(Req::get("/api/v1/projects").bearer()).await;
    assert_eq!(refused.status, StatusCode::TOO_MANY_REQUESTS);
    let seconds: u64 = refused
        .header("retry-after")
        .expect("Retry-After")
        .parse()
        .expect("whole seconds");
    assert!(seconds >= 1);
    let problem = refused.problem();
    assert_eq!(problem["code"], "RATE_LIMITED");
    assert!(problem.get("requirement").is_none());
    assert_eq!(
        app.services
            .authentication()
            .authenticate_token
            .call_count(),
        1,
        "the general bucket runs before authentication"
    );
}

#[tokio::test]
async fn the_token_bucket_is_keyed_by_token_id() {
    let config = RateLimitConfig {
        token_rps: std::num::NonZeroU32::MIN,
        token_burst: std::num::NonZeroU32::MIN,
        ..RateLimitConfig::default()
    };
    let app = App::scripted_with_limits(&config);
    let token = &app.services.authentication().authenticate_token;
    token.push_ok(token_caller(7));
    token.push_ok(token_caller(7));
    token.push_ok(token_caller(8));
    let first = app.send(Req::get("/api/v1/projects").bearer()).await;
    assert_eq!(first.status, StatusCode::OK);
    let second = app.send(Req::get("/api/v1/projects").bearer()).await;
    assert_eq!(second.status, StatusCode::TOO_MANY_REQUESTS);
    assert!(second.header("retry-after").is_some());
    assert_eq!(second.problem()["code"], "RATE_LIMITED");
    let other = app.send(Req::get("/api/v1/projects").bearer()).await;
    assert_eq!(other.status, StatusCode::OK, "token 8 has its own bucket");
    assert_eq!(
        app.services.projects().list_projects.call_count(),
        2,
        "the refused request reached no operation"
    );
}

#[tokio::test]
async fn the_failed_authentication_bucket_counts_401_responses() {
    let two = std::num::NonZeroU32::new(2).expect("2");
    let config = RateLimitConfig {
        authfail_per_min: two,
        authfail_burst: two,
        ..RateLimitConfig::default()
    };
    let app = App::scripted_with_limits(&config);
    // Two 401s: a missing header and a refusal by the unit.
    assert_eq!(
        app.send(Req::get("/api/v1/projects")).await.status,
        StatusCode::UNAUTHORIZED
    );
    app.services
        .authentication()
        .authenticate_token
        .push_err(error(ErrorKind::Unauthenticated, Code::TokenRevoked));
    assert_eq!(
        app.send(Req::get("/api/v1/projects").bearer()).await.status,
        StatusCode::UNAUTHORIZED
    );
    // The bucket is empty: even a valid token is refused before the lookup.
    let refused = app.send(Req::get("/api/v1/projects").bearer()).await;
    assert_eq!(refused.status, StatusCode::TOO_MANY_REQUESTS);
    assert!(refused.header("retry-after").is_some());
    assert_eq!(refused.problem()["code"], "RATE_LIMITED");
    assert_eq!(
        app.services
            .authentication()
            .authenticate_token
            .call_count(),
        1
    );
    // Another client IP is not affected.
    assert_eq!(
        app.send(Req::get("/api/v1/projects").peer("::1").bearer())
            .await
            .status,
        StatusCode::OK
    );
}

// ---------------------------------------------------------------------------------------------
// P7 request id
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn every_response_carries_a_request_id() {
    let app = App::scripted();
    let requests = [
        Req::get("/api/v1/projects").bearer(),
        Req::get("/api/v1/projects"),
        Req::get("/api/v1/no-such-resource").bearer(),
        Req::new(Method::PUT, "/api/v1/projects").bearer(),
        Req::get("/health"),
        Req::get("/"),
        Req::get("/no-such-page"),
    ];
    let mut seen = Vec::new();
    for request in requests {
        let response = app.send(request).await;
        let id = response
            .header("x-request-id")
            .unwrap_or_else(|| panic!("X-Request-Id on {}", response.status))
            .to_owned();
        assert!(is_generated_id(&id), "{id}");
        assert!(!seen.contains(&id), "a fresh id per request");
        seen.push(id);
    }
}

#[tokio::test]
async fn a_request_id_is_accepted_from_a_trusted_proxy_only() {
    let app = App::bare();
    let response = app
        .send(
            Req::get("/api/v1/projects")
                .peer("10.0.0.2")
                .header("x-forwarded-proto", "https")
                .header("x-request-id", "proxy-id-42"),
        )
        .await;
    assert_eq!(response.header("x-request-id"), Some("proxy-id-42"));
    assert_eq!(response.problem()["request_id"], "proxy-id-42");

    let response = app
        .send(
            Req::get("/api/v1/projects")
                .peer("203.0.113.7")
                .header("x-request-id", "spoofed"),
        )
        .await;
    let id = response.header("x-request-id").expect("X-Request-Id");
    assert!(
        is_generated_id(id),
        "an untrusted peer's id is ignored: {id}"
    );
    assert_eq!(response.problem()["request_id"], id);
}

// ---------------------------------------------------------------------------------------------
// P6 parsing, W3 pagination
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn unparsable_requests_are_invalid_request_without_an_operation_call() {
    let cases = [
        Req::new(Method::POST, "/api/v1/projects/demo/members")
            .bearer()
            .json(r#"{"user": 3, "role": "member", "admin": true}"#),
        Req::new(Method::POST, "/api/v1/projects/demo/members")
            .bearer()
            .json(r#"{"user": 3, "role": "#),
        // W17: the user is a JSON number (id) or string (email); any other type is P6's.
        Req::new(Method::POST, "/api/v1/projects/demo/members")
            .bearer()
            .json(r#"{"user": true}"#),
        Req::new(Method::POST, "/api/v1/projects/demo/members")
            .bearer()
            .body(Body::from(r#"{"user": 3}"#)),
        // A list with a filter passes an unknown name on, and the business layer refuses it.
        Req::get("/api/v1/projects/demo/workitems/10/comments?colour=red").bearer(),
        // No list takes a cursor, and a page parameter comes once (web-api.md Pagination).
        Req::get("/api/v1/projects/demo/workitems/10/comments?after=1").bearer(),
        Req::get("/api/v1/projects/demo/sprints?offset=1&offset=1").bearer(),
        Req::get("/api/v1/projects/demo/tags?limit=1&limit=2").bearer(),
        Req::get("/api/v1/projects/demo/workitems/abc").bearer(),
        // W17: digits only are an id, which must fit an unsigned 32-bit integer.
        Req::new(Method::DELETE, "/api/v1/projects/demo/members/4294967296").bearer(),
        Req::new(Method::PATCH, "/api/v1/projects/demo/members/99999999999")
            .bearer()
            .json(r#"{"role": "member"}"#),
        // Neither a number nor a text; one of those is the business layer's to judge (FR-PLT-036).
        Req::new(Method::POST, "/api/v1/projects/demo/boards/1/moves")
            .bearer()
            .json(r#"{"wiid": 10, "from": 1, "to": 2, "anchor": true, "place": "before"}"#),
    ];
    for request in cases {
        let app = App::scripted();
        let response = app.send(request).await;
        assert_eq!(
            response.status,
            StatusCode::BAD_REQUEST,
            "{}",
            response.text()
        );
        let problem = response.problem();
        assert_eq!(problem["code"], "INVALID_REQUEST", "{problem}");
        assert!(problem.get("requirement").is_none(), "{problem}");
        assert!(problem.get("errors").is_none(), "{problem}");
        assert_no_operation(&app.services, &format!("{problem}"));
    }
}

#[tokio::test]
async fn a_card_move_passes_its_position_on() {
    // FR-KBN-026: `anchor` and `place` reach the service as sent; the unit validates them.
    for (body, anchor, place) in [
        (
            r#"{"wiid": 10, "from": 1, "to": 2, "anchor": 11, "place": "before"}"#,
            Some("11"),
            Some("before"),
        ),
        (
            r#"{"wiid": 10, "from": 1, "to": 2, "place": "aside"}"#,
            None,
            Some("aside"),
        ),
        (r#"{"wiid": 10, "from": 1, "to": 2}"#, None, None),
    ] {
        let app = App::scripted();
        let response = app
            .send(
                Req::new(Method::POST, "/api/v1/projects/demo/boards/1/moves")
                    .bearer()
                    .json(body),
            )
            .await;
        assert_eq!(response.status, StatusCode::OK, "{}", response.text());
        let calls = app.services.boards().move_card.calls();
        let input = &calls[0].3;
        assert_eq!(
            (input.anchor.as_deref(), input.place.as_deref()),
            (anchor, place),
            "{body}"
        );
    }
}

/// FR-PLT-024, LA10: the page parameters reach the business layer as given, an empty one
/// included; its refusal names each with its value.
#[tokio::test]
async fn fr_plt_024_the_page_parameters_are_business_validation() {
    let app = App::scripted();
    app.services
        .projects()
        .list_projects
        .push_err(BusinessError::validation(
            "One or more fields are invalid.",
            vec![
                FieldError::new("limit", FieldCode::OutOfRange, "FR-PLT-024").with_value("1001"),
                FieldError::new("offset", FieldCode::Malformed, "FR-PLT-024").with_value(""),
            ],
        ));
    let response = app
        .send(Req::get("/api/v1/projects?limit=1001&order=sideways&offset=").bearer())
        .await;
    assert_eq!(response.status, StatusCode::BAD_REQUEST);
    let problem = response.problem();
    assert_eq!(problem["code"], "VALIDATION_FAILED");
    assert_eq!(
        problem["errors"],
        serde_json::json!([
            {"field": "limit", "code": "OUT_OF_RANGE", "requirement": "FR-PLT-024", "value": "1001"},
            {"field": "offset", "code": "MALFORMED", "requirement": "FR-PLT-024", "value": ""},
        ])
    );
    let calls = app.services.projects().list_projects.calls();
    assert_eq!(
        calls[0].1,
        planner_business_contracts::dto::PlanningListInput {
            page: PageInput {
                limit: Some("1001".to_owned()),
                page: None,
                offset: Some(String::new()),
                order: Some("sideways".to_owned()),
            },
            ..Default::default()
        }
    );
}

/// FR-PLT-025 (testing.md Pagination tests, WEB API): every list route passes `limit` and
/// `offset` and answers exactly `items`, `total`, `limit` and `offset`, never a cursor.
#[tokio::test]
async fn fr_plt_025_every_list_answers_items_total_limit_and_offset() {
    for path in [
        "/api/v1/projects",
        "/api/v1/projects/demo/members",
        "/api/v1/projects/demo/workitems",
        "/api/v1/projects/demo/workitems/10/comments",
        "/api/v1/projects/demo/tags",
        "/api/v1/projects/demo/sprints",
        "/api/v1/projects/demo/releases",
        "/api/v1/projects/demo/boards",
        "/api/v1/projects/demo/boards/1/columns/1/cards",
        "/api/v1/projects/demo/audit",
    ] {
        let app = App::scripted();
        let what = format!("{path}?limit=20&offset=100");
        let response = app.send(Req::get(&what).bearer()).await;
        assert_eq!(
            response.status,
            StatusCode::OK,
            "{what}: {}",
            response.text()
        );
        let body = response.json();
        let members: Vec<&String> = body.as_object().expect("an object").keys().collect();
        assert_eq!(members.len(), 4, "{what}: {members:?}");
        for member in ["items", "total", "limit", "offset"] {
            assert!(body.get(member).is_some(), "{what}: {member}");
        }
        let s = &app.services;
        let page = |input: &PageInput| (input.limit.clone(), input.offset.clone());
        let given = match path.rsplit('/').next().expect("a segment") {
            "projects" => page(&s.projects().list_projects.calls()[0].1.page),
            "members" => page(&s.access().list_members.calls()[0].2.page),
            "workitems" => page(&s.work_items().list_work_items.calls()[0].2.page),
            "comments" => page(&s.comments().list_comments.calls()[0].3),
            "tags" => page(&s.tags().list_tags.calls()[0].2.page),
            "sprints" => page(&s.sprints().list_sprints.calls()[0].2.page),
            "releases" => page(&s.releases().list_releases.calls()[0].2.page),
            "boards" => page(&s.boards().list_boards.calls()[0].2.page),
            "audit" => page(&s.audit().project_audit.calls()[0].2.page),
            _ => {
                let input = &s.boards().column_cards.calls()[0].4;
                (input.limit.clone(), input.offset.clone())
            }
        };
        assert_eq!(
            given,
            (Some("20".to_owned()), Some("100".to_owned())),
            "{what}"
        );
    }
    // The values applied come from the business layer; an offset beyond the end is no refusal.
    let app = App::scripted();
    app.services.projects().list_projects.push_ok(
        planner_business_contracts::dto::ProjectListView {
            page: planner_business_contracts::dto::ResultPage {
                items: Vec::new(),
                total: 120,
                limit: 1_000,
                offset: u64::MAX,
                order: None,
            },
            search: None,
            empty: None,
        },
    );
    let body = app
        .send(Req::get("/api/v1/projects?limit=1000&offset=99999999999999999999").bearer())
        .await
        .json();
    assert_eq!(
        body,
        serde_json::json!({"items": [], "total": 120, "limit": 1000, "offset": u64::MAX})
    );
    // The switcher is a WEBSITE operation: no API request asks for it (FR-PRJ-023).
    assert_eq!(app.services.projects().project_switcher.call_count(), 0);
}

/// The address of `list`: of the project `demo`, or that of the projects.
fn list_address(list: &str) -> String {
    match list {
        "projects" => "/api/v1/projects".to_owned(),
        list => format!("/api/v1/projects/demo/{list}"),
    }
}

/// FR-AUD-023: the order that a request does not give reaches the business layer as not given; the
/// WEB API sets none of its own.
#[tokio::test]
async fn fr_aud_023_an_absent_order_is_passed_on_as_absent() {
    let app = App::scripted();
    let response = app
        .send(Req::get("/api/v1/projects/demo/audit").bearer())
        .await;
    assert_eq!(response.status, StatusCode::OK);
    let (_, _, input) = app.services.audit().project_audit.calls()[0].clone();
    assert_eq!(
        input,
        planner_business_contracts::dto::PlanningListInput::default()
    );
}

/// FR-SPR-038, FR-SPR-039, FR-REL-031, FR-TAG-022, FR-ACC-028, FR-AUD-024, FR-KBN-085, FR-PRJ-032
/// (LA10): every parameter of the lists of
/// Sprints, Releases, tags, members, boards, audit entries and projects but those of the page is the filter, which reaches the business layer as given, in the order
/// of the request: a repeated one, an empty one and one of another name included.
#[tokio::test]
async fn fr_spr_038_the_filter_of_the_planning_lists_is_passed_on_as_given() {
    let cases: [(&str, &[(&str, &str)]); 13] = [
        ("", &[]),
        ("state=closed", &[("state", "closed")]),
        (
            "search=%20%237%20&state=Planned",
            &[("search", " #7 "), ("state", "Planned")],
        ),
        ("state=&search=", &[("state", ""), ("search", "")]),
        (
            "state=active&state=closed&search=a&search=b",
            &[
                ("state", "active"),
                ("state", "closed"),
                ("search", "a"),
                ("search", "b"),
            ],
        ),
        (
            "state=active&state=active",
            &[("state", "active"), ("state", "active")],
        ),
        ("not%5Bstate%5D=closed", &[("not[state]", "closed")]),
        ("not%5Bsearch%5D=pay", &[("not[search]", "pay")]),
        ("name=pay&after=1", &[("name", "pay"), ("after", "1")]),
        (
            "type=Scoped&search=prio%3A%3A1",
            &[("type", "Scoped"), ("search", "prio::1")],
        ),
        (
            "search=JOS%C3%89&role=owner&role=viewer",
            &[("search", "JOSÉ"), ("role", "owner"), ("role", "viewer")],
        ),
        (
            "not%5Btype%5D=simple&not%5Brole%5D=",
            &[("not[type]", "simple"), ("not[role]", "")],
        ),
        (
            "to=2026-12-29&action=Create&from=2026-12-30&from=",
            &[
                ("to", "2026-12-29"),
                ("action", "Create"),
                ("from", "2026-12-30"),
                ("from", ""),
            ],
        ),
    ];
    for list in [
        "sprints", "releases", "tags", "members", "boards", "audit", "projects",
    ] {
        for (query, given) in cases {
            let app = App::scripted();
            let address = format!("{}?limit=20&{query}&order=desc", list_address(list));
            let response = app.send(Req::get(&address).bearer()).await;
            assert_eq!(
                response.status,
                StatusCode::OK,
                "{address}: {}",
                response.text()
            );
            let s = &app.services;
            let input = match list {
                "sprints" => s.sprints().list_sprints.calls()[0].2.clone(),
                "releases" => s.releases().list_releases.calls()[0].2.clone(),
                "tags" => s.tags().list_tags.calls()[0].2.clone(),
                "boards" => s.boards().list_boards.calls()[0].2.clone(),
                "audit" => s.audit().project_audit.calls()[0].2.clone(),
                "projects" => s.projects().list_projects.calls()[0].1.clone(),
                _ => s.access().list_members.calls()[0].2.clone(),
            };
            let pairs: Vec<(&str, &str)> = input
                .filter
                .pairs
                .iter()
                .map(|(key, value)| (key.as_str(), value.as_str()))
                .collect();
            assert_eq!(pairs, given, "{address}");
            assert_eq!(
                input.page,
                PageInput {
                    limit: Some("20".to_owned()),
                    offset: None,
                    page: None,
                    order: Some("desc".to_owned()),
                },
                "{address}"
            );
        }
    }
}

/// FR-SPR-039, FR-REL-031, FR-TAG-022, FR-ACC-028, FR-AUD-024, FR-KBN-085, FR-PRJ-032: a refused filter
/// comes back as the business layer gives it, the field, the
/// value and the detail included.
#[tokio::test]
async fn fr_spr_039_a_refused_filter_is_answered_as_business_gives_it() {
    for (list, field, value, requirement) in [
        ("sprints", "state", "Closed", "FR-SPR-039"),
        ("releases", "state", "Closed", "FR-REL-031"),
        ("tags", "type", "Scoped", "FR-TAG-022"),
        ("members", "role", "Owner", "FR-ACC-028"),
        ("audit", "from", "2026-02-30", "FR-AUD-024"),
        ("boards", "tag", "bug", "FR-KBN-085"),
        ("projects", "state", "active", "FR-PRJ-032"),
    ] {
        let app = App::scripted();
        let refusal = BusinessError::validation(
            "The value is not one of the list.",
            vec![FieldError::new(field, FieldCode::Malformed, requirement).with_value(value)],
        );
        let s = &app.services;
        match list {
            "sprints" => s.sprints().list_sprints.push_err(refusal),
            "releases" => s.releases().list_releases.push_err(refusal),
            "tags" => s.tags().list_tags.push_err(refusal),
            "boards" => s.boards().list_boards.push_err(refusal),
            "audit" => s.audit().project_audit.push_err(refusal),
            "projects" => s.projects().list_projects.push_err(refusal),
            _ => s.access().list_members.push_err(refusal),
        }
        let response = app
            .send(Req::get(&format!("{}?{field}={value}", list_address(list))).bearer())
            .await;
        assert_eq!(response.status, StatusCode::BAD_REQUEST, "{list}");
        let problem = response.problem();
        assert_eq!(problem["code"], "VALIDATION_FAILED", "{problem}");
        assert_eq!(problem["detail"], "The value is not one of the list.");
        assert_eq!(
            problem["errors"],
            serde_json::json!([{
                "field": field,
                "code": "MALFORMED",
                "requirement": requirement,
                "value": value
            }])
        );
    }
}

#[tokio::test]
async fn colours_are_upper_case_on_output() {
    let app = App::scripted();
    let response = app
        .send(Req::get("/api/v1/projects/demo/tags/1").bearer())
        .await;
    assert_eq!(response.status, StatusCode::OK);
    let tag = response.json();
    let colour = tag["color"].as_str().expect("a colour");
    assert_eq!(colour, colour.to_ascii_uppercase(), "W4: {tag}");
    assert!(colour.starts_with('#') && colour.len() == 7, "{tag}");
}

// ---------------------------------------------------------------------------------------------
// W8 success statuses
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn a_creating_post_is_201_with_location() {
    let app = App::scripted();
    let response = app
        .send(
            Req::new(Method::POST, "/api/v1/projects/demo/members")
                .bearer()
                .json(r#"{"user": 3, "role": "member"}"#),
        )
        .await;
    assert_eq!(response.status, StatusCode::CREATED);
    assert_eq!(
        response.header("location"),
        Some("/api/v1/projects/demo/members/3")
    );
    assert_eq!(response.json()["user"]["id"], 3);

    let response = app
        .send(
            Req::new(Method::POST, "/api/v1/projects/demo/workitems/10/comments")
                .bearer()
                .json(r#"{"kind": "decision", "text": "Use OIDC."}"#),
        )
        .await;
    assert_eq!(response.status, StatusCode::CREATED, "{}", response.text());
    assert_eq!(
        response.header("location"),
        Some("/api/v1/projects/demo/comments/1")
    );
}

#[tokio::test]
async fn operations_without_output_are_204_without_body() {
    let cases = [
        Req::new(Method::DELETE, "/api/v1/projects/demo/members/3"),
        Req::new(Method::DELETE, "/api/v1/projects/demo/workitems/10"),
        Req::new(Method::PUT, "/api/v1/projects/demo/workitems/12/blocks/10"),
        Req::new(
            Method::DELETE,
            "/api/v1/projects/demo/workitems/12/blocks/10",
        ),
        Req::new(
            Method::PUT,
            "/api/v1/projects/demo/boards/1/columns/1/order",
        )
        .json(r#"{"wiids": [11, 10]}"#),
        Req::new(Method::DELETE, "/api/v1/projects/demo/tags/1"),
    ];
    for request in cases {
        let app = App::scripted();
        let response = app.send(request.bearer()).await;
        assert_eq!(
            response.status,
            StatusCode::NO_CONTENT,
            "{}",
            response.text()
        );
        assert!(response.body.is_empty());
    }
}

// ---------------------------------------------------------------------------------------------
// Status mapping (web-api.md; LA33)
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn business_errors_take_the_status_of_their_code_else_their_kind() {
    // (kind, code, status, Retry-After)
    let rows: &[(ErrorKind, Code, u16, Option<&str>)] = &[
        (ErrorKind::Validation, Code::ValidationFailed, 400, None),
        // Code first: a code of the table wins over a different kind (LA33).
        (ErrorKind::Conflict, Code::ImageTooLarge, 400, None),
        (ErrorKind::Validation, Code::AuthLoginInvalid, 400, None),
        (ErrorKind::Internal, Code::TokenExpired, 401, None),
        (ErrorKind::Forbidden, Code::Forbidden, 403, None),
        (ErrorKind::Forbidden, Code::IdnDeactivated, 403, None),
        (ErrorKind::NotFound, Code::NotFound, 404, None),
        (ErrorKind::Conflict, Code::ClsOpenChildren, 409, None),
        (ErrorKind::Conflict, Code::Duplicate, 409, None),
        (ErrorKind::Conflict, Code::InUse, 409, None),
        (ErrorKind::Conflict, Code::SprHasItems, 409, None),
        (ErrorKind::Conflict, Code::ReferenceNotFound, 422, None),
        (ErrorKind::NotFound, Code::ReferenceNotFound, 422, None),
        (ErrorKind::Unavailable, Code::AuthIdpUnavailable, 503, None),
        (ErrorKind::Unavailable, Code::RetryExhausted, 503, Some("1")),
        (ErrorKind::Unavailable, Code::PoolExhausted, 503, Some("1")),
        (ErrorKind::Internal, Code::IdSpaceExhausted, 500, None),
        (ErrorKind::Internal, Code::Internal, 500, None),
        // Not in the table: the kind decides.
        (ErrorKind::Forbidden, Code::CsrfRejected, 403, None),
    ];
    for &(kind, code, status, retry_after) in rows {
        let app = App::scripted();
        app.services
            .projects()
            .get_settings
            .push_err(error(kind, code).with_requirement("FR-PRJ-010"));
        let response = app.send(Req::get("/api/v1/projects/demo").bearer()).await;
        assert_eq!(response.status.as_u16(), status, "{code} ({kind:?})");
        assert_eq!(response.header("retry-after"), retry_after, "{code}");
        let problem = response.problem();
        assert_eq!(problem["code"], code.as_str());
        assert_eq!(problem["detail"], "The operation was refused.");
        assert_eq!(problem["requirement"], "FR-PRJ-010", "{problem}");
        assert!(problem.get("errors").is_none(), "{problem}");
    }
}

#[tokio::test]
async fn a_business_error_without_requirement_omits_the_member() {
    let app = App::scripted();
    app.services
        .projects()
        .get_settings
        .push_err(error(ErrorKind::NotFound, Code::NotFound));
    let response = app.send(Req::get("/api/v1/projects/demo").bearer()).await;
    assert_eq!(response.status, StatusCode::NOT_FOUND);
    let problem = response.problem();
    assert!(problem.get("requirement").is_none(), "{problem}");
}

// ---------------------------------------------------------------------------------------------
// Route table (web-api.md Resource map, W5)
// ---------------------------------------------------------------------------------------------

/// The 54 method–path pairs of the resource map, with a body for each write.
const RESOURCE_MAP: &[(&str, &str)] = &[
    ("GET", "/projects"),
    ("GET", "/projects/demo"),
    ("PATCH", "/projects/demo"),
    ("GET", "/projects/demo/members"),
    ("POST", "/projects/demo/members"),
    ("PATCH", "/projects/demo/members/3"),
    ("DELETE", "/projects/demo/members/3"),
    ("GET", "/projects/demo/user-search?q=ri"),
    ("GET", "/projects/demo/workitems"),
    ("POST", "/projects/demo/workitems"),
    ("GET", "/projects/demo/workitems/10"),
    ("PATCH", "/projects/demo/workitems/10"),
    ("DELETE", "/projects/demo/workitems/10"),
    ("POST", "/projects/demo/workitems/10/close"),
    ("POST", "/projects/demo/workitems/10/reopen"),
    ("PUT", "/projects/demo/workitems/10/tags/1"),
    ("DELETE", "/projects/demo/workitems/10/tags/1"),
    ("PUT", "/projects/demo/workitems/12/blocks/10"),
    ("DELETE", "/projects/demo/workitems/12/blocks/10"),
    ("GET", "/projects/demo/workitems/10/comments"),
    ("POST", "/projects/demo/workitems/10/comments"),
    ("GET", "/projects/demo/comments/1"),
    ("PATCH", "/projects/demo/comments/1"),
    ("DELETE", "/projects/demo/comments/1"),
    ("GET", "/projects/demo/tags"),
    ("POST", "/projects/demo/tags"),
    ("GET", "/projects/demo/tags/1"),
    ("PATCH", "/projects/demo/tags/1"),
    ("DELETE", "/projects/demo/tags/1"),
    ("GET", "/projects/demo/sprints"),
    ("POST", "/projects/demo/sprints"),
    ("GET", "/projects/demo/sprints/3"),
    ("PATCH", "/projects/demo/sprints/3"),
    ("DELETE", "/projects/demo/sprints/3"),
    ("POST", "/projects/demo/sprints/3/activate"),
    ("POST", "/projects/demo/sprints/3/close"),
    ("GET", "/projects/demo/releases"),
    ("POST", "/projects/demo/releases"),
    ("GET", "/projects/demo/releases/1"),
    ("PATCH", "/projects/demo/releases/1"),
    ("DELETE", "/projects/demo/releases/1"),
    ("POST", "/projects/demo/releases/1/release"),
    ("GET", "/projects/demo/boards"),
    ("POST", "/projects/demo/boards"),
    ("GET", "/projects/demo/boards/1"),
    ("PATCH", "/projects/demo/boards/1"),
    ("DELETE", "/projects/demo/boards/1"),
    ("GET", "/projects/demo/boards/1/columns/1/cards"),
    ("POST", "/projects/demo/boards/1/moves"),
    ("PUT", "/projects/demo/boards/1/columns/1/order"),
    ("PATCH", "/projects/demo/boards/1/columns/2"),
    ("POST", "/projects/demo/boards/1/columns"),
    ("DELETE", "/projects/demo/boards/1/columns/2"),
    ("PUT", "/projects/demo/boards/1/columns/2/place"),
    ("GET", "/projects/demo/gantt"),
    ("GET", "/projects/demo/audit"),
    ("GET", "/users/3"),
    ("GET", "/users/3/photo"),
];

#[tokio::test]
async fn every_resource_map_pair_is_routed() {
    assert_eq!(RESOURCE_MAP.len(), 58);
    for &(method, path) in RESOURCE_MAP {
        let app = App::scripted();
        let method: Method = method.parse().expect("method");
        let mut request = Req::new(method.clone(), &format!("/api/v1{path}")).bearer();
        if matches!(method, Method::POST | Method::PATCH | Method::PUT) {
            request = request.json("{}");
        }
        let response = app.send(request).await;
        assert!(
            response.status != StatusCode::NOT_FOUND
                && response.status != StatusCode::METHOD_NOT_ALLOWED,
            "{method} {path}: {} {}",
            response.status,
            response.text()
        );
        // Every routed request reached an operation, or was refused by P6 parsing.
        assert!(
            !operations_called(&app.services).is_empty()
                || response.status == StatusCode::BAD_REQUEST,
            "{method} {path}: {}",
            response.status
        );
    }
}

#[tokio::test]
async fn website_only_operations_are_not_api_resources() {
    // W5, FR-AUTH-024: a token caller cannot reach any of these operations.
    let excluded = [
        ("GET", "/tokens"),
        ("POST", "/tokens"),
        ("GET", "/tokens/new"),
        ("POST", "/tokens/7/revoke"),
        ("GET", "/profile"),
        ("PATCH", "/profile"),
        ("PUT", "/profile/photo"),
        ("POST", "/projects"),
        ("DELETE", "/projects/demo"),
        ("GET", "/admin/projects"),
        ("GET", "/admin/projects/demo"),
        ("GET", "/admin/new-project"),
        ("POST", "/admin/projects"),
        ("GET", "/admin/users"),
        ("PATCH", "/admin/users/3"),
        ("POST", "/admin/users/3/deactivate"),
        ("PUT", "/admin/users/3/admin"),
        ("GET", "/admin/user-search?q=ri"),
        ("GET", "/admin/audit"),
        ("PATCH", "/users/3"),
        ("PUT", "/users/3/photo"),
        ("DELETE", "/users/3/photo"),
        ("GET", "/auth/login"),
        ("POST", "/auth/logout"),
        ("GET", "/audit"),
        ("GET", "/user-search?q=ri"),
        ("GET", "/projects/demo/edit"),
    ];
    for (method, path) in excluded {
        let app = App::scripted();
        let method: Method = method.parse().expect("method");
        let mut request = Req::new(method.clone(), &format!("/api/v1{path}")).bearer();
        if matches!(method, Method::POST | Method::PATCH | Method::PUT) {
            request = request.json("{}");
        }
        let response = app.send(request).await;
        assert!(
            response.status == StatusCode::NOT_FOUND
                || response.status == StatusCode::METHOD_NOT_ALLOWED,
            "{method} {path}: {}",
            response.status
        );
        assert_no_operation(&app.services, &format!("{method} {path}"));
    }
}

// ---------------------------------------------------------------------------------------------
// P5 request limits
// ---------------------------------------------------------------------------------------------

/// A JSON body `{"role":"aaa…"}` of exactly `total` bytes.
fn json_of_len(total: usize) -> String {
    let frame = r#"{"role":""}"#.len();
    format!(r#"{{"role":"{}"}}"#, "a".repeat(total - frame))
}

#[tokio::test]
async fn a_body_over_one_mebibyte_is_413() {
    let app = App::scripted();
    let response = app
        .send(
            Req::new(Method::POST, "/api/v1/projects/demo/members")
                .bearer()
                .json(json_of_len(1_048_577)),
        )
        .await;
    assert_eq!(response.status, StatusCode::PAYLOAD_TOO_LARGE);
    let problem = response.problem();
    assert_eq!(problem["code"], "PAYLOAD_TOO_LARGE");
    assert!(problem.get("requirement").is_none());
    assert_no_operation(&app.services, "");

    // Exactly the limit is read and reaches the operation.
    let app = App::scripted();
    let response = app
        .send(
            Req::new(Method::POST, "/api/v1/projects/demo/members")
                .bearer()
                .json(json_of_len(1_048_576)),
        )
        .await;
    assert_eq!(response.status, StatusCode::CREATED);
    assert_eq!(app.services.access().add_member.call_count(), 1);
}

#[tokio::test(start_paused = true)]
async fn an_incomplete_body_at_30_seconds_is_408() {
    let app = App::scripted();
    let started = tokio::time::Instant::now();
    let response = app
        .send(
            Req::new(Method::POST, "/api/v1/projects/demo/members")
                .bearer()
                .header("content-type", "application/json")
                .body(Body::new(PendingBody)),
        )
        .await;
    assert_eq!(started.elapsed(), Duration::from_secs(30));
    assert_eq!(response.status, StatusCode::REQUEST_TIMEOUT);
    assert_eq!(response.header("retry-after"), None);
    let problem = response.problem();
    assert_eq!(problem["code"], "REQUEST_TIMEOUT");
    assert!(problem.get("requirement").is_none());
    assert_no_operation(&app.services, "");
}

#[tokio::test(start_paused = true)]
async fn a_response_not_ready_at_30_seconds_is_503_without_retry_after() {
    let app = App::build(
        SlowServices::new(Duration::from_secs(31)),
        &RateLimitConfig::default(),
        key(1),
        None,
    );
    let started = tokio::time::Instant::now();
    let response = app.send(Req::get("/api/v1/projects").bearer()).await;
    assert_eq!(started.elapsed(), Duration::from_secs(30));
    assert_eq!(response.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(response.header("retry-after"), None);
    let problem = response.problem();
    assert_eq!(problem["code"], "PROCESSING_TIMEOUT");
    assert!(problem.get("requirement").is_none());

    // Ready within the timer: answered normally.
    let app = App::build(
        SlowServices::new(Duration::from_secs(29)),
        &RateLimitConfig::default(),
        key(1),
        None,
    );
    let response = app.send(Req::get("/api/v1/projects").bearer()).await;
    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(app.services.inner.projects().list_projects.call_count(), 1);
}

/// architecture.md Field-bound refusals: the WEBSITE renders a field-bound business refusal as
/// one field entry, and `/api/v1` is unchanged: the problem keeps its `detail` and carries no
/// `errors`.
#[tokio::test]
async fn a_field_bound_code_is_unchanged_in_the_api() {
    let app = App::scripted();
    app.services.access().add_member.push_err(
        error(ErrorKind::Conflict, Code::AccAlreadyMember)
            .with_requirement("FR-ACC-025")
            .with_extension(
                planner_business_contracts::error::ErrorExtension::CurrentRole(
                    planner_domain::enums::Role::Viewer,
                ),
            ),
    );
    let response = app
        .send(
            Req::new(Method::POST, "/api/v1/projects/demo/members")
                .bearer()
                .json(r#"{"user": 3, "role": "member"}"#),
        )
        .await;
    assert_eq!(response.status, StatusCode::CONFLICT);
    let problem = response.problem();
    assert_eq!(problem["code"], "ACC_ALREADY_MEMBER");
    assert_eq!(problem["requirement"], "FR-ACC-025");
    assert_eq!(problem["current_role"], "viewer", "FR-ACC-025");
    assert_eq!(problem["detail"], "The operation was refused.");
    assert!(
        problem
            .get("errors")
            .is_none_or(|e| e.as_array().is_some_and(Vec::is_empty)),
        "{problem}"
    );
}

// ---------------------------------------------------------------------------------------------
// CLI login: token endpoint and own user (web-api.md W9, CLI login endpoints)
// ---------------------------------------------------------------------------------------------

fn issued() -> planner_business_contracts::dto::IssuedToken {
    planner_business_contracts::dto::IssuedToken {
        access_token: SECRET.to_owned(),
        refresh_token: Some(format!("plnr_rt_{}", "r".repeat(43))),
        kind: planner_domain::enums::TokenKind::Login,
        access_expiresdt: common::datetime(2026, 12, 4, 18, 0, 0),
        expiresdt: common::datetime(2027, 1, 3, 10, 0, 0),
        expires_in: 28_800,
        deviceid: planner_domain::values::CliDeviceId::new(DEVICE).expect("device"),
    }
}

const EXCHANGE: &str = "grant_type=authorization_code&client_id=planner\
    &code=plnr_ac_cccccccccccccccccccccccccccccccccccccccccccc&code_verifier=\
    dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk&redirect_uri=http%3A%2F%2F127.0.0.1%3A53682%2Fcallback\
    &token_kind=login";

#[tokio::test]
async fn w9_token_endpoint_success_is_the_rfc_6749_body_with_no_store() {
    let app = App::bare();
    app.services
        .authentication()
        .exchange_code
        .push_ok(issued());
    let response = app
        .send(
            Req::new(Method::POST, "/api/v1/oauth/token")
                .header("x-device-id", DEVICE)
                .form(EXCHANGE),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK, "{}", response.text());
    assert_eq!(response.header("cache-control"), Some("no-store"));
    assert_eq!(response.header("pragma"), Some("no-cache"));
    let body = response.json();
    assert_eq!(body["access_token"], SECRET);
    assert_eq!(body["token_type"], "Bearer");
    assert_eq!(body["expires_in"], 28_800);
    assert_eq!(body["token_kind"], "login");
    assert_eq!(body["access_expiresdt"], "2026-12-04T18:00:00Z");
    assert_eq!(body["device_id"], DEVICE);
    let calls = app.services.authentication().exchange_code.calls();
    assert_eq!(calls[0].0.device_id.as_deref(), Some(DEVICE));
    assert_eq!(calls[0].0.token_kind.as_deref(), Some("login"));
    assert_eq!(
        calls[0].0.redirect_uri.as_deref(),
        Some("http://127.0.0.1:53682/callback")
    );
}

#[tokio::test]
async fn w9_token_endpoint_refusals_are_rfc_6749_errors() {
    // `invalid_grant`, with the planner members.
    let app = App::bare();
    app.services.authentication().refresh.push_err(
        BusinessError::new(ErrorKind::Validation, Code::RefreshReused, "reused")
            .with_requirement("FR-AUTH-053"),
    );
    let response = app
        .send(Req::new(Method::POST, "/api/v1/oauth/token").form(format!(
            "grant_type=refresh_token&client_id=planner&refresh_token=plnr_rt_{}",
            "r".repeat(43)
        )))
        .await;
    assert_eq!(response.status, StatusCode::BAD_REQUEST);
    let body = response.json();
    assert_eq!(body["error"], "invalid_grant");
    assert_eq!(body["code"], "REFRESH_REUSED");
    assert_eq!(body["requirement"], "FR-AUTH-053");
    assert!(body["request_id"].as_str().is_some_and(|id| !id.is_empty()));
    // A validation refusal is `invalid_request`.
    let app = App::bare();
    app.services
        .authentication()
        .exchange_code
        .push_err(BusinessError::validation(
            "bad",
            vec![FieldError::new("code", FieldCode::Malformed, "SE4")],
        ));
    let response = app
        .send(Req::new(Method::POST, "/api/v1/oauth/token").form(EXCHANGE))
        .await;
    let body = response.json();
    assert_eq!(
        (body["error"].as_str(), body["code"].as_str()),
        (Some("invalid_request"), Some("INVALID_REQUEST"))
    );
    // P6 refusals call no service: a repeated member, no or an unknown grant type.
    for (form, error) in [
        (
            "grant_type=refresh_token&grant_type=refresh_token",
            "invalid_request",
        ),
        ("client_id=planner", "invalid_request"),
        ("grant_type=password", "unsupported_grant_type"),
    ] {
        let app = App::bare();
        let response = app
            .send(Req::new(Method::POST, "/api/v1/oauth/token").form(form))
            .await;
        assert_eq!(response.status, StatusCode::BAD_REQUEST, "{form}");
        assert_eq!(response.json()["error"], error, "{form}");
        assert_eq!(response.json()["code"], "INVALID_REQUEST", "{form}");
        assert_eq!(app.services.authentication().calls(), Vec::<&str>::new());
    }
}

#[tokio::test]
async fn w9_token_endpoint_requires_https_off_loopback() {
    let app = App::bare();
    let response = app
        .send(
            Req::new(Method::POST, "/api/v1/oauth/token")
                .peer("198.51.100.7")
                .form(EXCHANGE),
        )
        .await;
    assert_eq!(response.status, StatusCode::FORBIDDEN);
    assert_eq!(response.problem()["code"], "HTTPS_REQUIRED");
    assert_eq!(app.services.authentication().calls(), Vec::<&str>::new());
}

#[tokio::test]
async fn fr_auth_042_064_me_and_logout_routes() {
    let app = App::scripted();
    let world = common::World::new(common::Variant::Typical);
    let at = world.token.issueddt;
    app.services
        .authentication()
        .me
        .push_ok(planner_business_contracts::dto::MeView {
            user: planner_business_contracts::dto::OwnUser {
                id: planner_domain::ids::UserId::new(2).expect("id"),
                name: Some("Ana Silva".to_owned()),
                display: Some("ana".to_owned()),
                displayname: Some("ana".to_owned()),
                email: None,
            },
            token: planner_business_contracts::dto::OwnToken {
                id: planner_domain::ids::TokenId::new(7).expect("id"),
                kind: planner_domain::enums::TokenKind::SetupToken,
                deviceid: planner_domain::values::CliDeviceId::new(DEVICE).expect("device"),
                issueddt: at,
                refresheddt: at,
                expiresdt: at,
                access_expiresdt: at,
            },
        });
    let response = app.send(Req::get("/api/v1/me").bearer()).await;
    assert_eq!(response.status, StatusCode::OK, "{}", response.text());
    let body = response.json();
    assert_eq!(body["user"]["id"], 2);
    assert_eq!(body["user"]["email"], serde_json::Value::Null);
    assert_eq!(body["token"]["kind"], "setup-token");
    assert_eq!(body["token"]["deviceid"], DEVICE);
    let response = app
        .send(Req::new(Method::DELETE, "/api/v1/me/token").bearer())
        .await;
    assert_eq!(response.status, StatusCode::NO_CONTENT);
    assert_eq!(
        app.services.authentication().revoke_own_token.calls(),
        vec![(token_caller(7),)]
    );
}

// ---------------------------------------------------------------------------------------------
// rmp #206 / #207: Work Item list filters, bulk assignment, card move result, problem members
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn w12_a_card_move_returns_the_moved_work_item_and_from_is_optional() {
    // FR-KBN-028, FR-KBN-029: 200 with the Work Item as `GET …/workitems/{id}` returns it; an
    // absent `from` reaches the service as absent.
    let app = App::scripted();
    let response = app
        .send(
            Req::new(Method::POST, "/api/v1/projects/demo/boards/1/moves")
                .bearer()
                .json(r#"{"wiid": 10, "to": 2}"#),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK, "{}", response.text());
    let body = response.json();
    for member in [
        "id",
        "kind",
        "title",
        "closeddt",
        "tags",
        "blocked_by",
        "blocks",
    ] {
        assert!(body.get(member).is_some(), "{member}: {body}");
    }
    let detail = app
        .send(Req::get("/api/v1/projects/demo/workitems/10").bearer())
        .await;
    assert_eq!(detail.json(), body, "the move body equals the single read");
    let calls = app.services.boards().move_card.calls();
    assert_eq!(
        (
            calls[0].3.wiid.as_deref(),
            calls[0].3.from.as_deref(),
            calls[0].3.to.as_deref()
        ),
        (Some("10"), None, Some("2"))
    );
}

#[tokio::test]
async fn w21_filter_pairs_pass_as_given_and_a_repeated_page_parameter_is_refused() {
    let app = App::scripted();
    let response = app
        .send(
            Req::get(
                "/api/v1/projects/demo/workitems?kind=userstory&kind=defect&title=%20reset%20&state=open&sprint=3",
            )
            .bearer(),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK, "{}", response.text());
    let calls = app.services.work_items().list_work_items.calls();
    let input = &calls[0].2;
    let pairs: Vec<(&str, &str)> = input
        .filter
        .pairs
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    assert_eq!(
        pairs,
        [
            ("kind", "userstory"),
            ("kind", "defect"),
            ("title", " reset "),
            ("state", "open"),
            ("sprint", "3"),
        ],
        "passed to the business layer as given (W21)"
    );
    // W21 (superseding W10): a repeated filter key is passed as given, the business layer
    // judging it (SINGLE_VALUE, UNKNOWN_FIELD), `after` included; only a repeated page parameter
    // is 400 `INVALID_REQUEST`, before any operation.
    for query in [
        "title=a&title=b",
        "state=open&state=closed",
        "sprint=1&sprint=2",
        "after=1&page=2",
    ] {
        let app = App::scripted();
        let response = app
            .send(Req::get(&format!("/api/v1/projects/demo/workitems?{query}")).bearer())
            .await;
        assert_eq!(response.status, StatusCode::OK, "{query}");
        let calls = app.services.work_items().list_work_items.calls();
        let given: Vec<String> = calls[0]
            .2
            .filter
            .pairs
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect();
        assert_eq!(given.join("&"), query, "passed as given");
    }
    for query in [
        "limit=1&limit=2",
        "offset=1&offset=2",
        "order=asc&order=desc",
    ] {
        let app = App::scripted();
        let response = app
            .send(Req::get(&format!("/api/v1/projects/demo/workitems?{query}")).bearer())
            .await;
        assert_eq!(response.status, StatusCode::BAD_REQUEST, "{query}");
        assert_eq!(response.problem()["code"], "INVALID_REQUEST", "{query}");
        assert_no_operation(&app.services, query);
    }
}

#[tokio::test]
async fn fr_view_030_a_refused_kind_names_its_value() {
    let app = App::scripted();
    app.services
        .work_items()
        .list_work_items
        .push_err(BusinessError::validation(
            "One or more fields are invalid.",
            vec![FieldError::new("kind", FieldCode::Malformed, "FR-VIEW-030").with_value("story")],
        ));
    let response = app
        .send(Req::get("/api/v1/projects/demo/workitems?kind=story").bearer())
        .await;
    assert_eq!(response.status, StatusCode::BAD_REQUEST);
    assert_eq!(
        response.problem()["errors"],
        serde_json::json!([{"field": "kind", "code": "MALFORMED", "requirement": "FR-VIEW-030", "value": "story"}])
    );
}

/// The result of a bulk operation with a Work Item of each group, the first changed one having lost
/// a tag, and the last refused for `refusals`.
fn bulk_edit_result(
    refusals: Vec<BusinessError>,
) -> planner_business_contracts::dto::BulkEditResult {
    use planner_business_contracts::dto::{
        BulkEditChange, BulkEditItem, BulkEditRefusal, BulkEditResult,
    };
    use planner_domain::ids::WorkItemId;
    let id = |id| WorkItemId::new(id).expect("an id");
    let tag = common::World::new(common::Variant::Typical).tag;
    BulkEditResult {
        changed: vec![
            BulkEditChange {
                id: id(4),
                replaced: vec![tag],
            },
            BulkEditChange {
                id: id(5),
                replaced: Vec::new(),
            },
        ],
        unchanged: vec![id(6)],
        refused: refusals
            .into_iter()
            .zip(7..)
            .map(|(error, wiid)| BulkEditRefusal {
                item: BulkEditItem { wiid, title: None },
                error,
            })
            .collect(),
        failure: None,
    }
}

/// W11, W25, FR-VIEW-105: the bulk edit and its shorter forms have one answer: 200, `outcome` first,
/// the ids of each group, the tags replaced and, for each Work Item refused, the refusal with the
/// data that it names.
#[tokio::test]
async fn fr_view_105_every_bulk_operation_answers_with_the_result_of_each_work_item() {
    use planner_business_contracts::error::ErrorExtension;
    let refusals = || {
        vec![
            BusinessError::new(ErrorKind::Conflict, Code::ClsOpenChildren, "Open children.")
                .with_requirement("BR-CLS-001")
                .with_extension(ErrorExtension::OpenChildren(vec![42, 43])),
            BusinessError::new(ErrorKind::Conflict, Code::SprAssignmentFrozen, "Frozen.")
                .with_requirement("FR-SPR-020")
                .with_extension(ErrorExtension::ClosedSprint(None)),
            BusinessError::new(ErrorKind::NotFound, Code::NotFound, "No such Work Item."),
        ]
    };
    for path in [
        "workitems/bulk",
        "sprints/2/assign",
        "sprints/2/unassign",
        "releases/2/assign",
        "releases/2/unassign",
    ] {
        let app = App::scripted();
        let result = Ok(bulk_edit_result(refusals()));
        match path {
            "workitems/bulk" => {
                let edit = &app.services.work_items().bulk_update_work_items;
                edit.push(result);
            }
            "sprints/2/assign" => app.services.sprints().assign.push(result),
            "sprints/2/unassign" => app.services.sprints().unassign.push(result),
            "releases/2/assign" => app.services.releases().assign.push(result),
            _ => app.services.releases().unassign.push(result),
        }
        let response = app
            .send(
                Req::new(Method::POST, &format!("/api/v1/projects/demo/{path}"))
                    .bearer()
                    .json(r#"{"wiids": [4, "6"]}"#),
            )
            .await;
        assert_eq!(response.status, StatusCode::OK, "{path}");
        let text = response.text();
        assert!(
            text.starts_with(r#"{"outcome":"some","changed":[4,5],"#),
            "{text}"
        );
        let json = response.json();
        assert_eq!(json["unchanged"], serde_json::json!([6]), "{path}");
        assert_eq!(json["replaced_tags"].as_array().map(Vec::len), Some(1));
        assert_eq!(json["replaced_tags"][0]["id"], 4);
        assert!(json["replaced_tags"][0]["tags"][0]["name"].is_string());
        assert_eq!(
            json["refused"],
            serde_json::json!([
                {"id": 7, "code": "CLS_OPEN_CHILDREN", "requirement": "BR-CLS-001",
                 "detail": "Open children.", "open_children": [42, 43]},
                {"id": 8, "code": "SPR_ASSIGNMENT_FROZEN", "requirement": "FR-SPR-020",
                 "detail": "Frozen.", "closed_sprint": null},
                {"id": 9, "code": "NOT_FOUND", "detail": "No such Work Item."},
            ]),
            "{path}"
        );
        // The Work Items reach the business layer as given.
        let given = Some(vec!["4".to_owned(), "6".to_owned()]);
        let asked = match path {
            "workitems/bulk" => {
                let edit = &app.services.work_items().bulk_update_work_items;
                Some(edit.calls()[0].2.wiids.clone())
            }
            "sprints/2/assign" => app.services.sprints().assign.calls()[0].3.wiids.clone(),
            "sprints/2/unassign" => app.services.sprints().unassign.calls()[0].3.wiids.clone(),
            "releases/2/assign" => app.services.releases().assign.calls()[0].3.wiids.clone(),
            _ => app.services.releases().unassign.calls()[0].3.wiids.clone(),
        };
        assert_eq!(asked, given, "{path}");
    }
    // An element that is neither a number nor a text is not a parsable body (W11).
    let app = App::scripted();
    let response = app
        .send(
            Req::new(Method::POST, "/api/v1/projects/demo/sprints/2/assign")
                .bearer()
                .json(r#"{"wiids": [4, {"id": 5}]}"#),
        )
        .await;
    assert_eq!(response.problem()["code"], "INVALID_REQUEST");
}

/// FR-VIEW-105: `outcome` tells every Work Item accepted, those unchanged included, from some and
/// from none.
#[tokio::test]
async fn fr_view_105_the_outcome_of_a_bulk_edit() {
    let missing = || BusinessError::new(ErrorKind::NotFound, Code::NotFound, "Gone.");
    let mut none = bulk_edit_result(vec![missing()]);
    none.changed.clear();
    none.unchanged.clear();
    let mut unchanged = bulk_edit_result(vec![missing()]);
    unchanged.changed.clear();
    for (result, outcome) in [
        (bulk_edit_result(Vec::new()), "all"),
        (unchanged, "some"),
        (none, "none"),
    ] {
        let app = App::scripted();
        app.services
            .work_items()
            .bulk_update_work_items
            .push(Ok(result));
        let response = app
            .send(
                Req::new(Method::POST, "/api/v1/projects/demo/workitems/bulk")
                    .bearer()
                    .json(r#"{"wiids": [4], "state": "closed"}"#),
            )
            .await;
        assert_eq!(response.status, StatusCode::OK);
        assert_eq!(response.json()["outcome"], outcome);
    }
}

/// web-api.md, Bulk edit: a failure after some Work Items is the problem of that failure, with what
/// was done in `bulk_progress`, so that it is never taken for a refusal that changed nothing.
#[tokio::test]
async fn a_failure_in_the_middle_of_a_bulk_edit_says_what_was_done() {
    use planner_business_contracts::dto::{BulkEditFailure, BulkEditItem};
    let item = |wiid| BulkEditItem { wiid, title: None };
    let app = App::scripted();
    let mut result = bulk_edit_result(vec![BusinessError::new(
        ErrorKind::NotFound,
        Code::NotFound,
        "Gone.",
    )]);
    result.failure = Some(BulkEditFailure {
        error: BusinessError::new(ErrorKind::Unavailable, Code::RetryExhausted, "Busy."),
        at: item(8),
        not_reached: vec![item(9), item(10)],
    });
    app.services
        .work_items()
        .bulk_update_work_items
        .push(Ok(result));
    let response = app
        .send(
            Req::new(Method::POST, "/api/v1/projects/demo/workitems/bulk")
                .bearer()
                .json(r#"{"wiids": [4, 5, 6, 7, 8, 9, 10], "state": "closed"}"#),
        )
        .await;
    assert_eq!(response.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(response.header("retry-after"), Some("1"));
    let problem = response.problem();
    assert_eq!(problem["code"], "RETRY_EXHAUSTED");
    let progress = &problem["bulk_progress"];
    assert_eq!(
        (
            &progress["changed"],
            &progress["unchanged"],
            &progress["refused"][0]["id"],
            &progress["failed"],
            &progress["not_reached"]
        ),
        (
            &serde_json::json!([4, 5]),
            &serde_json::json!([6]),
            &serde_json::json!(7),
            &serde_json::json!(8),
            &serde_json::json!([9, 10])
        )
    );
}

/// FR-VIEW-102, FR-TAG-021: a value of the bulk edit that does not exist is named: the tags as in
/// every other request, the others with their field.
#[tokio::test]
async fn fr_view_102_a_missing_value_of_a_bulk_edit_is_named() {
    use planner_business_contracts::error::ErrorExtension;
    let missing = |field, given: &[&str]| ErrorExtension::MissingReference {
        field,
        given: given.iter().map(|text| (*text).to_owned()).collect(),
    };
    for (kind, code, extension, member, value) in [
        (
            ErrorKind::NotFound,
            Code::NotFound,
            missing("add_tags", &["bug", "9"]),
            "missing_tags",
            serde_json::json!(["bug", "9"]),
        ),
        (
            ErrorKind::Conflict,
            Code::ReferenceNotFound,
            missing("sprint", &["99"]),
            "missing_reference",
            serde_json::json!({"field": "sprint", "value": "99"}),
        ),
    ] {
        let app = App::scripted();
        app.services
            .work_items()
            .bulk_update_work_items
            .push_err(BusinessError::new(kind, code, "No.").with_extension(extension));
        let response = app
            .send(
                Req::new(Method::POST, "/api/v1/projects/demo/workitems/bulk")
                    .bearer()
                    .json(r#"{"wiids": [4], "state": "closed"}"#),
            )
            .await;
        let problem = response.problem();
        assert_eq!(problem[member], value);
        assert!(problem.get("bulk_progress").is_none());
    }
}

/// FR-PLT-036 (web-api.md, Field numbers): a JSON text for a number reaches the business layer as
/// given, as the text of a form does, and its refusal names the field.
#[tokio::test]
async fn fr_plt_036_a_json_text_for_a_number_is_the_business_layers() {
    let app = App::scripted();
    app.services
        .work_items()
        .update_work_item
        .push_err(BusinessError::validation(
            "One or more fields are invalid.",
            vec![FieldError::new("parent", FieldCode::Malformed, "FR-WI-015")],
        ));
    let response = app
        .send(
            Req::new(Method::PATCH, "/api/v1/projects/demo/workitems/10")
                .bearer()
                .json(r#"{"parent": "abc", "sprint": "12", "release": 5.0}"#),
        )
        .await;
    assert_eq!(response.status, StatusCode::BAD_REQUEST);
    let problem = response.problem();
    assert_eq!(problem["code"], "VALIDATION_FAILED");
    assert_eq!(problem["errors"][0]["field"], "parent");
    let patch = app.services.work_items().update_work_item.calls()[0]
        .3
        .clone();
    assert_eq!(
        [patch.parent, patch.sprint, patch.release],
        ["abc", "12", "5.0"].map(|text| Some(Some(text.to_owned())))
    );
}

/// W17, FR-CLI-018: an `email` designates the user in the `POST` body and in the `{user}` segment.
/// It reaches the business layer as given, which resolves it; the application asks nothing else. An
/// encoded `/` (`%2F`) reaches the handler decoded (TOQ-055 check: `a%2Fb@example.com`).
#[tokio::test]
async fn fr_cli_018_membership_operations_take_an_id_or_an_email() {
    for (user, want) in [
        (
            r#""Ana@Example.com""#,
            UserInput::IdOrEmail("Ana@Example.com".to_owned()),
        ),
        (r#""""#, UserInput::IdOrEmail(String::new())),
        ("7", UserInput::Id("7".to_owned())),
        ("4294967296", UserInput::Id("4294967296".to_owned())),
    ] {
        let app = App::scripted();
        let response = app
            .send(
                Req::new(Method::POST, "/api/v1/projects/demo/members")
                    .bearer()
                    .json(format!(r#"{{"user": {user}, "role": "member"}}"#)),
            )
            .await;
        assert_eq!(response.status, StatusCode::CREATED, "{}", response.text());
        let added = app.services.access().add_member.calls();
        assert_eq!(added[0].2.user, Some(want), "{user}");
        assert_eq!(operations_called(&app.services).len(), 1, "{user}");
    }

    for (segment, want) in [
        ("a%2Fb@example.com", "a/b@example.com"),
        ("team%2Bx%40example.com", "team+x@example.com"),
        ("3", "3"),
        ("+1", "+1"),
    ] {
        let want = if want == "3" {
            UserInput::from(3)
        } else {
            UserInput::IdOrEmail(want.to_owned())
        };
        let address = format!("/api/v1/projects/demo/members/{segment}");
        let app = App::scripted();
        let response = app
            .send(
                Req::new(Method::PATCH, &address)
                    .bearer()
                    .json(r#"{"role": "viewer"}"#),
            )
            .await;
        assert_eq!(response.status, StatusCode::OK, "{}", response.text());
        assert_eq!(app.services.access().update_member.calls()[0].2, want);
        let app = App::scripted();
        let response = app.send(Req::new(Method::DELETE, &address).bearer()).await;
        assert_eq!(response.status, StatusCode::NO_CONTENT, "{segment}");
        assert_eq!(app.services.access().remove_member.calls()[0].2, want);
        assert_eq!(operations_called(&app.services).len(), 1, "{segment}");
    }
}

/// FR-CLI-019, FR-CLI-020: the refusal of an e-mail address is the problem.
#[tokio::test]
async fn fr_cli_019_020_the_refusal_of_an_email_is_the_problem() {
    use planner_business_contracts::error::ErrorExtension;
    let app = App::scripted();
    app.services.access().add_member.push_err(
        BusinessError::new(
            ErrorKind::NotFound,
            Code::NotFound,
            "No active user has that e-mail address.",
        )
        .with_requirement("FR-CLI-019"),
    );
    let response = app
        .send(
            Req::new(Method::POST, "/api/v1/projects/demo/members")
                .bearer()
                .json(r#"{"user": "rui@example.com", "role": "member"}"#),
        )
        .await;
    assert_eq!(response.status, StatusCode::NOT_FOUND);
    assert_eq!(response.problem()["requirement"], "FR-CLI-019");

    let app = App::scripted();
    app.services.access().remove_member.push_err(
        BusinessError::new(ErrorKind::Conflict, Code::AccUserAmbiguous, "Ambiguous.")
            .with_requirement("FR-CLI-020")
            .with_extension(ErrorExtension::MatchingUsers(vec![4, 9])),
    );
    let response = app
        .send(
            Req::new(
                Method::DELETE,
                "/api/v1/projects/demo/members/team@example.com",
            )
            .bearer(),
        )
        .await;
    assert_eq!(response.status, StatusCode::CONFLICT);
    let problem = response.problem();
    assert_eq!(problem["code"], "ACC_USER_AMBIGUOUS");
    assert_eq!(problem["matching_users"], serde_json::json!([4, 9]));
}

/// FR-IDN-032: `/api/v1/users/{id}/photo` answers a user without a photo with the 404
/// `IDN_NO_PHOTO` problem, distinct from `NOT_FOUND`.
#[tokio::test]
async fn fr_idn_032_no_photo_is_an_idn_no_photo_problem() {
    let app = App::scripted();
    app.services.identity().user_photo.push_err(
        BusinessError::new(
            ErrorKind::NotFound,
            Code::IdnNoPhoto,
            "The user has no photo.",
        )
        .with_requirement("FR-IDN-032"),
    );
    // FR-IDN-034: the version of a photo belongs to the addresses of the WEBSITE.
    let versioned = "/api/v1/users/3/photo?v=9f86d081884c7d65";
    let response = app.send(Req::get(versioned).bearer()).await;
    assert_eq!(response.status, StatusCode::BAD_REQUEST);
    assert_eq!(app.services.identity().user_photo.calls().len(), 0);
    let response = app.send(Req::get("/api/v1/users/3/photo").bearer()).await;
    assert_eq!(response.status, StatusCode::NOT_FOUND);
    assert_eq!(
        response.header("content-type"),
        Some("application/problem+json")
    );
    let problem = response.problem();
    assert_eq!(problem["code"], "IDN_NO_PHOTO");
    assert_eq!(problem["requirement"], "FR-IDN-032");
    assert_eq!(problem["detail"], "The user has no photo.");
}

#[tokio::test]
async fn the_columns_extension_member_is_written() {
    use planner_business_contracts::dto::BoardColumnSummary;
    use planner_business_contracts::error::ErrorExtension;
    use planner_domain::enums::BoardColumnKind;
    use planner_domain::ids::BoardColumnId;
    let app = App::scripted();
    app.services.boards().move_card.push_err(
        BusinessError::new(ErrorKind::Conflict, Code::KbnSourceAmbiguous, "Ambiguous.")
            .with_requirement("FR-KBN-030")
            .with_extension(ErrorExtension::Columns(vec![
                BoardColumnSummary {
                    id: BoardColumnId::new(5),
                    kind: BoardColumnKind::Open,
                    tag: None,
                    wip_limit: None,
                    wip_exceeded: false,
                },
                BoardColumnSummary {
                    id: BoardColumnId::new(6),
                    kind: BoardColumnKind::Closed,
                    tag: None,
                    wip_limit: None,
                    wip_exceeded: false,
                },
            ])),
    );
    let response = app
        .send(
            Req::new(Method::POST, "/api/v1/projects/demo/boards/1/moves")
                .bearer()
                .json(r#"{"wiid": 10, "to": 2}"#),
        )
        .await;
    assert_eq!(response.status, StatusCode::CONFLICT);
    // Each column in the W13 form, `wip_limit` and `wip_exceeded` included since W22.
    assert_eq!(
        response.problem()["columns"],
        serde_json::json!([
            {"id": 5, "kind": "open", "tag": null, "wip_limit": null, "wip_exceeded": false},
            {"id": 6, "kind": "closed", "tag": null, "wip_limit": null, "wip_exceeded": false}
        ])
    );
}

/// W18, W19, FR-ACC-023, FR-ACC-024 (web-api.md Errors, Role refusals, Card move, Member
/// designation): the HTTP problems of the refusals of 2026-12-09, members as the CLI reads them.
#[tokio::test]
async fn refusals_of_2026_12_09_reach_the_wire_with_their_members() {
    use planner_business_contracts::error::ErrorExtension;
    use planner_domain::enums::Role;
    // FR-ACC-024: a caller without a role, 403 with `caller_role` null.
    let app = App::scripted();
    app.services.work_items().create_work_item.push_err(
        BusinessError::new(ErrorKind::Forbidden, Code::Forbidden, "No role.")
            .with_requirement("FR-ACC-024")
            .with_extension(ErrorExtension::RoleRefusal {
                caller_role: None,
                required_role: Role::Member,
            }),
    );
    let response = app
        .send(
            Req::new(Method::POST, "/api/v1/projects/demo/workitems")
                .bearer()
                .json(r#"{"kind": "task", "title": "T"}"#),
        )
        .await;
    assert_eq!(response.status, StatusCode::FORBIDDEN);
    let problem = response.problem();
    assert_eq!(problem["requirement"], "FR-ACC-024");
    assert!(problem.as_object().unwrap().contains_key("caller_role"));
    assert!(problem["caller_role"].is_null());
    assert_eq!(problem["required_role"], "member");
    // FR-KBN-031, W19: 400 with one `NOT_IN_COLUMN` entry on `from` naming the card.
    let app = App::scripted();
    app.services
        .boards()
        .move_card
        .push_err(BusinessError::validation(
            "The card is not in the source column.",
            vec![
                FieldError::new("from", FieldCode::NotInColumn, "FR-KBN-031").with_work_items([3]),
            ],
        ));
    let response = app
        .send(
            Req::new(Method::POST, "/api/v1/projects/demo/boards/1/moves")
                .bearer()
                .json(r#"{"wiid": 3, "from": 4, "to": 2}"#),
        )
        .await;
    assert_eq!(response.status, StatusCode::BAD_REQUEST);
    assert_eq!(
        response.problem()["errors"],
        serde_json::json!([
            {"field": "from", "code": "NOT_IN_COLUMN", "requirement": "FR-KBN-031", "work_items": [3]}
        ])
    );
    // FR-ACC-023: 404 with `user_id`.
    let app = App::scripted();
    app.services.access().add_member.push_err(
        BusinessError::new(
            ErrorKind::NotFound,
            Code::NotFound,
            "No user has user id 35.",
        )
        .with_requirement("FR-ACC-023")
        .with_extension(ErrorExtension::UserId(35)),
    );
    let response = app
        .send(
            Req::new(Method::POST, "/api/v1/projects/demo/members")
                .bearer()
                .json(r#"{"user": 35, "role": "member"}"#),
        )
        .await;
    assert_eq!(response.status, StatusCode::NOT_FOUND);
    let problem = response.problem();
    assert_eq!(problem["requirement"], "FR-ACC-023");
    assert_eq!(problem["user_id"], 35);
}

// ---------------------------------------------------------------------------------------------
// rmp #217 (W20): the Work Item assignee of the bodies and the assignee filter
// ---------------------------------------------------------------------------------------------

/// W21, W20 (web-api.md Work Item filter, Values, steps 3 and 7; FR-VIEW-039, FR-VIEW-040,
/// FR-VIEW-046, FR-CLI-018, FR-CLI-019): on the list, the board read and a card page, every
/// filter pair reaches the business layer as given (digits, special values, the deprecated
/// aliases, an empty or repeated `assignee`, an `email`), and the application asks nothing else: the
/// business layer resolves an `email`. The Gantt read takes no assignee (400 `INVALID_REQUEST`, no
/// operation).
#[tokio::test]
#[allow(
    clippy::too_many_lines,
    reason = "one case per row of web-api.md Work Item filter, Values"
)]
async fn w21_the_assignee_tokens_reach_the_business_layer() {
    let lists = [
        "/api/v1/projects/demo/workitems",
        "/api/v1/projects/demo/boards/1",
        "/api/v1/projects/demo/boards/1/columns/2/cards",
    ];
    for (i, base) in lists.iter().enumerate() {
        let pairs_of = |app: &App| -> Vec<(String, String)> {
            match i {
                0 => app.services.work_items().list_work_items.calls()[0]
                    .2
                    .filter
                    .pairs
                    .clone(),
                1 => app.services.boards().get_board.calls()[0]
                    .3
                    .filter
                    .pairs
                    .clone(),
                _ => app.services.boards().column_cards.calls()[0]
                    .4
                    .filter
                    .pairs
                    .clone(),
            }
        };
        let pair = |k: &str, v: &str| (k.to_owned(), v.to_owned());
        for (query, want) in [
            ("assignee=7", vec![pair("assignee", "7")]),
            ("assignee=0", vec![pair("assignee", "0")]),
            ("assignee=None", vec![pair("assignee", "None")]),
            ("assignee=none", vec![pair("assignee", "none")]),
            ("not%5Bassignee%5D=Me", vec![pair("not[assignee]", "Me")]),
            ("no_assignee=true", vec![pair("no_assignee", "true")]),
            ("no_assignee=yes", vec![pair("no_assignee", "yes")]),
            ("assignee=", vec![pair("assignee", "")]),
            ("assignee=%20%20", vec![pair("assignee", "  ")]),
            (
                "assignee=7&assignee=8",
                vec![pair("assignee", "7"), pair("assignee", "8")],
            ),
            ("assignee=4294967296", vec![pair("assignee", "4294967296")]),
            (
                "or%5Bassignee%5D=Ana%40Example.com&tag=x",
                vec![pair("or[assignee]", "Ana@Example.com"), pair("tag", "x")],
            ),
            ("", vec![]),
        ] {
            let app = App::scripted();
            let response = app
                .send(Req::get(&format!("{base}?{query}")).bearer())
                .await;
            assert_eq!(
                response.status,
                StatusCode::OK,
                "{base}?{query}: {}",
                response.text()
            );
            assert_eq!(pairs_of(&app), want, "{base}?{query}");
        }
    }
    let app = App::scripted();
    let response = app
        .send(Req::get("/api/v1/projects/demo/gantt?assignee=7").bearer())
        .await;
    assert_eq!(response.status, StatusCode::BAD_REQUEST);
    assert_eq!(response.problem()["code"], "INVALID_REQUEST");
    assert_no_operation(&app.services, "gantt");
}

/// W20 (web-api.md Work Item assignee, Input; FR-WI-028, FR-WI-034, FR-WI-038): the `PATCH`
/// `assignee` absent is unchanged, `null` unassigns, a number is an id and a string an `email`, an
/// empty one and a number of any size included, for the business layer to judge; the `POST`
/// `assignee` likewise, absent and `null` both no assignee. Another JSON type is 400
/// `INVALID_REQUEST`, with no operation.
#[tokio::test]
#[allow(
    clippy::too_many_lines,
    reason = "one case per row of web-api.md Work Item assignee"
)]
async fn w20_the_assignee_of_the_create_and_patch_bodies() {
    let patch = "/api/v1/projects/demo/workitems/10";
    let id = |text: &str| UserInput::Id(text.to_owned());
    let email = |text: &str| UserInput::IdOrEmail(text.to_owned());
    for (body, want) in [
        (r#"{"title": "T"}"#, None),
        (r#"{"assignee": null}"#, Some(None)),
        (r#"{"assignee": 7}"#, Some(Some(id("7")))),
        (r#"{"assignee": 4294967296}"#, Some(Some(id("4294967296")))),
        (r#"{"assignee": 1.5}"#, Some(Some(id("1.5")))),
        (r#"{"assignee": ""}"#, Some(Some(email("")))),
        (r#"{"assignee": "   "}"#, Some(Some(email("   ")))),
        (
            r#"{"assignee": " ana@example.com "}"#,
            Some(Some(email(" ana@example.com "))),
        ),
    ] {
        let app = App::scripted();
        let response = app
            .send(Req::new(Method::PATCH, patch).bearer().json(body))
            .await;
        assert_eq!(
            response.status,
            StatusCode::OK,
            "{body}: {}",
            response.text()
        );
        assert_eq!(
            app.services.work_items().update_work_item.calls()[0]
                .3
                .assignee,
            want,
            "{body}"
        );
        assert_eq!(operations_called(&app.services).len(), 1, "{body}");
    }
    let create = "/api/v1/projects/demo/workitems";
    for (assignee, want) in [
        ("", None),
        (r#", "assignee": null"#, None),
        (r#", "assignee": 7"#, Some(id("7"))),
        (
            r#", "assignee": "ana@example.com""#,
            Some(email("ana@example.com")),
        ),
    ] {
        let body = format!(r#"{{"kind": "task", "title": "T", "desc": "d"{assignee}}}"#);
        let app = App::scripted();
        let response = app
            .send(Req::new(Method::POST, create).bearer().json(body.clone()))
            .await;
        assert_eq!(
            response.status,
            StatusCode::CREATED,
            "{body}: {}",
            response.text()
        );
        assert_eq!(
            app.services.work_items().create_work_item.calls()[0]
                .2
                .assignee,
            want,
            "{body}"
        );
    }
    for (method, path, body) in [
        (Method::PATCH, patch, r#"{"assignee": {"id": 7}}"#),
        (Method::PATCH, patch, r#"{"assignee": true}"#),
        (
            Method::POST,
            create,
            r#"{"kind": "task", "title": "T", "desc": "d", "assignee": [7]}"#,
        ),
    ] {
        let app = App::scripted();
        let response = app.send(Req::new(method, path).bearer().json(body)).await;
        assert_eq!(response.status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(response.problem()["code"], "INVALID_REQUEST", "{body}");
        assert_no_operation(&app.services, body);
    }
}

// ---------------------------------------------------------------------------------------------
// rmp #223 (W21, W22, W23): the filter, the WIP limit and the reorder to an end on /api/v1
// ---------------------------------------------------------------------------------------------

/// W21 (web-api.md Work Item filter, Keys; TOQ-056): `axum_extra::extract::Query`
/// (`serde_html_form` over `form_urlencoded`) decodes `+` in a value as a space and the
/// bracket keys with hex digits in either case; `/api/v1` never redirects to a canonical
/// address, whatever the order and aliases. A page parameter the read does not take, as every one
/// on the board, is a filter element, which the business layer refuses (`UNKNOWN_FIELD`).
#[tokio::test]
async fn w21_plus_is_a_space_and_the_api_never_redirects() {
    for (path, i) in [
        ("/api/v1/projects/demo/workitems", 0),
        ("/api/v1/projects/demo/boards/1", 1),
        ("/api/v1/projects/demo/boards/1/columns/2/cards", 2),
    ] {
        let app = App::scripted();
        let what = format!(
            "{path}?sprint=3&assignee=none&search=a+b%2Bc&not%5btag%5D=x&or%5Bkind%5D=task"
        );
        let response = app.send(Req::get(&what).bearer()).await;
        assert_eq!(
            response.status,
            StatusCode::OK,
            "{what}: {}",
            response.text()
        );
        assert_eq!(response.header("location"), None, "{what}");
        let pairs = match i {
            0 => app.services.work_items().list_work_items.calls()[0]
                .2
                .filter
                .pairs
                .clone(),
            1 => app.services.boards().get_board.calls()[0]
                .3
                .filter
                .pairs
                .clone(),
            _ => app.services.boards().column_cards.calls()[0]
                .4
                .filter
                .pairs
                .clone(),
        };
        let pair = |k: &str, v: &str| (k.to_owned(), v.to_owned());
        assert_eq!(
            pairs,
            [
                pair("sprint", "3"),
                pair("assignee", "none"),
                pair("search", "a b+c"),
                pair("not[tag]", "x"),
                pair("or[kind]", "task"),
            ],
            "{what}"
        );
    }
    let pairs = |query: &str| planner_web::filter::query_pairs(Some(query));
    let app = App::scripted();
    let query = "limit=5&offset=1&order=asc&after=1";
    let response = app
        .send(Req::get(&format!("/api/v1/projects/demo/boards/1?{query}")).bearer())
        .await;
    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(
        app.services.boards().get_board.calls()[0].3.filter.pairs,
        pairs(query)
    );
    let app = App::scripted();
    let path = "/api/v1/projects/demo/boards/1/columns/2/cards";
    let response = app
        .send(Req::get(&format!("{path}?{query}")).bearer())
        .await;
    assert_eq!(response.status, StatusCode::OK);
    let input = &app.services.boards().column_cards.calls()[0].4;
    assert_eq!(input.filter.pairs, pairs("order=asc&after=1"));
    assert_eq!(
        (input.limit.as_deref(), input.offset.as_deref()),
        (Some("5"), Some("1"))
    );
    let app = App::scripted();
    let what = format!("{path}?offset=1&offset=2");
    let response = app.send(Req::get(&what).bearer()).await;
    assert_eq!(response.status, StatusCode::BAD_REQUEST, "{what}");
    assert_eq!(response.problem()["code"], "INVALID_REQUEST", "{what}");
    assert_no_operation(&app.services, &what);
}

/// FR-CLI-024, FR-TAG-016 (web-api.md Resource map): the answer to a tag applied is the Work Item
/// with `replaced_tags`, always present; the answer to a tag removed has no such member.
#[tokio::test]
async fn a_tag_applied_answers_the_tags_it_replaced() {
    use planner_business_contracts::dto::TagApplication;
    let app = App::scripted();
    let mut detail = common::World::new(common::Variant::Typical).detail;
    detail.tags = vec![common::tag(2, "prioridade", Some("2-alta"), None, None)];
    let replaced = vec![common::tag(1, "prioridade", None, None, None)];
    let gone = replaced[0].id.get();
    app.services
        .work_items()
        .apply_tag
        .push_ok(TagApplication { detail, replaced });
    let send =
        |method| app.send(Req::new(method, "/api/v1/projects/demo/workitems/10/tags/1").bearer());
    let first = send(Method::PUT).await;
    assert_eq!(first.status, StatusCode::OK);
    let body = first.json();
    assert_eq!(body["id"], 10);
    assert_eq!(body["replaced_tags"][0]["id"], gone, "{body}");
    assert_eq!(
        body["replaced_tags"].as_array().map(Vec::len),
        Some(1),
        "{body}"
    );
    assert!(
        body["tags"]
            .as_array()
            .is_some_and(|tags| tags.iter().all(|t| t["id"] != gone)),
        "{body}"
    );
    let second = send(Method::PUT).await;
    assert_eq!(second.json()["replaced_tags"], serde_json::json!([]));
    let removed = send(Method::DELETE).await;
    assert!(removed.json().get("replaced_tags").is_none());
}

/// FR-VIEW-044, FR-VIEW-045, FR-WI-039 (web-api.md Errors): `LIMIT_EXCEEDED` entries carry
/// `limit`, a filter value of no entity carries `filter_value`, a creation naming tags of no
/// tag carries `missing_tags`.
#[tokio::test]
async fn the_filter_value_missing_tags_and_limit_members_are_written() {
    use planner_business_contracts::error::ErrorExtension;
    let app = App::scripted();
    app.services
        .work_items()
        .list_work_items
        .push_err(BusinessError::validation(
            "The filter is invalid.",
            vec![FieldError::new("filter", FieldCode::LimitExceeded, "FR-VIEW-044").with_limit(20)],
        ));
    let response = app
        .send(Req::get("/api/v1/projects/demo/workitems?tag=a").bearer())
        .await;
    assert_eq!(response.status, StatusCode::BAD_REQUEST);
    assert_eq!(
        response.problem()["errors"],
        serde_json::json!([
            {"field": "filter", "code": "LIMIT_EXCEEDED", "requirement": "FR-VIEW-044", "limit": 20}
        ])
    );
    let app = App::scripted();
    app.services.boards().get_board.push_err(
        BusinessError::new(
            ErrorKind::NotFound,
            Code::NotFound,
            "No Sprint of this project has id 99.",
        )
        .with_requirement("FR-VIEW-045")
        .with_extension(ErrorExtension::FilterValue {
            field: "sprint",
            value: "99".to_owned(),
        }),
    );
    let response = app
        .send(Req::get("/api/v1/projects/demo/boards/1?sprint=99").bearer())
        .await;
    assert_eq!(response.status, StatusCode::NOT_FOUND);
    let problem = response.problem();
    assert_eq!(problem["requirement"], "FR-VIEW-045");
    assert_eq!(
        problem["filter_value"],
        serde_json::json!({"field": "sprint", "value": "99"})
    );
    assert!(problem.get("missing_tags").is_none());
    let app = App::scripted();
    app.services.work_items().create_work_item.push_err(
        BusinessError::new(ErrorKind::NotFound, Code::NotFound, "No tag has these ids.")
            .with_requirement("FR-WI-039")
            .with_extension(ErrorExtension::MissingTags(vec![
                "7".to_owned(),
                "9".to_owned(),
            ])),
    );
    let response = app
        .send(
            Req::new(Method::POST, "/api/v1/projects/demo/workitems")
                .bearer()
                .json(r#"{"kind": "task", "title": "T", "desc": "D", "tags": [3, 7, 9]}"#),
        )
        .await;
    assert_eq!(
        response.status,
        StatusCode::NOT_FOUND,
        "{}",
        response.text()
    );
    let problem = response.problem();
    assert_eq!(problem["missing_tags"], serde_json::json!(["7", "9"]));
    assert!(problem.get("filter_value").is_none());
    assert_eq!(
        app.services.work_items().create_work_item.calls()[0].2.tags,
        ["3", "7", "9"]
    );
}

/// W22 (web-api.md Board column pages; FR-KBN-036): `PATCH …/columns/{column_id}` passes a JSON
/// number as its text, a string as it is and `null` as a clear, answers the board as the board
/// list gives it (`wip_limit`, `wip_exceeded` per column); absent reaches the business layer
/// (its `REQUIRED`), a boolean is 400 `INVALID_REQUEST` with no operation.
#[tokio::test]
async fn w22_the_wip_limit_patch() {
    let path = "/api/v1/projects/demo/boards/1/columns/2";
    for (body, want) in [
        (r#"{"wip_limit": 5}"#, Some(Some("5"))),
        (r#"{"wip_limit": 1.5}"#, Some(Some("1.5"))),
        (r#"{"wip_limit": 0}"#, Some(Some("0"))),
        (r#"{"wip_limit": 65536}"#, Some(Some("65536"))),
        (r#"{"wip_limit": "abc"}"#, Some(Some("abc"))),
        (r#"{"wip_limit": " 5 "}"#, Some(Some(" 5 "))),
        (r#"{"wip_limit": ""}"#, Some(Some(""))),
        (r#"{"wip_limit": null}"#, Some(None)),
        ("{}", None),
    ] {
        let app = App::scripted();
        let response = app
            .send(Req::new(Method::PATCH, path).bearer().json(body))
            .await;
        assert_eq!(
            response.status,
            StatusCode::OK,
            "{body}: {}",
            response.text()
        );
        let sent = app.services.boards().set_wip_limit.calls()[0]
            .4
            .wip_limit
            .clone();
        assert_eq!(sent.as_ref().map(|v| v.as_deref()), want, "{body}");
        let columns = &response.json()["columns"];
        for column in columns.as_array().expect("columns") {
            assert!(column.get("wip_limit").is_some(), "{column}");
            assert!(column["wip_exceeded"].is_boolean(), "{column}");
        }
    }
    for body in [r#"{"wip_limit": true}"#, r#"{"limit": 5}"#] {
        let app = App::scripted();
        let response = app
            .send(Req::new(Method::PATCH, path).bearer().json(body))
            .await;
        assert_eq!(response.status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(response.problem()["code"], "INVALID_REQUEST", "{body}");
        assert_no_operation(&app.services, body);
    }
}

/// W23 (web-api.md Board column pages; FR-KBN-043): `PUT …/order` takes `{"wiid", "place"}` or
/// `{"wiids"}`, passed as given: the business layer judges `place` and refuses both forms
/// together.
#[tokio::test]
async fn w23_the_reorder_to_an_end() {
    let path = "/api/v1/projects/demo/boards/1/columns/2/order";
    for (body, wiid, place) in [
        (r#"{"wiid": 4, "place": "end"}"#, Some("4"), Some("end")),
        (r#"{"wiid": 4, "place": "start"}"#, Some("4"), Some("start")),
        (r#"{"wiid": 4, "place": "top"}"#, Some("4"), Some("top")),
        (r#"{"place": "end"}"#, None, Some("end")),
        (r#"{"wiid": 4}"#, Some("4"), None),
    ] {
        let app = App::scripted();
        let response = app
            .send(Req::new(Method::PUT, path).bearer().json(body))
            .await;
        assert_eq!(
            response.status,
            StatusCode::NO_CONTENT,
            "{body}: {}",
            response.text()
        );
        let call = &app.services.boards().reorder_column.calls()[0].4;
        assert_eq!(
            (call.wiid.as_deref(), call.place.as_deref()),
            (wiid, place),
            "{body}"
        );
        assert!(call.wiids.is_empty(), "{body}");
    }
    for (body, wiids, wiid, place) in [
        (
            r#"{"wiids": [4, 5], "wiid": 4, "place": "end"}"#,
            vec!["4", "5"],
            Some("4"),
            Some("end"),
        ),
        (
            r#"{"wiids": [4], "place": "end"}"#,
            vec!["4"],
            None,
            Some("end"),
        ),
        (r#"{"wiids": [4], "wiid": 4}"#, vec!["4"], Some("4"), None),
    ] {
        let app = App::scripted();
        app.services
            .boards()
            .reorder_column
            .push_err(BusinessError::validation(
                "One or more fields are invalid.",
                vec![FieldError::new("wiids", FieldCode::Malformed, "FR-KBN-043")],
            ));
        let response = app
            .send(Req::new(Method::PUT, path).bearer().json(body))
            .await;
        assert_eq!(response.status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(response.problem()["code"], "VALIDATION_FAILED", "{body}");
        let call = &app.services.boards().reorder_column.calls()[0].4;
        assert_eq!(
            (
                call.wiids.iter().map(String::as_str).collect::<Vec<_>>(),
                call.wiid.as_deref(),
                call.place.as_deref()
            ),
            (wiids, wiid, place),
            "{body}"
        );
    }
}

/// FR-KBN-083 (web-api.md Board configuration): the board list, the board read and every write
/// that returns a board give its `base`; a `PATCH` passes it to the business layer as given, a part
/// of it included, and one without it too: whether it is required is a rule of business.
#[tokio::test]
async fn fr_kbn_083_the_base_of_a_board_goes_back_as_given() {
    use planner_business_contracts::dto::BoardBase;
    let board = "/api/v1/projects/demo/boards/1";
    let app = App::scripted();
    let list = app
        .send(Req::get("/api/v1/projects/demo/boards").bearer())
        .await
        .json();
    let base = list["items"][0]["base"].clone();
    assert!(base["name"].is_string(), "{list}");
    let tags: Vec<_> = list["items"][0]["columns"]
        .as_array()
        .expect("columns")
        .iter()
        .filter_map(|c| c["tag"].get("id").cloned())
        .collect();
    assert_eq!(base["tags"], serde_json::Value::from(tags));
    let read = app.send(Req::get(board).bearer()).await.json();
    assert_eq!(read["base"], base);

    let sent = serde_json::json!({"name": "B", "base": base}).to_string();
    let response = app
        .send(Req::new(Method::PATCH, board).bearer().json(sent))
        .await;
    assert_eq!(response.status, StatusCode::OK, "{}", response.text());
    assert_eq!(response.json()["base"], base);
    let given = app.services.boards().list_boards.call_count();
    assert_eq!(given, 1);
    let patch = app.services.boards().update_board.calls()[0].3.clone();
    let stated = patch.base.flatten().expect("base");
    assert_eq!(stated.name.as_deref(), base["name"].as_str());

    for (body, want) in [
        (r#"{"name": "B"}"#, None),
        // FR-PLT-038: `null` is no absence, and the business layer refuses it.
        (r#"{"name": "B", "base": null}"#, Some(None)),
        (r#"{"base": {}}"#, Some(Some(BoardBase::default()))),
        (
            r#"{"base": {"name": "A", "tags": [3, "p::high"]}}"#,
            Some(Some(BoardBase {
                name: Some("A".to_owned()),
                tags: Some(vec!["3".to_owned(), "p::high".to_owned()]),
            })),
        ),
    ] {
        let app = App::scripted();
        let response = app
            .send(Req::new(Method::PATCH, board).bearer().json(body))
            .await;
        assert_eq!(response.status, StatusCode::OK, "{body}");
        let calls = app.services.boards().update_board.calls();
        assert_eq!(calls[0].3.base, want, "{body}");
    }
    for body in [r#"{"base": "x"}"#, r#"{"base": {"id": 1}}"#] {
        let app = App::scripted();
        let response = app
            .send(Req::new(Method::PATCH, board).bearer().json(body))
            .await;
        assert_eq!(response.status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(response.problem()["code"], "INVALID_REQUEST", "{body}");
        assert_no_operation(&app.services, body);
    }
}

/// FR-KBN-084 (web-api.md Board column writes): the three operations on one tag column answer 200
/// with the board as changed.
#[tokio::test]
async fn fr_kbn_084_a_column_write_answers_the_board() {
    let columns = "/api/v1/projects/demo/boards/1/columns";
    let app = App::scripted();
    for (method, path, body) in [
        (
            Method::POST,
            columns.to_owned(),
            Some(r#"{"tag": "p::high"}"#),
        ),
        (Method::DELETE, format!("{columns}/2"), None),
        (
            Method::PUT,
            format!("{columns}/2/place"),
            Some(r#"{"anchor": 3, "place": "before"}"#),
        ),
    ] {
        let mut request = Req::new(method, &path).bearer();
        if let Some(body) = body {
            request = request.json(body);
        }
        let response = app.send(request).await;
        assert_eq!(response.status, StatusCode::OK, "{path}");
        let board = response.json();
        assert!(
            board["columns"].is_array() && board["base"].is_object(),
            "{board}"
        );
    }
    let boards = app.services.boards();
    assert_eq!(
        boards.add_column.calls()[0].3.tag.as_deref(),
        Some("p::high")
    );
    assert_eq!(boards.remove_column.calls()[0].3, 2);
    let place = &boards.place_column.calls()[0].4;
    assert_eq!(
        (place.anchor.as_deref(), place.place.as_deref()),
        (Some("3"), Some("before"))
    );
}

/// FR-PLT-034, FR-PLT-035 (web-api.md Status mapping, P6): every route, read from the source, refuses
/// a parameter that it does not have before any operation, as the WEBSITE does; on the reads whose
/// parameters are the filter, the business layer refuses it.
#[tokio::test]
async fn every_route_refuses_a_parameter_it_does_not_have() {
    const FILTERED: [&str; 10] = [
        "/projects",
        "/projects/{}/audit",
        "/projects/{}/boards",
        "/projects/{}/members",
        "/projects/{}/workitems",
        "/projects/{}/tags",
        "/projects/{}/sprints",
        "/projects/{}/releases",
        "/projects/{}/boards/{}",
        "/projects/{}/boards/{}/columns/{}/cards",
    ];
    let mut checked = 0;
    for route in routes::web_api() {
        let is_filtered = route.method == "GET" && FILTERED.contains(&route.path.as_str());
        if is_filtered || route.path == "/oauth/token" {
            continue;
        }
        let address = route
            .path
            .replacen("/projects/{}", "/projects/demo", 1)
            .replace("{}", "1");
        let method = Method::from_bytes(route.method.as_bytes()).expect("a method");
        let app = App::scripted();
        let mut request = Req::new(method.clone(), &format!("/api/v1{address}?zzz=1")).bearer();
        if !matches!(method, Method::GET | Method::DELETE) {
            request = request.json("{}");
        }
        let response = app.send(request).await;
        assert_eq!(
            response.status,
            StatusCode::BAD_REQUEST,
            "{route}: {}",
            response.text()
        );
        assert!(response.text().contains("INVALID_REQUEST"), "{route}");
        assert_no_operation(&app.services, &route.to_string());
        checked += 1;
    }
    assert!(checked > 50, "{checked}");
}

/// LA28: the name of a project in an answer, its addresses included, is the one that the business
/// layer gives, not the text of the request's address.
#[tokio::test]
async fn an_answer_has_the_name_of_the_project_and_not_the_text_of_the_address() {
    for (method, body) in [
        (Method::GET, None),
        (Method::PATCH, Some(r#"{"desc": "x"}"#)),
    ] {
        let app = App::scripted();
        let mut request = Req::new(method.clone(), "/api/v1/projects/%20demo%0A").bearer();
        if let Some(body) = body {
            request = request.json(body);
        }
        let response = app.send(request).await;
        assert_eq!(response.status, StatusCode::OK, "{}", response.text());
        assert_eq!(response.json()["name"], "demo", "{method}");
    }
    for (path, body) in [
        ("members", r#"{"user": 3, "role": "member"}"#),
        ("tags", r#"{"name": "bug"}"#),
        ("sprints", r#"{"name": "S"}"#),
        ("releases", r#"{"name": "R"}"#),
        ("boards", r#"{"name": "B"}"#),
        ("workitems", r#"{"kind": "task"}"#),
        ("workitems/10/comments", r#"{"text": "x"}"#),
    ] {
        let app = App::scripted();
        let address = format!("/api/v1/projects/%20demo%0A/{path}");
        let request = Req::new(Method::POST, &address).bearer().json(body);
        let response = app.send(request).await;
        assert_eq!(response.status, StatusCode::CREATED, "{}", response.text());
        let last = path.rsplit('/').next().expect("a segment");
        let location = response.header("location").expect("a Location");
        assert!(
            location.starts_with(&format!("/api/v1/projects/demo/{last}/")),
            "{location}"
        );
    }
}
