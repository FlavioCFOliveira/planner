//! `ControlledClock`: a current instant that tests set and advance (testing.md › Layer tests).
//!
//! It implements no `planner-business` trait: the binding of this clock to the business clock
//! interface is test code of `planner-business`, and `planner-testkit` does not depend on
//! `planner-business` (layered-architecture.md LA24).

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use planner_domain::time::UtcDateTime;

/// A settable and advanceable current instant. Cloning gives another handle to the same
/// instant, so a test keeps one handle and gives another to the code under test.
#[derive(Debug, Clone)]
pub struct ControlledClock {
    now: Arc<Mutex<UtcDateTime>>,
}

impl ControlledClock {
    /// A clock showing `start`.
    #[must_use]
    pub fn new(start: UtcDateTime) -> Self {
        Self {
            now: Arc::new(Mutex::new(start)),
        }
    }

    /// The instant the clock shows.
    #[must_use]
    pub fn now(&self) -> UtcDateTime {
        *self.lock()
    }

    /// Sets the instant the clock shows, earlier or later than the current one.
    pub fn set(&self, now: UtcDateTime) {
        *self.lock() = now;
    }

    /// Moves the clock forward by `by`.
    ///
    /// # Panics
    ///
    /// When `by` has a fractional second (a [`UtcDateTime`] holds whole seconds only), or when
    /// the new instant is beyond the range of the date-time type.
    pub fn advance(&self, by: Duration) {
        assert_eq!(
            by.subsec_nanos(),
            0,
            "ControlledClock::advance: {by:?} has a fractional second"
        );
        let mut now = self.lock();
        let next = now.get() + by;
        *now = UtcDateTime::from_whole_seconds(next)
            .expect("whole seconds added to a whole-second instant stay whole");
    }

    fn lock(&self) -> MutexGuard<'_, UtcDateTime> {
        // A panicking test may poison the lock; the clock stays usable.
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_and_advance_are_seen_by_every_handle() {
        let start = UtcDateTime::now();
        let clock = ControlledClock::new(start);
        let other = clock.clone();
        assert_eq!(other.now(), start);

        clock.advance(Duration::from_secs(90));
        let later = clock.now();
        let expected = UtcDateTime::from_whole_seconds(start.get() + Duration::from_secs(90));
        assert_eq!(Some(later), expected);
        assert_eq!(other.now(), later);

        other.set(start);
        assert_eq!(clock.now(), start);
    }

    #[test]
    #[should_panic(expected = "fractional second")]
    fn advance_refuses_a_fractional_second() {
        let clock = ControlledClock::new(UtcDateTime::now());
        clock.advance(Duration::from_millis(1500));
    }
}
