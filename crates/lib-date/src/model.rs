#![allow(dead_code)]

use chrono::{
    DateTime, Datelike, Duration, FixedOffset, Local, NaiveDate, NaiveDateTime, NaiveTime,
    TimeZone, Timelike,
};

#[derive(Debug, Clone)]
pub struct Calendar {
    now: DateTime<FixedOffset>,
}

/// 计算 (year, month) 偏移 delta 个月后的年月
fn add_months(year: i32, month: u32, delta: i32) -> (i32, u32) {
    let total = year * 12 + (month as i32 - 1) + delta;
    (total.div_euclid(12), total.rem_euclid(12) as u32 + 1)
}

/// 某年某月的最后一天
fn last_day_of_month(year: i32, month: u32) -> NaiveDate {
    let (ny, nm) = add_months(year, month, 1);
    NaiveDate::from_ymd_opt(ny, nm, 1)
        .and_then(|d| d.pred_opt())
        .expect("valid month")
}

/// 将本地时间转换为带时区的时间，DST 等无法确定时退回指定时区
fn localize(ndt: NaiveDateTime, fallback: &FixedOffset) -> DateTime<FixedOffset> {
    match Local.from_local_datetime(&ndt).earliest() {
        Some(dt) => dt.fixed_offset(),
        None => fallback.from_utc_datetime(&(ndt - Duration::seconds(fallback.local_minus_utc() as i64))),
    }
}

impl Calendar {
    pub fn now() -> Self {
        Self {
            now: Local::now().fixed_offset(),
        }
    }

    pub fn year(&self) -> i32 {
        self.now.year()
    }

    pub fn month(&self) -> u32 {
        self.now.month()
    }

    pub fn day(&self) -> u32 {
        self.now.day()
    }

    pub fn hour(&self) -> u32 {
        self.now.hour()
    }

    pub fn minute(&self) -> u32 {
        self.now.minute()
    }

    pub fn second(&self) -> u32 {
        self.now.second()
    }

    /// 指定日期的 00:00:00
    fn at_beg(&self, date: NaiveDate) -> Self {
        Self {
            now: localize(date.and_time(NaiveTime::MIN), self.now.offset()),
        }
    }

    /// 指定日期的 23:59:59
    fn at_end(&self, date: NaiveDate) -> Self {
        let time = NaiveTime::from_hms_opt(23, 59, 59).expect("valid time");
        Self {
            now: localize(date.and_time(time), self.now.offset()),
        }
    }

    pub fn week_beg(&self) -> Self {
        let offset = self.now.weekday().num_days_from_monday() as i32;
        self.days_beg(-offset)
    }
    pub fn week_end(&self) -> Self {
        let offset = self.now.weekday().num_days_from_monday() as i32;
        self.days_end(6 - offset)
    }
    pub fn month_beg(&self) -> Self {
        self.months_beg(0)
    }
    pub fn month_end(&self) -> Self {
        self.months_end(0)
    }
    pub fn year_beg(&self) -> Self {
        self.years_beg(0)
    }
    pub fn year_end(&self) -> Self {
        self.years_end(0)
    }

    /// 偏移 days 天后当天的 00:00:00
    pub fn days_beg(&self, days: i32) -> Self {
        self.at_beg(self.now.date_naive() + Duration::days(days as i64))
    }

    /// 偏移 days 天后当天的 23:59:59
    pub fn days_end(&self, days: i32) -> Self {
        self.at_end(self.now.date_naive() + Duration::days(days as i64))
    }

    /// 偏移 month 个月后当月 1 号的 00:00:00
    pub fn months_beg(&self, month: i32) -> Self {
        let (y, m) = add_months(self.now.year(), self.now.month(), month);
        self.at_beg(NaiveDate::from_ymd_opt(y, m, 1).expect("valid date"))
    }

    /// 偏移 month 个月后当月最后一天的 23:59:59
    pub fn months_end(&self, month: i32) -> Self {
        let (y, m) = add_months(self.now.year(), self.now.month(), month);
        self.at_end(last_day_of_month(y, m))
    }

    /// 偏移 year 年后 1 月 1 号的 00:00:00
    pub fn years_beg(&self, year: i32) -> Self {
        let y = self.now.year() + year;
        self.at_beg(NaiveDate::from_ymd_opt(y, 1, 1).expect("valid date"))
    }

    /// 偏移 year 年后 12 月 31 号的 23:59:59
    pub fn years_end(&self, year: i32) -> Self {
        let y = self.now.year() + year;
        self.at_end(NaiveDate::from_ymd_opt(y, 12, 31).expect("valid date"))
    }

