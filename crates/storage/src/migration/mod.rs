//! 数据库迁移。只追加新迁移，已发布的迁移不修改。

use sea_orm_migration::prelude::*;

mod m0001_init;
mod m0002_llm;
mod m0003_tasks;
mod m0004_versions;
mod m0005_assistants;
mod m0006_chat_cards;
mod m0007_memory;
mod m0008_posts;
mod m0009_approvals;
mod m0010_push;

pub struct Migrator;

#[async_trait::async_trait]
impl MigratorTrait for Migrator {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        vec![
            Box::new(m0001_init::Migration),
            Box::new(m0002_llm::Migration),
            Box::new(m0003_tasks::Migration),
            Box::new(m0004_versions::Migration),
            Box::new(m0005_assistants::Migration),
            Box::new(m0006_chat_cards::Migration),
            Box::new(m0007_memory::Migration),
            Box::new(m0008_posts::Migration),
            Box::new(m0009_approvals::Migration),
            Box::new(m0010_push::Migration),
        ]
    }
}
