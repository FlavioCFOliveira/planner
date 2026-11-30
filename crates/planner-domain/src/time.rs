//! UTC date and date-time types of the domain model (FR-PLT-005, NFR-DATA-001, D6).
//!
//! Both types wrap `time` 0.3.55, the model's only crate (A8). Neither type can hold an offset:
//! every value is UTC by construction.

use time::{Date, OffsetDateTime, PrimitiveDateTime, UtcOffset};

/// A calendar date, interpreted as a UTC date (FR-PLT-005); column type `DATE`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct UtcDate(Date);

impl UtcDate {
    /// Wraps a calendar date. A `time::Date` carries no time of day and no offset, so every
    /// value is a valid UTC date (FR-PLT-005).
    #[must_use]
    pub const fn new(date: Date) -> Self {
        Self(date)
    }

    /// The wrapped calendar date.
    #[must_use]
    pub const fn get(self) -> Date {
        self.0
    }
}

/// A UTC date-time with whole-second precision; column type `DATETIME` (NFR-DATA-001, D6).
///
/// The wrapped `PrimitiveDateTime` carries no offset. Values are created only from a UTC instant
/// truncated to whole seconds, so every value is UTC and has no fractional second. No
/// constructor takes an offset or a fractional second.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct UtcDateTime(PrimitiveDateTime);

impl UtcDateTime {
    /// The current UTC instant, truncated to whole seconds (D6).
    #[must_use]
    pub fn now() -> Self {
        let now = OffsetDateTime::now_utc().to_offset(UtcOffset::UTC);
        Self(PrimitiveDateTime::new(
            now.date(),
            now.time().truncate_to_second(),
        ))
    }

    /// Wraps a date-time that already denotes a UTC instant in whole seconds, such as a
    /// `DATETIME` value read on a `time_zone = '+00:00'` connection (D6).
    ///
    /// Returns `None` when `utc` has a fractional second: this constructor never accepts one.
    #[must_use]
    pub const fn from_whole_seconds(utc: PrimitiveDateTime) -> Option<Self> {
        if utc.nanosecond() == 0 {
            Some(Self(utc))
        } else {
            None
        }
    }

    /// The wrapped UTC date-time (no offset, whole seconds).
    #[must_use]
    pub const fn get(self) -> PrimitiveDateTime {
        self.0
    }
}
