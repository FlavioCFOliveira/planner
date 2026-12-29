//! The L3 deadlock pairs in raw SQL, before and after the lock-order fix (task #182;
//! data-integrity-and-concurrency.md L3; task #181, commits `73b1abf` and `ac43c44`).
//!
//! Each test replays one pair of operations as the locking statements they issue, in two
//! sessions of the runtime account on a fresh project database, step by step:
//!
//! * **before**: the lock order of the code before #181. The pair deadlocks: exactly one
//!   session gets error 1213, the other completes, and the server's `Innodb_deadlocks` grows
//!   by one;
//! * **after**: the same statements in the order of the current code (an operation that changes the
//!   boards or a tag's name alone in the project, X on its `projects` row; the columns a card enters
//!   X, after the Work Item and before any card; READ COMMITTED; the link changes one after the other
//!   under the `project_settings` row; the first-administrator scan before the own row). The second
//!   session waits for the first only where the test says so, then completes: no 1213,
//!   `Innodb_deadlocks` unchanged. (L3, L10…L12; rmp #303, #306.)
//!
//! The statements mirror the repositories' locking reads and writes (`FOR UPDATE` is X,
//! `LOCK IN SHARE MODE` is S); the steps that do not take a conflicting lock are left out.
//! Like the repositories, the locking reads select whole rows in primary-key order: an S read
//! served by a covering secondary index locks no clustered record, so it would not show the
//! conflicts. The
//! same pairs run through the services of the current server, 50 times each, in
//! `crates/planner-server/tests/deadlocks.rs`. The "after" halves are written by hand: that the
//! repositories issue such statements is proved there and, step by step on the repositories, in
//! `lock_order.rs`.

mod support_repo;

use std::time::Duration;

use planner_testkit::DbSet;
use sqlx::mysql::{MySqlConnection, MySqlDatabaseError};
use sqlx::{AssertSqlSafe, Connection as _};
use support_repo::{Env, database};
use tokio::sync::{mpsc, oneshot};

/// MariaDB `ER_LOCK_DEADLOCK`.
const DEADLOCK: u16 = 1213;

/// How long a statement may run before it is taken as waiting for a lock.
const WAITING: Duration = Duration::from_millis(500);

/// How long a waiting statement may take to complete once the lock is free (below the 5 s
/// lock wait timeout).
const SETTLE: Duration = Duration::from_secs(3);

/// The result of one statement: the server error number on failure.
type Outcome = Result<(), u16>;

/// One connection of the runtime account, driven statement by statement from the test; each
/// statement runs on a task of its own, so the test can go on while it waits for a lock.
struct Session {
    name: &'static str,
    commands: mpsc::UnboundedSender<(String, oneshot::Sender<Outcome>)>,
    pending: Option<(String, oneshot::Receiver<Outcome>)>,
}

impl Session {
    async fn open(set: &DbSet, name: &'static str) -> Self {
        let mut conn = MySqlConnection::connect(&set.url(&set.runtime))
            .await
            .expect("connect a session");
        sqlx::raw_sql("SET SESSION innodb_lock_wait_timeout = 5")
            .execute(&mut conn)
            .await
            .expect("set the lock wait timeout");
        let (commands, mut receiver) =
            mpsc::unbounded_channel::<(String, oneshot::Sender<Outcome>)>();
        tokio::spawn(async move {
            while let Some((sql, reply)) = receiver.recv().await {
                let outcome = sqlx::raw_sql(AssertSqlSafe(sql))
                    .execute(&mut conn)
                    .await
                    .map(drop)
                    .map_err(|error| {
                        error
                            .as_database_error()
                            .and_then(|db| db.try_downcast_ref::<MySqlDatabaseError>())
                            .map_or(0, MySqlDatabaseError::number)
                    });
                let _ = reply.send(outcome);
            }
            let _ = conn.close().await;
        });
        Self {
            name,
            commands,
            pending: None,
        }
    }

    fn send(&self, sql: &str) -> oneshot::Receiver<Outcome> {
        let (reply, outcome) = oneshot::channel();
        self.commands
            .send((sql.to_owned(), reply))
            .expect("the session task is running");
        outcome
    }

    /// Runs `sql`, which must complete at once and succeed.
    async fn ok(&self, sql: &str) {
        assert!(
            self.pending.is_none(),
            "{}: a statement is waiting",
            self.name
        );
        if let Err(number) = self.try_run(sql).await {
            panic!("{}: {sql}: error {number}", self.name);
        }
    }

