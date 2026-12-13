//! 调度：apalis 任务表与业务表在同一个 SQLite 文件里（D10）。
//!
//! 注意：不要调用 `SqliteStorage::setup`——它会在连接上设置 `PRAGMA synchronous = OFF`，
//! 断电时可能丢任务。这里只执行 apalis 自带的表结构迁移，连接参数沿用 `mobot-storage`
//! （WAL + synchronous = NORMAL）。

use mobot_storage::Db;

pub use apalis_sqlite::SqliteStorage;

/// 在业务数据库文件上准备任务队列表，返回给队列专用的连接池。
pub async fn prepare(db: &Db) -> anyhow::Result<apalis_sqlite::SqlitePool> {
    let pool = db.extra_pool(2).await?;
    SqliteStorage::<()>::migrations().run(&pool).await?;
    Ok(pool)
}
