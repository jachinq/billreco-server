// 账单相关接口
#![allow(dead_code, unused_variables)]

use actix_web::{web, HttpResponse, Responder};
use lib_log::log;
use serde::{Deserialize, Serialize};
use chrono::Utc;

use crate::{JsonResult, model::{Bill, Account, Category}};
use lib_sql::{sources::Dao, traits::CommInterface};

// 创建账单请求结构体
#[derive(Debug, Deserialize)]
pub struct CreateBillRequest {
    pub bill_type: String, // expense, income, transfer
    pub amount: f64,
    pub category_id: Option<i32>,
    pub account_id: i32,
    pub target_account_id: Option<i32>,
    pub description: Option<String>,
    pub date: String, // YYYY-MM-DD
}

// 更新账单请求结构体
#[derive(Debug, Deserialize)]
pub struct UpdateBillRequest {
    pub bill_type: Option<String>,
    pub amount: Option<f64>,
    pub category_id: Option<i32>,
    pub account_id: Option<i32>,
    pub target_account_id: Option<i32>,
    pub description: Option<String>,
    pub date: Option<String>,
}

// 批量删除请求结构体
#[derive(Debug, Deserialize)]
pub struct BatchDeleteRequest {
    pub ids: Vec<i32>,
}

// 账单响应结构体（包含关联数据）
#[derive(Debug, Serialize, Clone)]
pub struct BillResponse {
    pub id: i32,
    pub bill_type: String,
    pub amount: f64,
    pub category_id: Option<i32>,
    pub category: Option<CategoryInfo>,
    pub account_id: i32,
    pub account: Option<AccountInfo>,
    pub target_account_id: Option<i32>,
    pub target_account: Option<AccountInfo>,
    pub description: String,
    pub date: String,
    pub created_at: String,
    pub updated_at: String,
}

// 分类信息
#[derive(Debug, Serialize, Clone)]
pub struct CategoryInfo {
    pub id: i32,
    pub name: String,
    pub category_type: String,
    pub icon: String,
    pub color: String,
}

// 账户信息
#[derive(Debug, Serialize, Clone)]
pub struct AccountInfo {
    pub id: i32,
    pub name: String,
    pub account_type: String,
}

// 分页响应结构体
#[derive(Debug, Serialize)]
pub struct PaginatedBillResponse {
    pub list: Vec<BillResponse>,
    pub total: usize,
    pub page: usize,
    pub page_size: usize,
    pub total_pages: usize,
}

// 搜索统计响应结构体
#[derive(Debug, Serialize)]
pub struct SearchStatsResponse {
    pub bills: Vec<BillResponse>,
    pub stats: SearchStats,
}

// 搜索统计
#[derive(Debug, Serialize)]
pub struct SearchStats {
    pub total: usize,
    pub total_expense: f64,
    pub total_income: f64,
}

impl From<Account> for AccountInfo {
    fn from(account: Account) -> Self {
        AccountInfo {
            id: account.id,
            name: account.name,
            account_type: account.account_type,
        }
    }
}

impl From<Category> for CategoryInfo {
    fn from(category: Category) -> Self {
        CategoryInfo {
            id: category.id,
            name: category.name,
            category_type: category.category_type,
            icon: category.icon,
            color: category.color,
        }
    }
}

// 构建完整的账单响应（包含关联数据）
fn build_bill_response(bill: Bill, accounts: &[Account], categories: &[Category]) -> BillResponse {
    let account = accounts.iter().find(|a| a.id == bill.account_id);
    let category = if let Some(category_id) = bill.category_id {
        categories.iter().find(|c| c.id == category_id)
    } else {
        None
    };
    let target_account = if let Some(target_id) = bill.target_account_id {
        accounts.iter().find(|a| a.id == target_id)
    } else {
        None
    };

    BillResponse {
        id: bill.id,
        bill_type: bill.bill_type,
        amount: bill.amount,
        category_id: bill.category_id,
        category: category.map(|c| CategoryInfo::from(c.clone())),
        account_id: bill.account_id,
        account: account.map(|a| AccountInfo::from(a.clone())),
        target_account_id: bill.target_account_id,
        target_account: target_account.map(|a| AccountInfo::from(a.clone())),
        description: bill.description,
        date: bill.date,
        created_at: chrono::DateTime::from_timestamp(bill.created_at as i64, 0)
            .unwrap_or_else(|| Utc::now())
            .format("%Y-%m-%dT%H:%M:%SZ")
            .to_string(),
        updated_at: chrono::DateTime::from_timestamp(bill.updated_at as i64, 0)
            .unwrap_or_else(|| Utc::now())
            .format("%Y-%m-%dT%H:%M:%SZ")
            .to_string(),
    }
}

