use argon2::{
    Argon2,
    password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString, rand_core::OsRng},
};

/// 密码校验结果
#[derive(Debug, PartialEq, Eq)]
pub enum PasswordCheck {
    /// 密码正确
    Valid,
    /// 密码正确，但存储的是旧的 MD5 哈希，应升级为 argon2
    ValidNeedsRehash,
    /// 密码错误
    Invalid,
}

/// 使用 argon2（随机盐）生成密码哈希，返回 PHC 格式字符串
pub fn hash_password(password: &str) -> String {
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .expect("argon2 hashing with default params never fails")
        .to_string()
}

/// 历史遗留的无盐 MD5 哈希：32 位十六进制
fn is_legacy_md5(stored: &str) -> bool {
    stored.len() == 32 && stored.chars().all(|c| c.is_ascii_hexdigit())
}

/// 校验密码，兼容历史遗留的无盐 MD5 哈希
pub fn verify_password(password: &str, stored: &str) -> PasswordCheck {
    if is_legacy_md5(stored) {
        let md5 = format!("{:x}", md5::compute(password.as_bytes()));
        return if md5.eq_ignore_ascii_case(stored) {
            PasswordCheck::ValidNeedsRehash
        } else {
            PasswordCheck::Invalid
        };
    }
    match PasswordHash::new(stored) {
        Ok(hash) if Argon2::default()
            .verify_password(password.as_bytes(), &hash)
            .is_ok() =>
        {
            PasswordCheck::Valid
        }
        _ => PasswordCheck::Invalid,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashed_password_verifies_and_wrong_password_is_rejected() {
        let hash = hash_password("s3cret!");
        assert_eq!(verify_password("s3cret!", &hash), PasswordCheck::Valid);
        assert_eq!(verify_password("s3cret?", &hash), PasswordCheck::Invalid);
    }

    #[test]
    fn hashes_are_salted_argon2() {
        let a = hash_password("same");
        let b = hash_password("same");
        assert_ne!(a, b);
        assert!(a.starts_with("$argon2"));
    }

    #[test]
    fn legacy_md5_hash_is_accepted_and_flagged_for_rehash() {
        // md5("demo123")
        let legacy = "62cc2d8b4bf2d8728120d052163a77df";
        assert_eq!(verify_password("demo123", legacy), PasswordCheck::ValidNeedsRehash);
        assert_eq!(verify_password("demo124", legacy), PasswordCheck::Invalid);
    }

    #[test]
    fn garbage_stored_hash_is_rejected() {
        assert_eq!(verify_password("x", ""), PasswordCheck::Invalid);
        assert_eq!(verify_password("x", "not-a-hash"), PasswordCheck::Invalid);
    }
}