    /// Sends `sql`, which must wait for a lock; it stays pending.
    async fn waits(&mut self, sql: &str) {
        let mut outcome = self.send(sql);
        if let Ok(done) = tokio::time::timeout(WAITING, &mut outcome).await {
            panic!(
                "{}: {sql}: expected to wait for a lock, completed with {done:?}",
                self.name
            );
        }
        self.pending = Some((sql.to_owned(), outcome));
    }

    /// The outcome of the pending statement, once the lock it waits for is free.
    async fn resumed(&mut self) -> Outcome {
        let (sql, outcome) = self
            .pending
            .take()
            .unwrap_or_else(|| panic!("{}: no statement is waiting", self.name));
        settle(self.name, &sql, outcome).await
    }

    /// Runs `sql`; its outcome, which may be a deadlock.
    async fn try_run(&self, sql: &str) -> Outcome {
        settle(self.name, sql, self.send(sql)).await
    }
}

/// The outcome of `sql` on session `name`, which must arrive within [`SETTLE`].
async fn settle(name: &str, sql: &str, outcome: oneshot::Receiver<Outcome>) -> Outcome {
    tokio::time::timeout(SETTLE, outcome)
        .await
        .unwrap_or_else(|elapsed| panic!("{name}: {sql}: still waiting ({elapsed})"))
        .unwrap_or_else(|ended| panic!("{name}: the session task ended: {ended}"))
}

/// A fresh project database with the rows of every pair, and an observer connection.
struct Fixture {
    env: Env,
    db: String,
    observer: MySqlConnection,
}

impl Fixture {
    /// Rows: tags 1 `applied` and 2 `doing`; board 1 with `open` (column 1), `closed`
    /// (column 2) and the tag column of tag 2 (column 3, position 1); Work Items 1–3, Work
    /// Item 1 carrying tag 2 (card in column 3), Work Item 2 carrying tag 1, which is no column
    /// of board 1, so Work Items 2 and 3 are in `open` at positions 1 and 2; users 1
    /// (administrator), 2 and 3 (`planner`).
    async fn new() -> Self {
        let (env, project) = Env::project().await;
        let db = database(&project);
        let mut observer = MySqlConnection::connect(&env.set.url(&env.set.runtime))
            .await
            .expect("connect the observer");
        let rows = format!(
            "INSERT INTO `{db}`.`tags` (id, name) VALUES (1, 'applied'), (2, 'doing'); \
             INSERT INTO `{db}`.`boards` (id, name) VALUES (1, 'flow'); \
             INSERT INTO `{db}`.`board_columns` (id, board_id, kind, tag_id, position) VALUES \
               (1, 1, 'open', NULL, NULL), (2, 1, 'closed', NULL, NULL), (3, 1, 'tag', 2, 1); \
             INSERT INTO `{db}`.`work_items` (id, kind, title, description) VALUES \
               (1, 'task', 'w1', 'd'), (2, 'task', 'w2', 'd'), (3, 'task', 'w3', 'd'); \
             INSERT INTO `{db}`.`work_item_tags` (work_item_id, tag_id) VALUES (1, 2), (2, 1); \
             INSERT INTO `{db}`.`board_cards` (column_id, work_item_id, position) VALUES \
               (3, 1, 1), (1, 2, 1), (1, 3, 2); \
             INSERT INTO `planner`.`projects` (id, name, state) VALUES (1, 'alpha', 'active'); \
             INSERT INTO `planner`.`users` (id, idp_subject, is_admin) VALUES \
               (1, 'admin', 1), (2, 'target', 0), (3, 'first-admin', 0)"
        );
        sqlx::raw_sql(AssertSqlSafe(rows))
            .execute(&mut observer)
            .await
            .expect("insert the rows");
        Self { env, db, observer }
    }

    async fn sessions(&self) -> (Session, Session) {
        (
            Session::open(&self.env.set, "A").await,
            Session::open(&self.env.set, "B").await,
        )
    }

    /// `Innodb_deadlocks`: deadlocks the server has detected since it started.
    async fn deadlocks(&mut self) -> u64 {
        let (_, value): (String, String) =
            sqlx::query_as("SHOW GLOBAL STATUS LIKE 'Innodb_deadlocks'")
                .fetch_one(&mut self.observer)
                .await
                .expect("read Innodb_deadlocks");
        value.parse().expect("a number")
    }

