//! UTC date and date-time types of the domain model (FR-PLT-005, NFR-DATA-001, D6, DM8).
//!
//! Every type wraps `time` 0.3.55, the model's only crate (A8). None can hold an offset: every
//! value is UTC by construction. [`UtcDateTime`] holds whole seconds (`DATETIME`);
//! [`UtcDateTimeMs`] holds milliseconds (`DATETIME(3)`) and serves exactly the date-times of
//! FR-PLT-009 (DM8).
//!
//! The text forms of web-api.md Representation (W4, W15) are parsed and written here, so the
//! data layer (the JSON of an audit entry's `changes`, D31) and the business layer read and
//! write one form.

use std::fmt::Write as _;
use std::time::SystemTime;

use time::{Date, Month, OffsetDateTime, PrimitiveDateTime, Time};

/// A calendar date, interpreted as a UTC date (FR-PLT-005); column type `DATE`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct UtcDate(Date);

/// The first and the last date that a field accepts (FR-PLT-037): the one place that writes them.
const FIRST_AND_LAST: ((i32, Month, u8), (i32, Month, u8)) =
    ((1000, Month::January, 1), (9999, Month::December, 31));

/// The date of [`FIRST_AND_LAST`]; an impossible one does not compile.
const fn constant((year, month, day): (i32, Month, u8)) -> UtcDate {
    match Date::from_calendar_date(year, month, day) {
        Ok(date) => UtcDate(date),
        Err(_) => panic!("a calendar date"),
    }
}

impl UtcDate {
    /// The first date that a field accepts (FR-PLT-037).
    pub const MIN: Self = constant(FIRST_AND_LAST.0);

    /// The last date that a field accepts (FR-PLT-037).
    pub const MAX: Self = constant(FIRST_AND_LAST.1);

    /// Whether a field accepts this date, [`UtcDate::MIN`] and [`UtcDate::MAX`] included
    /// (FR-PLT-037).
    #[must_use]
    pub fn is_accepted(self) -> bool {
        (Self::MIN..=Self::MAX).contains(&self)
    }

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

    /// Parses `YYYY-MM-DD` (RFC 3339 `full-date`, W4); `None` for any other text or an
    /// impossible calendar date.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        parse_date(text).map(Self)
    }

    /// The date as `YYYY-MM-DD` (W4).
    #[must_use]
    pub fn format(self) -> String {
        let mut out = String::with_capacity(10);
        write_date(&mut out, self.0);
        out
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

    /// Its UTC date.
    #[must_use]
    pub const fn date(self) -> UtcDate {
        UtcDate(self.0.date())
    }

    /// Parses `YYYY-MM-DDTHH:MM:SSZ` (W4): whole seconds, the `Z` required; `None` for any
    /// other text, another offset or a fraction.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        Self::parse_local(text.strip_suffix('Z')?)
    }

    /// Parses [`UtcDateTime::parse`]'s form without the trailing `Z`.
    #[must_use]
    pub fn parse_local(text: &str) -> Option<Self> {
        let (at, millis) = parse_date_time(text)?;
        if millis.is_some() {
            return None;
        }
        Self::from_whole_seconds(at)
    }

    /// The date-time as `YYYY-MM-DDTHH:MM:SSZ` (W4).
    #[must_use]
    pub fn format(self) -> String {
        let mut out = String::with_capacity(20);
        write_date_time(&mut out, self.0);
        out.push('Z');
        out
    }
}

/// A UTC date-time with millisecond precision; column type `DATETIME(3)` (FR-PLT-009, D30,
/// DM8).
///
/// The wrapped `PrimitiveDateTime` carries no offset and no digit below the millisecond: values
/// are created only from a UTC instant truncated to the millisecond, or from a stored or parsed
/// value whose sub-millisecond part is zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct UtcDateTimeMs(PrimitiveDateTime);

