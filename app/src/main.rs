#![allow(dead_code)]

use actix_cors::Cors;
use actix_files::NamedFile;
use actix_web::middleware::Logger;
use actix_web::{web, App, HttpResponse, HttpServer};
use app::JsonResult;
use env_logger::Env;
use lib_log::log;
use serde::{Deserialize, Serialize};
use std::io;
use std::path::Path;

mod controller_account;
mod controller_bill;
mod controller_category;
mod controller_auth;
mod controller_statistics;
mod controller_template;
mod model;
mod middleware;
mod utils;

use controller_account::*;
use controller_bill::*;
use controller_category::*;
use controller_auth::*;
use controller_statistics::*;
use controller_template::*;
use model::*;

// 应用状态
#[derive(Clone, Debug, Deserialize, Serialize, Default)]
struct AppState {
}

#[actix_web::main]
async fn main() -> io::Result<()> {
    // 初始化日志记录
    unsafe {
        std::env::set_var("RUST_LOG", "debug");
    }
    env_logger::init_from_env(Env::default().default_filter_or("info"));

    // 初始化数据库表
    if let Err(e) = init_table() {
        log::log_err(&format!("init_table error: {:?}", e));
        return Err(io::Error::new(io::ErrorKind::Other, "init_table error"));
    };
    if let Err(e) = init_data() {
        log::log_err(&format!("init_table error: {:?}", e));
        return Err(io::Error::new(io::ErrorKind::Other, "init_table error"));
    };


    let ip = "0.0.0.0";
    let port = 3000;
    log::log_info(&format!("Server started on http://{}:{}", ip, port));
    // 启动 HTTP 服务
    HttpServer::new(move || {
        App::new()
            .wrap(
                Cors::default() // 添加 CORS 中间件
                    .allow_any_origin() // 允许所有来源的跨域请求，你可以根据需要更改为特定的域名
                    .allow_any_method() // 允许所有方法，如 GET, POST, PUT, DELETE 等
                    .allow_any_header(), // 允许所有请求头，你可以根据需要更改为特定的请求头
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
            
            // 分类相关路由
            .route("/api/categories", web::get().to(handle_list_categories))
            .route("/api/categories", web::post().to(handle_create_category))
            .route("/api/categories/stats", web::get().to(handle_get_category_stats))
            .route("/api/categories/{id}", web::put().to(handle_update_category))
            .route("/api/categories/{id}", web::delete().to(handle_delete_category))
            
            // 账单相关路由
            .route("/api/bills", web::get().to(handle_list_bills))
            .route("/api/bills", web::post().to(handle_create_bill))
            .route("/api/bills/batch", web::delete().to(handle_batch_delete_bills))
            .route("/api/bills/recent", web::get().to(handle_recent_bills))
            .route("/api/bills/search", web::get().to(handle_search_bills))
            .route("/api/bills/{id}", web::get().to(handle_get_bill))
            .route("/api/bills/{id}", web::put().to(handle_update_bill))
            .route("/api/bills/{id}", web::delete().to(handle_delete_bill))
            
            // 统计相关路由
            .route("/api/statistics", web::get().to(handle_get_statistics))
            .route("/api/statistics/monthly", web::get().to(handle_monthly_statistics))
            .route("/api/statistics/trend", web::get().to(handle_trend_statistics))
            .route("/api/statistics/categories", web::get().to(handle_category_statistics))
            .route("/api/statistics/current-month", web::get().to(handle_current_month_statistics))
            .route("/api/statistics/yearly", web::get().to(handle_yearly_statistics))
            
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
            .app_data(web::JsonConfig::default().error_handler(handle_server_error)) //
            .app_data(web::Data::new(AppState {}))
            
            
            // .service(actix_files::Files::new("/", &web_dir).index_file("index.html"))
            .default_service(web::get().to(handle_all_others))
    })
    .bind(&format!("{}:{}", ip, port))?
    .run()
    .await
}

// 心跳
async fn handle_ping() -> HttpResponse {
    HttpResponse::Ok().json("pong")
}

// 处理所有其他请求，重定向到 index.html
async fn handle_all_others(_app_data: web::Data<AppState>) -> Result<NamedFile, actix_web::Error> {
    let web_path = "";
    let index_path = format!("{}/index.html", web_path);
    let path = Path::new(&index_path);
    NamedFile::open(path).map_err(|_| actix_web::error::ErrorNotFound("index.html not found"))
}

fn handle_server_error(
    err: actix_web::error::JsonPayloadError,
    _req: &actix_web::HttpRequest,
) -> actix_web::Error {
    let err2 = JsonResult::<()>::error(&err.to_string());
    let err2 = serde_json::to_string(&err2).unwrap_or_default();

    actix_web::error::ErrorInternalServerError(err2)
}