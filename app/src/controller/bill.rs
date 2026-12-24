// 账单相关接口

use std::collections::HashMap;

use actix_web::{HttpResponse, Responder, web};
use lib_date::{Calendar, DateRange};
use lib_log::log;
use serde::{Deserialize, Serialize};

use crate::{
    JsonResult,
    controller::{bad_request, internal_error, not_found, optional_id, parse_pagination},
    model::{Account, Bill, Category, User},
    utils::{
        auth_db::UserDao,
        balance::{BILL_TYPES, BalanceOperation, apply_bill},
    },
};
use lib_sql::{
    traits::Error,
    utils::{Matcher, Operator, Search},
};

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

// 获取金额最高的收入支出账单
#[derive(Debug, Serialize, Clone)]
pub struct TopBillResponse {
    expense: Vec<BillResponse>,
    income: Vec<BillResponse>,
}

// 分类信息
#[derive(Debug, Serialize, Clone)]
pub struct CategoryInfo {
    pub id: i32,
    pub parent_id: i32,
    pub sort: i32,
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
            parent_id: category.parent_id.unwrap_or(0),
            sort: category.sort,
            name: category.name,
            category_type: category.category_type,
            icon: category.icon,
            color: category.color,
        }
    }
}

/// 账单写操作中的错误
#[derive(Debug)]
enum BillError {
    /// 参数或业务规则不合法
    Invalid(String),
    /// 账单不存在
    NotFound,
    /// 数据库错误
    Db(Error),
}

impl From<Error> for BillError {
    fn from(e: Error) -> Self {
        BillError::Db(e)
    }
}

impl BillError {
    fn into_response(self, context: &str) -> HttpResponse {
        match self {
            BillError::Invalid(msg) => bad_request(&msg),
            BillError::NotFound => not_found("Bill not found"),
            BillError::Db(e) => internal_error(context, e),
        }
    }
}

/// 计算账单对余额的影响并保存变化的账户（需在事务中调用）
fn apply_and_save(
    dao: &UserDao,
    bill: &Bill,
    accounts: &mut [Account],
    op: BalanceOperation,
) -> Result<(), BillError> {
    let changed = apply_bill(bill, accounts, op).map_err(BillError::Invalid)?;
    let now = Calendar::now().timestamp() as i32;
    for account in accounts.iter_mut().filter(|a| changed.contains(&a.id)) {
        account.updated_at = now;
        dao.set(account.clone())?;
    }
    Ok(())
}

/// 校验账单字段：类型、金额、分类归属；非转账账单清空目标账户。
/// 分类只在与 `original_category` 不同时校验，避免分类被删除后旧账单无法再编辑
fn validate_bill(
    dao: &UserDao,
    bill: &mut Bill,
    original_category: Option<i32>,
) -> Result<(), BillError> {
    if !BILL_TYPES.contains(&bill.bill_type.as_str()) {
        return Err(BillError::Invalid("Invalid bill type".to_string()));
    }
    if !bill.amount.is_finite() || bill.amount <= 0.0 {
        return Err(BillError::Invalid("Amount must be greater than 0".to_string()));
    }
    if let Some(category_id) = bill.category_id
        && bill.category_id != original_category
        && dao.get::<Category>(category_id)?.is_none()
    {
        return Err(BillError::Invalid("Category not found".to_string()));
    }
    if bill.bill_type != "transfer" {
        bill.target_account_id = None;
    }
    Ok(())
}

/// 严格解析账单日期，统一格式化为 YYYY-MM-DD HH:MM:SS
fn normalize_date(date: &str) -> Result<String, BillError> {
    Calendar::parse_datetime(date)
        .map(|c| c.format_datetime())
        .ok_or_else(|| BillError::Invalid(format!("Invalid date format {}", date)))
}

