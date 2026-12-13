//! 模型厂商与模型条目（管理员维护），以及用户自有 Key。调用时选路也在这里。

use crate::auth::CurrentUser;
use crate::error::{AppError, AppResult, field};
use crate::llm::{self, Target};
use crate::sql::{self, all, exec, one, scalar};
use crate::{AppState, settings};
use mobot_api_types as api;
use mobot_core::quota;
use sea_orm::{FromQueryResult, TransactionTrait};
use std::time::{Duration, Instant};

pub fn kind_str(k: api::ProviderKind) -> &'static str {
    match k {
        api::ProviderKind::Openai => "openai",
        api::ProviderKind::Anthropic => "anthropic",
    }
}

fn kind_parse(s: &str) -> api::ProviderKind {
    if s == "anthropic" {
        api::ProviderKind::Anthropic
    } else {
        api::ProviderKind::Openai
    }
}

#[derive(FromQueryResult)]
struct ProviderRow {
    id: i64,
    name: String,
    kind: String,
    base_url: String,
    api_key: String,
    enabled: bool,
}

#[derive(FromQueryResult)]
struct ModelRow {
    id: i64,
    provider_id: i64,
    model: String,
    label: String,
    multiplier_milli: i64,
    enabled: bool,
    is_default: bool,
}

fn model_dto(m: ModelRow) -> api::ModelEntry {
    api::ModelEntry {
        id: m.id,
        provider_id: m.provider_id,
        model: m.model,
        label: m.label,
        multiplier: quota::multiplier_text(m.multiplier_milli),
        enabled: m.enabled,
        is_default: m.is_default,
    }
}

pub async fn list(state: &AppState) -> AppResult<Vec<api::Provider>> {
    let ps: Vec<ProviderRow> = all(
        &state.db.read,
        "SELECT id, name, kind, base_url, api_key, enabled FROM providers ORDER BY id",
        vec![],
    )
    .await?;
    let ms: Vec<ModelRow> = all(
        &state.db.read,
        "SELECT id, provider_id, model, label, multiplier_milli, enabled, is_default FROM models ORDER BY id",
        vec![],
    )
    .await?;
    let mut out: Vec<api::Provider> = ps
        .into_iter()
        .map(|p| api::Provider {
            id: p.id,
            name: p.name,
            kind: kind_parse(&p.kind),
            base_url: p.base_url,
            has_key: !p.api_key.is_empty(),
            enabled: p.enabled,
            models: vec![],
        })
        .collect();
    for m in ms {
        if let Some(p) = out.iter_mut().find(|p| p.id == m.provider_id) {
            p.models.push(model_dto(m));
        }
    }
    Ok(out)
}

fn check_provider(i: &api::ProviderInput) -> AppResult<()> {
    let name = i.name.trim();
    if name.is_empty() || name.chars().count() > 40 {
        return Err(field("name", "名称 1 到 40 字"));
    }
    llm::check_base_url(&i.base_url, true).map_err(|e| field("base_url", e))?;
    if i.api_key.as_ref().is_some_and(|k| k.len() > 500) {
        return Err(field("api_key", "Key 太长"));
    }
    Ok(())
}

pub async fn create_provider(state: &AppState, i: &api::ProviderInput) -> AppResult<i64> {
    check_provider(i)?;
    let key = match i
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|k| !k.is_empty())
    {
        Some(k) => state.crypto.encrypt(k)?,
        None => String::new(),
    };
    let now = sql::now();
    let r = exec(
        &state.db.write,
        "INSERT INTO providers (name, kind, base_url, api_key, enabled, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?)",
        vec![
            i.name.trim().into(),
            kind_str(i.kind).into(),
            i.base_url.trim().trim_end_matches('/').into(),
            key.into(),
            i.enabled.into(),
            now.clone().into(),
            now.into(),
        ],
    )
    .await
    .map_err(unique("name", "已有同名厂商"))?;
    Ok(r.last_insert_id() as i64)
}

pub async fn update_provider(state: &AppState, id: i64, i: &api::ProviderInput) -> AppResult<()> {
    check_provider(i)?;
    let key_sql = match i.api_key.as_deref().map(str::trim) {
        None => None,
        Some("") => Some(String::new()),
        Some(k) => Some(state.crypto.encrypt(k)?),
    };
    let r = exec(
        &state.db.write,
        "UPDATE providers SET name = ?, kind = ?, base_url = ?, enabled = ?, updated_at = ?,
                api_key = COALESCE(?, api_key) WHERE id = ?",
        vec![
            i.name.trim().into(),
            kind_str(i.kind).into(),
            i.base_url.trim().trim_end_matches('/').into(),
            i.enabled.into(),
            sql::now().into(),
            key_sql.into(),
            id.into(),
        ],
    )
    .await
    .map_err(unique("name", "已有同名厂商"))?;
    if r.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    Ok(())
}

