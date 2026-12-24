use lib_date::{Calendar, DateRange};

fn at(s: &str) -> Calendar {
    Calendar::parse_datetime(s).expect("valid datetime")
}

fn fmt(c: Calendar) -> String {
    c.format_datetime()
}

#[test]
fn previous_month_on_the_31st_does_not_panic() {
    let now = at("2026-03-31 10:00:00");
    assert_eq!(fmt(now.months_beg(-1)), "2026-02-01 00:00:00");
    assert_eq!(fmt(now.months_end(-1)), "2026-02-28 23:59:59");

    let now = at("2025-12-31 10:00:00");
    assert_eq!(fmt(now.months_beg(-1)), "2025-11-01 00:00:00");
    assert_eq!(fmt(now.months_end(-1)), "2025-11-30 23:59:59");
}

#[test]
fn month_offsets_cross_year_boundaries() {
    let now = at("2026-01-15 08:00:00");
    assert_eq!(fmt(now.months_beg(-3)), "2025-10-01 00:00:00");
    assert_eq!(fmt(now.months_end(11)), "2026-12-31 23:59:59");
    assert_eq!(fmt(now.months_beg(12)), "2027-01-01 00:00:00");
}

#[test]
fn next_month_from_the_31st_lands_in_the_next_month() {
    let now = at("2025-01-31 12:00:00");
    assert_eq!(fmt(now.months_beg(1)), "2025-02-01 00:00:00");
    assert_eq!(fmt(now.months_end(1)), "2025-02-28 23:59:59");
}

#[test]
fn previous_year_on_leap_day_does_not_panic() {
    let now = at("2024-02-29 09:00:00");
    assert_eq!(fmt(now.years_beg(-1)), "2023-01-01 00:00:00");
    assert_eq!(fmt(now.years_end(-1)), "2023-12-31 23:59:59");
}

#[test]
fn date_ranges_relative_to_a_fixed_day() {
    // 2025-09-19 是周五
    let now = at("2025-09-19 15:30:00");
    let range = |r: DateRange| r.get_range_at(&now);
    let pair = |a: &str, b: &str| (a.to_string(), b.to_string());

    assert_eq!(range(DateRange::CurrentWeek), pair("2025-09-15 00:00:00", "2025-09-21 23:59:59"));
    assert_eq!(range(DateRange::CurrentMonth), pair("2025-09-01 00:00:00", "2025-09-30 23:59:59"));
    assert_eq!(range(DateRange::CurrentYear), pair("2025-01-01 00:00:00", "2025-12-31 23:59:59"));
    assert_eq!(range(DateRange::PreviousWeek), pair("2025-09-08 00:00:00", "2025-09-14 23:59:59"));
    assert_eq!(range(DateRange::PreviousMonth), pair("2025-08-01 00:00:00", "2025-08-31 23:59:59"));
    assert_eq!(range(DateRange::PreviousYear), pair("2024-01-01 00:00:00", "2024-12-31 23:59:59"));
    // 近 N 天包含今天，共 N 天
    assert_eq!(range(DateRange::Last7Days), pair("2025-09-13 00:00:00", "2025-09-19 23:59:59"));
    assert_eq!(range(DateRange::Last14Days), pair("2025-09-06 00:00:00", "2025-09-19 23:59:59"));
    assert_eq!(range(DateRange::Last30Days), pair("2025-08-21 00:00:00", "2025-09-19 23:59:59"));
}

#[test]
fn previous_month_range_on_month_end_does_not_panic() {
    let now = at("2026-05-31 23:00:00");
    assert_eq!(
        DateRange::PreviousMonth.get_range_at(&now),
        ("2026-04-01 00:00:00".to_string(), "2026-04-30 23:59:59".to_string())
    );
}

#[test]
fn parse_datetime_rejects_invalid_values() {
    assert!(Calendar::parse_datetime("2025-13-45 99:99:99").is_none());
    assert!(Calendar::parse_datetime("2025-02-29 10:00:00").is_none());
    assert!(Calendar::parse_datetime("not a date").is_none());
    assert!(Calendar::parse_datetime("").is_none());
}

#[test]
fn parse_datetime_accepts_datetime_and_date() {
    assert_eq!(fmt(at("2025-01-05 08:30:00")), "2025-01-05 08:30:00");
    assert_eq!(fmt(at("2025-01-05")), "2025-01-05 00:00:00");
}
