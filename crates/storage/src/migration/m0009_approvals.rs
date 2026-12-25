use sea_orm_migration::prelude::*;

pub struct Migration;

impl MigrationName for Migration {
    fn name(&self) -> &str {
        "m0009_approvals"
    }
}

/// 审批：运行在需要确认的地方停下（检查点），用户同意后从检查点接着跑。
/// - kind = tool：要用私人凭证或联网前确认；payload 是模型对话的检查点。
/// - kind = deliver：结果发出前审阅（前几次运行或每次）；payload 是结果和用量。
///
/// runs.status 增加 waiting（等确认）、review（结果待审阅）、rejected（被拒绝）、expired（超时未处理）。
/// CHECK 约束改不了，只能重建 runs（没有别的表用外键引用它）。
/// tasks.confirm_web：none / credentials / all；tasks.review_mode：none / first / always，review_left 是还剩几次要审阅。
const UP: &str = r#"
CREATE TABLE approvals (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id     INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    task_id     INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    run_id      INTEGER NOT NULL,
    kind        TEXT    NOT NULL CHECK (kind IN ('tool', 'deliver')),
    title       TEXT    NOT NULL,
    detail      TEXT    NOT NULL DEFAULT '',
    payload     TEXT    NOT NULL,
    status      TEXT    NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'approved', 'rejected', 'expired')),
    expires_at  TEXT    NOT NULL,
    decided_at  TEXT,
    created_at  TEXT    NOT NULL
);
CREATE INDEX idx_approvals_user ON approvals(user_id, status, id);
CREATE INDEX idx_approvals_due ON approvals(status, expires_at);

ALTER TABLE tasks ADD COLUMN confirm_web TEXT NOT NULL DEFAULT 'none';
ALTER TABLE tasks ADD COLUMN review_mode TEXT NOT NULL DEFAULT 'none';
ALTER TABLE tasks ADD COLUMN review_left INTEGER NOT NULL DEFAULT 0;

CREATE TABLE runs_new (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    task_id       INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    trigger       TEXT    NOT NULL CHECK (trigger IN ('schedule', 'manual', 'retry', 'catchup')),
    status        TEXT    NOT NULL CHECK (status IN ('running', 'done', 'error', 'skipped', 'waiting', 'review', 'rejected', 'expired')),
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
    finished_at   TEXT,
    parent_id     INTEGER,
    instruction   TEXT,
    private_use   TEXT
);
INSERT INTO runs_new (id, task_id, trigger, status, attempt, model, pay_mode, input_tokens, output_tokens, cost, recipients,
                      fetches, content, error, started_at, finished_at, parent_id, instruction, private_use)
SELECT id, task_id, trigger, status, attempt, model, pay_mode, input_tokens, output_tokens, cost, recipients,
       fetches, content, error, started_at, finished_at, parent_id, instruction, private_use FROM runs;
DROP TABLE runs;
ALTER TABLE runs_new RENAME TO runs;
CREATE INDEX idx_runs_task ON runs(task_id, id);
"#;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        m.get_connection().execute_unprepared(UP).await?;
        Ok(())
    }

    async fn down(&self, m: &SchemaManager) -> Result<(), DbErr> {
        m.get_connection()
            .execute_unprepared(
                "DROP TABLE approvals;
                 ALTER TABLE tasks DROP COLUMN confirm_web; ALTER TABLE tasks DROP COLUMN review_mode; ALTER TABLE tasks DROP COLUMN review_left;",
            )
            .await?;
        Ok(())
    }
}