pub async fn delete_provider(state: &AppState, id: i64) -> AppResult<()> {
    let r = exec(
        &state.db.write,
        "DELETE FROM providers WHERE id = ?",
        vec![id.into()],
    )
    .await?;
    if r.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    Ok(())
}

fn unique(f: &'static str, msg: &'static str) -> impl Fn(sea_orm::DbErr) -> AppError {
    move |e| {
        if e.to_string().contains("UNIQUE") {
            field(f, msg)
        } else {
            e.into()
        }
    }
}

fn check_model(i: &api::ModelInput) -> AppResult<i64> {
    let m = i.model.trim();
    if m.is_empty() || m.len() > 120 || m.chars().any(char::is_whitespace) {
        return Err(field("model", "模型名不能为空、不能有空格"));
    }
    if i.label.trim().chars().count() > 40 {
        return Err(field("label", "显示名不超过 40 字"));
    }
    let milli = quota::parse_multiplier(&i.multiplier)
        .filter(|m| *m <= 1_000_000)
        .ok_or_else(|| {
            field(
                "multiplier",
                "倍率是 0 到 1000 之间的数，最多三位小数，如 1 或 1.5",
            )
        })?;
    Ok(milli)
}

pub async fn save_model(state: &AppState, id: Option<i64>, i: &api::ModelInput) -> AppResult<i64> {
    let milli = check_model(i)?;
    let label = if i.label.trim().is_empty() {
        i.model.trim()
    } else {
        i.label.trim()
    };
    let txn = state.db.write.begin().await?;
    if scalar(
        &txn,
        "SELECT COUNT(*) AS v FROM providers WHERE id = ?",
        vec![i.provider_id.into()],
    )
    .await?
        == 0
    {
        return Err(field("provider_id", "厂商不存在"));
    }
    if i.is_default {
        exec(&txn, "UPDATE models SET is_default = 0", vec![]).await?;
    }
    let id = match id {
        None => exec(
            &txn,
            "INSERT INTO models (provider_id, model, label, multiplier_milli, enabled, is_default, created_at) VALUES (?, ?, ?, ?, ?, ?, ?)",
            vec![
                i.provider_id.into(),
                i.model.trim().into(),
                label.into(),
                milli.into(),
                i.enabled.into(),
                i.is_default.into(),
                sql::now().into(),
            ],
        )
        .await
        .map_err(unique("model", "这个厂商下已有同名模型"))?
        .last_insert_id() as i64,
        Some(id) => {
            let r = exec(
                &txn,
                "UPDATE models SET provider_id = ?, model = ?, label = ?, multiplier_milli = ?, enabled = ?, is_default = ? WHERE id = ?",
                vec![
                    i.provider_id.into(),
                    i.model.trim().into(),
                    label.into(),
                    milli.into(),
                    i.enabled.into(),
                    i.is_default.into(),
                    id.into(),
                ],
            )
            .await
            .map_err(unique("model", "这个厂商下已有同名模型"))?;
            if r.rows_affected() == 0 {
                return Err(AppError::NotFound);
            }
            id
        }
    };
    txn.commit().await?;
    Ok(id)
}

pub async fn delete_model(state: &AppState, id: i64) -> AppResult<()> {
    let r = exec(
        &state.db.write,
        "DELETE FROM models WHERE id = ?",
        vec![id.into()],
    )
    .await?;
    if r.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    Ok(())
}

/// 一次调用要走的路线。
pub struct Route {
    pub target: Target,
    pub key_source: api::KeySource,
    pub multiplier_milli: i64,
    /// 是否扣平台额度。
    pub deduct: bool,
    pub label: String,
}

#[derive(FromQueryResult)]
struct OwnRow {
    kind: String,
    base_url: String,
    api_key: String,
    model: String,
    enabled: bool,
    updated_at: String,
}

