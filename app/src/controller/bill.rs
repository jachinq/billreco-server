// 账单相关接口
#![allow(dead_code, unused_variables)]

use std::collections::HashMap;

use actix_web::{HttpResponse, Responder, web};
use lib_date::{Calendar, DateRange};
use lib_log::log;
use serde::{Deserialize, Serialize};

use crate::{
    JsonResult,
    model::{Account, Bill, Category, User},
    utils::auth_db::UserDao,
};
use lib_sql::utils::{Matcher, Operator, Search};

// 创建账单请求结构体
#[derive(Debug, Deserialize)]
pub struct CreateBillRequest {
    pub bill_type: String, // expense, income, transfer
    pub amount: f64,
    pub category_id: Option<i32>,
    pub account_id: i32,
    pub target_account_id: Option<i32>,
    pub description: Option<String>,
    pub date: String, // YYYY-MM-DD HH:mm:ss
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
    pub total: i64,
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
    pub total: i64,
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

// 账户余额变动操作枚举
#[derive(Debug, Clone)]
pub enum BalanceOperation {
    Apply,  // 应用账单对账户余额的影响
    Revert, // 回滚账单对账户余额的影响
}

// 更新账户余额的公共方法
fn update_account_balance(
    dao: &UserDao,
    bill: &Bill,
    accounts: &mut Vec<Account>,
    operation: BalanceOperation,
) -> Result<(), String> {
    let now = Calendar::now().timestamp() as i32;

    // 根据操作类型确定金额的正负
    let amount_factor = match operation {
        BalanceOperation::Apply => 1.0,
        BalanceOperation::Revert => -1.0,
    };

    // 获取影响的账户 ID
    let main_account_id = bill.account_id;
    let target_account_id = if bill.bill_type == "transfer" {
        if bill.target_account_id.is_none() {
            return Err("Transfer requires target account".to_string());
        }
        bill.target_account_id
    } else {
        None
    };

    // 验证账户是否存在
    let main_account_exists = accounts.iter().any(|a| a.id == main_account_id);
    if !main_account_exists {
        return Err("Account not found".to_string());
    }

    if let Some(target_id) = target_account_id {
        let target_account_exists = accounts.iter().any(|a| a.id == target_id);
        if !target_account_exists {
            return Err("Target account not found".to_string());
        }
    }

    // 验证账户余额（仅在应用操作且是支出或转账时检查）
    if matches!(operation, BalanceOperation::Apply)
        && (bill.bill_type == "expense" || bill.bill_type == "transfer")
    {
        let main_account = accounts.iter().find(|a| a.id == main_account_id).unwrap();
        if main_account.balance < bill.amount {
            return Err("Insufficient balance".to_string());
        }
    }

    // 批量更新账户余额
    for account in accounts.iter_mut() {
        let mut updated = false;

        if account.id == main_account_id {
            match bill.bill_type.as_str() {
                "income" => {
                    // 收入：增加主账户余额
                    account.balance += bill.amount * amount_factor;
                    account.updated_at = now;
                    updated = true;
                }
                "expense" => {
                    // 支出：减少主账户余额
                    account.balance -= bill.amount * amount_factor;
                    account.updated_at = now;
                    updated = true;
                }
                "transfer" => {
                    // 转账：减少主账户余额
                    account.balance -= bill.amount * amount_factor;
                    account.updated_at = now;
                    updated = true;
                }
                _ => {
                    return Err("Invalid bill type".to_string());
                }
            }
        } else if bill.bill_type == "transfer" && Some(account.id) == target_account_id {
            // 转账：增加目标账户余额
            account.balance += bill.amount * amount_factor;
            account.updated_at = now;
            updated = true;
        }

        // 保存更新的账户
        if updated {
            if let Err(e) = dao.set(account.clone()) {
                return Err(format!("Failed to update account balance: {:?}", e));
            }
        }
    }

    Ok(())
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
        created_at: Calendar::from_timestamp(bill.created_at as i64).format_datetime(),
        updated_at: Calendar::from_timestamp(bill.updated_at as i64).format_datetime(),
    }
}

