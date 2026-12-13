//! 实测（1.0 切片）：apalis 任务队列与业务写入共用同一个 SQLite 文件时互不阻塞。

use apalis::prelude::*;
use mobot_scheduler::{SqliteStorage, prepare};
use mobot_storage::Db;
use sea_orm::{ConnectionTrait, Statement};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

static DONE: AtomicUsize = AtomicUsize::new(0);
const JOBS: usize = 30;

async fn job(n: u32, db: Data<Db>, worker: WorkerContext) -> Result<(), BoxDynError> {
    // 任务本身也写业务表，走业务写连接。
    db.write
        .execute_raw(Statement::from_sql_and_values(
            sea_orm::DbBackend::Sqlite,
            "INSERT INTO spike(src, n) VALUES ('job', ?)",
            [n.into()],
        ))
        .await?;
    if DONE.fetch_add(1, Ordering::SeqCst) + 1 == JOBS {
        worker.stop()?;
    }
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn jobs_and_business_writes_share_one_file() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = Db::open(&dir.path().join("mobot.db")).await.expect("open");
    db.write
        .execute_unprepared("CREATE TABLE spike(id INTEGER PRIMARY KEY, src TEXT, n INTEGER)")
        .await
        .expect("ddl");

    let pool = prepare(&db).await.expect("prepare");
    let mut backend = SqliteStorage::new(&pool);
    for n in 0..JOBS as u32 {
        backend.push(n).await.expect("push");
    }

    // 同时进行大量业务写入
    let writer = {
        let db = db.clone();
        tokio::spawn(async move {
            for n in 0..300 {
                db.write
                    .execute_raw(Statement::from_sql_and_values(
                        sea_orm::DbBackend::Sqlite,
                        "INSERT INTO spike(src, n) VALUES ('api', ?)",
                        [n.into()],
                    ))
                    .await
                    .expect("业务写入不应失败");
            }
        })
    };

    let started = Instant::now();
    let worker = WorkerBuilder::new("spike")
        .backend(backend)
        .data(db.clone())
        .build(job);
    tokio::time::timeout(Duration::from_secs(30), worker.run())
        .await
        .expect("30 秒内应处理完")
        .expect("worker");
    writer.await.expect("writer");

    let count = |src: &'static str| {
        let db = db.clone();
        async move {
            db.read
                .query_one_raw(Statement::from_sql_and_values(
                    sea_orm::DbBackend::Sqlite,
                    "SELECT COUNT(*) AS c FROM spike WHERE src = ?",
                    [src.into()],
                ))
                .await
                .expect("q")
                .expect("row")
                .try_get::<i64>("", "c")
                .expect("c")
        }
    };
    assert_eq!(count("job").await, JOBS as i64);
    assert_eq!(count("api").await, 300);
    let mode = db
        .read
        .query_one_raw(Statement::from_string(
            sea_orm::DbBackend::Sqlite,
            "PRAGMA journal_mode",
        ))
        .await
        .expect("q")
        .expect("row")
        .try_get::<String>("", "journal_mode")
        .expect("mode");
    assert_eq!(mode, "wal");
    eprintln!(
        "{JOBS} 个任务 + 300 次业务写入，用时 {:?}",
        started.elapsed()
    );
}