/// 选路：用户填了自有 Key 且启用就用自有 Key，否则用平台默认模型。
pub async fn route_for(state: &AppState, user_id: i64) -> AppResult<Route> {
    let own: Option<OwnRow> = one(
        &state.db.read,
        "SELECT kind, base_url, api_key, model, enabled, updated_at FROM user_keys WHERE user_id = ?",
        vec![user_id.into()],
    )
    .await?;
    if let Some(o) = own.filter(|o| o.enabled) {
        let deduct = settings::get(state, "quota.byok_deduct")
            .await?
            .as_bool()
            .unwrap_or(false);
        return Ok(Route {
            target: Target {
                kind: kind_parse(&o.kind),
                base_url: o.base_url,
                api_key: state.crypto.decrypt(&o.api_key)?,
                model: o.model.clone(),
            },
            key_source: api::KeySource::Own,
            multiplier_milli: quota::MILLI,
            deduct,
            label: o.model,
        });
    }
    platform_route(state, None).await
}

/// 平台模型的路线：`model_id` 为空时用默认模型。共享运行和换模型重跑走这里。
pub async fn platform_route(state: &AppState, model_id: Option<i64>) -> AppResult<Route> {
    #[derive(FromQueryResult)]
    struct R {
        kind: String,
        base_url: String,
        api_key: String,
        model: String,
        label: String,
        multiplier_milli: i64,
    }
    let r: Option<R> = one(
        &state.db.read,
        "SELECT p.kind, p.base_url, p.api_key, m.model, m.label, m.multiplier_milli
         FROM models m JOIN providers p ON p.id = m.provider_id
         WHERE m.enabled = 1 AND p.enabled = 1 AND p.api_key <> '' AND (? IS NULL OR m.id = ?)
         ORDER BY m.is_default DESC, m.id LIMIT 1",
        vec![model_id.into(), model_id.into()],
    )
    .await?;
    let r = r.ok_or_else(|| {
        if model_id.is_some() {
            AppError::Unavailable("所选模型不存在或已停用".into())
        } else {
            AppError::Unavailable(
                "管理员还没有配置可用的模型，请联系管理员，或在“模型与密钥”里填写自己的 Key".into(),
            )
        }
    })?;
    Ok(Route {
        target: Target {
            kind: kind_parse(&r.kind),
            base_url: r.base_url,
            api_key: state.crypto.decrypt(&r.api_key)?,
            model: r.model,
        },
        key_source: api::KeySource::Platform,
        multiplier_milli: r.multiplier_milli,
        deduct: true,
        label: r.label,
    })
}

/// 用一句极短的话试调一次，确认地址、Key、模型名都对。
pub async fn probe(state: &AppState, target: &Target) -> api::ProbeResult {
    let started = Instant::now();
    let turns = [llm::Turn {
        role: "user",
        content: "ping".into(),
    }];
    let timeout = settings::get_i64(state, "models.request_timeout_secs")
        .await
        .unwrap_or(60)
        .min(60);
    let r = llm::stream_chat(
        &state.http,
        target,
        "Reply with one word.",
        &turns,
        16,
        Duration::from_secs(timeout as u64),
        |_| {},
    )
    .await;
    let latency_ms = started.elapsed().as_millis() as u64;
    match r {
        Ok((text, usage)) => api::ProbeResult {
            ok: true,
            message: if text.trim().is_empty() {
                "连接成功".into()
            } else {
                format!(
                    "连接成功，模型回复：{}",
                    text.chars().take(40).collect::<String>()
                )
            },
            latency_ms,
            input_tokens: usage.map(|u| u.input),
            output_tokens: usage.map(|u| u.output),
        },
        Err(e) => api::ProbeResult {
            ok: false,
            message: e.to_string(),
            latency_ms,
            input_tokens: None,
            output_tokens: None,
        },
    }
}

pub async fn probe_model(state: &AppState, model_id: i64) -> AppResult<api::ProbeResult> {
    #[derive(FromQueryResult)]
    struct R {
        kind: String,
        base_url: String,
        api_key: String,
        model: String,
    }
    let r: R = one(
        &state.db.read,
        "SELECT p.kind, p.base_url, p.api_key, m.model FROM models m JOIN providers p ON p.id = m.provider_id WHERE m.id = ?",
        vec![model_id.into()],
    )
    .await?
    .ok_or(AppError::NotFound)?;
    if r.api_key.is_empty() {
        return Err(AppError::BadRequest("这个厂商还没有填写 Key".into()));
    }
    let t = Target {
        kind: kind_parse(&r.kind),
        base_url: r.base_url,
        api_key: state.crypto.decrypt(&r.api_key)?,
        model: r.model,
    };
    Ok(probe(state, &t).await)
}

// ---------- 用户自有 Key ----------

