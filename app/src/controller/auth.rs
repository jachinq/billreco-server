// 用户相关接口

use actix_web::{HttpRequest, HttpResponse, Responder, web};
use lib_date::Calendar;
use serde::{Deserialize, Serialize};

use crate::{
    JsonResult,
    controller::{bad_request, internal_error, not_found},
    middleware::auth::{EXPIRE_SECS, bearer_token, jwt},
    model::User,
    utils::auth::*,
};
use lib_sql::{
    SqliteConnection,
    sources::Dao,
    traits::{CommInterface, Error},
    utils::{Operator, Search},
};

/// 密码最小长度
const MIN_PASSWORD_LEN: usize = 6;

// 登录请求结构体
#[derive(Debug, Deserialize)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
    #[serde(default)]
    pub remember: bool,
}

// 注册请求结构体
#[derive(Debug, Deserialize)]
pub struct RegisterRequest {
    pub username: String,
    pub email: String,
    pub password: String,
    pub confirm_password: String,
}

// 修改密码请求结构体
#[derive(Debug, Deserialize)]
pub struct ChangePasswordRequest {
    pub old_password: String,
    pub new_password: String,
}

// 重置密码请求结构体
#[derive(Debug, Deserialize)]
pub struct ResetPasswordRequest {
    #[allow(dead_code)]
    pub email: String,
}

// 登录响应结构体
#[derive(Debug, Serialize)]
pub struct LoginResponse {
    pub user: UserResponse,
    pub token: String,
}

// 用户响应结构体（不包含密码）
#[derive(Debug, Serialize, Clone)]
pub struct UserResponse {
    pub id: i32,
    pub username: String,
    pub email: String,
    pub avatar: Option<String>,
    pub created_at: String,
}

// Token 响应结构体
#[derive(Debug, Serialize)]
pub struct TokenResponse {
    pub token: String,
}

impl From<User> for UserResponse {
    fn from(user: User) -> Self {
        UserResponse {
            id: user.id,
            username: user.username,
            email: user.email,
            avatar: None,
            created_at: Calendar::from_timestamp(user.created_at as i64).format_datetime(),
        }
    }
}

/// 按字段查找单个用户
fn find_user(dao: &Dao<SqliteConnection>, key: &str, value: impl lib_sql::utils::IntoValue) -> Result<Option<User>, Error> {
    let mut search = Search::new();
    search.matcher.and(key, Operator::Eq, value);
    search.start = 0;
    search.limit = 1;
    Ok(dao.list::<User>(&mut search)?.into_iter().next())
}

fn issue_token(user_id: i32, remember: bool) -> Result<String, HttpResponse> {
    jwt()
        .issue(user_id, remember, Calendar::now().timestamp())
        .map_err(|e| internal_error("Failed to issue token", e))
}

// 1.1 用户登录
pub async fn handle_login(req: web::Json<LoginRequest>) -> impl Responder {
    let dao = match Dao::new() {
        Ok(dao) => dao,
        Err(e) => return internal_error("Database error", e),
    };

    let user = match find_user(&dao, "username", req.username.trim()) {
        Ok(user) => user,
        Err(e) => return internal_error("Database error", e),
    };

    // 用户不存在与密码错误返回相同的信息，避免枚举用户名
    let invalid = || {
        HttpResponse::Unauthorized().json(JsonResult::<()>::error("Invalid username or password"))
    };
    let mut user = match user {
        Some(user) => user,
        None => return invalid(),
    };

    match verify_password(&req.password, &user.password) {
        PasswordCheck::Invalid => return invalid(),
        PasswordCheck::Valid => {}
        PasswordCheck::ValidNeedsRehash => {
            // 旧的 MD5 哈希，登录成功后升级为 argon2
            user.password = hash_password(&req.password);
            if let Err(e) = dao.set(user.clone()) {
                lib_log::log::log_err(&format!("upgrade password hash failed: {:?}", e));
            }
        }
    }

    let token = match issue_token(user.id, req.remember) {
        Ok(token) => token,
        Err(resp) => return resp,
    };
    HttpResponse::Ok().json(JsonResult::success(LoginResponse {
        user: UserResponse::from(user),
        token,
    }))
}

