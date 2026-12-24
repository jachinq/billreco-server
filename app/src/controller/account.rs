// 账户相关接口

use actix_web::{HttpResponse, Responder, web};
use lib_date::Calendar;
use serde::{Deserialize, Serialize};

use crate::{
    JsonResult,
    controller::{bad_request, internal_error, not_found},
    model::{Account, Bill, User},
    utils::auth_db::UserDao,
};
use lib_sql::utils::{Matcher, Operator, Search};

// 创建账户请求结构体
#[derive(Debug, Deserialize)]
pub struct CreateAccountRequest {
    pub name: String,
    pub account_type: String, // bank, cash, credit, alipay, wechat, other
    pub balance: f64,
    pub color: String,
    pub description: Option<String>,
}

// 更新账户请求结构体
#[derive(Debug, Deserialize)]
pub struct UpdateAccountRequest {
    pub name: Option<String>,
    pub account_type: Option<String>,
    pub balance: Option<f64>,
    pub color: Option<String>,
    pub description: Option<String>,
}

// 账户响应结构体
#[derive(Debug, Serialize, Clone)]
pub struct AccountResponse {
    pub id: i32,
    pub name: String,
    pub account_type: String,
    pub balance: f64,
    pub color: String,
    pub description: String,
    pub created_at: String,
    pub updated_at: String,
}

// 账户余额响应结构体
#[derive(Debug, Serialize)]
pub struct BalanceResponse {
    pub balance: f64,
}

// 总资产响应结构体
#[derive(Debug, Serialize)]
pub struct AssetsResponse {
    pub total: f64,
    pub accounts: Vec<AccountResponse>,
}

impl From<Account> for AccountResponse {
    fn from(account: Account) -> Self {
        AccountResponse {
            id: account.id,
            name: account.name,
            account_type: account.account_type,
            balance: account.balance,
            color: account.color,
            description: account.description,
            created_at: Calendar::from_timestamp(account.created_at as i64).format_datetime(),
            updated_at: Calendar::from_timestamp(account.updated_at as i64).format_datetime(),
        }
    }
}

fn open_dao(user: &User) -> Result<UserDao, HttpResponse> {
    UserDao::new(user.id).map_err(|e| internal_error("Database error", e))
}

/// 获取当前用户的指定账户
fn load_account(dao: &UserDao, account_id: i32) -> Result<Account, HttpResponse> {
    match dao.get::<Account>(account_id) {
        Ok(Some(account)) => Ok(account),
        Ok(None) => Err(not_found("Account not found")),
        Err(e) => Err(internal_error("Database error", e)),
    }
}

// 2.1 获取账户列表
pub async fn handle_list_accounts(user: User) -> impl Responder {
    let dao = match open_dao(&user) {
        Ok(dao) => dao,
        Err(resp) => return resp,
    };
    match dao.all::<Account>() {
        Ok(accounts) => HttpResponse::Ok().json(JsonResult::success(
            accounts
                .into_iter()
                .map(AccountResponse::from)
                .collect::<Vec<_>>(),
        )),
        Err(e) => internal_error("Database error", e),
    }
}

// 2.2 获取账户详情
pub async fn handle_get_account(path: web::Path<i32>, user: User) -> impl Responder {
    let dao = match open_dao(&user) {
        Ok(dao) => dao,
        Err(resp) => return resp,
    };
    match load_account(&dao, path.into_inner()) {
        Ok(account) => HttpResponse::Ok().json(JsonResult::success(AccountResponse::from(account))),
        Err(resp) => resp,
    }
}

// 2.3 创建账户
pub async fn handle_create_account(
    req: web::Json<CreateAccountRequest>,
    user: User,
) -> impl Responder {
    if req.name.trim().is_empty() {
        return bad_request("Account name is required");
    }
    if !req.balance.is_finite() {
        return bad_request("Invalid balance");
    }
    let dao = match open_dao(&user) {
        Ok(dao) => dao,
        Err(resp) => return resp,
    };

    let now = Calendar::now().timestamp() as i32;
    let mut new_account = Account {
        id: 0,
        user_id: user.id,
        name: req.name.trim().to_string(),
        account_type: req.account_type.clone(),
        balance: req.balance,
        color: req.color.clone(),
        description: req.description.clone().unwrap_or_default(),
        created_at: now,
        updated_at: now,
    };

    match dao.add(new_account.clone()) {
        Ok(id) => {
            new_account.id = id;
            HttpResponse::Ok().json(JsonResult::success(AccountResponse::from(new_account)))
        }
        Err(e) => internal_error("Failed to create account", e),
    }
}