fn own_dto(state: &AppState, o: OwnRow) -> api::OwnKey {
    let hint = state
        .crypto
        .decrypt(&o.api_key)
        .map(|k| {
            k.chars()
                .rev()
                .take(4)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect()
        })
        .unwrap_or_default();
    api::OwnKey {
        kind: kind_parse(&o.kind),
        base_url: o.base_url,
        model: o.model,
        enabled: o.enabled,
        key_hint: hint,
        updated_at: o.updated_at,
    }
}

pub async fn own_key(state: &AppState, user: &CurrentUser) -> AppResult<Option<api::OwnKey>> {
    let o: Option<OwnRow> = one(
        &state.db.read,
        "SELECT kind, base_url, api_key, model, enabled, updated_at FROM user_keys WHERE user_id = ?",
        vec![user.user.id.into()],
    )
    .await?;
    Ok(o.map(|o| own_dto(state, o)))
}

pub async fn save_own_key(
    state: &AppState,
    user: &CurrentUser,
    i: &api::OwnKeyInput,
) -> AppResult<api::OwnKey> {
    llm::check_base_url(&i.base_url, false).map_err(|e| field("base_url", e))?;
    let model = i.model.trim();
    if model.is_empty() || model.len() > 120 || model.chars().any(char::is_whitespace) {
        return Err(field(
            "model",
            "请填写模型名，如 gpt-4.1-mini 或 claude-sonnet-4-5",
        ));
    }
    let key = match i
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|k| !k.is_empty())
    {
        Some(k) if k.len() > 500 => return Err(field("api_key", "Key 太长")),
        Some(k) => Some(state.crypto.encrypt(k)?),
        None => None,
    };
    let exists = scalar(
        &state.db.read,
        "SELECT COUNT(*) AS v FROM user_keys WHERE user_id = ?",
        vec![user.user.id.into()],
    )
    .await?
        > 0;
    let now = sql::now();
    match (exists, key) {
        (false, None) => return Err(field("api_key", "请填写 Key")),
        (false, Some(k)) => {
            exec(
                &state.db.write,
                "INSERT INTO user_keys (user_id, kind, base_url, api_key, model, enabled, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?)",
                vec![user.user.id.into(), kind_str(i.kind).into(), i.base_url.trim().trim_end_matches('/').into(), k.into(), model.into(), i.enabled.into(), now.into()],
            )
            .await?;
        }
        (true, k) => {
            exec(
                &state.db.write,
                "UPDATE user_keys SET kind = ?, base_url = ?, model = ?, enabled = ?, updated_at = ?, api_key = COALESCE(?, api_key) WHERE user_id = ?",
                vec![kind_str(i.kind).into(), i.base_url.trim().trim_end_matches('/').into(), model.into(), i.enabled.into(), now.into(), k.into(), user.user.id.into()],
            )
            .await?;
        }
    }
    own_key(state, user).await?.ok_or(AppError::NotFound)
}

pub async fn delete_own_key(state: &AppState, user: &CurrentUser) -> AppResult<()> {
    exec(
        &state.db.write,
        "DELETE FROM user_keys WHERE user_id = ?",
        vec![user.user.id.into()],
    )
    .await?;
    Ok(())
}

pub async fn probe_own_key(state: &AppState, user: &CurrentUser) -> AppResult<api::ProbeResult> {
    let o: OwnRow = one(
        &state.db.read,
        "SELECT kind, base_url, api_key, model, enabled, updated_at FROM user_keys WHERE user_id = ?",
        vec![user.user.id.into()],
    )
    .await?
    .ok_or(AppError::NotFound)?;
    let t = Target {
        kind: kind_parse(&o.kind),
        base_url: o.base_url,
        api_key: state.crypto.decrypt(&o.api_key)?,
        model: o.model,
    };
    Ok(probe(state, &t).await)
}

/// 可用的平台模型（只给名字和倍率，不含厂商信息）。
pub async fn options(state: &AppState) -> AppResult<Vec<api::ModelOption>> {
    #[derive(FromQueryResult)]
    struct R {
        id: i64,
        label: String,
        multiplier_milli: i64,
        is_default: bool,
    }
    let rows: Vec<R> = all(
        &state.db.read,
        "SELECT m.id, m.label, m.multiplier_milli, m.is_default FROM models m JOIN providers p ON p.id = m.provider_id
         WHERE m.enabled = 1 AND p.enabled = 1 AND p.api_key <> '' ORDER BY m.is_default DESC, m.label",
        vec![],
    )
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| api::ModelOption {
            id: r.id,
            label: r.label,
            multiplier: quota::multiplier_text(r.multiplier_milli),
            is_default: r.is_default,
        })
        .collect())
}
