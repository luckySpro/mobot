use sea_orm_migration::prelude::*;

pub struct Migration;

impl MigrationName for Migration {
    fn name(&self) -> &str {
        "m0003_tasks"
    }
}

const UP: &str = r#"
CREATE TABLE skills (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id     INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    name        TEXT    NOT NULL,
    description TEXT    NOT NULL DEFAULT '',
    body        TEXT    NOT NULL,
    class       TEXT    NOT NULL DEFAULT 'A' CHECK (class IN ('A', 'B', 'C')),
    source      TEXT    NOT NULL CHECK (source IN ('paste', 'git', 'zip')),
    source_ref  TEXT    NOT NULL DEFAULT '',
    warnings    TEXT    NOT NULL DEFAULT '',
    created_at  TEXT    NOT NULL,
    updated_at  TEXT    NOT NULL,
    UNIQUE (user_id, name)
);

CREATE TABLE tasks (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id         INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    conversation_id INTEGER NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    title           TEXT    NOT NULL,
    prompt          TEXT    NOT NULL,
    skill_id        INTEGER REFERENCES skills(id) ON DELETE SET NULL,
    schedule        TEXT    NOT NULL,
    timezone        TEXT    NOT NULL,
    enabled         INTEGER NOT NULL DEFAULT 1,
    use_web         INTEGER NOT NULL DEFAULT 0,
    notify_url      TEXT    NOT NULL DEFAULT '',
    next_run_at     TEXT,
    retry_at        TEXT,
    retry_attempt   INTEGER NOT NULL DEFAULT 0,
    last_run_at     TEXT,
    last_status     TEXT,
    created_at      TEXT    NOT NULL,
    updated_at      TEXT    NOT NULL
);
CREATE INDEX idx_tasks_due ON tasks(enabled, next_run_at);
CREATE INDEX idx_tasks_retry ON tasks(retry_at);
CREATE INDEX idx_tasks_user ON tasks(user_id);

CREATE TABLE runs (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    task_id       INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    trigger       TEXT    NOT NULL CHECK (trigger IN ('schedule', 'manual', 'retry', 'catchup')),
    status        TEXT    NOT NULL CHECK (status IN ('running', 'done', 'error', 'skipped')),
    attempt       INTEGER NOT NULL DEFAULT 0,
    model         TEXT,
    pay_mode      TEXT,
    input_tokens  INTEGER,
    output_tokens INTEGER,
    cost          INTEGER,
    recipients    INTEGER NOT NULL DEFAULT 1,
    fetches       INTEGER NOT NULL DEFAULT 0,
    content       TEXT    NOT NULL DEFAULT '',
    error         TEXT,
    started_at    TEXT    NOT NULL,
    finished_at   TEXT
);
CREATE INDEX idx_runs_task ON runs(task_id, id);

CREATE TABLE credentials (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id     INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    name        TEXT    NOT NULL,
    domain      TEXT    NOT NULL,
    header_name TEXT    NOT NULL DEFAULT 'Authorization',
    value       TEXT    NOT NULL,
    created_at  TEXT    NOT NULL,
    updated_at  TEXT    NOT NULL,
    UNIQUE (user_id, name)
);

CREATE TABLE egress_audit (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id    INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    run_id     INTEGER,
    url        TEXT    NOT NULL,
    status     INTEGER,
    credential TEXT,
    blocked    INTEGER NOT NULL DEFAULT 0,
    reason     TEXT,
    bytes      INTEGER,
    created_at TEXT    NOT NULL
);
CREATE INDEX idx_egress_user ON egress_audit(user_id, id);

CREATE TABLE shares (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    owner_id    INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    task_id     INTEGER NOT NULL UNIQUE REFERENCES tasks(id) ON DELETE CASCADE,
    title       TEXT    NOT NULL,
    description TEXT    NOT NULL DEFAULT '',
    category    TEXT    NOT NULL,
    pay_mode    TEXT    CHECK (pay_mode IN ('split', 'owner', 'platform')),
    enabled     INTEGER NOT NULL DEFAULT 1,
    created_at  TEXT    NOT NULL,
    updated_at  TEXT    NOT NULL
);

CREATE TABLE subscriptions (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    share_id        INTEGER NOT NULL REFERENCES shares(id) ON DELETE CASCADE,
    user_id         INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    conversation_id INTEGER NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    created_at      TEXT    NOT NULL,
    UNIQUE (share_id, user_id)
);

ALTER TABLE conversations ADD COLUMN kind TEXT NOT NULL DEFAULT 'chat';
ALTER TABLE conversations ADD COLUMN task_id INTEGER;
ALTER TABLE conversations ADD COLUMN share_id INTEGER;
ALTER TABLE messages ADD COLUMN kind TEXT NOT NULL DEFAULT 'chat';
ALTER TABLE messages ADD COLUMN run_id INTEGER;
ALTER TABLE ledger ADD COLUMN run_id INTEGER;
ALTER TABLE ledger ADD COLUMN share_id INTEGER;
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
                "DROP TABLE subscriptions; DROP TABLE shares; DROP TABLE egress_audit; DROP TABLE credentials; DROP TABLE runs; DROP TABLE tasks; DROP TABLE skills;",
            )
            .await?;
        Ok(())
    }
}
