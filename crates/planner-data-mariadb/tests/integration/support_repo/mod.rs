//! Shared set-up of the repository integration tests (`tests/integration/repo_*.rs`, task #45).
//!
//! Every test takes a fresh database set ([`TestMariaDb::fresh_set`]),
//! builds the central schema with the [`SchemaMigrator`] as the migration account, optionally a
//! project database with the [`ProjectProvisioner`] as the provisioning account, and runs the
//! repositories on a [`RuntimePool`] of the runtime account (testing.md Layer tests, DA1).

#![allow(
    dead_code,
    reason = "each test binary compiles this module and uses a subset of it"
)]

use planner_testkit::clock::now;
use std::fmt::Debug;
use std::num::NonZeroU32;
use std::time::Duration;

use planner_data::error::{DataError, ForeignKeyKind};
use planner_data::migrator::{CatalogueKind, ISchemaMigrator, SchemaState, SchemaTarget};
use planner_data::provisioner::IProjectProvisioner;
use planner_data::query::{AuditQuery, AuditSearch};
use planner_data::repositories::ActionCounts;
use planner_data::source::IDataSource;
use planner_data_mariadb::backend::{DataSource, MariaDb};
use planner_data_mariadb::config::MariaDbConfig;
use planner_data_mariadb::migrator::SchemaMigrator;
use planner_data_mariadb::pool::{RuntimePool, open_pool};
use planner_data_mariadb::provisioner::ProjectProvisioner;
use planner_domain::entities::{AuditChange, AuditEntry, NewAuditEntry};
use planner_domain::enums::AuditAction;
use planner_domain::ids::{AuditEntryId, UserId};
use planner_domain::time::{UtcDate, UtcDateTime, UtcDateTimeMs};
use planner_domain::values::{DeviceId, ProjectName};
use planner_testkit::mariadb::Conn;
use planner_testkit::{DbSet, TestMariaDb};
use time::{Date, Month, PrimitiveDateTime, Time};

/// The transaction of the MariaDB backend.
pub type Tx = <MariaDb as planner_data::backend::IDataBackend>::Tx<'static>;

/// The project every project-scoped test provisions.
pub const PROJECT: &str = "alpha";

/// The lock wait timeout of the tests that wait for it, in seconds.
pub const SHORT_LOCK_WAIT: NonZeroU32 = NonZeroU32::new(1).expect("1 is not zero");

/// Fails unless a statement that ended in 1205 waited `elapsed` for the [`SHORT_LOCK_WAIT`] of its
/// session: neither refused at once, nor after the 5 s of DA8.
#[track_caller]
pub fn assert_lock_wait(what: &str, elapsed: Duration) {
    let timeout = Duration::from_secs(SHORT_LOCK_WAIT.get().into());
    assert!(
        elapsed >= timeout * 4 / 5 && elapsed < timeout * 4,
        "{what}: 1205 after innodb_lock_wait_timeout = {timeout:?}, waited {elapsed:?}"
    );
}

/// A fresh database set with the central schema built and a runtime pool open on it; the drop of the set
/// removes its databases.
pub struct Env {
    /// The data-layer configuration of the set.
    pub config: MariaDbConfig,
    /// The runtime pool.
    pub pool: RuntimePool,
    /// The data source over [`Env::pool`].
    pub source: DataSource,
    /// The database set (accounts, address), dropped last.
    pub set: DbSet,
}

impl Env {
    /// A fresh set with the central schema at its expected version and a runtime pool.
    pub async fn central() -> Self {
        Self::central_with(|_| {}).await
    }

    /// As [`Env::central`], with a runtime pool of at most `pool_max` connections.
    pub async fn central_with_pool_max(pool_max: NonZeroU32) -> Self {
        Self::central_with(|config| config.pool_max = pool_max).await
    }

    /// As [`Env::central`], with sessions that wait [`SHORT_LOCK_WAIT`] for a lock instead of the 5 s of
    /// DA8: for a test that waits for the timeout.
    pub async fn central_with_short_lock_wait() -> Self {
        Self::central_with(|config| config.lock_wait_timeout_s = SHORT_LOCK_WAIT).await
    }

    /// As [`Env::project`], with the sessions of [`Env::central_with_short_lock_wait`].
    pub async fn project_with_short_lock_wait() -> (Self, ProjectName) {
        let env = Self::central_with_short_lock_wait().await;
        let project = env.provision(PROJECT).await;
        (env, project)
    }

