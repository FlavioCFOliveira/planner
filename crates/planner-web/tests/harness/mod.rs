//! Harness of the presentation-layer route tests (testing.md, Layer tests: Presentation; LA16):
//! `planner_web::router()` over the `planner-testkit` contract fakes (#175), driven with
//! `tower::ServiceExt::oneshot`.
//!
//! * [`App`] builds the router with a fixed [`WebConfig`]: public origin [`PUBLIC_URL`],
//!   trusted proxies `10.0.0.0/8`, cookie key [`key`]`(1)`, the given rate limits.
//! * [`Req`] builds a request with its TCP peer (`ConnectInfo<SocketAddr>`, what the listener
//!   of `planner-server` provides), by default a direct loopback peer.
//! * [`script_all`] gives every operation of the fakes a default result from the typical
//!   render fixture (`common::World`), so a route renders without per-test scripting; a test
//!   overrides one operation with `push_ok` / `push_err`.
//! * [`SlowServices`] delays the session and token authentication, for the P5 timer.

#![allow(
    dead_code,
    reason = "the API and WEBSITE test binaries use different subsets of the harness"
)]

use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::ConnectInfo;
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, Request, StatusCode};
use axum_extra::extract::cookie::Key;
use http_body::{Frame, SizeHint};
use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{
    AuthorizeInput, AuthorizeOutcome, CallerContext, CodeExchangeInput, ConsentOutcome,
    IssuedToken, MeView, PageInput, ProjectAdministration, RefreshInput, ResultPage,
    TagApplication, TokenView,
};
use planner_business_contracts::error::{BusinessError, Code, ErrorKind};
use planner_business_contracts::services::authentication::IAuthenticationService;
use planner_business_contracts::services::registry::IServices;
use planner_domain::enums::TokenKind;
use planner_domain::ids::{ProjectId, TokenId, UserId};
use planner_domain::values::{CliDeviceId, SessionIdHash};
use planner_testkit::services::{
    FakeAccessService, FakeAuditService, FakeAuthenticationService, FakeBoardService,
    FakeCommentService, FakeIdentityService, FakeMaintenanceService, FakeProjectService,
    FakeReleaseService, FakeServices, FakeSprintService, FakeTagService, FakeViewService,
    FakeWorkItemService,
};
use planner_web::http::p1_client_address::TrustedProxies;
use planner_web::http::p2_rate_limit::{RateLimitConfig, RateLimits};
use planner_web::http::p4_origin::PublicOrigin;
use planner_web::http::p8_cookies::CookieKeys;
use planner_web::router::{WebConfig, router};
use tower::ServiceExt as _;

use crate::common::{World, comment_list};

/// `PLANNER_PUBLIC_URL` of every test router.
pub const PUBLIC_URL: &str = "https://planner.example";

/// The origin of [`PUBLIC_URL`], the only `Origin` P4 accepts.
pub const ORIGIN: &str = "https://planner.example";

/// `PLANNER_TRUSTED_PROXIES` of every test router.
pub const TRUSTED_PROXIES: &str = "10.0.0.0/8";

/// An access credential of the SE4 form (`plnr_at_` + 43 base64url characters).
pub const SECRET: &str = "plnr_at_abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQ";

/// A CLI device id (FR-AUTH-013).
pub const DEVICE: &str = "Ab3dEf6hIj9kLm2nOp5qRs8t";

/// The session cookie value of the test session.
pub const SESSION: &str = "c2Vzc2lvbi1pZC1vZi10aGUtdGVzdC1zZXNzaW9u";

/// The CSRF token of the typical render fixture (`common::CSRF`).
pub const CSRF: &str = crate::common::CSRF;

/// The SE7 policy (security.md, Content Security Policy).
pub const CSP: &str = "default-src 'self'; style-src-attr 'unsafe-inline'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'";

/// A direct loopback peer (P3 exception).
pub const LOOPBACK: &str = "127.0.0.1";

/// A cookie key of 64 bytes, all `seed` (`Key::from` needs at least 64 bytes).
#[must_use]
pub fn key(seed: u8) -> Key {
    Key::from(&[seed; 64])
}

/// The session `Caller` the fake Authentication unit returns.
#[must_use]
pub fn session_caller() -> Caller {
    Caller::session(
        UserId::new(2).expect("user id"),
        SessionIdHash::new([7; 32]),
    )
}

