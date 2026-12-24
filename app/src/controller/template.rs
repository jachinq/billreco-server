// 模板相关接口

use actix_web::{HttpResponse, Responder, web};
use lib_date::Calendar;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::{
    JsonResult,
    controller::{bad_request, internal_error, not_found, optional_id, parse_pagination},
    model::{Account, Category, Template, User},
    utils::{auth_db::UserDao, balance::BILL_TYPES},
};
use lib_sql::traits::Error;

// 创建模板请求结构体
#[derive(Debug, Deserialize)]
pub struct CreateTemplateRequest {
    pub name: String,
    pub description: Option<String>,
    pub bill_type: String, // expense, income, transfer
    pub amount: Option<f64>,
    pub category_id: Option<i32>,
    pub account_id: Option<i32>,
    pub target_account_id: Option<i32>,
}

// 更新模板请求结构体
#[derive(Debug, Deserialize)]
pub struct UpdateTemplateRequest {
    pub name: Option<String>,
    pub description: Option<String>,
    pub bill_type: Option<String>,
    pub amount: Option<f64>,
    pub category_id: Option<i32>,
    pub account_id: Option<i32>,
    pub target_account_id: Option<i32>,
}

// 批量删除模板请求结构体
#[derive(Debug, Deserialize)]
pub struct BatchDeleteTemplateRequest {
    pub ids: Vec<i32>,
}

// 模板响应结构体
#[derive(Debug, Serialize, Clone)]
pub struct TemplateResponse {
    pub id: i32,
    pub name: String,
    pub description: Option<String>,
    pub bill_type: String,
    pub amount: Option<f64>,
    pub category_id: Option<i32>,
    pub category: Option<CategoryInfo>,
    pub account_id: Option<i32>,
    pub account: Option<AccountInfo>,
    pub target_account_id: Option<i32>,
    pub target_account: Option<AccountInfo>,
    pub created_at: String,
    pub updated_at: String,
}

// 分类信息结构体
#[derive(Debug, Serialize, Clone)]
pub struct CategoryInfo {
    pub id: i32,
    pub name: String,
    pub category_type: String,
    pub icon: String,
    pub color: String,
}

// 账户信息结构体
#[derive(Debug, Serialize, Clone)]
pub struct AccountInfo {
    pub id: i32,
    pub name: String,
    pub account_type: String,
    pub color: String,
}

// 分页响应结构体
#[derive(Debug, Serialize)]
pub struct PaginatedTemplateResponse {
    pub data: Vec<TemplateResponse>,
    pub total: usize,
    pub page: i64,
    pub page_size: i64,
    pub total_pages: i64,
}

