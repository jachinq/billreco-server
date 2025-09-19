use chrono::{Utc, NaiveDateTime, DateTime};

pub fn datetime_format(time_millis: i32) -> String {
    chrono::DateTime::from_timestamp(time_millis as i64, 0)
        .unwrap_or_else(|| Utc::now())
        .format("%Y-%m-%d %H:%M:%S")
        .to_string()
}

pub fn date_to_mills(date: &str) -> Result<i64, Box<dyn std::error::Error>> {
    let naive_dt = NaiveDateTime::parse_from_str(date, "%Y-%m-%d %H:%M:%S")?;
    let utc_dt = DateTime::<Utc>::from_naive_utc_and_offset(naive_dt, Utc);
    Ok(utc_dt.timestamp())
}

// 保持原有的函数名和签名以兼容现有代码
pub fn date_to_mills_unsafe(date: &str) -> i32 {
    chrono::DateTime::parse_from_str(date, "%Y-%m-%d %H:%M:%S")
        .unwrap()
        .timestamp() as i32
}

// 新的安全版本，返回毫秒时间戳
pub fn date_to_millis(date: &str) -> i32 {
    let naive_dt = match NaiveDateTime::parse_from_str(date, "%Y-%m-%d %H:%M:%S") {
        Ok(dt) => dt,
        Err(_) => return 0,
    };
    let utc_dt = DateTime::<Utc>::from_naive_utc_and_offset(naive_dt, Utc);
    utc_dt.timestamp_millis() as i32
}

pub fn date_start(time_millis: i32) -> i32 {
    let date = datetime_format(time_millis);
    let date = date.split(" ").collect::<Vec<_>>()[0];
    let date = format!("{} 00:00:00", date);
    chrono::DateTime::parse_from_str(date.as_str(), "%Y-%m-%d %H:%M:%S")
        .unwrap()
        .timestamp() as i32
}

pub fn date_end(time_millis: i32) -> i32 {
    let date = datetime_format(time_millis);
    let date = date.split(" ").collect::<Vec<_>>()[0];
    let date = format!("{} 23:59:59", date);
    chrono::DateTime::parse_from_str(date.as_str(), "%Y-%m-%d %H:%M:%S")
        .unwrap()
        .timestamp() as i32
}
