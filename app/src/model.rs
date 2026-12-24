use lib_sql::{
    SqliteConnection,
    sources::Dao,
    traits::{CommInterface, Table},
    utils::{Operator, Search},
};
use serde::{Deserialize, Serialize};

use crate::utils::{
    auth::hash_password,
    money::{cents_to_yuan, legacy_yuan_to_cents},
};

pub fn init() -> Result<(), lib_sql::traits::Error> {
    let dao = Dao::new()?;
    init_table(&dao)?;
    crate::migration::run(&dao)?;
    init_data(&dao)?;
    Ok(())
}

// 定义 init_table 函数，用于初始化数据库表（初始版本的表结构，后续变更统一走 migration）
pub(crate) fn init_table(dao: &Dao<SqliteConnection>) -> Result<(), lib_sql::traits::Error> {
    dao.create_table(&init_table_user())?;
    dao.create_table(&init_table_account())?;
    dao.create_table(&init_table_asset_record())?;
    dao.create_table(&init_table_category())?;
    dao.create_table(&init_table_bill())?;
    dao.create_table(&init_table_template())?;
    for sql in init_indexes() {
        dao.create_table(sql)?;
    }
    Ok(())
}

// 常用查询的索引
fn init_indexes() -> [&'static str; 7] {
    [
        "CREATE INDEX IF NOT EXISTS idx_users_username ON users(username)",
        "CREATE INDEX IF NOT EXISTS idx_users_email ON users(email)",
        "CREATE INDEX IF NOT EXISTS idx_accounts_user ON accounts(user_id)",
        "CREATE INDEX IF NOT EXISTS idx_categories_user ON categories(user_id)",
        "CREATE INDEX IF NOT EXISTS idx_bills_user_date ON bills(user_id, date)",
        "CREATE INDEX IF NOT EXISTS idx_templates_user ON templates(user_id)",
        "CREATE INDEX IF NOT EXISTS idx_account_record_account_date ON account_record(account_id, date)",
    ]
}

// 定义 init_data 函数，用于初始化默认的用户
fn init_data(dao: &Dao<SqliteConnection>) -> Result<(), lib_sql::traits::Error> {
    let username = "demo";
    let mut search = Search::default();
    search.matcher.and("username", Operator::Eq, username);
    let users = dao.list::<User>(&mut search)?;
    if !users.is_empty() {
        return Ok(());
    }

    dao.add(User {
        id: 0,
        username: username.to_string(),
        password: hash_password("demo123"),
        email: String::new(),
        created_at: lib_date::Calendar::now().timestamp() as i32,
    })?;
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

    fn id_auto_increase() -> bool {
        true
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
        user.id = v.get_i32("id").unwrap_or(0);
        user.username = v.get_str("username").unwrap_or("").to_string();
        user.password = v.get_str("password").unwrap_or("").to_string();
        user.email = v.get_str("email").unwrap_or("").to_string();
        user.created_at = v.get_i32("created_at").unwrap_or(0);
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
fn init_table_user() -> String {
    r#"CREATE TABLE IF NOT EXISTS users (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            username TEXT NOT NULL,
            password TEXT NOT NULL,
            email TEXT NOT NULL,
            created_at INTEGER NOT NULL
        )"#
    .to_string()
}

// 定义 Account 结构体
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct Account {
    pub id: i32,
    pub user_id: i32,
    pub name: String,
    pub account_type: String, // bank, cash, credit, alipay, wechat, other
    /// 余额（分），只能经由账户流水变更
    pub balance_cents: i64,
    pub color: String,
    pub description: String,
    /// 0 正常，1 已归档（软删除）
    pub archived: i32,
    pub created_at: i32,
    pub updated_at: i32,
}

// 实现 Table 特征，实现 Account 表的相关操作
impl Table for Account {
    fn id() -> &'static str {
        "id"
    }

    fn id_auto_increase() -> bool {
        true
    }

    fn columns() -> Vec<&'static str> {
        vec![
            "id",
            "user_id",
            "name",
            "account_type",
            "balance",
            "balance_cents",
            "color",
            "description",
            "archived",
            "created_at",
            "updated_at",
        ]
    }

    fn id_value(&self) -> String {
        self.id.to_string()
    }

    fn table_name() -> &'static str {
        "accounts"
    }

    fn soft_delete_column() -> Option<&'static str> {
        Some("archived")
    }

    fn from_json_object(v: &lib_json::object::JsonObject) -> Result<Self, lib_sql::traits::Error> {
        let mut account = Self::default();
        account.id = v.get_i32("id").unwrap_or(0);
        account.user_id = v.get_i32("user_id").unwrap_or(0);
        account.name = v.get_str("name").unwrap_or("").to_string();
        account.account_type = v.get_str("account_type").unwrap_or("").to_string();
        account.balance_cents = v
            .get_i64("balance_cents")
            .unwrap_or_else(|| legacy_yuan_to_cents(v.get_f64("balance").unwrap_or(0.0)));
        account.color = v.get_str("color").unwrap_or("").to_string();
        account.description = v.get_str("description").unwrap_or("").to_string();
        account.archived = v.get_i32("archived").unwrap_or(0);
        account.created_at = v.get_i32("created_at").unwrap_or(0);
        account.updated_at = v.get_i32("updated_at").unwrap_or(0);
        Ok(account)
    }

    fn to_json_object(&self) -> Result<lib_json::object::JsonObject, lib_sql::traits::Error> {
        let mut obj = lib_json::object::JsonObject::new();
        obj.set_i32("id", self.id);
        obj.set_i32("user_id", self.user_id);
        obj.set_str("name", &self.name);
        obj.set_str("account_type", &self.account_type);
        // 旧的 REAL 列同步写入，保证回退到旧版本时数据仍然可用
        obj.set_f64("balance", cents_to_yuan(self.balance_cents));
        obj.set_i64("balance_cents", self.balance_cents);
        obj.set_str("color", &self.color);
        obj.set_str("description", &self.description);
        obj.set_i32("archived", self.archived);
        obj.set_i32("created_at", self.created_at);
        obj.set_i32("updated_at", self.updated_at);
        Ok(obj)
    }
}

