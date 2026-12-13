use sea_orm_migration::prelude::*;

pub struct Migration;

impl MigrationName for Migration {
    fn name(&self) -> &str {
        "m0004_versions"
    }
}

const UP: &str = r#"
ALTER TABLE runs ADD COLUMN parent_id INTEGER;
ALTER TABLE runs ADD COLUMN instruction TEXT;
ALTER TABLE tasks ADD COLUMN current_run_id INTEGER;
ALTER TABLE skills ADD COLUMN bundle BLOB;

CREATE TABLE site_policies (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    domain     TEXT    NOT NULL UNIQUE,
    level      TEXT    NOT NULL CHECK (level IN ('block', 'public', 'auth')),
    note       TEXT    NOT NULL DEFAULT '',
    updated_at TEXT    NOT NULL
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
            .execute_unprepared("DROP TABLE site_policies;")
            .await?;
        Ok(())
    }
}
