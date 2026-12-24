pub mod account;
pub mod auth;
pub mod bill;
pub mod category;
pub mod statistics;
pub mod template;

use std::fmt::Debug;

use actix_web::HttpResponse;
use lib_log::log;

use crate::JsonResult;

/// 记录内部错误详情，只向客户端返回笼统的错误信息（避免泄露 sql 等内部细节）
pub(crate) fn internal_error(context: &str, e: impl Debug) -> HttpResponse {
    log::log_err(&format!("{}: {:?}", context, e));
    HttpResponse::InternalServerError().json(JsonResult::<()>::error(context))
}

/// 参数错误
pub(crate) fn bad_request(message: &str) -> HttpResponse {
    HttpResponse::BadRequest().json(JsonResult::<()>::error(message))
}

/// 资源不存在（或不属于当前用户）
pub(crate) fn not_found(message: &str) -> HttpResponse {
    HttpResponse::NotFound().json(JsonResult::<()>::error(message))
}

/// 解析分页参数：page 最小为 1，page_size 限制在 1..=max_size
pub(crate) fn parse_pagination(
    query: &std::collections::HashMap<String, String>,
    default_size: i64,
    max_size: i64,
) -> (i64, i64) {
    let page = query
        .get("page")
        .and_then(|p| p.parse::<i64>().ok())
        .unwrap_or(1)
        .max(1);
    let page_size = query
        .get("pageSize")
        .and_then(|p| p.parse::<i64>().ok())
        .unwrap_or(default_size)
        .clamp(1, max_size);
    (page, page_size)
}