    /// `sql` with every `{db}` replaced by the project database.
    fn sql(&self, sql: &str) -> String {
        sql.replace("{db}", &self.db)
    }
}

/// The closing step of a deadlocking interleaving: `closer` runs `sql` while `waiter` waits.
/// Exactly one of them gets 1213; the other completes; the survivor commits and the victim
/// rolls back (`InnoDB` has already rolled back its transaction). Returns the victim's name.
async fn deadlock(closer: &Session, waiter: &mut Session, sql: &str) -> &'static str {
    let (by_closer, by_waiter) = tokio::join!(closer.try_run(sql), waiter.resumed());
    let victim = match (by_closer, by_waiter) {
        (Err(DEADLOCK), Ok(())) => closer,
        (Ok(()), Err(DEADLOCK)) => &*waiter,
        other => panic!("expected one 1213 and one success, got {other:?}"),
    };
    let survivor = if victim.name == closer.name {
        &*waiter
    } else {
        closer
    };
    survivor.ok("COMMIT").await;
    victim.ok("ROLLBACK").await;
    victim.name
}

/// The "before" half: `prefix` runs, the deadlock closes, and the counter grows by one.
async fn assert_deadlocks(
    fixture: &mut Fixture,
    name: &str,
    run: impl AsyncFnOnce(&Fixture) -> &'static str,
) {
    let before = fixture.deadlocks().await;
    let victim = run(fixture).await;
    let after = fixture.deadlocks().await;
    eprintln!(
        "PAIR {name} before the fix: 1213 to session {victim}; Innodb_deadlocks +{}",
        after - before
    );
    assert_eq!(after - before, 1, "{name}: one deadlock detected");
}

/// The "after" half: the second session waits, then completes; the counter does not move.
async fn assert_no_deadlock(fixture: &mut Fixture, name: &str, run: impl AsyncFnOnce(&Fixture)) {
    let before = fixture.deadlocks().await;
    run(fixture).await;
    let after = fixture.deadlocks().await;
    eprintln!(
        "PAIR {name} after the fix: B waited, then completed; Innodb_deadlocks +{}",
        after - before
    );
    assert_eq!(after, before, "{name}: no deadlock detected");
}

