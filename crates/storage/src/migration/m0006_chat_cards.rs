use sea_orm_migration::prelude::*;

pub struct Migration;

impl MigrationName for Migration {
    fn name(&self) -> &str {
        "m0006_chat_cards"
    }
}

/// 对话里的确认卡片、联网过程（都是 JSON 数组），以及回答是否被用户停下。
const UP: &str = r#"
ALTER TABLE messages ADD COLUMN cards TEXT NOT NULL DEFAULT '[]';
ALTER TABLE messages ADD COLUMN steps TEXT NOT NULL DEFAULT '[]';
ALTER TABLE messages ADD COLUMN stopped INTEGER NOT NULL DEFAULT 0;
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
                "ALTER TABLE messages DROP COLUMN stopped; ALTER TABLE messages DROP COLUMN steps; ALTER TABLE messages DROP COLUMN cards;",
            )
            .await?;
        Ok(())
    }
}