impl UtcDateTimeMs {
    /// The UTC instant `at`, truncated to the millisecond (DM8; `time` 0.3.55
    /// `Time::truncate_to_millisecond`). Reading a clock is not done here.
    #[must_use]
    pub fn from_system_time(at: SystemTime) -> Self {
        // `From<SystemTime>` gives the offset UTC.
        let at = OffsetDateTime::from(at);
        Self(PrimitiveDateTime::new(
            at.date(),
            at.time().truncate_to_millisecond(),
        ))
    }

    /// Wraps a date-time that already denotes a UTC instant with at most millisecond
    /// precision, such as a `DATETIME(3)` value read on a `time_zone = '+00:00'` connection.
    ///
    /// Returns `None` when `utc` has a digit below the millisecond: this constructor never
    /// truncates.
    #[must_use]
    pub const fn from_millis(utc: PrimitiveDateTime) -> Option<Self> {
        if utc.nanosecond().is_multiple_of(1_000_000) {
            Some(Self(utc))
        } else {
            None
        }
    }

    /// The wrapped UTC date-time (no offset, at most millisecond precision).
    #[must_use]
    pub const fn get(self) -> PrimitiveDateTime {
        self.0
    }

    /// Its UTC date.
    #[must_use]
    pub const fn date(self) -> UtcDate {
        UtcDate(self.0.date())
    }

    /// The milliseconds of the second, 0–999.
    #[must_use]
    pub const fn millisecond(self) -> u16 {
        self.0.millisecond()
    }

    /// The instant truncated to the second, never rounded (DM8): the value of a whole-second
    /// field taken from the operation's one instant, and the WEBSITE display (FR-PLT-008).
    #[must_use]
    pub const fn to_whole_seconds(self) -> UtcDateTime {
        UtcDateTime(self.0.replace_time(self.0.time().truncate_to_second()))
    }

    /// Parses the input form of web-api.md Representation (Date-time, FR-PLT-009):
    /// `YYYY-MM-DDTHH:MM:SS`, optionally followed by `.` and 1 to 3 digits (`.25` is 250 ms),
    /// then `Z`; without its seconds, they are zero.
    ///
    /// # Errors
    ///
    /// [`MsParseError::Precision`] for four or more fractional digits or an offset other than
    /// `Z`, so that no value is truncated or converted (FR-WI-026);
    /// [`MsParseError::Malformed`] for any other text.
    pub fn parse(text: &str) -> Result<Self, MsParseError> {
        let Some(body) = text.strip_suffix('Z') else {
            return Err(if has_offset(text) {
                MsParseError::Precision
            } else {
                MsParseError::Malformed
            });
        };
        Self::parse_local(body)
    }

    /// Parses [`UtcDateTimeMs::parse`]'s form without the trailing `Z`.
    ///
    /// # Errors
    ///
    /// As [`UtcDateTimeMs::parse`].
    pub fn parse_local(text: &str) -> Result<Self, MsParseError> {
        // `YYYY-MM-DDTHH:MM`: a `datetime-local` control leaves out seconds that are zero.
        let with_seconds = (text.len() == 16).then(|| format!("{text}:00"));
        let text = with_seconds.as_deref().unwrap_or(text);
        let Some((at, millis)) = parse_date_time(text) else {
            return Err(too_precise(text));
        };
        let nanos = u32::from(millis.unwrap_or(0)) * 1_000_000;
        let at = at
            .replace_nanosecond(nanos)
            .map_err(|_| MsParseError::Malformed)?;
        Ok(Self(at))
    }

    /// The date-time as `YYYY-MM-DDTHH:MM:SS.sssZ`, always three fractional digits (W15).
    #[must_use]
    pub fn format(self) -> String {
        let mut out = String::with_capacity(24);
        write_date_time(&mut out, self.0);
        // Writing to a `String` cannot fail.
        let _ = write!(out, ".{:03}Z", self.0.millisecond());
        out
    }
}