// 4.1 获取账单列表（带分页和过滤）
pub async fn handle_list_bills(query: web::Query<std::collections::HashMap<String, String>>) -> impl Responder {
    let dao = match Dao::new() {
        Ok(dao) => dao,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    // 获取所有数据
    let bills = match dao.list_all::<Bill>() {
        Ok(bills) => bills,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    let accounts = dao.list_all::<Account>().unwrap_or_default();
    let categories = dao.list_all::<Category>().unwrap_or_default();

    // 过滤
    let mut filtered_bills = bills;
    
    if let Some(bill_type) = query.get("type") {
        filtered_bills.retain(|b| b.bill_type == *bill_type);
    }
    
    if let Some(category_id_str) = query.get("categoryId") {
        if let Ok(category_id) = category_id_str.parse::<i32>() {
            filtered_bills.retain(|b| b.category_id == Some(category_id));
        }
    }
    
    if let Some(account_id_str) = query.get("accountId") {
        if let Ok(account_id) = account_id_str.parse::<i32>() {
            filtered_bills.retain(|b| b.account_id == account_id);
        }
    }
    
    if let Some(keyword) = query.get("keyword") {
        let keyword = keyword.to_lowercase();
        filtered_bills.retain(|b| b.description.to_lowercase().contains(&keyword));
    }

    // 按日期排序（最新的在前）
    filtered_bills.sort_by(|a, b| b.created_at.cmp(&a.created_at));

    // 分页
    let page = query.get("page")
        .and_then(|p| p.parse::<usize>().ok())
        .unwrap_or(1);
    let page_size = query.get("pageSize")
        .and_then(|p| p.parse::<usize>().ok())
        .unwrap_or(20);
    
    let total = filtered_bills.len();
    let total_pages = (total + page_size - 1) / page_size;
    let start = (page - 1) * page_size;
    let end = std::cmp::min(start + page_size, total);
    
    let paginated_bills = if start < total {
        filtered_bills[start..end].to_vec()
    } else {
        Vec::new()
    };

    // 构建响应
    let bill_responses: Vec<BillResponse> = paginated_bills
        .into_iter()
        .map(|bill| build_bill_response(bill, &accounts, &categories))
        .collect();

    let response = PaginatedBillResponse {
        list: bill_responses,
        total,
        page,
        page_size,
        total_pages,
    };

    HttpResponse::Ok().json(JsonResult::success(response))
}

// 4.2 获取账单详情
pub async fn handle_get_bill(path: web::Path<i32>) -> impl Responder {
    let bill_id = path.into_inner();
    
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

    if let Some(bill) = bills.iter().find(|b| b.id == bill_id) {
        let accounts = dao.list_all::<Account>().unwrap_or_default();
        let categories = dao.list_all::<Category>().unwrap_or_default();
        
        let bill_response = build_bill_response(bill.clone(), &accounts, &categories);
        HttpResponse::Ok().json(JsonResult::success(bill_response))
    } else {
        HttpResponse::NotFound()
            .json(JsonResult::<()>::error("Bill not found"))
    }
}

// 4.3 创建账单
pub async fn handle_create_bill(req: web::Json<CreateBillRequest>) -> impl Responder {
    let dao = match Dao::new() {
        Ok(dao) => dao,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    let now = Utc::now().timestamp() as i32;
    let new_bill = Bill {
        id: 0, // 数据库会自动生成
        user_id: 1, // 简单使用用户 ID 1，实际应从认证信息中获取
        bill_type: req.bill_type.clone(),
        amount: req.amount,
        category_id: req.category_id,
        account_id: req.account_id,
        target_account_id: req.target_account_id,
        description: req.description.clone().unwrap_or_default(),
        date: req.date.clone(),
        created_at: now,
        updated_at: now,
    };

    match dao.add(new_bill.clone()) {
        Ok(_) => {
            // 获取新创建的账单
            if let Ok(bills) = dao.list_all::<Bill>() {
                if let Some(bill) = bills.iter().find(|b| b.date == req.date && b.amount == req.amount && b.user_id == 1) {
                    let accounts = dao.list_all::<Account>().unwrap_or_default();
                    let categories = dao.list_all::<Category>().unwrap_or_default();
                    let bill_response = build_bill_response(bill.clone(), &accounts, &categories);
                    return HttpResponse::Ok().json(JsonResult::success(bill_response));
                }
            }
            
            // 如果找不到新创建的账单，返回基本信息
            let accounts = dao.list_all::<Account>().unwrap_or_default();
            let categories = dao.list_all::<Category>().unwrap_or_default();
            let bill_response = build_bill_response(new_bill, &accounts, &categories);
            HttpResponse::Ok().json(JsonResult::success(bill_response))
        }
        Err(e) => {
            HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Failed to create bill: {:?}", e)))
        }
    }
}

// 4.4 更新账单
pub async fn handle_update_bill(
    path: web::Path<i32>,
    req: web::Json<UpdateBillRequest>,
) -> impl Responder {
    let bill_id = path.into_inner();
    
    let dao = match Dao::new() {
        Ok(dao) => dao,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    // 获取现有账单
    let bills = match dao.list_all::<Bill>() {
        Ok(bills) => bills,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    let bill = bills.iter().find(|b| b.id == bill_id);
    if bill.is_none() {
        return HttpResponse::NotFound()
            .json(JsonResult::<()>::error("Bill not found"));
    }

    let mut updated_bill = bill.unwrap().clone();
    updated_bill.updated_at = Utc::now().timestamp() as i32;

    // 更新字段
    if let Some(bill_type) = &req.bill_type {
        updated_bill.bill_type = bill_type.clone();
    }
    if let Some(amount) = req.amount {
        updated_bill.amount = amount;
    }
    if let Some(category_id) = req.category_id {
        updated_bill.category_id = Some(category_id);
    }
    if let Some(account_id) = req.account_id {
        updated_bill.account_id = account_id;
    }
    if let Some(target_account_id) = req.target_account_id {
        updated_bill.target_account_id = Some(target_account_id);
    }
    if let Some(description) = &req.description {
        updated_bill.description = description.clone();
    }
    if let Some(date) = &req.date {
        updated_bill.date = date.clone();
    }

    match dao.set(updated_bill.clone()) {
        Ok(_) => {
            let accounts = dao.list_all::<Account>().unwrap_or_default();
            let categories = dao.list_all::<Category>().unwrap_or_default();
            let bill_response = build_bill_response(updated_bill, &accounts, &categories);
            HttpResponse::Ok().json(JsonResult::success(bill_response))
        }
        Err(e) => {
            HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Failed to update bill: {:?}", e)))
        }
    }
}

// 4.5 删除账单
pub async fn handle_delete_bill(path: web::Path<i32>) -> impl Responder {
    let bill_id = path.into_inner();
    
    let dao = match Dao::new() {
        Ok(dao) => dao,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    // 获取现有账单
    let bills = match dao.list_all::<Bill>() {
        Ok(bills) => bills,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    let bill = bills.iter().find(|b| b.id == bill_id);
    if bill.is_none() {
        return HttpResponse::NotFound()
            .json(JsonResult::<()>::error("Bill not found"));
    }

    match dao.delete(bill.unwrap().clone()) {
        Ok(_) => HttpResponse::Ok().json(JsonResult::<()>::default()),
        Err(e) => {
            HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Failed to delete bill: {:?}", e)))
        }
    }
}

// 4.6 批量删除账单
pub async fn handle_batch_delete_bills(req: web::Json<BatchDeleteRequest>) -> impl Responder {
    let dao = match Dao::new() {
        Ok(dao) => dao,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    // 获取所有账单
    let bills = match dao.list_all::<Bill>() {
        Ok(bills) => bills,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    let mut deleted_count = 0;
    for bill_id in &req.ids {
        if let Some(bill) = bills.iter().find(|b| b.id == *bill_id) {
            if dao.delete(bill.clone()).is_ok() {
                deleted_count += 1;
            }
        }
    }

    HttpResponse::Ok().json(JsonResult::success(format!("Deleted {} bills", deleted_count)))
}

// 4.7 获取最近账单
pub async fn handle_recent_bills(query: web::Query<std::collections::HashMap<String, String>>) -> impl Responder {

    log::log_info(&format!("@@@@@@@@@@Get recent bills {:?}", query));

    let limit = query.get("limit")
        .and_then(|l| l.parse::<usize>().ok())
        .unwrap_or(10);

    let dao = match Dao::new() {
        Ok(dao) => dao,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    let mut bills = match dao.list_all::<Bill>() {
        Ok(bills) => bills,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    // 按创建时间排序并限制数量
    bills.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    bills.truncate(limit);

    let accounts = dao.list_all::<Account>().unwrap_or_default();
    let categories = dao.list_all::<Category>().unwrap_or_default();

    let bill_responses: Vec<BillResponse> = bills
        .into_iter()
        .map(|bill| build_bill_response(bill, &accounts, &categories))
        .collect();

    HttpResponse::Ok().json(JsonResult::success(bill_responses))
}

// 4.8 搜索账单
pub async fn handle_search_bills(query: web::Query<std::collections::HashMap<String, String>>) -> impl Responder {
    let keyword = match query.get("keyword") {
        Some(k) => k,
        None => {
            return HttpResponse::BadRequest()
                .json(JsonResult::<()>::error("Missing keyword parameter"));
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

    let accounts = dao.list_all::<Account>().unwrap_or_default();
    let categories = dao.list_all::<Category>().unwrap_or_default();

    // 搜索匹配的账单
    let keyword_lower = keyword.to_lowercase();
    let matched_bills: Vec<Bill> = bills
        .into_iter()
        .filter(|bill| bill.description.to_lowercase().contains(&keyword_lower))
        .collect();

    // 计算统计信息
    let total = matched_bills.len();
    let total_expense: f64 = matched_bills
        .iter()
        .filter(|b| b.bill_type == "expense")
        .map(|b| b.amount)
        .sum();
    let total_income: f64 = matched_bills
        .iter()
        .filter(|b| b.bill_type == "income")
        .map(|b| b.amount)
        .sum();

    let bill_responses: Vec<BillResponse> = matched_bills
        .into_iter()
        .map(|bill| build_bill_response(bill, &accounts, &categories))
        .collect();

    let response = SearchStatsResponse {
        bills: bill_responses,
        stats: SearchStats {
            total,
            total_expense,
            total_income,
        },
    };

    HttpResponse::Ok().json(JsonResult::success(response))
}