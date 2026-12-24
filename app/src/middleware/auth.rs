use std::future::{Ready, ready};
use std::sync::OnceLock;

use actix_web::{Error, FromRequest, HttpRequest, HttpResponse, error::InternalError};
use jsonwebtoken::{
    Algorithm, DecodingKey, EncodingKey, Header, Validation, errors::Error as JwtError,
};
use serde::{Deserialize, Serialize};

use crate::{JsonResult, model::User};

const ISSUER: &str = "billreco";
/// 普通登录 token 有效期：7 天
pub const EXPIRE_SECS: i64 = 3600 * 24 * 7;
/// "记住我" token 有效期：365 天
pub const REMEMBER_EXPIRE_SECS: i64 = 3600 * 24 * 365;

#[derive(Debug, Deserialize, Serialize)]
pub struct Claims {
    iss: String,
    /// 签发时间（秒）
    pub iat: i64,
    /// 过期时间（秒）
    pub exp: i64,
    /// 保存的用户id
    pub id: i32,
}

/// JWT 签发与校验
pub struct JwtCodec {
    encoding: EncodingKey,
    decoding: DecodingKey,
}

impl JwtCodec {
    pub fn new(secret: &[u8]) -> Self {
        Self {
            encoding: EncodingKey::from_secret(secret),
            decoding: DecodingKey::from_secret(secret),
        }
    }

    /// 为用户签发 token，`now` 为当前时间戳（秒）
    pub fn issue(&self, user_id: i32, remember: bool, now: i64) -> Result<String, JwtError> {
        let ttl = if remember { REMEMBER_EXPIRE_SECS } else { EXPIRE_SECS };
        let claims = Claims {
            iss: ISSUER.to_string(),
            iat: now,
            exp: now + ttl,
            id: user_id,
        };
        jsonwebtoken::encode(&Header::new(Algorithm::HS512), &claims, &self.encoding)
    }

    /// 校验 token（签名、签发者、过期时间），返回其中的声明
    pub fn verify(&self, token: &str) -> Result<Claims, JwtError> {
        let mut validation = Validation::new(Algorithm::HS512);
        validation.set_issuer(&[ISSUER]);
        jsonwebtoken::decode::<Claims>(token, &self.decoding, &validation).map(|data| data.claims)
    }
}

static JWT: OnceLock<JwtCodec> = OnceLock::new();

/// 启动时初始化全局 JWT 密钥，只有第一次调用生效
pub fn init_jwt(secret: &[u8]) {
    let _ = JWT.set(JwtCodec::new(secret));
}

/// 获取全局 JWT 编解码器，必须先调用 [`init_jwt`]
pub fn jwt() -> &'static JwtCodec {
    JWT.get().expect("jwt secret is not initialized")
}

/// 从请求头 `Authorization: Bearer <token>` 中取出 token
pub fn bearer_token(req: &HttpRequest) -> Option<&str> {
    req.headers()
        .get("Authorization")?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
        .map(str::trim)
        .filter(|t| !t.is_empty())
}

fn unauthorized(message: &str) -> Error {
    InternalError::from_response(
        message.to_string(),
        HttpResponse::Unauthorized().json(JsonResult::<()>::error(message)),
    )
    .into()
}

impl FromRequest for User {
    type Error = Error;

    type Future = Ready<Result<Self, Self::Error>>;

    fn from_request(req: &HttpRequest, _payload: &mut actix_web::dev::Payload) -> Self::Future {
        ready(match bearer_token(req) {
            None => Err(unauthorized("Authorization Not Found")),
            Some(token) => match jwt().verify(token) {
                Ok(claims) => Ok(User {
                    id: claims.id,
                    ..User::default()
                }),
                Err(_) => Err(unauthorized("Invalid Authorization")),
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lib_date::Calendar;

    fn now() -> i64 {
        Calendar::now().timestamp()
    }

    #[test]
    fn issued_token_verifies_and_carries_user_id() {
        let codec = JwtCodec::new(b"test-secret-test-secret-test-secret");
        let token = codec.issue(42, false, now()).unwrap();
        assert_eq!(codec.verify(&token).unwrap().id, 42);
    }

    #[test]
    fn expiry_is_seven_days_or_one_year_in_seconds() {
        let codec = JwtCodec::new(b"test-secret-test-secret-test-secret");
        let t = now();
        let short = codec.verify(&codec.issue(1, false, t).unwrap()).unwrap();
        assert_eq!(short.exp - t, 7 * 24 * 3600);
        let long = codec.verify(&codec.issue(1, true, t).unwrap()).unwrap();
        assert_eq!(long.exp - t, 365 * 24 * 3600);
    }

    #[test]
    fn expired_token_is_rejected() {
        let codec = JwtCodec::new(b"test-secret-test-secret-test-secret");
        let token = codec.issue(1, false, now() - 8 * 24 * 3600).unwrap();
        assert!(codec.verify(&token).is_err());
    }

    #[test]
    fn token_signed_with_another_secret_is_rejected() {
        let a = JwtCodec::new(b"secret-a-secret-a-secret-a-secret-a");
        let b = JwtCodec::new(b"secret-b-secret-b-secret-b-secret-b");
        let token = a.issue(1, false, now()).unwrap();
        assert!(b.verify(&token).is_err());
    }

    #[test]
    fn malformed_token_is_rejected() {
        let codec = JwtCodec::new(b"test-secret-test-secret-test-secret");
        assert!(codec.verify("1-1700000000").is_err());
        assert!(codec.verify("").is_err());
    }
}