/// Why a millisecond date-time does not parse (web-api.md Representation, FR-PLT-009).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MsParseError {
    /// Not of the date-time form at all.
    Malformed,
    /// Four or more fractional digits, or an offset other than `Z` (FR-WI-026).
    Precision,
}

/// Whether `text` ends with an RFC 3339 numeric offset (`+HH:MM` or `-HH:MM`).
fn has_offset(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() > 6
        && matches!(bytes[bytes.len() - 6], b'+' | b'-')
        && bytes[bytes.len() - 3] == b':'
}

/// The refusal of a date-time body that did not parse: [`MsParseError::Precision`] when only
/// its fraction is too long (four or more digits after a valid whole-second part).
fn too_precise(text: &str) -> MsParseError {
    match text.split_once('.') {
        Some((whole, fraction))
            if fraction.len() > 3
                && fraction.bytes().all(|b| b.is_ascii_digit())
                && parse_date_time(whole).is_some() =>
        {
            MsParseError::Precision
        }
        _ => MsParseError::Malformed,
    }
}

/// The decimal number of the ASCII digits `text`, or `None` when one is not a digit.
fn digits(text: &str) -> Option<u32> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

/// A date `YYYY-MM-DD`.
fn parse_date(text: &str) -> Option<Date> {
    let bytes = text.as_bytes();
    if bytes.len() != 10 || bytes.get(4) != Some(&b'-') || bytes.get(7) != Some(&b'-') {
        return None;
    }
    let year = i32::try_from(digits(text.get(0..4)?)?).ok()?;
    let month = Month::try_from(u8::try_from(digits(text.get(5..7)?)?).ok()?).ok()?;
    let day = u8::try_from(digits(text.get(8..10)?)?).ok()?;
    Date::from_calendar_date(year, month, day).ok()
}

/// `YYYY-MM-DDTHH:MM:SS`, optionally followed by `.` and 1 to 3 digits: the whole-second
/// date-time and the milliseconds the fraction gives (`.25` is 250).
fn parse_date_time(text: &str) -> Option<(PrimitiveDateTime, Option<u16>)> {
    let (whole, fraction) = match text.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (text, None),
    };
    let bytes = whole.as_bytes();
    if bytes.len() != 19
        || bytes.get(10) != Some(&b'T')
        || bytes.get(13) != Some(&b':')
        || bytes.get(16) != Some(&b':')
    {
        return None;
    }
    let date = parse_date(whole.get(0..10)?)?;
    let hour = u8::try_from(digits(whole.get(11..13)?)?).ok()?;
    let minute = u8::try_from(digits(whole.get(14..16)?)?).ok()?;
    let second = u8::try_from(digits(whole.get(17..19)?)?).ok()?;
    let time = Time::from_hms(hour, minute, second).ok()?;
    let millis = match fraction {
        None => None,
        Some(f) if (1..=3).contains(&f.len()) => {
            let value = u16::try_from(digits(f)?).ok()?;
            // `.2` is 200 ms, `.25` 250 ms, `.250` 250 ms.
            Some(value * 10u16.pow(3 - u32::try_from(f.len()).ok()?))
        }
        Some(_) => return None,
    };
    Some((PrimitiveDateTime::new(date, time), millis))
}

/// Appends `YYYY-MM-DD`.
fn write_date(out: &mut String, date: Date) {
    // Writing to a `String` cannot fail.
    let _ = write!(
        out,
        "{:04}-{:02}-{:02}",
        date.year(),
        u8::from(date.month()),
        date.day()
    );
}

/// Appends `YYYY-MM-DDTHH:MM:SS`.
fn write_date_time(out: &mut String, at: PrimitiveDateTime) {
    write_date(out, at.date());
    // Writing to a `String` cannot fail.
    let _ = write!(
        out,
        "T{:02}:{:02}:{:02}",
        at.hour(),
        at.minute(),
        at.second()
    );
}