/// Board configuration change (B) against a Work Item close (A). Before: the close took X on
/// the Work Item, then S on the boards for the card sync; the change took X on the board and
/// its columns, then inserted the new column's cards, whose foreign-key check takes S on the
/// Work Item. After: the change waits, alone in the project, for the close.
#[tokio::test]
async fn board_update_vs_close() {
    let mut fixture = Fixture::new().await;
    assert_deadlocks(
        &mut fixture,
        "board update vs close",
        async |f: &Fixture| {
            let (mut a, b) = f.sessions().await;
            a.ok("BEGIN").await;
            a.ok(&f.sql("SELECT * FROM `{db}`.work_items WHERE id = 2 FOR UPDATE"))
                .await;
            a.ok(&f.sql("UPDATE `{db}`.work_items SET closeddt = UTC_TIMESTAMP() WHERE id = 2"))
                .await;
            b.ok("BEGIN").await;
            b.ok(&f.sql("SELECT * FROM `{db}`.boards WHERE id = 1 FOR UPDATE"))
                .await;
            b.ok(&f.sql(
                "SELECT * FROM `{db}`.board_columns WHERE board_id = 1 ORDER BY id FOR UPDATE",
            ))
            .await;
            a.waits(&f.sql("SELECT * FROM `{db}`.boards ORDER BY id LOCK IN SHARE MODE"))
                .await;
            b.ok(&f.sql(
                "INSERT INTO `{db}`.board_columns (id, board_id, kind, tag_id, position) \
             VALUES (4, 1, 'tag', 1, 2)",
            ))
            .await;
            deadlock(&b, &mut a, &f.sql(
            "INSERT INTO `{db}`.board_cards (column_id, work_item_id, position) VALUES (4, 2, 1)",
        ))
        .await
        },
    )
    .await;
    // Reset what the survivor committed.
    sqlx::raw_sql(AssertSqlSafe(fixture.sql(
        "UPDATE `{db}`.work_items SET closeddt = NULL WHERE id = 2; \
         DELETE FROM `{db}`.board_columns WHERE id = 4",
    )))
    .execute(&mut fixture.observer)
    .await
    .expect("reset");

    assert_no_deadlock(&mut fixture, "board update vs close", async |f: &Fixture| {
        let (a, mut b) = f.sessions().await;
        a.ok("SET TRANSACTION ISOLATION LEVEL READ COMMITTED").await;
        a.ok("BEGIN").await;
        a.ok("SELECT * FROM `planner`.projects WHERE id = 1 LOCK IN SHARE MODE").await;
        a.ok(&f.sql("SELECT * FROM `{db}`.work_items WHERE id = 2 FOR UPDATE")).await;
        a.ok(&f.sql("UPDATE `{db}`.work_items SET closeddt = UTC_TIMESTAMP() WHERE id = 2")).await;
        b.ok("SET TRANSACTION ISOLATION LEVEL READ COMMITTED").await;
        b.ok("BEGIN").await;
        b.waits("SELECT * FROM `planner`.projects WHERE id = 1 FOR UPDATE").await;
        a.ok(&f.sql("SELECT * FROM `{db}`.board_columns WHERE id = 2 FOR UPDATE")).await;
        a.ok(&f.sql("SELECT MAX(position) FROM `{db}`.board_cards WHERE column_id = 2")).await;
        a.ok(&f.sql("INSERT INTO `{db}`.board_cards (column_id, work_item_id, position) VALUES (2, 2, 1)")).await;
        a.ok(&f.sql("DELETE FROM `{db}`.board_cards WHERE column_id = 1 AND work_item_id = 2")).await;
        a.ok("COMMIT").await;
        assert_eq!(b.resumed().await, Ok(()));
        b.ok(&f.sql("SELECT * FROM `{db}`.boards WHERE id = 1 FOR UPDATE")).await;
        b.ok(&f.sql("SELECT * FROM `{db}`.board_columns WHERE board_id = 1 ORDER BY id FOR UPDATE")).await;
        b.ok(&f.sql("INSERT INTO `{db}`.board_columns (id, board_id, kind, tag_id, position) VALUES (4, 1, 'tag', 1, 2)")).await;
        b.ok(&f.sql("INSERT INTO `{db}`.board_cards (column_id, work_item_id, position) VALUES (4, 2, 1)")).await;
        b.ok("COMMIT").await;
    })
    .await;
}

/// Two card syncs (two Work Item creations appending to `open`). Before: each read every board
/// and column with S, then asked for X on the target column. After: neither locks a column before
/// it puts its card there, X at once.
#[tokio::test]
async fn two_concurrent_card_syncs() {
    let mut fixture = Fixture::new().await;
    assert_deadlocks(&mut fixture, "two card syncs", async |f: &Fixture| {
        let (mut a, b) = f.sessions().await;
        for (s, id) in [(&a, 10), (&b, 11)] {
            s.ok("BEGIN").await;
            s.ok(&f.sql(&format!(
                "INSERT INTO `{{db}}`.work_items (id, kind, title, description) \
                 VALUES ({id}, 'task', 'new', 'd')"
            )))
            .await;
            s.ok(&f.sql("SELECT * FROM `{db}`.boards ORDER BY id LOCK IN SHARE MODE"))
                .await;
            s.ok(&f.sql("SELECT * FROM `{db}`.board_columns ORDER BY id LOCK IN SHARE MODE"))
                .await;
        }
        a.waits(&f.sql("SELECT * FROM `{db}`.board_columns WHERE id = 1 FOR UPDATE"))
            .await;
        deadlock(
            &b,
            &mut a,
            &f.sql("SELECT * FROM `{db}`.board_columns WHERE id = 1 FOR UPDATE"),
        )
        .await
    })
    .await;

    assert_no_deadlock(&mut fixture, "two card syncs", async |f: &Fixture| {
        // Both are created at once; only the end of the first, once it holds the column, is waited for.
        let (a, mut b) = f.sessions().await;
        a.ok("SET TRANSACTION ISOLATION LEVEL READ COMMITTED").await;
        a.ok("BEGIN").await;
        b.ok("SET TRANSACTION ISOLATION LEVEL READ COMMITTED").await;
        b.ok("BEGIN").await;
        a.ok("SELECT * FROM `planner`.projects WHERE id = 1 LOCK IN SHARE MODE").await;
        b.ok("SELECT * FROM `planner`.projects WHERE id = 1 LOCK IN SHARE MODE").await;
        a.ok(&f.sql("INSERT INTO `{db}`.work_items (id, kind, title, description) VALUES (20, 'task', 'new', 'd')")).await;
        b.ok(&f.sql("INSERT INTO `{db}`.work_items (id, kind, title, description) VALUES (21, 'task', 'new', 'd')")).await;
        a.ok(&f.sql("SELECT * FROM `{db}`.board_columns WHERE id = 1 FOR UPDATE")).await;
        a.ok(&f.sql("SELECT MAX(position) FROM `{db}`.board_cards WHERE column_id = 1")).await;
        a.ok(&f.sql("INSERT INTO `{db}`.board_cards (column_id, work_item_id, position) VALUES (1, 20, 3)")).await;
        b.waits(&f.sql("SELECT * FROM `{db}`.board_columns WHERE id = 1 FOR UPDATE")).await;
        a.ok("COMMIT").await;
        assert_eq!(b.resumed().await, Ok(()));
        b.ok(&f.sql("SELECT MAX(position) FROM `{db}`.board_cards WHERE column_id = 1")).await;
        b.ok(&f.sql("INSERT INTO `{db}`.board_cards (column_id, work_item_id, position) VALUES (1, 21, 4)")).await;
        b.ok("COMMIT").await;
    })
    .await;
}

