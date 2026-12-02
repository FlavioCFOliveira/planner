//! The record of consumed pre-login cookies, which makes each one single-use on the server
//! (security.md, OIDC login step 3, Pre-login cookie; user decision 2026-12-02 on task #188).
//!
//! The browser drops the cookie when the callback response expires it, but a captured copy
//! stays valid until the expiry in its payload, and the provider issues a new code for the same
//! authorization request. The Identity unit therefore records the `state` of every cookie it
//! accepts for a code exchange, until that cookie's own expiry, and refuses a second
//! presentation. One server instance runs (A10), so the record lives in memory; after a restart
//! it is empty, which re-admits at most the cookies of the last 10 minutes whose code the
//! provider still accepts.

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};

/// The `state` of each consumed pre-login cookie, with that cookie's expiry in seconds since
/// the Unix epoch. An entry is purged once its cookie has expired, because the expiry check
/// refuses the cookie from then on anyway.
#[derive(Debug, Default)]
pub struct ConsumedPrelogins {
    states: Mutex<BTreeMap<String, i64>>,
}

impl ConsumedPrelogins {
    /// An empty record.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            states: Mutex::new(BTreeMap::new()),
        }
    }

    /// Records `state`, the state of a cookie that expires at `expires`, as consumed at `now`
    /// (both in seconds since the Unix epoch). Returns `false` when `state` was already
    /// consumed and has not expired: the cookie is a reuse. Expired entries are purged first,
    /// which bounds the record to the cookies accepted in the last cookie lifetime.
    #[must_use]
    pub fn consume(&self, state: &str, expires: i64, now: i64) -> bool {
        // A panic while the lock was held cannot leave the map inconsistent (each operation on
        // it is a single call), so a poisoned lock is used as is.
        let mut states = self.states.lock().unwrap_or_else(PoisonError::into_inner);
        states.retain(|_, until| *until > now);
        if states.contains_key(state) {
            return false;
        }
        states.insert(state.to_owned(), expires);
        true
    }

    /// The number of entries held, purged or not (tests).
    #[cfg(test)]
    fn len(&self) -> usize {
        self.states
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }
}

#[cfg(test)]
mod tests {
    use super::ConsumedPrelogins;

    #[test]
    fn a_state_is_consumed_once() {
        let record = ConsumedPrelogins::new();
        assert!(record.consume("s1", 1_600, 1_000));
        assert!(!record.consume("s1", 1_600, 1_001), "the reuse is refused");
        assert!(!record.consume("s1", 1_600, 1_599), "until the expiry");
        assert!(
            record.consume("s2", 1_600, 1_001),
            "another state is independent"
        );
    }

    #[test]
    fn expired_entries_are_purged() {
        let record = ConsumedPrelogins::new();
        assert!(record.consume("s1", 1_600, 1_000));
        assert!(record.consume("s2", 1_900, 1_300));
        assert_eq!(record.len(), 2);
        // At 1_600 the first cookie has expired: its entry goes, the second stays.
        assert!(record.consume("s3", 2_200, 1_600));
        assert_eq!(record.len(), 2);
        assert!(!record.consume("s2", 1_900, 1_600));
    }
}
