use actix_web::{HttpRequest, HttpResponse, Result};
use chrono::Utc;

use crate::{JsonResult, model::User};
use lib_sql::{sources::Dao, traits::CommInterface};

/// 认证检查函数
/// 返回 Ok(user_id) 表示认证成功，Err(response) 表示认证失败
pub fn check_auth(req: &HttpRequest) -> Result<i32, HttpResponse> {
    // 从 header 中获取 token
    let auth_header = match req.headers().get("authorization") {
        Some(header) => header,
        None => {
            return Err(HttpResponse::Unauthorized()
                .json(JsonResult::<()>::error("Missing Authorization header")));
        }
    };

    let auth_str = match auth_header.to_str() {
        Ok(str) => str,
        Err(_) => {
            return Err(HttpResponse::Unauthorized()
                .json(JsonResult::<()>::error("Invalid Authorization header")));
        }
    };

    // 检查是否以 "Bearer " 开头
    if !auth_str.starts_with("Bearer ") {
        return Err(HttpResponse::Unauthorized()
            .json(JsonResult::<()>::error("Invalid Authorization format")));
    }

    // 提取 token
    let token = auth_str.strip_prefix("Bearer ").unwrap();

    // 验证 token
    match verify_token(token) {
        Ok(user_id) => Ok(user_id),
        Err(error_msg) => {
            println!("!!######@@@@@ msg={}", error_msg);
            Err(HttpResponse::Unauthorized().json(JsonResult::<()>::error(&error_msg)))
        }
    }
}

/// Token 验证函数
fn verify_token(token: &str) -> Result<i32, String> {
    let token = token.replace("\"", ""); // 去除引号
    // 验证 token 格式（应该是 user_id-timestamp 格式）
    let parts: Vec<&str> = token.split('-').collect();
    if parts.len() != 2 {
        return Err(format!("Invalid token format, token={}", token));
    }

    // 解析用户 ID
    let user_id = match parts[0].parse::<i32>() {
        Ok(id) => id,
        Err(_) => return Err(format!("Invalid user ID in token, token={}, part0={}", token, parts[0])),
    };

    // 解析时间戳
    let timestamp = match parts[1].parse::<i64>() {
        Ok(ts) => ts,
        Err(_) => return Err(format!("Invalid timestamp in token, token={}, part1={}", token, parts[1])),
    };

    // 检查 token 是否过期（这里设置24小时过期）
    let current_timestamp = Utc::now().timestamp();
    let token_age = current_timestamp - timestamp;
    if token_age > 24 * 60 * 60 {
        // 24小时
        return Err("Token expired".to_string());
    }

    // 验证用户是否存在
    let dao = match Dao::new() {
        Ok(dao) => dao,
        Err(_) => return Err("Database error".to_string()),
    };

    let users = match dao.list_all::<User>() {
        Ok(users) => users,
        Err(_) => return Err("Database error".to_string()),
    };

    let user = users.iter().find(|u| u.id == user_id);
    if user.is_none() {
        return Err("Invalid user".to_string());
    }

    Ok(user_id)
}

/// 认证宏，用于在处理函数中快速添加认证检查
/// 使用方式：
/// ```
/// pub async fn handle_protected_route(req: HttpRequest) -> impl Responder {
///     let user_id = require_auth!(req);
///     // ... 处理逻辑
/// }
/// ```
#[macro_export]
macro_rules! require_auth {
    ($req:expr) => {
        match crate::middleware::auth::check_auth(&$req) {
            Ok(user_id) => user_id,
            Err(response) => return response,
        }
    };
}
