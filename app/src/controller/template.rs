// 模板相关接口
#![allow(dead_code, unused_variables)]

use actix_web::{HttpResponse, Responder, web};
use lib_date::Calendar;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::{
    JsonResult,
    model::{Account, Category, Template, User},
};
use lib_sql::{sources::Dao, traits::CommInterface};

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
    pub page: i32,
    pub page_size: i32,
    pub total_pages: i32,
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

// 获取模板列表（分页）
pub async fn handle_list_templates(
    user: User,
    query: web::Query<HashMap<String, String>>,
) -> impl Responder {
    let user_id = user.id;
    let page = query
        .get("page")
        .and_then(|p| p.parse::<i32>().ok())
        .unwrap_or(1);
    let page_size = query
        .get("pageSize")
        .and_then(|p| p.parse::<i32>().ok())
        .unwrap_or(20);

    let dao = match Dao::new() {
        Ok(dao) => dao,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    // 获取所有模板并筛选当前用户的模板
    let templates = match dao.list_all::<Template>() {
        Ok(templates) => templates,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    let user_templates: Vec<Template> = templates
        .into_iter()
        .filter(|template| template.user_id == user_id)
        .collect();

    let total = user_templates.len();
    let total_pages = ((total as f64) / (page_size as f64)).ceil() as i32;

    // 分页处理
    let start = ((page - 1) * page_size) as usize;
    let end = std::cmp::min(start + page_size as usize, total);
    let paginated_templates = if start < total {
        user_templates[start..end].to_vec()
    } else {
        Vec::new()
    };

    // 获取关联数据
    let template_responses = match populate_template_relations(&dao, paginated_templates) {
        Ok(responses) => responses,
        Err(e) => {
            return HttpResponse::InternalServerError().json(JsonResult::<()>::error(&format!(
                "Failed to populate relations: {:?}",
                e
            )));
        }
    };

    let response = PaginatedTemplateResponse {
        data: template_responses,
        total,
        page,
        page_size,
        total_pages,
    };

    HttpResponse::Ok().json(JsonResult::success(response))
}

// 获取所有模板（不分页）
pub async fn handle_list_all_templates(user: User) -> impl Responder {
    let user_id = user.id;

    let dao = match Dao::new() {
        Ok(dao) => dao,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    let templates = match dao.list_all::<Template>() {
        Ok(templates) => templates,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    let user_templates: Vec<Template> = templates
        .into_iter()
        .filter(|template| template.user_id == user_id)
        .collect();

    // 获取关联数据
    let template_responses = match populate_template_relations(&dao, user_templates) {
        Ok(responses) => responses,
        Err(e) => {
            return HttpResponse::InternalServerError().json(JsonResult::<()>::error(&format!(
                "Failed to populate relations: {:?}",
                e
            )));
        }
    };

    HttpResponse::Ok().json(JsonResult::success(template_responses))
}

// 获取模板详情
pub async fn handle_get_template(path: web::Path<i32>, user: User) -> impl Responder {
    let template_id = path.into_inner();
    let user_id = user.id;

    let dao = match Dao::new() {
        Ok(dao) => dao,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    let templates = match dao.list_all::<Template>() {
        Ok(templates) => templates,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    if let Some(template) = templates
        .iter()
        .find(|t| t.id == template_id && t.user_id == user_id)
    {
        let template_responses = match populate_template_relations(&dao, vec![template.clone()]) {
            Ok(responses) => responses,
            Err(e) => {
                return HttpResponse::InternalServerError().json(JsonResult::<()>::error(
                    &format!("Failed to populate relations: {:?}", e),
                ));
            }
        };

        if let Some(response) = template_responses.into_iter().next() {
            HttpResponse::Ok().json(JsonResult::success(response))
        } else {
            HttpResponse::NotFound().json(JsonResult::<()>::error("Template not found"))
        }
    } else {
        HttpResponse::NotFound().json(JsonResult::<()>::error("Template not found"))
    }
}

// 创建模板
pub async fn handle_create_template(
    req: web::Json<CreateTemplateRequest>,
    user: User,
) -> impl Responder {
    let user_id = user.id;

    // 验证必填字段
    if req.name.trim().is_empty() {
        return HttpResponse::BadRequest()
            .json(JsonResult::<()>::error("Template name is required"));
    }

    if !["expense", "income", "transfer"].contains(&req.bill_type.as_str()) {
        return HttpResponse::BadRequest().json(JsonResult::<()>::error("Invalid bill type"));
    }

    let dao = match Dao::new() {
        Ok(dao) => dao,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    let now = Calendar::now().timestamp() as i32;
    let new_template = Template {
        id: 0, // 数据库会自动生成
        user_id,
        name: req.name.clone(),
        description: req.description.clone(),
        bill_type: req.bill_type.clone(),
        amount: req.amount,
        category_id: req.category_id,
        account_id: req.account_id,
        target_account_id: req.target_account_id,
        created_at: now,
        updated_at: now,
    };

    match dao.add(new_template) {
        Ok(_) => {
            // 获取新创建的模板
            let templates = dao.list_all::<Template>().unwrap_or_default();
            if let Some(template) = templates
                .iter()
                .filter(|t| t.user_id == user_id && t.name == req.name)
                .max_by_key(|t| t.created_at)
            {
                let template_responses =
                    match populate_template_relations(&dao, vec![template.clone()]) {
                        Ok(responses) => responses,
                        Err(_) => vec![TemplateResponse::from(template.clone())],
                    };

                if let Some(response) = template_responses.into_iter().next() {
                    return HttpResponse::Ok().json(JsonResult::success(response));
                }
            }

            // 如果找不到新创建的模板，返回创建成功信息
            HttpResponse::Ok().json(JsonResult::success("Template created successfully"))
        }
        Err(e) => HttpResponse::InternalServerError().json(JsonResult::<()>::error(&format!(
            "Failed to create template: {:?}",
            e
        ))),
    }
}

// 更新模板
pub async fn handle_update_template(
    path: web::Path<i32>,
    req: web::Json<UpdateTemplateRequest>,
    user: User,
) -> impl Responder {
    let template_id = path.into_inner();
    let user_id = user.id;

    let dao = match Dao::new() {
        Ok(dao) => dao,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    // 获取现有模板
    let templates = match dao.list_all::<Template>() {
        Ok(templates) => templates,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    let mut template = match templates
        .iter()
        .find(|t| t.id == template_id && t.user_id == user_id)
    {
        Some(template) => template.clone(),
        None => {
            return HttpResponse::NotFound().json(JsonResult::<()>::error("Template not found"));
        }
    };

    // 更新字段
    if let Some(ref name) = req.name {
        if name.trim().is_empty() {
            return HttpResponse::BadRequest()
                .json(JsonResult::<()>::error("Template name cannot be empty"));
        }
        template.name = name.clone();
    }

    if let Some(ref description) = req.description {
        template.description = Some(description.clone());
    }

    if let Some(ref bill_type) = req.bill_type {
        if !["expense", "income", "transfer"].contains(&bill_type.as_str()) {
            return HttpResponse::BadRequest().json(JsonResult::<()>::error("Invalid bill type"));
        }
        template.bill_type = bill_type.clone();
    }

    if let Some(amount) = req.amount {
        template.amount = Some(amount);
    }

    if let Some(category_id) = req.category_id {
        template.category_id = Some(category_id);
    }

    if let Some(account_id) = req.account_id {
        template.account_id = Some(account_id);
    }

    if let Some(target_account_id) = req.target_account_id {
        template.target_account_id = Some(target_account_id);
    }

    template.updated_at = Calendar::now().timestamp() as i32;

    match dao.set(template.clone()) {
        Ok(_) => {
            let template_responses = match populate_template_relations(&dao, vec![template]) {
                Ok(responses) => responses,
                Err(_) => {
                    return HttpResponse::InternalServerError()
                        .json(JsonResult::<()>::error("Failed to populate relations"));
                }
            };

            if let Some(response) = template_responses.into_iter().next() {
                HttpResponse::Ok().json(JsonResult::success(response))
            } else {
                HttpResponse::Ok().json(JsonResult::success("Template updated successfully"))
            }
        }
        Err(e) => HttpResponse::InternalServerError().json(JsonResult::<()>::error(&format!(
            "Failed to update template: {:?}",
            e
        ))),
    }
}

// 删除模板
pub async fn handle_delete_template(path: web::Path<i32>, user: User) -> impl Responder {
    let template_id = path.into_inner();
    let user_id = user.id;

    let dao = match Dao::new() {
        Ok(dao) => dao,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    // 检查模板是否存在且属于当前用户
    let templates = match dao.list_all::<Template>() {
        Ok(templates) => templates,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    let template = match templates
        .iter()
        .find(|t| t.id == template_id && t.user_id == user_id)
    {
        Some(template) => template.clone(),
        None => {
            return HttpResponse::NotFound().json(JsonResult::<()>::error("Template not found"));
        }
    };

    match dao.delete(template) {
        Ok(_) => HttpResponse::Ok().json(JsonResult::success("Template deleted successfully")),
        Err(e) => HttpResponse::InternalServerError().json(JsonResult::<()>::error(&format!(
            "Failed to delete template: {:?}",
            e
        ))),
    }
}

// 批量删除模板
pub async fn handle_batch_delete_templates(
    req: web::Json<BatchDeleteTemplateRequest>,
    user: User,
) -> impl Responder {
    let user_id = user.id;

    if req.ids.is_empty() {
        return HttpResponse::BadRequest()
            .json(JsonResult::<()>::error("No template IDs provided"));
    }

    let dao = match Dao::new() {
        Ok(dao) => dao,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    // 获取所有模板并验证所有模板都属于当前用户
    let templates = match dao.list_all::<Template>() {
        Ok(templates) => templates,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    let user_templates: Vec<&Template> = templates
        .iter()
        .filter(|t| req.ids.contains(&t.id) && t.user_id == user_id)
        .collect();

    if user_templates.len() != req.ids.len() {
        return HttpResponse::BadRequest().json(JsonResult::<()>::error(
            "Some templates not found or not authorized",
        ));
    }

    // 删除模板
    let mut deleted_count = 0;
    for template in &user_templates {
        if dao.delete((*template).clone()).is_ok() {
            deleted_count += 1;
        }
    }

    HttpResponse::Ok().json(JsonResult::success(format!(
        "Successfully deleted {} templates",
        deleted_count
    )))
}

// 搜索模板
pub async fn handle_search_templates(
    user: User,
    query: web::Query<HashMap<String, String>>,
) -> impl Responder {
    let user_id = user.id;
    let keyword = query.get("keyword").cloned().unwrap_or_default();
    let bill_type = query.get("type");

    let dao = match Dao::new() {
        Ok(dao) => dao,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    let templates = match dao.list_all::<Template>() {
        Ok(templates) => templates,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    // 过滤用户的模板
    let mut filtered_templates: Vec<Template> = templates
        .into_iter()
        .filter(|template| template.user_id == user_id)
        .collect();

    // 按关键词搜索
    if !keyword.is_empty() {
        filtered_templates = filtered_templates
            .into_iter()
            .filter(|t| {
                t.name.to_lowercase().contains(&keyword.to_lowercase())
                    || t.description
                        .as_ref()
                        .map(|d| d.to_lowercase().contains(&keyword.to_lowercase()))
                        .unwrap_or(false)
            })
            .collect();
    }

    // 按类型过滤
    if let Some(bill_type) = bill_type {
        filtered_templates = filtered_templates
            .into_iter()
            .filter(|t| t.bill_type == *bill_type)
            .collect();
    }

    // 获取关联数据
    let template_responses = match populate_template_relations(&dao, filtered_templates) {
        Ok(responses) => responses,
        Err(e) => {
            return HttpResponse::InternalServerError().json(JsonResult::<()>::error(&format!(
                "Failed to populate relations: {:?}",
                e
            )));
        }
    };

    HttpResponse::Ok().json(JsonResult::success(template_responses))
}

// 按类型获取模板
pub async fn handle_get_templates_by_type(
    user: User,
    query: web::Query<HashMap<String, String>>,
) -> impl Responder {
    let user_id = user.id;
    let bill_type = match query.get("type") {
        Some(t) => t,
        None => {
            return HttpResponse::BadRequest()
                .json(JsonResult::<()>::error("Bill type is required"));
        }
    };

    if !["expense", "income", "transfer"].contains(&bill_type.as_str()) {
        return HttpResponse::BadRequest().json(JsonResult::<()>::error("Invalid bill type"));
    }

    let dao = match Dao::new() {
        Ok(dao) => dao,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    let templates = match dao.list_all::<Template>() {
        Ok(templates) => templates,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    let filtered_templates: Vec<Template> = templates
        .into_iter()
        .filter(|template| template.user_id == user_id && template.bill_type == *bill_type)
        .collect();

    // 获取关联数据
    let template_responses = match populate_template_relations(&dao, filtered_templates) {
        Ok(responses) => responses,
        Err(e) => {
            return HttpResponse::InternalServerError().json(JsonResult::<()>::error(&format!(
                "Failed to populate relations: {:?}",
                e
            )));
        }
    };

    HttpResponse::Ok().json(JsonResult::success(template_responses))
}

// 填充模板关联数据的辅助函数
fn populate_template_relations(
    dao: &impl CommInterface,
    templates: Vec<Template>,
) -> Result<Vec<TemplateResponse>, lib_sql::traits::Error> {
    // 获取所有分类和账户
    let categories = dao.list_all::<Category>().unwrap_or_default();
    let accounts = dao.list_all::<Account>().unwrap_or_default();

    let mut responses = Vec::new();

    for template in templates {
        let mut response = TemplateResponse::from(template.clone());

        // 填充分类信息
        if let Some(category_id) = template.category_id {
            if let Some(category) = categories.iter().find(|c| c.id == category_id) {
                response.category = Some(CategoryInfo::from(category.clone()));
            }
        }

        // 填充账户信息
        if let Some(account_id) = template.account_id {
            if let Some(account) = accounts.iter().find(|a| a.id == account_id) {
                response.account = Some(AccountInfo::from(account.clone()));
            }
        }

        // 填充目标账户信息（转账类型）
        if let Some(target_account_id) = template.target_account_id {
            if let Some(target_account) = accounts.iter().find(|a| a.id == target_account_id) {
                response.target_account = Some(AccountInfo::from(target_account.clone()));
            }
        }

        responses.push(response);
    }

    Ok(responses)
}
