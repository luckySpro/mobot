//! 设置中心服务（D20）：读取、批量修改、变更日志、回滚、导入导出。
//!
//! 存储规则：`settings` 表只保存与默认值不同的项；值为 JSON 文本，敏感项加密。
//! 变更日志记录存储形态（敏感项仍是密文），回滚时原样写回。

use crate::auth::CurrentUser;
use crate::error::{AppError, AppResult};
use crate::{AppState, fmt_time};
use mobot_api_types as api;
use mobot_core::I18n;
use mobot_core::settings::{self as reg, Category, SettingDef};
use mobot_storage::entity::{setting, setting_audit, user};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter, QueryOrder,
    QuerySelect, Set, TransactionTrait,
};
use serde_json::Value;
use std::collections::HashMap;

pub const MASK: &str = "********";

fn i18n(t: I18n) -> api::I18nText {
    api::I18nText {
        zh_hans: t.zh_hans.into(),
        zh_hant: t.zh_hant.into(),
        en: t.en.into(),
        ja: t.ja.into(),
    }
}

/// 读取某项的有效值（敏感项返回明文），供服务内部使用。
pub async fn get(state: &AppState, key: &str) -> AppResult<Value> {
    let def = reg::find(key)
        .ok_or_else(|| AppError::Internal(anyhow::anyhow!("未注册的配置项 {key}")))?;
    let row = setting::Entity::find_by_id(key.to_string())
        .one(&state.db.read)
        .await?;
    Ok(match row {
        Some(r) => decode(state, def, &r.value)?,
        None => def.default_value(),
    })
}

pub async fn get_i64(state: &AppState, key: &str) -> AppResult<i64> {
    get(state, key)
        .await?
        .as_i64()
        .ok_or_else(|| AppError::Internal(anyhow::anyhow!("{key} 不是整数")))
}

pub async fn get_bool(state: &AppState, key: &str) -> AppResult<bool> {
    get(state, key)
        .await?
        .as_bool()
        .ok_or_else(|| AppError::Internal(anyhow::anyhow!("{key} 不是开关")))
}

pub async fn get_string(state: &AppState, key: &str) -> AppResult<String> {
    Ok(get(state, key)
        .await?
        .as_str()
        .unwrap_or_default()
        .to_string())
}

fn encode(state: &AppState, def: &SettingDef, v: &Value) -> AppResult<String> {
    if def.sensitive() {
        Ok(state.crypto.encrypt(v.as_str().unwrap_or_default())?)
    } else {
        Ok(v.to_string())
    }
}

fn decode(state: &AppState, def: &SettingDef, stored: &str) -> AppResult<Value> {
    if def.sensitive() {
        Ok(Value::String(state.crypto.decrypt(stored)?))
    } else {
        serde_json::from_str(stored)
            .map_err(|e| AppError::Internal(anyhow::anyhow!("{} 的存储值无法解析：{e}", def.key)))
    }
}

/// 给界面看的值：敏感项只显示是否已设置。
fn display(state: &AppState, def: &SettingDef, stored: Option<&str>) -> Value {
    match stored {
        None if def.sensitive() => Value::String(String::new()),
        None => def.default_value(),
        Some(_) if def.sensitive() => Value::String(MASK.into()),
        Some(s) => decode(state, def, s).unwrap_or(Value::Null),
    }
}

pub async fn list(state: &AppState) -> AppResult<Vec<api::SettingCategory>> {
    let rows: HashMap<String, setting::Model> = setting::Entity::find()
        .all(&state.db.read)
        .await?
        .into_iter()
        .map(|r| (r.key.clone(), r))
        .collect();
    let names = usernames(state, rows.values().map(|r| r.updated_by)).await?;
    Ok(Category::ALL
        .iter()
        .map(|c| api::SettingCategory {
            key: c.key().into(),
            label: i18n(c.label()),
            items: reg::REGISTRY
                .iter()
                .filter(|d| d.category == *c)
                .map(|d| {
                    let row = rows.get(d.key);
                    api::SettingItem {
                        key: d.key.into(),
                        kind: serde_json::to_value(&d.kind).unwrap_or(Value::Null),
                        value: display(state, d, row.map(|r| r.value.as_str())),
                        default: if d.sensitive() {
                            Value::String(String::new())
                        } else {
                            d.default_value()
                        },
                        is_default: row.is_none(),
                        sensitive: d.sensitive(),
                        label: i18n(d.label),
                        help: i18n(d.help),
                        updated_at: row.map(|r| fmt_time(r.updated_at)),
                        updated_by: row.and_then(|r| names.get(&r.updated_by).cloned()),
                    }
                })
                .collect(),
        })
        .collect())
}

