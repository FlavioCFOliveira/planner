//! Unit tests of `UtcDate` and `UtcDateTime` (testing.md T1; FR-PLT-005, NFR-DATA-001, D6).

use std::time::SystemTime;

use planner_domain::time::{UtcDate, UtcDateTime};
use time::{Date, Month, PrimitiveDateTime, Time};

fn date(year: i32, month: Month, day: u8) -> Date {
    Date::from_calendar_date(year, month, day).unwrap()
}

fn at(hour: u8, minute: u8, second: u8, nanosecond: u32) -> PrimitiveDateTime {
    PrimitiveDateTime::new(
        date(2026, Month::November, 30),
        Time::from_hms_nano(hour, minute, second, nanosecond).unwrap(),
    )
}

#[test]
fn fr_plt_005_utc_date_wraps_any_calendar_date() {
    for d in [Date::MIN, date(2028, Month::February, 29), Date::MAX] {
        assert_eq!(UtcDate::new(d).get(), d);
    }
    assert!(
        UtcDate::new(date(2026, Month::January, 1)) < UtcDate::new(date(2026, Month::January, 2))
    );
}

#[test]
fn nfr_data_001_from_whole_seconds_accepts_whole_seconds() {
    for value in [
        at(0, 0, 0, 0),
        at(23, 59, 59, 0),
        PrimitiveDateTime::new(Date::MAX, Time::MIDNIGHT),
    ] {
        assert_eq!(
            UtcDateTime::from_whole_seconds(value).map(UtcDateTime::get),
            Some(value)
        );
    }
}

#[test]
fn nfr_data_001_from_whole_seconds_refuses_a_fractional_second() {
    for nanosecond in [1, 500_000_000, 999_999_999] {
        assert_eq!(
            UtcDateTime::from_whole_seconds(at(12, 0, 0, nanosecond)),
            None
        );
    }
    assert_eq!(
        UtcDateTime::from_whole_seconds(PrimitiveDateTime::MAX),
        None
    );
}

#[test]
fn dm8_d6_a_system_instant_is_truncated_to_the_millisecond_in_utc() {
    let instant = SystemTime::from(at(10, 0, 59, 999_999_999).assume_utc());
    let ms = UtcDateTimeMs::from_system_time(instant);
    assert_eq!(ms.get(), at(10, 0, 59, 999_000_000));
    assert_eq!(ms.to_whole_seconds().get(), at(10, 0, 59, 0));
}

#[test]
fn nfr_data_001_utc_date_times_order_chronologically() {
    let earlier = UtcDateTime::from_whole_seconds(at(10, 0, 0, 0)).unwrap();
    let later = UtcDateTime::from_whole_seconds(at(10, 0, 1, 0)).unwrap();
    assert!(earlier < later);
}

// ------------------------------------------------------------------------------------------
// UtcDateTimeMs (FR-PLT-009, FR-WI-026, DM8; web-api.md Representation, W15)
// ------------------------------------------------------------------------------------------

use planner_domain::time::{MsParseError, UtcDateTimeMs};

#[test]
fn dm8_from_millis_refuses_a_digit_below_the_millisecond() {
    assert!(UtcDateTimeMs::from_millis(at(10, 0, 0, 250_000_000)).is_some());
    assert!(UtcDateTimeMs::from_millis(at(10, 0, 0, 250_000_001)).is_none());
    assert!(UtcDateTimeMs::from_millis(at(10, 0, 0, 250_100_000)).is_none());
}

#[test]
fn dm8_to_whole_seconds_truncates_never_rounds() {
    let ms = UtcDateTimeMs::from_millis(at(10, 0, 59, 999_000_000)).unwrap();
    assert_eq!(ms.to_whole_seconds().get(), at(10, 0, 59, 0));
    assert_eq!(ms.millisecond(), 999);
}

#[test]
fn w15_format_always_has_three_fractional_digits() {
    let whole = UtcDateTimeMs::from_millis(at(9, 0, 0, 0)).unwrap();
    assert_eq!(whole.format(), "2026-11-30T09:00:00.000Z");
    let ms = UtcDateTimeMs::from_millis(at(10, 15, 30, 120_000_000)).unwrap();
    assert_eq!(ms.format(), "2026-11-30T10:15:30.120Z");
    // A fixed width makes the text order equal the time order.
    assert!(whole.format() < ms.format());
}

#[test]
fn fr_wi_026_input_forms_parse_and_finer_ones_are_refused() {
    let ms = |t| UtcDateTimeMs::parse(t).map(UtcDateTimeMs::millisecond);
    assert_eq!(ms("2026-12-07T09:00:00.250Z"), Ok(250));
    assert_eq!(ms("2026-12-07T09:00:00.25Z"), Ok(250));
    assert_eq!(ms("2026-12-07T09:00:00.2Z"), Ok(200));
    assert_eq!(ms("2026-12-07T09:00:00Z"), Ok(0));
    assert_eq!(
        ms("2026-12-07T09:00:00.2501Z"),
        Err(MsParseError::Precision)
    );
    assert_eq!(
        ms("2026-12-07T09:00:00+01:00"),
        Err(MsParseError::Precision)
    );
    assert_eq!(ms("2026-12-07T09:00:00.Z"), Err(MsParseError::Malformed));
    assert_eq!(ms("2026-12-07 09:00:00Z"), Err(MsParseError::Malformed));
    assert_eq!(ms("2026-12-07T09:00:00"), Err(MsParseError::Malformed));
    assert_eq!(
        UtcDateTimeMs::parse_local("2026-12-07T09:00:00.5").map(UtcDateTimeMs::millisecond),
        Ok(500)
    );
}

#[test]
fn w4_whole_second_and_date_forms_round_trip() {
    let at = UtcDateTime::parse("2026-11-30T10:00:00Z").unwrap();
    assert_eq!(at.format(), "2026-11-30T10:00:00Z");
    assert!(UtcDateTime::parse("2026-11-30T10:00:00.000Z").is_none());
    assert!(UtcDateTime::parse("2026-11-30T10:00:00").is_none());
    assert_eq!(UtcDateTime::parse_local("2026-11-30T10:00:00"), Some(at));
    assert!(UtcDateTime::parse_local("2026-11-30T10:00:00Z").is_none());
    assert!(UtcDateTime::parse_local("2026-11-30T10:00:00.5").is_none());
    let day = UtcDate::parse("2026-02-28").unwrap();
    assert_eq!(day.format(), "2026-02-28");
    assert!(UtcDate::parse("2026-02-30").is_none());
}

// ------------------------------------------------------------------------------------------
// The dates accepted (FR-PLT-037)
// ------------------------------------------------------------------------------------------

#[test]
fn fr_plt_037_the_dates_accepted_are_those_of_the_two_constants() {
    use planner_domain::time::UtcDate;
    assert_eq!(UtcDate::MIN.format(), "1000-01-01");
    assert_eq!(UtcDate::MAX.format(), "9999-12-31");
    for (text, accepted) in [
        ("0000-01-01", false),
        ("0026-12-01", false),
        ("0999-12-31", false),
        ("1000-01-01", true),
        ("2026-12-01", true),
        ("9999-12-31", true),
    ] {
        let date = UtcDate::parse(text).expect("a date");
        assert_eq!(date.is_accepted(), accepted, "{text}");
        for time in ["00:00:00", "23:59:59.999"] {
            let at = UtcDateTimeMs::parse(&format!("{text}T{time}Z")).expect("a date-time");
            assert_eq!(at.date(), date, "{text}T{time}");
        }
    }
}
