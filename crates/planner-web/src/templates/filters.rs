//! askama filters of the WEBSITE templates.
//!
//! The date filters format UTC dates as `YYYY-MM-DD` and UTC date-times as
//! `YYYY-MM-DD HH:MM:SS UTC`, with the hour on the 24-hour clock (FR-PLT-007, FR-PLT-008):
//! the formatting is presentation (layered-architecture.md LA31). Each filter returns a value
//! whose `Display` writes the digits straight into the template's output, so no intermediate
//! `String` is built (testing.md T9). An absent value (`None`) renders nothing.
//! `utc_datetime_input` writes the `YYYY-MM-DDTHH:MM:SS` value of a `datetime-local` input with
//! `step="1"`, seconds kept (web-api.md WEBSITE routes, Request bodies).
//!
//! Templates reach the filters as `{{ value|utc_date }}` and `{{ value|utc_datetime }}`, with
//! this module in scope as `filters` (askama looks custom filters up in `filters`).

#![allow(
    clippy::inline_always,
    reason = "askama::filter_fn generates #[inline(always)] on execute"
)]

use std::fmt;

use planner_domain::time::{UtcDate, UtcDateTime, UtcDateTimeMs};

/// A filter input that may hold a [`UtcDate`]: the date itself, an `Option` of it, or a
/// reference to either.
pub trait DateInput {
    /// The date to render, `None` to render nothing.
    fn utc_date(&self) -> Option<UtcDate>;
}

impl DateInput for UtcDate {
    fn utc_date(&self) -> Option<UtcDate> {
        Some(*self)
    }
}

impl DateInput for Option<UtcDate> {
    fn utc_date(&self) -> Option<UtcDate> {
        *self
    }
}

impl<T: DateInput + ?Sized> DateInput for &T {
    fn utc_date(&self) -> Option<UtcDate> {
        (**self).utc_date()
    }
}

/// A filter input that may hold a [`UtcDateTime`]: the date-time itself, an `Option` of it, or
/// a reference to either.
pub trait DateTimeInput {
    /// The date-time to render, `None` to render nothing.
    fn utc_datetime(&self) -> Option<UtcDateTime>;
}

impl DateTimeInput for UtcDateTime {
    fn utc_datetime(&self) -> Option<UtcDateTime> {
        Some(*self)
    }
}

impl DateTimeInput for Option<UtcDateTime> {
    fn utc_datetime(&self) -> Option<UtcDateTime> {
        *self
    }
}

impl<T: DateTimeInput + ?Sized> DateTimeInput for &T {
    fn utc_datetime(&self) -> Option<UtcDateTime> {
        (**self).utc_datetime()
    }
}

/// A millisecond date-time (FR-PLT-009) is displayed to the second, truncated, never rounded,
/// so the WEBSITE never shows a second later than the one recorded (FR-PLT-008; architecture.md
/// Date-times and audit changes).
impl DateTimeInput for UtcDateTimeMs {
    fn utc_datetime(&self) -> Option<UtcDateTime> {
        Some(self.to_whole_seconds())
    }
}

impl DateTimeInput for Option<UtcDateTimeMs> {
    fn utc_datetime(&self) -> Option<UtcDateTime> {
        self.map(UtcDateTimeMs::to_whole_seconds)
    }
}

/// A UTC date displayed as `YYYY-MM-DD`; nothing when absent (FR-PLT-008).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DateText(Option<UtcDate>);

impl DateText {
    /// The text of `date`.
    #[must_use]
    pub const fn of(date: UtcDate) -> Self {
        Self(Some(date))
    }
}

impl fmt::Display for DateText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Some(date) = self.0 else {
            return Ok(());
        };
        let date = date.get();
        write!(
            f,
            "{:04}-{:02}-{:02}",
            date.year(),
            u8::from(date.month()),
            date.day()
        )
    }
}

/// A UTC date-time displayed as `YYYY-MM-DD HH:MM:SS UTC`, 24-hour clock; nothing when absent
/// (FR-PLT-007, FR-PLT-008).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DateTimeText(Option<UtcDateTime>);

impl From<UtcDateTime> for DateTimeText {
    fn from(at: UtcDateTime) -> Self {
        Self(Some(at))
    }
}

impl fmt::Display for DateTimeText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Some(datetime) = self.0 else {
            return Ok(());
        };
        let datetime = datetime.get();
        write!(
            f,
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02} UTC",
            datetime.year(),
            u8::from(datetime.month()),
            datetime.day(),
            datetime.hour(),
            datetime.minute(),
            datetime.second()
        )
    }
}

/// The name by which the WEBSITE shows a user: the name to display, or `User #<id>` without one
/// (LA32, FR-IDN-030). The templates reach it by the macros `user` and `user_name`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UserName<'a> {
    display: Option<&'a str>,
    id: u32,
}

/// The name shown of the user `id`, whose name to display is `display`.
#[must_use]
pub const fn user_name(display: Option<&str>, id: u32) -> UserName<'_> {
    UserName { display, id }
}

impl fmt::Display for UserName<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.display {
            Some(display) => f.write_str(display),
            None => write!(f, "User #{}", self.id),
        }
    }
}

/// `{{ value|utc_date }}`: a [`UtcDate`] as `YYYY-MM-DD`, nothing for `None` (LA31, FR-PLT-008).
#[askama::filter_fn]
pub fn utc_date<T: DateInput>(value: T, _env: &dyn askama::Values) -> askama::Result<DateText> {
    Ok(DateText(value.utc_date()))
}

/// `{{ value|utc_datetime }}`: a [`UtcDateTime`] as `YYYY-MM-DD HH:MM:SS UTC`, nothing for
/// `None` (LA31, FR-PLT-007, FR-PLT-008).
#[askama::filter_fn]
pub fn utc_datetime<T: DateTimeInput>(
    value: T,
    _env: &dyn askama::Values,
) -> askama::Result<DateTimeText> {
    Ok(DateTimeText(value.utc_datetime()))
}