/// A token `Caller` with token id `token`.
#[must_use]
pub fn token_caller(token: u32) -> Caller {
    Caller::token(
        UserId::new(2).expect("user id"),
        TokenId::new(token).expect("token id"),
        TokenKind::Login,
        CliDeviceId::new(DEVICE).expect("device id"),
    )
}

/// A `BusinessError` of `kind` and `code` with a fixed detail.
#[must_use]
pub fn error(kind: ErrorKind, code: Code) -> BusinessError {
    BusinessError::new(kind, code, "The operation was refused.")
}

/// The router of a test, its fakes and its rate-limit buckets.
pub struct App<S = FakeServices> {
    /// The services behind the router.
    pub services: Arc<S>,
    router: Router,
}

impl App<FakeServices> {
    /// A router over fakes with no scripted result: every operation call panics.
    #[must_use]
    pub fn bare() -> Self {
        Self::build(
            FakeServices::new(),
            &RateLimitConfig::default(),
            key(1),
            None,
        )
    }

    /// A router over fakes scripted with [`script_all`].
    #[must_use]
    pub fn scripted() -> Self {
        let app = Self::bare();
        script_all(&app.services, &World::new(crate::common::Variant::Typical));
        app
    }

    /// A router over fakes scripted with [`script_all`], with the rate limits `limits`.
    #[must_use]
    pub fn scripted_with_limits(limits: &RateLimitConfig) -> Self {
        let app = Self::build(FakeServices::new(), limits, key(1), None);
        script_all(&app.services, &World::new(crate::common::Variant::Typical));
        app
    }
}

impl<S: IServices> App<S> {
    /// A router over `services` with the rate limits `limits` and the cookie keys.
    #[must_use]
    pub fn build(
        services: S,
        limits: &RateLimitConfig,
        current: Key,
        previous: Option<Key>,
    ) -> Self {
        let services = Arc::new(services);
        let config = WebConfig {
            public_origin: PublicOrigin::from_url(PUBLIC_URL).expect("public origin"),
            cookie_keys: CookieKeys::new(current, previous),
            trusted_proxies: TRUSTED_PROXIES.parse::<TrustedProxies>().expect("proxies"),
            limits: Arc::new(RateLimits::new(limits)),
        };
        let router = router(Arc::clone(&services), config);
        Self { services, router }
    }

    /// Sends `request` through the router and collects the response.
    pub async fn send(&self, request: Req) -> Resp {
        let response = self
            .router
            .clone()
            .oneshot(request.build())
            .await
            .expect("the router is infallible");
        let status = response.status();
        let headers = response.headers().clone();
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("the response body");
        Resp {
            status,
            headers,
            body,
        }
    }
}

/// A request under construction.
pub struct Req {
    method: Method,
    uri: String,
    peer: SocketAddr,
    headers: Vec<(HeaderName, HeaderValue)>,
    body: Body,
}

impl Req {
    /// A request with `method` to `uri` from a direct loopback peer, without headers or body.
    #[must_use]
    pub fn new(method: Method, uri: &str) -> Self {
        Self {
            method,
            uri: uri.to_owned(),
            peer: SocketAddr::new(LOOPBACK.parse().expect("ip"), 40_000),
            headers: Vec::new(),
            body: Body::empty(),
        }
    }

    /// A `GET` of `uri`.
    #[must_use]
    pub fn get(uri: &str) -> Self {
        Self::new(Method::GET, uri)
    }

    /// The TCP peer address `ip`.
    #[must_use]
    pub fn peer(mut self, ip: &str) -> Self {
        self.peer = SocketAddr::new(ip.parse().expect("peer ip"), 40_000);
        self
    }