impl From<Template> for TemplateResponse {
    fn from(template: Template) -> Self {
        TemplateResponse {
            id: template.id,
            name: template.name,
            description: template.description,
            bill_type: template.bill_type,
            amount: template.amount,
            category_id: template.category_id,
            category: None,
            account_id: template.account_id,
            account: None,
            target_account_id: template.target_account_id,
            target_account: None,
            created_at: Calendar::from_timestamp(template.created_at as i64).format_datetime(),
            updated_at: Calendar::from_timestamp(template.updated_at as i64).format_datetime(),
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

impl From<Account> for AccountInfo {
    fn from(account: Account) -> Self {
        AccountInfo {
            id: account.id,
            name: account.name,
            account_type: account.account_type,
            color: account.color,
        }
    }
}

fn open_dao(user: &User) -> Result<UserDao, HttpResponse> {
    UserDao::new(user.id).map_err(|e| internal_error("Database error", e))
}

/// 加载当前用户的模板，并按 filter 过滤后填充关联数据
fn load_templates(
    dao: &UserDao,
    filter: impl Fn(&Template) -> bool,
) -> Result<Vec<Template>, HttpResponse> {
    dao.all::<Template>()
        .map(|list| list.into_iter().filter(|t| filter(t)).collect())
        .map_err(|e| internal_error("Database error", e))
}

/// 校验模板引用的分类、账户都属于当前用户。
/// 只校验相对 `original` 发生变化的引用，避免关联数据被删除后旧模板无法再编辑
fn validate_template(
    dao: &UserDao,
    template: &mut Template,
    original: Option<&Template>,
) -> Result<(), HttpResponse> {
    if template.name.trim().is_empty() {
        return Err(bad_request("Template name is required"));
    }
    if !BILL_TYPES.contains(&template.bill_type.as_str()) {
        return Err(bad_request("Invalid bill type"));
    }
    if template.amount.is_some_and(|a| !a.is_finite() || a < 0.0) {
        return Err(bad_request("Invalid amount"));
    }
    if template.bill_type != "transfer" {
        template.target_account_id = None;
    }
    let check = |result: Result<bool, Error>, message: &str| match result {
        Ok(true) => Ok(()),
        Ok(false) => Err(bad_request(message)),
        Err(e) => Err(internal_error("Database error", e)),
    };
    let changed = |current: Option<i32>, before: fn(&Template) -> Option<i32>| {
        current.filter(|_| original.is_none_or(|o| before(o) != current))
    };
    if let Some(id) = changed(template.category_id, |t| t.category_id) {
        check(dao.get::<Category>(id).map(|c| c.is_some()), "Category not found")?;
    }
    if let Some(id) = changed(template.account_id, |t| t.account_id) {
        check(dao.get::<Account>(id).map(|a| a.is_some()), "Account not found")?;
    }
    if let Some(id) = changed(template.target_account_id, |t| t.target_account_id) {
        check(dao.get::<Account>(id).map(|a| a.is_some()), "Target account not found")?;
    }
    Ok(())
}

// 获取模板列表（分页）
pub async fn handle_list_templates(
    user: User,
    query: web::Query<HashMap<String, String>>,
) -> impl Responder {
    let (page, page_size) = parse_pagination(&query, 20, 200);
    let dao = match open_dao(&user) {
        Ok(dao) => dao,
        Err(resp) => return resp,
    };
    let templates = match load_templates(&dao, |_| true) {
        Ok(list) => list,
        Err(resp) => return resp,
    };

    let total = templates.len();
    let total_pages = (total as i64 + page_size - 1) / page_size;
    let page_items = templates
        .into_iter()
        .skip(((page - 1) * page_size) as usize)
        .take(page_size as usize)
        .collect();

    HttpResponse::Ok().json(JsonResult::success(PaginatedTemplateResponse {
        data: populate_template_relations(&dao, page_items),
        total,
        page,
        page_size,
        total_pages,
    }))
}

// 获取所有模板（不分页）
pub async fn handle_list_all_templates(user: User) -> impl Responder {
    let dao = match open_dao(&user) {
        Ok(dao) => dao,
        Err(resp) => return resp,
    };
    match load_templates(&dao, |_| true) {
        Ok(list) => {
            HttpResponse::Ok().json(JsonResult::success(populate_template_relations(&dao, list)))
        }
        Err(resp) => resp,
    }
}

/// 返回单个模板（含关联数据）
fn single_template(dao: &UserDao, template: Template) -> HttpResponse {
    match populate_template_relations(dao, vec![template]).into_iter().next() {
        Some(response) => HttpResponse::Ok().json(JsonResult::success(response)),
        None => not_found("Template not found"),
    }
}

// 获取模板详情
pub async fn handle_get_template(path: web::Path<i32>, user: User) -> impl Responder {
    let dao = match open_dao(&user) {
        Ok(dao) => dao,
        Err(resp) => return resp,
    };
    match dao.get::<Template>(path.into_inner()) {
        Ok(Some(template)) => single_template(&dao, template),
        Ok(None) => not_found("Template not found"),
        Err(e) => internal_error("Database error", e),
    }
}

// 创建模板
pub async fn handle_create_template(
    req: web::Json<CreateTemplateRequest>,
    user: User,
) -> impl Responder {
    let dao = match open_dao(&user) {
        Ok(dao) => dao,
        Err(resp) => return resp,
    };

    let now = Calendar::now().timestamp() as i32;
    let mut template = Template {
        id: 0,
        user_id: user.id,
        name: req.name.trim().to_string(),
        description: req.description.clone(),
        bill_type: req.bill_type.clone(),
        amount: req.amount,
        category_id: optional_id(req.category_id),
        account_id: optional_id(req.account_id),
        target_account_id: optional_id(req.target_account_id),
        created_at: now,
        updated_at: now,
    };
    if let Err(resp) = validate_template(&dao, &mut template, None) {
        return resp;
    }

    match dao.add(template.clone()) {
        Ok(id) => {
            template.id = id;
            single_template(&dao, template)
        }
        Err(e) => internal_error("Failed to create template", e),
    }
}

// 更新模板
pub async fn handle_update_template(
    path: web::Path<i32>,
    req: web::Json<UpdateTemplateRequest>,
    user: User,
) -> impl Responder {
    let dao = match open_dao(&user) {
        Ok(dao) => dao,
        Err(resp) => return resp,
    };
    let mut template = match dao.get::<Template>(path.into_inner()) {
        Ok(Some(template)) => template,
        Ok(None) => return not_found("Template not found"),
        Err(e) => return internal_error("Database error", e),
    };

    let original = template.clone();
    if let Some(name) = &req.name {
        template.name = name.trim().to_string();
    }
    if let Some(description) = &req.description {
        template.description = Some(description.clone());
    }
    if let Some(bill_type) = &req.bill_type {
        template.bill_type = bill_type.clone();
    }
    if let Some(amount) = req.amount {
        template.amount = Some(amount);
    }
    // 客户端传 0 表示未选择，视为清空
    if let Some(category_id) = req.category_id {
        template.category_id = optional_id(Some(category_id));
    }
    if let Some(account_id) = req.account_id {
        template.account_id = optional_id(Some(account_id));
    }
    if let Some(target_account_id) = req.target_account_id {
        template.target_account_id = optional_id(Some(target_account_id));
    }
    if let Err(resp) = validate_template(&dao, &mut template, Some(&original)) {
        return resp;
    }
    template.updated_at = Calendar::now().timestamp() as i32;

    match dao.set(template.clone()) {
        Ok(_) => single_template(&dao, template),
        Err(e) => internal_error("Failed to update template", e),
    }
}

// 删除模板
pub async fn handle_delete_template(path: web::Path<i32>, user: User) -> impl Responder {
    let dao = match open_dao(&user) {
        Ok(dao) => dao,
        Err(resp) => return resp,
    };
    let template = match dao.get::<Template>(path.into_inner()) {
        Ok(Some(template)) => template,
        Ok(None) => return not_found("Template not found"),
        Err(e) => return internal_error("Database error", e),
    };
    match dao.delete(template) {
        Ok(_) => HttpResponse::Ok().json(JsonResult::success("Template deleted successfully")),
        Err(e) => internal_error("Failed to delete template", e),
    }
}

// 批量删除模板
pub async fn handle_batch_delete_templates(
    req: web::Json<BatchDeleteTemplateRequest>,
    user: User,
) -> impl Responder {
    let mut ids = req.ids.clone();
    ids.sort_unstable();
    ids.dedup();
    if ids.is_empty() {
        return bad_request("No template IDs provided");
    }

    let dao = match open_dao(&user) {
        Ok(dao) => dao,
        Err(resp) => return resp,
    };
    let templates = match load_templates(&dao, |t| ids.binary_search(&t.id).is_ok()) {
        Ok(list) => list,
        Err(resp) => return resp,
    };
    if templates.len() != ids.len() {
        return bad_request("Some templates not found or not authorized");
    }

    let result = dao.transaction(|| -> Result<usize, Error> {
        let mut deleted = 0;
        for template in templates {
            deleted += dao.delete(template)?;
        }
        Ok(deleted)
    });
    match result {
        Ok(deleted) => HttpResponse::Ok().json(JsonResult::success(format!(
            "Successfully deleted {} templates",
            deleted
        ))),
        Err(e) => internal_error("Failed to delete templates", e),
    }
}

// 搜索模板
pub async fn handle_search_templates(
    user: User,
    query: web::Query<HashMap<String, String>>,
) -> impl Responder {
    let keyword = query
        .get("keyword")
        .map(|k| k.trim().to_lowercase())
        .unwrap_or_default();
    let bill_type = query.get("type");

    let dao = match open_dao(&user) {
        Ok(dao) => dao,
        Err(resp) => return resp,
    };
    let templates = match load_templates(&dao, |t| {
        let keyword_ok = keyword.is_empty()
            || t.name.to_lowercase().contains(&keyword)
            || t.description
                .as_ref()
                .is_some_and(|d| d.to_lowercase().contains(&keyword));
        let type_ok = bill_type.is_none_or(|bt| t.bill_type == *bt);
        keyword_ok && type_ok
    }) {
        Ok(list) => list,
        Err(resp) => return resp,
    };
    HttpResponse::Ok().json(JsonResult::success(populate_template_relations(&dao, templates)))
}

// 按类型获取模板
pub async fn handle_get_templates_by_type(
    user: User,
    query: web::Query<HashMap<String, String>>,
) -> impl Responder {
    let bill_type = match query.get("type") {
        Some(t) => t.clone(),
        None => return bad_request("Bill type is required"),
    };
    if !BILL_TYPES.contains(&bill_type.as_str()) {
        return bad_request("Invalid bill type");
    }

    let dao = match open_dao(&user) {
        Ok(dao) => dao,
        Err(resp) => return resp,
    };
    match load_templates(&dao, |t| t.bill_type == bill_type) {
        Ok(list) => {
            HttpResponse::Ok().json(JsonResult::success(populate_template_relations(&dao, list)))
        }
        Err(resp) => resp,
    }
}

// 填充模板关联数据（只使用当前用户的分类和账户）
fn populate_template_relations(dao: &UserDao, templates: Vec<Template>) -> Vec<TemplateResponse> {
    let categories = dao.all::<Category>().unwrap_or_default();
    let accounts = dao.all::<Account>().unwrap_or_default();
    let find_account = |id: Option<i32>| {
        id.and_then(|id| accounts.iter().find(|a| a.id == id))
            .map(|a| AccountInfo::from(a.clone()))
    };

    templates
        .into_iter()
        .map(|template| {
            let category = template
                .category_id
                .and_then(|id| categories.iter().find(|c| c.id == id))
                .map(|c| CategoryInfo::from(c.clone()));
            let account = find_account(template.account_id);
            let target_account = find_account(template.target_account_id);
            TemplateResponse {
                category,
                account,
                target_account,
                ..TemplateResponse::from(template)
            }
        })
        .collect()
}
