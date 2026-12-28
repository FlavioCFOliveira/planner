//! Clock: the current UTC instant, injected so tests control it (layered-architecture.md,
//! Internal components).
//!
//! System timestamps (`createddt`, `editeddt`, `closeddt`, …), token expiry, session timeouts
//! and the Gantt current date all come from one [`IClock`] (R6: the clock is a business
//! concern). The controlled clock that tests bind to [`IClock`] is test code of this crate
//! (LA24); no fake lives here.

use std::time::SystemTime;

use planner_domain::time::{UtcDate, UtcDateTimeMs};

/// The source of the current UTC instant (LA2 naming: `IClock` / [`Clock`]).
///
/// An operation reads it once, after the locking reads that decide its write (L9); a
/// whole-second field takes that instant truncated to the second (DM8).
pub trait IClock: Send + Sync {
    /// The current UTC instant, truncated to the millisecond (DM8, NFR-DATA-001).
    fn now(&self) -> UtcDateTimeMs;

    /// The current UTC date (FR-PLT-005): the date of [`IClock::now`].
    fn today(&self) -> UtcDate {
        UtcDate::new(self.now().get().date())
    }
}

/// The system clock: the UTC time of the host, truncated to the millisecond.
#[derive(Debug, Clone, Copy, Default)]
pub struct Clock;

impl Clock {
    /// The system clock.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

impl IClock for Clock {
    fn now(&self) -> UtcDateTimeMs {
        UtcDateTimeMs::from_system_time(SystemTime::now())
    }
}
