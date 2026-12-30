//! Shared set-up of the rule suites (`rules_*.rs`; testing.md › Integration tests, Rules).
//!
//! [`Env::start`] runs a [`TestServer`] with raised rate limits (the suites send many requests
//! from one address and one token; rate limiting has its own tests) and creates the project
//! [`PROJECT`] through the Projects unit, with one user per role: an `owner`, a `member` and a
//! `viewer`, plus a platform administrator who holds no role in it. Each actor has a session and
//! its session [`Caller`], so a rule test calls the built `IServices` as the WEBSITE does
//! (device `GUI`), or the WEB API with a token where the case is about the interface.
//!
//! Time-dependent cases use the real UTC date ([`today`], [`days_from_today`]) and backdated
//! rows, never a controlled clock (T10).

#![allow(dead_code, reason = "each rule suite uses a part of the support")]

use planner_testkit::clock::now;
use std::fmt::Debug;
use std::num::NonZeroU32;

use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{
    NewMemberInput, NewWorkItemInput, PlanningListInput, UserInput, WorkItemDetail, WorkItemPatch,
};
use planner_business_contracts::error::{BusinessError, Code, FieldCode};
use planner_business_contracts::services::access::IAccessService;
use planner_business_contracts::services::audit::IAuditService;
use planner_business_contracts::services::registry::IServices;
use planner_business_contracts::services::work_items::IWorkItemService;
use planner_domain::time::UtcDateTime;
use planner_testkit::SetOptions;

use crate::support::{NewUser, SessionFixture, TestServer, TokenFixture};

/// The project every rule suite works in.
pub const PROJECT: &str = "p";

/// One user of the fixture: id, session and the session's `Caller` (device `GUI`).
pub struct Actor {
    /// `users.id`.
    pub id: u32,
    /// A session of the user.
    pub session: SessionFixture,
    /// The `Caller` of that session.
    pub caller: Caller,
}

/// A running server with the project [`PROJECT`] and one actor per role.
pub struct Env {
    /// The server.
    pub server: TestServer,
    /// A platform administrator with no role in [`PROJECT`].
    pub admin: Actor,
    /// The only `owner` of [`PROJECT`].
    pub owner: Actor,
    /// A `member` of [`PROJECT`].
    pub member: Actor,
    /// A `viewer` of [`PROJECT`].
    pub viewer: Actor,
}

impl Env {
    /// Starts a server and creates [`PROJECT`] with its owner, member and viewer.
    pub async fn start() -> Self {
        Self::start_over(SetOptions::default()).await
    }

    /// As [`Env::start`], over a database set for `options`.
    pub async fn start_over(options: SetOptions) -> Self {
        let configure = |config: &mut crate::config::Config| {
            let high = NonZeroU32::new(100_000).expect("non-zero");
            config.rate_limits.ip_rps = high;
            config.rate_limits.ip_burst = high;
            config.rate_limits.token_rps = high;
            config.rate_limits.token_burst = high;
            config.rate_limits.authfail_per_min = high;
            config.rate_limits.authfail_burst = high;
        };
        let server = TestServer::start_over(options, configure, |_| {}).await;
        let admin = actor(&server, NewUser::new("admin-1").admin()).await;
        let owner = actor(&server, named("owner-1", "Olga Owner")).await;
        let member = actor(&server, named("member-1", "Mario Member")).await;
        let viewer = actor(&server, named("viewer-1", "Vera Viewer")).await;
        server
            .create_project(&admin.session, PROJECT, &[owner.id])
            .await;
        let env = Self {
            server,
            admin,
            owner,
            member,
            viewer,
        };
        env.add_member(env.member.id, "member").await;
        env.add_member(env.viewer.id, "viewer").await;
        env
    }

    /// The built services.
    pub fn services(&self) -> &crate::container::AppServices {
        self.server.services()
    }

    /// Inserts an active user with a session and returns it as an [`Actor`].
    pub async fn actor(&self, user: NewUser) -> Actor {
        actor(&self.server, user).await
    }

    /// Gives `user_id` the `role` in [`PROJECT`], as its owner.
    ///
    /// # Panics
    ///
    /// Panics when the grant is refused.
    pub async fn add_member(&self, user_id: u32, role: &str) {
        let input = NewMemberInput {
            user: Some(UserInput::from(user_id)),
            role: Some(role.to_owned()),
        };
        self.services()
            .access()
            .add_member(&self.owner.caller, PROJECT, &input)
            .await
            .unwrap_or_else(|e| panic!("add member {user_id} as {role}: {e}"));
    }