/// Two reorders of one column. Before: S on the board and its columns, then X on the column.
/// After: X on the one column, at once.
#[tokio::test]
async fn two_reorders_of_one_board() {
    let mut fixture = Fixture::new().await;
    assert_deadlocks(&mut fixture, "two reorders", async |f: &Fixture| {
        let (mut a, b) = f.sessions().await;
        for s in [&a, &b] {
            s.ok("BEGIN").await;
            s.ok(&f.sql("SELECT * FROM `{db}`.boards WHERE id = 1 LOCK IN SHARE MODE"))
                .await;
            s.ok(
                &f.sql("SELECT * FROM `{db}`.board_columns WHERE board_id = 1 ORDER BY id LOCK IN SHARE MODE")
            )
            .await;
        }
        a.waits(&f.sql("SELECT * FROM `{db}`.board_columns WHERE id = 1 FOR UPDATE"))
            .await;
        deadlock(
            &b,
            &mut a,
            &f.sql("SELECT * FROM `{db}`.board_columns WHERE id = 1 FOR UPDATE"),
        )
        .await
    })
    .await;

    assert_no_deadlock(&mut fixture, "two reorders", async |f: &Fixture| {
        let (a, mut b) = f.sessions().await;
        a.ok("SET TRANSACTION ISOLATION LEVEL READ COMMITTED").await;
        a.ok("BEGIN").await;
        b.ok("SET TRANSACTION ISOLATION LEVEL READ COMMITTED").await;
        b.ok("BEGIN").await;
        a.ok("SELECT * FROM `planner`.projects WHERE id = 1 LOCK IN SHARE MODE").await;
        b.ok("SELECT * FROM `planner`.projects WHERE id = 1 LOCK IN SHARE MODE").await;
        a.ok(&f.sql("SELECT * FROM `{db}`.board_columns WHERE id = 1 FOR UPDATE")).await;
        a.ok(&f.sql("SELECT * FROM `{db}`.board_cards WHERE column_id = 1 FOR UPDATE")).await;
        b.waits(&f.sql("SELECT * FROM `{db}`.board_columns WHERE id = 1 FOR UPDATE")).await;
        a.ok(&f.sql("UPDATE `{db}`.board_cards SET position = 3 - position WHERE column_id = 1 AND work_item_id IN (2, 3)")).await;
        a.ok("COMMIT").await;
        assert_eq!(b.resumed().await, Ok(()));
        b.ok(&f.sql("SELECT * FROM `{db}`.board_cards WHERE column_id = 1 FOR UPDATE")).await;
        b.ok(&f.sql("UPDATE `{db}`.board_cards SET position = 3 - position WHERE column_id = 1 AND work_item_id IN (2, 3)")).await;
        b.ok("COMMIT").await;
    })
    .await;
}

