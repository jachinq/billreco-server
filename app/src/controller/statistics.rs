// 统计相关接口

use actix_web::{HttpResponse, Responder, web};
use lib_date::Calendar;
use serde::Serialize;
use std::{cmp::Ordering, collections::HashMap, fmt::Debug};

use crate::{
    JsonResult,
    controller::{
        bad_request,
        bill::{BillResponse, build_bill_response, end_of_day},
        category::build_category_tree,
        internal_error,
    },
    model::{Account, AccountRecord, Bill, Category, User},
    utils::{
        auth_db::UserDao,
        money::{cents_to_yuan, legacy_yuan_to_cents},
    },
};
use lib_sql::{
    traits::Error,
    utils::{Operator, Search},
};

// 分类统计
#[derive(Debug, Serialize)]
pub struct CategoryStat {
    pub parent_category_id: i32,
    pub category_id: i32,
    pub category_name: String,
    pub amount: f64,
    pub percentage: String,
    pub color: String,
    pub bills: Vec<BillResponse>,
}

// 月度统计
#[derive(Debug, Serialize)]
pub struct MonthlyStat {
    pub month: String,
    pub expense: f64,
    pub income: f64,
    pub balance: f64,
}

// 日统计
#[derive(Debug, Serialize)]
pub struct DailyStat {
    pub date: String,
    pub expense: f64,
    pub income: f64,
}

// 当前月统计响应
#[derive(Debug, Serialize)]
pub struct CurrentMonthResponse {
    pub expense: f64,
    pub income: f64,
    pub balance: f64,
    pub bill_count: usize,
}

// 年度统计响应
#[derive(Debug, Serialize)]
pub struct YearlyResponse {
    pub total_expense: f64,
    pub total_income: f64,
    pub balance: f64,
    pub monthly_data: Vec<MonthlyStat>,
    pub top_categories: Vec<CategoryStat>,
}

// 月度统计
#[derive(Debug, Serialize)]
pub struct MonthlyAssetStat {
    pub month: String,
    pub balance: f64,
    pub accounts: Vec<AccountRecord>,
}

/// 某一年需要展示的月份数：往年 12 个月，今年到当前月，未来年份为 0
pub(crate) fn months_in_year(year: i32, now: &Calendar) -> u32 {
    match year.cmp(&now.year()) {
        Ordering::Less => 12,
        Ordering::Equal => now.month(),
        Ordering::Greater => 0,
    }
}

/// 趋势统计的时间窗口：以 `end` 所在日为最后一天，共 `days` 天。
/// 返回 (开始时间, 结束时间, 每天的日期 YYYY-MM-DD)
pub(crate) fn trend_window(end: &Calendar, days: i32) -> (String, String, Vec<String>) {
    let days = days.max(1);
    let dates = (0..days)
        .rev()
        .map(|i| end.days_beg(-i).format_date())
        .collect();
    (
        end.days_beg(-(days - 1)).format_datetime(),
        end.days_end(0).format_datetime(),
        dates,
    )
}

/// 按类型汇总金额（分）
fn sum_by_type<'a>(bills: impl Iterator<Item = &'a Bill> + Clone, bill_type: &str) -> i64 {
    bills.filter(|b| b.bill_type == bill_type).map(|b| b.amount_cents).sum()
}

fn open_dao(user: &User) -> Result<UserDao, HttpResponse> {
    UserDao::new(user.id).map_err(|e| internal_error("Database error", e))
}

/// 查询当前用户在 [start, end] 之间的账单（均为闭区间，可为空）
fn bills_between(dao: &UserDao, start: Option<&str>, end: Option<&str>) -> Result<Vec<Bill>, Error> {
    let mut search = Search::default();
    if let Some(start) = start {
        search.matcher.and("date", Operator::Ge, start.trim());
    }
    if let Some(end) = end {
        search.matcher.and("date", Operator::Le, end_of_day(end));
    }
    dao.search::<Bill>(&mut search)
}