    /// A token of `user_id`: it has the user's role in [`PROJECT`] (FR-AUTH-008).
    pub async fn token(&self, user_id: u32) -> TokenFixture {
        self.server.token(user_id).await
    }

    /// Creates a Work Item of `kind` as the member, with `parent`; returns its id.
    ///
    /// # Panics
    ///
    /// Panics when the creation is refused.
    pub async fn wi(&self, kind: &str, parent: Option<u32>) -> u32 {
        self.create(&self.member.caller, &new_wi(kind, parent))
            .await
            .unwrap_or_else(|e| panic!("create {kind}: {e}"))
    }

    /// Creates `input` as `caller`; returns the new id.
    pub async fn create(
        &self,
        caller: &Caller,
        input: &NewWorkItemInput,
    ) -> Result<u32, BusinessError> {
        self.services()
            .work_items()
            .create_work_item(caller, PROJECT, input)
            .await
            .map(|view| view.item.id.get())
    }

    /// Reads Work Item `id` as the member.
    ///
    /// # Panics
    ///
    /// Panics when the read is refused.
    pub async fn get(&self, id: u32) -> WorkItemDetail {
        self.services()
            .work_items()
            .get_work_item(&self.member.caller, PROJECT, id)
            .await
            .unwrap_or_else(|e| panic!("get work item {id}: {e}"))
    }

    /// Closes Work Item `id` as the member.
    pub async fn close(&self, id: u32) -> Result<WorkItemDetail, BusinessError> {
        self.services()
            .work_items()
            .close_work_item(&self.member.caller, PROJECT, id)
            .await
    }

    /// Reopens Work Item `id` as the member.
    pub async fn reopen(&self, id: u32) -> Result<WorkItemDetail, BusinessError> {
        self.services()
            .work_items()
            .reopen_work_item(&self.member.caller, PROJECT, id)
            .await
    }

    /// Updates Work Item `id` with `patch` as the member.
    pub async fn patch(
        &self,
        id: u32,
        patch: &WorkItemPatch,
    ) -> Result<WorkItemDetail, BusinessError> {
        self.services()
            .work_items()
            .update_work_item(&self.member.caller, PROJECT, id, patch)
            .await
    }

    /// Adds the blocking link `issue` blocks `blocked`, as the member.
    pub async fn block(&self, issue: u32, blocked: u32) -> Result<(), BusinessError> {
        self.services()
            .work_items()
            .add_blocking(&self.member.caller, PROJECT, issue, blocked)
            .await
    }

    /// Every entry of the project audit log, read by the administrator, in id order.
    pub async fn audit(&self) -> Vec<Entry> {
        let mut entries = Vec::new();
        let mut input = PlanningListInput::default();
        input.page.limit = Some("200".to_owned());
        input.page.order = Some("asc".to_owned());
        loop {
            let result = self
                .services()
                .audit()
                .project_audit(&self.admin.caller, PROJECT, &input)
                .await
                .unwrap_or_else(|e| panic!("read the project audit log: {e}"))
                .page;
            entries.extend(result.items.iter().map(|view| Entry {
                action: view.entry.action().as_str(),
                entity: view.entry.entity().as_str(),
                entityid: view.entry.entityid(),
                deviceid: view.entry.deviceid().as_str().to_owned(),
                user: view.entry.user().get(),
            }));
            if entries.len() >= result.total as usize {
                break;
            }
            assert!(
                !result.items.is_empty(),
                "a page before the total has items"
            );
            input.page.offset = Some(entries.len().to_string());
        }
        entries
    }

    /// Every entry of the central audit log, read by the administrator, in id order.
    pub async fn platform_audit(&self) -> Vec<Entry> {
        let mut entries = Vec::new();
        let mut input = PlanningListInput::default();
        input.page.limit = Some("200".to_owned());
        input.page.order = Some("asc".to_owned());
        loop {
            let result = self
                .services()
                .audit()
                .platform_audit(&self.admin.caller, &input)
                .await
                .unwrap_or_else(|e| panic!("read the central audit log: {e}"))
                .page;
            entries.extend(result.items.iter().map(|view| Entry {
                action: view.entry.action().as_str(),
                entity: view.entry.entity().as_str(),
                entityid: view.entry.entityid(),
                deviceid: view.entry.deviceid().as_str().to_owned(),
                user: view.entry.user().get(),
            }));
            if entries.len() >= result.total as usize {
                break;
            }
            assert!(
                !result.items.is_empty(),
                "a page before the total has items"
            );
            input.page.offset = Some(entries.len().to_string());
        }
        entries
    }

    /// The project audit entries appended after the first `since` ones.
    pub async fn audit_after(&self, since: usize) -> Vec<Entry> {
        self.audit().await.split_off(since)
    }

