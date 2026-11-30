//! Unit tests of `UtcDate` and `UtcDateTime` (testing.md T1; FR-PLT-005, NFR-DATA-001, D6).

use planner_domain::time::{UtcDate, UtcDateTime};
use time::{Date, Month, OffsetDateTime, PrimitiveDateTime, Time};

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
fn d6_now_is_truncated_to_whole_seconds_in_utc() {
    let before = OffsetDateTime::now_utc().unix_timestamp();
    let now = UtcDateTime::now();
    let after = OffsetDateTime::now_utc().unix_timestamp();
    assert_eq!(now.get().nanosecond(), 0);
    let seconds = now.get().assume_utc().unix_timestamp();
    assert!(
        before <= seconds && seconds <= after,
        "{before} <= {seconds} <= {after}"
    );
}

#[test]
fn nfr_data_001_utc_date_times_order_chronologically() {
    let earlier = UtcDateTime::from_whole_seconds(at(10, 0, 0, 0)).unwrap();
    let later = UtcDateTime::from_whole_seconds(at(10, 0, 1, 0)).unwrap();
    assert!(earlier < later);
}