/// A UTC date-time as the value of an `<input type="datetime-local" step="1">`,
/// `YYYY-MM-DDTHH:MM:SS` with the seconds kept; nothing when absent (web-api.md WEBSITE routes,
/// Request bodies).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DateTimeInputText(Option<UtcDateTime>);

impl fmt::Display for DateTimeInputText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Some(datetime) = self.0 else {
            return Ok(());
        };
        let datetime = datetime.get();
        write!(
            f,
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
            datetime.year(),
            u8::from(datetime.month()),
            datetime.day(),
            datetime.hour(),
            datetime.minute(),
            datetime.second()
        )
    }
}

/// `{{ value|utc_datetime_input }}`: a [`UtcDateTime`] as the `YYYY-MM-DDTHH:MM:SS` value of a
/// `datetime-local` input with `step="1"`, nothing for `None` (web-api.md WEBSITE routes, Request bodies).
#[askama::filter_fn]
pub fn utc_datetime_input<T: DateTimeInput>(
    value: T,
    _env: &dyn askama::Values,
) -> askama::Result<DateTimeInputText> {
    Ok(DateTimeInputText(value.utc_datetime()))
}

/// The stored value of a millisecond date-time in the W15 form `YYYY-MM-DDTHH:MM:SS.sssZ`;
/// nothing when absent: the hidden field `starteddt_stored` of the Work Item edit form
/// (web-api.md WEBSITE routes, Start date-time; TOQ-050).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StoredMsText(Option<UtcDateTimeMs>);

impl fmt::Display for StoredMsText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Some(at) => f.write_str(&at.format()),
            None => Ok(()),
        }
    }
}

/// `{{ value|utc_datetime_stored }}`: an `Option<UtcDateTimeMs>` in the W15 form, nothing for
/// `None` (TOQ-050).
#[askama::filter_fn]
pub fn utc_datetime_stored(
    value: &Option<UtcDateTimeMs>,
    _env: &dyn askama::Values,
) -> askama::Result<StoredMsText> {
    Ok(StoredMsText(*value))
}

#[cfg(test)]
mod tests {
    use askama::Template;
    use planner_domain::time::{UtcDate, UtcDateTime};
    use time::{Date, Month, PrimitiveDateTime, Time};

    use super::{DateText, DateTimeInputText, DateTimeText};
    use crate::templates::filters;

    fn date(year: i32, month: Month, day: u8) -> UtcDate {
        UtcDate::new(Date::from_calendar_date(year, month, day).expect("date"))
    }

    fn datetime(year: i32, month: Month, day: u8, h: u8, m: u8, s: u8) -> UtcDateTime {
        let time = Time::from_hms(h, m, s).expect("time");
        UtcDateTime::from_whole_seconds(PrimitiveDateTime::new(date(year, month, day).get(), time))
            .expect("whole seconds")
    }

    /// The three filters as templates call them, on a value, an `Option` and a reference.
    #[derive(Template)]
    #[template(
        source = "{{ day|utc_date }}|{{ none_day|utc_date }}|{{ at|utc_datetime }}|{{ none_at|utc_datetime }}|{{ at|utc_datetime_input }}|{{ none_at|utc_datetime_input }}|{{ day_ref|utc_date }}",
        ext = "html"
    )]
    struct Filters<'a> {
        day: UtcDate,
        none_day: Option<UtcDate>,
        at: Option<UtcDateTime>,
        none_at: Option<UtcDateTime>,
        day_ref: &'a Option<UtcDate>,
    }

    #[test]
    fn fr_plt_008_acceptance_criteria() {
        // Closed at 14:05:09 UTC on 30 November 2026; planned start 1 December 2026.
        assert_eq!(
            DateTimeText(Some(datetime(2026, Month::November, 30, 14, 5, 9))).to_string(),
            "2026-11-30 14:05:09 UTC"
        );
        assert_eq!(
            DateText(Some(date(2026, Month::December, 1))).to_string(),
            "2026-12-01"
        );
    }

    #[test]
    fn leap_day_and_last_second() {
        assert_eq!(
            DateText(Some(date(2024, Month::February, 29))).to_string(),
            "2024-02-29"
        );
        assert_eq!(
            DateTimeText(Some(datetime(2024, Month::February, 29, 23, 59, 59))).to_string(),
            "2024-02-29 23:59:59 UTC"
        );
        assert_eq!(
            DateTimeInputText(Some(datetime(2024, Month::February, 29, 23, 59, 59))).to_string(),
            "2024-02-29T23:59:59"
        );
        // 24-hour clock, zero-padded fields (FR-PLT-008).
        assert_eq!(
            DateTimeText(Some(datetime(987, Month::January, 2, 0, 0, 0))).to_string(),
            "0987-01-02 00:00:00 UTC"
        );
    }

    #[test]
    fn none_renders_nothing() {
        assert_eq!(DateText(None).to_string(), "");
        assert_eq!(DateTimeText(None).to_string(), "");
        assert_eq!(DateTimeInputText(None).to_string(), "");
    }

    #[test]
    fn filters_render_in_templates() {
        let day_ref = Some(date(2026, Month::December, 1));
        let out = Filters {
            day: date(2026, Month::December, 1),
            none_day: None,
            at: Some(datetime(2026, Month::November, 30, 14, 5, 9)),
            none_at: None,
            day_ref: &day_ref,
        }
        .render()
        .expect("render");
        assert_eq!(
            out,
            "2026-12-01||2026-11-30 14:05:09 UTC||2026-11-30T14:05:09||2026-12-01"
        );
    }
}
