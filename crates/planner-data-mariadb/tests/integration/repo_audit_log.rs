//! `CentralAuditLogRepository` on the real storage (task #45; DA3, T2, LA16, LA19; L5).

#![allow(
    clippy::too_many_lines,
    reason = "each test is one storage scenario, read top to bottom"
)]

use crate::support_repo;

use planner_data::capabilities::{CentralScope, ICreateRepository, IReadRepository};
use planner_data::error::DataError;
use planner_data::page::{LockMode, Order, PageRequest};
use planner_data::query::{AuditQuery, AuditSearch};
use planner_data::repositories::{CentralAuditLogFilter, ICentralAuditLogRepository};
use planner_data_mariadb::repositories::central::CentralAuditLogRepository;
use planner_data_mariadb::validation::{RULE_DATE_RANGE, RULE_LIMIT, RULE_RANGE};
use planner_domain::entities::{AuditChange, AuditEntry, AuditValue, NewAuditEntry};
use planner_domain::enums::{AuditAction, PlatformAuditEntity};
use planner_domain::ids::{AuditEntryId, UserId};
use planner_domain::time::UtcDateTimeMs;
use planner_domain::values::DeviceId;
use support_repo::{
    Env, assert_invalid, assert_other, audit_entries, audit_queries, dt_ms, wanted,
};

const S: CentralScope = CentralScope;
const MEDIUMINT_MAX: u32 = 16_777_215;

/// The `changes` of a test `modify` entry on `entity`.
fn changes(entity: PlatformAuditEntity) -> Vec<AuditChange> {
    match entity {
        PlatformAuditEntity::Role => vec![AuditChange::values(
            "role",
            AuditValue::Literal("member"),
            AuditValue::Literal("owner"),
        )],
        PlatformAuditEntity::Token => vec![AuditChange::values(
            "revoked",
            AuditValue::Bool(false),
            AuditValue::Bool(true),
        )],
        _ => vec![
            AuditChange::values(
                "email",
                AuditValue::Absent,
                AuditValue::Text("a\"b@example.org".to_owned()),
            ),
            AuditChange::name_only("photo"),
        ],
    }
}

fn entry(
    at: UtcDateTimeMs,
    device: &str,
    action: AuditAction,
    entity: PlatformAuditEntity,
    entityid: u32,
) -> NewAuditEntry<PlatformAuditEntity> {
    NewAuditEntry::new(
        at,
        UserId::new(7).expect("in range"),
        DeviceId::new(device).expect("valid device"),
        action,
        entity,
        entityid,
        (action == AuditAction::Modify).then(|| changes(entity)),
    )
    .expect("changes fit the action")
}

fn id(n: u32) -> AuditEntryId {
    AuditEntryId::new(n)
}

fn ids(entries: &[AuditEntry<PlatformAuditEntity>]) -> Vec<AuditEntryId> {
    entries.iter().map(|e| e.id).collect()
}

fn page(offset: u64, limit: u16, order: Order) -> PageRequest {
    PageRequest {
        offset,
        limit,
        order,
    }
}

#[tokio::test]
async fn create_create_many_read_and_pages() {
    let env = Env::central().await;
    let repo = CentralAuditLogRepository::new(env.pool.clone());
    let at = dt_ms(2026, 11, 30, (9, 30, 0), 7);
    let cli = "ABCDEFGHIJKLMNOPQRSTUVWX";

    let first = repo
        .create(
            None,
            &S,
            &entry(
                at,
                "GUI",
                AuditAction::Create,
                PlatformAuditEntity::Project,
                1,
            ),
        )
        .await
        .expect("create");
    assert_eq!(first, id(1));
    let got = repo
        .get(None, &S, &first)
        .await
        .expect("get")
        .expect("exists");
    assert_eq!(got.createddt(), at);
    assert_eq!(got.user(), UserId::new(7).expect("in range"));
    assert_eq!(got.deviceid().as_str(), "GUI");
    assert_eq!(got.action(), AuditAction::Create);
    assert_eq!(got.entity(), PlatformAuditEntity::Project);
    assert_eq!(got.entityid(), 1);

    // create_many: one statement, ids in slice order.
    let batch = [
        entry(at, cli, AuditAction::Modify, PlatformAuditEntity::User, 2),
        entry(at, "GUI", AuditAction::Delete, PlatformAuditEntity::Role, 3),
        entry(
            at,
            cli,
            AuditAction::Create,
            PlatformAuditEntity::Token,
            255,
        ),
    ];
    let mut tx = env.begin().await;
    repo.create_many(Some(&mut tx), &batch)
        .await
        .expect("create many");
    env.commit(tx).await;
    repo.create_many(None, &[]).await.expect("empty batch");
    for (n, expected) in (2..).zip(&batch) {
        let stored = repo
            .get(None, &S, &id(n))
            .await
            .expect("get")
            .expect("exists");
        assert_eq!(stored.deviceid(), expected.deviceid());
        assert_eq!(stored.action(), expected.action());
        assert_eq!(stored.entity(), expected.entity());
        assert_eq!(stored.entityid(), expected.entityid());
        assert_eq!(stored.createddt(), at);
        assert_eq!(stored.changes(), expected.changes());
    }
    assert!(repo.exists(None, &S, &id(4)).await.expect("exists"));
    assert!(!repo.exists(None, &S, &id(5)).await.expect("exists"));
    assert!(repo.get(None, &S, &id(5)).await.expect("get").is_none());

    // Pages.
    let filter = CentralAuditLogFilter {};
    let asc = repo
        .list(None, &S, &filter, &page(1, 2, Order::Asc))
        .await
        .expect("page");
    assert_eq!((ids(&asc.items), asc.total), (vec![id(2), id(3)], 4));
    let desc = repo
        .list(None, &S, &filter, &page(0, 2, Order::Desc))
        .await
        .expect("page");
    assert_eq!((ids(&desc.items), desc.total), (vec![id(4), id(3)], 4));
    let last = repo
        .list(None, &S, &filter, &page(3, 2, Order::Desc))
        .await
        .expect("page");
    assert_eq!((ids(&last.items), last.total), (vec![id(1)], 4));

    // Locking reads.
    let mut tx = env.begin().await;
    assert!(
        repo.get_locked(&mut tx, &S, &id(2), LockMode::Shared)
            .await
            .expect("get locked")
            .is_some()
    );
    assert_eq!(
        ids(&repo
            .list_locked(&mut tx, &S, &filter, LockMode::Exclusive)
            .await
            .expect("list locked")),
        [id(1), id(2), id(3), id(4)]
    );
    // A rolled-back create_many leaves nothing.
    repo.create_many(Some(&mut tx), &batch[..1])
        .await
        .expect("create many");
    env.rollback(tx).await;
    assert!(!repo.exists(None, &S, &id(5)).await.expect("rolled back"));
}

