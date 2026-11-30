//! Fake of `IInstanceGuard`: the instance lock in memory.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use planner_data::error::DataError;
use planner_data::guard::IInstanceGuard;
use tokio::sync::oneshot;

use super::{FakeBackend, Faults};

/// The lock state shared by a guard and its locks.
#[derive(Debug, Default)]
struct LockState {
    /// Whether another instance holds the lock.
    held_elsewhere: bool,
    /// The loss signal of the lock this guard holds, if any.
    holder: Option<oneshot::Sender<DataError>>,
}

/// The fake [`IInstanceGuard`]. `acquire` returns `None` while another instance holds the lock
/// ([`FakeInstanceGuard::set_held_elsewhere`]) or while a [`FakeInstanceLock`] of this guard is
/// alive; dropping the lock releases it. `lost` completes when the test calls
/// [`FakeInstanceGuard::lose`]. Cloning gives another handle to the same lock.
#[derive(Debug, Clone, Default)]
pub struct FakeInstanceGuard {
    state: Arc<Mutex<LockState>>,
    faults: Faults,
}

/// The lock held through a [`FakeInstanceGuard`]; dropping it releases the lock.
#[derive(Debug)]
pub struct FakeInstanceLock {
    state: Arc<Mutex<LockState>>,
    lost: Option<oneshot::Receiver<DataError>>,
}

impl Drop for FakeInstanceLock {
    fn drop(&mut self) {
        lock(&self.state).holder = None;
    }
}

fn lock(state: &Mutex<LockState>) -> MutexGuard<'_, LockState> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

impl FakeInstanceGuard {
    /// A guard whose lock no instance holds.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Queues `error`: the next `acquire` returns it instead of running. Several queued errors
    /// are returned by successive calls.
    pub fn fail_next(&self, error: DataError) {
        self.faults.push(error);
    }

    /// Sets whether another instance holds the lock.
    pub fn set_held_elsewhere(&self, held: bool) {
        lock(&self.state).held_elsewhere = held;
    }

    /// Makes the held lock lost: its pending or next `lost` completes with `error`. Returns
    /// false when no lock is held.
    #[must_use]
    pub fn lose(&self, error: DataError) -> bool {
        match lock(&self.state).holder.take() {
            Some(sender) => {
                // The lock may be dropped meanwhile: then nobody awaits the loss.
                let _ = sender.send(error);
                true
            }
            None => false,
        }
    }
}

impl IInstanceGuard<FakeBackend> for FakeInstanceGuard {
    type Lock = FakeInstanceLock;

    async fn acquire(&self) -> Result<Option<FakeInstanceLock>, DataError> {
        self.faults.check()?;
        let mut state = lock(&self.state);
        if state.held_elsewhere || state.holder.is_some() {
            return Ok(None);
        }
        let (sender, receiver) = oneshot::channel();
        state.holder = Some(sender);
        Ok(Some(FakeInstanceLock {
            state: Arc::clone(&self.state),
            lost: Some(receiver),
        }))
    }

    async fn lost(&self, lock: &mut FakeInstanceLock) -> DataError {
        // Awaited through `&mut`, so a cancelled `lost` (e.g. in a `select!`) keeps the signal
        // for the next call.
        if let Some(receiver) = lock.lost.as_mut() {
            let received = receiver.await;
            lock.lost = None;
            if let Ok(error) = received {
                return error;
            }
        }
        // The loss was already reported: nothing more will arrive.
        std::future::pending().await
    }
}
