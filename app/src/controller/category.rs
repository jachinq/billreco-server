// 分类相关接口

use actix_web::{HttpResponse, Responder, web};
use lib_date::model::Calendar;
use serde::{Deserialize, Serialize};

use crate::{
    JsonResult,
    controller::{bad_request, internal_error, not_found},
    model::{Category, User},
    utils::auth_db::UserDao,
};

const CATEGORY_TYPES: [&str; 2] = ["expense", "income"];

// 创建分类请求结构体
#[derive(Debug, Deserialize)]
pub struct CreateCategoryRequest {
    pub name: String,
    pub category_type: String, // expense, income
    pub icon: String,
    pub color: String,
    pub parent_id: Option<i32>,
    #[serde(default)]
    pub sort: i32,
}

// 更新分类请求结构体
#[derive(Debug, Deserialize)]
pub struct UpdateCategoryRequest {
    pub name: Option<String>,
    pub category_type: Option<String>,
    pub icon: Option<String>,
    pub color: Option<String>,
    pub parent_id: Option<i32>,
}

// 分类响应结构体
#[derive(Debug, Serialize, Clone, Default)]
pub struct CategoryResponse {
    pub id: i32,
    pub name: String,
    pub category_type: String,
    pub icon: String,
    pub color: String,
    pub parent_id: Option<i32>,
    pub children: Vec<CategoryResponse>,
    pub created_at: String,
    pub updated_at: String,
}

impl From<Category> for CategoryResponse {
    fn from(category: Category) -> Self {
        CategoryResponse {
            id: category.id,
            name: category.name,
            category_type: category.category_type,
            icon: category.icon,
            color: category.color,
            parent_id: category.parent_id,
            children: Vec::new(), // 需要在查询时填充
            created_at: Calendar::from_timestamp(category.created_at as i64).format_datetime(),
            updated_at: Calendar::from_timestamp(category.updated_at as i64).format_datetime(),
        }
    }
}

// 构建分类树结构
pub fn build_category_tree(categories: Vec<Category>) -> Vec<CategoryResponse> {
    let mut children_map: std::collections::HashMap<i32, Vec<CategoryResponse>> =
        std::collections::HashMap::new();
    let mut roots = Vec::new();

    for category in categories {
        let response = CategoryResponse::from(category);
        match response.parent_id {
            Some(parent_id) => children_map.entry(parent_id).or_default().push(response),
            None => roots.push(response),
        }
    }

    for root in roots.iter_mut() {
        if let Some(children) = children_map.remove(&root.id) {
            root.children = children;
        }
    }
    roots
}

fn open_dao(user: &User) -> Result<UserDao, HttpResponse> {
    UserDao::new(user.id).map_err(|e| internal_error("Database error", e))
}

/// 校验父分类：必须属于当前用户、是一级分类且不是自身
fn validate_parent(
    categories: &[Category],
    self_id: Option<i32>,
    parent_id: Option<i32>,
) -> Result<(), HttpResponse> {
    let Some(parent_id) = parent_id else {
        return Ok(());
    };
    if Some(parent_id) == self_id {
        return Err(bad_request("Category cannot be its own parent"));
    }
    match categories.iter().find(|c| c.id == parent_id) {
        None => Err(bad_request("Parent category not found")),
        Some(parent) if parent.parent_id.is_some() => {
            Err(bad_request("Parent category must be a top-level category"))
        }
        Some(_) => Ok(()),
    }
}

// 3.1 获取分类列表
pub async fn handle_list_categories(
    query: web::Query<std::collections::HashMap<String, String>>,
    user: User,
) -> impl Responder {
    let dao = match open_dao(&user) {
        Ok(dao) => dao,
        Err(resp) => return resp,
    };
    let mut categories = match dao.all::<Category>() {
        Ok(categories) => categories,
        Err(e) => return internal_error("Database error", e),
    };

    categories.sort_by_key(|c| c.sort);
    if let Some(category_type) = query.get("type") {
        categories.retain(|c| c.category_type == *category_type);
    }
    HttpResponse::Ok().json(JsonResult::success(categories))
}