    async fn central_with(configure: impl FnOnce(&mut MariaDbConfig)) -> Self {
        let set = TestMariaDb::fresh_set().await;
        let mut config = crate::schema_support::config(&set);
        configure(&mut config);
        migrate_central(&config).await;
        let pool = open_pool(&config).await.expect("open the runtime pool");
        let source = DataSource::new(pool.clone());
        Self {
            config,
            pool,
            source,
            set,
        }
    }

    /// A fresh set with the central schema and the project database of [`PROJECT`].
    pub async fn project() -> (Self, ProjectName) {
        let env = Self::central().await;
        let project = env.provision(PROJECT).await;
        (env, project)
    }

    /// Provisions `planner_<name>` at the expected version of the project catalogue.
    pub async fn provision(&self, name: &str) -> ProjectName {
        let project = ProjectName::new(name).expect("valid project name");
        ProjectProvisioner::new(&self.config)
            .create(&project, now())
            .await
            .expect("provision the project database");
        project
    }

    /// A runtime pool that is already closed: any statement fails with `DataError::Other`, so a
    /// call that returns `InvalidInput` on it issued no statement (LA19).
    pub async fn closed_pool(&self) -> RuntimePool {
        let pool = open_pool(&self.config)
            .await
            .expect("open a second runtime pool");
        pool.close().await;
        pool
    }

    /// Begins a transaction on the runtime pool.
    pub async fn begin(&self) -> Tx {
        self.source.begin().await.expect("begin a transaction")
    }

    /// Commits `tx`.
    pub async fn commit(&self, tx: Tx) {
        self.source.commit(tx).await.expect("commit");
    }

    /// Rolls `tx` back.
    pub async fn rollback(&self, tx: Tx) {
        self.source.rollback(tx).await.expect("roll back");
    }
}

/// Bootstraps `planner` and runs every migration of the central catalogue, as the migration
/// account (D26).
async fn migrate_central(config: &MariaDbConfig) {
    let migrator = SchemaMigrator::new(config);
    let central = SchemaTarget::Central;
    let state = migrator.inspect(&central).await.expect("inspect planner");
    assert!(
        matches!(state, SchemaState::Empty),
        "a fresh set has an empty planner: {state:?}"
    );
    migrator.bootstrap(now()).await.expect("bootstrap planner");
    let migrations = migrator
        .catalogue(CatalogueKind::Central)
        .migrations
        .clone();
    for migration in migrations {
        migrator
            .start_migration(&central, migration.number, now())
            .await
            .expect("start migration");
        for step in 0..migration.steps {
            migrator
                .run_step(&central, migration.number, step, now())
                .await
                .unwrap_or_else(|e| panic!("central migration step failed: {e}"));
        }
        migrator
            .complete_migration(&central, migration.number, now())
            .await
            .expect("complete migration");
    }
    migrator
        .close()
        .await
        .expect("close the migration connection");
}

// --- values ----------------------------------------------------------------------------------

/// The date `year-month-day`.
pub fn date(year: i32, month: u8, day: u8) -> UtcDate {
    UtcDate::new(raw_date(year, month, day))
}

/// The UTC date-time `year-month-day hour:minute:second`.
pub fn dt(year: i32, month: u8, day: u8, hour: u8, minute: u8, second: u8) -> UtcDateTime {
    UtcDateTime::from_whole_seconds(PrimitiveDateTime::new(
        raw_date(year, month, day),
        Time::from_hms(hour, minute, second).expect("valid time"),
    ))
    .expect("whole seconds")
}

/// A UTC date-time with milliseconds (`DATETIME(3)`, D30).
pub fn dt_ms(
    year: i32,
    month: u8,
    day: u8,
    (hour, minute, second): (u8, u8, u8),
    millisecond: u16,
) -> UtcDateTimeMs {
    UtcDateTimeMs::from_millis(PrimitiveDateTime::new(
        raw_date(year, month, day),
        Time::from_hms_milli(hour, minute, second, millisecond).expect("valid time"),
    ))
    .expect("milliseconds")
}

fn raw_date(year: i32, month: u8, day: u8) -> Date {
    Date::from_calendar_date(year, Month::try_from(month).expect("valid month"), day)
        .expect("valid date")
}

// --- assertions ------------------------------------------------------------------------------

