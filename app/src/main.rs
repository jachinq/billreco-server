#![allow(dead_code)]

use actix_cors::Cors;
use actix_files::NamedFile;
use actix_web::middleware::Logger;
use actix_web::{web, App, HttpServer};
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
mod model;

use controller_account::*;
use controller_bill::*;
use controller_category::*;
use controller_auth::*;
use controller_statistics::*;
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


    let web_dir = "";
    let ip = "127.0.0.1";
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
            .route("/auth/me", web::get().to(handle_me))
            .wrap(Logger::default()) // 日志记录中间件
            .app_data(web::JsonConfig::default().error_handler(handle_server_error)) //
            .app_data(web::Data::new(AppState {}))
            
            .service(actix_files::Files::new("/", &web_dir).index_file("index.html"))
            .default_service(web::get().to(handle_all_others))
    })
    .bind(&format!("{}:{}", ip, port))?
    .run()
    .await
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