//! Tests of the internal components of planner-business (task #176): the transaction runner
//! (L4 retry, LA22 mapping), the effective permission and its check (security.md
//! Authorisation), the refusal mapping, the closing rules, card maintenance positions, input
//! validation, the audit writer (L5), the actor checks, the outputs and photo processing.
//!
//! Every test runs without a database, over the planner-testkit fakes and the controlled clock
//! bound to `IClock` (LA16, LA24; testing.md › Layer tests: Business).

mod support;

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use planner_business::internal::actor;
use planner_business::internal::audit_writer::AuditWriter;
use planner_business::internal::cards::{MAX_POSITION, first_position, target_columns};
use planner_business::internal::constraints::{self, Table};
use planner_business::internal::input::{
    Fields, card_page_request, list_order, page_limit, page_request, parse_date_time, project_path,
    user_path,
};
use planner_business::internal::outputs::{admin_user_view, profile_view, user_card, user_ref};
use planner_business::internal::permission::{
    CallerKind, Level, Need, PermissionCheck, effective_permission,
};
use planner_business::internal::photo;
use planner_business::internal::refusal::{entity_refusal, require_session};
use planner_business::internal::tx_runner::{MAX_RETRIES, OpError, TxRunner, map_data_error};
use planner_business_contracts::dto::{
    CardPageInput, ListOrder, NewWorkItemInput, PageInput, WorkItemPatch,
};
use planner_business_contracts::error::{BusinessError, Code, ErrorKind, FieldCode, FieldError};
use planner_business_contracts::services::releases::IReleaseService as _;
use planner_business_contracts::services::sprints::ISprintService as _;
use planner_business_contracts::services::work_items::IWorkItemService as _;
use planner_data::capabilities::{CentralScope, ICreateRepository, IReadRepository};
use planner_data::error::{DataError, ForeignKeyKind};
use planner_data::page::{Order, PageRequest};
use planner_domain::entities::{Board, EntityError, NewUser, User};
use planner_domain::enums::{
    AuditAction, PlatformAuditEntity, ProjectAuditEntity, Role, SprintState, WorkItemKind,
};
use planner_domain::ids::{BoardColumnId, BoardId, TagId, UserId};
use planner_domain::time::UtcDate;
use planner_domain::values::{DeviceId, IdpSubject, Name200, ProjectName};
use planner_testkit::fakes::FakeBackend;
use support::*;

// =============================================================================================
// Transaction runner (L4, LA22, DA7)
// =============================================================================================

/// An operation that inserts a user in its transaction and then fails with the next error of
/// `errors` (or succeeds when none is left); counts its attempts.
type OpFuture = std::pin::Pin<
    Box<dyn Future<Output = (planner_testkit::fakes::FakeTx, Result<u32, OpError>)> + Send>,
>;

fn failing_op(
    w: &World,
    attempts: &Arc<AtomicU32>,
    errors: Vec<fn() -> OpError>,
) -> impl FnMut(planner_testkit::fakes::FakeTx) -> OpFuture {
    let users = w.users.clone();
    let attempts = Arc::clone(attempts);
    move |mut tx| {
        let users = users.clone();
        let n = attempts.fetch_add(1, Ordering::SeqCst);
        let error = errors.get(n as usize).copied();
        Box::pin(async move {
            let new = NewUser::from_idp(
                IdpSubject::new(&format!("tx-{n}")).expect("valid sub"),
                None,
                None,
                false,
            );
            users
                .create(Some(&mut tx), &CentralScope, &new)
                .await
                .expect("insert in tx");
            let result = match error {
                Some(make) => Err(make()),
                None => Ok(n),
            };
            (tx, result)
        })
    }
}

async fn user_count(w: &World) -> usize {
    let mut n = 0;
    for id in 1..=10 {
        if w.users
            .exists(None, &CentralScope, &UserId::new(id).expect("id"))
            .await
            .expect("exists")
        {
            n += 1;
        }
    }
    n
}

fn retryable() -> OpError {
    OpError::Data {
        error: DataError::Retryable,
        table: None,
    }
}

/// An `IDataSource` that counts its calls and delegates to the testkit's `FakeDataSource`.
#[derive(Debug, Default)]
struct Counts {
    begin: AtomicU32,
    commit: AtomicU32,
    rollback: AtomicU32,
}

struct CountingSource {
    inner: planner_testkit::fakes::FakeDataSource,
    counts: Arc<Counts>,
}

impl planner_data::source::IDataSource<FakeBackend> for CountingSource {
    async fn begin(&self) -> Result<planner_testkit::fakes::FakeTx, DataError> {
        self.counts.begin.fetch_add(1, Ordering::SeqCst);
        self.inner.begin().await
    }

    async fn begin_read_committed(&self) -> Result<planner_testkit::fakes::FakeTx, DataError> {
        self.counts.begin.fetch_add(1, Ordering::SeqCst);
        self.inner.begin_read_committed().await
    }

    async fn commit(&self, tx: planner_testkit::fakes::FakeTx) -> Result<(), DataError> {
        self.counts.commit.fetch_add(1, Ordering::SeqCst);
        self.inner.commit(tx).await
    }

    async fn rollback(&self, tx: planner_testkit::fakes::FakeTx) -> Result<(), DataError> {
        self.counts.rollback.fetch_add(1, Ordering::SeqCst);
        self.inner.rollback(tx).await
    }

    async fn ping(&self) -> Result<(), DataError> {
        self.inner.ping().await
    }

    async fn close(&self) {
        self.inner.close().await;
    }
}

#[tokio::test(start_paused = true)]
async fn l4_retryable_operation_is_retried_three_times_with_rollback_then_retry_exhausted() {
    use planner_data::source::IDataSource as _;
    let w = World::new();
    let counts = Arc::new(Counts::default());
    let source = CountingSource {
        inner: w.source.clone(),
        counts: Arc::clone(&counts),
    };
    let attempts = Arc::new(AtomicU32::new(0));
    let op = failing_op(&w, &attempts, vec![retryable; 4]);
    let started = tokio::time::Instant::now();
    let result = TxRunner::<FakeBackend, _>::new(&source).run(op).await;
    let error = assert_code(result, Code::RetryExhausted);
    assert_eq!(error.kind(), ErrorKind::Unavailable);
    // One first attempt and MAX_RETRIES (3) retries, every one rolled back, none committed.
    assert_eq!(MAX_RETRIES, 3);
    assert_eq!(attempts.load(Ordering::SeqCst), 4);
    assert_eq!(counts.begin.load(Ordering::SeqCst), 4);
    assert_eq!(counts.rollback.load(Ordering::SeqCst), 4);
    assert_eq!(counts.commit.load(Ordering::SeqCst), 0);
    assert_eq!(user_count(&w).await, 0, "every attempt was rolled back");
    // The delays before retries 1–3 are at most 10, 40 and 160 ms (L4 full jitter).
    assert!(started.elapsed() <= std::time::Duration::from_millis(210));
    assert!(source.ping().await.is_ok());
}

#[tokio::test(start_paused = true)]
async fn l4_retryable_operation_succeeds_on_a_retry_and_commits_once() {
    let w = World::new();
    let attempts = Arc::new(AtomicU32::new(0));
    let op = failing_op(&w, &attempts, vec![retryable, retryable]);
    let value = TxRunner::<FakeBackend, _>::new(&w.source)
        .run(op)
        .await
        .expect("third attempt commits");
    assert_eq!(value, 2);
    assert_eq!(attempts.load(Ordering::SeqCst), 3);
    assert_eq!(
        user_count(&w).await,
        1,
        "only the committed attempt is kept"
    );
}

#[tokio::test(start_paused = true)]
async fn l4_retryable_from_begin_and_commit_is_retried() {
    let w = World::new();
    w.source.fail_next(DataError::Retryable); // `begin` of the first attempt
    let attempts = Arc::new(AtomicU32::new(0));
    let mut op = failing_op(&w, &attempts, vec![]);
    let source = w.source.clone();
    let seen = Arc::clone(&attempts);
    let wrapped = move |tx| {
        if seen.load(Ordering::SeqCst) == 0 {
            // The next data-source call after this first run is its `commit`: make it fail.
            source.fail_next(DataError::Retryable);
        }
        op(tx)
    };
    let value = TxRunner::<FakeBackend, _>::new(&w.source)
        .run(wrapped)
        .await
        .expect("succeeds after the retries");
    // begin failure (no run), run 0 with a failed commit, run 1 committed.
    assert_eq!(value, 1);
    assert_eq!(user_count(&w).await, 1);
}

#[tokio::test(start_paused = true)]
async fn la22_pool_exhausted_maps_to_pool_exhausted_without_retry() {
    let w = World::new();
    let attempts = Arc::new(AtomicU32::new(0));
    let op = failing_op(
        &w,
        &attempts,
        vec![|| OpError::Data {
            error: DataError::PoolExhausted,
            table: None,
        }],
    );
    let error = assert_code(
        TxRunner::<FakeBackend, _>::new(&w.source).run(op).await,
        Code::PoolExhausted,
    );
    assert_eq!(error.kind(), ErrorKind::Unavailable);
    assert_eq!(attempts.load(Ordering::SeqCst), 1);
    assert_eq!(user_count(&w).await, 0);
}

#[tokio::test(start_paused = true)]
async fn la22_id_space_exhausted_maps_to_id_space_exhausted() {
    let w = World::new();
    let attempts = Arc::new(AtomicU32::new(0));
    let op = failing_op(
        &w,
        &attempts,
        vec![|| {
            OpError::data(
                DataError::IdSpaceExhausted { table: "users" },
                Table::Central(constraints::central::Table::Users),
            )
        }],
    );
    let error = assert_code(
        TxRunner::<FakeBackend, _>::new(&w.source).run(op).await,
        Code::IdSpaceExhausted,
    );
    assert_eq!(error.kind(), ErrorKind::Internal);
    assert_eq!(error.detail(), "No id is left for a new user.");
    assert_eq!(error.requirement(), None);
    assert_eq!(attempts.load(Ordering::SeqCst), 1);
}

