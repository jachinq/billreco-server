// 统计相关接口
#![allow(dead_code, unused_variables)]

use actix_web::{HttpResponse, Responder, web};
use chrono::{Datelike, NaiveDate, Utc};
use serde::Serialize;
use std::{collections::HashMap, fmt::Debug};

use crate::{
    JsonResult,
    controller_category::build_category_tree,
    model::{Bill, Category, User},
};
use lib_sql::{
    sources::Dao,
    traits::CommInterface,
    utils::{Operator, Search},
};

// 统计响应结构体
#[derive(Debug, Serialize)]
pub struct StatisticsResponse {
    pub total_expense: f64,
    pub total_income: f64,
    pub balance: f64,
    pub category_stats: Vec<CategoryStat>,
    pub monthly_stats: Vec<MonthlyStat>,
    pub recent_trend: Vec<DailyStat>,
}

// 分类统计
#[derive(Debug, Serialize)]
pub struct CategoryStat {
    pub category_id: i32,
    pub category_name: String,
    pub amount: f64,
    pub percentage: String,
    pub color: String,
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

// 辅助函数：根据日期过滤账单
fn filter_bills_by_date(
    bills: &[Bill],
    start_date: Option<&str>,
    end_date: Option<&str>,
) -> Vec<Bill> {
    let mut filtered = bills.to_vec();

    if let Some(start) = start_date {
        filtered.retain(|b| b.date.as_str() >= start);
    }

    if let Some(end) = end_date {
        filtered.retain(|b| b.date.as_str() <= end);
    }

    println!(
        "Filtered bills: {} -> {}; form {:?} to {:?}",
        bills.len(),
        filtered.len(),
        start_date,
        end_date
    );
    filtered
}

// 辅助函数：计算一级分类统计
fn calculate_first_category_stats(
    bills: &[Bill],
    categories: &[Category],
    bill_type: &str,
) -> Vec<CategoryStat> {
    let filtered_bills: Vec<&Bill> = bills
        .iter()
        .filter(|b| b.bill_type == bill_type && b.category_id.is_some())
        .collect();

    let total_amount: f64 = filtered_bills.iter().map(|b| b.amount).sum();

    if total_amount == 0.0 {
        return Vec::new();
    }

    // 将二级分类的数据，统计到一级分类上
    let categories_tree = build_category_tree(categories.to_vec());
    let categories_map = categories
        .iter()
        .map(|c| (c.id, c))
        .collect::<HashMap<_, _>>();

    let mut category_amounts: HashMap<i32, f64> = HashMap::new();
    for bill in filtered_bills {
        if let Some(category_id) = bill.category_id {
            if let Some(category) = categories_map.get(&category_id) {
                if category.parent_id.is_some() {
                    let parent_id = category.parent_id.unwrap();
                    *category_amounts.entry(parent_id).or_insert(0.0) += bill.amount;
                } else {
                    *category_amounts.entry(category_id).or_insert(0.0) += bill.amount;
                }
            }
        }
    }

    // 组装最后返回的数据
    let mut stats: Vec<CategoryStat> = category_amounts
        .into_iter()
        .filter_map(|(category_id, amount)| {
            categories_tree
                .iter()
                .find(|c| c.id == category_id)
                .map(|category| CategoryStat {
                    category_id,
                    category_name: category.name.clone(),
                    amount,
                    percentage: format!("{:.2}%", (amount / total_amount) * 100.0),
                    color: category.color.clone(),
                })
        })
        .collect();

    stats.sort_by(|a, b| b.amount.partial_cmp(&a.amount).unwrap());
    stats
}

// 辅助函数：计算二级分类统计
fn calculate_second_category_stats(
    bills: &[Bill],
    categories: &[Category],
    bill_type: &str,
) -> Vec<CategoryStat> {
    let filtered_bills: Vec<&Bill> = bills
        .iter()
        .filter(|b| b.bill_type == bill_type && b.category_id.is_some())
        .collect();

    let total_amount: f64 = filtered_bills.iter().map(|b| b.amount).sum();

    if total_amount == 0.0 {
        return Vec::new();
    }

    // 只统计二级分类的数据
    let categories_map = categories
        .iter()
        .map(|c| (c.id, c))
        .collect::<HashMap<_, _>>();

    let mut category_amounts: HashMap<i32, f64> = HashMap::new();
    for bill in filtered_bills {
        if let Some(category_id) = bill.category_id {
            if let Some(category) = categories_map.get(&category_id) {
                *category_amounts.entry(category_id).or_insert(0.0) += bill.amount;
            }
        }
    }

    // 组装最后返回的数据
    let mut stats: Vec<CategoryStat> = category_amounts
        .into_iter()
        .filter_map(|(category_id, amount)| {
            categories
                .iter()
                .find(|c| c.id == category_id && c.parent_id.unwrap_or(0) != 0)
                .map(|category| CategoryStat {
                    category_id,
                    category_name: category.name.clone(),
                    amount,
                    percentage: format!("{:.2}%", (amount / total_amount) * 100.0),
                    color: category.color.clone(),
                })
        })
        .collect();

    stats.sort_by(|a, b| b.amount.partial_cmp(&a.amount).unwrap());
    stats
}

// 5.2 获取月度统计
pub async fn handle_monthly_statistics(
    query: web::Query<HashMap<String, String>>,
    user: User,
) -> impl Responder {
    let year = query
        .get("year")
        .and_then(|y| y.parse::<i32>().ok())
        .unwrap_or_else(|| Utc::now().year());

    let dao = match Dao::new() {
        Ok(dao) => dao,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    let bills = match dao.list_all::<Bill>() {
        Ok(bills) => bills,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    // 按年过滤
    let year_bills: Vec<_> = bills
        .into_iter()
        .filter(|b| b.date.starts_with(&year.to_string()) && b.user_id == user.id)
        .collect();

    let mut monthly_data = Vec::new();
    for month in 1..=12 {
        let month_str = format!("{}-{:02}", year, month);
        let month_bills: Vec<_> = year_bills
            .iter()
            .filter(|b| b.date.starts_with(&month_str))
            .collect();

        let expense: f64 = month_bills
            .iter()
            .filter(|b| b.bill_type == "expense")
            .map(|b| b.amount)
            .sum();

        let income: f64 = month_bills
            .iter()
            .filter(|b| b.bill_type == "income")
            .map(|b| b.amount)
            .sum();

        monthly_data.push(MonthlyStat {
            month: month_str,
            expense,
            income,
            balance: income - expense,
        });
    }

    HttpResponse::Ok().json(JsonResult::success(monthly_data))
}

// 5.3 获取趋势数据
pub async fn handle_trend_statistics(
    query: web::Query<HashMap<String, String>>,
    user: User,
) -> impl Responder {
    let end_date = query.get("endDate");
    let days = query
        .get("days")
        .and_then(|d| d.parse::<i32>().ok())
        .unwrap_or(7);

    let dao = match Dao::new() {
        Ok(dao) => dao,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    let bills = match dao.list_all::<Bill>() {
        Ok(bills) => bills,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };
    let bills: Vec<_> = bills.iter().filter(|b| b.user_id == user.id).collect();

    // 获取当前日期
    let now = Utc::now();
    let now = if let Some(end_date) = end_date {
        match NaiveDate::parse_from_str(end_date, "%Y-%m-%d") {
            Ok(date) => date,
            Err(e) => {
                return HttpResponse::BadRequest().json(JsonResult::<()>::error(&format!(
                    "Invalid date format, {:?}",
                    e
                )));
            }
        }
    } else {
        NaiveDate::parse_from_str(&now.format("%Y-%m-%d").to_string(), "%Y-%m-%d").unwrap()
    };

    // 生成过去N天的趋势数据
    let mut trend_data = Vec::new();
    for i in (0..days).rev() {
        let target_date = now - chrono::Duration::days(i as i64);
        let date_str = target_date.format("%Y-%m-%d").to_string();

        // 筛选当天的账单
        let day_bills: Vec<_> = bills.iter().filter(|b| b.date == date_str).collect();

        let expense: f64 = day_bills
            .iter()
            .filter(|b| b.bill_type == "expense")
            .map(|b| b.amount)
            .sum();

        let income: f64 = day_bills
            .iter()
            .filter(|b| b.bill_type == "income")
            .map(|b| b.amount)
            .sum();

        trend_data.push(DailyStat {
            date: date_str,
            expense,
            income,
        });
    }

    HttpResponse::Ok().json(JsonResult::success(trend_data))
}

// 5.4 获取分类统计
pub async fn handle_category_statistics(
    query: web::Query<HashMap<String, String>>,
    user: User,
) -> impl Responder {
    let category_type = match query.get("type") {
        Some(t) => t,
        None => {
            return HttpResponse::BadRequest()
                .json(JsonResult::<()>::error("Missing type parameter"));
        }
    };

    let dao = match Dao::new() {
        Ok(dao) => dao,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };
    // 获取全部分类
    let categories = dao.list_all::<Category>().unwrap_or_default();

    // 按日期过滤
    let mut search = Search::default();
    search.matcher.and("user_id", Operator::Eq, user.id);
    if let Some(start_date) = query.get("startDate").map(|s| s) {
        search.matcher.and("date", Operator::Ge, start_date);
    }
    if let Some(end_date) = query.get("endDate").map(|s| s) {
        search.matcher.and("date", Operator::Le, end_date);
    }
    let bills = match dao.list::<Bill>(&mut search) {
        // let bills = match dao.list_all::<Bill>() {
        Ok(bills) => bills,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    // 按日期过滤
    // let bills = filter_bills_by_date(
    //     &bills,
    //     query.get("startDate").map(|s| s.as_str()),
    //     query.get("endDate").map(|s| s.as_str()),
    // );

    let category_stats = if let Some(_first) = query.get("first") {
        calculate_first_category_stats(&bills, &categories, category_type)
    } else {
        calculate_second_category_stats(&bills, &categories, category_type)
    };
    HttpResponse::Ok().json(JsonResult::success(category_stats))
}

// 5.5 获取概览
pub async fn handle_overview_statistics(
    query: web::Query<HashMap<String, String>>,
    user: User
) -> impl Responder {
    let now = Utc::now();
    let current_month = format!("{}-{:02}", now.year(), now.month());

    let dao = match Dao::new() {
        Ok(dao) => dao,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    let bills = match dao.list_all::<Bill>() {
        Ok(bills) => bills,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };
    let bills = bills.into_iter().filter(|b| b.user_id == user.id).collect::<Vec<_>>();

    let start_date = query.get("startDate").map(|s| s.as_str());
    let end_date = query.get("endDate").map(|s| s.as_str());
    let bills = filter_bills_by_date(&bills, start_date, end_date);

    let expense: f64 = bills
        .iter()
        .filter(|b| b.bill_type == "expense")
        .map(|b| b.amount)
        .sum();

    let income: f64 = bills
        .iter()
        .filter(|b| b.bill_type == "income")
        .map(|b| b.amount)
        .sum();

    let response = CurrentMonthResponse {
        expense,
        income,
        balance: income - expense,
        bill_count: bills.len(),
    };

    HttpResponse::Ok().json(JsonResult::success(response))
}

// 5.6 获取年度统计
pub async fn handle_yearly_statistics(
    query: web::Query<HashMap<String, String>>,
    user: User
) -> impl Responder {
    let year = query
        .get("year")
        .and_then(|y| y.parse::<i32>().ok())
        .unwrap_or_else(|| Utc::now().year());

    let dao = match Dao::new() {
        Ok(dao) => dao,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    let bills = match dao.list_all::<Bill>() {
        Ok(bills) => bills,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };
    let bills = bills.into_iter().filter(|b| b.user_id == user.id).collect::<Vec<_>>();

    let categories = dao.list_all::<Category>().unwrap_or_default();

    // 按年过滤
    let year_bills: Vec<Bill> = bills
        .into_iter()
        .filter(|b| b.date.starts_with(&year.to_string()))
        .collect();

    let total_expense: f64 = year_bills
        .iter()
        .filter(|b| b.bill_type == "expense")
        .map(|b| b.amount)
        .sum();

    let total_income: f64 = year_bills
        .iter()
        .filter(|b| b.bill_type == "income")
        .map(|b| b.amount)
        .sum();

    // 月度数据
    let mut monthly_data = Vec::new();
    for month in 1..=12 {
        let month_str = format!("{}-{:02}", year, month);
        let month_bills: Vec<&Bill> = year_bills
            .iter()
            .filter(|b| b.date.starts_with(&month_str))
            .collect();

        let expense: f64 = month_bills
            .iter()
            .filter(|b| b.bill_type == "expense")
            .map(|b| b.amount)
            .sum();

        let income: f64 = month_bills
            .iter()
            .filter(|b| b.bill_type == "income")
            .map(|b| b.amount)
            .sum();

        monthly_data.push(MonthlyStat {
            month: month_str,
            expense,
            income,
            balance: income - expense,
        });
    }

    // 分类统计
    let top_categories = calculate_first_category_stats(&year_bills, &categories, "expense");

    let response = YearlyResponse {
        total_expense,
        total_income,
        balance: total_income - total_expense,
        monthly_data,
        top_categories,
    };

    HttpResponse::Ok().json(JsonResult::success(response))
}