/// 某一年的账单
fn bills_of_year(dao: &UserDao, year: i32) -> Result<Vec<Bill>, Error> {
    bills_between(
        dao,
        Some(&format!("{:04}-01-01 00:00:00", year)),
        Some(&format!("{:04}-12-31 23:59:59", year)),
    )
}

fn monthly_stats(year: i32, months: u32, bills: &[Bill]) -> Vec<MonthlyStat> {
    (1..=months)
        .map(|month| {
            let month_str = format!("{}-{:02}", year, month);
            let month_bills = bills.iter().filter(|b| b.date.starts_with(&month_str));
            let expense = sum_by_type(month_bills.clone(), "expense");
            let income = sum_by_type(month_bills, "income");
            MonthlyStat {
                month: month_str,
                expense: cents_to_yuan(expense),
                income: cents_to_yuan(income),
                balance: cents_to_yuan(income - expense),
            }
        })
        .collect()
}

fn build_stat(
    category: (i32, Option<i32>, &str, &str),
    mut bills: Vec<Bill>,
    total_amount: i64,
    accounts: &[Account],
    categories: &[Category],
) -> CategoryStat {
    let (category_id, parent_id, name, color) = category;
    let amount: i64 = bills.iter().map(|b| b.amount_cents).sum();
    bills.sort_by(|a, b| b.amount_cents.cmp(&a.amount_cents));
    CategoryStat {
        parent_category_id: parent_id.unwrap_or(0),
        category_id,
        category_name: name.to_string(),
        amount: cents_to_yuan(amount),
        percentage: format!("{:.0}%", (amount as f64 / total_amount as f64) * 100.0),
        color: color.to_string(),
        bills: bills
            .into_iter()
            .map(|b| build_bill_response(b, accounts, categories))
            .collect(),
    }
}

/// 按分类聚合账单。`first` 为 true 时把二级分类汇总到一级分类上，否则只统计二级分类。
/// 占比的分母只包含仍存在分类的账单
fn calculate_category_stats(
    bills: &[Bill],
    categories: &[Category],
    accounts: &[Account],
    bill_type: &str,
    first: bool,
) -> Vec<CategoryStat> {
    let categories_map: HashMap<i32, &Category> = categories.iter().map(|c| (c.id, c)).collect();

    let mut grouped: HashMap<i32, Vec<Bill>> = HashMap::new();
    for bill in bills.iter().filter(|b| b.bill_type == bill_type) {
        let Some(category) = bill.category_id.and_then(|id| categories_map.get(&id)) else {
            continue;
        };
        let key = if first {
            category.parent_id.unwrap_or(category.id)
        } else if category.parent_id.is_some() {
            category.id
        } else {
            continue;
        };
        grouped.entry(key).or_default().push(bill.clone());
    }

    let roots = if first {
        build_category_tree(categories.to_vec())
    } else {
        vec![]
    };
    let grouped: Vec<_> = grouped
        .into_iter()
        .filter_map(|(id, bills)| {
            let info = if first {
                roots
                    .iter()
                    .find(|c| c.id == id)
                    .map(|c| (c.id, c.parent_id, c.name.clone(), c.color.clone()))
            } else {
                categories_map
                    .get(&id)
                    .map(|c| (c.id, c.parent_id, c.name.clone(), c.color.clone()))
            };
            info.map(|info| (info, bills))
        })
        .collect();

    let total_amount: i64 = grouped
        .iter()
        .flat_map(|(_, bills)| bills.iter().map(|b| b.amount_cents))
        .sum();
    if total_amount == 0 {
        return Vec::new();
    }

    let mut stats: Vec<CategoryStat> = grouped
        .into_iter()
        .map(|((id, parent_id, name, color), bills)| {
            build_stat(
                (id, parent_id, &name, &color),
                bills,
                total_amount,
                accounts,
                categories,
            )
        })
        .collect();
    stats.sort_by(|a, b| b.amount.partial_cmp(&a.amount).unwrap_or(Ordering::Equal));
    stats
}

fn parse_year(query: &HashMap<String, String>) -> i32 {
    query
        .get("year")
        .and_then(|y| y.parse::<i32>().ok())
        .filter(|y| (1970..=9999).contains(y))
        .unwrap_or_else(|| Calendar::now().year())
}