// 构建完整的账单响应（包含关联数据）
pub fn build_bill_response(
    bill: Bill,
    accounts: &[Account],
    categories: &[Category],
) -> BillResponse {
    let account = accounts.iter().find(|a| a.id == bill.account_id);
    let category = bill
        .category_id
        .and_then(|id| categories.iter().find(|c| c.id == id));
    let target_account = bill
        .target_account_id
        .and_then(|id| accounts.iter().find(|a| a.id == id));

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

/// 用当前用户的账户和分类构建单条账单响应
fn bill_response(dao: &UserDao, bill: Bill) -> HttpResponse {
    let accounts = dao.all::<Account>().unwrap_or_default();
    let categories = dao.all::<Category>().unwrap_or_default();
    HttpResponse::Ok().json(JsonResult::success(build_bill_response(
        bill,
        &accounts,
        &categories,
    )))
}

/// 结束日期只给到天（YYYY-MM-DD）时，补全为当天最后一秒，避免漏掉当天的账单
pub(crate) fn end_of_day(date: &str) -> String {
    if date.trim().len() == 10 {
        format!("{} 23:59:59", date.trim())
    } else {
        date.trim().to_string()
    }
}

// 构建搜索条件（user_id 由 UserDao 追加）
fn build_search(query: &HashMap<String, String>, dao: &UserDao) -> Result<Search, Error> {
    let mut search = Search::default();
    if let Some(bill_type) = query.get("bill_type") {
        search.matcher.and("bill_type", Operator::Eq, bill_type);
    }

    let needs_categories = query.contains_key("categoryId")
        || query.get("keyword").is_some_and(|k| !k.trim().is_empty());
    let categories = if needs_categories {
        dao.all::<Category>()?
    } else {
        vec![]
    };

    if let Some(category_id) = query.get("categoryId").and_then(|s| s.parse::<i32>().ok()) {
        // 包含子分类
        let mut ids: Vec<i32> = categories
            .iter()
            .filter(|c| c.parent_id == Some(category_id))
            .map(|c| c.id)
            .collect();
        ids.push(category_id);
        search.matcher.and_in("category_id", ids);
    }

    if let Some(account_id) = query.get("accountId").and_then(|s| s.parse::<i32>().ok()) {
        let mut matcher = Matcher::new();
        matcher.or("account_id", Operator::Eq, account_id);
        matcher.or("target_account_id", Operator::Eq, account_id);
        search.matcher.and_matcher(matcher);
    }

    if let Some(keyword) = query.get("keyword").map(|k| k.trim()).filter(|k| !k.is_empty()) {
        let mut matcher = Matcher::new();
        matcher.or("description", Operator::Like, keyword);
        let ids: Vec<i32> = categories
            .iter()
            .filter(|c| c.name.contains(keyword))
            .map(|c| c.id)
            .collect();
        matcher.or_in("category_id", ids);
        search.matcher.and_matcher(matcher);
    }

    if let Some(date_range) = query.get("date_range") {
        let date_range = DateRange::from(date_range.as_str());
        if !matches!(date_range, DateRange::Custom(..)) {
            let (start, end) = date_range.get_range();
            search.matcher.and("date", Operator::Ge, start);
            search.matcher.and("date", Operator::Le, end);
        }
    }
    if let Some(start_date) = query.get("startDate") {
        search.matcher.and("date", Operator::Ge, start_date.trim());
    }
    if let Some(end_date) = query.get("endDate") {
        search.matcher.and("date", Operator::Le, end_of_day(end_date));
    }

    // 分页
    let (page, page_size) = parse_pagination(query, 20, 200);
    search.start = ((page - 1) * page_size) as isize;
    search.limit = page_size as isize;

    // 按日期排序（最新的在前）
    search.sort.add("date", true);
    Ok(search)
}

fn open_dao(user: &User) -> Result<UserDao, HttpResponse> {
    UserDao::new(user.id).map_err(|e| internal_error("Database error", e))
}

// 4.2 获取账单详情
pub async fn handle_get_bill(path: web::Path<i32>, user: User) -> impl Responder {
    let dao = match open_dao(&user) {
        Ok(dao) => dao,
        Err(resp) => return resp,
    };
    match dao.get::<Bill>(path.into_inner()) {
        Ok(Some(bill)) => bill_response(&dao, bill),
        Ok(None) => not_found("Bill not found"),
        Err(e) => internal_error("Database error", e),
    }
}

// 4.3 创建账单
pub async fn handle_create_bill(req: web::Json<CreateBillRequest>, user: User) -> impl Responder {
    let dao = match open_dao(&user) {
        Ok(dao) => dao,
        Err(resp) => return resp,
    };

    let result = dao.transaction(|| -> Result<Bill, BillError> {
        let now = Calendar::now().timestamp() as i32;
        let mut bill = Bill {
            id: 0,
            user_id: user.id,
            bill_type: req.bill_type.clone(),
            amount: req.amount,
            category_id: optional_id(req.category_id),
            account_id: req.account_id,
            target_account_id: optional_id(req.target_account_id),
            description: req.description.clone().unwrap_or_default(),
            date: normalize_date(&req.date)?,
            created_at: now,
            updated_at: now,
        };
        validate_bill(&dao, &mut bill, None)?;

        let mut accounts = dao.all::<Account>()?;
        apply_and_save(&dao, &bill, &mut accounts, BalanceOperation::Apply)?;
        bill.id = dao.add(bill.clone())?;
        Ok(bill)
    });

    match result {
        Ok(bill) => bill_response(&dao, bill),
        Err(e) => e.into_response("Failed to create bill"),
    }
}

// 4.4 更新账单
pub async fn handle_update_bill(
    path: web::Path<i32>,
    req: web::Json<UpdateBillRequest>,
    user: User,
) -> impl Responder {
    let bill_id = path.into_inner();
    let dao = match open_dao(&user) {
        Ok(dao) => dao,
        Err(resp) => return resp,
    };

    let result = dao.transaction(|| -> Result<Bill, BillError> {
        let original = dao.get::<Bill>(bill_id)?.ok_or(BillError::NotFound)?;

        let mut updated = original.clone();
        updated.updated_at = Calendar::now().timestamp() as i32;
        if let Some(bill_type) = &req.bill_type {
            updated.bill_type = bill_type.clone();
        }
        if let Some(amount) = req.amount {
            updated.amount = amount;
        }
        // 客户端传 0 表示未选择，视为清空
        if let Some(category_id) = req.category_id {
            updated.category_id = optional_id(Some(category_id));
        }
        if let Some(account_id) = req.account_id {
            updated.account_id = account_id;
        }
        if let Some(target_account_id) = req.target_account_id {
            updated.target_account_id = optional_id(Some(target_account_id));
        }
        if let Some(description) = &req.description {
            updated.description = description.clone();
        }
        if let Some(date) = &req.date {
            updated.date = normalize_date(date)?;
        }
        validate_bill(&dao, &mut updated, original.category_id)?;

        let affects_balance = updated.bill_type != original.bill_type
            || updated.amount != original.amount
            || updated.account_id != original.account_id
            || updated.target_account_id != original.target_account_id;
        if affects_balance {
            let mut accounts = dao.all::<Account>()?;
            apply_and_save(&dao, &original, &mut accounts, BalanceOperation::Revert)?;
            apply_and_save(&dao, &updated, &mut accounts, BalanceOperation::Apply)?;
        }
        dao.set(updated.clone())?;
        Ok(updated)
    });

    match result {
        Ok(bill) => bill_response(&dao, bill),
        Err(e) => e.into_response("Failed to update bill"),
    }
}

/// 回滚账单对余额的影响并删除账单（在一个事务中完成）
fn delete_bill(dao: &UserDao, bill_id: i32) -> Result<(), BillError> {
    dao.transaction(|| {
        let bill = dao.get::<Bill>(bill_id)?.ok_or(BillError::NotFound)?;
        let mut accounts = dao.all::<Account>()?;
        apply_and_save(dao, &bill, &mut accounts, BalanceOperation::Revert)?;
        dao.delete(bill)?;
        Ok(())
    })
}

// 4.5 删除账单
pub async fn handle_delete_bill(path: web::Path<i32>, user: User) -> impl Responder {
    let dao = match open_dao(&user) {
        Ok(dao) => dao,
        Err(resp) => return resp,
    };
    match delete_bill(&dao, path.into_inner()) {
        Ok(()) => HttpResponse::Ok().json(JsonResult::<()>::default()),
        Err(e) => e.into_response("Failed to delete bill"),
    }
}

// 4.6 批量删除账单
pub async fn handle_batch_delete_bills(
    req: web::Json<BatchDeleteRequest>,
    user: User,
) -> impl Responder {
    let dao = match open_dao(&user) {
        Ok(dao) => dao,
        Err(resp) => return resp,
    };

    let mut deleted_count = 0;
    let mut failed_bills = Vec::new();
    for bill_id in &req.ids {
        match delete_bill(&dao, *bill_id) {
            Ok(()) => deleted_count += 1,
            Err(BillError::NotFound) => {}
            Err(e) => {
                log::log_err(&format!("Failed to delete bill {}: {:?}", bill_id, e));
                failed_bills.push(*bill_id);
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

/// 查询账单并构建响应
fn search_responses(
    dao: &UserDao,
    search: &mut Search,
    accounts: &[Account],
    categories: &[Category],
) -> Result<Vec<BillResponse>, Error> {
    Ok(dao
        .search::<Bill>(search)?
        .into_iter()
        .map(|bill| build_bill_response(bill, accounts, categories))
        .collect())
}

// 4.7 获取金额最大的支出和收入账单
pub async fn handle_top_bills(
    query: web::Query<HashMap<String, String>>,
    user: User,
) -> impl Responder {
    let limit = query
        .get("limit")
        .and_then(|l| l.parse::<isize>().ok())
        .unwrap_or(5)
        .clamp(1, 50);

    let dao = match open_dao(&user) {
        Ok(dao) => dao,
        Err(resp) => return resp,
    };
    let accounts = dao.all::<Account>().unwrap_or_default();
    let categories = dao.all::<Category>().unwrap_or_default();

    let top = |bill_type: &str| -> Result<Vec<BillResponse>, Error> {
        let mut search = build_search(&query, &dao)?;
        search.start = 0;
        search.limit = limit;
        search.sort.insert(0, "amount", true);
        search.matcher.and("bill_type", Operator::Eq, bill_type);
        search_responses(&dao, &mut search, &accounts, &categories)
    };

    match (top("expense"), top("income")) {
        (Ok(expense), Ok(income)) => {
            HttpResponse::Ok().json(JsonResult::success(TopBillResponse { expense, income }))
        }
        (Err(e), _) | (_, Err(e)) => internal_error("Database error", e),
    }
}

// 4.8 搜索账单
pub async fn handle_search_bills(
    query: web::Query<HashMap<String, String>>,
    user: User,
) -> impl Responder {
    let dao = match open_dao(&user) {
        Ok(dao) => dao,
        Err(resp) => return resp,
    };
    let mut search = match build_search(&query, &dao) {
        Ok(search) => search,
        Err(e) => return internal_error("Database error", e),
    };

    let bills = match dao.search::<Bill>(&mut search) {
        Ok(bills) => bills,
        Err(e) => return internal_error("Database error", e),
    };

    let accounts = dao.all::<Account>().unwrap_or_default();
    let categories = dao.all::<Category>().unwrap_or_default();

    let sum = |bill_type: &str| -> f64 {
        bills
            .iter()
            .filter(|b| b.bill_type == bill_type)
            .map(|b| b.amount)
            .sum()
    };
    let stats = SearchStats {
        total: search.total,
        total_expense: sum("expense"),
        total_income: sum("income"),
    };

    let bills = bills
        .into_iter()
        .map(|bill| build_bill_response(bill, &accounts, &categories))
        .collect();
    HttpResponse::Ok().json(JsonResult::success(SearchStatsResponse { bills, stats }))
}