/// Tag 1 applied to Work Item 1 (A) while tag 2, which Work Item 1 carries and which defines a
/// column of board 1, is deleted (B). Before: the application held X on the Work Item and
/// asked for S on the boards for the card sync; the deletion held X on the tag, its
/// assignments and the board, then appended the Work Item to `open`, a `board_cards` insert
/// whose foreign-key check takes S on the Work Item. After: the deletion waits, alone in the project,
/// for the application.
#[tokio::test]
async fn tag_apply_vs_tag_delete() {
    let mut fixture = Fixture::new().await;
    assert_deadlocks(
        &mut fixture,
        "tag apply vs tag delete",
        async |f: &Fixture| {
            let (mut a, b) = f.sessions().await;
            a.ok("BEGIN").await;
            a.ok(&f.sql("SELECT * FROM `{db}`.work_items WHERE id = 1 FOR UPDATE"))
                .await;
            a.ok(&f.sql("SELECT * FROM `{db}`.tags WHERE id = 1 LOCK IN SHARE MODE"))
                .await;
            a.ok(&f.sql("INSERT INTO `{db}`.work_item_tags (work_item_id, tag_id) VALUES (1, 1)"))
                .await;
            b.ok("BEGIN").await;
            b.ok(&f.sql("SELECT * FROM `{db}`.tags WHERE id = 2 FOR UPDATE"))
                .await;
            b.ok(&f.sql("SELECT * FROM `{db}`.work_item_tags WHERE tag_id = 2 FOR UPDATE"))
                .await;
            b.ok(&f.sql("SELECT * FROM `{db}`.boards WHERE id = 1 FOR UPDATE"))
                .await;
            b.ok(&f.sql(
                "SELECT * FROM `{db}`.board_columns WHERE board_id = 1 ORDER BY id FOR UPDATE",
            ))
            .await;
            a.waits(&f.sql("SELECT * FROM `{db}`.boards ORDER BY id LOCK IN SHARE MODE"))
                .await;
            b.ok(&f.sql("DELETE FROM `{db}`.tags WHERE id = 2")).await;
            deadlock(&b, &mut a, &f.sql(
            "INSERT INTO `{db}`.board_cards (column_id, work_item_id, position) VALUES (1, 1, 3)",
        ))
        .await
        },
    )
    .await;
    // Reset to the fixture rows: drop and rebuild is simpler than undoing the survivor.
    drop(fixture);
    let mut fixture = Fixture::new().await;

    assert_no_deadlock(&mut fixture, "tag apply vs tag delete", async |f: &Fixture| {
        let (a, mut b) = f.sessions().await;
        a.ok("SET TRANSACTION ISOLATION LEVEL READ COMMITTED").await;
        a.ok("BEGIN").await;
        a.ok("SELECT * FROM `planner`.projects WHERE id = 1 LOCK IN SHARE MODE").await;
        a.ok(&f.sql("SELECT * FROM `{db}`.work_items WHERE id = 1 FOR UPDATE")).await;
        a.ok(&f.sql("SELECT * FROM `{db}`.tags WHERE id = 1 LOCK IN SHARE MODE")).await;
        a.ok(&f.sql("INSERT INTO `{db}`.work_item_tags (work_item_id, tag_id) VALUES (1, 1)")).await;
        b.ok("SET TRANSACTION ISOLATION LEVEL READ COMMITTED").await;
        b.ok("BEGIN").await;
        b.waits("SELECT * FROM `planner`.projects WHERE id = 1 FOR UPDATE").await;
        a.ok("COMMIT").await;
        assert_eq!(b.resumed().await, Ok(()));
        b.ok(&f.sql("SELECT * FROM `{db}`.boards ORDER BY id FOR UPDATE")).await;
        b.ok(&f.sql("SELECT * FROM `{db}`.board_columns ORDER BY id FOR UPDATE")).await;
        b.ok(&f.sql("SELECT * FROM `{db}`.work_items ORDER BY id LOCK IN SHARE MODE")).await;
        b.ok(&f.sql("SELECT * FROM `{db}`.tags WHERE id = 2 FOR UPDATE")).await;
        b.ok(&f.sql("SELECT * FROM `{db}`.work_item_tags WHERE tag_id = 2 FOR UPDATE")).await;
        b.ok(&f.sql("DELETE FROM `{db}`.tags WHERE id = 2")).await;
        b.ok(&f.sql("INSERT INTO `{db}`.board_cards (column_id, work_item_id, position) VALUES (1, 1, 3)")).await;
        b.ok("COMMIT").await;
    })
    .await;
}

