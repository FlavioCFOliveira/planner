//! In-memory fakes of every `planner-data` interface, for business-layer tests without a
//! database (layered-architecture.md LA16, LA24; testing.md › Layer tests).
//!
//! Every fake works against one [`FakeData`]: the in-memory content of the central database and
//! of each project database. Build it once per test and give it to the fakes:
//!
//! ```
//! use planner_testkit::fakes::{FakeData, FakeDataSource, FakeUserRepository};
//!
//! let data = FakeData::new();
//! let source = FakeDataSource::new(&data);
//! let users = FakeUserRepository::new(&data);
//! # let _ = (source, users);
//! ```
//!
//! What the fakes honour:
//!
//! * The capability semantics of `planner-data`: pagination by `offset`, `limit` and `order`
//!   with the `total` (R1), `list_all` (R8), `limit` = 0 refused with `InvalidInput` (LA19),
//!   `Option` returns, `exists`, `update`/`delete` returning false when no row has the id,
//!   locking reads and specific lists in ascending primary key (R5), `update` writing only the
//!   mutable columns of the entity it is given (R6, LA27).
//! * The constraints of database-schema.md that a business test can trip: `PRIMARY` and
//!   `UNIQUE` keys (`UniqueViolation`), foreign keys (`ForeignKeyViolation` with
//!   [`ForeignKeyKind::Missing`] on a write, [`ForeignKeyKind::Referenced`] on a `RESTRICT`
//!   delete) and the `ON DELETE CASCADE` deletions. A statement that fails changes nothing.
//! * Transactions: [`FakeDataSource::begin`] takes a snapshot; writes through the transaction
//!   are staged in it and visible only to it; [`FakeDataSource::commit`] publishes them,
//!   [`FakeDataSource::rollback`] discards them. Without a transaction (`tx` = `None`) a call
//!   runs in autocommit.
//!
//! What they do not model: locks (a locking read is a plain read: concurrency and locking are
//! tested with the MariaDB repositories, testing.md › Layer tests), `CHECK` constraints and the
//! column rules of LA19 (they belong to each storage product; inject the error instead), and
//! accent-insensitive collation (the names of Sprints, Releases and boards are compared
//! ignoring case only; user search ignores case only).
//!
//! Error injection: every fake has `fail_next`, which queues a [`DataError`] returned by its
//! next calls instead of running them, one error per call (L4 retries, LA22 mappings).
//!
//! [`ForeignKeyKind::Missing`]: planner_data::error::ForeignKeyKind::Missing
//! [`ForeignKeyKind::Referenced`]: planner_data::error::ForeignKeyKind::Referenced

// The interfaces return futures; the fakes complete them without awaiting anything.
#![allow(
    clippy::unused_async_trait_impl,
    reason = "in-memory fakes implement async interfaces synchronously"
)]

mod central;
mod guard;
mod migrator;
mod photo_store;
mod project;
mod provisioner;
mod state;
mod view;

use std::collections::VecDeque;
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use planner_data::backend::IDataBackend;
use planner_data::error::DataError;
use planner_data::migrator::{SchemaState, SchemaTarget};
use planner_data::source::IDataSource;

pub use central::{
    FakeAuthCodeRepository, FakeCentralAuditLogRepository, FakeProjectRepository,
    FakeProjectRoleRepository, FakeRefreshCredentialRepository, FakeSessionRepository,
    FakeTokenRepository, FakeUserRepository,
};
pub use guard::{FakeInstanceGuard, FakeInstanceLock};
pub use migrator::FakeSchemaMigrator;
pub use photo_store::FakePhotoStore;
pub use project::{
    FakeBlockingRepository, FakeBoardCardRepository, FakeBoardColumnRepository,
    FakeBoardRepository, FakeCommentRepository, FakeProjectAuditLogRepository,
    FakeProjectSettingsRepository, FakeReleaseRepository, FakeSprintRepository, FakeTagRepository,
    FakeWorkItemRepository, FakeWorkItemTagRepository,
};
pub use provisioner::FakeProjectProvisioner;

use state::State;

/// The fake backend: names the fake transaction type (LA3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct FakeBackend;

impl IDataBackend for FakeBackend {
    type Tx<'c> = FakeTx;
}

/// The transaction type named through the backend projection: trait methods taking
/// `&mut B::Tx<'_>` must be implemented with the projection, not the concrete type (E0195).
pub(crate) type Tx<'c> = <FakeBackend as IDataBackend>::Tx<'c>;

/// A fake transaction: a snapshot of the data taken at [`FakeDataSource::begin`], with the
/// writes made through it.
pub struct FakeTx {
    state: State,
    /// Version of the shared data the snapshot was taken from.
    base: u64,
    /// Whether a write went through this transaction.
    dirty: bool,
}

impl fmt::Debug for FakeTx {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FakeTx")
            .field("base", &self.base)
            .field("dirty", &self.dirty)
            .finish_non_exhaustive()
    }
}

/// The shared data and its version, bumped by every published write.
struct Shared {
    state: State,
    version: u64,
}

/// The in-memory content of the central database and of every project database, shared by the
/// fakes built from it. Cloning gives another handle to the same data.
#[derive(Clone)]
pub struct FakeData {
    shared: Arc<Mutex<Shared>>,
}

impl fmt::Debug for FakeData {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FakeData").finish_non_exhaustive()
    }
}

impl Default for FakeData {
    fn default() -> Self {
        Self::new()
    }
}

impl FakeData {
    /// Empty data: an empty central database (schema state [`SchemaState::Empty`]) and no
    /// project database.
    #[must_use]
    pub fn new() -> Self {
        Self {
            shared: Arc::new(Mutex::new(Shared {
                state: State::default(),
                version: 0,
            })),
        }
    }

