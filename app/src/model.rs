use lib_sql::{sources::Dao, traits::Table};
use serde::{Deserialize, Serialize};

// 定义 init_table 函数，用于初始化数据库表
pub fn init_table() -> Result<(), lib_sql::traits::Error> {
    init_table_user()?;
    Ok(())
}

// 定义 User 结构体
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct User {
    pub id: i32,
    pub username: String,
    pub password: String,
    pub email: String,
    pub created_at: i32,
}

// 实现 Table 特征，实现 User 表的相关操作
impl Table for User {
    fn id() -> &'static str {
        "id"
    }

    fn columns() -> Vec<&'static str> {
        vec!["id", "username", "password", "email", "created_at"]
    }

    fn id_value(&self) -> String {
        self.id.to_string()
    }

    fn table_name() -> &'static str {
        "users"
    }

    fn from_json_object(v: &lib_json::object::JsonObject) -> Result<Self, lib_sql::traits::Error> {
        let mut user = Self::default();
        user.id = v.get_i32("id").unwrap();
        user.username = v.get_str("username").unwrap().to_string();
        user.password = v.get_str("password").unwrap().to_string();
        user.email = v.get_str("email").unwrap().to_string();
        user.created_at = v.get_i32("created_at").unwrap();
        Ok(user)
    }

    fn to_json_object(&self) -> Result<lib_json::object::JsonObject, lib_sql::traits::Error> {
        let mut obj = lib_json::object::JsonObject::new();
        obj.set_i32("id", self.id);
        obj.set_str("username", &self.username);
        obj.set_str("password", &self.password);
        obj.set_str("email", &self.email);
        obj.set_i32("created_at", self.created_at);
        Ok(obj)
    }
}

// 创建用户表
fn init_table_user() -> Result<(), lib_sql::traits::Error> {
    let dao = Dao::new()?;
    let sql = r#"CREATE TABLE IF NOT EXISTS users (
            id INTEGER PRIMARY KEY,
            username TEXT NOT NULL,
            password TEXT NOT NULL,
            email TEXT NOT NULL,
            created_at INTEGER NOT NULL
        )"#;
    dao.create_table(sql)
}
