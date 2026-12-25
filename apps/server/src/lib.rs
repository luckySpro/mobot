//! mobot 服务：Axum 路由、认证、多用户与设置中心。

pub mod approvals;
pub mod assistants;
pub mod auth;
pub mod chat;
pub mod chat_tools;
pub mod crypto;
pub mod digest;
pub mod egress;
pub mod error;
pub mod llm;
pub mod memory;
pub mod notify;
pub mod posts;
pub mod providers;
pub mod push;
pub mod quota;
pub mod routes;
pub mod sandbox;
pub mod settings;
pub mod shares;
pub mod skills;
pub mod sql;
pub mod tasks;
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
    pub http: reqwest::Client,
    /// 正在生成的回答，按会话登记，用来停下和避免同一会话并发生成。
    pub replies: chat::Replies,
    /// 同时执行的定时运行数上限。
    pub run_slots: Arc<tokio::sync::Semaphore>,
    /// 调度器心跳（Unix 秒），0 表示还没跑过。
    pub last_tick: Arc<std::sync::atomic::AtomicI64>,
    /// 上次发调度告警的时间（Unix 秒）。
    pub last_alert: Arc<std::sync::atomic::AtomicI64>,
}

impl AppState {
    pub async fn open(cfg: &Config) -> anyhow::Result<Self> {
        let db = Db::open(&cfg.data_dir.join("mobot.db")).await?;
        let crypto = crypto::Crypto::load_or_create(&cfg.data_dir)?;
        let state = AppState {
            db,
            crypto: Arc::new(crypto),
            login_guard: Arc::new(auth::LoginGuard::default()),
            http: llm::client(),
            replies: chat::Replies::default(),
            run_slots: Arc::new(tokio::sync::Semaphore::new(4)),
            last_tick: Arc::new(std::sync::atomic::AtomicI64::new(0)),
            last_alert: Arc::new(std::sync::atomic::AtomicI64::new(0)),
        };
        let granted = quota::backfill_signup_grants(&state)
            .await
            .map_err(|e| anyhow::anyhow!(e.message()))?;
        if granted > 0 {
            tracing::info!(count = granted, "补发开户赠送额度");
        }
        let interrupted = chat::mark_interrupted(&state)
            .await
            .map_err(|e| anyhow::anyhow!(e.message()))?;
        if interrupted > 0 {
            tracing::warn!(count = interrupted, "上次退出时有回答未完成，已标记为中断");
        }
        let runs = tasks::mark_interrupted(&state)
            .await
            .map_err(|e| anyhow::anyhow!(e.message()))?;
        if runs > 0 {
            tracing::warn!(count = runs, "上次退出时有定时运行未完成，已标记为中断");
        }
        let resumed = approvals::recover(&state)
            .await
            .map_err(|e| anyhow::anyhow!(e.message()))?;
        if resumed > 0 {
            tracing::warn!(
                count = resumed,
                "上次退出前已处理的审批没来得及接着运行，现在补做"
            );
        }
        Ok(state)
    }
}

/// RFC 3339 时间字符串。
pub fn fmt_time(t: time::OffsetDateTime) -> String {
    t.format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}