// 5.2 获取月度统计
pub async fn handle_monthly_statistics(
    query: web::Query<HashMap<String, String>>,
    user: User,
) -> impl Responder {
    let year = parse_year(&query);
    let dao = match open_dao(&user) {
        Ok(dao) => dao,
        Err(resp) => return resp,
    };
    let bills = match bills_of_year(&dao, year) {
        Ok(bills) => bills,
        Err(e) => return internal_error("Database error", e),
    };
    let months = months_in_year(year, &Calendar::now());
    HttpResponse::Ok().json(JsonResult::success(monthly_stats(year, months, &bills)))
}

// 5.3 获取趋势数据
pub async fn handle_trend_statistics(
    query: web::Query<HashMap<String, String>>,
    user: User,
) -> impl Responder {
    let days = query
        .get("days")
        .and_then(|d| d.parse::<i32>().ok())
        .unwrap_or(7)
        .clamp(1, 366);
    let end = match query.get("endDate") {
        Some(v) => match Calendar::parse_datetime(v) {
            Some(end) => end,
            None => return bad_request("Invalid endDate"),
        },
        None => Calendar::now(),
    };
    let (start, end, dates) = trend_window(&end, days);

    let dao = match open_dao(&user) {
        Ok(dao) => dao,
        Err(resp) => return resp,
    };
    let bills = match bills_between(&dao, Some(&start), Some(&end)) {
        Ok(bills) => bills,
        Err(e) => return internal_error("Database error", e),
    };

    let trend_data: Vec<DailyStat> = dates
        .into_iter()
        .map(|date| {
            let day_bills = bills.iter().filter(|b| b.date.starts_with(&date));
            DailyStat {
                expense: cents_to_yuan(sum_by_type(day_bills.clone(), "expense")),
                income: cents_to_yuan(sum_by_type(day_bills, "income")),
                date,
            }
        })
        .collect();
    HttpResponse::Ok().json(JsonResult::success(trend_data))
}

// 5.4 获取分类统计
pub async fn handle_category_statistics(
    query: web::Query<HashMap<String, String>>,
    user: User,
) -> impl Responder {
    let category_type = match query.get("type") {
        Some(t) => t,
        None => return bad_request("Missing type parameter"),
    };
    let dao = match open_dao(&user) {
        Ok(dao) => dao,
        Err(resp) => return resp,
    };
    let bills = match bills_between(
        &dao,
        query.get("startDate").map(String::as_str),
        query.get("endDate").map(String::as_str),
    ) {
        Ok(bills) => bills,
        Err(e) => return internal_error("Database error", e),
    };
    let categories = dao.all::<Category>().unwrap_or_default();
    let accounts = dao.all::<Account>().unwrap_or_default();

    let stats = calculate_category_stats(
        &bills,
        &categories,
        &accounts,
        category_type,
        query.contains_key("first"),
    );
    HttpResponse::Ok().json(JsonResult::success(stats))
}

// 5.5 获取概览
pub async fn handle_overview_statistics(
    query: web::Query<HashMap<String, String>>,
    user: User,
) -> impl Responder {
    let dao = match open_dao(&user) {
        Ok(dao) => dao,
        Err(resp) => return resp,
    };
    let bills = match bills_between(
        &dao,
        query.get("startDate").map(String::as_str),
        query.get("endDate").map(String::as_str),
    ) {
        Ok(bills) => bills,
        Err(e) => return internal_error("Database error", e),
    };

    let expense = sum_by_type(bills.iter(), "expense");
    let income = sum_by_type(bills.iter(), "income");
    HttpResponse::Ok().json(JsonResult::success(CurrentMonthResponse {
        expense: cents_to_yuan(expense),
        income: cents_to_yuan(income),
        balance: cents_to_yuan(income - expense),
        bill_count: bills.len(),
    }))
}