/// Asserts that `result` is `InvalidInput { table, column, rule }`.
#[track_caller]
pub fn assert_invalid<T: Debug>(
    result: Result<T, DataError>,
    table: &str,
    column: &str,
    rule: &str,
) {
    match result {
        Err(DataError::InvalidInput {
            table: t,
            column: c,
            rule: r,
        }) => assert_eq!(
            (t, c, r),
            (table, column, rule),
            "unexpected InvalidInput fields"
        ),
        other => panic!("expected InvalidInput {{ {table}, {column}, {rule} }}, got {other:?}"),
    }
}

/// Asserts that `result` is `UniqueViolation { constraint }`.
#[track_caller]
pub fn assert_unique<T: Debug>(result: Result<T, DataError>, constraint: &str) {
    match result {
        Err(DataError::UniqueViolation { constraint: c }) => assert_eq!(c, constraint),
        other => panic!("expected UniqueViolation {{ {constraint} }}, got {other:?}"),
    }
}

/// Asserts that `result` is `ForeignKeyViolation { constraint, kind }`.
#[track_caller]
pub fn assert_fk<T: Debug>(result: Result<T, DataError>, constraint: &str, kind: ForeignKeyKind) {
    match result {
        Err(DataError::ForeignKeyViolation {
            constraint: c,
            kind: k,
        }) => assert_eq!((c, k), (constraint, kind)),
        other => panic!("expected ForeignKeyViolation {{ {constraint}, {kind:?} }}, got {other:?}"),
    }
}

/// Asserts that `result` is `CheckViolation { constraint }`.
#[track_caller]
pub fn assert_check<T: Debug>(result: Result<T, DataError>, constraint: &str) {
    match result {
        Err(DataError::CheckViolation { constraint: c }) => assert_eq!(c, constraint),
        other => panic!("expected CheckViolation {{ {constraint} }}, got {other:?}"),
    }
}

/// Asserts that `result` is `Retryable`.
#[track_caller]
pub fn assert_retryable<T: Debug>(result: Result<T, DataError>) {
    match result {
        Err(DataError::Retryable) => {}
        other => panic!("expected Retryable, got {other:?}"),
    }
}

/// Asserts that `result` is `Other` (on a closed pool: the statement was attempted).
#[track_caller]
pub fn assert_other<T: Debug>(result: Result<T, DataError>) {
    match result {
        Err(DataError::Other(_)) => {}
        other => panic!("expected Other, got {other:?}"),
    }
}

// --- central fixtures ------------------------------------------------------------------------

/// Creates a user with `subject` (autocommit).
pub async fn create_user(env: &Env, subject: &str) -> planner_domain::ids::UserId {
    use planner_data::capabilities::{CentralScope, ICreateRepository};
    planner_data_mariadb::repositories::central::UserRepository::new(env.pool.clone())
        .create(
            None,
            &CentralScope,
            &planner_domain::entities::NewUser::from_idp(
                planner_domain::values::IdpSubject::new(subject).expect("valid subject"),
                None,
                None,
                false,
            ),
        )
        .await
        .expect("create user")
}

/// Creates a project row named `name` (autocommit).
pub async fn create_project(env: &Env, name: &str) -> planner_domain::ids::ProjectId {
    use planner_data::capabilities::{CentralScope, ICreateRepository};
    planner_data_mariadb::repositories::central::ProjectRepository::new(env.pool.clone())
        .create(
            None,
            &CentralScope,
            &planner_domain::entities::NewProject::new(
                ProjectName::new(name).expect("valid project name"),
            ),
        )
        .await
        .expect("create project")
}

/// Sets the next `AUTO_INCREMENT` value of `` `database`.`table` `` to `next`, as the administrator
/// of the set (test set-up only), so that the ids the repositories create exceed 255 and exercise the full
/// `MEDIUMINT` / `INT` decoding.
pub async fn set_auto_increment(env: &Env, database: &str, table: &str, next: u32) {
    let mut conn = env.set.connect_admin().await;
    conn.execute(&format!(
        "ALTER TABLE `{database}`.`{table}` AUTO_INCREMENT = {next}"
    ))
    .await;
    conn.close().await.expect("close the connection");
}

