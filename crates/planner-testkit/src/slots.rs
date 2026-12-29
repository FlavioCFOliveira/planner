//! How many database sets are in use at once on this machine (testing.md T5).
//!
//! The tests share the server with the development one, whose `max_connections` is 151 and whose pool may
//! take 32: every set reserves, before it exists, the connections it may open, and waits until they are
//! free. A reservation is a lock on a file (`flock` on Linux and macOS), so it counts the tests of every
//! process and ends with its process, however that ends.

use std::fs::{File, OpenOptions, TryLockError};
use std::io::Write as _;
use std::path::PathBuf;
use std::time::Duration;

use tokio::sync::oneshot;

/// The slots of the machine, of 10 connections each: 100 connections, out of the 116 that the development server leaves
/// (151, less its pool of 32 and its connections for the instance lock, migration and provisioning).
const SLOTS: u32 = 10;

/// Between two attempts to take a slot.
const POLL: Duration = Duration::from_millis(10);

/// How long a set waits before it says so.
const NOTICE: Duration = Duration::from_mins(1);

/// Slots in use, released by the drop.
#[derive(Debug)]
pub(crate) struct Slots(#[allow(dead_code, reason = "held for their locks")] Vec<File>);

impl Slots {
    /// None, for a set that is on no server.
    #[cfg(test)]
    pub(crate) const fn none() -> Self {
        Self(Vec::new())
    }

    /// Waits for `count` slots.
    pub(crate) async fn take(count: u32) -> Self {
        assert!((1..=SLOTS).contains(&count), "{count} of {SLOTS} slots");
        on_a_thread("a slot of the test database server", move || {
            // One waits for slots at a time: a set that needs several is not overtaken for ever by
            // those that need one, and two that need several do not hold half each.
            let _turn = locked("turn");
            let mut held = Vec::new();
            loop {
                for n in 0..SLOTS {
                    if held.len() < count as usize
                        && let Some(file) = try_locked(&format!("slot-{n}"))
                    {
                        held.push(file);
                    }
                }
                if held.len() == count as usize {
                    return Self(held);
                }
                std::thread::sleep(POLL);
            }
        })
        .await
    }
}

/// Waits for the lock `name` of the machine, which the drop of the file releases.
pub(crate) async fn lock(name: &'static str) -> File {
    on_a_thread(name, move || locked(name)).await
}

/// Runs `wait` on a thread of its own: a wait on a thread of the runtime would hold up the runtime's
/// tasks or its shutdown. When the caller gives up, what it waited for is released as soon as it comes.
async fn on_a_thread<T: Send + 'static>(
    what: &str,
    wait: impl FnOnce() -> T + Send + 'static,
) -> T {
    let (sender, mut receiver) = oneshot::channel();
    std::thread::spawn(move || {
        let _ = sender.send(wait());
    });
    let result = if let Ok(result) = tokio::time::timeout(NOTICE, &mut receiver).await {
        result
    } else {
        // Not `eprintln!`, which the test harness shows only for a failed test.
        let _ = writeln!(
            std::io::stderr(),
            "planner-testkit: still waiting for {what}, in use by other tests"
        );
        receiver.await
    };
    result.expect("the thread that waits")
}

fn locked(name: &str) -> File {
    let file = open(name);
    file.lock()
        .unwrap_or_else(|e| panic!("lock {}: {e}", path(name).display()));
    file
}

/// The lock `name` if it is free. The lock belongs to the open file, so it excludes the tests of this
/// process as it does those of others.
fn try_locked(name: &str) -> Option<File> {
    let file = open(name);
    match file.try_lock() {
        Ok(()) => Some(file),
        Err(TryLockError::WouldBlock) => None,
        Err(TryLockError::Error(e)) => panic!("lock {}: {e}", path(name).display()),
    }
}

fn open(name: &str) -> File {
    let path = path(name);
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .unwrap_or_else(|e| panic!("open {}: {e}", path.display()))
}

/// The same file for every process of the machine, whatever its `TMPDIR`.
fn path(name: &str) -> PathBuf {
    let dir = if cfg!(unix) {
        PathBuf::from("/tmp")
    } else {
        std::env::temp_dir()
    };
    dir.join(format!("planner-testkit-{name}.lock"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lock_excludes_another_one_until_it_is_dropped() {
        let name = format!("test-{}", std::process::id());
        let first = try_locked(&name).expect("free");
        assert!(try_locked(&name).is_none(), "held");
        drop(first);
        assert!(try_locked(&name).is_some(), "free again");
        std::fs::remove_file(path(&name)).expect("remove the lock file");
    }
}
