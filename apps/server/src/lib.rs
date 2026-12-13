//! mobot 服务：Axum 路由、认证、多用户与设置中心。

pub mod auth;
pub mod crypto;
pub mod error;
pub mod routes;
pub mod settings;
pub mod users;
pub mod web;

use mobot_storage::Db;
use std::path::PathBuf;
use std::sync::Arc;

pub use routes::app;

pub struct Config {
    pub data_dir: PathBuf,
}

#[derive(Clone)]
pub struct AppState {
    pub db: Db,
    pub crypto: Arc<crypto::Crypto>,
    pub login_guard: Arc<auth::LoginGuard>,
}

impl AppState {
    pub async fn open(cfg: &Config) -> anyhow::Result<Self> {
        let db = Db::open(&cfg.data_dir.join("mobot.db")).await?;
        let crypto = crypto::Crypto::load_or_create(&cfg.data_dir)?;
        Ok(AppState {
            db,
            crypto: Arc::new(crypto),
            login_guard: Arc::new(auth::LoginGuard::default()),
        })
    }
}

/// RFC 3339 时间字符串。
pub fn fmt_time(t: time::OffsetDateTime) -> String {
    t.format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}
