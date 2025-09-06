use actix_web::{HttpRequest, HttpResponse};
use chrono::Utc;
use crate::{middleware::check_auth, model::User, JsonResult};

/// 从请求中获取当前用户 ID
/// 这个函数使用认证检查函数来验证 token 并获取用户 ID
pub fn get_current_user_id(req: &HttpRequest) -> Result<i32, HttpResponse> {
    check_auth(req)
}

/// 检查用户是否有权限访问资源
/// 通常用于验证用户只能访问自己的资源
pub fn check_user_permission(req: &HttpRequest, resource_user_id: i32) -> Result<(), HttpResponse> {
    let current_user_id = get_current_user_id(req)?;
    
    if current_user_id != resource_user_id {
        return Err(HttpResponse::Forbidden()
            .json(JsonResult::<()>::error("Access denied")));
    }
    
    Ok(())
}


// 简单的密码加密函数（实际项目中应使用更安全的加密方法）
pub fn hash_password(password: &str) -> String {
    // 这里使用简单的加密，实际应使用 bcrypt 等安全的哈希函数
    format!("{:x}", md5::compute(password.as_bytes()))
}

// 验证密码
pub fn verify_password(password: &str, hash: &str) -> bool {
    hash_password(password) == hash
}

// 生成 Token（简单实现，实际项目中应使用 JWT）
pub fn generate_token(user_id: i32) -> String {
    format!("{}-{}", user_id, Utc::now().timestamp())
}

// 初始化用户
pub fn init_user() -> User {
    User {
        id: 1,
        username: "demo".to_string(),
        password: hash_password("demo123"),
        email: "".to_string(),
        created_at: Utc::now().timestamp() as i32,
    }
}