#[tokio::test]
async fn column_rules_are_checked_before_any_statement() {
    let env = Env::central().await;
    let repo = CentralAuditLogRepository::new(env.pool.clone());
    let closed = CentralAuditLogRepository::new(env.closed_pool().await);
    let at = dt_ms(2026, 11, 30, (9, 30, 0), 0);
    let filter = CentralAuditLogFilter {};

    // Boundaries: DATETIME range.
    repo.create(
        None,
        &S,
        &entry(
            dt_ms(1000, 1, 1, (0, 0, 0), 0),
            "GUI",
            AuditAction::Create,
            PlatformAuditEntity::User,
            0,
        ),
    )
    .await
    .expect("lower bound");
    repo.create(
        None,
        &S,
        &entry(
            dt_ms(9999, 12, 31, (23, 59, 59), 0),
            "GUI",
            AuditAction::Create,
            PlatformAuditEntity::User,
            0,
        ),
    )
    .await
    .expect("upper bound");

    for r in [&repo, &closed] {
        // `entityid` and the id are MEDIUMINT UNSIGNED in the central log.
        let too_big = entry(
            at,
            "GUI",
            AuditAction::Create,
            PlatformAuditEntity::User,
            MEDIUMINT_MAX + 1,
        );
        assert_invalid(
            r.create(None, &S, &too_big).await,
            "audit_log",
            "entityid",
            RULE_RANGE,
        );
        // A refused row in a batch inserts nothing.
        let batch = [
            entry(at, "GUI", AuditAction::Create, PlatformAuditEntity::User, 1),
            too_big.clone(),
        ];
        assert_invalid(
            r.create_many(None, &batch).await,
            "audit_log",
            "entityid",
            RULE_RANGE,
        );
        let early = entry(
            dt_ms(999, 1, 1, (0, 0, 0), 0),
            "GUI",
            AuditAction::Create,
            PlatformAuditEntity::User,
            1,
        );
        assert_invalid(
            r.create(None, &S, &early).await,
            "audit_log",
            "createddt",
            RULE_DATE_RANGE,
        );
        assert_invalid(
            r.get(None, &S, &id(MEDIUMINT_MAX + 1)).await,
            "audit_log",
            "id",
            RULE_RANGE,
        );
        assert_invalid(
            r.exists(None, &S, &id(MEDIUMINT_MAX + 1)).await,
            "audit_log",
            "id",
            RULE_RANGE,
        );
        assert_invalid(
            r.list(None, &S, &filter, &page(0, 0, Order::Asc)).await,
            "audit_log",
            "limit",
            RULE_LIMIT,
        );
    }
    let mut tx = env.begin().await;
    assert_invalid(
        repo.get_locked(&mut tx, &S, &id(MEDIUMINT_MAX + 1), LockMode::Shared)
            .await,
        "audit_log",
        "id",
        RULE_RANGE,
    );
    env.rollback(tx).await;
    assert_eq!(
        ids(&repo
            .list(None, &S, &filter, &page(0, 10, Order::Asc))
            .await
            .expect("list")
            .items),
        [id(1), id(2)],
        "only the two boundary rows were inserted"
    );
    // The boundary id is accepted (and absent).
    assert!(
        repo.get(None, &S, &id(MEDIUMINT_MAX))
            .await
            .expect("get")
            .is_none()
    );
    assert_other(closed.get(None, &S, &id(1)).await);
}

