// 分类相关接口
#![allow(dead_code, unused_variables)]

use actix_web::{web, HttpResponse, Responder};
use serde::{Deserialize, Serialize};
use chrono::Utc;

use crate::{JsonResult, model::Category};
use lib_sql::{sources::Dao, traits::CommInterface};

// 创建分类请求结构体
#[derive(Debug, Deserialize)]
pub struct CreateCategoryRequest {
    pub name: String,
    pub category_type: String, // expense, income
    pub icon: String,
    pub color: String,
    pub parent_id: Option<i32>,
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

// 分类统计结构体
#[derive(Debug, Serialize)]
pub struct CategoryStat {
    pub category_id: i32,
    pub category_name: String,
    pub amount: f64,
    pub percentage: f64,
    pub color: String,
}

// 分类统计响应结构体
#[derive(Debug, Serialize)]
pub struct CategoryStatsResponse {
    pub expense: Vec<CategoryStat>,
    pub income: Vec<CategoryStat>,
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
            created_at: chrono::DateTime::from_timestamp(category.created_at as i64, 0)
                .unwrap_or_else(|| Utc::now())
                .format("%Y-%m-%dT%H:%M:%SZ")
                .to_string(),
            updated_at: chrono::DateTime::from_timestamp(category.updated_at as i64, 0)
                .unwrap_or_else(|| Utc::now())
                .format("%Y-%m-%dT%H:%M:%SZ")
                .to_string(),
        }
    }
}

// 构建分类树结构
pub fn build_category_tree(categories: Vec<Category>) -> Vec<CategoryResponse> {
    let mut category_map = std::collections::HashMap::new();
    let mut root_categories = Vec::new();

    // 转换为 CategoryResponse 并建立映射
    for category in categories {
        let category_response = CategoryResponse::from(category.clone());
        category_map.insert(category.id, category_response);
    }

    // 构建树结构
    let all_categories: Vec<CategoryResponse> = category_map.into_values().collect();
    let mut children_map: std::collections::HashMap<i32, Vec<CategoryResponse>> = std::collections::HashMap::new();

    for category in all_categories.iter() {
        if let Some(parent_id) = category.parent_id {
            children_map.entry(parent_id).or_insert_with(Vec::new).push(category.clone());
        }
    }

    // 分离根分类和子分类
    for mut category in all_categories {
        if let Some(children) = children_map.remove(&category.id) {
            category.children = children;
        }
        
        if category.parent_id.is_none() {
            root_categories.push(category);
        }
    }

    root_categories
}

// 3.1 获取分类列表
pub async fn handle_list_categories(query: web::Query<std::collections::HashMap<String, String>>) -> impl Responder {
    let dao = match Dao::new() {
        Ok(dao) => dao,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    let categories = match dao.list_all::<Category>() {
        Ok(categories) => categories,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    // 过滤类型
    let filtered_categories = if let Some(category_type) = query.get("type") {
        categories
            .into_iter()
            .filter(|c| c.category_type == *category_type)
            .collect()
    } else {
        categories
    };

    // let category_tree = build_category_tree(filtered_categories);
    HttpResponse::Ok().json(JsonResult::success(filtered_categories))
}

// 3.2 创建分类
pub async fn handle_create_category(req: web::Json<CreateCategoryRequest>) -> impl Responder {
    let dao = match Dao::new() {
        Ok(dao) => dao,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    let now = Utc::now().timestamp() as i32;
    let new_category = Category {
        id: 0, // 数据库会自动生成
        user_id: 1, // 简单使用用户 ID 1，实际应从认证信息中获取
        name: req.name.clone(),
        category_type: req.category_type.clone(),
        icon: req.icon.clone(),
        color: req.color.clone(),
        parent_id: req.parent_id,
        created_at: now,
        updated_at: now,
    };

    match dao.add(new_category.clone()) {
        Ok(_) => {
            // 获取新创建的分类
            if let Ok(categories) = dao.list_all::<Category>() {
                if let Some(category) = categories.iter().find(|c| c.name == req.name && c.user_id == 1) {
                    let category_response = CategoryResponse::from(category.clone());
                    return HttpResponse::Ok().json(JsonResult::success(category_response));
                }
            }
            
            // 如果找不到新创建的分类，返回基本信息
            let category_response = CategoryResponse::from(new_category);
            HttpResponse::Ok().json(JsonResult::success(category_response))
        }
        Err(e) => {
            HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Failed to create category: {:?}", e)))
        }
    }
}

// 3.3 更新分类
pub async fn handle_update_category(
    path: web::Path<i32>,
    req: web::Json<UpdateCategoryRequest>,
) -> impl Responder {
    let category_id = path.into_inner();
    
    let dao = match Dao::new() {
        Ok(dao) => dao,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    // 获取现有分类
    let categories = match dao.list_all::<Category>() {
        Ok(categories) => categories,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    let category = categories.iter().find(|c| c.id == category_id);
    if category.is_none() {
        return HttpResponse::NotFound()
            .json(JsonResult::<()>::error("Category not found"));
    }

    let mut updated_category = category.unwrap().clone();
    updated_category.updated_at = Utc::now().timestamp() as i32;

    // 更新字段
    if let Some(name) = &req.name {
        updated_category.name = name.clone();
    }
    if let Some(category_type) = &req.category_type {
        updated_category.category_type = category_type.clone();
    }
    if let Some(icon) = &req.icon {
        updated_category.icon = icon.clone();
    }
    if let Some(color) = &req.color {
        updated_category.color = color.clone();
    }
    if let Some(parent_id) = req.parent_id {
        updated_category.parent_id = Some(parent_id);
    }

    match dao.set(updated_category.clone()) {
        Ok(_) => {
            let category_response = CategoryResponse::from(updated_category);
            HttpResponse::Ok().json(JsonResult::success(category_response))
        }
        Err(e) => {
            HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Failed to update category: {:?}", e)))
        }
    }
}

// 3.4 删除分类
pub async fn handle_delete_category(path: web::Path<i32>) -> impl Responder {
    let category_id = path.into_inner();
    
    let dao = match Dao::new() {
        Ok(dao) => dao,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    // 获取现有分类
    let categories = match dao.list_all::<Category>() {
        Ok(categories) => categories,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Database error: {:?}", e)));
        }
    };

    let category = categories.iter().find(|c| c.id == category_id);
    if category.is_none() {
        return HttpResponse::NotFound()
            .json(JsonResult::<()>::error("Category not found"));
    }

    // 检查是否有子分类
    if categories.iter().any(|c| c.parent_id == Some(category_id)) {
        return HttpResponse::BadRequest()
            .json(JsonResult::<()>::error("Cannot delete category with subcategories"));
    }

    match dao.delete(category.unwrap().clone()) {
        Ok(_) => HttpResponse::Ok().json(JsonResult::<()>::default()),
        Err(e) => {
            HttpResponse::InternalServerError()
                .json(JsonResult::<()>::error(&format!("Failed to delete category: {:?}", e)))
        }
    }
}

// 3.5 获取分类统计
pub async fn handle_get_category_stats(query: web::Query<std::collections::HashMap<String, String>>) -> impl Responder {
    // 这里简单实现，返回空统计数据
    // 实际应该根据账单数据计算统计信息
    let response = CategoryStatsResponse {
        expense: Vec::new(),
        income: Vec::new(),
    };
    
    HttpResponse::Ok().json(JsonResult::success(response))
}
