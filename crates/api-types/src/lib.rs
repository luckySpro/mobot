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

// ---------- 1.1 模型、会话与额度 ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ProviderKind {
    /// OpenAI Chat Completions 及兼容接口（DeepSeek、通义、Kimi、OpenRouter 等）。
    Openai,
    /// Anthropic Messages。
    Anthropic,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Provider {
    #[ts(type = "number")]
    pub id: i64,
    pub name: String,
    pub kind: ProviderKind,
    pub base_url: String,
    /// 是否已填写 Key；Key 本身从不返回。
    pub has_key: bool,
    pub enabled: bool,
    pub models: Vec<ModelEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ProviderInput {
    pub name: String,
    pub kind: ProviderKind,
    pub base_url: String,
    /// `None` 表示不修改；空串表示清除。
    pub api_key: Option<String>,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ModelEntry {
    #[ts(type = "number")]
    pub id: i64,
    #[ts(type = "number")]
    pub provider_id: i64,
    /// 厂商的模型名，如 `gpt-4.1-mini`。
    pub model: String,
    pub label: String,
    /// 扣减倍率的文本，如 `"1"`、`"1.5"`。
    pub multiplier: String,
    pub enabled: bool,
    pub is_default: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ModelInput {
    #[ts(type = "number")]
    pub provider_id: i64,
    pub model: String,
    pub label: String,
    pub multiplier: String,
    pub enabled: bool,
    pub is_default: bool,
}

/// 连通性自检结果。
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ProbeResult {
    pub ok: bool,
    pub message: String,
    #[ts(type = "number")]
    pub latency_ms: u64,
    #[ts(type = "number | null")]
    pub input_tokens: Option<i64>,
    #[ts(type = "number | null")]
    pub output_tokens: Option<i64>,
}

/// 用户自己的模型 Key（每人一个）。
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct OwnKey {
    pub kind: ProviderKind,
    pub base_url: String,
    pub model: String,
    pub enabled: bool,
    /// Key 的末 4 位，便于辨认。
    pub key_hint: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct OwnKeyInput {
    pub kind: ProviderKind,
    pub base_url: String,
    pub model: String,
    pub enabled: bool,
    /// `None` 表示沿用已保存的 Key。
    pub api_key: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Conversation {
    #[ts(type = "number")]
    pub id: i64,
    pub assistant: String,
    pub title: String,
    pub last_message: Option<String>,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CreateConversationRequest {
    pub assistant: Option<String>,
    pub title: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum MessageRole {
    User,
    Assistant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum MessageStatus {
    Done,
    Streaming,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum KeySource {
    Platform,
    Own,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Message {
    #[ts(type = "number")]
    pub id: i64,
    pub role: MessageRole,
    pub content: String,
    pub status: MessageStatus,
    pub model: Option<String>,
    pub key_source: Option<KeySource>,
    #[ts(type = "number | null")]
    pub input_tokens: Option<i64>,
    #[ts(type = "number | null")]
    pub output_tokens: Option<i64>,
    /// 本条扣掉的额度；自有 Key 且不扣额度时为 0。
    #[ts(type = "number | null")]
    pub charged: Option<i64>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SendMessageRequest {
    pub content: String,
}

/// 发送消息后的 SSE 事件，`event:` 名即 `type`。
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum ChatEvent {
    /// 已记录用户消息，开始生成。
    Start {
        user_message: Message,
        #[ts(type = "number")]
        assistant_id: i64,
        model: String,
        key_source: KeySource,
    },
    Delta {
        text: String,
    },
    Done {
        message: Message,
        #[ts(type = "number")]
        balance: i64,
    },
    Error {
        code: String,
        message: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum LedgerKind {
    Grant,
    Usage,
    Topup,
    Redeem,
    Adjust,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LedgerEntry {
    #[ts(type = "number")]
    pub id: i64,
    pub kind: LedgerKind,
    #[ts(type = "number")]
    pub delta: i64,
    pub key_source: Option<KeySource>,
    pub model: Option<String>,
    #[ts(type = "number | null")]
    pub input_tokens: Option<i64>,
    #[ts(type = "number | null")]
    pub output_tokens: Option<i64>,
    pub multiplier: Option<String>,
    /// usage 由估算得到（厂商未返回）。
    pub estimated: bool,
    pub note: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct UsageSummary {
    /// 平台额度余额（token）。
    #[ts(type = "number")]
    pub balance: i64,
    /// 累计获得：赠送 + 充值 + 兑换 + 调整中的正数。
    #[ts(type = "number")]
    pub total_granted: i64,
    /// 近 24 小时 / 近 30 天平台额度扣减。
    #[ts(type = "number")]
    pub used_24h: i64,
    #[ts(type = "number")]
    pub used_30d: i64,
    /// 近 30 天用自有 Key 的 token（只记账）。
    #[ts(type = "number")]
    pub own_tokens_30d: i64,
    pub warn: bool,
    pub exhausted: bool,
    pub recent: Vec<LedgerEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AdjustQuotaRequest {
    /// 正数加额度，负数扣额度。
    #[ts(type = "number")]
    pub amount: i64,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CreateRedeemCodesRequest {
    pub count: u32,
    /// 不填用设置 `quota.redeem_default`。
    #[ts(type = "number | null")]
    pub amount: Option<i64>,
    pub note: Option<String>,
    /// 有效天数，不填表示不过期。
    pub valid_days: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RedeemCode {
    #[ts(type = "number")]
    pub id: i64,
    /// 只在创建时返回明文，之后只有 `hint`。
    pub code: Option<String>,
    pub hint: String,
    #[ts(type = "number")]
    pub amount: i64,
    pub note: String,
    pub created_at: String,
    pub expires_at: Option<String>,
    pub used_by: Option<String>,
    pub used_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RedeemRequest {
    pub code: String,
}

/// 管理员看到的用户额度一览。
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct UserQuota {
    #[ts(type = "number")]
    pub user_id: i64,
    #[ts(type = "number")]
    pub balance: i64,
    #[ts(type = "number")]
    pub used_30d: i64,
}
