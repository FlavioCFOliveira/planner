//! Support of the concurrency tests (`tests/concurrency.rs`, `tests/deadlocks.rs`; testing.md ›
//! Integration tests, Concurrency and Retry; data-integrity-and-concurrency.md L1–L7).
//!
//! * [`TxCounter`]: a `tracing` layer installed once per test binary that counts the
//!   `transaction` spans of the business layer's transaction runner and the `retries` field it
//!   records on them (L4), so a race can report how many transactions were retried.
//! * [`Direct`]: a second runtime pool on the test server's database set, with the MariaDB
//!   repositories, for what the services cannot show: a transaction that holds row locks while
//!   a service call runs, and the stored card positions and assignments behind the board
//!   invariant (FR-KBN-004…006, FR-KBN-021). Implementation types are allowed in
//!   `planner-server/tests` (layered-architecture.md, Dependency rules).
//! * [`race`]: runs two operations concurrently, each started after a small delay that varies
//!   with the iteration, so the repetitions of a race cover both orders.
//!
//! The test files declare `mod support;` before `mod race_support;`.

#![allow(dead_code, reason = "each test binary uses a part of this module")]

use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use planner_business_contracts::error::{BusinessError, Code};
use planner_data::backend::IDataBackend;
use planner_data::capabilities::IReadRepository;
use planner_data::page::LockMode;
use planner_data::repositories::{BoardCardFilter, BoardFilter, WorkItemFilter, WorkItemTagFilter};
use planner_data::source::IDataSource;
use planner_data_mariadb::backend::{DataSource, MariaDb};
use planner_data_mariadb::config::{DbAccount, MariaDbConfig};
use planner_data_mariadb::pool::{RuntimePool, open_pool};
use planner_data_mariadb::repositories::project::{
    BoardCardRepository, BoardRepository, WorkItemRepository, WorkItemTagRepository,
};
use planner_domain::enums::BoardColumnKind;
use planner_domain::ids::{BoardColumnId, WorkItemId};
use planner_domain::values::ProjectName;
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Metadata, Subscriber};
use tracing_subscriber::filter::filter_fn;
use tracing_subscriber::layer::{Context, Layer, SubscriberExt};
use tracing_subscriber::registry::LookupSpan;

use crate::support::TestServer;

// --- retry counting ---------------------------------------------------------------------------

/// Transaction spans opened by the runner since the binary started.
static TRANSACTIONS: AtomicU64 = AtomicU64::new(0);
/// Sum of the `retries` values recorded on them.
static RETRIES: AtomicU64 = AtomicU64::new(0);
/// Transactions whose `retries` was at least 1.
static RETRIED: AtomicU64 = AtomicU64::new(0);

/// The counts of [`TxCounter`] at one moment; [`TxCounts::since`] gives the counts of a race.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TxCounts {
    /// Transactions run by the business layer (`transaction` spans).
    pub transactions: u64,
    /// Retries, all transactions together (L4).
    pub retries: u64,
    /// Transactions retried at least once.
    pub retried: u64,
}

impl TxCounts {
    /// The counts now.
    #[must_use]
    pub fn now() -> Self {
        Self {
            transactions: TRANSACTIONS.load(Ordering::SeqCst),
            retries: RETRIES.load(Ordering::SeqCst),
            retried: RETRIED.load(Ordering::SeqCst),
        }
    }

    /// The counts accumulated since `earlier`.
    #[must_use]
    pub fn since(earlier: Self) -> Self {
        let now = Self::now();
        Self {
            transactions: now.transactions - earlier.transactions,
            retries: now.retries - earlier.retries,
            retried: now.retried - earlier.retried,
        }
    }
}

/// `Innodb_deadlocks` (deadlocks detected, error 1213 given to a victim) of the test container
/// of this process, read with `docker exec` as root; `None` when the Docker CLI or the
/// container is not available. The SQL client crate is reserved to the data layer and the
/// testkit (LA26), so the server tests read the server counter from outside.
#[must_use]
pub fn innodb_deadlocks() -> Option<u64> {
    root_query("SHOW GLOBAL STATUS LIKE 'Innodb_deadlocks'")?
        .split_whitespace()
        .nth(1)?
        .parse()
        .ok()
}

/// The report of the last deadlock (`SHOW ENGINE INNODB STATUS`): the two transactions, their
/// statements and the locks they held and waited for. For the message of a failed assertion.
#[must_use]
pub fn latest_deadlock() -> String {
    root_query("SHOW ENGINE INNODB STATUS")
        .and_then(|status| {
            let status = status.replace("\\n", "\n");
            let (_, report) = status.split_once("LATEST DETECTED DEADLOCK")?;
            Some(report.split("\nTRANSACTIONS\n").next()?.to_owned())
        })
        .unwrap_or_default()
}

