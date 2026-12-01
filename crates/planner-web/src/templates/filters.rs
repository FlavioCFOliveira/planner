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

use planner_domain::time::{UtcDate, UtcDateTime};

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

/// A UTC date displayed as `YYYY-MM-DD`; nothing when absent (FR-PLT-008).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DateText(Option<UtcDate>);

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