    /// Appends the header `name: value`.
    #[must_use]
    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((
            HeaderName::from_bytes(name.as_bytes()).expect("header name"),
            HeaderValue::from_str(value).expect("header value"),
        ));
        self
    }

    /// `Authorization: Bearer <SECRET>` and `X-Device-Id: <DEVICE>`.
    #[must_use]
    pub fn bearer(self) -> Self {
        self.header("authorization", &format!("Bearer {SECRET}"))
            .header("x-device-id", DEVICE)
    }

    /// The session cookie [`SESSION`].
    #[must_use]
    pub fn session(self) -> Self {
        self.header("cookie", &format!("__Host-planner_session={SESSION}"))
    }

    /// `Origin: <ORIGIN>`.
    #[must_use]
    pub fn origin(self) -> Self {
        self.header("origin", ORIGIN)
    }

    /// `HX-Request: true`.
    #[must_use]
    pub fn htmx(self) -> Self {
        self.header("hx-request", "true")
    }

    /// An authenticated, same-origin htmx write: session cookie, `Origin`, `HX-Request`.
    #[must_use]
    pub fn web_write(self) -> Self {
        self.session().origin().htmx()
    }

    /// A JSON body.
    #[must_use]
    pub fn json(self, body: impl Into<String>) -> Self {
        self.header("content-type", "application/json")
            .body(Body::from(body.into()))
    }

    /// An `application/x-www-form-urlencoded` body.
    #[must_use]
    pub fn form(self, body: impl Into<String>) -> Self {
        self.header("content-type", "application/x-www-form-urlencoded")
            .body(Body::from(body.into()))
    }

    /// A `multipart/form-data` body with the file `photo` (and `csrf_token` when given).
    #[must_use]
    pub fn photo(self, photo: &[u8], csrf: Option<&str>) -> Self {
        self.header("content-type", "multipart/form-data; boundary=XBOUNDARYX")
            .body(Body::from(multipart(photo, csrf)))
    }

    /// The body `body`.
    #[must_use]
    pub fn body(mut self, body: Body) -> Self {
        self.body = body;
        self
    }

    /// The request, with `ConnectInfo<SocketAddr>` as `into_make_service_with_connect_info`
    /// would insert it.
    #[must_use]
    pub fn build(self) -> Request<Body> {
        let mut builder = Request::builder().method(self.method).uri(self.uri);
        for (name, value) in self.headers {
            builder = builder.header(name, value);
        }
        let mut request = builder.body(self.body).expect("request");
        request.extensions_mut().insert(ConnectInfo(self.peer));
        request
    }
}

/// The multipart prefix before the photo bytes.
const MULTIPART_HEAD: &str = "--XBOUNDARYX\r\nContent-Disposition: form-data; name=\"photo\"; \
                              filename=\"p.webp\"\r\nContent-Type: image/webp\r\n\r\n";

/// The multipart suffix after the photo bytes.
const MULTIPART_TAIL: &str = "\r\n--XBOUNDARYX--\r\n";

/// A `multipart/form-data` body (boundary `XBOUNDARYX`) with the field `photo` and, when given,
/// the field `csrf_token` first.
#[must_use]
pub fn multipart(photo: &[u8], csrf: Option<&str>) -> Vec<u8> {
    let mut body = Vec::new();
    if let Some(token) = csrf {
        body.extend_from_slice(
            format!(
                "--XBOUNDARYX\r\nContent-Disposition: form-data; name=\"csrf_token\"\r\n\r\n\
                 {token}\r\n"
            )
            .as_bytes(),
        );
    }
    body.extend_from_slice(MULTIPART_HEAD.as_bytes());
    body.extend_from_slice(photo);
    body.extend_from_slice(MULTIPART_TAIL.as_bytes());
    body
}

/// The photo length that makes a multipart body without `csrf_token` exactly `total` bytes.
#[must_use]
pub const fn photo_len_for_total(total: usize) -> usize {
    total - MULTIPART_HEAD.len() - MULTIPART_TAIL.len()
}

/// A collected response.
#[derive(Debug)]
pub struct Resp {
    /// The status.
    pub status: StatusCode,
    /// The headers.
    pub headers: HeaderMap,
    /// The body.
    pub body: Bytes,
}

