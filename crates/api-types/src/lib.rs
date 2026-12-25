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
    /// 所属助手；订阅会话不属于任何助手。
    #[ts(type = "number | null")]
    pub assistant_id: Option<i64>,
    pub title: String,
    pub last_message: Option<String>,
    pub updated_at: String,
    /// chat 普通对话 / task 我的定时任务 / subscription 订阅的共享能力
    pub kind: String,
    #[ts(type = "number | null")]
    pub task_id: Option<i64>,
    #[ts(type = "number | null")]
    pub share_id: Option<i64>,
    /// 共享能力的出钱方式（split/owner/platform），色标用。
    pub pay_mode: Option<String>,
    /// 定时规则的一句话描述。
    pub schedule_text: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CreateConversationRequest {
    /// 不填用默认助手。
    #[ts(type = "number | null")]
    pub assistant_id: Option<i64>,
    pub title: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AssistantState {
    Idle,
    /// 正在回复或运行任务。
    Working,
    /// 有启用中的任务最近一次运行失败。
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Assistant {
    #[ts(type = "number")]
    pub id: i64,
    pub name: String,
    pub avatar: String,
    /// 职责说明，写进系统提示。
    pub duty: String,
    /// 默认助手，不能删除。
    pub is_primary: bool,
    /// 当前话题；还没聊过时为空。
    #[ts(type = "number | null")]
    pub conversation_id: Option<i64>,
    pub last_message: Option<String>,
    pub updated_at: String,
    pub state: AssistantState,
    /// 正在运行或失败的任务名。
    pub state_task: Option<String>,
    #[ts(type = "number")]
    pub task_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AssistantInput {
    pub name: String,
    pub avatar: String,
    pub duty: String,
}

/// 搜索命中：对话给 conversation_id，运行结果给 task_id 和 run_id。
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SearchHit {
    #[ts(type = "number | null")]
    pub conversation_id: Option<i64>,
    #[ts(type = "number | null")]
    pub task_id: Option<i64>,
    #[ts(type = "number | null")]
    pub run_id: Option<i64>,
    #[ts(type = "number | null")]
    pub assistant_id: Option<i64>,
    pub title: String,
    pub snippet: String,
    pub created_at: String,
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
    /// chat 对话 / result 定时结果 / notice 系统提醒
    pub kind: String,
    #[ts(type = "number | null")]
    pub run_id: Option<i64>,
    /// 定时结果所属的任务名。
    pub task_title: Option<String>,
    /// 等用户确认的事：建定时任务、存技能、填凭证。
    pub cards: Vec<ChatCard>,
    /// 回答过程中访问过的网页。
    pub steps: Vec<ChatStep>,
    /// 用户中途停下了这条回答。
    pub stopped: bool,
}

/// 助手在对话里提议的一件事，用户点确认才生效。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ChatCard {
    pub state: CardState,
    /// 确认后建好的任务或技能的 id。
    #[ts(type = "number | null")]
    pub result_id: Option<i64>,
    pub data: CardData,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum CardState {
    Pending,
    Done,
    Dismissed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export)]
pub enum CardData {
    Task {
        title: String,
        prompt: String,
        schedule: ScheduleSpec,
        schedule_text: String,
        timezone: String,
        use_web: bool,
        /// 刚在对话里试做过时，按那次用量估计每次要多少 token。
        #[ts(type = "number | null")]
        tokens: Option<i64>,
    },
    /// 让助手长期记住的一件事。
    Memory { content: String },
    Skill {
        name: String,
        description: String,
        body: String,
        warnings: Vec<String>,
    },
    /// 值由用户在卡片里填写，直接加密保存，不进入对话。
    Credential {
        name: String,
        domain: String,
        header_name: String,
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ChatStep {
    pub url: String,
    pub ok: bool,
}

/// 助手记住的一件事，每次对话和运行任务都会带上。
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Memory {
    #[ts(type = "number")]
    pub id: i64,
    pub content: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MemoryInput {
    pub content: String,
}

/// 开启每日摘要。
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct DigestRequest {
    /// 浏览器所在时区；不填用默认时区。
    #[serde(default)]
    pub timezone: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CardAction {
    /// false 表示不用了。
    pub accept: bool,
    /// 凭证卡片填写的值。
    #[serde(default)]
    pub value: Option<String>,
    /// 技能卡片：回放后改过的名称、用途和做法，存这个版本。
    #[serde(default)]
    #[ts(optional)]
    pub skill: Option<SkillDraftIn>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SendMessageRequest {
    pub content: String,
    /// 浏览器所在时区，用来理解“明早九点”；不填用设置里的默认时区。
    #[serde(default)]
    pub timezone: Option<String>,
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
    /// 访问了一个网页。
    Step {
        step: ChatStep,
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
    /// 付费订阅支出。
    Purchase,
    /// 付费订阅收入。
    Earn,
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

// ---------- 1.2–1.4：定时任务、共享能力、凭证、技能 ----------

/// 定时规则，与 mobot_core::schedule::Schedule 的 JSON 形状一致。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ScheduleSpec {
    Daily { time: String },
    Weekdays { time: String },
    Weekly { time: String, days: Vec<u8> },
    Interval { minutes: u32 },
    Once { at: String },
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Task {
    #[ts(type = "number")]
    pub id: i64,
    #[ts(type = "number | null")]
    pub assistant_id: Option<i64>,
    #[ts(type = "number")]
    pub conversation_id: i64,
    /// normal 普通任务 / digest 每日摘要
    pub kind: String,
    pub title: String,
    pub prompt: String,
    #[ts(type = "number | null")]
    pub skill_id: Option<i64>,
    pub skill_name: Option<String>,
    pub schedule: ScheduleSpec,
    pub schedule_text: String,
    pub timezone: String,
    pub enabled: bool,
    pub use_web: bool,
    /// 只回显是否设置及掩码。
    pub notify_hint: Option<String>,
    pub next_run_at: Option<String>,
    pub last_run_at: Option<String>,
    pub last_status: Option<String>,
    #[ts(type = "number | null")]
    pub share_id: Option<i64>,
    /// 联网前确认：none / credentials（要用凭证时）/ all（每次联网）
    pub confirm_web: String,
    /// 结果审核：none / first（前几次）/ always
    pub review_mode: String,
    /// first 模式下还要审核的次数
    #[ts(type = "number")]
    pub review_left: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TaskInput {
    /// 新建时不填用默认助手；修改时不填保持不变。
    #[serde(default)]
    #[ts(type = "number | null")]
    pub assistant_id: Option<i64>,
    pub title: String,
    pub prompt: String,
    #[ts(type = "number | null")]
    pub skill_id: Option<i64>,
    pub schedule: ScheduleSpec,
    /// 不填用设置 runtime.timezone。
    pub timezone: Option<String>,
    pub enabled: bool,
    pub use_web: bool,
    /// None 保持不变；空字符串清除。
    pub notify_url: Option<String>,
    /// None：新建用 none，修改保持不变。
    #[serde(default)]
    pub confirm_web: Option<String>,
    /// None：新建用 none，修改保持不变。
    #[serde(default)]
    pub review_mode: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RunNowRequest {
    /// 换模型重跑：平台模型 id；不填用默认路由。
    #[ts(type = "number | null")]
    pub model_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Run {
    #[ts(type = "number")]
    pub id: i64,
    #[ts(type = "number")]
    pub task_id: i64,
    pub task_title: String,
    #[ts(type = "number | null")]
    pub assistant_id: Option<i64>,
    pub trigger: String,
    pub status: String,
    #[ts(type = "number")]
    pub attempt: i64,
    pub model: Option<String>,
    pub pay_mode: Option<String>,
    #[ts(type = "number | null")]
    pub input_tokens: Option<i64>,
    #[ts(type = "number | null")]
    pub output_tokens: Option<i64>,
    #[ts(type = "number | null")]
    pub cost: Option<i64>,
    #[ts(type = "number")]
    pub recipients: i64,
    #[ts(type = "number")]
    pub fetches: i64,
    pub content: String,
    pub error: Option<String>,
    pub started_at: String,
    pub finished_at: Option<String>,
    /// 由哪个版本修改而来。
    #[ts(type = "number | null")]
    pub parent_id: Option<i64>,
    /// 修改要求（局部修改时）。
    pub instruction: Option<String>,
    /// 是否为任务当前采用的版本。
    pub current: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ReviseRequest {
    pub instruction: String,
    #[ts(type = "number | null")]
    pub model_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Share {
    #[ts(type = "number")]
    pub id: i64,
    #[ts(type = "number")]
    pub task_id: i64,
    pub owner: String,
    #[ts(type = "number")]
    pub owner_id: i64,
    pub mine: bool,
    pub title: String,
    pub description: String,
    pub category: String,
    /// 付费订阅每次更新的价格（token）；`pay_mode` 为 `paid` 时才收。
    #[ts(type = "number")]
    pub price: i64,
    /// 是否允许别人复制；复制会拿到完整提示词和技能。
    pub allow_copy: bool,
    /// 已订阅，但价格或更新频率变了，要重新确认才继续收到。
    pub needs_accept: bool,
    /// 最近一次更新的样例，只在详情里给；付费的只给开头。
    pub sample: Option<String>,
    /// 实际生效的出钱方式（单独设置优先，否则全局默认）。
    pub pay_mode: String,
    /// 管理员是否单独设置过。
    pub pay_mode_override: bool,
    pub schedule_text: String,
    pub enabled: bool,
    #[ts(type = "number")]
    pub subscribers: i64,
    pub subscribed: bool,
    /// 最近 5 次运行的平均花费（token）。
    #[ts(type = "number | null")]
    pub avg_cost: Option<i64>,
    pub last_run_at: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ShareInput {
    #[ts(type = "number")]
    pub task_id: i64,
    pub title: String,
    pub description: String,
    pub category: String,
    /// 每次更新的价格（token），0 表示不单独收费。
    #[serde(default)]
    #[ts(type = "number")]
    pub price: i64,
    #[serde(default)]
    pub allow_copy: bool,
}

/// 订阅或重新确认时，带上界面上显示的价格和更新频率：中途变了就不会按没见过的条件扣。
#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SubscribeInput {
    #[serde(default)]
    #[ts(type = "number")]
    pub price: i64,
    /// `Share.schedule_text` 原样带回。
    #[serde(default)]
    pub schedule_text: String,
}

/// 作品的来源：某次运行结果，或对话里的一条回答。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, TS)]
#[serde(tag = "source", rename_all = "snake_case")]
#[ts(export)]
pub enum PostSource {
    Run {
        #[ts(type = "number")]
        id: i64,
    },
    Message {
        #[ts(type = "number")]
        id: i64,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PostDraft {
    pub title: String,
    pub content: String,
    /// 用过的私人内容：`memory`、`credential`，逗号分隔；空串没用到，null 是旧内容、没有记录。
    pub private_use: Option<String>,
    pub categories: Vec<String>,
    /// 已经发布过时，是哪个作品。
    #[ts(type = "number | null")]
    pub post_id: Option<i64>,
    /// 来自还没分享的定时任务，可以同时开放订阅。
    pub can_open: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PostInput {
    /// 发布时必填，修改时忽略。
    pub source: Option<PostSource>,
    pub title: String,
    pub description: String,
    pub category: String,
    pub content: String,
    #[serde(default)]
    pub confirm_private: bool,
    #[serde(default)]
    pub open_subscription: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Post {
    #[ts(type = "number")]
    pub id: i64,
    pub owner: String,
    #[ts(type = "number")]
    pub owner_id: i64,
    pub mine: bool,
    /// `run` 或 `message`。
    pub source: String,
    pub title: String,
    pub description: String,
    pub category: String,
    /// 列表里只有开头一段，详情里是全文。
    pub content: String,
    pub enabled: bool,
    #[ts(type = "number")]
    pub saves: i64,
    pub saved: bool,
    /// 同一个任务正开放订阅时，对应的分享。
    #[ts(type = "number | null")]
    pub share_id: Option<i64>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct EnabledInput {
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ShareAdminInput {
    /// None 跟随全局默认。
    pub pay_mode: Option<String>,
    pub enabled: bool,
    pub category: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct DiscoverPage {
    pub categories: Vec<String>,
    pub default_pay_mode: String,
    pub items: Vec<Share>,
    pub posts: Vec<Post>,
    /// 付费订阅是否开放，以及单次最高价、平台抽成百分比。
    pub paid_enabled: bool,
    #[ts(type = "number")]
    pub price_max: i64,
    #[ts(type = "number")]
    pub fee_percent: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Credential {
    #[ts(type = "number")]
    pub id: i64,
    pub name: String,
    pub domain: String,
    pub header_name: String,
    pub value_hint: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CredentialInput {
    pub name: String,
    pub domain: String,
    pub header_name: String,
    /// None 保持原值。
    pub value: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct EgressEntry {
    #[ts(type = "number")]
    pub id: i64,
    pub url: String,
    #[ts(type = "number | null")]
    pub status: Option<i64>,
    pub credential: Option<String>,
    pub blocked: bool,
    pub reason: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Skill {
    #[ts(type = "number")]
    pub id: i64,
    pub name: String,
    pub description: String,
    pub body: String,
    /// A 纯提示词 / B 带脚本（v1 不执行脚本） / C 需要外部服务
    pub class: String,
    pub source: String,
    pub source_ref: String,
    pub warnings: Vec<String>,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(tag = "source", rename_all = "snake_case")]
pub enum SkillImport {
    /// 粘贴 SKILL.md 全文（可带 frontmatter）。
    Paste { text: String },
    /// GitHub 仓库里 SKILL.md 的地址或所在目录。
    Git { url: String },
    /// zip 包的 base64。
    Zip { name: String, data: String },
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SkillUpdate {
    pub name: String,
    pub description: String,
    pub body: String,
}

/// 管理员用量总览。
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct UsageOverview {
    pub days: u32,
    #[ts(type = "number")]
    pub total_tokens: i64,
    #[ts(type = "number")]
    pub total_charged: i64,
    #[ts(type = "number")]
    pub platform_paid: i64,
    pub by_user: Vec<UsageRow>,
    pub by_model: Vec<UsageRow>,
    pub by_day: Vec<UsageRow>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct UsageRow {
    pub key: String,
    #[ts(type = "number")]
    pub calls: i64,
    #[ts(type = "number")]
    pub tokens: i64,
    #[ts(type = "number")]
    pub charged: i64,
}

/// 普通用户可选的平台模型（换模型重跑用）。
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ModelOption {
    #[ts(type = "number")]
    pub id: i64,
    pub label: String,
    pub multiplier: String,
    pub is_default: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SkillTrialRequest {
    pub input: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SkillTrialResult {
    pub text: String,
    pub model: String,
    #[ts(type = "number")]
    pub input_tokens: i64,
    #[ts(type = "number")]
    pub output_tokens: i64,
    #[ts(type = "number")]
    pub charged: i64,
    pub script_runs: u32,
}

/// 站点策略：block 禁止访问；public 只读公开内容、不带凭证；auth 允许带凭证。
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SitePolicy {
    #[ts(type = "number")]
    pub id: i64,
    pub domain: String,
    pub level: String,
    pub note: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SitePolicyInput {
    pub domain: String,
    pub level: String,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SandboxCheck {
    pub ok: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Health {
    pub status: String,
    /// 调度器最近一次心跳距今秒数；从未运行为 null。
    #[ts(type = "number | null")]
    pub scheduler_age_secs: Option<i64>,
    #[ts(type = "number")]
    pub overdue_tasks: i64,
}

// ---------- 2.1 审批 ----------

/// 一条审批：联网前确认（tool）或结果送达前审核（deliver）。
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Approval {
    #[ts(type = "number")]
    pub id: i64,
    #[ts(type = "number")]
    pub task_id: i64,
    #[ts(type = "number")]
    pub run_id: i64,
    pub task_title: String,
    /// tool | deliver
    pub kind: String,
    pub title: String,
    pub detail: String,
    /// deliver 时的结果预览
    pub preview: Option<String>,
    /// pending | approved | rejected | expired
    pub status: String,
    pub created_at: String,
    pub expires_at: String,
    pub decided_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ApprovalCount {
    #[ts(type = "number")]
    pub pending: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PushInfo {
    /// 管理员是否开启网页推送
    pub enabled: bool,
    /// VAPID 公钥（base64url），关闭时为空
    pub public_key: String,
    /// 这个账号已订阅的设备数
    #[ts(type = "number")]
    pub devices: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PushKeys {
    pub p256dh: String,
    pub auth: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PushSubscribeRequest {
    pub endpoint: String,
    pub keys: PushKeys,
    /// 设备名，如“桌面端 · macOS”
    #[serde(default)]
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PushUnsubscribeRequest {
    pub endpoint: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PushTestResult {
    #[ts(type = "number")]
    pub delivered: i64,
}

// ---------- 2.2 对话沉淀为技能 ----------

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SkillDraftIn {
    pub name: String,
    pub description: String,
    pub body: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct DistillRequest {
    /// 从这条消息往前找样例；不填用最近的对话。
    #[serde(default)]
    #[ts(type = "number | null")]
    pub message_id: Option<i64>,
    /// 已有草稿（比如对话里提议的技能）：不再让模型生成，只找回放样例。
    #[serde(default)]
    pub draft: Option<SkillDraftIn>,
}

/// 技能草稿和回放样例：sample_input 是当初的请求，original_output 是当初的回答。
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SkillDraft {
    pub name: String,
    pub description: String,
    pub body: String,
    pub sample_input: String,
    pub original_output: String,
    pub warnings: Vec<String>,
    /// 生成草稿花掉的额度
    #[ts(type = "number")]
    pub charged: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SkillReplayRequest {
    pub name: String,
    pub body: String,
    pub input: String,
}