// 3.2 创建分类
pub async fn handle_create_category(
    req: web::Json<CreateCategoryRequest>,
    user: User,
) -> impl Responder {
    if req.name.trim().is_empty() {
        return bad_request("Category name is required");
    }
    if !CATEGORY_TYPES.contains(&req.category_type.as_str()) {
        return bad_request("Invalid category type");
    }
    let dao = match open_dao(&user) {
        Ok(dao) => dao,
        Err(resp) => return resp,
    };
    let categories = match dao.all::<Category>() {
        Ok(categories) => categories,
        Err(e) => return internal_error("Database error", e),
    };
    if let Err(resp) = validate_parent(&categories, None, req.parent_id) {
        return resp;
    }

    let now = Calendar::now().timestamp() as i32;
    let mut new_category = Category {
        id: 0,
        user_id: user.id,
        name: req.name.trim().to_string(),
        category_type: req.category_type.clone(),
        icon: req.icon.clone(),
        color: req.color.clone(),
        parent_id: req.parent_id,
        sort: req.sort,
        created_at: now,
        updated_at: now,
    };

    match dao.add(new_category.clone()) {
        Ok(id) => {
            new_category.id = id;
            HttpResponse::Ok().json(JsonResult::success(CategoryResponse::from(new_category)))
        }
        Err(e) => internal_error("Failed to create category", e),
    }
}

// 3.3 更新分类
pub async fn handle_update_category(
    path: web::Path<i32>,
    req: web::Json<UpdateCategoryRequest>,
    user: User,
) -> impl Responder {
    let category_id = path.into_inner();
    let dao = match open_dao(&user) {
        Ok(dao) => dao,
        Err(resp) => return resp,
    };
    let categories = match dao.all::<Category>() {
        Ok(categories) => categories,
        Err(e) => return internal_error("Database error", e),
    };
    let mut category = match categories.iter().find(|c| c.id == category_id) {
        Some(category) => category.clone(),
        None => return not_found("Category not found"),
    };

    if let Some(name) = &req.name {
        if name.trim().is_empty() {
            return bad_request("Category name cannot be empty");
        }
        category.name = name.trim().to_string();
    }
    if let Some(category_type) = &req.category_type {
        if !CATEGORY_TYPES.contains(&category_type.as_str()) {
            return bad_request("Invalid category type");
        }
        category.category_type = category_type.clone();
    }
    if let Some(icon) = &req.icon {
        category.icon = icon.clone();
    }
    if let Some(color) = &req.color {
        category.color = color.clone();
    }
    if let Some(parent_id) = req.parent_id {
        if let Err(resp) = validate_parent(&categories, Some(category_id), Some(parent_id)) {
            return resp;
        }
        if categories.iter().any(|c| c.parent_id == Some(category_id)) {
            return bad_request("Category with subcategories cannot become a subcategory");
        }
        category.parent_id = Some(parent_id);
    }
    category.updated_at = Calendar::now().timestamp() as i32;

    match dao.set(category.clone()) {
        Ok(_) => HttpResponse::Ok().json(JsonResult::success(CategoryResponse::from(category))),
        Err(e) => internal_error("Failed to update category", e),
    }
}

// 3.4 删除分类
pub async fn handle_delete_category(path: web::Path<i32>, user: User) -> impl Responder {
    let category_id = path.into_inner();
    let dao = match open_dao(&user) {
        Ok(dao) => dao,
        Err(resp) => return resp,
    };
    let categories = match dao.all::<Category>() {
        Ok(categories) => categories,
        Err(e) => return internal_error("Database error", e),
    };
    let category = match categories.iter().find(|c| c.id == category_id) {
        Some(category) => category.clone(),
        None => return not_found("Category not found"),
    };

    // 检查是否有子分类
    if categories.iter().any(|c| c.parent_id == Some(category_id)) {
        return bad_request("Cannot delete category with subcategories");
    }

    match dao.delete(category) {
        Ok(_) => HttpResponse::Ok().json(JsonResult::<()>::default()),
        Err(e) => internal_error("Failed to delete category", e),
    }
}