impl Resp {
    /// The single value of header `name`, as text.
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .get(name)
            .map(|value| value.to_str().expect("visible ASCII header"))
    }

    /// Every value of header `name`, as text.
    #[must_use]
    pub fn headers_all(&self, name: &str) -> Vec<&str> {
        self.headers
            .get_all(name)
            .iter()
            .map(|value| value.to_str().expect("visible ASCII header"))
            .collect()
    }

    /// The body as UTF-8 text.
    #[must_use]
    pub fn text(&self) -> &str {
        std::str::from_utf8(&self.body).expect("UTF-8 body")
    }

    /// The body as JSON.
    #[must_use]
    pub fn json(&self) -> serde_json::Value {
        serde_json::from_slice(&self.body).expect("a JSON body")
    }

    /// The problem details of an `/api/v1` error, after checking the media type, the problem
    /// members of web-api.md Errors and that `request_id` equals `X-Request-Id`.
    #[must_use]
    pub fn problem(&self) -> serde_json::Value {
        assert_eq!(
            self.header("content-type"),
            Some("application/problem+json"),
            "problem media type, body {}",
            self.text()
        );
        let problem = self.json();
        let members = problem.as_object().expect("a JSON object");
        assert!(
            !members.contains_key("type"),
            "`type` is omitted: {problem}"
        );
        assert_eq!(problem["status"], self.status.as_u16(), "{problem}");
        assert_eq!(
            problem["title"],
            self.status.canonical_reason().expect("a reason phrase"),
            "{problem}"
        );
        assert!(
            problem["detail"].as_str().is_some_and(|d| !d.is_empty()),
            "{problem}"
        );
        assert!(problem["code"].is_string(), "{problem}");
        assert_eq!(
            problem["request_id"].as_str(),
            self.header("x-request-id"),
            "{problem}"
        );
        problem
    }

    /// The `Set-Cookie` header that sets the cookie `name`.
    #[must_use]
    pub fn set_cookie(&self, name: &str) -> Option<&str> {
        self.headers_all("set-cookie")
            .into_iter()
            .find(|cookie| cookie.starts_with(&format!("{name}=")))
    }

    /// True when the body is a full page (the layout), false for a fragment.
    #[must_use]
    pub fn is_page(&self) -> bool {
        self.text().contains("<html")
    }
}

/// The attributes of a `Set-Cookie` value after the name–value pair, lower-cased names.
#[must_use]
pub fn cookie_attributes(set_cookie: &str) -> Vec<String> {
    set_cookie
        .split(';')
        .skip(1)
        .map(|attribute| attribute.trim().to_ascii_lowercase())
        .collect()
}

/// The value of a `Set-Cookie` header.
#[must_use]
pub fn cookie_value(set_cookie: &str) -> &str {
    set_cookie
        .split(';')
        .next()
        .and_then(|pair| pair.split_once('='))
        .map(|(_, value)| value)
        .expect("a name-value pair")
}

/// The names of every operation called on the fakes other than the session and token
/// authentication: an empty list means no business operation ran.
#[must_use]
pub fn operations_called(services: &FakeServices) -> Vec<&'static str> {
    let mut called = Vec::new();
    called.extend(services.projects().calls());
    called.extend(services.access().calls());
    called.extend(services.identity().calls());
    called.extend(
        services
            .authentication()
            .calls()
            .into_iter()
            .filter(|name| !name.starts_with("authenticate_")),
    );
    called.extend(services.work_items().calls());
    called.extend(services.comments().calls());
    called.extend(services.tags().calls());
    called.extend(services.sprints().calls());
    called.extend(services.releases().calls());
    called.extend(services.boards().calls());
    called.extend(services.views().calls());
    called.extend(services.audit().calls());
    called.extend(services.maintenance().calls());
    called
}

/// Asserts that no business operation ran ([`operations_called`] is empty).
pub fn assert_no_operation(services: &FakeServices, what: &str) {
    assert_eq!(operations_called(services), Vec::<&str>::new(), "{what}");
}