#[tokio::test(start_paused = true)]
async fn la22_invalid_input_is_internal_with_one_error_event_naming_table_column_rule() {
    let w = World::new();
    let (capture, _guard) = capture();
    let attempts = Arc::new(AtomicU32::new(0));
    let op = failing_op(
        &w,
        &attempts,
        vec![|| {
            OpError::data(
                DataError::InvalidInput {
                    table: "users",
                    column: "displayname",
                    rule: "length 1..200",
                },
                Table::Central(constraints::central::Table::Users),
            )
        }],
    );
    assert_code(
        TxRunner::<FakeBackend, _>::new(&w.source).run(op).await,
        Code::Internal,
    );
    let errors = capture.errors();
    assert_eq!(errors.len(), 1, "{errors:?}");
    let text = &errors[0].text;
    assert!(
        text.contains("table=users")
            && text.contains("column=displayname")
            && text.contains("rule=length 1..200"),
        "{text}"
    );
    assert_eq!(user_count(&w).await, 0);
}

#[tokio::test(start_paused = true)]
async fn la22_check_violation_is_internal_with_one_error_event_naming_the_constraint() {
    let w = World::new();
    let (capture, _guard) = capture();
    let attempts = Arc::new(AtomicU32::new(0));
    let op = failing_op(
        &w,
        &attempts,
        vec![|| {
            OpError::data(
                DataError::CheckViolation {
                    constraint: "ck_sprints_dates",
                },
                Table::Project(constraints::project::Table::Sprints),
            )
        }],
    );
    assert_code(
        TxRunner::<FakeBackend, _>::new(&w.source).run(op).await,
        Code::Internal,
    );
    let errors = capture.errors();
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(
        errors[0].text.contains("constraint=ck_sprints_dates"),
        "{errors:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn la22_other_is_internal_with_one_error_event_naming_the_driver_error() {
    let w = World::new();
    let (capture, _guard) = capture();
    let attempts = Arc::new(AtomicU32::new(0));
    let op = failing_op(
        &w,
        &attempts,
        vec![|| OpError::Data {
            error: DataError::Other("socket closed".into()),
            table: None,
        }],
    );
    assert_code(
        TxRunner::<FakeBackend, _>::new(&w.source).run(op).await,
        Code::Internal,
    );
    let errors = capture.errors();
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].text.contains("socket closed"), "{errors:?}");
}

#[tokio::test(start_paused = true)]
async fn la22_refusal_rolls_back_and_is_returned_as_is() {
    let w = World::new();
    let attempts = Arc::new(AtomicU32::new(0));
    let op = failing_op(
        &w,
        &attempts,
        vec![|| OpError::Refused(planner_business::internal::refusal::forbidden())],
    );
    assert_code(
        TxRunner::<FakeBackend, _>::new(&w.source).run(op).await,
        Code::Forbidden,
    );
    assert_eq!(attempts.load(Ordering::SeqCst), 1);
    assert_eq!(
        user_count(&w).await,
        0,
        "the refused operation was rolled back"
    );
}

#[test]
fn la22_constraint_mapping_by_table_of_the_repository() {
    use constraints::project::Table as P;
    // UniqueViolation: the business-rule code of the constraint, keyed by table (PRIMARY too).
    let e = map_data_error(
        DataError::UniqueViolation {
            constraint: "PRIMARY",
        },
        Some(Table::Project(P::WorkItemTags)),
    );
    assert_eq!(
        (e.code(), e.requirement(), e.kind()),
        (
            Code::TagAlreadyApplied,
            Some("FR-TAG-006"),
            ErrorKind::Conflict
        )
    );
    let e = map_data_error(
        DataError::UniqueViolation {
            constraint: "PRIMARY",
        },
        Some(Table::Project(P::Blockings)),
    );
    assert_eq!(
        (e.code(), e.requirement()),
        (Code::WiLinkExists, Some("FR-WI-017"))
    );
    let e = map_data_error(
        DataError::UniqueViolation {
            constraint: "uq_sprints_one_active",
        },
        Some(Table::Project(P::Sprints)),
    );
    assert_eq!(
        (e.code(), e.requirement()),
        (Code::SprAlreadyActive, Some("FR-SPR-008"))
    );
    // ForeignKeyViolation Referenced: the code of the foreign key, else IN_USE.
    let e = map_data_error(
        DataError::ForeignKeyViolation {
            constraint: "fk_work_items_sprint",
            kind: ForeignKeyKind::Referenced,
        },
        Some(Table::Project(P::Sprints)),
    );
    assert_eq!(
        (e.code(), e.requirement()),
        (Code::SprHasItems, Some("FR-SPR-021"))
    );
    let e = map_data_error(
        DataError::ForeignKeyViolation {
            constraint: "fk_work_items_release",
            kind: ForeignKeyKind::Referenced,
        },
        Some(Table::Project(P::Releases)),
    );
    assert_eq!(
        (e.code(), e.requirement()),
        (Code::RelHasItems, Some("FR-REL-016"))
    );
    let e = map_data_error(
        DataError::ForeignKeyViolation {
            constraint: "fk_comments_work_item",
            kind: ForeignKeyKind::Referenced,
        },
        Some(Table::Project(P::WorkItems)),
    );
    assert_eq!(e.code(), Code::InUse);
    // ForeignKeyViolation Missing: REFERENCE_NOT_FOUND.
    let e = map_data_error(
        DataError::ForeignKeyViolation {
            constraint: "fk_work_items_parent",
            kind: ForeignKeyKind::Missing,
        },
        Some(Table::Project(P::WorkItems)),
    );
    assert_eq!(e.code(), Code::ReferenceNotFound);
    // A constraint the mapping does not know, or one without a table, is a defect.
    let e = map_data_error(
        DataError::UniqueViolation {
            constraint: "uq_nothing",
        },
        Some(Table::Project(P::Tags)),
    );
    assert_eq!(e.code(), Code::Internal);
    let e = map_data_error(
        DataError::UniqueViolation {
            constraint: "PRIMARY",
        },
        None,
    );
    assert_eq!(e.code(), Code::Internal);
    // NotFound reaching the runner is a defect.
    assert_eq!(
        map_data_error(DataError::NotFound, None).code(),
        Code::Internal
    );
}

/// W16, FR-PLT-010 (web-api.md Constraint refusal details): each business-rule code of the
/// constraint mapping carries its own `detail`; the generic codes keep theirs.
#[test]
fn w16_constraint_refusals_carry_the_detail_of_their_code() {
    use constraints::central::Table as C;
    use constraints::project::Table as P;
    use planner_business::internal::tx_runner::constraint_detail;
    let table = [
        (
            Code::AccAlreadyMember,
            "The user already holds a role in this project.",
        ),
        (
            Code::SprAlreadyActive,
            "Another Sprint of this project is already active; close it before activating this one.",
        ),
        (
            Code::SprNameTaken,
            "Another Sprint of this project already has this name (letter case and accents are ignored).",
        ),
        (
            Code::SprHasItems,
            "Work Items are assigned to this Sprint, so it cannot be deleted; unassign them first.",
        ),
        (
            Code::RelNameTaken,
            "Another Release of this project already has this name (letter case and accents are ignored).",
        ),
        (
            Code::RelHasItems,
            "Work Items are assigned to this Release, so it cannot be deleted; unassign them first.",
        ),
        (
            Code::WiLinkExists,
            "The Issue already blocks this Work Item.",
        ),
        (
            Code::TagDuplicate,
            "Another tag of this project already has this name and value.",
        ),
        (
            Code::TagAlreadyApplied,
            "The Work Item already has this tag.",
        ),
        (
            Code::KbnNameTaken,
            "Another board of this project already has this name (letter case and accents are ignored).",
        ),
        (
            Code::KbnDuplicateColumn,
            "The board already has a column for that tag.",
        ),
        (Code::Duplicate, "A row with the same key already exists."),
        (Code::InUse, "The row is still referenced."),
        (Code::ReferenceNotFound, "A referenced row does not exist."),
    ];
    for (code, detail) in table {
        assert_eq!(constraint_detail(code), Some(detail), "{code}");
    }
    assert_eq!(constraint_detail(Code::ClsOpenChildren), None);
    // Through the mapping: the code's own text, never the shared fallback.
    let cases = [
        (
            DataError::UniqueViolation {
                constraint: "PRIMARY",
            },
            Table::Project(P::Blockings),
            Code::WiLinkExists,
        ),
        (
            DataError::UniqueViolation {
                constraint: "uq_sprints_one_active",
            },
            Table::Project(P::Sprints),
            Code::SprAlreadyActive,
        ),
        (
            DataError::ForeignKeyViolation {
                constraint: "fk_work_items_sprint",
                kind: ForeignKeyKind::Referenced,
            },
            Table::Project(P::Sprints),
            Code::SprHasItems,
        ),
        (
            DataError::UniqueViolation {
                constraint: "uq_project_roles",
            },
            Table::Central(C::ProjectRoles),
            Code::AccAlreadyMember,
        ),
    ];
    for (error, table, code) in cases {
        let e = map_data_error(error, Some(table));
        assert_eq!(e.code(), code);
        assert_eq!(Some(e.detail()), constraint_detail(code), "{code}");
        assert_ne!(e.detail(), "The change conflicts with an existing row.");
    }
}

// =============================================================================================
// Effective permission (security.md Authorisation; FR-ACC-002…006, FR-AUTH-008/046, BR-ACC-003)
// =============================================================================================

const ROLES: [Option<Role>; 4] = [
    Some(Role::Owner),
    Some(Role::Member),
    Some(Role::Viewer),
    None,
];

#[test]
fn security_authorisation_session_administrator_has_every_right_with_any_role_br_acc_003() {
    for role in ROLES {
        let p = effective_permission(CallerKind::Session, true, role);
        assert_eq!(p.level(), Some(Level::ReadWrite), "{role:?}");
        assert!(p.is_owner(), "{role:?}");
        for need in [Need::Read, Need::Write, Need::OwnerRead, Need::OwnerWrite] {
            assert!(p.allows(need), "{role:?} {need:?}");
        }
    }
}

#[test]
fn security_authorisation_session_non_admin_has_the_role_rights_fr_acc_002_to_006() {
    let owner = effective_permission(CallerKind::Session, false, Some(Role::Owner));
    assert!(owner.allows(Need::OwnerWrite) && owner.allows(Need::OwnerRead));
    assert!(owner.allows(Need::Write) && owner.allows(Need::Read));

    let member = effective_permission(CallerKind::Session, false, Some(Role::Member));
    assert!(member.allows(Need::Write) && member.allows(Need::Read));
    assert!(!member.allows(Need::OwnerWrite) && !member.allows(Need::OwnerRead));

    let viewer = effective_permission(CallerKind::Session, false, Some(Role::Viewer));
    assert_eq!(viewer.level(), Some(Level::Read));
    assert!(viewer.allows(Need::Read));
    assert!(!viewer.allows(Need::Write) && !viewer.allows(Need::OwnerRead));

    // FR-ACC-024 (W18): no role is a role refusal naming no role, not NOT_FOUND.
    let none = effective_permission(CallerKind::Session, false, None);
    assert!(!none.can_read());
    assert_role_refusal(none.require(Need::Read), None, Role::Viewer);
}