/// The answer of the test container of this process to `sql`, run as root with `docker exec`.
pub fn root_query(sql: &str) -> Option<String> {
    use planner_testkit::mariadb::{PID_LABEL, ROOT_PASSWORD};
    use std::process::Command;
    let listed = Command::new("docker")
        .args([
            "ps",
            "-q",
            "--filter",
            &format!("label={PID_LABEL}={}", std::process::id()),
        ])
        .output()
        .ok()?;
    let id = String::from_utf8(listed.stdout).ok()?.trim().to_owned();
    if id.is_empty() || id.contains('\n') {
        return None;
    }
    let status = Command::new("docker")
        .args([
            "exec",
            &id,
            "mariadb",
            "-uroot",
            &format!("-p{ROOT_PASSWORD}"),
            "-N",
            "-B",
            "-e",
            sql,
        ])
        .output()
        .ok()?;
    Some(String::from_utf8_lossy(&status.stdout).into_owned())
}

/// The counts of a race: transactions and retries ([`TxCounts`]) and deadlocks
/// ([`innodb_deadlocks`]).
#[derive(Debug, Clone, Copy)]
pub struct Counts {
    tx: TxCounts,
    deadlocks: Option<u64>,
}

/// What a race accumulated between [`Counts::start`] and [`Counts::finish`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RaceCounts {
    /// Transactions, retries and retried transactions.
    pub tx: TxCounts,
    /// Deadlocks (1213) the server detected; `None` when the counter could not be read.
    pub deadlocks: Option<u64>,
}

impl Counts {
    /// The counts now.
    #[must_use]
    pub fn start() -> Self {
        Self {
            tx: TxCounts::now(),
            deadlocks: innodb_deadlocks(),
        }
    }

    /// The counts accumulated since `self`.
    #[must_use]
    pub fn finish(self) -> RaceCounts {
        RaceCounts {
            tx: TxCounts::since(self.tx),
            deadlocks: self
                .deadlocks
                .zip(innodb_deadlocks())
                .map(|(before, after)| after - before),
        }
    }
}

/// The layer behind [`TxCounts`]: it sees only the `transaction` spans of `planner_business`.
pub struct TxCounter;

/// Reads the `retries` field of a record.
struct RetriesVisitor(Option<u64>);

impl Visit for RetriesVisitor {
    fn record_u64(&mut self, field: &Field, value: u64) {
        if field.name() == "retries" {
            self.0 = Some(value);
        }
    }

    fn record_i64(&mut self, field: &Field, value: i64) {
        if field.name() == "retries" {
            self.0 = u64::try_from(value).ok();
        }
    }

    fn record_debug(&mut self, _field: &Field, _value: &dyn std::fmt::Debug) {}
}

fn is_transaction(metadata: &Metadata<'_>) -> bool {
    metadata.name() == "transaction" && metadata.target().starts_with("planner_business")
}

impl<S> Layer<S> for TxCounter
where
    S: Subscriber + for<'a> LookupSpan<'a>,
{
    fn on_new_span(&self, attrs: &Attributes<'_>, _id: &Id, _ctx: Context<'_, S>) {
        if is_transaction(attrs.metadata()) {
            TRANSACTIONS.fetch_add(1, Ordering::SeqCst);
        }
    }

    fn on_record(&self, id: &Id, values: &Record<'_>, ctx: Context<'_, S>) {
        let Some(span) = ctx.span(id) else { return };
        if !is_transaction(span.metadata()) {
            return;
        }
        let mut visitor = RetriesVisitor(None);
        values.record(&mut visitor);
        if let Some(retries) = visitor.0 {
            RETRIES.fetch_add(retries, Ordering::SeqCst);
            if retries > 0 {
                RETRIED.fetch_add(1, Ordering::SeqCst);
            }
        }
    }
}

/// Installs [`TxCounter`] as the global subscriber, once per test binary. Call it before the
/// first service call of a test.
///
/// # Panics
///
/// Panics when another global subscriber is already installed.
pub fn count_transactions() {
    static INSTALLED: OnceLock<()> = OnceLock::new();
    INSTALLED.get_or_init(|| {
        let subscriber =
            tracing_subscriber::registry().with(TxCounter.with_filter(filter_fn(is_transaction)));
        tracing::subscriber::set_global_default(subscriber).expect("install the counting layer");
    });
}

// --- races --------------------------------------------------------------------------------

/// The start delays of the two sides of repetition `i`: 0–3 ms each, so that over 16
/// repetitions every pair of delays occurs and both sides go first.
#[must_use]
pub fn stagger(i: u32) -> (Duration, Duration) {
    (
        Duration::from_millis(u64::from(i % 4)),
        Duration::from_millis(u64::from((i / 4) % 4)),
    )
}