// 创建账户表
fn init_table_account() -> String {
    r#"CREATE TABLE IF NOT EXISTS accounts (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            user_id INTEGER NOT NULL,
            name TEXT NOT NULL,
            account_type TEXT NOT NULL,
            balance REAL NOT NULL DEFAULT 0.0,
            color TEXT NOT NULL DEFAULT '#FF5722',
            description TEXT NOT NULL DEFAULT '',
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL
        )"#
    .to_string()
}

// 账户记录表：每个月记录一次资产
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct AccountRecord {
    pub id: i32,
    pub user_id: i32,
    pub account_id: i32,
    pub name: String,
    pub description: String,
    pub balance: f64,
    pub date: String,
    pub created_at: i32,
}

// 实现 Table 特征，实现 AssetRecord 表的相关操作
impl Table for AccountRecord {
    fn id() -> &'static str {
        "id"
    }

    fn id_auto_increase() -> bool {
        true
    }

    fn columns() -> Vec<&'static str> {
        vec![
            "id",
            "user_id",
            "account_id",
            "name",
            "description",
            "balance",
            "date",
            "created_at",
        ]
    }

    fn id_value(&self) -> String {
        self.id.to_string()
    }

    fn table_name() -> &'static str {
        "account_record"
    }

    fn from_json_object(v: &lib_json::object::JsonObject) -> Result<Self, lib_sql::traits::Error> {
        let mut record = Self::default();
        record.id = v.get_i32("id").unwrap_or(0);
        record.user_id = v.get_i32("user_id").unwrap_or(0);
        record.account_id = v.get_i32("account_id").unwrap_or(0);
        record.name = v.get_str("name").unwrap_or("").to_string();
        record.description = v.get_str("description").unwrap_or("").to_string();
        record.balance = v.get_f64("balance").unwrap_or(0.0);
        record.date = v.get_str("date").unwrap_or("").to_string();
        record.created_at = v.get_i32("created_at").unwrap_or(0);
        Ok(record)
    }

    fn to_json_object(&self) -> Result<lib_json::object::JsonObject, lib_sql::traits::Error> {
        let mut obj = lib_json::object::JsonObject::new();
        obj.set_i32("id", self.id);
        obj.set_i32("user_id", self.user_id);
        obj.set_i32("account_id", self.account_id);
        obj.set_str("name", &self.name);
        obj.set_str("description", &self.description);
        obj.set_f64("balance", self.balance);
        obj.set_str("date", &self.date);
        obj.set_i32("created_at", self.created_at);
        Ok(obj)
    }
}