/// Gives every operation used by a route a default result from the typical fixture `w`, the
/// session and token authentication included. The login operations and the Maintenance unit
/// stay unscripted.
#[allow(
    clippy::too_many_lines,
    clippy::many_single_char_names,
    reason = "one line per operation of the contracts, one short binding per unit"
)]
pub fn script_all(s: &FakeServices, w: &World) {
    let session = Some((session_caller(), w.caller.ctx.clone()));
    let auth = s.authentication();
    auth.authenticate_session.set_default(Ok(session.clone()));
    auth.authenticate_session_write.set_default(Ok(session));
    auth.authenticate_token.set_default(Ok(token_caller(7)));
    auth.logout.set_default(Ok(()));
    auth.list_tokens.set_default(Ok(w.tokens.clone()));
    auth.revoke_token.set_default(Ok(w.token.clone()));
    auth.authorize
        .set_default(Ok(AuthorizeOutcome::Consent(Box::new(w.consent.clone()))));
    auth.consent.set_default(Ok(ConsentOutcome::CodePage {
        value: crate::common::LOGIN_CODE.to_owned(),
    }));
    auth.revoke_own_token.set_default(Ok(()));

    let p = s.projects();
    p.list_projects.set_default(Ok(w.projects.clone()));
    p.administered_projects
        .set_default(Ok(w.administered.clone()));
    p.administered_project
        .set_default(Ok(ProjectAdministration {
            id: ProjectId::new(5),
            settings: w.settings.clone(),
        }));
    p.project_switcher
        .set_default(Ok(w.caller.switcher.clone().expect("switcher").list));
    p.project_context.set_default(Ok(w.project.clone()));
    p.write_context.set_default(Ok(w.project.clone()));
    p.settings_context.set_default(Ok(w.project.clone()));
    p.get_settings.set_default(Ok(w.settings.clone()));
    p.update_settings.set_default(Ok(w.settings.clone()));
    p.new_project_form.set_default(Ok(()));
    p.create_project.set_default(Ok(w.project_item.clone()));
    p.delete_project.set_default(Ok(()));

    let a = s.access();
    a.list_members.set_default(Ok(w.members.clone()));
    a.get_member.set_default(Ok(w.member.clone()));
    a.add_member.set_default(Ok(w.member.clone()));
    a.update_member.set_default(Ok(w.member.clone()));
    a.remove_member.set_default(Ok(()));
    a.search_project_users.set_default(Ok(w.search.clone()));
    a.search_users.set_default(Ok(w.search.clone()));
    a.grant_admin.set_default(Ok(w.admin_user.clone()));
    a.remove_admin.set_default(Ok(w.admin_user.clone()));

    let i = s.identity();
    i.user_card.set_default(Ok(w.user_card.clone()));
    i.user_photo.set_default(Ok(b"RIFF....WEBP".to_vec()));
    i.own_profile.set_default(Ok(w.profile.clone()));
    i.update_own_profile.set_default(Ok(w.profile.clone()));
    i.set_own_photo.set_default(Ok(w.profile.clone()));
    i.remove_own_photo.set_default(Ok(w.profile.clone()));
    i.list_users.set_default(Ok(w.admin_users.clone()));
    i.user_profile.set_default(Ok(w.profile.clone()));
    i.update_user_profile.set_default(Ok(w.profile.clone()));
    i.set_user_photo.set_default(Ok(w.profile.clone()));
    i.remove_user_photo.set_default(Ok(w.profile.clone()));
    i.deactivate_user.set_default(Ok(w.admin_user.clone()));
    i.reactivate_user.set_default(Ok(w.admin_user.clone()));

    let wi = s.work_items();
    wi.list_work_items
        .set_default(Ok(planner_business_contracts::dto::WorkItemListView {
            page: w.work_items.clone(),
            filter: planner_business_contracts::dto::AppliedFilter::default(),
        }));
    wi.list_work_item_rows
        .set_default(Ok(planner_business_contracts::dto::WorkItemRowsView {
            filter: planner_business_contracts::dto::AppliedFilter::default(),
            ..w.wi_rows.clone()
        }));
    wi.work_item_row.set_default(Ok(w.wi_row.clone()));
    wi.get_work_item.set_default(Ok(w.detail.clone()));
    wi.work_item_panel.set_default(Ok(w.panel.clone()));
    wi.work_item_page.set_default(Ok(w.page.clone()));
    wi.work_item_activity.set_default(Ok(w.activity.clone()));
    wi.create_work_item
        .set_default(Ok(w.work_item_view.clone()));
    wi.update_work_item.set_default(Ok(w.detail.clone()));
    wi.bulk_update_work_items
        .set_default(Ok(w.bulk_result.clone()));
    wi.bulk_edit_fields.set_default(Ok(w.bulk_fields.clone()));
    wi.parent_candidates
        .set_default(Ok(Some(w.parents.clone())));
    wi.link_candidates.set_default(Ok(Some(w.links.clone())));
    wi.delete_work_item.set_default(Ok(()));
    wi.close_work_item.set_default(Ok(w.detail.clone()));
    wi.reopen_work_item.set_default(Ok(w.detail.clone()));
    wi.apply_tag.set_default(Ok(TagApplication {
        detail: w.detail.clone(),
        replaced: Vec::new(),
    }));
    wi.remove_tag.set_default(Ok(w.detail.clone()));
    wi.add_blocking.set_default(Ok(()));
    wi.remove_blocking.set_default(Ok(()));

    let c = s.comments();
    c.list_comments
        .set_default(Ok(comment_list(w.comments.clone())));
    c.create_comment.set_default(Ok(w.comment_view.clone()));
    c.get_comment.set_default(Ok(w.comment_view.clone()));
    c.edit_comment_form.set_default(Ok(w.comment_view.clone()));
    c.update_comment.set_default(Ok(w.comment_view.clone()));
    c.delete_comment
        .set_default(Ok(w.comment_view.comment.wiid()));

    let t = s.tags();
    t.list_tags.set_default(Ok(w.tags.clone()));
    t.create_tag.set_default(Ok(w.tag.clone()));
    t.get_tag.set_default(Ok(w.tag.clone()));
    t.update_tag.set_default(Ok(w.tag.clone()));
    t.delete_tag.set_default(Ok(()));

    let sp = s.sprints();
    sp.list_sprints.set_default(Ok(w.sprints.clone()));
    sp.create_sprint.set_default(Ok(w.sprint_view.clone()));
    sp.get_sprint.set_default(Ok(w.sprint_view.clone()));
    sp.update_sprint.set_default(Ok(w.sprint_view.clone()));
    sp.delete_sprint.set_default(Ok(()));
    sp.activate_sprint.set_default(Ok(w.sprint_view.clone()));
    sp.close_sprint.set_default(Ok(w.sprint_view.clone()));

    let r = s.releases();
    r.list_releases.set_default(Ok(w.releases.clone()));
    r.create_release.set_default(Ok(w.release_view.clone()));
    r.get_release.set_default(Ok(w.release_view.clone()));
    r.update_release.set_default(Ok(w.release_view.clone()));
    r.delete_release.set_default(Ok(()));
    r.release_release.set_default(Ok(w.release_view.clone()));

    let b = s.boards();
    b.list_boards.set_default(Ok(w.boards.clone()));
    b.create_board.set_default(Ok(w.board.clone()));
    // The board as read without a filter: a business layer echoes the filter it was given, so
    // the unfiltered board page is canonical (200); a filtered read is scripted per test.
    b.get_board
        .set_default(Ok(planner_business_contracts::dto::BoardView {
            filter: planner_business_contracts::dto::AppliedFilter::default(),
            ..w.board_view.clone()
        }));
    b.board_configuration
        .set_default(Ok(planner_business_contracts::dto::BoardConfiguration {
            board: w.board.clone(),
            tags: w.board_tags.clone(),
        }));
    b.new_board_tags.set_default(Ok(w.new_board_tags.clone()));
    let tag_column = w.board.columns.iter().find(|c| c.tag.is_some());
    b.creation_column
        .set_default(Ok(planner_business_contracts::dto::CreationColumn {
            column: tag_column.expect("a tag column").clone(),
            kinds: planner_domain::enums::WorkItemKind::ALL.to_vec(),
        }));
    b.column_cards
        .set_default(Ok(planner_business_contracts::dto::ColumnCardsView {
            page: w.column_cards.clone(),
            filter: planner_business_contracts::dto::AppliedFilter::default(),
            can_move: true,
        }));
    b.card_places.set_default(Ok(w.places.clone()));
    b.update_board.set_default(Ok(w.board.clone()));
    b.delete_board.set_default(Ok(()));
    b.add_column.set_default(Ok(w.board.clone()));
    b.remove_column.set_default(Ok(w.board.clone()));
    b.place_column.set_default(Ok(w.board.clone()));
    b.move_card.set_default(Ok(w.detail.clone()));
    b.reorder_column.set_default(Ok(None));
    b.set_wip_limit.set_default(Ok(w.board.clone()));
    b.board_switcher
        .set_default(Ok(w.board_view.switcher.clone()));
    // No remembered board unless a test scripts one (FR-KBN-061).
    b.remembered_board.set_default(Ok(None));

    let v = s.views();
    v.gantt.set_default(Ok(w.gantt.clone()));
    v.filter_options.set_default(Ok(w.options.clone()));
    v.tag_options.set_default(Ok(w.tag_options.clone()));
    v.search_tags.set_default(Ok(w.tag_options.clone()));
    v.bulk_edit_options.set_default(Ok(w.bulk_options.clone()));
    v.assignee_options
        .set_default(Ok(w.assignee_options.clone()));
    v.creation_options.set_default(Ok(w.creation.clone()));
    v.project_overview.set_default(Ok(w.overview.clone()));
    v.planning_items.set_default(Ok(w.planning_items.clone()));
    v.resolve_filter
        .set_default(Ok(planner_business_contracts::dto::AppliedFilter::default()));
    // Without a field, the fields of the view.
    v.filter_suggestions
        .set_default(Ok(planner_business_contracts::dto::FilterSuggestions {
            fields: planner_business_contracts::dto::FilterField::ALL.to_vec(),
            ..planner_business_contracts::dto::FilterSuggestions::default()
        }));

    let au = s.audit();
    au.project_audit.set_default(Ok(w.project_audit.clone()));
    au.platform_audit.set_default(Ok(w.platform_audit.clone()));
}