#[test]
fn security_authorisation_token_gives_exactly_the_role_fr_auth_008() {
    for admin in [false, true] {
        let p = effective_permission(CallerKind::Token, admin, Some(Role::Owner));
        assert!(p.allows(Need::OwnerWrite), "{admin}");
        let p = effective_permission(CallerKind::Token, admin, Some(Role::Member));
        assert!(
            p.allows(Need::Write) && !p.allows(Need::OwnerWrite),
            "{admin}"
        );
        assert_role_refusal(p.require(Need::OwnerRead), Some(Role::Member), Role::Owner);
        let p = effective_permission(CallerKind::Token, admin, Some(Role::Viewer));
        assert_eq!(p.level(), Some(Level::Read), "{admin}");
        assert_role_refusal(p.require(Need::Write), Some(Role::Viewer), Role::Member);
    }
}

#[test]
fn security_authorisation_token_without_role_has_no_access_administrators_included_fr_auth_046() {
    for admin in [true, false] {
        let p = effective_permission(CallerKind::Token, admin, None);
        assert!(!p.can_read(), "{admin}");
        // FR-ACC-024 (OQ-117): 403 naming no role, also for an administrator.
        assert_role_refusal(p.require(Need::Read), None, Role::Viewer);
        assert_role_refusal(p.require(Need::Write), None, Role::Member);
    }
    // On the WEBSITE an administrator without a role holds every right (BR-ACC-003).
    assert!(effective_permission(CallerKind::Session, true, None).allows(Need::OwnerWrite));
}

/// W18, web-api.md Role refusals: `require` refuses an unmet need with FORBIDDEN, FR-ACC-024,
/// naming the caller's role or none and the least role of the need: **R** `viewer`, **W**
/// `member`, the owner's needs `owner`; a role that satisfies the need is never refused.
#[test]
fn security_authorisation_require_is_a_role_refusal_naming_the_least_role_fr_acc_024() {
    let needs = [
        (Need::Read, Role::Viewer),
        (Need::Write, Role::Member),
        (Need::OwnerRead, Role::Owner),
        (Need::OwnerWrite, Role::Owner),
    ];
    for kind in [CallerKind::Session, CallerKind::Token] {
        for role in ROLES {
            let p = effective_permission(kind, false, role);
            for (need, least) in needs {
                assert_eq!(need.required_role(), least);
                if p.allows(need) {
                    assert!(p.require(need).is_ok(), "{kind:?} {role:?} {need:?}");
                } else {
                    assert_role_refusal(p.require(need), role, least);
                }
            }
        }
    }
    let viewer = effective_permission(CallerKind::Session, false, Some(Role::Viewer));
    assert_role_refusal(
        viewer.require(Need::OwnerWrite),
        Some(Role::Viewer),
        Role::Owner,
    );
}

#[test]
fn fr_cmt_006_007_010_comment_change_rights() {
    let member = effective_permission(CallerKind::Session, false, Some(Role::Member));
    assert!(member.allows_comment_change(true));
    assert!(!member.allows_comment_change(false));
    let owner = effective_permission(CallerKind::Session, false, Some(Role::Owner));
    assert!(owner.allows_comment_change(false));
    // FR-CMT-010: an author demoted to viewer loses the author rights.
    let viewer = effective_permission(CallerKind::Session, false, Some(Role::Viewer));
    assert!(!viewer.allows_comment_change(true));
    // FR-ACC-024: `member` for the author, `owner` otherwise.
    assert_role_refusal(
        viewer.require_comment_change(true),
        Some(Role::Viewer),
        Role::Member,
    );
    assert_role_refusal(
        member.require_comment_change(false),
        Some(Role::Member),
        Role::Owner,
    );
    let none = effective_permission(CallerKind::Session, false, None);
    assert_role_refusal(none.require_comment_change(true), None, Role::Member);
    assert_role_refusal(none.require_comment_change(false), None, Role::Owner);
    let admin = effective_permission(CallerKind::Session, true, None);
    assert!(admin.allows_comment_change(false));
    // FR-AUTH-008: a token has its user's role: a viewer's token cannot change even its own
    // comment; a member's token can change the member's own comment.
    let viewer_token = effective_permission(CallerKind::Token, false, Some(Role::Viewer));
    assert!(!viewer_token.allows_comment_change(true));
    let member_token = effective_permission(CallerKind::Token, false, Some(Role::Member));
    assert!(member_token.allows_comment_change(true));
}

// --- the check against stored rows -----------------------------------------------------------

async fn check(p: &Proj, caller: &planner_business_contracts::caller::Caller, need: Need) -> Code {
    let users = p.w.users.clone();
    let projects = p.w.projects.clone();
    let roles = p.w.roles.clone();
    let tokens = p.w.tokens.clone();
    let clock = TestClock(p.w.clock.clone());
    let check = PermissionCheck::new(&projects, &users, &roles, &tokens, &clock);
    let name = ProjectName::new(p.name).expect("name");
    match check.check_read::<FakeBackend>(caller, &name, need).await {
        Ok(_) => Code::Internal, // stands for "granted" in these assertions
        Err(planner_business::internal::permission::CheckError::Refused(e)) => e.code(),
        Err(planner_business::internal::permission::CheckError::Data(e)) => {
            panic!("data error {e}")
        }
    }
}

const GRANTED: Code = Code::Internal;

#[tokio::test]
async fn permission_check_reads_role_admin_status_and_token_rows() {
    let p = Proj::new().await;
    assert_eq!(check(&p, &p.owner_c(), Need::OwnerWrite).await, GRANTED);
    assert_eq!(
        check(&p, &p.member_c(), Need::OwnerWrite).await,
        Code::Forbidden
    );
    assert_eq!(check(&p, &p.viewer_c(), Need::Write).await, Code::Forbidden);
    assert_eq!(check(&p, &p.admin_c(), Need::OwnerWrite).await, GRANTED);
    // W18: an existing active project where the caller holds no role is FORBIDDEN.
    assert_eq!(
        check(&p, &p.outsider_c(), Need::Read).await,
        Code::Forbidden
    );
    let token = p.token_c(p.viewer).await;
    assert_eq!(check(&p, &token, Need::Read).await, GRANTED);
    assert_eq!(check(&p, &token, Need::Write).await, Code::Forbidden);
    let token = p.token_c(p.member).await;
    assert_eq!(check(&p, &token, Need::Write).await, GRANTED);
    // FR-AUTH-046: an administrator's token without a role in the project.
    let token = p.token_c(p.admin).await;
    assert_eq!(check(&p, &token, Need::Read).await, Code::Forbidden);
}

#[tokio::test]
async fn permission_check_refuses_deactivated_acting_user_with_forbidden() {
    let p = Proj::new().await;
    p.w.deactivate(p.admin).await;
    assert_eq!(check(&p, &p.admin_c(), Need::Read).await, Code::Forbidden);
}

#[tokio::test]
async fn permission_check_refuses_a_project_not_active_with_not_found() {
    let p = Proj::new().await;
    let mut project = p.w.get_project(p.id).await;
    project.start_deletion().expect("deleting");
    planner_data::capabilities::IUpdateRepository::update(
        &p.w.projects,
        None,
        &CentralScope,
        &project,
    )
    .await
    .expect("update");
    assert_eq!(check(&p, &p.admin_c(), Need::Read).await, Code::NotFound);
}

#[tokio::test]
async fn permission_check_token_refusals_fr_auth_002_010_011_041() {
    let p = Proj::new().await;
    let id = p.w.token(p.member, "dev-1").await;
    // Device mismatch.
    let other = token_caller(p.member, id, "dev-2");
    assert_eq!(check(&p, &other, Need::Read).await, Code::DeviceMismatch);
    // Unknown token.
    let unknown = token_caller(
        p.member,
        planner_domain::ids::TokenId::new(999).expect("id"),
        "dev-1",
    );
    assert_eq!(check(&p, &unknown, Need::Read).await, Code::TokenInvalid);
    // The access credential expires exactly 8 h after its issue (FR-AUTH-002).
    let caller = token_caller(p.member, id, "dev-1");
    p.w.clock
        .advance(std::time::Duration::from_secs(8 * 3_600 - 1));
    assert_eq!(check(&p, &caller, Need::Read).await, GRANTED);
    p.w.clock.advance(std::time::Duration::from_secs(1));
    assert_eq!(check(&p, &caller, Need::Read).await, Code::TokenExpired);
    // Revoked.
    let id2 = p.w.token(p.member, "dev-1").await;
    let mut row =
        p.w.tokens
            .get(None, &CentralScope, &id2)
            .await
            .expect("get")
            .expect("token");
    row.revoke().expect("revoke");
    planner_data::capabilities::IUpdateRepository::update(&p.w.tokens, None, &CentralScope, &row)
        .await
        .expect("update");
    let caller2 = token_caller(p.member, id2, "dev-1");
    assert_eq!(check(&p, &caller2, Need::Read).await, Code::TokenRevoked);
}

// =============================================================================================
// Refusals: kind and code per domain refusal (web-api.md Business-rule codes, LA33)
// =============================================================================================