    /// Sets the schema facts that [`FakeSchemaMigrator`] reports for `target`.
    ///
    /// For a project, [`SchemaState::Absent`] removes its database, and any other state creates
    /// the database (empty, with the runtime grants) when it does not exist.
    pub fn set_schema_state(&self, target: &SchemaTarget, schema: SchemaState) {
        let mut shared = self.lock();
        state::set_schema(&mut shared.state, target, schema);
        shared.version += 1;
    }

    fn lock(&self) -> MutexGuard<'_, Shared> {
        // A panicking test may poison the lock; the data stays usable for its other fakes.
        self.shared.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Runs a read in `tx`, or on the shared data in autocommit.
    fn read<R>(
        &self,
        tx: Option<&mut FakeTx>,
        f: impl FnOnce(&State) -> Result<R, DataError>,
    ) -> Result<R, DataError> {
        match tx {
            Some(tx) => f(&tx.state),
            None => f(&self.lock().state),
        }
    }

    /// Runs a write statement in `tx`, or on the shared data in autocommit. The statement is
    /// atomic: when `f` fails, nothing it changed is kept.
    fn write<R>(
        &self,
        tx: Option<&mut FakeTx>,
        f: impl FnOnce(&mut State) -> Result<R, DataError>,
    ) -> Result<R, DataError> {
        if let Some(tx) = tx {
            let mut next = tx.state.clone();
            let result = f(&mut next)?;
            tx.state = next;
            tx.dirty = true;
            Ok(result)
        } else {
            let mut shared = self.lock();
            let mut next = shared.state.clone();
            let result = f(&mut next)?;
            shared.state = next;
            shared.version += 1;
            Ok(result)
        }
    }
}

/// Queued errors of one fake: each call takes the first one, if any, and returns it instead of
/// running.
#[derive(Clone, Default)]
struct Faults(Arc<Mutex<VecDeque<DataError>>>);

impl Faults {
    fn push(&self, error: DataError) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push_back(error);
    }

    /// `Err` with the first queued error, if any.
    fn check(&self) -> Result<(), DataError> {
        match self
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pop_front()
        {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }
}

impl fmt::Debug for Faults {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let queued = self.0.lock().unwrap_or_else(PoisonError::into_inner).len();
        f.debug_struct("Faults").field("queued", &queued).finish()
    }
}

/// Declares the `new` and `fail_next` of a fake that holds `data` and `faults`.
macro_rules! fake_common {
    ($name:ident) => {
        impl $name {
            /// A fake working on `data`.
            #[must_use]
            pub fn new(data: &$crate::fakes::FakeData) -> Self {
                Self {
                    data: data.clone(),
                    faults: $crate::fakes::Faults::default(),
                }
            }

            /// Queues `error`: the next call of this fake (any method) returns it instead of
            /// running. Several queued errors are returned by successive calls.
            pub fn fail_next(&self, error: planner_data::error::DataError) {
                self.faults.push(error);
            }
        }
    };
}
pub(crate) use fake_common;

/// The fake [`IDataSource`]: begins, commits and rolls back [`FakeTx`] transactions on a
/// [`FakeData`].
///
/// A commit publishes the transaction's snapshot, which replaces the shared data. When the
/// transaction wrote and the shared data changed since it began (an autocommit write or
/// another committed transaction), the commit returns [`DataError::Retryable`] and publishes
/// nothing, as a snapshot conflict would (L4). A transaction that only read always commits.
#[derive(Debug, Clone)]
pub struct FakeDataSource {
    data: FakeData,
    faults: Faults,
    closed: Arc<AtomicBool>,
}

impl FakeDataSource {
    /// A source of transactions on `data`.
    #[must_use]
    pub fn new(data: &FakeData) -> Self {
        Self {
            data: data.clone(),
            faults: Faults::default(),
            closed: Arc::default(),
        }
    }

    /// Queues `error`: the next call of this fake (any method) returns it instead of running.
    /// Several queued errors are returned by successive calls.
    pub fn fail_next(&self, error: DataError) {
        self.faults.push(error);
    }

    /// Whether `close` has been called on this source or a clone of it.
    #[must_use]
    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }
}

impl IDataSource<FakeBackend> for FakeDataSource {
    async fn begin(&self) -> Result<FakeTx, DataError> {
        self.faults.check()?;
        let shared = self.data.lock();
        Ok(FakeTx {
            state: shared.state.clone(),
            base: shared.version,
            dirty: false,
        })
    }

    /// As `begin`: the fakes have one kind of transaction.
    async fn begin_read_committed(&self) -> Result<FakeTx, DataError> {
        self.begin().await
    }

    async fn commit(&self, tx: FakeTx) -> Result<(), DataError> {
        self.faults.check()?;
        if !tx.dirty {
            return Ok(());
        }
        let mut shared = self.data.lock();
        if shared.version != tx.base {
            return Err(DataError::Retryable);
        }
        shared.state = tx.state;
        shared.version += 1;
        Ok(())
    }

    async fn rollback(&self, tx: FakeTx) -> Result<(), DataError> {
        self.faults.check()?;
        drop(tx);
        Ok(())
    }

    /// `Ok(())`, or the error queued with `fail_next`.
    async fn ping(&self) -> Result<(), DataError> {
        self.faults.check()
    }

    async fn close(&self) {
        self.closed.store(true, Ordering::Release);
    }
}

/// A `DataError::Other` with `message`.
fn other(message: impl Into<String>) -> DataError {
    DataError::Other(message.into().into())
}

#[cfg(test)]
mod tests;
