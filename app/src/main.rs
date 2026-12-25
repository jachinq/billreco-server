use actix_cors::Cors;
use actix_files::NamedFile;
use actix_web::dev::{ServiceRequest, ServiceResponse, fn_service};
use actix_web::error::InternalError;
use actix_web::middleware::Logger;
use actix_web::{App, HttpResponse, HttpServer, web};
use app::JsonResult;
use argon2::password_hash::rand_core::{OsRng, RngCore};
use env_logger::Env;
use lib_log::log;
use lib_sql::sources::default_config;
use lib_sql::utils::Config;
use std::io;

mod controller;
mod job;
#[cfg(test)]
mod ledger_tests;
mod middleware;
mod migration;
mod model;
mod utils;

use controller::account::*;
use controller::auth::*;
use controller::bill::*;
use controller::category::*;
use controller::statistics::*;
use controller::template::*;
use model::*;

/// JWT 密钥环境变量名
const JWT_SECRET_ENV: &str = "BILLRECO_JWT_SECRET";

/// 读取 JWT 密钥：环境变量优先，其次配置文件；都没有时随机生成（重启后已签发的 token 失效）
fn resolve_jwt_secret(config: &Config) -> Vec<u8> {
    let configured = std::env::var(JWT_SECRET_ENV)
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| config.jwt_secret.clone().filter(|s| !s.trim().is_empty()));
    match configured {
        Some(secret) => {
            if secret.len() < 32 {
                log::log_warn("jwt secret is shorter than 32 bytes, please use a longer random secret");
            }
            secret.into_bytes()
        }
        None => {
            log::log_warn(&format!(
                "no jwt secret configured (env {} or jwt_secret in config.toml), using a random secret; tokens will be invalid after restart",
                JWT_SECRET_ENV
            ));
            let mut secret = vec![0u8; 64];
            OsRng.fill_bytes(&mut secret);
            secret
        }
    }
}