/// User deactivation (B, of user 2 by administrator 1) against a first-administrator login
/// of user 3 (A). Before: the login locked its own row X, then scanned the administrators
/// with S (`is_admin = 1` has no index: every row); the deactivation scans them with X. After:
/// the login scans with X first, then reads its own row, already held.
#[tokio::test]
async fn deactivation_vs_first_admin_login() {
    let mut fixture = Fixture::new().await;
    assert_deadlocks(
        &mut fixture,
        "deactivation vs first-admin login",
        async |f: &Fixture| {
            let (a, mut b) = f.sessions().await;
            a.ok("BEGIN").await;
            a.ok("SELECT * FROM `planner`.users WHERE id = 3 FOR UPDATE")
                .await;
            b.ok("BEGIN").await;
            b.waits("SELECT * FROM `planner`.users WHERE is_admin = 1 FOR UPDATE")
                .await;
            deadlock(
                &a,
                &mut b,
                "SELECT * FROM `planner`.users WHERE is_admin = 1 LOCK IN SHARE MODE",
            )
            .await
        },
    )
    .await;
    // Reset: the deactivation side wrote nothing before its scan, the login side nothing.

    assert_no_deadlock(
        &mut fixture,
        "deactivation vs first-admin login",
        async |f: &Fixture| {
            let (a, mut b) = f.sessions().await;
            a.ok("BEGIN").await;
            a.ok("SELECT * FROM `planner`.users WHERE is_admin = 1 FOR UPDATE")
                .await;
            a.ok("SELECT * FROM `planner`.users WHERE id = 3 FOR UPDATE")
                .await;
            b.ok("BEGIN").await;
            b.waits("SELECT * FROM `planner`.users WHERE is_admin = 1 FOR UPDATE")
                .await;
            a.ok("COMMIT").await;
            assert_eq!(b.resumed().await, Ok(()));
            b.ok("UPDATE `planner`.users SET is_deactivated = 1 WHERE id = 2")
                .await;
            b.ok("COMMIT").await;
        },
    )
    .await;
}