// 5.6 获取年度统计
pub async fn handle_yearly_statistics(
    query: web::Query<HashMap<String, String>>,
    user: User,
) -> impl Responder {
    let year = parse_year(&query);
    let dao = match open_dao(&user) {
        Ok(dao) => dao,
        Err(resp) => return resp,
    };
    let bills = match bills_of_year(&dao, year) {
        Ok(bills) => bills,
        Err(e) => return internal_error("Database error", e),
    };
    let categories = dao.all::<Category>().unwrap_or_default();
    let accounts = dao.all::<Account>().unwrap_or_default();

    let total_expense = sum_by_type(bills.iter(), "expense");
    let total_income = sum_by_type(bills.iter(), "income");
    HttpResponse::Ok().json(JsonResult::success(YearlyResponse {
        total_expense: cents_to_yuan(total_expense),
        total_income: cents_to_yuan(total_income),
        balance: cents_to_yuan(total_income - total_expense),
        monthly_data: monthly_stats(year, 12, &bills),
        top_categories: calculate_category_stats(&bills, &categories, &accounts, "expense", true),
    }))
}

// 5.7 获取月度资产统计
pub async fn handle_monthly_asset_statistics(user: User) -> impl Responder {
    let dao = match open_dao(&user) {
        Ok(dao) => dao,
        Err(resp) => return resp,
    };
    let records = match dao.all::<AccountRecord>() {
        Ok(records) => records,
        Err(e) => return internal_error("Database error", e),
    };

    let now = Calendar::now();
    let result: Vec<MonthlyAssetStat> = recent_month_keys(now.year(), now.month() as i32)
        .into_iter()
        .map(|month_key| {
            let accounts: Vec<AccountRecord> = records
                .iter()
                .filter(|a| a.date.starts_with(&month_key))
                .cloned()
                .collect();
            MonthlyAssetStat {
                balance: cents_to_yuan(accounts.iter().map(|a| legacy_yuan_to_cents(a.balance)).sum()),
                month: month_key,
                accounts,
            }
        })
        .collect();
    HttpResponse::Ok().json(JsonResult::success(result))
}

/// 获取最近N个月的月份字符串
fn recent_month_keys(year: i32, month: i32) -> Vec<String> {
    let mut months = Vec::with_capacity(12);
    for i in (1..=12).rev() {
        let total_month = year * 12 + month - 1 - i;
        let y = total_month / 12;
        let m = total_month % 12 + 1;
        months.push(format!("{:04}-{:02}", y, m));
    }
    months
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> Calendar {
        Calendar::parse_datetime(s).unwrap()
    }

    #[test]
    fn recent_month_keys_excludes_current_month() {
        let months = recent_month_keys(2026, 2);
        assert_eq!(months.len(), 12);
        assert_eq!(
            months,
            vec![
                "2025-02", "2025-03", "2025-04", "2025-05", "2025-06", "2025-07",
                "2025-08", "2025-09", "2025-10", "2025-11", "2025-12", "2026-01",
            ]
        );
    }

    #[test]
    fn past_years_show_all_twelve_months() {
        assert_eq!(months_in_year(2025, &at("2026-02-10 08:00:00")), 12);
    }

    #[test]
    fn current_year_shows_months_up_to_now() {
        assert_eq!(months_in_year(2026, &at("2026-02-10 08:00:00")), 2);
    }

    #[test]
    fn future_years_show_no_months() {
        assert_eq!(months_in_year(2027, &at("2026-02-10 08:00:00")), 0);
    }

    #[test]
    fn trend_window_ends_on_the_given_day_and_includes_it_fully() {
        let (start, end, dates) = trend_window(&at("2026-03-02 10:00:00"), 3);
        assert_eq!(start, "2026-02-28 00:00:00");
        assert_eq!(end, "2026-03-02 23:59:59");
        assert_eq!(dates, vec!["2026-02-28", "2026-03-01", "2026-03-02"]);
    }

    #[test]
    fn trend_window_for_a_past_end_date_is_not_anchored_to_today() {
        let (start, end, dates) = trend_window(&at("2024-01-01"), 1);
        assert_eq!(start, "2024-01-01 00:00:00");
        assert_eq!(end, "2024-01-01 23:59:59");
        assert_eq!(dates, vec!["2024-01-01"]);
    }
}