/// A request body that never yields a frame: a client that stops sending mid-body (P5).
pub struct PendingBody;

impl http_body::Body for PendingBody {
    type Data = Bytes;
    type Error = std::convert::Infallible;

    fn poll_frame(
        self: Pin<&mut Self>,
        _cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Self::Data>, Self::Error>>> {
        Poll::Pending
    }

    fn is_end_stream(&self) -> bool {
        false
    }

    fn size_hint(&self) -> SizeHint {
        SizeHint::with_exact(64)
    }
}

/// [`FakeServices`] whose session and token authentication complete after `delay` (tokio
/// time), for the P5 processing timer. Every other operation is the inner fake's.
pub struct SlowServices {
    /// The fakes; their Authentication unit is not used.
    pub inner: FakeServices,
    /// The delayed Authentication unit.
    pub authentication: SlowAuthentication,
}

impl SlowServices {
    /// Fakes scripted with [`script_all`] and an authentication delayed by `delay`.
    #[must_use]
    pub fn new(delay: Duration) -> Self {
        let world = World::new(crate::common::Variant::Typical);
        let inner = FakeServices::new();
        script_all(&inner, &world);
        let authentication = SlowAuthentication {
            inner: FakeAuthenticationService::new(),
            delay,
        };
        authentication
            .inner
            .authenticate_session
            .set_default(Ok(Some((session_caller(), world.caller.ctx.clone()))));
        authentication
            .inner
            .authenticate_token
            .set_default(Ok(token_caller(7)));
        Self {
            inner,
            authentication,
        }
    }
}

/// An Authentication unit whose `authenticate_session` and `authenticate_token` wait `delay`
/// before answering as the inner fake.
pub struct SlowAuthentication {
    /// The fake answering after the delay.
    pub inner: FakeAuthenticationService,
    /// The delay.
    pub delay: Duration,
}

impl IAuthenticationService for SlowAuthentication {
    fn authenticate_session(
        &self,
        session_cookie: Option<&str>,
    ) -> impl Future<Output = Result<Option<(Caller, CallerContext)>, BusinessError>> + Send {
        let answer = self.inner.authenticate_session(session_cookie);
        let delay = self.delay;
        async move {
            tokio::time::sleep(delay).await;
            answer.await
        }
    }

