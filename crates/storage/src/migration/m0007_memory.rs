use sea_orm_migration::prelude::*;

pub struct Migration;

impl MigrationName for Migration {
    fn name(&self) -> &str {
        "m0007_memory"
    }
}

/// 助手记住的事；以及任务种类：normal 普通任务，digest 每日摘要（每个用户最多一个）。
const UP: &str = r#"
CREATE TABLE memories (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    assistant_id INTEGER NOT NULL REFERENCES assistants(id) ON DELETE CASCADE,
    content      TEXT    NOT NULL,
    created_at   TEXT    NOT NULL,
    updated_at   TEXT    NOT NULL
);
CREATE INDEX idx_memories_assistant ON memories(assistant_id);

ALTER TABLE tasks ADD COLUMN kind TEXT NOT NULL DEFAULT 'normal';
CREATE UNIQUE INDEX idx_tasks_digest ON tasks(user_id) WHERE kind = 'digest';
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
                "DROP INDEX idx_tasks_digest; ALTER TABLE tasks DROP COLUMN kind; DROP TABLE memories;",
            )
            .await?;
        Ok(())
    }
}
