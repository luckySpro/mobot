//! 老数据库升级：助手迁移要把已有的会话和任务归到默认助手，内容一条不少。
#![allow(clippy::unwrap_used)]

use mobot_storage::migration::Migrator;
use sea_orm::{ConnectionTrait, Database, DbBackend, Statement};
use sea_orm_migration::MigratorTrait;

#[tokio::test]
async fn assistants_migration_adopts_existing_conversations() {
    let mut opt = sea_orm::ConnectOptions::new("sqlite::memory:");
    opt.max_connections(1);
    let db = Database::connect(opt).await.unwrap();
    Migrator::up(&db, Some(4)).await.unwrap();
    let cols = "username, display_name, password_hash, role, disabled, created_at, updated_at";
    db.execute_unprepared(&format!(
        "INSERT INTO users (id, {cols}) VALUES (1, 'a', 'a', '', 'admin', 0, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z'),
                                               (2, 'b', 'b', '', 'member', 0, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z');
         INSERT INTO conversations (id, user_id, title, kind, created_at, updated_at) VALUES
           (1, 1, '老会话', 'chat', '2026-01-01', '2026-01-09'), (2, 1, '新会话', 'chat', '2026-01-02', '2026-01-03'),
           (3, 1, '早报', 'task', '2026-01-02', '2026-01-10'), (4, 1, '订阅', 'subscription', '2026-01-02', '2026-01-11');
         INSERT INTO messages (conversation_id, role, content, created_at) VALUES (1, 'user', '你好', '2026-01-01');"
    ))
    .await
    .unwrap();
    Migrator::up(&db, None).await.unwrap();
    let q = async |sql: &str| -> Vec<Vec<Option<i64>>> {
        db.query_all_raw(Statement::from_string(DbBackend::Sqlite, sql))
            .await
            .unwrap()
            .iter()
            .map(|r| {
                (0..2)
                    .map(|i| r.try_get_by_index::<Option<i64>>(i).unwrap())
                    .collect()
            })
            .collect()
    };
    let a = q("SELECT user_id, current_conversation_id FROM assistants WHERE is_primary = 1 ORDER BY user_id").await;
    assert_eq!(
        a,
        [[Some(1), Some(1)], [Some(2), None]],
        "每人一个，当前话题是最近用过的"
    );
    let c = q("SELECT c.id, a.user_id FROM conversations c LEFT JOIN assistants a ON a.id = c.assistant_id ORDER BY c.id").await;
    assert_eq!(
        c,
        [
            [Some(1), Some(1)],
            [Some(2), Some(1)],
            [Some(3), Some(1)],
            [Some(4), None]
        ]
    );
    let m = q("SELECT COUNT(*), 0 FROM messages").await;
    assert_eq!(m[0][0], Some(1));
}

#[tokio::test]
async fn ledger_rebuild_keeps_every_entry() {
    let mut opt = sea_orm::ConnectOptions::new("sqlite::memory:");
    opt.max_connections(1);
    let db = Database::connect(opt).await.unwrap();
    Migrator::up(&db, Some(7)).await.unwrap();
    db.execute_unprepared(
        "INSERT INTO users (id, username, display_name, password_hash, role, disabled, created_at, updated_at) VALUES (1, 'a', 'a', '', 'admin', 0, '', '');
         INSERT INTO ledger (id, user_id, kind, delta, run_id, share_id, note, created_at) VALUES (3, 1, 'grant', 100, NULL, NULL, 'n', ''), (9, 1, 'usage', -30, 5, 6, NULL, '');",
    )
    .await
    .unwrap();
    Migrator::up(&db, None).await.unwrap();
    db.execute_unprepared(
        "INSERT INTO ledger (user_id, kind, delta, created_at) VALUES (1, 'earn', 7, '')",
    )
    .await
    .unwrap();
    let r = db
        .query_one_raw(Statement::from_string(
            DbBackend::Sqlite,
            "SELECT SUM(delta), MAX(id), SUM(run_id * 10 + share_id) FROM ledger",
        ))
        .await
        .unwrap()
        .unwrap();
    let v: Vec<i64> = (0..3).map(|i| r.try_get_by_index(i).unwrap()).collect();
    assert_eq!(v, [77, 10, 56], "余额不变，编号接着往后");
}