/// Runs `a` and `b` concurrently on the current task, each after its [`stagger`] delay. Both
/// are boxed: a service call's future is large.
pub fn race<'a, A: 'a, B: 'a>(
    i: u32,
    a: impl Future<Output = A> + 'a,
    b: impl Future<Output = B> + 'a,
) -> Pin<Box<dyn Future<Output = (A, B)> + 'a>> {
    let (delay_a, delay_b) = stagger(i);
    let (a, b) = (Box::pin(a), Box::pin(b));
    Box::pin(async move {
        tokio::join!(
            async {
                if !delay_a.is_zero() {
                    tokio::time::sleep(delay_a).await;
                }
                a.await
            },
            async {
                if !delay_b.is_zero() {
                    tokio::time::sleep(delay_b).await;
                }
                b.await
            }
        )
    })
}

/// The outcome of a service call: `"ok"`, or the refusal code.
#[must_use]
pub fn outcome<T>(result: &Result<T, BusinessError>) -> &'static str {
    match result {
        Ok(_) => "ok",
        Err(error) => error.code().as_str(),
    }
}

/// Fails the test when `result` is a failure no serial order allows: `INTERNAL` (HTTP 500),
/// `RETRY_EXHAUSTED` or `POOL_EXHAUSTED` (HTTP 503).
#[track_caller]
pub fn assert_no_failure<T>(what: &str, result: &Result<T, BusinessError>) {
    if let Err(error) = result {
        assert!(
            !matches!(
                error.code(),
                Code::Internal | Code::RetryExhausted | Code::PoolExhausted
            ),
            "{what}: {} {}",
            error.code().as_str(),
            error.detail()
        );
    }
}

/// Counts of outcome pairs over the repetitions of a race.
#[derive(Debug, Default)]
pub struct Tally(BTreeMap<String, u32>);

impl Tally {
    /// Adds the counts of `other`.
    pub fn merge(&mut self, other: Self) {
        for (outcomes, count) in other.0 {
            *self.0.entry(outcomes).or_default() += count;
        }
    }

    /// Records one repetition.
    pub fn add(&mut self, a: &str, b: &str) {
        *self.0.entry(format!("{a} / {b}")).or_default() += 1;
    }

    /// One line: `RACE name: iterations=…, outcomes {a / b: n, …}, transactions=…, retries=…,
    /// retried=…, deadlocks=…`, printed to stderr (shown with `--nocapture`) and returned.
    pub fn report(&self, name: &str, counts: RaceCounts) -> String {
        let iterations: u32 = self.0.values().sum();
        let outcomes: Vec<String> = self.0.iter().map(|(k, v)| format!("{k}: {v}")).collect();
        let deadlocks = counts
            .deadlocks
            .map_or_else(|| "unknown".to_owned(), |n| n.to_string());
        let line = format!(
            "RACE {name}: iterations={iterations}, outcomes {{{}}}, transactions={}, \
             retries={}, retried={}, deadlocks={deadlocks}",
            outcomes.join(", "),
            counts.tx.transactions,
            counts.tx.retries,
            counts.tx.retried
        );
        eprintln!("{line}");
        line
    }
}

// --- direct database access ----------------------------------------------------------------

/// The transaction type of the MariaDB backend.
pub type Tx = <MariaDb as IDataBackend>::Tx<'static>;

/// A second runtime pool on the server's database set, with the repositories the tests read
/// or lock through.
pub struct Direct {
    pool: RuntimePool,
    source: DataSource,
}

impl Direct {
    /// Opens a pool of at most 4 connections as the runtime account of `server`.
    ///
    /// # Panics
    ///
    /// Panics when the pool cannot be opened.
    pub async fn open(server: &TestServer) -> Self {
        let db = server.db();
        let account = |a: &planner_testkit::Account| DbAccount {
            user: a.user.clone(),
            password: a.password.clone(),
        };
        let mut config = MariaDbConfig::new(
            db.host.clone(),
            account(&db.runtime),
            db.account_host.clone(),
            account(&db.provisioning),
            account(&db.migration),
        );
        config.port = db.port;
        config.pool_max = std::num::NonZeroU32::new(4).expect("4 is not zero");
        let pool = open_pool(&config).await.expect("open the direct pool");
        let source = DataSource::new(pool.clone());
        Self { pool, source }
    }

    /// The pool, for repositories built by the test.
    #[must_use]
    pub fn pool(&self) -> RuntimePool {
        self.pool.clone()
    }

    /// Begins a transaction.
    ///
    /// # Panics
    ///
    /// Panics when no transaction can be begun.
    pub async fn begin(&self) -> Tx {
        self.source
            .begin()
            .await
            .expect("begin a direct transaction")
    }

