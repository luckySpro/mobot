use sea_orm::entity::prelude::*;

/// 与默认值不同的设置项。没有记录 = 使用代码里的默认值。
#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "settings")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub key: String,
    /// JSON 文本；敏感项为加密后的密文（`enc:v1:` 前缀）。
    pub value: String,
    pub updated_at: TimeDateTimeWithTimeZone,
    pub updated_by: i64,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
