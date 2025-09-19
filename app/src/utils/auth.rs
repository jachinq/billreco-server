use crate::model::User;
use lib_date::Calendar;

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
    format!("{}-{}", user_id, Calendar::now().timestamp())
}

// 初始化用户
pub fn init_user() -> User {
    User {
        id: 1,
        username: "demo".to_string(),
        password: hash_password("demo123"),
        email: "".to_string(),
        created_at: Calendar::now().timestamp() as i32,
    }
}