#[test]
#[allow(clippy::too_many_lines, reason = "one table row per domain refusal")]
fn entity_refusal_maps_each_rule_to_its_code_and_requirement() {
    let cases: Vec<(EntityError, Code, &str)> = vec![
        (
            EntityError::UserAlreadyDeactivated,
            Code::IdnAlreadyDeactivated,
            "FR-IDN-028",
        ),
        (
            EntityError::UserNotDeactivated,
            Code::IdnNotDeactivated,
            "FR-IDN-029",
        ),
        (
            EntityError::TokenAlreadyRevoked,
            Code::AuthAlreadyRevoked,
            "FR-AUTH-028",
        ),
        (
            EntityError::WorkItemParentNotAllowed {
                kind: WorkItemKind::Task,
                parent: WorkItemKind::Epic,
            },
            Code::WiParentNotAllowed,
            "FR-WI-016",
        ),
        (
            EntityError::WorkItemSprintNotAllowed(WorkItemKind::Epic),
            Code::SprKindNotAllowed,
            "FR-SPR-011",
        ),
        (
            EntityError::WorkItemReleaseNotAllowed(WorkItemKind::Issue),
            Code::RelKindNotAllowed,
            "FR-REL-007",
        ),
        (
            EntityError::WorkItemAlreadyClosed,
            Code::ClsAlreadyClosed,
            "FR-CLS-007",
        ),
        (
            EntityError::WorkItemNotClosed,
            Code::ClsNotClosed,
            "FR-CLS-008",
        ),
        (
            EntityError::BlockerNotIssue(WorkItemKind::Task),
            Code::WiBlockerNotIssue,
            "FR-WI-009",
        ),
        (EntityError::SelfBlock, Code::WiSelfBlock, "FR-WI-009"),
        (
            EntityError::SprintInvalidTransition {
                from: SprintState::Closed,
                to: SprintState::Active,
            },
            Code::SprInvalidTransition,
            "FR-SPR-007",
        ),
        (EntityError::SprintFrozen, Code::SprFrozen, "FR-SPR-022"),
        (
            EntityError::ReleaseAlreadyReleased,
            Code::RelFrozen,
            "FR-REL-019",
        ),
        (
            EntityError::BoardDuplicateTagColumn(TagId::new(1)),
            Code::KbnDuplicateColumn,
            "FR-KBN-020",
        ),
        (
            EntityError::BoardTooManyTagColumns,
            Code::KbnTooManyColumns,
            "FR-KBN-024",
        ),
    ];
    for (error, code, requirement) in cases {
        let e = entity_refusal(error);
        assert_eq!(
            (e.kind(), e.code(), e.requirement()),
            (ErrorKind::Conflict, code, Some(requirement))
        );
    }
    // Field-level variants.
    let e = entity_refusal(EntityError::SprintEndBeforeStart);
    assert_eq!(e.code(), Code::ValidationFailed);
    assert_eq!(
        (
            &*e.errors()[0].field,
            e.errors()[0].code,
            e.errors()[0].requirement
        ),
        ("enddt", FieldCode::EndBeforeStart, "FR-SPR-017")
    );
    let e = entity_refusal(EntityError::BoardOrderNotPermutation);
    assert_eq!(e.errors()[0].code, FieldCode::NotAPermutation);
    let e = entity_refusal(EntityError::BoardColumnIndexOutOfRange {
        index: 9,
        tag_columns: 1,
    });
    assert_eq!(e.errors()[0].code, FieldCode::OutOfRange);
    assert_eq!(
        entity_refusal(EntityError::BoardColumnNotOnBoard(BoardColumnId::new(3))).code(),
        Code::NotFound
    );
    let e = entity_refusal(EntityError::BoardFixedColumn(BoardColumnId::new(1)));
    assert_eq!(
        (
            &*e.errors()[0].field,
            e.errors()[0].code,
            e.errors()[0].requirement
        ),
        ("column", FieldCode::NotSettable, "FR-KBN-002")
    );
    // Variants only system code paths raise are defects.
    assert_eq!(
        entity_refusal(EntityError::TokenExpiryOutOfRange).code(),
        Code::Internal
    );
    assert_eq!(
        entity_refusal(EntityError::RefreshCredentialReplaced).code(),
        Code::Internal
    );
}

#[test]
fn fr_auth_017_require_session_refuses_a_token_caller_with_forbidden() {
    let token = token_caller(
        UserId::new(1).expect("id"),
        planner_domain::ids::TokenId::new(1).expect("id"),
        "dev-1",
    );
    assert_code(require_session(&token), Code::Forbidden);
    assert!(require_session(&session(UserId::new(1).expect("id"))).is_ok());
}

// =============================================================================================
// Closing rules (BR-CLS-001/002, FR-CLS-002…008)
// =============================================================================================

#[tokio::test]
async fn br_cls_001_close_refused_with_open_children() {
    let p = Proj::new().await;
    let story = p.wi("userstory", "Story").await;
    let _task = p
        .wi_with("task", "Task", |i| i.parent = Some(story.to_string()))
        .await;
    let wi = p.w.work_items_unit();
    assert_rule(
        wi.close_work_item(&p.member_c(), p.name, story).await,
        Code::ClsOpenChildren,
        "BR-CLS-001",
    );
}

#[tokio::test]
async fn br_cls_002_close_refused_when_blocked_by_an_open_issue() {
    let p = Proj::new().await;
    let issue = p.wi("issue", "Issue").await;
    let task = p.wi("task", "Task").await;
    p.block(issue, task).await;
    let wi = p.w.work_items_unit();
    assert_rule(
        wi.close_work_item(&p.member_c(), p.name, task).await,
        Code::ClsBlockedByOpenIssue,
        "BR-CLS-002",
    );
    // A closed Issue no longer blocks the close.
    p.close(issue).await;
    wi.close_work_item(&p.member_c(), p.name, task)
        .await
        .expect("closes once the Issue is closed");
}

#[tokio::test]
async fn fr_cls_002_reopen_and_create_refused_under_a_closed_parent() {
    let p = Proj::new().await;
    let story = p.wi("userstory", "Story").await;
    let task = p
        .wi_with("task", "Task", |i| i.parent = Some(story.to_string()))
        .await;
    p.close(task).await;
    p.close(story).await;
    let wi = p.w.work_items_unit();
    assert_rule(
        wi.reopen_work_item(&p.member_c(), p.name, task).await,
        Code::ClsParentClosed,
        "FR-CLS-002",
    );
    let input = NewWorkItemInput {
        kind: Some("task".into()),
        title: Some("Late".into()),
        desc: Some("d".into()),
        parent: Some(story.to_string()),
        ..Default::default()
    };
    assert_rule(
        wi.create_work_item(&p.member_c(), p.name, &input).await,
        Code::ClsParentClosed,
        "FR-CLS-002",
    );
}

#[tokio::test]
async fn fr_cls_003_reopen_of_an_issue_blocking_a_closed_item_refused() {
    let p = Proj::new().await;
    let issue = p.wi("issue", "Issue").await;
    let task = p.wi("task", "Task").await;
    p.block(issue, task).await;
    p.close(issue).await;
    p.close(task).await;
    assert_rule(
        p.w.work_items_unit()
            .reopen_work_item(&p.member_c(), p.name, issue)
            .await,
        Code::ClsBlocksClosedItem,
        "FR-CLS-003",
    );
}

#[tokio::test]
async fn fr_cls_004_open_issue_cannot_block_a_closed_item() {
    let p = Proj::new().await;
    let issue = p.wi("issue", "Issue").await;
    let task = p.wi("task", "Task").await;
    p.close(task).await;
    assert_rule(
        p.w.work_items_unit()
            .add_blocking(&p.member_c(), p.name, issue, task)
            .await,
        Code::ClsLinkToClosedItem,
        "FR-CLS-004",
    );
}

#[tokio::test]
async fn fr_cls_005_open_item_cannot_get_a_closed_parent() {
    let p = Proj::new().await;
    let story = p.wi("userstory", "Story").await;
    p.close(story).await;
    let task = p.wi("task", "Task").await;
    let patch = WorkItemPatch {
        parent: Some(Some(story.to_string())),
        ..Default::default()
    };
    assert_rule(
        p.w.work_items_unit()
            .update_work_item(&p.member_c(), p.name, task, &patch)
            .await,
        Code::ClsNewParentClosed,
        "FR-CLS-005",
    );
}

#[tokio::test]
async fn fr_cls_006_reopen_refused_in_closed_sprint_or_released_release() {
    let p = Proj::new().await;
    let sprint = p.sprint("S1", "2026-06-01", "2026-06-14").await;
    let release = p.release("R1", None).await;
    let in_sprint = p
        .wi_with("task", "A", |i| i.sprint = Some(sprint.to_string()))
        .await;
    let in_release = p
        .wi_with("task", "B", |i| i.release = Some(release.to_string()))
        .await;
    p.close(in_sprint).await;
    p.close(in_release).await;
    let sprints = p.w.sprints_unit();
    sprints
        .activate_sprint(&p.member_c(), p.name, sprint)
        .await
        .expect("activate");
    sprints
        .close_sprint(&p.member_c(), p.name, sprint)
        .await
        .expect("close sprint");
    p.w.releases_unit()
        .release_release(
            &p.member_c(),
            p.name,
            release,
            &planner_business_contracts::dto::ReleaseInput {
                releaseddt: Some("2026-06-15".into()),
            },
        )
        .await
        .expect("release");
    let wi = p.w.work_items_unit();
    assert_rule(
        wi.reopen_work_item(&p.member_c(), p.name, in_sprint).await,
        Code::ClsReopenFrozen,
        "FR-CLS-006",
    );
    assert_rule(
        wi.reopen_work_item(&p.member_c(), p.name, in_release).await,
        Code::ClsReopenFrozen,
        "FR-CLS-006",
    );
}

#[tokio::test]
async fn fr_cls_007_008_close_twice_and_reopen_open_refused() {
    let p = Proj::new().await;
    let task = p.wi("task", "Task").await;
    let wi = p.w.work_items_unit();
    assert_rule(
        wi.reopen_work_item(&p.member_c(), p.name, task).await,
        Code::ClsNotClosed,
        "FR-CLS-008",
    );
    p.close(task).await;
    assert_rule(
        wi.close_work_item(&p.member_c(), p.name, task).await,
        Code::ClsAlreadyClosed,
        "FR-CLS-007",
    );
}

// =============================================================================================
// Card maintenance (data-integrity-and-concurrency.md Board card maintenance; FR-KBN-004…006,
// FR-KBN-021)
// =============================================================================================

#[test]
fn fr_kbn_021_entering_cards_take_max_position_plus_one() {
    assert_eq!(first_position(None, 1).expect("first"), 1);
    assert_eq!(first_position(Some(7), 1).expect("next"), 8);
    assert_eq!(first_position(Some(7), 3).expect("block"), 8);
    // The last position available is 4,294,967,295.
    assert_eq!(MAX_POSITION, 4_294_967_295);
    assert_eq!(
        first_position(Some(MAX_POSITION - 1), 1).expect("last"),
        MAX_POSITION
    );
}

#[test]
fn fr_kbn_021_position_past_4294967295_refused_kbn_position_exhausted() {
    let e = first_position(Some(MAX_POSITION), 1).expect_err("exhausted");
    assert_eq!(
        (e.code(), e.requirement(), e.kind()),
        (
            Code::KbnPositionExhausted,
            Some("FR-KBN-021"),
            ErrorKind::Conflict
        )
    );
    let e = first_position(Some(MAX_POSITION - 1), 2).expect_err("block exhausted");
    assert_eq!(e.code(), Code::KbnPositionExhausted);
}