// 创建资产记录表
fn init_table_asset_record() -> String {
    r#"CREATE TABLE IF NOT EXISTS account_record (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            user_id INTEGER NOT NULL,
            account_id INTEGER NOT NULL,
            name TEXT NOT NULL,
            description TEXT NOT NULL,
            balance REAL NOT NULL DEFAULT 0.0,
            date TEXT NOT NULL,
            created_at INTEGER NOT NULL
        )"#
    .to_string()
}

// 定义 Category 结构体
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct Category {
    pub id: i32,
    pub user_id: i32,
    pub name: String,
    pub category_type: String, // expense, income
    pub icon: String,
    pub color: String,
    pub parent_id: Option<i32>,
    pub sort: i32,
    pub created_at: i32,
    pub updated_at: i32,
}

// 实现 Table 特征，实现 Category 表的相关操作
impl Table for Category {
    fn id() -> &'static str {
        "id"
    }

    fn id_auto_increase() -> bool {
        true
    }

    fn columns() -> Vec<&'static str> {
        vec![
            "id",
            "user_id",
            "name",
            "category_type",
            "icon",
            "color",
            "parent_id",
            "sort",
            "created_at",
            "updated_at",
        ]
    }

    fn id_value(&self) -> String {
        self.id.to_string()
    }

    fn table_name() -> &'static str {
        "categories"
    }

    fn from_json_object(v: &lib_json::object::JsonObject) -> Result<Self, lib_sql::traits::Error> {
        let mut category = Self::default();
        category.id = v.get_i32("id").unwrap_or(0);
        category.user_id = v.get_i32("user_id").unwrap_or(0);
        category.name = v.get_str("name").unwrap_or("").to_string();
        category.category_type = v.get_str("category_type").unwrap_or("").to_string();
        category.icon = v.get_str("icon").unwrap_or("").to_string();
        category.color = v.get_str("color").unwrap_or("").to_string();
        category.parent_id = v.get_i32("parent_id");
        category.sort = v.get_i32("sort").unwrap_or(0);
        category.created_at = v.get_i32("created_at").unwrap_or(0);
        category.updated_at = v.get_i32("updated_at").unwrap_or(0);
        Ok(category)
    }

    fn to_json_object(&self) -> Result<lib_json::object::JsonObject, lib_sql::traits::Error> {
        let mut obj = lib_json::object::JsonObject::new();
        obj.set_i32("id", self.id);
        obj.set_i32("user_id", self.user_id);
        obj.set_str("name", &self.name);
        obj.set_str("category_type", &self.category_type);
        obj.set_str("icon", &self.icon);
        obj.set_str("color", &self.color);
        if let Some(parent_id) = self.parent_id {
            obj.set_i32("parent_id", parent_id);
        }
        obj.set_i32("sort", self.sort);
        obj.set_i32("created_at", self.created_at);
        obj.set_i32("updated_at", self.updated_at);
        Ok(obj)
    }
}

// 创建分类表
fn init_table_category() -> String {
    r#"CREATE TABLE IF NOT EXISTS categories (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            user_id INTEGER NOT NULL,
            name TEXT NOT NULL,
            category_type TEXT NOT NULL,
            icon TEXT NOT NULL DEFAULT '',
            color TEXT NOT NULL DEFAULT '#FF5722',
            parent_id INTEGER,
            sort INTEGER,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL
        )"#
    .to_string()
}

// 定义 Bill 结构体
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct Bill {
    pub id: i32,
    pub user_id: i32,
    pub bill_type: String, // expense, income, transfer
    /// 金额（分），始终为正数
    pub amount_cents: i64,
    pub category_id: Option<i32>,
    pub account_id: i32,
    pub target_account_id: Option<i32>,
    pub description: String,
    pub date: String, // YYYY-MM-DD HH:MM:SS
    /// 0 正常，1 已作废（软删除）
    pub status: i32,
    pub created_at: i32,
    pub updated_at: i32,
}