/// Two blocking links between different Work Items of one project (rmp #306). Before: each read the
/// link sets of its ends with S, whose gaps are those of the other's while the table is empty or its
/// links are few, and only then took the `project_settings` row, so the first insert waited for the gap
/// of the second transaction, and the second for that row. After: the row first, before any Work Item
/// and any link, at READ COMMITTED: the second waits, and nothing else.
#[tokio::test]
async fn two_blocking_links_of_different_work_items() {
    let mut fixture = Fixture::new().await;
    sqlx::raw_sql(AssertSqlSafe(fixture.sql(
        "INSERT INTO `{db}`.work_items (id, kind, title, description) VALUES (30, 'issue', 'i', 'd'), (31, 'issue', 'j', 'd')",
    )))
    .execute(&mut fixture.observer)
    .await
    .expect("two Issues");
    assert_deadlocks(&mut fixture, "two links", async |f: &Fixture| {
        let (mut a, b) = f.sessions().await;
        a.ok("BEGIN").await;
        a.ok(&f.sql("SELECT * FROM `{db}`.work_items WHERE id = 2 LOCK IN SHARE MODE")).await;
        a.ok(&f.sql("SELECT * FROM `{db}`.work_items WHERE id = 30 LOCK IN SHARE MODE")).await;
        a.ok(&f.sql("SELECT * FROM `{db}`.blockings WHERE blocker_id = 2 LOCK IN SHARE MODE")).await;
        a.ok(&f.sql("SELECT * FROM `{db}`.blockings WHERE blocked_id = 2 LOCK IN SHARE MODE")).await;
        a.ok(&f.sql("SELECT * FROM `{db}`.blockings WHERE blocker_id = 30 LOCK IN SHARE MODE")).await;
        a.ok(&f.sql("SELECT * FROM `{db}`.blockings WHERE blocked_id = 30 LOCK IN SHARE MODE")).await;
        b.ok("BEGIN").await;
        b.ok(&f.sql("SELECT * FROM `{db}`.work_items WHERE id = 3 LOCK IN SHARE MODE")).await;
        b.ok(&f.sql("SELECT * FROM `{db}`.work_items WHERE id = 31 LOCK IN SHARE MODE")).await;
        b.ok(&f.sql("SELECT * FROM `{db}`.blockings WHERE blocker_id = 3 LOCK IN SHARE MODE")).await;
        b.ok(&f.sql("SELECT * FROM `{db}`.blockings WHERE blocked_id = 3 LOCK IN SHARE MODE")).await;
        b.ok(&f.sql("SELECT * FROM `{db}`.blockings WHERE blocker_id = 31 LOCK IN SHARE MODE")).await;
        b.ok(&f.sql("SELECT * FROM `{db}`.blockings WHERE blocked_id = 31 LOCK IN SHARE MODE")).await;
        a.ok(&f.sql("SELECT * FROM `{db}`.project_settings WHERE id = 1 FOR UPDATE")).await;
        a.waits(&f.sql("INSERT INTO `{db}`.blockings (blocker_id, blocker_kind, blocked_id) VALUES (30, 'issue', 2)")).await;
        deadlock(&b, &mut a, &f.sql("SELECT * FROM `{db}`.project_settings WHERE id = 1 FOR UPDATE")).await
    })
    .await;
    sqlx::raw_sql(AssertSqlSafe(fixture.sql("DELETE FROM `{db}`.blockings")))
        .execute(&mut fixture.observer)
        .await
        .expect("reset");

    assert_no_deadlock(&mut fixture, "two links", async |f: &Fixture| {
        let (a, mut b) = f.sessions().await;
        a.ok("SET TRANSACTION ISOLATION LEVEL READ COMMITTED").await;
        a.ok("BEGIN").await;
        b.ok("SET TRANSACTION ISOLATION LEVEL READ COMMITTED").await;
        b.ok("BEGIN").await;
        a.ok("SELECT * FROM `planner`.projects WHERE id = 1 LOCK IN SHARE MODE").await;
        b.ok("SELECT * FROM `planner`.projects WHERE id = 1 LOCK IN SHARE MODE").await;
        a.ok(&f.sql("SELECT * FROM `{db}`.project_settings WHERE id = 1 FOR UPDATE")).await;
        b.waits(&f.sql("SELECT * FROM `{db}`.project_settings WHERE id = 1 FOR UPDATE")).await;
        a.ok(&f.sql("SELECT * FROM `{db}`.work_items WHERE id = 2 LOCK IN SHARE MODE")).await;
        a.ok(&f.sql("SELECT * FROM `{db}`.work_items WHERE id = 30 LOCK IN SHARE MODE")).await;
        a.ok(&f.sql("SELECT * FROM `{db}`.blockings WHERE blocker_id = 2 LOCK IN SHARE MODE")).await;
        a.ok(&f.sql("SELECT * FROM `{db}`.blockings WHERE blocked_id = 2 LOCK IN SHARE MODE")).await;
        a.ok(&f.sql("SELECT * FROM `{db}`.blockings WHERE blocker_id = 30 LOCK IN SHARE MODE")).await;
        a.ok(&f.sql("SELECT * FROM `{db}`.blockings WHERE blocked_id = 30 LOCK IN SHARE MODE")).await;
        a.ok(&f.sql("INSERT INTO `{db}`.blockings (blocker_id, blocker_kind, blocked_id) VALUES (30, 'issue', 2)")).await;
        a.ok("COMMIT").await;
        assert_eq!(b.resumed().await, Ok(()));
        b.ok(&f.sql("SELECT * FROM `{db}`.work_items WHERE id = 3 LOCK IN SHARE MODE")).await;
        b.ok(&f.sql("SELECT * FROM `{db}`.work_items WHERE id = 31 LOCK IN SHARE MODE")).await;
        b.ok(&f.sql("SELECT * FROM `{db}`.blockings WHERE blocker_id = 3 LOCK IN SHARE MODE")).await;
        b.ok(&f.sql("SELECT * FROM `{db}`.blockings WHERE blocked_id = 3 LOCK IN SHARE MODE")).await;
        b.ok(&f.sql("SELECT * FROM `{db}`.blockings WHERE blocker_id = 31 LOCK IN SHARE MODE")).await;
        b.ok(&f.sql("SELECT * FROM `{db}`.blockings WHERE blocked_id = 31 LOCK IN SHARE MODE")).await;
        b.ok(&f.sql("INSERT INTO `{db}`.blockings (blocker_id, blocker_kind, blocked_id) VALUES (31, 'issue', 3)")).await;
        b.ok("COMMIT").await;
    })
    .await;
}