fn board() -> Board {
    Board::restore(
        BoardId::new(1),
        Name200::new("Board").expect("name"),
        BoardColumnId::new(1),
        [
            (BoardColumnId::new(2), TagId::new(10), 1, None),
            (BoardColumnId::new(3), TagId::new(11), 2, None),
        ],
        BoardColumnId::new(4),
    )
    .expect("valid board")
}

#[test]
fn fr_kbn_004_to_006_target_columns() {
    let b = board();
    let ids = |v: Vec<BoardColumnId>| v.into_iter().map(BoardColumnId::get).collect::<Vec<_>>();
    // Closed: `closed` only (FR-KBN-006).
    let tags = [TagId::new(10)].into_iter().collect();
    assert_eq!(ids(target_columns(&b, true, &tags)), vec![4]);
    // Open with a column tag: each tag column it carries (FR-KBN-004).
    let tags = [TagId::new(10), TagId::new(11), TagId::new(12)]
        .into_iter()
        .collect();
    assert_eq!(ids(target_columns(&b, false, &tags)), vec![2, 3]);
    // Open with no column tag: `open` (FR-KBN-005).
    let tags = [TagId::new(12)].into_iter().collect();
    assert_eq!(ids(target_columns(&b, false, &tags)), vec![1]);
}

// =============================================================================================
// Input validation (web-api.md Pagination W3, Representation, Field-error codes; FR-PLT-006)
// =============================================================================================

/// The page request of `limit`, `offset` and `order` as text.
fn page(
    limit: Option<&str>,
    offset: Option<&str>,
    order: Option<&str>,
) -> Result<PageRequest, BusinessError> {
    page_request(&PageInput {
        limit: limit.map(str::to_owned),
        offset: offset.map(str::to_owned),
        page: None,
        order: order.map(str::to_owned),
    })
    .map(|asked| asked.request)
}

/// The order given comes back as read, for the addresses of the other pages, the spaces around it
/// aside; one that is not given is not made up (FR-PLT-034).
#[test]
fn the_order_given_is_part_of_the_page_asked_for() {
    for (order, given, applied) in [
        (None, None, Order::Asc),
        (Some("asc"), Some(ListOrder::Asc), Order::Asc),
        (Some("desc"), Some(ListOrder::Desc), Order::Desc),
        (Some(" desc\t"), Some(ListOrder::Desc), Order::Desc),
    ] {
        let asked = page_request(&PageInput {
            order: order.map(str::to_owned),
            ..PageInput::default()
        })
        .expect("accepted");
        assert_eq!((asked.given, asked.order), (given, applied), "{order:?}");
        assert_eq!(order.and_then(list_order), given, "{order:?}");
    }
    assert_eq!(list_order("DESC"), None);
}

#[test]
fn fr_plt_024_page_request_defaults_and_bounds() {
    let accepted = |limit, offset, order| {
        let request = page(limit, offset, order).expect("accepted");
        (request.limit, request.offset, request.order)
    };
    assert_eq!(accepted(None, None, None), (100, 0, Order::Asc));
    assert_eq!(
        accepted(Some("1"), Some("0"), Some("asc")),
        (1, 0, Order::Asc)
    );
    assert_eq!(
        accepted(Some("1000"), Some("7"), Some("desc")),
        (1_000, 7, Order::Desc)
    );
    // No upper limit: beyond 2^64 - 1 reads as 2^64 - 1.
    let max = u64::MAX.to_string();
    for offset in [max.as_str(), "18446744073709551616", &"9".repeat(30)] {
        assert_eq!(accepted(None, Some(offset), None).1, u64::MAX, "{offset}");
    }
}

/// FR-PLT-030, FR-PLT-040: a page starts after the pages of the limit applied that come before it.
#[test]
fn fr_plt_030_a_page_starts_by_the_limit_applied() {
    let start = |page, limit: Option<&str>, offset: Option<&str>| {
        let asked = page_request(&PageInput {
            limit: limit.map(str::to_owned),
            offset: offset.map(str::to_owned),
            page,
            order: None,
        })
        .expect("accepted");
        (asked.offset, asked.limit)
    };
    for (page, limit, want) in [
        (None, None, (0, 100)),
        (Some(1), None, (0, 100)),
        (Some(3), None, (200, 100)),
        (Some(3), Some("50"), (100, 50)),
        (Some(3), Some("1000"), (2_000, 1_000)),
        (Some(u32::MAX), Some("1"), (4_294_967_294, 1)),
        // Beyond 32 bits, without overflow.
        (Some(u32::MAX), Some("1000"), (4_294_967_294_000, 1_000)),
    ] {
        assert_eq!(start(page, limit, None), want, "{page:?} of {limit:?}");
    }
    let max = u64::MAX.to_string();
    assert_eq!(start(Some(2), None, Some(&max)), (u64::MAX, 100));
}

/// FR-PLT-033: the cards of a column have a default of their own, and the maximum of every list.
#[test]
fn fr_plt_033_the_limit_of_the_cards_of_a_column() {
    let cards = |limit: Option<&str>, offset: Option<&str>| {
        card_page_request(&CardPageInput {
            limit: limit.map(str::to_owned),
            offset: offset.map(str::to_owned),
            ..CardPageInput::default()
        })
        .map(|asked| (asked.limit, asked.offset))
    };
    assert_eq!(cards(None, None), Ok((50, 0)));
    assert_eq!(cards(None, Some("50")), Ok((50, 50)));
    assert_eq!(cards(Some("1000"), None), Ok((1_000, 0)));
    let error = assert_field(cards(Some("1001"), None), "limit", FieldCode::OutOfRange);
    assert_eq!(
        error.errors(),
        page(Some("1001"), None, None)
            .expect_err("refused")
            .errors(),
        "as for any other list"
    );
}

/// FR-PLT-024, FR-PLT-040: the page size of a parameter alone is read and refused as in a request.
#[test]
fn fr_plt_024_the_page_size_of_an_address() {
    assert_eq!(page_limit(None), Ok(None));
    for (text, limit) in [("1", 1), ("050", 50), ("100", 100), ("1000", 1_000)] {
        assert_eq!(page_limit(Some(text)), Ok(Some(limit)));
    }
    for text in ["0", "1001", "-1", "abc", "1.5", "", " 50"] {
        assert_eq!(
            page_limit(Some(text)).expect_err("refused").errors(),
            page(Some(text), None, None).expect_err("refused").errors(),
            "{text:?}"
        );
    }
}

#[test]
fn fr_plt_024_page_request_refusals_name_the_value() {
    use FieldCode::{Malformed, OutOfRange};
    for (field, text, code) in [
        ("limit", "0", OutOfRange),
        ("limit", "1001", OutOfRange),
        ("limit", "-1", OutOfRange),
        ("limit", "x", Malformed),
        ("limit", "1.5", Malformed),
        ("limit", "", Malformed),
        ("limit", "+5", Malformed),
        ("limit", " 5", Malformed),
        ("offset", "-1", OutOfRange),
        ("offset", "x", Malformed),
        ("offset", "", Malformed),
        ("offset", "-", Malformed),
    ] {
        let result = if field == "limit" {
            page(Some(text), None, None)
        } else {
            page(None, Some(text), None)
        };
        let error = assert_field(result, field, code);
        assert_eq!(
            error.errors(),
            [FieldError::new(field, code, "FR-PLT-024").with_value(text)]
        );
    }
    // Every refused parameter in one VALIDATION_FAILED.
    let error = page(Some("1001"), Some("-3"), Some("up")).expect_err("refused");
    assert_eq!(
        error.errors(),
        [
            FieldError::new("limit", OutOfRange, "FR-PLT-024").with_value("1001"),
            FieldError::new("offset", OutOfRange, "FR-PLT-024").with_value("-3"),
            FieldError::new("order", Malformed, "W3"),
        ]
    );
}

#[test]
fn representation_dates_and_date_times() {
    assert!(UtcDate::parse("2026-02-28").is_some());
    assert!(UtcDate::parse("2026-02-29").is_none(), "impossible date");
    assert!(UtcDate::parse("2026-2-28").is_none());
    assert!(parse_date_time("2026-06-15T10:00:00").is_some());
    assert!(parse_date_time("2026-06-15T10:00:00Z").is_some());
    assert!(
        parse_date_time("2026-06-15T10:00:00.5Z").is_none(),
        "fraction"
    );
    assert!(
        parse_date_time("2026-06-15T10:00:00+01:00").is_none(),
        "offset"
    );
    assert!(parse_date_time("2026-06-15T10:00:00ZZ").is_none());
}

#[test]
fn la22_fields_gather_every_refused_field_in_one_validation_failed() {
    let mut fields = Fields::new();
    assert_eq!(
        fields.date("planstart", Some("  "), "FR-WI-011"),
        None,
        "empty clears"
    );
    let _ = fields.date("planstart", Some("15/06/2026"), "FR-WI-011");
    let _ = fields.date_time("starteddt", Some("2026-06-15 10:00"), "FR-WI-012");
    let _ = fields.required_date("startdt", None, "FR-SPR-003", "FR-SPR-024");
    let _ = fields.required_date("enddt", Some(" "), "FR-SPR-003", "FR-SPR-024");
    let e = fields.finish().expect_err("refused");
    let got: Vec<_> = e
        .errors()
        .iter()
        .map(|f| (f.field.to_string(), f.code, f.requirement))
        .collect();
    assert_eq!(
        got,
        vec![
            ("planstart".into(), FieldCode::Malformed, "FR-WI-011"),
            ("starteddt".into(), FieldCode::Malformed, "FR-WI-012"),
            ("startdt".into(), FieldCode::Required, "FR-SPR-003"),
            ("enddt".into(), FieldCode::Required, "FR-PLT-006"),
        ]
    );
}