// 实现 Table 特征，实现 Bill 表的相关操作
impl Table for Bill {
    fn id() -> &'static str {
        "id"
    }

    fn id_auto_increase() -> bool {
        true
    }

    fn columns() -> Vec<&'static str> {
        vec![
            "id",
            "user_id",
            "bill_type",
            "amount",
            "amount_cents",
            "category_id",
            "account_id",
            "target_account_id",
            "description",
            "date",
            "status",
            "created_at",
            "updated_at",
        ]
    }

    fn id_value(&self) -> String {
        self.id.to_string()
    }

    fn table_name() -> &'static str {
        "bills"
    }

    fn soft_delete_column() -> Option<&'static str> {
        Some("status")
    }

    fn from_json_object(v: &lib_json::object::JsonObject) -> Result<Self, lib_sql::traits::Error> {
        let mut bill = Self::default();
        bill.id = v.get_i32("id").unwrap_or(0);
        bill.user_id = v.get_i32("user_id").unwrap_or(0);
        bill.bill_type = v.get_str("bill_type").unwrap_or("").to_string();
        bill.amount_cents = v
            .get_i64("amount_cents")
            .unwrap_or_else(|| legacy_yuan_to_cents(v.get_f64("amount").unwrap_or(0.0)));
        bill.status = v.get_i32("status").unwrap_or(0);
        bill.category_id = v.get_i32("category_id").filter(|&id| id > 0);
        bill.account_id = v.get_i32("account_id").unwrap_or(0);
        bill.target_account_id = v.get_i32("target_account_id").filter(|&id| id > 0);
        bill.description = v.get_str("description").unwrap_or("").to_string();
        bill.date = v.get_str("date").unwrap_or("").to_string();
        bill.created_at = v.get_i32("created_at").unwrap_or(0);
        bill.updated_at = v.get_i32("updated_at").unwrap_or(0);
        Ok(bill)
    }

    fn to_json_object(&self) -> Result<lib_json::object::JsonObject, lib_sql::traits::Error> {
        let mut obj = lib_json::object::JsonObject::new();
        obj.set_i32("id", self.id);
        obj.set_i32("user_id", self.user_id);
        obj.set_str("bill_type", &self.bill_type);
        // 旧的 REAL 列同步写入，保证回退到旧版本时数据仍然可用
        obj.set_f64("amount", cents_to_yuan(self.amount_cents));
        obj.set_i64("amount_cents", self.amount_cents);
        obj.set_i32("status", self.status);
        if let Some(category_id) = self.category_id {
            obj.set_i32("category_id", category_id);
        }
        obj.set_i32("account_id", self.account_id);
        if let Some(target_account_id) = self.target_account_id {
            obj.set_i32("target_account_id", target_account_id);
        }
        obj.set_str("description", &self.description);
        obj.set_str("date", &self.date);
        obj.set_i32("created_at", self.created_at);
        obj.set_i32("updated_at", self.updated_at);
        Ok(obj)
    }
}

// 创建账单表
fn init_table_bill() -> String {
    r#"CREATE TABLE IF NOT EXISTS bills (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            user_id INTEGER NOT NULL,
            bill_type TEXT NOT NULL,
            amount REAL NOT NULL,
            category_id INTEGER,
            account_id INTEGER NOT NULL,
            target_account_id INTEGER,
            description TEXT NOT NULL DEFAULT '',
            date TEXT NOT NULL,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL
        )"#
    .to_string()
}

// 定义 Template 结构体
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct Template {
    pub id: i32,
    pub user_id: i32,
    pub name: String,
    pub description: Option<String>,
    pub bill_type: String, // expense, income, transfer
    pub amount: Option<f64>,
    pub category_id: Option<i32>,
    pub account_id: Option<i32>,
    pub target_account_id: Option<i32>,
    pub created_at: i32,
    pub updated_at: i32,
}