/// Runs `sql` as the administrator of the set (test set-up and plans only): each row as text, `None` for
/// NULL.
pub async fn root_rows(env: &Env, sql: &str) -> Vec<Vec<Option<String>>> {
    use sqlx::Row as _;
    let mut conn: Conn = env.set.connect_admin().await;
    let statement = conn.sql(sql);
    let rows = sqlx::raw_sql(sqlx::AssertSqlSafe(statement))
        .fetch_all(&mut *conn)
        .await
        .unwrap_or_else(|e| panic!("{sql}: {e}"));
    let out = rows
        .iter()
        .map(|row| {
            (0..row.columns().len())
                .map(|i| {
                    row.try_get::<Option<String>, _>(i)
                        .ok()
                        .flatten()
                        .or_else(|| {
                            row.try_get::<Option<Vec<u8>>, _>(i)
                                .ok()
                                .flatten()
                                .map(|b| String::from_utf8_lossy(&b).into_owned())
                        })
                        .or_else(|| {
                            row.try_get::<Option<i64>, _>(i)
                                .ok()
                                .flatten()
                                .map(|n| n.to_string())
                        })
                        .map(|text| conn.installed(&text))
                })
                .collect()
        })
        .collect();
    conn.close().await.expect("close");
    out
}

/// The largest `MEDIUMINT UNSIGNED` value.
pub const MEDIUMINT_MAX: u32 = 16_777_215;

// --- project fixtures ------------------------------------------------------------------------

/// A Work Item of `kind` titled `title`, with an optional parent, Sprint and Release.
pub fn new_work_item(
    kind: planner_domain::enums::WorkItemKind,
    title: &str,
    parent: Option<planner_domain::entities::ParentRef>,
    sprint: Option<planner_domain::ids::SprintId>,
    release: Option<planner_domain::ids::ReleaseId>,
) -> planner_domain::entities::NewWorkItem {
    planner_domain::entities::NewWorkItem::new(
        kind,
        planner_domain::values::Title::new(title).expect("valid title"),
        planner_domain::values::LongText::new("description").expect("valid text"),
        parent,
        None,
        None,
        None,
        sprint,
        release,
        None,
    )
    .expect("valid work item")
}

/// Creates a Work Item of `kind` with no parent, Sprint or Release (autocommit).
pub async fn create_work_item(
    env: &Env,
    project: &ProjectName,
    kind: planner_domain::enums::WorkItemKind,
) -> planner_domain::ids::WorkItemId {
    create_work_item_with(env, project, &new_work_item(kind, "wi", None, None, None)).await
}

/// Creates the Work Item `new` (autocommit).
pub async fn create_work_item_with(
    env: &Env,
    project: &ProjectName,
    new: &planner_domain::entities::NewWorkItem,
) -> planner_domain::ids::WorkItemId {
    use planner_data::capabilities::ICreateRepository;
    planner_data_mariadb::repositories::project::WorkItemRepository::new(env.pool.clone())
        .create(None, project, new)
        .await
        .expect("create work item")
}

/// Creates a planned Sprint named `name` (autocommit).
pub async fn create_sprint(
    env: &Env,
    project: &ProjectName,
    name: &str,
) -> planner_domain::ids::SprintId {
    use planner_data::capabilities::ICreateRepository;
    planner_data_mariadb::repositories::project::SprintRepository::new(env.pool.clone())
        .create(
            None,
            project,
            &planner_domain::entities::NewSprint::new(
                planner_domain::values::Name200::new(name).expect("valid name"),
                None,
                date(2026, 12, 1),
                date(2026, 12, 14),
            )
            .expect("valid sprint"),
        )
        .await
        .expect("create sprint")
}

/// Creates a Release named `name` (autocommit).
pub async fn create_release(
    env: &Env,
    project: &ProjectName,
    name: &str,
) -> planner_domain::ids::ReleaseId {
    use planner_data::capabilities::ICreateRepository;
    planner_data_mariadb::repositories::project::ReleaseRepository::new(env.pool.clone())
        .create(
            None,
            project,
            &planner_domain::entities::NewRelease::new(
                planner_domain::values::Name200::new(name).expect("valid name"),
                None,
                None,
            ),
        )
        .await
        .expect("create release")
}

/// Creates the tag `name` (simple tag) (autocommit).
pub async fn create_tag(
    env: &Env,
    project: &ProjectName,
    name: &str,
) -> planner_domain::ids::TagId {
    use planner_data::capabilities::ICreateRepository;
    planner_data_mariadb::repositories::project::TagRepository::new(env.pool.clone())
        .create(
            None,
            project,
            &planner_domain::entities::NewTag::new(
                planner_domain::values::TagName::new(name).expect("valid tag name"),
                None,
                None,
                None,
            ),
        )
        .await
        .expect("create tag")
}

