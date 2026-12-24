use sea_orm_migration::prelude::*;

pub struct Migration;

impl MigrationName for Migration {
    fn name(&self) -> &str {
        "m0005_assistants"
    }
}

/// 每个用户一个默认助手（小墨），现有的普通会话和任务会话都归到它名下；订阅会话不属于任何助手。
const UP: &str = r#"
CREATE TABLE assistants (
    id                      INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id                 INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    name                    TEXT    NOT NULL,
    avatar                  TEXT    NOT NULL,
    duty                    TEXT    NOT NULL DEFAULT '',
    is_primary              INTEGER NOT NULL DEFAULT 0,
    current_conversation_id INTEGER,
    created_at              TEXT    NOT NULL,
    updated_at              TEXT    NOT NULL
);
CREATE INDEX idx_assistants_user ON assistants(user_id);
CREATE UNIQUE INDEX idx_assistants_primary ON assistants(user_id) WHERE is_primary = 1;

ALTER TABLE conversations ADD COLUMN assistant_id INTEGER;
CREATE INDEX idx_conversations_assistant ON conversations(assistant_id);

INSERT INTO assistants (user_id, name, avatar, is_primary, current_conversation_id, created_at, updated_at)
SELECT u.id, '小墨', 'mo', 1,
       (SELECT c.id FROM conversations c WHERE c.user_id = u.id AND c.kind = 'chat' ORDER BY c.updated_at DESC, c.id DESC LIMIT 1),
       strftime('%Y-%m-%dT%H:%M:%SZ', 'now'), strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
FROM users u;

UPDATE conversations SET assistant_id = (SELECT a.id FROM assistants a WHERE a.user_id = conversations.user_id)
WHERE kind IN ('chat', 'task');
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
                "DROP INDEX idx_conversations_assistant; ALTER TABLE conversations DROP COLUMN assistant_id; DROP TABLE assistants;",
            )
            .await?;
        Ok(())
    }
}