// 构建搜索条件
fn build_search(query: &std::collections::HashMap<String, String>, user: &User) -> Option<Search> {
    let mut search = Search::default();
    if let Some(bill_type) = query.get("bill_type") {
        search.matcher.and("bill_type", Operator::Eq, bill_type);
    }

    if let Some(category_id_str) = query.get("categoryId") {
        if let Ok(category_id) = category_id_str.parse::<i32>() {
            let dao = match UserDao::new(user.id) {
                Ok(dao) => dao,
                Err(e) => return None,
            };

            // 获取子分类
            let mut sub_categories = dao
                .all::<Category>()
                .unwrap_or_default()
                .into_iter()
                .filter(|c| c.parent_id == Some(category_id))
                .map(|c| c.id.to_string())
                .collect::<Vec<_>>();
            sub_categories.push(category_id.to_string());

            search
                .matcher
                .and("category_id", Operator::In, sub_categories.join(","));
        }
    }

    if let Some(account_id_str) = query.get("accountId") {
        if let Ok(account_id) = account_id_str.parse::<i32>() {
            search.matcher.and("account_id", Operator::Eq, account_id);
        }
    }

    if let Some(keyword) = query.get("keyword") {
        if !keyword.trim().is_empty() {
            let mut matcher = Matcher::new();
            matcher.or("description", Operator::Like, keyword.clone());
            // 分类
            let dao = match UserDao::new(user.id) {
                Ok(dao) => dao,
                Err(e) => return None,
            };

            // 获取子分类
            let sub_categories = dao
                .all::<Category>()
                .unwrap_or_default()
                .into_iter()
                .filter(|c| c.name.contains(keyword))
                .map(|c| c.id.to_string())
                .collect::<Vec<_>>();
            matcher.or("category_id", Operator::In, sub_categories.join(","));
            search.matcher.and_matcher(matcher);
        }
    }

    if let Some(date_range) = query.get("date_range") {
        let date_range = DateRange::from(date_range.as_str());
        if date_range == DateRange::Custom(String::new(), String::new()) {
            let start_date = query.get("startDate");
            let end_date = query.get("endDate");
            if start_date.is_some() {
                search
                    .matcher
                    .and("date", Operator::Ge, format!("'{}'",  start_date.unwrap()));
            }
            if end_date.is_some() {
                search.matcher.and("date", Operator::Le, format!("'{}'", end_date.unwrap()));
            }
        } else {
            let range = date_range.get_range();
            search
                .matcher
                .and("date", Operator::Ge, format!("'{}'", range.0));
            search
                .matcher
                .and("date", Operator::Le, format!("'{}'", range.1));
        }
    }

    // 分页
    let page = query
        .get("page")
        .and_then(|p| p.parse::<isize>().ok())
        .unwrap_or(1);
    let page_size = query
        .get("pageSize")
        .and_then(|p| p.parse::<isize>().ok())
        .unwrap_or(20);
    search.start = (page - 1) * page_size;
    search.limit = page_size;

    // 按日期排序（最新的在前）
    search.sort.add("date", true);

    Some(search)
}