// 实现 Table 特征，实现 Template 表的相关操作
impl Table for Template {
    fn id() -> &'static str {
        "id"
    }

    fn id_auto_increase() -> bool {
        true
    }

    fn columns() -> Vec<&'static str> {
        vec![
            "id",
            "user_id",
            "name",
            "description",
            "bill_type",
            "amount",
            "category_id",
            "account_id",
            "target_account_id",
            "created_at",
            "updated_at",
        ]
    }

    fn id_value(&self) -> String {
        self.id.to_string()
    }

    fn table_name() -> &'static str {
        "templates"
    }

    fn from_json_object(v: &lib_json::object::JsonObject) -> Result<Self, lib_sql::traits::Error> {
        let mut template = Self::default();
        template.id = v.get_i32("id").unwrap_or(0);
        template.user_id = v.get_i32("user_id").unwrap_or(0);
        template.name = v.get_str("name").unwrap_or("").to_string();
        template.description = v.get_str("description").map(|s| s.to_string());
        template.bill_type = v.get_str("bill_type").unwrap_or("").to_string();
        template.amount = v.get_f64("amount");
        template.category_id = v.get_i32("category_id");
        template.account_id = v.get_i32("account_id");
        template.target_account_id = v.get_i32("target_account_id");
        template.created_at = v.get_i32("created_at").unwrap_or(0);
        template.updated_at = v.get_i32("updated_at").unwrap_or(0);
        Ok(template)
    }

    fn to_json_object(&self) -> Result<lib_json::object::JsonObject, lib_sql::traits::Error> {
        let mut obj = lib_json::object::JsonObject::new();
        obj.set_i32("id", self.id);
        obj.set_i32("user_id", self.user_id);
        obj.set_str("name", &self.name);
        if let Some(ref description) = self.description {
            obj.set_str("description", description);
        }
        obj.set_str("bill_type", &self.bill_type);
        if let Some(amount) = self.amount {
            obj.set_f64("amount", amount);
        }
        if let Some(category_id) = self.category_id {
            obj.set_i32("category_id", category_id);
        }
        if let Some(account_id) = self.account_id {
            obj.set_i32("account_id", account_id);
        }
        if let Some(target_account_id) = self.target_account_id {
            obj.set_i32("target_account_id", target_account_id);
        }
        obj.set_i32("created_at", self.created_at);
        obj.set_i32("updated_at", self.updated_at);
        Ok(obj)
    }
}

// 创建模板表
fn init_table_template() -> String {
    r#"CREATE TABLE IF NOT EXISTS templates (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            user_id INTEGER NOT NULL,
            name TEXT NOT NULL,
            description TEXT,
            bill_type TEXT NOT NULL,
            amount REAL,
            category_id INTEGER,
            account_id INTEGER,
            target_account_id INTEGER,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL
        )"#
    .to_string()
}

/// 账户流水：每一次余额变动一条，只追加，不修改、不删除
#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq)]
pub struct AccountFlow {
    pub id: i32,
    pub user_id: i32,
    pub account_id: i32,
    /// 账户内操作序号，从 1 递增，形成流水链
    pub seq: i64,
    /// opening / bill / reversal / adjust / migration
    pub flow_type: String,
    /// 变动金额（分），正为增加，负为减少
    pub amount_cents: i64,
    pub balance_before_cents: i64,
    pub balance_after_cents: i64,
    pub bill_id: Option<i32>,
    /// 冲销的原流水 id（迁移前的账单没有原流水，为 None）
    pub reversal_of: Option<i32>,
    /// 业务日期 YYYY-MM-DD HH:MM:SS
    pub biz_date: String,
    /// normal / migration
    pub source: String,
    pub remark: String,
    pub created_at: i64,
}