    /// Stops the server.
    pub async fn stop(self) {
        self.server.stop().await;
    }
}

/// One audit entry, reduced to the compared fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// `action`.
    pub action: &'static str,
    /// `entity`.
    pub entity: &'static str,
    /// `entityid`.
    pub entityid: u32,
    /// `deviceid`.
    pub deviceid: String,
    /// `user`.
    pub user: u32,
}

impl Entry {
    /// `(action, entity, entityid)`.
    #[must_use]
    pub fn key(&self) -> (&'static str, &'static str, u32) {
        (self.action, self.entity, self.entityid)
    }
}

/// `(action, entity, entityid)` of each entry, sorted, for order-free comparison.
#[must_use]
pub fn keys(entries: &[Entry]) -> Vec<(&'static str, &'static str, u32)> {
    let mut keys: Vec<_> = entries.iter().map(Entry::key).collect();
    keys.sort_unstable();
    keys
}

/// A user whose `name` and `displayname` are `display`.
#[must_use]
pub fn named(subject: &str, display: &str) -> NewUser {
    let mut user = NewUser::new(subject);
    user.name = Some(display.to_owned());
    user.displayname = Some(display.to_owned());
    user
}

async fn actor(server: &TestServer, user: NewUser) -> Actor {
    let id = server.insert_user(&user).await;
    let session = server.session(id).await;
    let caller = server.session_caller(&session).await;
    Actor {
        id,
        session,
        caller,
    }
}

/// A Work Item input of `kind` with a title, a description and `parent`.
#[must_use]
pub fn new_wi(kind: &str, parent: Option<u32>) -> NewWorkItemInput {
    NewWorkItemInput {
        kind: Some(kind.to_owned()),
        title: Some(format!("a {kind}")),
        desc: Some(format!("the {kind} description")),
        parent: parent.map(|id| id.to_string()),
        ..NewWorkItemInput::default()
    }
}

/// The refusal of `result`.
///
/// # Panics
///
/// Panics when `result` is a success.
#[track_caller]
pub fn refusal<T: Debug>(result: Result<T, BusinessError>) -> BusinessError {
    match result {
        Ok(value) => panic!("expected a refusal, got {value:?}"),
        Err(error) => error,
    }
}

/// Asserts that `result` is refused with `code`; returns the error.
#[track_caller]
pub fn assert_code<T: Debug>(result: Result<T, BusinessError>, code: Code) -> BusinessError {
    let error = refusal(result);
    assert_eq!(error.code(), code, "{error}");
    error
}

/// Asserts that `result` is refused with `VALIDATION_FAILED` holding the field error
/// `field`/`code`; returns the error.
#[track_caller]
pub fn assert_field<T: Debug>(
    result: Result<T, BusinessError>,
    field: &str,
    code: FieldCode,
) -> BusinessError {
    let error = assert_code(result, Code::ValidationFailed);
    assert!(
        error
            .errors()
            .iter()
            .any(|e| e.field == field && e.code == code),
        "expected {field} {code}: {error} {:?}",
        error.errors()
    );
    error
}

/// The current UTC date, `YYYY-MM-DD`.
#[must_use]
pub fn today() -> String {
    days_from_today(0)
}

/// The UTC date `days` days from the current one (negative: in the past), `YYYY-MM-DD`.
#[must_use]
pub fn days_from_today(days: i32) -> String {
    let mut date = now().get().date();
    for _ in 0..days.unsigned_abs() {
        date = if days > 0 {
            date.next_day().expect("a representable date")
        } else {
            date.previous_day().expect("a representable date")
        };
    }
    date.to_string()
}

/// Whether `closeddt` (a domain date-time) lies within `[before, after]`.
#[must_use]
pub fn within(value: UtcDateTime, before: UtcDateTime, after: UtcDateTime) -> bool {
    before <= value && value <= after
}

/// The JSON body of `response`, with its status.
pub async fn json(
    response: crate::support::Response,
) -> (crate::support::StatusCode, serde_json::Value) {
    let status = response.status();
    let text = response.text().await.expect("response body");
    let value = if text.is_empty() {
        serde_json::Value::Null
    } else {
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("JSON body ({e}): {text}"))
    };
    (status, value)
}

/// Asserts that a problem-details body carries `status` and `code`.
#[track_caller]
pub fn assert_problem(
    status: crate::support::StatusCode,
    body: &serde_json::Value,
    expected: u16,
    code: &str,
) {
    assert_eq!(status.as_u16(), expected, "{body}");
    assert_eq!(body["code"], code, "{body}");
}
