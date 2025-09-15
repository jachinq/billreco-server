// 统计相关接口
#![allow(dead_code, unused_variables)]

use actix_web::{HttpResponse, Responder, web};
use chrono::{Datelike, Utc};
use serde::Serialize;
use std::collections::HashMap;

use crate::{
    JsonResult,
    controller_category::build_category_tree,
    model::{Bill, Category},
};
use lib_sql::{sources::Dao, traits::CommInterface};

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
    pub expense_change: f64,
    pub income_change: f64,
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

    println!("Filtered bills: {} -> {}; form {:?} to {:?}", bills.len(), filtered.len(), start_date, end_date);
    filtered
}

// 辅助函数：计算分类统计
fn calculate_category_stats(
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

// 5.1 获取统计数据
pub async fn handle_get_statistics(query: web::Query<HashMap<String, String>>) -> impl Responder {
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

    let categories = dao.list_all::<Category>().unwrap_or_default();

    // 按日期过滤
    let filtered_bills = filter_bills_by_date(
        &bills,
        query.get("startDate").map(|s| s.as_str()),
        query.get("endDate").map(|s| s.as_str()),
    );

    let total_expense: f64 = filtered_bills
        .iter()
        .filter(|b| b.bill_type == "expense")
        .map(|b| b.amount)
        .sum();

    let total_income: f64 = filtered_bills
        .iter()
        .filter(|b| b.bill_type == "income")
        .map(|b| b.amount)
        .sum();

    let balance = total_income - total_expense;

    // 计算分类统计
    let expense_category_stats = calculate_category_stats(&filtered_bills, &categories, "expense");
    let income_category_stats = calculate_category_stats(&filtered_bills, &categories, "income");
    let mut category_stats = expense_category_stats;
    category_stats.extend(income_category_stats);

    // 月度统计（简化实现）
    let monthly_stats = Vec::new();

    // 最近趋势（简化实现）
    let recent_trend = Vec::new();

    let response = StatisticsResponse {
        total_expense,
        total_income,
        balance,
        category_stats,
        monthly_stats,
        recent_trend,
    };

    HttpResponse::Ok().json(JsonResult::success(response))
}

// 5.2 获取月度统计
pub async fn handle_monthly_statistics(
    query: web::Query<HashMap<String, String>>,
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
    let year_bills: Vec<Bill> = bills
        .into_iter()
        .filter(|b| b.date.starts_with(&year.to_string()))
        .collect();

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

    HttpResponse::Ok().json(JsonResult::success(monthly_data))
}

// 5.3 获取趋势数据
pub async fn handle_trend_statistics(query: web::Query<HashMap<String, String>>) -> impl Responder {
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

    // 获取当前日期
    let now = Utc::now();
    let mut trend_data = Vec::new();

    // 生成过去N天的趋势数据
    for i in (0..days).rev() {
        let target_date = now - chrono::Duration::days(i as i64);
        let date_str = target_date.format("%Y-%m-%d").to_string();

        // 筛选当天的账单
        let day_bills: Vec<&Bill> = bills.iter().filter(|b| b.date == date_str).collect();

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

    let bills = match dao.list_all::<Bill>() {
        Ok(bills) => bills,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    let categories = dao.list_all::<Category>().unwrap_or_default();

    // 按日期过滤
    let filtered_bills = filter_bills_by_date(
        &bills,
        query.get("startDate").map(|s| s.as_str()),
        query.get("endDate").map(|s| s.as_str()),
    );

    let category_stats = calculate_category_stats(&filtered_bills, &categories, category_type);
    HttpResponse::Ok().json(JsonResult::success(category_stats))
}

// 5.5 获取本月统计
pub async fn handle_current_month_statistics() -> impl Responder {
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

    let current_month_bills: Vec<&Bill> = bills
        .iter()
        .filter(|b| b.date.starts_with(&current_month))
        .collect();

    let expense: f64 = current_month_bills
        .iter()
        .filter(|b| b.bill_type == "expense")
        .map(|b| b.amount)
        .sum();

    let income: f64 = current_month_bills
        .iter()
        .filter(|b| b.bill_type == "income")
        .map(|b| b.amount)
        .sum();

    let response = CurrentMonthResponse {
        expense,
        income,
        balance: income - expense,
        expense_change: 0.0, // 简化实现
        income_change: 0.0,  // 简化实现
    };

    HttpResponse::Ok().json(JsonResult::success(response))
}

// 5.6 获取年度统计
pub async fn handle_yearly_statistics(
    query: web::Query<HashMap<String, String>>,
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
    let top_categories = calculate_category_stats(&year_bills, &categories, "expense");

    let response = YearlyResponse {
        total_expense,
        total_income,
        balance: total_income - total_expense,
        monthly_data,
        top_categories,
    };

    HttpResponse::Ok().json(JsonResult::success(response))
}