impl Table for AccountFlow {
    fn id() -> &'static str {
        "id"
    }

    fn id_auto_increase() -> bool {
        true
    }

    fn columns() -> Vec<&'static str> {
        vec![
            "id",
            "user_id",
            "account_id",
            "seq",
            "flow_type",
            "amount_cents",
            "balance_before_cents",
            "balance_after_cents",
            "bill_id",
            "reversal_of",
            "biz_date",
            "source",
            "remark",
            "created_at",
        ]
    }

    fn id_value(&self) -> String {
        self.id.to_string()
    }

    fn table_name() -> &'static str {
        "account_flow"
    }

    fn from_json_object(v: &lib_json::object::JsonObject) -> Result<Self, lib_sql::traits::Error> {
        Ok(Self {
            id: v.get_i32("id").unwrap_or(0),
            user_id: v.get_i32("user_id").unwrap_or(0),
            account_id: v.get_i32("account_id").unwrap_or(0),
            seq: v.get_i64("seq").unwrap_or(0),
            flow_type: v.get_str("flow_type").unwrap_or("").to_string(),
            amount_cents: v.get_i64("amount_cents").unwrap_or(0),
            balance_before_cents: v.get_i64("balance_before_cents").unwrap_or(0),
            balance_after_cents: v.get_i64("balance_after_cents").unwrap_or(0),
            bill_id: v.get_i32("bill_id"),
            reversal_of: v.get_i32("reversal_of"),
            biz_date: v.get_str("biz_date").unwrap_or("").to_string(),
            source: v.get_str("source").unwrap_or("").to_string(),
            remark: v.get_str("remark").unwrap_or("").to_string(),
            created_at: v.get_i64("created_at").unwrap_or(0),
        })
    }

    fn to_json_object(&self) -> Result<lib_json::object::JsonObject, lib_sql::traits::Error> {
        let mut obj = lib_json::object::JsonObject::new();
        obj.set_i32("id", self.id);
        obj.set_i32("user_id", self.user_id);
        obj.set_i32("account_id", self.account_id);
        obj.set_i64("seq", self.seq);
        obj.set_str("flow_type", &self.flow_type);
        obj.set_i64("amount_cents", self.amount_cents);
        obj.set_i64("balance_before_cents", self.balance_before_cents);
        obj.set_i64("balance_after_cents", self.balance_after_cents);
        if let Some(bill_id) = self.bill_id {
            obj.set_i32("bill_id", bill_id);
        }
        if let Some(reversal_of) = self.reversal_of {
            obj.set_i32("reversal_of", reversal_of);
        }
        obj.set_str("biz_date", &self.biz_date);
        obj.set_str("source", &self.source);
        obj.set_str("remark", &self.remark);
        obj.set_i64("created_at", self.created_at);
        Ok(obj)
    }
}

/// 账单变更审计：update / void 保存变更前快照，create 保存创建后快照
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct BillRevision {
    pub id: i32,
    pub user_id: i32,
    pub bill_id: i32,
    /// create / update / void
    pub action: String,
    /// 账单快照（JSON）
    pub snapshot: String,
    pub created_at: i64,
}

impl Table for BillRevision {
    fn id() -> &'static str {
        "id"
    }

    fn id_auto_increase() -> bool {
        true
    }

    fn columns() -> Vec<&'static str> {
        vec!["id", "user_id", "bill_id", "action", "snapshot", "created_at"]
    }

    fn id_value(&self) -> String {
        self.id.to_string()
    }

    fn table_name() -> &'static str {
        "bill_revision"
    }

    fn from_json_object(v: &lib_json::object::JsonObject) -> Result<Self, lib_sql::traits::Error> {
        Ok(Self {
            id: v.get_i32("id").unwrap_or(0),
            user_id: v.get_i32("user_id").unwrap_or(0),
            bill_id: v.get_i32("bill_id").unwrap_or(0),
            action: v.get_str("action").unwrap_or("").to_string(),
            snapshot: v.get_str("snapshot").unwrap_or("").to_string(),
            created_at: v.get_i64("created_at").unwrap_or(0),
        })
    }

    fn to_json_object(&self) -> Result<lib_json::object::JsonObject, lib_sql::traits::Error> {
        let mut obj = lib_json::object::JsonObject::new();
        obj.set_i32("id", self.id);
        obj.set_i32("user_id", self.user_id);
        obj.set_i32("bill_id", self.bill_id);
        obj.set_str("action", &self.action);
        obj.set_str("snapshot", &self.snapshot);
        obj.set_i64("created_at", self.created_at);
        Ok(obj)
    }
}

/// 已执行的数据库迁移版本
#[derive(Debug, Default, Clone)]
pub struct SchemaVersion {
    pub version: i32,
    pub applied_at: i64,
}

impl Table for SchemaVersion {
    fn id() -> &'static str {
        "version"
    }

    fn id_auto_increase() -> bool {
        false
    }

    fn columns() -> Vec<&'static str> {
        vec!["version", "applied_at"]
    }

    fn id_value(&self) -> String {
        self.version.to_string()
    }

    fn table_name() -> &'static str {
        "schema_version"
    }

    fn from_json_object(v: &lib_json::object::JsonObject) -> Result<Self, lib_sql::traits::Error> {
        Ok(Self {
            version: v.get_i32("version").unwrap_or(0),
            applied_at: v.get_i64("applied_at").unwrap_or(0),
        })
    }

    fn to_json_object(&self) -> Result<lib_json::object::JsonObject, lib_sql::traits::Error> {
        let mut obj = lib_json::object::JsonObject::new();
        obj.set_i32("version", self.version);
        obj.set_i64("applied_at", self.applied_at);
        Ok(obj)
    }
}
