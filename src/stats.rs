//! Day arithmetic of the visit statistics. A day is a calendar day in the operator's time zone
//! (`TIAOTIAOMAO_TZ_OFFSET_HOURS`, old name `MULTIHOP_TZ_OFFSET_HOURS`, UTC+8 by default),
//! written `YYYY-MM-DD`. Every period the pages show (today, yesterday, last 7 days, last 30
//! days) is worked out here, in one place, from the same clock reading, so the pages, the API
//! and the writer never disagree about what "today" is.

use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

use time::{Date, Duration, OffsetDateTime};

/// Beijing time
pub const DEFAULT_TZ_OFFSET_HOURS: i32 = 8;

/// How many days of unique visitors are kept. The longest period shown is 30 days.
pub const VISITOR_KEEP_DAYS: i64 = 31;

/// The time zone of the day boundaries. Read from the environment once.
pub fn tz_offset_hours() -> i32 {
    static OFFSET: OnceLock<i32> = OnceLock::new();
    *OFFSET.get_or_init(|| {
        parse_tz_offset(crate::env_compat::var("TIAOTIAOMAO_TZ_OFFSET_HOURS").as_deref())
    })
}

/// `TIAOTIAOMAO_TZ_OFFSET_HOURS` (old name `MULTIHOP_TZ_OFFSET_HOURS`): whole hours from UTC,
/// -12 to 14. A bad value is reported and the default is used, so a typo cannot stop the server.
pub fn parse_tz_offset(raw: Option<&str>) -> i32 {
    match raw.map(str::trim) {
        None | Some("") => DEFAULT_TZ_OFFSET_HOURS,
        Some(text) => match text.parse::<i32>() {
            Ok(hours) if (-12..=14).contains(&hours) => hours,
            _ => {
                tracing::warn!(
                    "TIAOTIAOMAO_TZ_OFFSET_HOURS 的值 {:?} 无效，应为 -12 到 14 的整数，已改用 {}",
                    text,
                    DEFAULT_TZ_OFFSET_HOURS
                );
                DEFAULT_TZ_OFFSET_HOURS
            }
        },
    }
}

/// `UTC+8`
pub fn tz_label(offset_hours: i32) -> String {
    format!("UTC{:+}", offset_hours)
}

pub fn day_string(date: Date) -> String {
    format!(
        "{:04}-{:02}-{:02}",
        date.year(),
        date.month() as u8,
        date.day()
    )
}

/// The calendar date in the time zone at a moment given in unix seconds
pub fn local_date(now_unix: i64, offset_hours: i32) -> Date {
    let shifted = now_unix + i64::from(offset_hours) * 3600;
    OffsetDateTime::from_unix_timestamp(shifted)
        .unwrap_or(OffsetDateTime::UNIX_EPOCH)
        .date()
}

/// The hour of the day (0 to 23) in the time zone at a moment given in unix seconds
pub fn local_hour(now_unix: i64, offset_hours: i32) -> u8 {
    let shifted = now_unix + i64::from(offset_hours) * 3600;
    OffsetDateTime::from_unix_timestamp(shifted)
        .unwrap_or(OffsetDateTime::UNIX_EPOCH)
        .hour()
}

/// The days the four periods cover. All of them end today; "last 7 days" and "last 30 days"
/// include today, so they start 6 and 29 days back.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct DayRanges {
    pub today: String,
    pub yesterday: String,
    /// First day of "last 7 days"
    pub last_7_days_from: String,
    /// First day of "last 30 days"
    pub last_30_days_from: String,
    /// Unique-visitor rows older than this day are dropped
    #[serde(skip)]
    pub keep_from: String,
}

impl DayRanges {
    pub fn at(now_unix: i64, offset_hours: i32) -> Self {
        let today = local_date(now_unix, offset_hours);
        let back = |days: i64| day_string(today - Duration::days(days));
        Self {
            today: day_string(today),
            yesterday: back(1),
            last_7_days_from: back(6),
            last_30_days_from: back(29),
            keep_from: back(VISITOR_KEEP_DAYS),
        }
    }

    pub fn now() -> Self {
        let now = now_unix();
        Self::at(now, tz_offset_hours())
    }
}

/// Unix seconds of the current moment
pub fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::Month;

    /// Unix seconds of a UTC moment
    fn utc(y: i32, m: Month, d: u8, hh: u8, mm: u8) -> i64 {
        Date::from_calendar_date(y, m, d)
            .unwrap()
            .with_hms(hh, mm, 0)
            .unwrap()
            .assume_utc()
            .unix_timestamp()
    }

    #[test]
    fn the_day_changes_at_midnight_of_the_configured_zone() {
        // 16:30 UTC on 28 Feb is 00:30 on 1 Mar in UTC+8, still 28 Feb in UTC
        let moment = utc(2026, Month::February, 28, 16, 30);
        assert_eq!(DayRanges::at(moment, 8).today, "2026-03-01");
        assert_eq!(DayRanges::at(moment, 0).today, "2026-02-28");
        // one minute earlier is still the 28th in UTC+8
        let before = utc(2026, Month::February, 28, 15, 59);
        assert_eq!(DayRanges::at(before, 8).today, "2026-02-28");
        // west of UTC the date can be the day before
        let early = utc(2026, Month::March, 1, 3, 0);
        assert_eq!(DayRanges::at(early, -5).today, "2026-02-28");
    }

    #[test]
    fn yesterday_crosses_month_and_year_boundaries_and_leap_days() {
        let r = DayRanges::at(utc(2026, Month::February, 28, 16, 30), 8);
        assert_eq!(
            (r.today.as_str(), r.yesterday.as_str()),
            ("2026-03-01", "2026-02-28")
        );
        // 2028 is a leap year
        let r = DayRanges::at(utc(2028, Month::February, 29, 16, 30), 8);
        assert_eq!(
            (r.today.as_str(), r.yesterday.as_str()),
            ("2028-03-01", "2028-02-29")
        );
        let r = DayRanges::at(utc(2026, Month::December, 31, 16, 30), 8);
        assert_eq!(
            (r.today.as_str(), r.yesterday.as_str()),
            ("2027-01-01", "2026-12-31")
        );
    }

    #[test]
    fn last_7_and_30_days_count_back_from_today_and_include_it() {
        let r = DayRanges::at(utc(2026, Month::March, 10, 4, 0), 8);
        assert_eq!(r.today, "2026-03-10");
        // 7 days: the 4th to the 10th
        assert_eq!(r.last_7_days_from, "2026-03-04");
        // 30 days: 9 Feb to 10 Mar (28 days in Feb 2026)
        assert_eq!(r.last_30_days_from, "2026-02-09");
        assert_eq!(r.keep_from, "2026-02-07");
    }

    #[test]
    fn tz_offset_accepts_whole_hours_and_falls_back_on_anything_else() {
        assert_eq!(parse_tz_offset(None), 8);
        assert_eq!(parse_tz_offset(Some("")), 8);
        assert_eq!(parse_tz_offset(Some("0")), 0);
        assert_eq!(parse_tz_offset(Some(" -5 ")), -5);
        assert_eq!(parse_tz_offset(Some("14")), 14);
        assert_eq!(parse_tz_offset(Some("15")), 8);
        assert_eq!(parse_tz_offset(Some("八")), 8);
        assert_eq!(parse_tz_offset(Some("5.5")), 8);
        assert_eq!(tz_label(8), "UTC+8");
        assert_eq!(tz_label(-5), "UTC-5");
    }
}