/// FR-PLT-037: every kind of date input accepts the dates of the constants, both included in full,
/// and refuses any other as `OUT_OF_RANGE`, stating them; an offset stays refused as before.
#[test]
fn fr_plt_037_every_date_input_accepts_the_same_dates() {
    use planner_business_contracts::error::{DateRange, FieldError};

    type Read = fn(&mut Fields, &str) -> bool;
    let dates: [(&str, Read); 3] = [
        ("date", |f, t| f.date("x", Some(t), "FR-X-001").is_some()),
        ("required_date", |f, t| {
            f.required_date("x", Some(t), "FR-X-001", "FR-X-001")
                .is_some()
        }),
        ("patch_date", |f, t| {
            f.patch_date("x", Some(&Some(t.to_owned())), "FR-X-001")
                .is_some()
        }),
    ];
    let date_times: [(&str, Read); 4] = [
        ("date_time", |f, t| {
            f.date_time("x", Some(t), "FR-X-001").is_some()
        }),
        ("patch_date_time", |f, t| {
            f.patch_date_time("x", Some(&Some(t.to_owned())), "FR-X-001")
                .is_some()
        }),
        ("date_time_ms", |f, t| {
            f.date_time_ms("x", Some(t), "FR-X-001").is_some()
        }),
        ("patch_date_time_ms", |f, t| {
            f.patch_date_time_ms("x", Some(&Some(t.to_owned())), "FR-X-001")
                .is_some()
        }),
    ];
    let outside = || {
        vec![
            FieldError::new("x", FieldCode::OutOfRange, "FR-PLT-037")
                .with_accepted(DateRange::ACCEPTED),
        ]
    };
    let malformed = |requirement| vec![FieldError::new("x", FieldCode::Malformed, requirement)];
    let check = |(kind, read): (&str, Read), text: &str, want: Vec<FieldError>| {
        let mut fields = Fields::new();
        assert_eq!(read(&mut fields, text), want.is_empty(), "{kind} {text}");
        let got = fields
            .finish()
            .map_or_else(|e| e.errors().to_vec(), |()| Vec::new());
        assert_eq!(got, want, "{kind} {text}");
    };
    for (date, want) in [
        ("0000-01-01", outside()),
        ("0026-12-01", outside()),
        ("0999-12-31", outside()),
        ("1000-01-01", Vec::new()),
        ("9999-12-31", Vec::new()),
        // What a date control of a browser sends for a year of more digits.
        ("10000-01-01", outside()),
        ("275760-09-13", outside()),
        ("10000-02-29", outside()),
        ("10000-02-30", malformed("FR-X-001")),
        ("02026-12-01", malformed("FR-X-001")),
        ("-0001-12-01", malformed("FR-X-001")),
    ] {
        for one in dates {
            check(one, date, want.clone());
        }
        for one in date_times {
            for time in ["T00:00:00Z", "T23:59:59"] {
                check(one, &format!("{date}{time}"), want.clone());
            }
        }
        for one in &date_times[2..] {
            check(*one, &format!("{date}T23:59:59.999Z"), want.clone());
        }
    }
    for one in &date_times[2..] {
        for text in ["1000-01-01T00:30:00+01:00", "9999-12-31T23:30:00-01:00"] {
            check(*one, text, malformed("FR-WI-026"));
        }
    }
}

/// FR-KBN-024: the refusal states the limit of the domain.
#[test]
fn fr_kbn_024_the_refusal_states_the_limit_applied() {
    use planner_domain::entities::{EntityError, MAX_TAG_COLUMNS};
    let refusal =
        planner_business::internal::refusal::entity_refusal(EntityError::BoardTooManyTagColumns);
    assert_eq!(refusal.code(), Code::KbnTooManyColumns);
    assert_eq!(
        refusal.detail(),
        format!("A board has at most {MAX_TAG_COLUMNS} tag columns.")
    );
}

/// FR-ACC-012, DM1: the subject of the first administrator is checked here, with the text that the
/// operator reads.
#[test]
fn fr_acc_012_the_first_administrator_is_checked_by_the_business_layer() {
    use planner_business::identity::first_admin_subject;
    const REASON: &str = "is not an OIDC subject (1-255 printable ASCII characters, no space at \
                          either end; DM1)";
    assert_eq!(
        first_admin_subject("0b9f6c1e").map(|s| s.as_str().to_owned()),
        Ok("0b9f6c1e".to_owned())
    );
    for text in ["", " a", "a ", "\u{e9}", &"x".repeat(256)] {
        assert_eq!(
            first_admin_subject(text).map_err(|reason| reason == REASON),
            Err(true),
            "{text:?}"
        );
    }
}

#[test]
fn status_mapping_invalid_path_names_are_not_found() {
    assert_code(project_path("Not A Name!"), Code::NotFound);
    assert_code(user_path(16_777_216), Code::NotFound);
    assert!(user_path(16_777_215).is_ok());
}

// =============================================================================================
// Audit writer (L5; FR-AUD-002, FR-AUD-005, FR-AUTH-015, BR-AUTH-001)
// =============================================================================================

#[test]
fn l5_entries_of_one_operation_share_one_createddt_and_the_session_device_is_gui() {
    let clock = TestClock(planner_testkit::ControlledClock::new(at(T0)));
    let user = UserId::new(4).expect("id");
    let mut writer = AuditWriter::for_caller(&session(user));
    assert!(writer.is_empty());
    writer.project(AuditAction::Create, ProjectAuditEntity::WorkItem, 1);
    writer.project_modify(
        ProjectAuditEntity::WorkItem,
        2,
        vec![planner_domain::entities::AuditChange::name_only("desc")],
    );
    // A `modify` entry whose capture found no change is not written (TOQ-052).
    writer.project_modify(ProjectAuditEntity::WorkItem, 3, Vec::new());
    writer.central(AuditAction::Create, PlatformAuditEntity::Role, 3);
    let entries = writer.finish(&clock).expect("stamped");
    assert_eq!(entries.project().len(), 2);
    assert_eq!(entries.central().len(), 1);
    for e in entries.project() {
        assert_eq!(e.createddt(), at_ms(T0));
        assert_eq!(e.user(), user);
        assert_eq!(e.deviceid(), &DeviceId::Gui);
    }
    assert_eq!(entries.central()[0].createddt(), at_ms(T0));
    assert_eq!(entries.central()[0].deviceid(), &DeviceId::Gui);
}

#[test]
fn br_auth_001_token_entries_carry_the_token_device() {
    let user = UserId::new(4).expect("id");
    let caller = token_caller(
        user,
        planner_domain::ids::TokenId::new(1).expect("id"),
        "laptop-1",
    );
    let mut writer = AuditWriter::for_caller(&caller);
    writer.project(AuditAction::Delete, ProjectAuditEntity::Tag, 9);
    let entries = writer
        .finish_at(at_ms("2026-06-15T11:00:00"))
        .expect("stamped");
    let e = &entries.project()[0];
    assert_eq!(e.deviceid(), &DeviceId::Device(device("laptop-1")));
    assert_eq!(e.createddt(), at_ms("2026-06-15T11:00:00"));
}

#[tokio::test]
async fn l5_a_project_operation_writes_its_entries_with_the_clock_instant() {
    let p = Proj::new().await;
    p.w.clock.set(at("2026-06-15T12:34:56"));
    let issue = p.wi("issue", "Issue").await;
    let task = p.wi("task", "Task").await;
    p.block(issue, task).await;
    let log = p.log().await;
    // create, create, then modify ×2 for the link (both ends), all at the clock instant.
    assert_eq!(log.len(), 4);
    assert!(
        log.iter()
            .all(|e| e.createddt() == at_ms("2026-06-15T12:34:56"))
    );
    assert!(log.iter().all(|e| e.deviceid() == &DeviceId::Gui));
}

// =============================================================================================
// Actor (FR-ACC-007, FR-AUTH-047) and outputs (business-outputs.md)
// =============================================================================================

fn user_row(display: Option<&str>, name: Option<&str>, admin: bool, deactivated: bool) -> User {
    User::restore(
        UserId::new(7).expect("id"),
        IdpSubject::new("sub-7").expect("sub"),
        name.map(str::to_owned),
        Some("u@example.org".into()),
        display.map(|d| Name200::new(d).expect("name")),
        None,
        admin,
        deactivated,
    )
}

#[test]
fn actor_active_and_administrator_checks() {
    assert_code(actor::active(None), Code::Internal);
    assert_code(
        actor::active(Some(user_row(None, None, true, true))),
        Code::Forbidden,
    );
    assert_code(
        actor::administrator(user_row(None, None, false, false)),
        Code::Forbidden,
    );
    assert!(actor::administrator(user_row(None, None, true, false)).is_ok());
}

#[tokio::test]
async fn fr_auth_019_admin_session_refuses_tokens_and_non_admins() {
    let p = Proj::new().await;
    let token = p.token_c(p.admin).await;
    assert_code(
        actor::admin_session::<FakeBackend, _>(&p.w.users, &token).await,
        Code::Forbidden,
    );
    assert_code(
        actor::admin_session::<FakeBackend, _>(&p.w.users, &p.owner_c()).await,
        Code::Forbidden,
    );
    assert!(
        actor::admin_session::<FakeBackend, _>(&p.w.users, &p.admin_c())
            .await
            .is_ok()
    );
}

#[test]
fn fr_idn_021_030_031_user_ref_display_name_then_name() {
    assert_eq!(
        user_ref(&user_row(Some("Disp"), Some("Name"), false, false))
            .display
            .as_deref(),
        Some("Disp")
    );
    assert_eq!(
        user_ref(&user_row(None, Some("Name"), false, false))
            .display
            .as_deref(),
        Some("Name")
    );
    assert_eq!(user_ref(&user_row(None, None, false, false)).display, None);
}

#[test]
fn business_outputs_admin_user_view_flags_and_profile_without_subject() {
    let v = admin_user_view(&user_row(None, None, true, false));
    assert!(v.is_admin && !v.is_deactivated);
    assert!(v.can_deactivate && !v.can_reactivate && !v.can_grant_admin && v.can_remove_admin);
    let v = admin_user_view(&user_row(None, None, false, true));
    assert!(!v.can_deactivate && v.can_reactivate && v.can_grant_admin && !v.can_remove_admin);
    let profile = profile_view(&user_row(Some("D"), Some("N"), false, false));
    assert_eq!(profile.name.as_deref(), Some("N"));
    assert_eq!(profile.email.as_deref(), Some("u@example.org"));
    assert_eq!(profile.photo, None);
    assert!(
        !format!("{profile:?}").contains("sub-7"),
        "FR-IDN-027: no IdP subject"
    );
    assert!(!user_card(&user_row(None, None, false, false)).has_photo);
}

// =============================================================================================
// Photo processing (architecture.md User photo storage; FR-IDN-006)
// =============================================================================================

fn encode(image: &image::RgbaImage, format: image::ImageFormat) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(image.clone())
        .to_rgb8()
        .write_to(&mut out, format)
        .expect("encode");
    out.into_inner()
}

