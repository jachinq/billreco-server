// 账户相关接口
#![allow(dead_code, unused_variables)]

use actix_web::{HttpResponse, Responder, web};
use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::{
    JsonResult,
    model::{Account, User},
};
use lib_sql::{sources::Dao, traits::CommInterface};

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
            created_at: chrono::DateTime::from_timestamp(account.created_at as i64, 0)
                .unwrap_or_else(|| Utc::now())
                .format("%Y-%m-%dT%H:%M:%SZ")
                .to_string(),
            updated_at: chrono::DateTime::from_timestamp(account.updated_at as i64, 0)
                .unwrap_or_else(|| Utc::now())
                .format("%Y-%m-%dT%H:%M:%SZ")
                .to_string(),
        }
    }
}

// 2.1 获取账户列表
pub async fn handle_list_accounts(user: User) -> impl Responder {
    // 验证用户身份
    let user_id = user.id;

    let dao = match Dao::new() {
        Ok(dao) => dao,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    match dao.list_all::<Account>() {
        Ok(accounts) => {
            // 只返回当前用户的账户
            let user_accounts: Vec<AccountResponse> = accounts
                .into_iter()
                .filter(|account| account.user_id == user_id)
                .map(AccountResponse::from)
                .collect();
            HttpResponse::Ok().json(JsonResult::success(user_accounts))
        }
        Err(e) => HttpResponse::InternalServerError()
            .json(JsonResult::<()>::error(&format!("Database error: {:?}", e))),
    }
}

// 2.2 获取账户详情
pub async fn handle_get_account(path: web::Path<i32>) -> impl Responder {
    let account_id = path.into_inner();

    let dao = match Dao::new() {
        Ok(dao) => dao,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    match dao.list_all::<Account>() {
        Ok(accounts) => {
            if let Some(account) = accounts.iter().find(|a| a.id == account_id) {
                let account_response = AccountResponse::from(account.clone());
                HttpResponse::Ok().json(JsonResult::success(account_response))
            } else {
                HttpResponse::NotFound().json(JsonResult::<()>::error("Account not found"))
            }
        }
        Err(e) => HttpResponse::InternalServerError()
            .json(JsonResult::<()>::error(&format!("Database error: {:?}", e))),
    }
}

// 2.3 创建账户
pub async fn handle_create_account(
    req: web::Json<CreateAccountRequest>,
    user: User,
) -> impl Responder {
    let dao = match Dao::new() {
        Ok(dao) => dao,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    let now = Utc::now().timestamp() as i32;
    let new_account = Account {
        id: 0, // 数据库会自动生成
        user_id: user.id,
        name: req.name.clone(),
        account_type: req.account_type.clone(),
        balance: req.balance,
        color: req.color.clone(),
        description: req.description.clone().unwrap_or_default(),
        created_at: now,
        updated_at: now,
    };

    match dao.add(new_account.clone()) {
        Ok(_) => {
            // 获取新创建的账户
            if let Ok(accounts) = dao.list_all::<Account>() {
                if let Some(account) = accounts
                    .iter()
                    .find(|a| a.name == req.name && a.user_id == 1)
                {
                    let account_response = AccountResponse::from(account.clone());
                    return HttpResponse::Ok().json(JsonResult::success(account_response));
                }
            }

            // 如果找不到新创建的账户，返回基本信息
            let account_response = AccountResponse::from(new_account);
            HttpResponse::Ok().json(JsonResult::success(account_response))
        }
        Err(e) => HttpResponse::InternalServerError().json(JsonResult::<()>::error(&format!(
            "Failed to create account: {:?}",
            e
        ))),
    }
}

// 2.4 更新账户
pub async fn handle_update_account(
    path: web::Path<i32>,
    req: web::Json<UpdateAccountRequest>,
    user: User,
) -> impl Responder {
    let account_id = path.into_inner();

    let dao = match Dao::new() {
        Ok(dao) => dao,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    // 获取现有账户
    let accounts = match dao.list_all::<Account>() {
        Ok(accounts) => accounts,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    let account = accounts.iter().find(|a| a.id == account_id);
    if account.is_none() {
        return HttpResponse::NotFound().json(JsonResult::<()>::error("Account not found"));
    }

    let mut updated_account = account.unwrap().clone();
    updated_account.updated_at = Utc::now().timestamp() as i32;
    updated_account.user_id = user.id;

    // 更新字段
    if let Some(name) = &req.name {
        updated_account.name = name.clone();
    }
    if let Some(account_type) = &req.account_type {
        updated_account.account_type = account_type.clone();
    }
    if let Some(balance) = req.balance {
        updated_account.balance = balance;
    }
    if let Some(color) = &req.color {
        updated_account.color = color.clone();
    }
    if let Some(description) = &req.description {
        updated_account.description = description.clone();
    }

    match dao.set(updated_account.clone()) {
        Ok(_) => {
            let account_response = AccountResponse::from(updated_account);
            HttpResponse::Ok().json(JsonResult::success(account_response))
        }
        Err(e) => HttpResponse::InternalServerError().json(JsonResult::<()>::error(&format!(
            "Failed to update account: {:?}",
            e
        ))),
    }
}

// 2.5 删除账户
pub async fn handle_delete_account(path: web::Path<i32>, user: User) -> impl Responder {
    let account_id = path.into_inner();

    let dao = match Dao::new() {
        Ok(dao) => dao,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    // 获取现有账户
    let accounts = match dao.list_all::<Account>() {
        Ok(accounts) => accounts,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    let account = accounts
        .iter()
        .find(|a| a.id == account_id && a.user_id == user.id);
    if account.is_none() {
        return HttpResponse::NotFound().json(JsonResult::<()>::error("Account not found"));
    }

    match dao.delete(account.unwrap().clone()) {
        Ok(_) => HttpResponse::Ok().json(JsonResult::<()>::default()),
        Err(e) => HttpResponse::InternalServerError().json(JsonResult::<()>::error(&format!(
            "Failed to delete account: {:?}",
            e
        ))),
    }
}

// 2.6 获取账户余额
pub async fn handle_get_account_balance(path: web::Path<i32>, user: User) -> impl Responder {
    let account_id = path.into_inner();

    let dao = match Dao::new() {
        Ok(dao) => dao,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    match dao.list_all::<Account>() {
        Ok(accounts) => {
            if let Some(account) = accounts
                .iter()
                .find(|a| a.id == account_id && a.user_id == user.id)
            {
                let response = BalanceResponse {
                    balance: account.balance,
                };
                HttpResponse::Ok().json(JsonResult::success(response))
            } else {
                HttpResponse::NotFound().json(JsonResult::<()>::error("Account not found"))
            }
        }
        Err(e) => HttpResponse::InternalServerError()
            .json(JsonResult::<()>::error(&format!("Database error: {:?}", e))),
    }
}

// 2.7 获取所有账户总资产
pub async fn handle_get_total_assets(user: User) -> impl Responder {
    let dao = match Dao::new() {
        Ok(dao) => dao,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    match dao.list_all::<Account>() {
        Ok(accounts) => {
            let accounts = accounts
                .iter()
                .filter(|a| a.user_id == user.id)
                .collect::<Vec<_>>();
            let total = accounts.iter().map(|a| a.balance).sum();
            let account_responses = accounts
                .into_iter()
                .map(|a| AccountResponse::from(a.clone()))
                .collect::<Vec<_>>();

            let response = AssetsResponse {
                total,
                accounts: account_responses,
            };
            HttpResponse::Ok().json(JsonResult::success(response))
        }
        Err(e) => HttpResponse::InternalServerError()
            .json(JsonResult::<()>::error(&format!("Database error: {:?}", e))),
    }
}
