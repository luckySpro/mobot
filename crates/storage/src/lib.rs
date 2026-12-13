//! 存储层：一个 SQLite 文件（WAL），读连接池 + 单条写连接。
//!
//! 写操作统一走 `Db::write`，相当于串行写队列，避免 `database is locked`；
//! 后续 apalis 的任务表也放在同一个文件（D10）。

pub mod entity;
pub mod migration;

use anyhow::Context;
use sea_orm::sqlx::sqlite::{
    SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous,
};
use sea_orm::{DatabaseConnection, SqlxSqliteConnector};
use sea_orm_migration::MigratorTrait;
use std::path::Path;
use std::time::Duration;

#[derive(Clone)]
pub struct Db {
    /// 只读查询用的连接池。
    pub read: DatabaseConnection,
    /// 唯一的写连接；事务也在这里开。
    pub write: DatabaseConnection,
}

impl Db {
    /// 打开（不存在则创建）数据库文件并执行迁移。
    pub async fn open(path: &Path) -> anyhow::Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)
                .with_context(|| format!("创建数据目录 {}", dir.display()))?;
        }
        let opts = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal)
            .foreign_keys(true)
            .busy_timeout(Duration::from_secs(5));
        let write_pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(opts.clone())
            .await
            .with_context(|| format!("打开数据库 {}", path.display()))?;
        let read_pool = SqlitePoolOptions::new()
            .max_connections(8)
            .connect_with(opts.read_only(false))
            .await?;
        let db = Db {
            read: SqlxSqliteConnector::from_sqlx_sqlite_pool(read_pool),
            write: SqlxSqliteConnector::from_sqlx_sqlite_pool(write_pool),
        };
        migration::Migrator::up(&db.write, None)
            .await
            .context("执行数据库迁移")?;
        tracing::info!(path = %path.display(), "数据库就绪");
        Ok(db)
    }
}

/// 当前时间（UTC）。
pub fn now() -> time::OffsetDateTime {
    time::OffsetDateTime::now_utc()
}