#[actix_web::main]
async fn main() -> io::Result<()> {
    // 初始化日志记录，可通过 RUST_LOG 环境变量调整级别
    env_logger::init_from_env(Env::default().default_filter_or("info"));

    let config = default_config().map_err(|e| io::Error::other(format!("{:?}", e)))?;

    middleware::auth::init_jwt(&resolve_jwt_secret(config));

    // 初始化数据库
    if let Err(e) = init() {
        log::log_err(&format!("init database error: {:?}", e));
        return Err(io::Error::other("init database error"));
    };

    // 启动定时任务
    job::account::start();

    let ip = "0.0.0.0";
    let port = 3000;
    let webdir = config.webdir.clone().unwrap_or("./web/".to_string());
    log::log_info(&format!("Server started on http://{}:{}, mapped to {}", ip, port, webdir));
    // 启动 HTTP 服务
    HttpServer::new(move || {
        let index_dir = webdir.clone();
        App::new()
            .wrap(
                Cors::default() // 使用 Bearer token 认证（非 cookie），允许跨域访问
                    .allow_any_origin()
                    .allow_any_method()
                    .allow_any_header(),
            )
            // 认证相关路由
            .route("/api/auth/me", web::get().to(handle_me))
            .route("/api/auth/login", web::post().to(handle_login))
            .route("/api/auth/register", web::post().to(handle_register))
            .route("/api/auth/logout", web::post().to(handle_logout))
            .route("/api/auth/refresh", web::post().to(handle_refresh))
            .route("/api/auth/verify", web::post().to(handle_verify))
            .route("/api/auth/password", web::put().to(handle_change_password))
            .route("/api/auth/reset-password", web::post().to(handle_reset_password))

            // 账户相关路由
            .route("/api/accounts", web::get().to(handle_list_accounts))
            .route("/api/accounts", web::post().to(handle_create_account))
            .route("/api/accounts/assets", web::get().to(handle_get_total_assets))
            .route("/api/accounts/{id}", web::get().to(handle_get_account))
            .route("/api/accounts/{id}", web::put().to(handle_update_account))
            .route("/api/accounts/{id}", web::delete().to(handle_delete_account))
            .route("/api/accounts/{id}/balance", web::get().to(handle_get_account_balance))
            .route("/api/flows", web::get().to(handle_list_account_flows))

            // 分类相关路由
            .route("/api/categories", web::get().to(handle_list_categories))
            .route("/api/categories", web::post().to(handle_create_category))
            .route("/api/categories/{id}", web::put().to(handle_update_category))
            .route("/api/categories/{id}", web::delete().to(handle_delete_category))

            // 账单相关路由
            .route("/api/bills", web::post().to(handle_create_bill))
            .route("/api/bills/batch", web::delete().to(handle_batch_delete_bills))
            .route("/api/bills/search", web::get().to(handle_search_bills))
            .route("/api/bills/top", web::get().to(handle_top_bills))
            .route("/api/bills/{id}", web::get().to(handle_get_bill))
            .route("/api/bills/{id}", web::put().to(handle_update_bill))
            .route("/api/bills/{id}", web::delete().to(handle_delete_bill))

            // 统计相关路由
            .route("/api/statistics/monthly", web::get().to(handle_monthly_statistics))
            .route("/api/statistics/trend", web::get().to(handle_trend_statistics))
            .route("/api/statistics/categories", web::get().to(handle_category_statistics))
            .route("/api/statistics/overview", web::get().to(handle_overview_statistics))
            .route("/api/statistics/yearly", web::get().to(handle_yearly_statistics))
            .route("/api/statistics/assets", web::get().to(handle_monthly_asset_statistics))

            // 模板相关路由
            .route("/api/templates", web::get().to(handle_list_templates))
            .route("/api/templates", web::post().to(handle_create_template))
            .route("/api/templates/all", web::get().to(handle_list_all_templates))
            .route("/api/templates/search", web::get().to(handle_search_templates))
            .route("/api/templates/by-type", web::get().to(handle_get_templates_by_type))
            .route("/api/templates/batch", web::delete().to(handle_batch_delete_templates))
            .route("/api/templates/{id}", web::get().to(handle_get_template))
            .route("/api/templates/{id}", web::put().to(handle_update_template))
            .route("/api/templates/{id}", web::delete().to(handle_delete_template))

            // 心跳路由
            .route("/api/ping", web::route().to(handle_ping))
            .wrap(Logger::default()) // 日志记录中间件
            .app_data(web::JsonConfig::default().error_handler(handle_json_error))
            .service(
                actix_files::Files::new("/", &webdir)
                    .index_file("index.html")
                    .default_handler(fn_service(move |req: ServiceRequest| {
                        let index = std::path::Path::new(&index_dir).join("index.html");
                        async move { spa_fallback(req, index).await }
                    })),
            )
    })
    .bind(format!("{}:{}", ip, port))?
    .run()
    .await
}

// 心跳
async fn handle_ping() -> HttpResponse {
    HttpResponse::Ok().json("pong")
}

/// 未匹配的请求：/api 下返回 404 json，其它路径返回前端 index.html（支持 SPA 路由刷新）
async fn spa_fallback(
    req: ServiceRequest,
    index: std::path::PathBuf,
) -> Result<ServiceResponse, actix_web::Error> {
    let (req, _) = req.into_parts();
    if req.path().starts_with("/api/") {
        let res = HttpResponse::NotFound().json(JsonResult::<()>::error("not found"));
        return Ok(ServiceResponse::new(req, res));
    }
    let res = match NamedFile::open_async(index).await {
        Ok(file) => file.into_response(&req),
        Err(_) => HttpResponse::NotFound().json(JsonResult::<()>::error("not found")),
    };
    Ok(ServiceResponse::new(req, res))
}

/// 请求体 JSON 解析失败：返回 400 及 json 格式的错误信息
fn handle_json_error(
    err: actix_web::error::JsonPayloadError,
    _req: &actix_web::HttpRequest,
) -> actix_web::Error {
    let message = err.to_string();
    InternalError::from_response(
        err,
        HttpResponse::BadRequest().json(JsonResult::<()>::error(&message)),
    )
    .into()
}
