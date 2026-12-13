//! 认证：argon2 密码、设备令牌（只存 SHA-256）、请求提取器与登录失败限流。

use crate::AppState;
use crate::error::{AppError, AppResult};
use argon2::Argon2;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use mobot_core::user::Role;
use mobot_storage::entity::{device_token, user};
use rand::RngCore;
use rand::rngs::OsRng;
use sea_orm::{ActiveModelTrait, ColumnTrait, EntityTrait, QueryFilter, Set};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub fn hash_password(pw: &str) -> anyhow::Result<String> {
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(pw.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| anyhow::anyhow!("密码哈希失败：{e}"))
}

pub fn verify_password(pw: &str, hash: &str) -> bool {
    PasswordHash::new(hash)
        .is_ok_and(|h| Argon2::default().verify_password(pw.as_bytes(), &h).is_ok())
}

/// 用不存在的用户登录时也做一次哈希校验，避免通过响应时间探测用户名。
pub fn dummy_verify(pw: &str) {
    static DUMMY: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let h = DUMMY.get_or_init(|| hash_password("mobot-dummy-password").unwrap_or_default());
    let _ = verify_password(pw, h);
}

/// 生成新令牌：返回（明文，摘要）。明文前缀 `mb_` 便于在日志和密钥扫描中识别。
pub fn new_token() -> (String, String) {
    let mut b = [0u8; 32];
    OsRng.fill_bytes(&mut b);
    let plain = format!("mb_{}", URL_SAFE_NO_PAD.encode(b));
    let digest = token_digest(&plain);
    (plain, digest)
}

pub fn token_digest(plain: &str) -> String {
    hex(&Sha256::digest(plain.as_bytes()))
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// 已登录的用户。所有业务查询都以 `user.id` 过滤，保证用户之间数据隔离。
#[derive(Clone, Debug)]
pub struct CurrentUser {
    pub user: user::Model,
    pub role: Role,
    pub token_id: i64,
}

impl FromRequestParts<AppState> for CurrentUser {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> AppResult<Self> {
        let raw = parts
            .headers
            .get(axum::http::header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .ok_or(AppError::Unauthorized)?;
        let digest = token_digest(raw.trim());
        let now = mobot_storage::now();
        let tok = device_token::Entity::find()
            .filter(device_token::Column::TokenHash.eq(digest))
            .one(&state.db.read)
            .await?
            .filter(|t| t.expires_at > now)
            .ok_or(AppError::Unauthorized)?;
        let u = user::Entity::find_by_id(tok.user_id)
            .one(&state.db.read)
            .await?
            .filter(|u| !u.disabled)
            .ok_or(AppError::Unauthorized)?;
        let role = Role::parse(&u.role).ok_or(AppError::Unauthorized)?;
        // 最近使用时间精确到 10 分钟即可，减少写入。
        if tok
            .last_used_at
            .is_none_or(|t| now - t > time::Duration::minutes(10))
        {
            let id = tok.id;
            let mut am: device_token::ActiveModel = tok.into();
            am.last_used_at = Set(Some(now));
            if let Err(e) = am.update(&state.db.write).await {
                tracing::warn!(error = %e, token_id = id, "更新令牌使用时间失败");
            }
            return Ok(CurrentUser {
                user: u,
                role,
                token_id: id,
            });
        }
        Ok(CurrentUser {
            user: u,
            role,
            token_id: tok.id,
        })
    }
}

/// 只有管理员能通过的提取器。
pub struct AdminUser(pub CurrentUser);

impl FromRequestParts<AppState> for AdminUser {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> AppResult<Self> {
        let u = CurrentUser::from_request_parts(parts, state).await?;
        if u.role != Role::Admin {
            return Err(AppError::Forbidden);
        }
        Ok(AdminUser(u))
    }
}

/// 按用户名限制登录失败：15 分钟内失败 10 次即锁 15 分钟。进程内存实现，单实例足够。
#[derive(Default)]
pub struct LoginGuard {
    fails: Mutex<HashMap<String, (u32, Instant)>>,
}

const MAX_FAILS: u32 = 10;
const WINDOW: Duration = Duration::from_secs(15 * 60);

impl LoginGuard {
    pub fn check(&self, username: &str) -> AppResult<()> {
        let map = self.fails.lock().unwrap_or_else(|p| p.into_inner());
        if let Some((n, since)) = map.get(username)
            && *n >= MAX_FAILS
            && since.elapsed() < WINDOW
        {
            let left = (WINDOW - since.elapsed()).as_secs().div_ceil(60);
            return Err(AppError::TooManyAttempts(left));
        }
        Ok(())
    }

    pub fn fail(&self, username: &str) {
        let mut map = self.fails.lock().unwrap_or_else(|p| p.into_inner());
        let e = map
            .entry(username.to_string())
            .or_insert((0, Instant::now()));
        if e.1.elapsed() >= WINDOW {
            *e = (0, Instant::now());
        }
        e.0 += 1;
    }

    pub fn success(&self, username: &str) {
        self.fails
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(username);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_roundtrip() {
        let h = hash_password("correct horse").expect("hash");
        assert!(verify_password("correct horse", &h));
        assert!(!verify_password("wrong", &h));
        assert!(!verify_password("x", "not-a-hash"));
    }

    #[test]
    fn tokens_are_unique_and_hashed() {
        let (a, ha) = new_token();
        let (b, _) = new_token();
        assert_ne!(a, b);
        assert!(a.starts_with("mb_"));
        assert_eq!(token_digest(&a), ha);
        assert_eq!(ha.len(), 64);
    }

    #[test]
    fn guard_locks_after_max_fails() {
        let g = LoginGuard::default();
        for _ in 0..MAX_FAILS {
            assert!(g.check("u").is_ok());
            g.fail("u");
        }
        assert!(matches!(g.check("u"), Err(AppError::TooManyAttempts(_))));
        assert!(g.check("other").is_ok());
        g.success("u");
        assert!(g.check("u").is_ok());
    }
}
