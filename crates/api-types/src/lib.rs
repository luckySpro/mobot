//! 对外 DTO。字段改动即接口改动：同时更新 `web/src/api/types`（`cargo test -p mobot-api-types` 会重新导出）。

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

/// 所有错误响应的统一形状。`code` 稳定，供前端分支判断；`message` 给人看。
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ApiError {
    pub code: String,
    pub message: String,
    /// 字段级错误，如设置项校验失败时的 `{ key: 原因 }`。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub details: Vec<FieldError>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct FieldError {
    pub field: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct VersionInfo {
    pub server_version: String,
    pub api_version: u32,
    pub min_client_version: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Role {
    Admin,
    Member,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct User {
    #[ts(type = "number")]
    pub id: i64,
    pub username: String,
    pub display_name: String,
    pub role: Role,
    pub disabled: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
    /// 勾选“保持登录”时令牌有效期取设置 `users.device_token_days`，否则 1 天。
    #[serde(default)]
    pub remember: bool,
    /// 设备名，如“Dicky 的 iPhone”，用于设备列表。
    #[serde(default)]
    pub device_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LoginResponse {
    pub token: String,
    pub expires_at: String,
    pub user: User,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Device {
    #[ts(type = "number")]
    pub id: i64,
    pub name: String,
    pub created_at: String,
    pub expires_at: String,
    pub last_used_at: Option<String>,
    /// 是否为发起本次请求的设备。
    pub current: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CreateUserRequest {
    pub username: String,
    #[serde(default)]
    pub display_name: Option<String>,
    pub password: String,
    pub role: Role,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct UpdateUserRequest {
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub role: Option<Role>,
    #[serde(default)]
    pub disabled: Option<bool>,
    #[serde(default)]
    pub password: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct I18nText {
    pub zh_hans: String,
    pub zh_hant: String,
    pub en: String,
    pub ja: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SettingCategory {
    pub key: String,
    pub label: I18nText,
    pub items: Vec<SettingItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SettingItem {
    pub key: String,
    /// 值类型与范围，如 `{ "type": "integer", "min": 0, "max": 100, "unit": "token" }`。
    #[ts(type = "Record<string, unknown>")]
    pub kind: Value,
    /// 当前值；敏感项为掩码字符串或空串。
    #[ts(type = "unknown")]
    pub value: Value,
    #[ts(type = "unknown")]
    pub default: Value,
    pub is_default: bool,
    pub sensitive: bool,
    pub label: I18nText,
    pub help: I18nText,
    pub updated_at: Option<String>,
    pub updated_by: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SettingChange {
    pub key: String,
    /// 新值；`null` 表示恢复默认。
    #[ts(type = "unknown")]
    pub value: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct UpdateSettingsRequest {
    pub changes: Vec<SettingChange>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SettingAuditEntry {
    #[ts(type = "number")]
    pub id: i64,
    pub key: String,
    /// 修改前的值，`null` 表示当时为默认值；敏感项为掩码。
    #[ts(type = "unknown")]
    pub old_value: Value,
    #[ts(type = "unknown")]
    pub new_value: Value,
    pub actor: String,
    pub created_at: String,
    /// 该条是否由回滚产生，指向被回滚的记录。
    #[ts(type = "number | null")]
    pub rollback_of: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SettingsExport {
    pub exported_at: String,
    pub server_version: String,
    /// 只含与默认值不同的非敏感项。
    #[ts(type = "Record<string, unknown>")]
    pub values: serde_json::Map<String, Value>,
}
