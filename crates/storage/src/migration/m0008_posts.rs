use sea_orm_migration::prelude::*;

pub struct Migration;

impl MigrationName for Migration {
    fn name(&self) -> &str {
        "m0008_posts"
    }
}

/// 作品：某次结果或回答的公开快照。
/// `private_use`：生成时用到的私人内容，逗号分隔 memory / credential；空串表示没用到，NULL 表示旧数据、没有记录。
/// 账本多两种账目：purchase 付费订阅支出、earn 付费订阅收入。CHECK 约束改不了，只能重建表（没有别的表引用它）。
/// `shares.after_run_id`：分享之前的运行结果不给别人看。已有的分享从升级时算起。
const UP: &str = r#"
CREATE TABLE posts (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    owner_id    INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    source      TEXT    NOT NULL CHECK (source IN ('run', 'message')),
    source_id   INTEGER NOT NULL,
    task_id     INTEGER,
    title       TEXT    NOT NULL,
    description TEXT    NOT NULL DEFAULT '',
    category    TEXT    NOT NULL,
    content     TEXT    NOT NULL,
    enabled     INTEGER NOT NULL DEFAULT 1,
    created_at  TEXT    NOT NULL,
    updated_at  TEXT    NOT NULL,
    UNIQUE (source, source_id)
);
CREATE INDEX idx_posts_owner ON posts(owner_id);

CREATE TABLE post_saves (
    post_id    INTEGER NOT NULL REFERENCES posts(id) ON DELETE CASCADE,
    user_id    INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    created_at TEXT    NOT NULL,
    PRIMARY KEY (post_id, user_id)
);

ALTER TABLE runs ADD COLUMN private_use TEXT;
ALTER TABLE messages ADD COLUMN private_use TEXT;

ALTER TABLE shares ADD COLUMN price INTEGER NOT NULL DEFAULT 0;
ALTER TABLE shares ADD COLUMN allow_copy INTEGER NOT NULL DEFAULT 0;
ALTER TABLE shares ADD COLUMN after_run_id INTEGER NOT NULL DEFAULT 0;
UPDATE shares SET after_run_id = COALESCE((SELECT MAX(id) FROM runs), 0);

ALTER TABLE subscriptions ADD COLUMN agreed_price INTEGER NOT NULL DEFAULT 0;
ALTER TABLE subscriptions ADD COLUMN agreed_schedule TEXT NOT NULL DEFAULT '';
ALTER TABLE subscriptions ADD COLUMN asked TEXT NOT NULL DEFAULT '';

CREATE TABLE ledger_new (
    id               INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id          INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    kind             TEXT    NOT NULL CHECK (kind IN ('grant', 'usage', 'topup', 'redeem', 'adjust', 'purchase', 'earn')),
    delta            INTEGER NOT NULL,
    key_source       TEXT    CHECK (key_source IN ('platform', 'own')),
    model            TEXT,
    input_tokens     INTEGER,
    output_tokens    INTEGER,
    cached_tokens    INTEGER,
    multiplier_milli INTEGER,
    estimated        INTEGER NOT NULL DEFAULT 0,
    message_id       INTEGER,
    note             TEXT,
    actor_id         INTEGER,
    created_at       TEXT    NOT NULL,
    run_id           INTEGER,
    share_id         INTEGER
);
INSERT INTO ledger_new (id, user_id, kind, delta, key_source, model, input_tokens, output_tokens, cached_tokens, multiplier_milli,
                        estimated, message_id, note, actor_id, created_at, run_id, share_id)
SELECT id, user_id, kind, delta, key_source, model, input_tokens, output_tokens, cached_tokens, multiplier_milli,
       estimated, message_id, note, actor_id, created_at, run_id, share_id FROM ledger;
DROP TABLE ledger;
ALTER TABLE ledger_new RENAME TO ledger;
CREATE INDEX idx_ledger_user ON ledger(user_id, id);
CREATE INDEX idx_ledger_user_time ON ledger(user_id, created_at);
"#;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager.get_connection().execute_unprepared(UP).await?;
        Ok(())
    }

    /// 账本保留新表：里面可能已有新种类的账目，缩回去会丢账。
    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                "DROP TABLE post_saves; DROP TABLE posts;
                 ALTER TABLE runs DROP COLUMN private_use; ALTER TABLE messages DROP COLUMN private_use;
                 ALTER TABLE shares DROP COLUMN price; ALTER TABLE shares DROP COLUMN allow_copy;
                 ALTER TABLE shares DROP COLUMN after_run_id;
                 ALTER TABLE subscriptions DROP COLUMN agreed_price; ALTER TABLE subscriptions DROP COLUMN agreed_schedule;
                 ALTER TABLE subscriptions DROP COLUMN asked;",
            )
            .await?;
        Ok(())
    }
}