fn solid(w: u32, h: u32, rgba: [u8; 4]) -> image::RgbaImage {
    image::RgbaImage::from_pixel(w, h, image::Rgba(rgba))
}

fn decode_webp(bytes: &[u8]) -> image::RgbaImage {
    assert_eq!(&bytes[0..4], b"RIFF");
    assert_eq!(&bytes[8..12], b"WEBP");
    assert_eq!(&bytes[12..16], b"VP8L", "lossless WebP (VP8L)");
    image::load_from_memory_with_format(bytes, image::ImageFormat::WebP)
        .expect("decode output")
        .to_rgba8()
}

#[test]
fn fr_idn_006_png_jpeg_webp_accepted_output_256_lossless_webp() {
    let img = solid(40, 30, [200, 10, 10, 255]);
    for format in [
        image::ImageFormat::Png,
        image::ImageFormat::Jpeg,
        image::ImageFormat::WebP,
    ] {
        let out =
            photo::process(&encode(&img, format)).unwrap_or_else(|e| panic!("{format:?}: {e}"));
        let decoded = decode_webp(&out);
        assert_eq!(decoded.dimensions(), (256, 256), "{format:?}");
    }
}

#[test]
fn fr_idn_006_gif_refused_validation_failed() {
    // A 1×1 GIF89a.
    let gif: &[u8] = b"GIF89a\x01\x00\x01\x00\x80\x00\x00\x00\x00\x00\xff\xff\xff!\xf9\x04\x01\x00\x00\x00\x00,\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x02D\x01\x00;";
    assert_field(photo::process(gif), "photo", FieldCode::Malformed);
}

#[test]
fn fr_idn_006_over_8192_px_refused_image_too_large() {
    let png = encode(&solid(8_193, 1, [0, 0, 0, 255]), image::ImageFormat::Png);
    let e = assert_code(photo::process(&png), Code::ImageTooLarge);
    assert_eq!(e.kind(), ErrorKind::Validation);
}

#[test]
fn fr_idn_006_file_over_2_mib_refused_too_long() {
    let big = vec![0_u8; photo::MAX_FILE_BYTES + 1];
    assert_field(photo::process(&big), "photo", FieldCode::TooLong);
}

#[test]
fn fr_idn_006_centre_square_crop() {
    // 300×100: left third red, centre third green, right third blue; the centre square is green.
    let img = image::RgbaImage::from_fn(300, 100, |x, _| match x {
        0..100 => image::Rgba([255, 0, 0, 255]),
        100..200 => image::Rgba([0, 255, 0, 255]),
        _ => image::Rgba([0, 0, 255, 255]),
    });
    let out = photo::process(&encode(&img, image::ImageFormat::Png)).expect("process");
    let decoded = decode_webp(&out);
    for (x, y) in [(0, 0), (128, 128), (255, 255), (0, 255), (255, 0)] {
        let px = decoded.get_pixel(x, y).0;
        assert!(
            px[1] > 200 && px[0] < 40 && px[2] < 40,
            "({x},{y}) = {px:?}"
        );
    }
}