// 1.2 用户注册
pub async fn handle_register(req: web::Json<RegisterRequest>) -> impl Responder {
    let username = req.username.trim();
    let email = req.email.trim();
    if username.is_empty() {
        return bad_request("Username is required");
    }
    if req.password.chars().count() < MIN_PASSWORD_LEN {
        return bad_request("Password must be at least 6 characters");
    }
    if req.password != req.confirm_password {
        return bad_request("Passwords do not match");
    }

    let dao = match Dao::new() {
        Ok(dao) => dao,
        Err(e) => return internal_error("Database error", e),
    };

    let result = dao.transaction(|| -> Result<Result<User, HttpResponse>, Error> {
        if find_user(&dao, "username", username)?.is_some() {
            return Ok(Err(HttpResponse::Conflict()
                .json(JsonResult::<()>::error("Username already exists"))));
        }
        if !email.is_empty() && find_user(&dao, "email", email)?.is_some() {
            return Ok(Err(HttpResponse::Conflict()
                .json(JsonResult::<()>::error("Email already exists"))));
        }

        let mut new_user = User {
            id: 0,
            username: username.to_string(),
            password: hash_password(&req.password),
            email: email.to_string(),
            created_at: Calendar::now().timestamp() as i32,
        };
        dao.add(new_user.clone())?;
        new_user.id = dao.last_insert_id()? as i32;
        Ok(Ok(new_user))
    });

    let new_user = match result {
        Ok(Ok(user)) => user,
        Ok(Err(resp)) => return resp,
        Err(e) => return internal_error("Failed to create user", e),
    };

    let token = match issue_token(new_user.id, false) {
        Ok(token) => token,
        Err(resp) => return resp,
    };
    HttpResponse::Ok().json(JsonResult::success(LoginResponse {
        user: UserResponse::from(new_user),
        token,
    }))
}

// 1.3 获取当前用户信息
pub async fn handle_me(user: User) -> impl Responder {
    let dao = match Dao::new() {
        Ok(dao) => dao,
        Err(e) => return internal_error("Database error", e),
    };

    match find_user(&dao, "id", user.id) {
        Ok(Some(user)) => HttpResponse::Ok().json(JsonResult::success(UserResponse::from(user))),
        Ok(None) => not_found("User not found"),
        Err(e) => internal_error("Database error", e),
    }
}

// 1.4 用户登出
pub async fn handle_logout() -> impl Responder {
    // 无状态 JWT：由客户端丢弃 token
    HttpResponse::Ok().json(JsonResult::<()>::default())
}

// 1.5 刷新 Token
pub async fn handle_refresh(req: HttpRequest) -> impl Responder {
    let claims = match bearer_token(&req).map(|t| jwt().verify(t)) {
        Some(Ok(claims)) => claims,
        _ => {
            return HttpResponse::Unauthorized()
                .json(JsonResult::<()>::error("Invalid Authorization"));
        }
    };
    // 保持原 token 的有效期类型（普通 / 记住我）
    let remember = claims.exp - claims.iat > EXPIRE_SECS;
    match issue_token(claims.id, remember) {
        Ok(token) => HttpResponse::Ok().json(JsonResult::success(TokenResponse { token })),
        Err(resp) => resp,
    }
}

// 1.6 验证 Token
pub async fn handle_verify(req: HttpRequest) -> impl Responder {
    let token = match bearer_token(&req) {
        Some(token) => token,
        None => {
            return HttpResponse::Unauthorized()
                .json(JsonResult::<()>::error("Missing Authorization header"));
        }
    };
    let claims = match jwt().verify(token) {
        Ok(claims) => claims,
        Err(_) => {
            return HttpResponse::Unauthorized().json(JsonResult::<()>::error("Invalid token"));
        }
    };

    let dao = match Dao::new() {
        Ok(dao) => dao,
        Err(e) => return internal_error("Database error", e),
    };
    match find_user(&dao, "id", claims.id) {
        Ok(Some(_)) => HttpResponse::Ok().json(JsonResult::success(TokenResponse {
            token: token.to_string(),
        })),
        Ok(None) => HttpResponse::Unauthorized().json(JsonResult::<()>::error("Invalid user")),
        Err(e) => internal_error("Database error", e),
    }
}

// 1.7 修改密码
pub async fn handle_change_password(
    req: web::Json<ChangePasswordRequest>,
    user: User,
) -> impl Responder {
    if req.new_password.chars().count() < MIN_PASSWORD_LEN {
        return bad_request("Password must be at least 6 characters");
    }

    let dao = match Dao::new() {
        Ok(dao) => dao,
        Err(e) => return internal_error("Database error", e),
    };

    let mut stored = match find_user(&dao, "id", user.id) {
        Ok(Some(user)) => user,
        Ok(None) => return not_found("User not found"),
        Err(e) => return internal_error("Database error", e),
    };

    if verify_password(&req.old_password, &stored.password) == PasswordCheck::Invalid {
        return bad_request("旧密码不正确");
    }

    stored.password = hash_password(&req.new_password);
    match dao.set(stored) {
        Ok(_) => HttpResponse::Ok().json(JsonResult::<()>::default()),
        Err(e) => internal_error("Failed to update password", e),
    }
}

// 1.8 重置密码
pub async fn handle_reset_password(_req: web::Json<ResetPasswordRequest>) -> impl Responder {
    // 简单实现，只返回成功消息，实际应发送邮件等
    HttpResponse::Ok().json(JsonResult::<()>::default())
}