async fn usernames(
    state: &AppState,
    ids: impl Iterator<Item = i64>,
) -> AppResult<HashMap<i64, String>> {
    let ids: Vec<i64> = ids.collect();
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    Ok(user::Entity::find()
        .filter(user::Column::Id.is_in(ids))
        .all(&state.db.read)
        .await?
        .into_iter()
        .map(|u| (u.id, u.username))
        .collect())
}

/// 批量修改：先全部校验，全部通过才在一个事务里写入并记日志。
/// `value = null` 表示恢复默认；敏感项传入掩码表示“保持不变”。
pub async fn apply(
    state: &AppState,
    actor: &CurrentUser,
    changes: &[api::SettingChange],
) -> AppResult<usize> {
    let mut errors = vec![];
    let mut planned: Vec<(&'static SettingDef, Option<String>)> = vec![];
    for c in changes {
        let Some(def) = reg::find(&c.key) else {
            errors.push(api::FieldError {
                field: c.key.clone(),
                message: "未知配置项".into(),
            });
            continue;
        };
        if c.value.is_null() {
            planned.push((def, None));
            continue;
        }
        if def.sensitive() && c.value.as_str() == Some(MASK) {
            continue;
        }
        match def.validate(&c.value) {
            Ok(v) if v == def.default_value() => planned.push((def, None)),
            Ok(v) => planned.push((def, Some(encode(state, def, &v)?))),
            Err(e) => errors.push(api::FieldError {
                field: c.key.clone(),
                message: e.to_string(),
            }),
        }
    }
    if !errors.is_empty() {
        return Err(AppError::Validation(errors));
    }
    let txn = state.db.write.begin().await?;
    let mut n = 0;
    for (def, new) in planned {
        if write_one(&txn, def, new, actor.user.id, None, state).await? {
            n += 1;
        }
    }
    txn.commit().await?;
    Ok(n)
}

/// 写一项并记日志；值没变时不写，返回 false。
async fn write_one<C: ConnectionTrait>(
    conn: &C,
    def: &SettingDef,
    new: Option<String>,
    actor_id: i64,
    rollback_of: Option<i64>,
    state: &AppState,
) -> AppResult<bool> {
    let old = setting::Entity::find_by_id(def.key.to_string())
        .one(conn)
        .await?;
    let old_stored = old.as_ref().map(|r| r.value.clone());
    let same = match (&old_stored, &new) {
        (None, None) => true,
        (Some(a), Some(b)) if def.sensitive() => state
            .crypto
            .decrypt(a)
            .ok()
            .is_some_and(|pa| state.crypto.decrypt(b).ok().is_some_and(|pb| pa == pb)),
        (Some(a), Some(b)) => a == b,
        _ => false,
    };
    if same {
        return Ok(false);
    }
    let now = mobot_storage::now();
    match (&old, &new) {
        (Some(_), None) => {
            setting::Entity::delete_by_id(def.key.to_string())
                .exec(conn)
                .await?;
        }
        (Some(r), Some(v)) => {
            let mut am: setting::ActiveModel = r.clone().into();
            am.value = Set(v.clone());
            am.updated_at = Set(now);
            am.updated_by = Set(actor_id);
            am.update(conn).await?;
        }
        (None, Some(v)) => {
            setting::ActiveModel {
                key: Set(def.key.into()),
                value: Set(v.clone()),
                updated_at: Set(now),
                updated_by: Set(actor_id),
            }
            .insert(conn)
            .await?;
        }
        (None, None) => {}
    }
    setting_audit::ActiveModel {
        key: Set(def.key.into()),
        old_value: Set(old_stored),
        new_value: Set(new),
        actor_id: Set(actor_id),
        rollback_of: Set(rollback_of),
        created_at: Set(now),
        ..Default::default()
    }
    .insert(conn)
    .await?;
    Ok(true)
}

pub async fn audit(
    state: &AppState,
    key: Option<&str>,
    limit: u64,
) -> AppResult<Vec<api::SettingAuditEntry>> {
    let mut q = setting_audit::Entity::find()
        .order_by_desc(setting_audit::Column::Id)
        .limit(limit.clamp(1, 500));
    if let Some(k) = key {
        q = q.filter(setting_audit::Column::Key.eq(k));
    }
    let rows = q.all(&state.db.read).await?;
    let names = usernames(state, rows.iter().map(|r| r.actor_id)).await?;
    Ok(rows
        .into_iter()
        .map(|r| {
            let def = reg::find(&r.key);
            let show = |v: &Option<String>| match (def, v) {
                (Some(d), v) => display(state, d, v.as_deref()),
                (None, Some(s)) => serde_json::from_str(s).unwrap_or(Value::Null),
                (None, None) => Value::Null,
            };
            api::SettingAuditEntry {
                id: r.id,
                old_value: show(&r.old_value),
                new_value: show(&r.new_value),
                key: r.key,
                actor: names.get(&r.actor_id).cloned().unwrap_or_default(),
                created_at: fmt_time(r.created_at),
                rollback_of: r.rollback_of,
            }
        })
        .collect())
}

/// 把某条变更之前的值写回去，并记一条带 `rollback_of` 的新日志。
pub async fn rollback(state: &AppState, actor: &CurrentUser, audit_id: i64) -> AppResult<bool> {
    let entry = setting_audit::Entity::find_by_id(audit_id)
        .one(&state.db.read)
        .await?
        .ok_or(AppError::NotFound)?;
    let def = reg::find(&entry.key)
        .ok_or_else(|| AppError::Conflict("该配置项已不存在，无法回滚".into()))?;
    if let Some(s) = &entry.old_value {
        // 旧值必须仍然符合当前规则（范围可能已收紧）。
        let v = decode(state, def, s)?;
        def.validate(&v)
            .map_err(|e| AppError::Conflict(format!("旧值已不符合当前规则：{e}")))?;
    }
    let txn = state.db.write.begin().await?;
    let changed = write_one(
        &txn,
        def,
        entry.old_value.clone(),
        actor.user.id,
        Some(audit_id),
        state,
    )
    .await?;
    txn.commit().await?;
    Ok(changed)
}

/// 导出与默认值不同的非敏感项。
pub async fn export(state: &AppState) -> AppResult<api::SettingsExport> {
    let mut values = serde_json::Map::new();
    for r in setting::Entity::find().all(&state.db.read).await? {
        if let Some(def) = reg::find(&r.key).filter(|d| !d.sensitive()) {
            values.insert(r.key.clone(), decode(state, def, &r.value)?);
        }
    }
    Ok(api::SettingsExport {
        exported_at: fmt_time(mobot_storage::now()),
        server_version: env!("CARGO_PKG_VERSION").into(),
        values,
    })
}

/// 导入：只处理文件里出现的键；敏感项拒绝导入（导出也不含）。
pub async fn import(
    state: &AppState,
    actor: &CurrentUser,
    data: &api::SettingsExport,
) -> AppResult<usize> {
    let mut changes = vec![];
    for (k, v) in &data.values {
        if reg::find(k).is_some_and(|d| d.sensitive()) {
            return Err(crate::error::field(k, "敏感项不能通过导入设置"));
        }
        changes.push(api::SettingChange {
            key: k.clone(),
            value: v.clone(),
        });
    }
    apply(state, actor, &changes).await
}
