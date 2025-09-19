use chrono::{DateTime, Datelike, Duration, FixedOffset, Local, Timelike};

use crate::convert::{date_to_timestamp, datetime_to_timestamp, timestamp_to_date};

pub struct Calendar {
    now: DateTime<FixedOffset>,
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

    pub fn hour (&self) -> u32 {
        self.now.hour()
    }

    pub fn minute (&self) -> u32 {
        self.now.minute()
    }

    pub fn days_ago_beg(&self, days: i32) -> Self {
        let start_date = self.now - Duration::days(days as i64);
        let start_date = timestamp_to_date(start_date.timestamp());
        let date_beg = date_to_timestamp(&start_date);
        Self::from_timestamp(date_beg)
    }

    pub fn days_ago_end(&self, days: i32) -> Self {
        let start_date = self.now - Duration::days(days as i64);
        let start_date = timestamp_to_date(start_date.timestamp());
        let date_end = datetime_to_timestamp(&format!("{} 23:59:59", start_date));
        Self::from_timestamp(date_end)
    }

    pub fn from_timestamp(timestamp: i64) -> Self {
        let native = match DateTime::from_timestamp(timestamp, 0) {
            Some(v) => v,
            None => {
                println!("Invalid timestamp, {}", timestamp);
                return Self::now();
            }
        };
        Self {
            now: native.with_timezone(Local::now().offset()),
        }
    }

    /// 从字符串中获取时间，兼容两种格式：YYYY-MM-DD HH:MM:SS 和 YYYY-MM-DD
    pub fn from_date(date: &str) -> Self {
        if date.contains(" ") {
            Self::from_timestamp(datetime_to_timestamp(date))
        } else {
            Self::from_timestamp(date_to_timestamp(date))
        }
    }
    
    /// 从字符串中获取时间，兼容两种格式：YYYY-MM-DD HH:MM:SS 和 YYYY-MM-DD
    pub fn from_datetime(datetime: &str) -> Self {
        if datetime.contains(" ") {
            Self::from_timestamp(datetime_to_timestamp(datetime))
        } else {
            Self::from_timestamp(date_to_timestamp(datetime))
        }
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
    assert_eq!(now.minute(), local.minute());
}