    fn authenticate_session_write(
        &self,
        session_cookie: Option<&str>,
        csrf_token: Option<&str>,
    ) -> impl Future<Output = Result<Option<(Caller, CallerContext)>, BusinessError>> + Send {
        self.inner
            .authenticate_session_write(session_cookie, csrf_token)
    }

    fn authenticate_token(
        &self,
        bearer: Option<&str>,
        device_id: Option<&str>,
    ) -> impl Future<Output = Result<Caller, BusinessError>> + Send {
        let answer = self.inner.authenticate_token(bearer, device_id);
        let delay = self.delay;
        async move {
            tokio::time::sleep(delay).await;
            answer.await
        }
    }

    fn login_result_device(
        &self,
        device_id: Option<&str>,
    ) -> impl Future<Output = Result<CliDeviceId, BusinessError>> + Send {
        self.inner.login_result_device(device_id)
    }

    fn logout(&self, caller: &Caller) -> impl Future<Output = Result<(), BusinessError>> + Send {
        self.inner.logout(caller)
    }

    fn list_tokens(
        &self,
        caller: &Caller,
        page: &PageInput,
    ) -> impl Future<Output = Result<ResultPage<TokenView>, BusinessError>> + Send {
        self.inner.list_tokens(caller, page)
    }

    fn revoke_token(
        &self,
        caller: &Caller,
        token_id: u32,
    ) -> impl Future<Output = Result<TokenView, BusinessError>> + Send {
        self.inner.revoke_token(caller, token_id)
    }