// 2.4 更新账户
pub async fn handle_update_account(
    path: web::Path<i32>,
    req: web::Json<UpdateAccountRequest>,
    user: User,
) -> impl Responder {
    let dao = match open_dao(&user) {
        Ok(dao) => dao,
        Err(resp) => return resp,
    };
    let mut account = match load_account(&dao, path.into_inner()) {
        Ok(account) => account,
        Err(resp) => return resp,
    };

    if let Some(name) = &req.name {
        if name.trim().is_empty() {
            return bad_request("Account name cannot be empty");
        }
        account.name = name.trim().to_string();
    }
    if let Some(account_type) = &req.account_type {
        account.account_type = account_type.clone();
    }
    if let Some(balance) = req.balance {
        if !balance.is_finite() {
            return bad_request("Invalid balance");
        }
        account.balance = balance;
    }
    if let Some(color) = &req.color {
        account.color = color.clone();
    }
    if let Some(description) = &req.description {
        account.description = description.clone();
    }
    account.updated_at = Calendar::now().timestamp() as i32;

    match dao.set(account.clone()) {
        Ok(_) => HttpResponse::Ok().json(JsonResult::success(AccountResponse::from(account))),
        Err(e) => internal_error("Failed to update account", e),
    }
}

// 2.5 删除账户
pub async fn handle_delete_account(path: web::Path<i32>, user: User) -> impl Responder {
    let dao = match open_dao(&user) {
        Ok(dao) => dao,
        Err(resp) => return resp,
    };
    let account = match load_account(&dao, path.into_inner()) {
        Ok(account) => account,
        Err(resp) => return resp,
    };

    // 仍有关联账单时拒绝删除，避免产生无法再修改/删除的孤儿账单。
    // 检查与删除放在同一事务中，防止并发创建账单
    let result = dao.transaction(|| -> Result<Result<(), i64>, lib_sql::traits::Error> {
        let mut search = Search::new();
        let mut related = Matcher::new();
        related.or("account_id", Operator::Eq, account.id);
        related.or("target_account_id", Operator::Eq, account.id);
        search.matcher.and_matcher(related);
        search.start = 0;
        search.limit = 1;
        dao.search::<Bill>(&mut search)?;
        if search.total > 0 {
            return Ok(Err(search.total));
        }
        dao.delete(account)?;
        Ok(Ok(()))
    });

    match result {
        Ok(Ok(())) => HttpResponse::Ok().json(JsonResult::<()>::default()),
        Ok(Err(count)) => bad_request(&format!(
            "该账户仍有 {} 条关联账单，请先删除或转移这些账单",
            count
        )),
        Err(e) => internal_error("Failed to delete account", e),
    }
}

// 2.6 获取账户余额
pub async fn handle_get_account_balance(path: web::Path<i32>, user: User) -> impl Responder {
    let dao = match open_dao(&user) {
        Ok(dao) => dao,
        Err(resp) => return resp,
    };
    match load_account(&dao, path.into_inner()) {
        Ok(account) => HttpResponse::Ok().json(JsonResult::success(BalanceResponse {
            balance: account.balance,
        })),
        Err(resp) => resp,
    }
}

// 2.7 获取所有账户总资产
pub async fn handle_get_total_assets(user: User) -> impl Responder {
    let dao = match open_dao(&user) {
        Ok(dao) => dao,
        Err(resp) => return resp,
    };
    match dao.all::<Account>() {
        Ok(accounts) => {
            let total = accounts.iter().map(|a| a.balance).sum();
            let accounts = accounts.into_iter().map(AccountResponse::from).collect();
            HttpResponse::Ok().json(JsonResult::success(AssetsResponse { total, accounts }))
        }
        Err(e) => internal_error("Database error", e),
    }
}