/// A two-frame APNG (frame 1 red, frame 2 blue), 4×4, written by hand: zlib stored blocks,
/// CRC-32 and Adler-32.
fn apng_red_then_blue() -> Vec<u8> {
    fn crc32(data: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFF_u32;
        for &b in data {
            crc ^= u32::from(b);
            for _ in 0..8 {
                crc = if crc & 1 == 1 {
                    (crc >> 1) ^ 0xEDB8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }
    fn zlib_stored(raw: &[u8]) -> Vec<u8> {
        let (mut a, mut b) = (1_u32, 0_u32);
        for &x in raw {
            a = (a + u32::from(x)) % 65_521;
            b = (b + a) % 65_521;
        }
        let len = u16::try_from(raw.len()).expect("small");
        let mut out = vec![0x78, 0x01, 0x01];
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(!len).to_le_bytes());
        out.extend_from_slice(raw);
        out.extend_from_slice(&((b << 16) | a).to_be_bytes());
        out
    }
    fn chunk(out: &mut Vec<u8>, kind: [u8; 4], data: &[u8]) {
        out.extend_from_slice(&u32::try_from(data.len()).expect("small").to_be_bytes());
        let mut body = kind.to_vec();
        body.extend_from_slice(data);
        out.extend_from_slice(&body);
        out.extend_from_slice(&crc32(&body).to_be_bytes());
    }
    fn pixels(rgb: [u8; 3]) -> Vec<u8> {
        let mut raw = Vec::new();
        for _ in 0..4 {
            raw.extend_from_slice(&[0]); // filter: none
            raw.extend_from_slice(&rgb.repeat(4));
        }
        zlib_stored(&raw)
    }
    fn fctl(seq: u32) -> Vec<u8> {
        let mut d = Vec::new();
        d.extend_from_slice(&seq.to_be_bytes());
        d.extend_from_slice(&4_u32.to_be_bytes());
        d.extend_from_slice(&4_u32.to_be_bytes());
        d.extend_from_slice(&0_u32.to_be_bytes());
        d.extend_from_slice(&0_u32.to_be_bytes());
        d.extend_from_slice(&1_u16.to_be_bytes());
        d.extend_from_slice(&1_u16.to_be_bytes());
        d.extend_from_slice(&[0, 0]);
        d
    }
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&4_u32.to_be_bytes());
    ihdr.extend_from_slice(&4_u32.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    chunk(&mut out, *b"IHDR", &ihdr);
    let mut actl = Vec::new();
    actl.extend_from_slice(&2_u32.to_be_bytes());
    actl.extend_from_slice(&0_u32.to_be_bytes());
    chunk(&mut out, *b"acTL", &actl);
    chunk(&mut out, *b"fcTL", &fctl(0));
    chunk(&mut out, *b"IDAT", &pixels([255, 0, 0]));
    chunk(&mut out, *b"fcTL", &fctl(1));
    let mut fdat = 2_u32.to_be_bytes().to_vec();
    fdat.extend_from_slice(&pixels([0, 0, 255]));
    chunk(&mut out, *b"fdAT", &fdat);
    chunk(&mut out, *b"IEND", &[]);
    out
}

#[test]
fn fr_idn_006_animated_input_uses_frame_1() {
    let out = photo::process(&apng_red_then_blue()).expect("process APNG");
    let decoded = decode_webp(&out);
    let px = decoded.get_pixel(128, 128).0;
    assert!(
        px[0] > 200 && px[2] < 40,
        "frame 1 (red) expected, got {px:?}"
    );
}

// =============================================================================================
// Identity Provider: ID Token algorithms (FR-IDN-024)
// =============================================================================================
//
// `IdentityProvider` runs against a loopback HTTP stub of a provider: discovery document (or
// none, for explicit endpoints), JWKS with one P-256 key, and a token endpoint that answers
// every code with the ID Token the test forged. The identity provider of the server tests signs with
// ES256 for the client of the tests, and advertises what it does.

mod idp_algs {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::{Ipv4Addr, TcpListener, TcpStream};
    use std::time::{SystemTime, UNIX_EPOCH};

    use base64::Engine as _;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use openidconnect::PrivateSigningKey as _;
    use openidconnect::core::{CoreHmacKey, CoreJwsSigningAlgorithm};
    use planner_business::internal::identity_provider::{
        ExplicitEndpoints, IIdentityProvider, IdentityProvider, IdentityProviderConfig, IdpError,
        IdpIdentity,
    };
    use rcgen::SigningKey as _;
    use serde_json::{Value, json};

    const CLIENT_ID: &str = "planner-test";
    const CLIENT_SECRET: &str = "a-client-secret-of-the-test-client-0123456789";
    const NONCE: &str = "nonce-of-the-login";
    const SUBJECT: &str = "subject-1";
    const KID: &str = "p256-1";

    /// A provider stub on a loopback port, not yet serving.
    struct StubIdp {
        listener: TcpListener,
        issuer: String,
    }

    impl StubIdp {
        fn bind() -> Self {
            let listener =
                TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("bind a loopback port");
            let port = listener.local_addr().expect("local address").port();
            Self {
                listener,
                issuer: format!("http://127.0.0.1:{port}"),
            }
        }

        /// Serves, until the test process ends, the discovery document advertising
        /// `advertised` (none when `None`: explicit endpoints), the JWKS `jwks`, and a token
        /// endpoint answering with `id_token`.
        fn serve(self, advertised: Option<&[&str]>, jwks: &Value, id_token: &str) {
            let issuer = &self.issuer;
            let discovery = advertised.map(|algs| {
                json!({
                    "issuer": issuer,
                    "authorization_endpoint": format!("{issuer}/authorize"),
                    "token_endpoint": format!("{issuer}/token"),
                    "jwks_uri": format!("{issuer}/jwks"),
                    "response_types_supported": ["code"],
                    "subject_types_supported": ["public"],
                    "id_token_signing_alg_values_supported": algs,
                })
                .to_string()
            });
            let jwks = jwks.to_string();
            let token = json!({
                "access_token": "access-token",
                "token_type": "Bearer",
                "expires_in": 300,
                "id_token": id_token,
            })
            .to_string();
            std::thread::spawn(move || {
                for stream in self.listener.incoming().flatten() {
                    answer(stream, discovery.as_deref(), &jwks, &token);
                }
            });
        }
    }

    /// Answers one HTTP/1.1 request on `stream` and closes it.
    fn answer(stream: TcpStream, discovery: Option<&str>, jwks: &str, token: &str) {
        let mut reader = BufReader::new(stream);
        let mut request_line = String::new();
        if reader.read_line(&mut request_line).is_err() {
            return;
        }
        let mut length = 0_usize;
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).is_err() || line.trim_end().is_empty() {
                break;
            }
            if let Some((name, value)) = line.split_once(':')
                && name.eq_ignore_ascii_case("content-length")
            {
                length = value.trim().parse().unwrap_or(0);
            }
        }
        let mut body = vec![0; length];
        if reader.read_exact(&mut body).is_err() {
            return;
        }
        let path = request_line.split_whitespace().nth(1).unwrap_or("");
        let found = match path {
            "/.well-known/openid-configuration" => discovery,
            "/jwks" => Some(jwks),
            "/token" => Some(token),
            _ => None,
        };
        let response = match found {
            Some(json) => format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
                 Connection: close\r\n\r\n{json}",
                json.len()
            ),
            None => "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                .to_owned(),
        };
        let _ = reader.get_mut().write_all(response.as_bytes());
    }

    /// A P-256 signing key and the JWKS holding its public key under [`KID`].
    fn es256_key() -> (rcgen::KeyPair, Value) {
        let key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256)
            .expect("generate a P-256 key");
        // The uncompressed point: 0x04 || x || y, 32 bytes each.
        let point = key.public_key_raw();
        assert_eq!((point.len(), point[0]), (65, 0x04));
        let jwks = json!({ "keys": [{
            "kty": "EC",
            "crv": "P-256",
            "use": "sig",
            "alg": "ES256",
            "kid": KID,
            "x": URL_SAFE_NO_PAD.encode(&point[1..33]),
            "y": URL_SAFE_NO_PAD.encode(&point[33..]),
        }]});
        (key, jwks)
    }

    /// An RSA signing key of 2048 bits and the JWKS holding its public key under [`KID`].
    fn rs256_key() -> (rcgen::KeyPair, Value) {
        let key =
            rcgen::KeyPair::generate_rsa_for(&rcgen::PKCS_RSA_SHA256, rcgen::RsaKeySize::_2048)
                .expect("generate an RSA key");
        // RSAPublicKey (RFC 8017 A.1.1): a SEQUENCE of the INTEGERs n (257 bytes, the first one zero)
        // and e (65537).
        let der = key.public_key_raw();
        let (head, rest) = der.split_at(4 + 4 + 1);
        assert_eq!(head[4..], [0x02, 0x82, 0x01, 0x01, 0x00], "INTEGER n");
        let (n, e) = rest.split_at(256);
        assert_eq!(e, [0x02, 0x03, 0x01, 0x00, 0x01], "INTEGER e");
        let jwks = json!({ "keys": [{
            "kty": "RSA",
            "use": "sig",
            "alg": "RS256",
            "kid": KID,
            "n": URL_SAFE_NO_PAD.encode(n),
            "e": URL_SAFE_NO_PAD.encode(&e[2..]),
        }]});
        (key, jwks)
    }

    /// The ES256 JWS signature (RFC 7518 §3.4: `r || s`, 32 bytes each) of the ASN.1 DER
    /// `ECDSA-Sig-Value` that `rcgen` produces.
    fn der_to_jws_p256(der: &[u8]) -> Vec<u8> {
        fn integer(bytes: &[u8]) -> (&[u8], &[u8]) {
            assert_eq!(bytes[0], 0x02, "an ASN.1 INTEGER");
            let len = usize::from(bytes[1]);
            (&bytes[2..2 + len], &bytes[2 + len..])
        }
        fn fixed(value: &[u8]) -> Vec<u8> {
            let value = &value[value.iter().take_while(|b| **b == 0).count()..];
            let mut out = vec![0; 32 - value.len()];
            out.extend_from_slice(value);
            out
        }
        assert_eq!(der[0], 0x30, "an ASN.1 SEQUENCE");
        let (r, rest) = integer(&der[2..]);
        let (s, _) = integer(rest);
        let mut out = fixed(r);
        out.extend(fixed(s));
        out
    }

    /// The ID Token claims for `issuer`, valid for five minutes.
    fn claims(issuer: &str) -> Value {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("after the epoch")
            .as_secs();
        json!({
            "iss": issuer,
            "sub": SUBJECT,
            "aud": CLIENT_ID,
            "iat": now,
            "exp": now + 300,
            "nonce": NONCE,
        })
    }

    /// How the forged ID Token is signed.
    enum Signing<'a> {
        /// ES256 with `key`, whose public key is in the JWKS.
        Es256(&'a rcgen::KeyPair),
        /// RS256 with `key`, whose public key is in the JWKS.
        Rs256(&'a rcgen::KeyPair),
        /// HS256 with the client secret: what a provider would do for a client registered
        /// with a symmetric algorithm, and what an attacker who learnt the secret could do.
        Hs256,
        /// `none`: no signature.
        None,
    }

    /// The compact JWS of [`claims`] for `issuer`, signed as `signing` says.
    fn id_token(issuer: &str, signing: &Signing<'_>) -> String {
        let header = match signing {
            Signing::Es256(_) => json!({ "alg": "ES256", "kid": KID }),
            Signing::Rs256(_) => json!({ "alg": "RS256", "kid": KID }),
            Signing::Hs256 => json!({ "alg": "HS256" }),
            Signing::None => json!({ "alg": "none" }),
        };
        let input = format!(
            "{}.{}",
            URL_SAFE_NO_PAD.encode(header.to_string()),
            URL_SAFE_NO_PAD.encode(claims(issuer).to_string())
        );
        let signature = match signing {
            Signing::Es256(key) => {
                der_to_jws_p256(&key.sign(input.as_bytes()).expect("ES256 signature"))
            }
            Signing::Rs256(key) => key.sign(input.as_bytes()).expect("RS256 signature"),
            Signing::Hs256 => CoreHmacKey::new(CLIENT_SECRET.as_bytes())
                .sign(&CoreJwsSigningAlgorithm::HmacSha256, input.as_bytes())
                .expect("HS256 signature"),
            Signing::None => Vec::new(),
        };
        format!("{input}.{}", URL_SAFE_NO_PAD.encode(signature))
    }

    /// Completes a login against a stub that advertises `advertised` in its discovery document
    /// (`None`: explicit endpoints, no discovery) and answers with an ID Token signed as
    /// `signing`.
    async fn complete(
        advertised: Option<&[&str]>,
        signing: &Signing<'_>,
        jwks: &Value,
    ) -> Result<IdpIdentity, IdpError> {
        let stub = StubIdp::bind();
        let issuer = stub.issuer.clone();
        let token = id_token(&issuer, signing);
        stub.serve(advertised, jwks, &token);
        let endpoints = advertised.is_none().then(|| ExplicitEndpoints {
            authorization: format!("{issuer}/authorize"),
            token: format!("{issuer}/token"),
            jwks: format!("{issuer}/jwks"),
            userinfo: None,
        });
        let provider = IdentityProvider::new(IdentityProviderConfig {
            issuer,
            client_id: CLIENT_ID.to_owned(),
            client_secret: CLIENT_SECRET.to_owned(),
            redirect_url: "https://planner.test/auth/callback".to_owned(),
            endpoints,
        })
        .expect("a valid configuration");
        provider
            .complete(
                "code",
                "pkce-verifier-0123456789-0123456789-0123456789",
                NONCE,
            )
            .await
    }

    fn assert_accepted(result: Result<IdpIdentity, IdpError>) {
        let identity = result.expect("the ID Token is accepted");
        assert_eq!(identity.subject, SUBJECT);
    }

    /// Asserts a refusal of the ID Token whose reason contains `reason`, so that a refusal for
    /// an unrelated cause (issuer, audience, the stub) does not pass for the one under test.
    fn assert_refused(result: Result<IdpIdentity, IdpError>, reason: &str) {
        match result {
            Err(IdpError::Unavailable(what)) => assert!(
                what.starts_with("ID Token: ") && what.contains(reason),
                "expected an ID Token refusal containing {reason:?}, got {what:?}"
            ),
            other => panic!("expected an ID Token refusal containing {reason:?}, got {other:?}"),
        }
    }

    /// FR-IDN-024, explicit endpoints: an ID Token signed with ES256 by a key of the configured
    /// JWKS is accepted (without metadata the library alone would accept RS256 only).
    #[tokio::test]
    async fn fr_idn_024_explicit_endpoints_accept_es256() {
        let (key, jwks) = es256_key();
        assert_accepted(complete(None, &Signing::Es256(&key), &jwks).await);
    }

    /// FR-IDN-024, explicit endpoints: an ID Token signed with RS256 by a key of the configured JWKS
    /// is accepted as well.
    #[tokio::test]
    async fn fr_idn_024_explicit_endpoints_accept_an_rs256_id_token() {
        let (key, jwks) = rs256_key();
        assert_accepted(complete(None, &Signing::Rs256(&key), &jwks).await);
    }

    /// FR-IDN-024, explicit endpoints: an ID Token signed with HS256 (with the client secret)
    /// is refused as a disallowed algorithm.
    #[tokio::test]
    async fn fr_idn_024_explicit_endpoints_refuse_hs256() {
        let (_, jwks) = es256_key();
        assert_refused(
            complete(None, &Signing::Hs256, &jwks).await,
            "Disallowed signature algorithm: algorithm `HS256`",
        );
    }

    /// FR-IDN-024, explicit endpoints: an ID Token with the algorithm `none` is refused.
    #[tokio::test]
    async fn fr_idn_024_explicit_endpoints_refuse_none() {
        let (_, jwks) = es256_key();
        assert_refused(
            complete(None, &Signing::None, &jwks).await,
            "No signature found",
        );
    }

    /// FR-IDN-024, discovery advertising ES256 and HS256: an ID Token signed with ES256 by a
    /// key of the provider's JWKS is accepted.
    #[tokio::test]
    async fn fr_idn_024_discovery_advertising_es256_and_hs256_accepts_es256() {
        let (key, jwks) = es256_key();
        assert_accepted(complete(Some(&["ES256", "HS256"]), &Signing::Es256(&key), &jwks).await);
    }

    /// FR-IDN-024, discovery advertising ES256 and HS256: an ID Token signed with HS256 is
    /// refused although advertised (the library alone would verify it with the client secret
    /// and accept it).
    #[tokio::test]
    async fn fr_idn_024_discovery_advertising_es256_and_hs256_refuses_hs256() {
        let (_, jwks) = es256_key();
        assert_refused(
            complete(Some(&["ES256", "HS256"]), &Signing::Hs256, &jwks).await,
            "Disallowed signature algorithm: algorithm `HS256`",
        );
    }

    /// FR-IDN-024, discovery advertising `none`: an ID Token with the algorithm `none` is
    /// refused although advertised.
    #[tokio::test]
    async fn fr_idn_024_discovery_advertising_none_refuses_none() {
        let (_, jwks) = es256_key();
        assert_refused(
            complete(Some(&["ES256", "none"]), &Signing::None, &jwks).await,
            "No signature found",
        );
    }

    /// FR-IDN-024, discovery advertising only RS256: an ID Token signed with ES256, an
    /// asymmetric algorithm the provider does not advertise, is refused even though its key is
    /// in the provider's JWKS.
    #[tokio::test]
    async fn fr_idn_024_discovery_advertising_only_rs256_refuses_es256() {
        let (key, jwks) = es256_key();
        assert_refused(
            complete(Some(&["RS256"]), &Signing::Es256(&key), &jwks).await,
            "Disallowed signature algorithm: algorithm `ES256`",
        );
    }
}