    fn authorize(
        &self,
        caller: &Caller,
        input: &AuthorizeInput,
    ) -> impl Future<Output = Result<AuthorizeOutcome, BusinessError>> + Send {
        self.inner.authorize(caller, input)
    }

    fn consent(
        &self,
        caller: &Caller,
        input: &AuthorizeInput,
    ) -> impl Future<Output = Result<ConsentOutcome, BusinessError>> + Send {
        self.inner.consent(caller, input)
    }

    fn exchange_code(
        &self,
        input: &CodeExchangeInput,
    ) -> impl Future<Output = Result<IssuedToken, BusinessError>> + Send {
        self.inner.exchange_code(input)
    }

    fn refresh(
        &self,
        input: &RefreshInput,
    ) -> impl Future<Output = Result<IssuedToken, BusinessError>> + Send {
        self.inner.refresh(input)
    }

    fn me(&self, caller: &Caller) -> impl Future<Output = Result<MeView, BusinessError>> + Send {
        self.inner.me(caller)
    }

    fn revoke_own_token(
        &self,
        caller: &Caller,
    ) -> impl Future<Output = Result<(), BusinessError>> + Send {
        self.inner.revoke_own_token(caller)
    }
}

impl IServices for SlowServices {
    type Projects = FakeProjectService;
    type Access = FakeAccessService;
    type Identity = FakeIdentityService;
    type Authentication = SlowAuthentication;
    type WorkItems = FakeWorkItemService;
    type Comments = FakeCommentService;
    type Tags = FakeTagService;
    type Sprints = FakeSprintService;
    type Releases = FakeReleaseService;
    type Boards = FakeBoardService;
    type Views = FakeViewService;
    type Audit = FakeAuditService;
    type Maintenance = FakeMaintenanceService;

    fn projects(&self) -> &Self::Projects {
        self.inner.projects()
    }
    fn access(&self) -> &Self::Access {
        self.inner.access()
    }
    fn identity(&self) -> &Self::Identity {
        self.inner.identity()
    }
    fn authentication(&self) -> &Self::Authentication {
        &self.authentication
    }
    fn work_items(&self) -> &Self::WorkItems {
        self.inner.work_items()
    }
    fn comments(&self) -> &Self::Comments {
        self.inner.comments()
    }
    fn tags(&self) -> &Self::Tags {
        self.inner.tags()
    }
    fn sprints(&self) -> &Self::Sprints {
        self.inner.sprints()
    }
    fn releases(&self) -> &Self::Releases {
        self.inner.releases()
    }
    fn boards(&self) -> &Self::Boards {
        self.inner.boards()
    }
    fn views(&self) -> &Self::Views {
        self.inner.views()
    }
    fn audit(&self) -> &Self::Audit {
        self.inner.audit()
    }
    fn maintenance(&self) -> &Self::Maintenance {
        self.inner.maintenance()
    }
}

/// Asserts the SE7 header on `response`.
pub fn assert_csp(response: &Resp, what: &str) {
    assert_eq!(
        response.header("content-security-policy"),
        Some(CSP),
        "{what}"
    );
}

/// Asserts that `response` carries no `Cache-Control: no-store`.
pub fn assert_no_store_absent(response: &Resp, what: &str) {
    assert!(
        !response
            .headers_all("cache-control")
            .iter()
            .any(|value| value.to_ascii_lowercase().contains("no-store")),
        "{what}: Cache-Control no-store only on the login pages and the token endpoint"
    );
}

/// `Content-Type` of rendered templates.
pub const TEXT_HTML: &str = "text/html; charset=utf-8";
