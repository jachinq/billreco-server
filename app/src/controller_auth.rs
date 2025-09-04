// 用户相关接口
#![allow(dead_code, unused_variables)]

use actix_web::{HttpResponse, Responder};

use crate::{JsonResult, model::User};

use lib_sql::{sources::Dao, traits::CommInterface};

pub async fn handle_me() -> impl Responder {
    let dao = Dao::new();
    if let Err(e) = dao {
        return HttpResponse::InternalServerError()
            .json(JsonResult::<()>::error(&format!("Error: {:?}", e)));
    }
    let dao = dao.unwrap();

    let result = dao.list_all::<User>();
    match result {
        Ok(list) => {

            // 获取当前用户
            let user = list.iter().find(|u| u.id == 1);
            if let None = user {
                return HttpResponse::NotFound()
                    .json(JsonResult::<()>::error("User not found"));
            }
            let user = user.unwrap().clone();
            HttpResponse::Ok().json(JsonResult::<User>::success(user))
        },
        Err(e) => HttpResponse::InternalServerError()
            .json(JsonResult::<()>::error(&format!("Error: {:?}", e))),
    }
}