// 4.1 获取账单列表（带分页和过滤）
pub async fn handle_list_bills(
    query: web::Query<std::collections::HashMap<String, String>>,
    user: User,
) -> impl Responder {
    let dao = match UserDao::new(user.id) {
        Ok(dao) => dao,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    let accounts = dao.all::<Account>().unwrap_or_default();
    let categories = dao.all::<Category>().unwrap_or_default();

    // 过滤
    let search = build_search(&query, &user);
    let mut search = match search {
        Some(search) => search,
        None => return HttpResponse::BadRequest().json(JsonResult::<()>::error("Invalid query")),
    };

    // 获取所有数据
    let bills = match dao.search::<Bill>(&mut search) {
        Ok(bills) => bills,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    let total = search.total;

    // 构建响应
    let bill_responses: Vec<BillResponse> = bills
        .into_iter()
        .map(|bill| build_bill_response(bill, &accounts, &categories))
        .collect();

    let response = PaginatedBillResponse {
        list: bill_responses,
        total,
    };

    HttpResponse::Ok().json(JsonResult::success(response))
}

// 4.2 获取账单详情
pub async fn handle_get_bill(path: web::Path<i32>, user: User) -> impl Responder {
    let bill_id = path.into_inner();

    let dao = match UserDao::new(user.id) {
        Ok(dao) => dao,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    let mut search = Search::new();
    search.matcher.and("id", Operator::Eq, bill_id);
    let bills = match dao.search::<Bill>(&mut search) {
        Ok(bills) => bills,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    if bills.is_empty() {
        return HttpResponse::NotFound().json(JsonResult::<()>::error("Bill not found"));
    }
    let bill = bills.first().unwrap();
    let accounts = dao.all::<Account>().unwrap_or_default();
    let categories = dao.all::<Category>().unwrap_or_default();
    let bill_response = build_bill_response(bill.clone(), &accounts, &categories);
    HttpResponse::Ok().json(JsonResult::success(bill_response))
}

// 4.3 创建账单
pub async fn handle_create_bill(req: web::Json<CreateBillRequest>, user: User) -> impl Responder {
    let dao = match UserDao::new(user.id) {
        Ok(dao) => dao,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    // 验证账户是否存在
    let mut accounts = match dao.all::<Account>() {
        Ok(accounts) => accounts,
        Err(e) => {
            return HttpResponse::InternalServerError().json(JsonResult::<()>::error(&format!(
                "Failed to fetch accounts: {:?}",
                e
            )));
        }
    };

    // 2025-01-01 00:00:00
    if req.date.len() != 19 {
        return HttpResponse::InternalServerError().json(JsonResult::<()>::error(&format!(
            "Invalid date format {}",
            req.date
        )));
    }

    let now = Calendar::now().timestamp() as i32;
    let date = Calendar::from_datetime_str(&req.date).format_datetime();
    let new_bill = Bill {
        id: 0, // 数据库会自动生成
        user_id: user.id,
        bill_type: req.bill_type.clone(),
        amount: req.amount,
        category_id: req.category_id,
        account_id: req.account_id,
        target_account_id: req.target_account_id,
        description: req.description.clone().unwrap_or_default(),
        date: date.clone(),
        created_at: now,
        updated_at: now,
    };

    // 使用公共方法更新账户余额
    if let Err(e) = update_account_balance(&dao, &new_bill, &mut accounts, BalanceOperation::Apply)
    {
        return HttpResponse::BadRequest().json(JsonResult::<()>::error(&e));
    }

    // 在事务中执行：先创建账单
    match dao.add(new_bill.clone()) {
        Ok(_) => {
            let updated_accounts = dao.all::<Account>().unwrap_or_default();
            let categories = dao.all::<Category>().unwrap_or_default();
            // 获取新创建的账单并返回
            let mut search = Search::new();
            search.matcher.and("date", Operator::Eq, date);
            search.matcher.and("amount", Operator::Eq, req.amount);

            let new_bill = if let Ok(bills) = dao.search::<Bill>(&mut search) {
                if bills.is_empty() {
                    new_bill
                } else {
                    bills[0].clone()
                }
            } else {
                new_bill
            };

            // 如果找不到新创建的账单，返回基本信息
            let bill_response = build_bill_response(new_bill, &updated_accounts, &categories);
            HttpResponse::Ok().json(JsonResult::success(bill_response))
        }
        Err(e) => HttpResponse::InternalServerError().json(JsonResult::<()>::error(&format!(
            "Failed to create bill: {:?}",
            e
        ))),
    }
}

// 4.4 更新账单
pub async fn handle_update_bill(
    path: web::Path<i32>,
    req: web::Json<UpdateBillRequest>,
    user: User,
) -> impl Responder {
    let bill_id = path.into_inner();

    let dao = match UserDao::new(user.id) {
        Ok(dao) => dao,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    // 获取现有账单
    let mut search = Search::new();
    search.matcher.and("id", Operator::Eq, bill_id);
    let bills = match dao.search::<Bill>(&mut search) {
        Ok(bills) => bills,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    if bills.is_empty() {
        return HttpResponse::NotFound().json(JsonResult::<()>::error("Bill not found"));
    }
    let original_bill = bills.first().unwrap();

    // 获取账户信息
    let mut accounts = match dao.all::<Account>() {
        Ok(accounts) => accounts,
        Err(e) => {
            return HttpResponse::InternalServerError().json(JsonResult::<()>::error(&format!(
                "Failed to fetch accounts: {:?}",
                e
            )));
        }
    };

    // 创建更新后的账单
    let mut updated_bill = original_bill.clone();
    updated_bill.updated_at = Calendar::now().timestamp() as i32;
    updated_bill.user_id = user.id;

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
        // 2025-01-01 00:00:00
        if date.len() != 19 {
            return HttpResponse::InternalServerError().json(JsonResult::<()>::error(&format!(
                "Invalid date format {}",
                date
            )));
        }
        updated_bill.date = Calendar::from_datetime_str(&date).format_datetime();
    }

    // 检查是否有影响账户余额的变更
    let affects_balance = req.bill_type.is_some()
        || req.amount.is_some()
        || req.account_id.is_some()
        || req.target_account_id.is_some();

    if affects_balance {
        // 先回滚原有账单对账户余额的影响
        if let Err(e) = update_account_balance(
            &dao,
            &original_bill,
            &mut accounts,
            BalanceOperation::Revert,
        ) {
            return HttpResponse::InternalServerError().json(JsonResult::<()>::error(&format!(
                "Failed to revert original bill balance: {}",
                e
            )));
        }

        // 再应用新账单对账户余额的影响
        if let Err(e) =
            update_account_balance(&dao, &updated_bill, &mut accounts, BalanceOperation::Apply)
        {
            // 如果应用新账单失败，需要重新应用原有账单的影响来恢复状态
            let _ = update_account_balance(
                &dao,
                &original_bill,
                &mut accounts,
                BalanceOperation::Apply,
            );
            return HttpResponse::BadRequest().json(JsonResult::<()>::error(&e));
        }
    }

    // 更新账单信息
    match dao.set(updated_bill.clone()) {
        Ok(_) => {
            let updated_accounts = dao.all::<Account>().unwrap_or_default();
            let categories = dao.all::<Category>().unwrap_or_default();
            let bill_response = build_bill_response(updated_bill, &updated_accounts, &categories);
            HttpResponse::Ok().json(JsonResult::success(bill_response))
        }
        Err(e) => {
            // 如果更新账单失败，且已经更新了账户余额，需要恢复账户余额
            if affects_balance {
                let _ = update_account_balance(
                    &dao,
                    &updated_bill,
                    &mut accounts,
                    BalanceOperation::Revert,
                );
                let _ = update_account_balance(
                    &dao,
                    &original_bill,
                    &mut accounts,
                    BalanceOperation::Apply,
                );
            }
            HttpResponse::InternalServerError().json(JsonResult::<()>::error(&format!(
                "Failed to update bill: {:?}",
                e
            )))
        }
    }
}

// 4.5 删除账单
pub async fn handle_delete_bill(path: web::Path<i32>, user: User) -> impl Responder {
    let bill_id = path.into_inner();

    let dao = match UserDao::new(user.id) {
        Ok(dao) => dao,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    // 获取现有账单
    let bills = match dao.all::<Bill>() {
        Ok(bills) => bills,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    let bill = bills
        .iter()
        .find(|b| b.id == bill_id && b.user_id == user.id);
    if bill.is_none() {
        return HttpResponse::NotFound().json(JsonResult::<()>::error("Bill not found"));
    }
    let bill = bill.unwrap().clone();

    // 获取账户信息
    let mut accounts = match dao.all::<Account>() {
        Ok(accounts) => accounts,
        Err(e) => {
            return HttpResponse::InternalServerError().json(JsonResult::<()>::error(&format!(
                "Failed to fetch accounts: {:?}",
                e
            )));
        }
    };

    // 先回滚账单对账户余额的影响
    if let Err(e) = update_account_balance(&dao, &bill, &mut accounts, BalanceOperation::Revert) {
        return HttpResponse::InternalServerError().json(JsonResult::<()>::error(&format!(
            "Failed to revert bill balance: {}",
            e
        )));
    }

    // 删除账单
    match dao.delete(bill.clone()) {
        Ok(_) => HttpResponse::Ok().json(JsonResult::<()>::default()),
        Err(e) => {
            // 如果删除失败，需要重新应用账单的影响来恢复状态
            let _ = update_account_balance(&dao, &bill, &mut accounts, BalanceOperation::Apply);
            HttpResponse::InternalServerError().json(JsonResult::<()>::error(&format!(
                "Failed to delete bill: {:?}",
                e
            )))
        }
    }
}

// 4.6 批量删除账单
pub async fn handle_batch_delete_bills(
    req: web::Json<BatchDeleteRequest>,
    user: User,
) -> impl Responder {
    let dao = match UserDao::new(user.id) {
        Ok(dao) => dao,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    // 获取所有账单
    let bills = match dao.all::<Bill>() {
        Ok(bills) => bills,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    // 获取账户信息
    let mut accounts = match dao.all::<Account>() {
        Ok(accounts) => accounts,
        Err(e) => {
            return HttpResponse::InternalServerError().json(JsonResult::<()>::error(&format!(
                "Failed to fetch accounts: {:?}",
                e
            )));
        }
    };

    let mut deleted_count = 0;
    let mut failed_bills = Vec::new();

    for bill_id in &req.ids {
        if let Some(bill) = bills
            .iter()
            .find(|b| b.id == *bill_id && b.user_id == user.id)
        {
            // 先回滚账单对账户余额的影响
            if let Err(e) =
                update_account_balance(&dao, bill, &mut accounts, BalanceOperation::Revert)
            {
                log::log_err(&format!(
                    "Failed to revert balance for bill {}: {}",
                    bill_id, e
                ));
                failed_bills.push(*bill_id);
                continue;
            }

            // 删除账单
            match dao.delete(bill.clone()) {
                Ok(_) => {
                    deleted_count += 1;
                }
                Err(e) => {
                    // 如果删除失败，重新应用账单的影响来恢复状态
                    let _ =
                        update_account_balance(&dao, bill, &mut accounts, BalanceOperation::Apply);
                    log::log_err(&format!("Failed to delete bill {}: {:?}", bill_id, e));
                    failed_bills.push(*bill_id);
                }
            }
        }
    }

    let message = if failed_bills.is_empty() {
        format!("Successfully deleted {} bills", deleted_count)
    } else {
        format!(
            "Deleted {} bills, failed to delete {} bills (IDs: {:?})",
            deleted_count,
            failed_bills.len(),
            failed_bills
        )
    };

    HttpResponse::Ok().json(JsonResult::success(message))
}

// 4.7 获取最近账单
pub async fn handle_recent_bills(
    query: web::Query<std::collections::HashMap<String, String>>,
    user: User,
) -> impl Responder {
    let limit = query
        .get("limit")
        .and_then(|l| l.parse::<isize>().ok())
        .unwrap_or(10);

    let dao = match UserDao::new(user.id) {
        Ok(dao) => dao,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    let mut search = Search::default();
    search.start = 0;
    search.limit = limit;
    search.sort.add("date", true);
    search.matcher.and("user_id", Operator::Eq, user.id);

    let bills = match dao.search::<Bill>(&mut search) {
        Ok(bills) => bills,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    let accounts = dao.all::<Account>().unwrap_or_default();
    let categories = dao.all::<Category>().unwrap_or_default();

    let bill_responses: Vec<BillResponse> = bills
        .into_iter()
        .map(|bill| build_bill_response(bill, &accounts, &categories))
        .collect();

    HttpResponse::Ok().json(JsonResult::success(bill_responses))
}

// 4.8 搜索账单
pub async fn handle_search_bills(
    query: web::Query<HashMap<String, String>>,
    user: User,
) -> impl Responder {
    let keyword = match query.get("keyword") {
        Some(k) => k,
        None => {
            return HttpResponse::BadRequest()
                .json(JsonResult::<()>::error("Missing keyword parameter"));
        }
    };

    let dao = match UserDao::new(user.id) {
        Ok(dao) => dao,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    // 搜索匹配的账单
    let search = build_search(&query, &user);
    let mut search = match search {
        Some(search) => search,
        None => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("search condition error")));
        }
    };

    let bills = match dao.search::<Bill>(&mut search) {
        Ok(bills) => bills,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    let total = search.total;

    let accounts = dao.all::<Account>().unwrap_or_default();
    let categories = dao.all::<Category>().unwrap_or_default();

    // 计算统计信息
    let total_expense: f64 = bills
        .iter()
        .filter(|b| b.bill_type == "expense")
        .map(|b| b.amount)
        .sum();
    let total_income: f64 = bills
        .iter()
        .filter(|b| b.bill_type == "income")
        .map(|b| b.amount)
        .sum();

    let bill_responses: Vec<BillResponse> = bills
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