/// Values of the `MEDIUMINT UNSIGNED` columns above 255 round-trip (`entityid` and `user_id` up
/// to 16,777,215): regression test of the decoding defect reported on task #45 (FINDING),
/// fixed by `0ee7cf4`.
#[tokio::test]
async fn mediumint_values_above_255_round_trip() {
    let env = Env::central().await;
    let repo = CentralAuditLogRepository::new(env.pool.clone());
    let at = dt_ms(2026, 11, 30, (9, 30, 0), 0);
    for (user, entityid) in [(1, 256), (256, 1), (MEDIUMINT_MAX, MEDIUMINT_MAX)] {
        let new = NewAuditEntry::new(
            at,
            UserId::new(user).expect("in range"),
            DeviceId::new("GUI").expect("valid"),
            AuditAction::Create,
            PlatformAuditEntity::User,
            entityid,
            None,
        )
        .expect("create entry");
        let id = repo.create(None, &S, &new).await.expect("create");
        let stored = repo.get(None, &S, &id).await.expect("get").expect("exists");
        assert_eq!((stored.user(), stored.entityid()), (new.user(), entityid));
    }
}

#[tokio::test]
async fn exhausted_id_space_names_the_table() {
    // G1 (task #163): error 167 on an insert is `IdSpaceExhausted` with the table of the
    // repository, on the generated `create` and on the hand-written `create_many`.
    let env = Env::central().await;
    let repo = CentralAuditLogRepository::new(env.pool.clone());
    // At the top of the `INT UNSIGNED` range, MariaDB 11.8 refuses the next insert with 167.
    support_repo::set_auto_increment(&env, "planner", "audit_log", u32::MAX).await;
    let at = dt_ms(2026, 11, 30, (9, 30, 0), 0);
    let new = entry(
        at,
        "GUI",
        AuditAction::Create,
        PlatformAuditEntity::Project,
        1,
    );
    let result = repo.create(None, &S, &new).await;
    assert!(
        matches!(
            result,
            Err(DataError::IdSpaceExhausted { table: "audit_log" })
        ),
        "{result:?}"
    );
    let result = repo.create_many(None, &[new]).await;
    assert!(
        matches!(
            result,
            Err(DataError::IdSpaceExhausted { table: "audit_log" })
        ),
        "{result:?}"
    );
}

/// BR-AUD-003, FR-AUD-023, FR-AUD-025: as `br_aud_003_the_pages_and_counts_of_every_filter` of a
/// project's log. An object is found by its id whatever its type, each type of the log included.
#[tokio::test]
async fn br_aud_003_the_pages_and_counts_of_every_filter_of_the_central_log() {
    let env = Env::central().await;
    let repo = CentralAuditLogRepository::new(env.pool.clone());
    // A central `project` entry is never a `modify` (FR-AUD-007).
    let new = audit_entries(&PlatformAuditEntity::ALL, |entity| {
        (entity != PlatformAuditEntity::Project).then(|| changes(entity))
    });
    let mut tx = env.begin().await;
    repo.create_many(Some(&mut tx), &new).await.expect("create");
    env.commit(tx).await;
    let log = repo
        .list_all(None, &S, &CentralAuditLogFilter::default())
        .await
        .expect("every entry");
    assert_eq!(log.len(), 60);
    for query in audit_queries() {
        let (mut expected, counts) = wanted(&log, &query);
        for order in [Order::Asc, Order::Desc] {
            for offset in [0, 4] {
                let found = repo
                    .page(None, &query, &page(offset, 7, order))
                    .await
                    .expect("page");
                let at = usize::try_from(offset).expect("small");
                let part: Vec<AuditEntryId> = expected.iter().copied().skip(at).take(7).collect();
                assert_eq!(ids(&found.page.items), part, "{query:?} {order:?} {offset}");
                assert_eq!(found.page.total as usize, expected.len(), "{query:?}");
                assert_eq!(found.counts, counts, "{query:?}");
            }
            expected.reverse();
        }
    }
    let at = dt_ms(2026, 12, 31, (12, 0, 0), 0);
    let query = AuditQuery {
        search: Some(AuditSearch::Object(5_000)),
        ..AuditQuery::default()
    };
    for (n, entity) in (1..).zip(PlatformAuditEntity::ALL) {
        repo.create(
            None,
            &S,
            &entry(at, "GUI", AuditAction::Create, entity, 5_000),
        )
        .await
        .expect("create");
        let found = repo
            .page(None, &query, &page(0, 10, Order::Asc))
            .await
            .expect("page");
        assert_eq!(found.page.total, n, "{entity:?}");
    }
    assert_invalid(
        repo.page(None, &AuditQuery::default(), &page(0, 0, Order::Asc))
            .await,
        "audit_log",
        "limit",
        RULE_LIMIT,
    );
}