    /// Commits `tx`.
    ///
    /// # Panics
    ///
    /// Panics when the commit fails.
    pub async fn commit(&self, tx: Tx) {
        self.source.commit(tx).await.expect("commit");
    }

    /// Rolls `tx` back.
    ///
    /// # Panics
    ///
    /// Panics when the rollback fails.
    pub async fn rollback(&self, tx: Tx) {
        self.source.rollback(tx).await.expect("roll back");
    }

    /// Closes the pool.
    pub async fn close(self) {
        self.pool.close().await;
    }

    /// The violations of the board card invariant in `project`, read with S locks, with
    /// [`CardViolations::contents`] and [`CardViolations::positions`] apart. Empty when the
    /// invariant holds.
    ///
    /// # Panics
    ///
    /// Panics when a read fails.
    #[allow(
        clippy::too_many_lines,
        reason = "one read and one check, kept together"
    )]
    pub async fn card_violations(&self, project: &ProjectName) -> CardViolations {
        let mut tx = self.begin().await;
        let boards = BoardRepository::new(self.pool())
            .list_locked(&mut tx, project, &BoardFilter {}, LockMode::Shared)
            .await
            .expect("read the boards");
        let items = WorkItemRepository::new(self.pool())
            .list_locked(
                &mut tx,
                project,
                &WorkItemFilter::default(),
                LockMode::Shared,
            )
            .await
            .expect("read the Work Items");
        let assignments = WorkItemTagRepository::new(self.pool())
            .list_locked(
                &mut tx,
                project,
                &WorkItemTagFilter::default(),
                LockMode::Shared,
            )
            .await
            .expect("read the tag assignments");
        let cards = BoardCardRepository::new(self.pool())
            .list_locked(
                &mut tx,
                project,
                &BoardCardFilter::default(),
                LockMode::Shared,
            )
            .await
            .expect("read the cards");
        self.rollback(tx).await;

        let mut violations = CardViolations::default();
        let mut positions: BTreeMap<BoardColumnId, BTreeMap<u32, WorkItemId>> = BTreeMap::new();
        for card in &cards {
            if let Some(other) = positions
                .entry(card.column())
                .or_default()
                .insert(card.position(), card.wiid())
            {
                violations.positions.push(format!(
                    "column {}: Work Items {} and {} share position {}",
                    card.column().get(),
                    other.get(),
                    card.wiid().get(),
                    card.position()
                ));
            }
        }
        let carried: BTreeSet<(WorkItemId, planner_domain::ids::TagId)> =
            assignments.iter().map(|a| (a.wiid(), a.tag())).collect();
        for board in &boards {
            let columns: BTreeSet<BoardColumnId> = board.columns().iter().map(|c| c.id).collect();
            for item in &items {
                let expected: BTreeSet<BoardColumnId> = if item.closeddt().is_some() {
                    board
                        .columns()
                        .iter()
                        .filter(|c| c.kind == BoardColumnKind::Closed)
                        .map(|c| c.id)
                        .collect()
                } else {
                    let tagged: BTreeSet<BoardColumnId> = board
                        .columns()
                        .iter()
                        .filter(|c| match c.kind {
                            BoardColumnKind::Tag(tag) => carried.contains(&(item.id, tag)),
                            _ => false,
                        })
                        .map(|c| c.id)
                        .collect();
                    if tagged.is_empty() {
                        board
                            .columns()
                            .iter()
                            .filter(|c| c.kind == BoardColumnKind::Open)
                            .map(|c| c.id)
                            .collect()
                    } else {
                        tagged
                    }
                };
                let actual: BTreeSet<BoardColumnId> = cards
                    .iter()
                    .filter(|c| c.wiid() == item.id && columns.contains(&c.column()))
                    .map(planner_domain::entities::BoardCard::column)
                    .collect();
                if expected != actual {
                    violations.contents.push(format!(
                        "board {}: Work Item {} has cards in {:?}, expected {:?}",
                        board.id.get(),
                        item.id.get(),
                        actual.iter().map(|c| c.get()).collect::<Vec<_>>(),
                        expected.iter().map(|c| c.get()).collect::<Vec<_>>()
                    ));
                }
            }
        }
        violations
    }
}

/// The violations of the board card invariant found by [`Direct::card_violations`].
#[derive(Debug, Default)]
pub struct CardViolations {
    /// Contents (FR-KBN-004…006): on every board, a closed Work Item has exactly its card in
    /// `closed`; an open one has a card in each tag column whose tag it carries or, carrying
    /// none, exactly its card in `open`.
    pub contents: Vec<String>,
    /// Positions (FR-KBN-021): no two cards of one column share a position.
    pub positions: Vec<String>,
}

impl CardViolations {
    /// True when the invariant holds.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.contents.is_empty() && self.positions.is_empty()
    }
}
