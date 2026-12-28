//! `ControlledClock`: a current instant that tests set and advance (testing.md › Layer tests).
//!
//! It implements no `planner-business` trait: the binding of this clock to the business clock
//! interface is test code of `planner-business`, and `planner-testkit` does not depend on
//! `planner-business` (layered-architecture.md LA24).
//!
//! The instant has millisecond precision, as the business clock's (DM8): [`ControlledClock::now_ms`]
//! is the instant, [`ControlledClock::now`] the same truncated to the second.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use planner_domain::time::{UtcDateTime, UtcDateTimeMs};

/// The current instant of the host, truncated to the second.
#[must_use]
pub fn now() -> UtcDateTime {
    now_ms().to_whole_seconds()
}

/// The current instant of the host, with its milliseconds, as the business clock gives it.
#[must_use]
pub fn now_ms() -> UtcDateTimeMs {
    UtcDateTimeMs::from_system_time(SystemTime::now())
}

/// A settable and advanceable current instant. Cloning gives another handle to the same
/// instant, so a test keeps one handle and gives another to the code under test.
#[derive(Debug, Clone)]
pub struct ControlledClock {
    now: Arc<Mutex<UtcDateTimeMs>>,
}

impl ControlledClock {
    /// A clock showing `start`.
    #[must_use]
    pub fn new(start: UtcDateTime) -> Self {
        Self::new_ms(whole(start))
    }

    /// A clock showing `start`, with its milliseconds.
    #[must_use]
    pub fn new_ms(start: UtcDateTimeMs) -> Self {
        Self {
            now: Arc::new(Mutex::new(start)),
        }
    }

    /// The instant the clock shows, truncated to the second.
    #[must_use]
    pub fn now(&self) -> UtcDateTime {
        self.lock().to_whole_seconds()
    }

    /// The instant the clock shows, with its milliseconds.
    #[must_use]
    pub fn now_ms(&self) -> UtcDateTimeMs {
        *self.lock()
    }

    /// Sets the instant the clock shows, earlier or later than the current one.
    pub fn set(&self, now: UtcDateTime) {
        *self.lock() = whole(now);
    }

    /// Sets the instant the clock shows, with its milliseconds.
    pub fn set_ms(&self, now: UtcDateTimeMs) {
        *self.lock() = now;
    }

    /// Moves the clock forward by `by`.
    ///
    /// # Panics
    ///
    /// When `by` has a digit below the millisecond (the clock holds milliseconds, DM8), or when
    /// the new instant is beyond the range of the date-time type.
    pub fn advance(&self, by: Duration) {
        assert_eq!(
            by.subsec_nanos() % 1_000_000,
            0,
            "ControlledClock::advance: {by:?} has a digit below the millisecond"
        );
        let mut now = self.lock();
        let next = now.get() + by;
        *now = UtcDateTimeMs::from_millis(next)
            .expect("milliseconds added to a millisecond instant stay in milliseconds");
    }

    fn lock(&self) -> MutexGuard<'_, UtcDateTimeMs> {
        // A panicking test may poison the lock; the clock stays usable.
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A whole-second instant as a millisecond one (its fraction is zero).
fn whole(at: UtcDateTime) -> UtcDateTimeMs {
    UtcDateTimeMs::from_millis(at.get())
        .expect("a whole-second instant has no sub-millisecond digit")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_and_advance_are_seen_by_every_handle() {
        let start = now();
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
    fn milliseconds_are_kept_and_truncated_by_now() {
        let start = now();
        let clock = ControlledClock::new(start);
        clock.advance(Duration::from_millis(1500));
        assert_eq!(clock.now_ms().millisecond(), 500);
        assert_eq!(
            Some(clock.now()),
            UtcDateTime::from_whole_seconds(start.get() + Duration::from_secs(1))
        );
    }

    #[test]
    #[should_panic(expected = "below the millisecond")]
    fn advance_refuses_a_digit_below_the_millisecond() {
        let clock = ControlledClock::new(now());
        clock.advance(Duration::from_micros(1500));
    }
}
