use sea_orm_migration::prelude::*;

pub struct Migration;

impl MigrationName for Migration {
    fn name(&self) -> &str {
        "m0002_llm"
    }
}

// 时间统一存 UTC 的 `YYYY-MM-DDTHH:MM:SSZ`，可直接按字符串比较。
const UP: &str = r#"
CREATE TABLE providers (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    name       TEXT    NOT NULL UNIQUE,
    kind       TEXT    NOT NULL CHECK (kind IN ('openai', 'anthropic')),
    base_url   TEXT    NOT NULL,
    api_key    TEXT    NOT NULL DEFAULT '',
    enabled    INTEGER NOT NULL DEFAULT 1,
    created_at TEXT    NOT NULL,
    updated_at TEXT    NOT NULL
);

CREATE TABLE models (
    id               INTEGER PRIMARY KEY AUTOINCREMENT,
    provider_id      INTEGER NOT NULL REFERENCES providers(id) ON DELETE CASCADE,
    model            TEXT    NOT NULL,
    label            TEXT    NOT NULL,
    multiplier_milli INTEGER NOT NULL DEFAULT 1000 CHECK (multiplier_milli BETWEEN 0 AND 1000000),
    enabled          INTEGER NOT NULL DEFAULT 1,
    is_default       INTEGER NOT NULL DEFAULT 0,
    created_at       TEXT    NOT NULL,
    UNIQUE (provider_id, model)
);

CREATE TABLE user_keys (
    user_id    INTEGER PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    kind       TEXT    NOT NULL CHECK (kind IN ('openai', 'anthropic')),
    base_url   TEXT    NOT NULL,
    api_key    TEXT    NOT NULL,
    model      TEXT    NOT NULL,
    enabled    INTEGER NOT NULL DEFAULT 1,
    updated_at TEXT    NOT NULL
);

CREATE TABLE conversations (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id    INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    assistant  TEXT    NOT NULL DEFAULT 'mo',
    title      TEXT    NOT NULL,
    created_at TEXT    NOT NULL,
    updated_at TEXT    NOT NULL
);
CREATE INDEX idx_conversations_user ON conversations(user_id, updated_at);

CREATE TABLE messages (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    conversation_id INTEGER NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    role            TEXT    NOT NULL CHECK (role IN ('user', 'assistant')),
    content         TEXT    NOT NULL,
    status          TEXT    NOT NULL DEFAULT 'done' CHECK (status IN ('done', 'streaming', 'error')),
    model           TEXT,
    key_source      TEXT,
    input_tokens    INTEGER,
    output_tokens   INTEGER,
    charged         INTEGER,
    created_at      TEXT    NOT NULL
);
CREATE INDEX idx_messages_conv ON messages(conversation_id, id);

-- 额度账本：只追加。余额 = SUM(delta)。
CREATE TABLE ledger (
    id               INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id          INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    kind             TEXT    NOT NULL CHECK (kind IN ('grant', 'usage', 'topup', 'redeem', 'adjust')),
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
    created_at       TEXT    NOT NULL
);
CREATE INDEX idx_ledger_user ON ledger(user_id, id);
CREATE INDEX idx_ledger_user_time ON ledger(user_id, created_at);

CREATE TABLE redeem_codes (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    code_hash  TEXT    NOT NULL UNIQUE,
    hint       TEXT    NOT NULL,
    amount     INTEGER NOT NULL CHECK (amount > 0),
    note       TEXT    NOT NULL DEFAULT '',
    created_by INTEGER NOT NULL REFERENCES users(id),
    created_at TEXT    NOT NULL,
    expires_at TEXT,
    used_by    INTEGER REFERENCES users(id),
    used_at    TEXT
);
"#;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager.get_connection().execute_unprepared(UP).await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                "DROP TABLE redeem_codes; DROP TABLE ledger; DROP TABLE messages; DROP TABLE conversations; DROP TABLE user_keys; DROP TABLE models; DROP TABLE providers;",
            )
            .await?;
        Ok(())
    }
}