    pub fn from_timestamp(timestamp: i64) -> Self {
        let native = match DateTime::from_timestamp(timestamp, 0) {
            Some(v) => v,
            None => {
                return Self::now();
            }
        };
        Self {
            now: native.with_timezone(Local::now().offset()),
        }
    }

    pub fn from_datetime(date: &DateTime<FixedOffset>) -> Self {
        Self { now: *date }
    }

    /// 严格解析本地时间字符串，兼容两种格式：YYYY-MM-DD HH:MM:SS 和 YYYY-MM-DD。
    /// 格式或数值非法（如 13 月、2 月 30 号）时返回 None
    pub fn parse_datetime(datetime: &str) -> Option<Self> {
        let datetime = datetime.trim();
        let ndt = NaiveDateTime::parse_from_str(datetime, "%Y-%m-%d %H:%M:%S")
            .ok()
            .or_else(|| {
                NaiveDate::parse_from_str(datetime, "%Y-%m-%d")
                    .ok()
                    .map(|d| d.and_time(NaiveTime::MIN))
            })?;
        Some(Self {
            now: localize(ndt, Local::now().offset()),
        })
    }

    /// 从字符串中获取时间，兼容两种格式：YYYY-MM-DD HH:MM:SS 和 YYYY-MM-DD。
    /// 解析失败时返回 1970-01-01，需要校验输入时请使用 [`Calendar::parse_datetime`]
    pub fn from_datetime_str(datetime: &str) -> Self {
        Self::parse_datetime(datetime).unwrap_or_else(|| Self::from_timestamp(0))
    }

    pub fn format_datetime(&self) -> String {
        self.now.format("%Y-%m-%d %H:%M:%S").to_string()
    }

    pub fn format_date(&self) -> String {
        self.now.format("%Y-%m-%d").to_string()
    }

    pub fn format_time(&self) -> String {
        self.now.format("%H:%M:%S").to_string()
    }

    pub fn timestamp(&self) -> i64 {
        self.now.timestamp()
    }
}

#[test]
fn test_now() {
    let now = Calendar::now();
    let local = Local::now();
    assert_eq!(now.year(), local.year());
    assert_eq!(now.month(), local.month());
    assert_eq!(now.day(), local.day());
    assert_eq!(now.hour(), local.hour());
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DateRange {
    Custom(String, String),
    CurrentWeek,
    CurrentMonth,
    CurrentYear,
    PreviousWeek,
    PreviousMonth,
    PreviousYear,
    Last7Days,
    Last14Days,
    Last30Days,
}

impl From<&str> for DateRange {
    fn from(value: &str) -> Self {
        match value {
            "1" => DateRange::CurrentWeek,
            "2" => DateRange::CurrentMonth,
            "3" => DateRange::CurrentYear,
            "4" => DateRange::PreviousWeek,
            "5" => DateRange::PreviousMonth,
            "6" => DateRange::PreviousYear,
            "7" => DateRange::Last7Days,
            "8" => DateRange::Last14Days,
            "9" => DateRange::Last30Days,
            _ => DateRange::Custom(String::new(), String::new()),
        }
    }
}

impl DateRange {
    /// 以当前时间为基准计算日期区间
    pub fn get_range(&self) -> (String, String) {
        self.get_range_at(&Calendar::now())
    }

    /// 以指定时间为基准计算日期区间，返回 (开始, 结束)，格式 YYYY-MM-DD HH:MM:SS
    pub fn get_range_at(&self, now: &Calendar) -> (String, String) {
        let (beg, end) = match self {
            DateRange::CurrentWeek => (now.week_beg(), now.week_end()),
            DateRange::CurrentMonth => (now.month_beg(), now.month_end()),
            DateRange::CurrentYear => (now.year_beg(), now.year_end()),
            DateRange::PreviousWeek => (now.days_beg(-7).week_beg(), now.days_end(-7).week_end()),
            DateRange::PreviousMonth => (now.months_beg(-1), now.months_end(-1)),
            DateRange::PreviousYear => (now.years_beg(-1), now.years_end(-1)),
            // 近 N 天包含今天，共 N 天
            DateRange::Last7Days => (now.days_beg(-6), now.days_end(0)),
            DateRange::Last14Days => (now.days_beg(-13), now.days_end(0)),
            DateRange::Last30Days => (now.days_beg(-29), now.days_end(0)),
            DateRange::Custom(start, end) => return (start.to_string(), end.to_string()),
        };
        (beg.format_datetime(), end.format_datetime())
    }
}