/// The database name of `project` (`planner_<project>`).
pub fn database(project: &ProjectName) -> String {
    format!("planner_{}", project.as_str())
}

/// Asserts that `items` is empty, printing them otherwise.
#[track_caller]
pub fn assert_empty<T: Debug>(items: &[T]) {
    assert_eq!(items.len(), 0, "expected no item, got {items:?}");
}

/// The queries of an audit log that a test compares with [`wanted`]: every action, search and
/// interval of dates of the entries of [`audit_entries`], alone and together.
pub fn audit_queries() -> Vec<AuditQuery> {
    let user = |id| UserId::new(id).expect("in range");
    let day = |day| Some(date(2026, 12, day));
    let mut queries = Vec::new();
    for action in [
        None,
        Some(AuditAction::Create),
        Some(AuditAction::Modify),
        Some(AuditAction::Delete),
    ] {
        for search in [
            None,
            Some(AuditSearch::Object(2)),
            Some(AuditSearch::Object(9_999)),
            Some(AuditSearch::Users(vec![user(7)])),
            Some(AuditSearch::Users(vec![user(7), user(300), user(9)])),
            Some(AuditSearch::Users(vec![user(9)])),
            Some(AuditSearch::Users(Vec::new())),
            Some(AuditSearch::Nothing),
        ] {
            for (from, to) in [
                (None, None),
                (day(29), day(30)),
                (day(29), None),
                (None, day(28)),
                (day(30), day(30)),
                (Some(date(1000, 1, 1)), Some(date(9999, 12, 31))),
                (Some(date(9999, 12, 31)), None),
            ] {
                queries.push(AuditQuery {
                    action,
                    search: search.clone(),
                    from,
                    to,
                });
            }
        }
    }
    queries
}

/// Sixty entries for [`audit_queries`]: three actions, users 7, 8 and 300, objects 1 to 5 of the
/// `entities`, at the first and the last millisecond of 28 to 31 December 2026. `changes` gives what a
/// `modify` entry on an entity records; an entity without any has a `create` entry in its place.
pub fn audit_entries<E: Copy>(
    entities: &[E],
    changes: impl Fn(E) -> Option<Vec<AuditChange>>,
) -> Vec<NewAuditEntry<E>> {
    let actions = [
        AuditAction::Create,
        AuditAction::Modify,
        AuditAction::Delete,
    ];
    (0..60_u8)
        .map(|n| {
            let at = usize::from(n);
            let entity = entities[at / 5 % entities.len()];
            let (action, changes) = match actions[at % 3] {
                AuditAction::Modify => match changes(entity) {
                    None => (AuditAction::Create, None),
                    recorded => (AuditAction::Modify, recorded),
                },
                action => (action, None),
            };
            let day = 28 + n / 2 % 4;
            let createddt = if n % 2 == 0 {
                dt_ms(2026, 12, day, (0, 0, 0), 0)
            } else {
                dt_ms(2026, 12, day, (23, 59, 59), 999)
            };
            NewAuditEntry::new(
                createddt,
                UserId::new([7, 8, 300, 7][at / 3 % 4]).expect("in range"),
                DeviceId::new("GUI").expect("valid device"),
                action,
                entity,
                u32::from(n % 5 + 1),
                changes,
            )
            .expect("changes fit the action")
        })
        .collect()
}

/// The entries of `log`, in ascending id, that `query` selects, and the number of each action under
/// the query without its action (BR-AUD-003, FR-AUD-025): what a page must agree with.
pub fn wanted<E: Copy>(
    log: &[AuditEntry<E>],
    query: &AuditQuery,
) -> (Vec<AuditEntryId>, ActionCounts) {
    let mut counts = ActionCounts::default();
    let mut ids = Vec::new();
    for entry in log {
        let found = match &query.search {
            None => true,
            Some(AuditSearch::Object(id)) => entry.entityid() == *id,
            Some(AuditSearch::Users(users)) => users.contains(&entry.user()),
            Some(AuditSearch::Nothing) => false,
        };
        let day = entry.createddt().date();
        if !found
            || query.from.is_some_and(|from| day < from)
            || query.to.is_some_and(|to| to < day)
        {
            continue;
        }
        match entry.action() {
            AuditAction::Create => counts.create += 1,
            AuditAction::Modify => counts.modify += 1,
            AuditAction::Delete => counts.delete += 1,
        }
        if query.action.is_none_or(|action| action == entry.action()) {
            ids.push(entry.id);
        }
    }
    (ids, counts)
}
