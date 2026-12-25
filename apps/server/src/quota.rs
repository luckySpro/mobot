//! 额度账本（D15）：只追加，余额 = SUM(delta)。开户赠送、扣减、充值、兑换码都在这里。

use crate::auth::CurrentUser;
use crate::error::{AppError, AppResult, field};
use crate::sql::{self, all, exec, scalar};
use crate::{AppState, auth, settings};
use mobot_api_types as api;
use mobot_core::quota;
use sea_orm::{ConnectionTrait, FromQueryResult, TransactionTrait};

pub async fn balance<C: ConnectionTrait>(c: &C, user_id: i64) -> AppResult<i64> {
    Ok(scalar(
        c,
        "SELECT COALESCE(SUM(delta), 0) AS v FROM ledger WHERE user_id = ?",
        vec![user_id.into()],
    )
    .await?)
}

/// 发放开户赠送额度（`quota.signup_grant`）。已发过的不再发。
pub async fn grant_signup(state: &AppState, user_id: i64) -> AppResult<()> {
    let amount = settings::get_i64(state, "quota.signup_grant").await?;
    exec(
        &state.db.write,
        "INSERT INTO ledger (user_id, kind, delta, note, created_at)
         SELECT ?, 'grant', ?, '开户赠送', ?
         WHERE NOT EXISTS (SELECT 1 FROM ledger WHERE user_id = ? AND kind = 'grant')",
        vec![
            user_id.into(),
            amount.into(),
            sql::now().into(),
            user_id.into(),
        ],
    )
    .await?;
    Ok(())
}

/// 启动时给 1.1 之前创建、还没领过赠送的账号补发。
pub async fn backfill_signup_grants(state: &AppState) -> AppResult<u64> {
    let amount = settings::get_i64(state, "quota.signup_grant").await?;
    let r = exec(
        &state.db.write,
        "INSERT INTO ledger (user_id, kind, delta, note, created_at)
         SELECT id, 'grant', ?, '开户赠送（补发）', ? FROM users u
         WHERE NOT EXISTS (SELECT 1 FROM ledger l WHERE l.user_id = u.id AND l.kind = 'grant')",
        vec![amount.into(), sql::now().into()],
    )
    .await?;
    Ok(r.rows_affected())
}

/// 用掉的额度：一次模型调用的记账。`deduct` 为假时只记 token，不扣余额（自有 Key）。
pub struct UsageRecord<'a> {
    pub user_id: i64,
    pub key_source: api::KeySource,
    pub model: &'a str,
    pub input: i64,
    pub output: i64,
    pub cached: i64,
    pub multiplier_milli: i64,
    pub estimated: bool,
    pub message_id: i64,
    pub deduct: bool,
}

/// 写入一条 usage 账目，返回实际扣减量（正数）。
pub async fn record_usage<C: ConnectionTrait>(c: &C, r: &UsageRecord<'_>) -> AppResult<i64> {
    let charged = if r.deduct {
        quota::charge(r.input, r.output, r.multiplier_milli)
    } else {
        0
    };
    exec(
        c,
        "INSERT INTO ledger (user_id, kind, delta, key_source, model, input_tokens, output_tokens,
                             cached_tokens, multiplier_milli, estimated, message_id, created_at)
         VALUES (?, 'usage', ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        vec![
            r.user_id.into(),
            (-charged).into(),
            key_source_str(r.key_source).into(),
            r.model.into(),
            r.input.into(),
            r.output.into(),
            r.cached.into(),
            r.multiplier_milli.into(),
            r.estimated.into(),
            r.message_id.into(),
            sql::now().into(),
        ],
    )
    .await?;
    Ok(charged)
}

pub fn key_source_str(k: api::KeySource) -> &'static str {
    match k {
        api::KeySource::Platform => "platform",
        api::KeySource::Own => "own",
    }
}

pub fn key_source_parse(s: &str) -> Option<api::KeySource> {
    match s {
        "platform" => Some(api::KeySource::Platform),
        "own" => Some(api::KeySource::Own),
        _ => None,
    }
}

/// 平台额度是否还能发起调用。
pub async fn ensure_can_spend(state: &AppState, user_id: i64) -> AppResult<i64> {
    let b = balance(&state.db.read, user_id).await?;
    let overdraft = settings::get_i64(state, "quota.overdraft_tokens").await?;
    if quota::can_spend(b, overdraft) {
        Ok(b)
    } else {
        Err(AppError::QuotaExhausted)
    }
}

#[derive(FromQueryResult)]
struct Row {
    id: i64,
    kind: String,
    delta: i64,
    key_source: Option<String>,
    model: Option<String>,
    input_tokens: Option<i64>,
    output_tokens: Option<i64>,
    multiplier_milli: Option<i64>,
    estimated: bool,
    note: Option<String>,
    created_at: String,
}

fn entry(r: Row) -> api::LedgerEntry {
    api::LedgerEntry {
        id: r.id,
        kind: match r.kind.as_str() {
            "grant" => api::LedgerKind::Grant,
            "usage" => api::LedgerKind::Usage,
            "topup" => api::LedgerKind::Topup,
            "redeem" => api::LedgerKind::Redeem,
            "purchase" => api::LedgerKind::Purchase,
            "earn" => api::LedgerKind::Earn,
            _ => api::LedgerKind::Adjust,
        },
        delta: r.delta,
        key_source: r.key_source.as_deref().and_then(key_source_parse),
        model: r.model,
        input_tokens: r.input_tokens,
        output_tokens: r.output_tokens,
        multiplier: r.multiplier_milli.map(quota::multiplier_text),
        estimated: r.estimated,
        note: r.note,
        created_at: r.created_at,
    }
}

fn ago(secs: i64) -> String {
    sql::ts(mobot_storage::now() - time::Duration::seconds(secs))
}

pub async fn summary(state: &AppState, user_id: i64, recent: u64) -> AppResult<api::UsageSummary> {
    let db = &state.db.read;
    let balance = balance(db, user_id).await?;
    let total_granted = scalar(
        db,
        "SELECT COALESCE(SUM(delta), 0) AS v FROM ledger WHERE user_id = ? AND kind NOT IN ('usage', 'earn') AND delta > 0",
        vec![user_id.into()],
    )
    .await?;
    let used = |since: String| {
        scalar(
            db,
            "SELECT COALESCE(-SUM(delta), 0) AS v FROM ledger WHERE user_id = ? AND kind IN ('usage', 'purchase') AND created_at >= ?",
            vec![user_id.into(), since.into()],
        )
    };
    let used_24h = used(ago(86_400)).await?;
    let used_30d = used(ago(30 * 86_400)).await?;
    let own_tokens_30d = scalar(
        db,
        "SELECT COALESCE(SUM(COALESCE(input_tokens, 0) + COALESCE(output_tokens, 0)), 0) AS v FROM ledger
         WHERE user_id = ? AND kind = 'usage' AND key_source = 'own' AND created_at >= ?",
        vec![user_id.into(), ago(30 * 86_400).into()],
    )
    .await?;
    let rows: Vec<Row> = all(
        db,
        "SELECT id, kind, delta, key_source, model, input_tokens, output_tokens, multiplier_milli,
                estimated, note, created_at FROM ledger WHERE user_id = ? ORDER BY id DESC LIMIT ?",
        vec![user_id.into(), (recent.min(500) as i64).into()],
    )
    .await?;
    let warn_ratio = settings::get_i64(state, "quota.warn_ratio").await?;
    let overdraft = settings::get_i64(state, "quota.overdraft_tokens").await?;
    Ok(api::UsageSummary {
        balance,
        total_granted,
        used_24h,
        used_30d,
        own_tokens_30d,
        warn: total_granted > 0 && balance * 100 < total_granted * warn_ratio,
        exhausted: !quota::can_spend(balance, overdraft),
        recent: rows.into_iter().map(entry).collect(),
    })
}

/// 余额低于这条线时提醒：累计获得额度 × quota.warn_ratio%。
pub async fn warn_line(state: &AppState, user_id: i64) -> AppResult<i64> {
    let total_granted = scalar(
        &state.db.read,
        "SELECT COALESCE(SUM(delta), 0) AS v FROM ledger WHERE user_id = ? AND kind NOT IN ('usage', 'earn') AND delta > 0",
        vec![user_id.into()],
    )
    .await?;
    let ratio = settings::get_i64(state, "quota.warn_ratio").await?;
    Ok(total_granted * ratio / 100)
}

/// 管理员加减额度。
pub async fn adjust(
    state: &AppState,
    actor: &CurrentUser,
    user_id: i64,
    amount: i64,
    note: Option<&str>,
) -> AppResult<i64> {
    if amount == 0 || amount.abs() > 1_000_000_000_000 {
        return Err(field("amount", "额度要是非零整数，且不超过 1 万亿"));
    }
    let exists = scalar(
        &state.db.read,
        "SELECT COUNT(*) AS v FROM users WHERE id = ?",
        vec![user_id.into()],
    )
    .await?;
    if exists == 0 {
        return Err(AppError::NotFound);
    }
    let note = note.map(str::trim).filter(|s| !s.is_empty());
    if note.is_some_and(|n| n.chars().count() > 200) {
        return Err(field("note", "备注不能超过 200 字"));
    }
    exec(
        &state.db.write,
        "INSERT INTO ledger (user_id, kind, delta, note, actor_id, created_at) VALUES (?, ?, ?, ?, ?, ?)",
        vec![
            user_id.into(),
            if amount > 0 { "topup" } else { "adjust" }.into(),
            amount.into(),
            note.unwrap_or(if amount > 0 { "管理员充值" } else { "管理员扣减" })
                .into(),
            actor.user.id.into(),
            sql::now().into(),
        ],
    )
    .await?;
    tracing::info!(by = %actor.user.username, user_id, amount, "调整额度");
    balance(&state.db.read, user_id).await
}

pub async fn user_quotas(state: &AppState) -> AppResult<Vec<api::UserQuota>> {
    #[derive(FromQueryResult)]
    struct Q {
        user_id: i64,
        balance: i64,
        used_30d: i64,
    }
    let rows: Vec<Q> = all(
        &state.db.read,
        "SELECT u.id AS user_id,
                COALESCE((SELECT SUM(delta) FROM ledger l WHERE l.user_id = u.id), 0) AS balance,
                COALESCE((SELECT -SUM(delta) FROM ledger l WHERE l.user_id = u.id AND kind IN ('usage', 'purchase') AND created_at >= ?), 0) AS used_30d
         FROM users u ORDER BY u.id",
        vec![ago(30 * 86_400).into()],
    )
    .await?;
    Ok(rows
        .into_iter()
        .map(|q| api::UserQuota {
            user_id: q.user_id,
            balance: q.balance,
            used_30d: q.used_30d,
        })
        .collect())
}

// ---------- 兑换码 ----------

const CODE_ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

fn new_code() -> String {
    use rand::Rng;
    let mut rng = rand::rngs::OsRng;
    let raw: String = (0..16)
        .map(|_| CODE_ALPHABET[rng.gen_range(0..CODE_ALPHABET.len())] as char)
        .collect();
    format!(
        "{}-{}-{}-{}",
        &raw[0..4],
        &raw[4..8],
        &raw[8..12],
        &raw[12..16]
    )
}

fn normalize_code(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

fn code_hash(code: &str) -> String {
    auth::token_digest(&normalize_code(code))
}

#[derive(FromQueryResult)]
struct CodeRow {
    id: i64,
    hint: String,
    amount: i64,
    note: String,
    created_at: String,
    expires_at: Option<String>,
    used_by: Option<String>,
    used_at: Option<String>,
}

fn code_dto(r: CodeRow, code: Option<String>) -> api::RedeemCode {
    api::RedeemCode {
        id: r.id,
        code,
        hint: r.hint,
        amount: r.amount,
        note: r.note,
        created_at: r.created_at,
        expires_at: r.expires_at,
        used_by: r.used_by,
        used_at: r.used_at,
    }
}

pub async fn create_codes(
    state: &AppState,
    actor: &CurrentUser,
    req: &api::CreateRedeemCodesRequest,
) -> AppResult<Vec<api::RedeemCode>> {
    if req.count == 0 || req.count > 200 {
        return Err(field("count", "一次生成 1 到 200 个"));
    }
    let amount = match req.amount {
        Some(a) => a,
        None => settings::get_i64(state, "quota.redeem_default").await?,
    };
    if amount <= 0 || amount > 1_000_000_000_000 {
        return Err(field("amount", "面值要大于 0"));
    }
    let note = req.note.as_deref().map(str::trim).unwrap_or("");
    if note.chars().count() > 100 {
        return Err(field("note", "备注不能超过 100 字"));
    }
    let now = mobot_storage::now();
    let expires = req
        .valid_days
        .filter(|d| *d > 0)
        .map(|d| sql::ts(now + time::Duration::days(i64::from(d.min(3650)))));
    let txn = state.db.write.begin().await?;
    let mut out = Vec::new();
    for _ in 0..req.count {
        let code = new_code();
        let hint = code[code.len() - 4..].to_string();
        let r = exec(
            &txn,
            "INSERT INTO redeem_codes (code_hash, hint, amount, note, created_by, created_at, expires_at)
             VALUES (?, ?, ?, ?, ?, ?, ?)",
            vec![
                code_hash(&code).into(),
                hint.clone().into(),
                amount.into(),
                note.into(),
                actor.user.id.into(),
                sql::ts(now).into(),
                expires.clone().into(),
            ],
        )
        .await?;
        out.push(api::RedeemCode {
            id: r.last_insert_id() as i64,
            code: Some(code),
            hint,
            amount,
            note: note.into(),
            created_at: sql::ts(now),
            expires_at: expires.clone(),
            used_by: None,
            used_at: None,
        });
    }
    txn.commit().await?;
    tracing::info!(by = %actor.user.username, count = req.count, amount, "生成兑换码");
    Ok(out)
}

pub async fn list_codes(state: &AppState) -> AppResult<Vec<api::RedeemCode>> {
    let rows: Vec<CodeRow> = all(
        &state.db.read,
        "SELECT c.id, c.hint, c.amount, c.note, c.created_at, c.expires_at,
                u.username AS used_by, c.used_at
         FROM redeem_codes c LEFT JOIN users u ON u.id = c.used_by ORDER BY c.id DESC LIMIT 500",
        vec![],
    )
    .await?;
    Ok(rows.into_iter().map(|r| code_dto(r, None)).collect())
}

/// 用户兑换。同一个码只能用一次，用条件更新防止并发重复兑换。
pub async fn redeem(state: &AppState, user: &CurrentUser, code: &str) -> AppResult<i64> {
    if normalize_code(code).len() != 16 {
        return Err(field("code", "兑换码格式不对，应为 16 位字母数字"));
    }
    let h = code_hash(code);
    let now = sql::now();
    let txn = state.db.write.begin().await?;
    #[derive(FromQueryResult)]
    struct C {
        id: i64,
        amount: i64,
        expires_at: Option<String>,
        used_by: Option<i64>,
    }
    let c: Option<C> = sql::one(
        &txn,
        "SELECT id, amount, expires_at, used_by FROM redeem_codes WHERE code_hash = ?",
        vec![h.into()],
    )
    .await?;
    let Some(c) = c else {
        return Err(field("code", "兑换码不存在"));
    };
    if c.used_by.is_some() {
        return Err(field("code", "这个兑换码已经用过了"));
    }
    if c.expires_at.as_deref().is_some_and(|e| e <= now.as_str()) {
        return Err(field("code", "这个兑换码已过期"));
    }
    let r = exec(
        &txn,
        "UPDATE redeem_codes SET used_by = ?, used_at = ? WHERE id = ? AND used_by IS NULL",
        vec![user.user.id.into(), now.clone().into(), c.id.into()],
    )
    .await?;
    if r.rows_affected() != 1 {
        return Err(field("code", "这个兑换码已经用过了"));
    }
    exec(
        &txn,
        "INSERT INTO ledger (user_id, kind, delta, note, created_at) VALUES (?, 'redeem', ?, ?, ?)",
        vec![
            user.user.id.into(),
            c.amount.into(),
            format!("兑换码 …{}", &normalize_code(code)[12..]).into(),
            now.into(),
        ],
    )
    .await?;
    txn.commit().await?;
    tracing::info!(user = %user.user.username, amount = c.amount, "兑换额度");
    Ok(c.amount)
}

/// 管理员用量总览：最近 `days` 天，按用户、模型、日期汇总。
pub async fn overview(state: &AppState, days: u32) -> AppResult<api::UsageOverview> {
    let days = days.clamp(1, 365);
    let since = ago(i64::from(days) * 86_400);
    let db = &state.db.read;
    #[derive(FromQueryResult)]
    struct R {
        key: String,
        calls: i64,
        tokens: i64,
        charged: i64,
    }
    let group = |expr: &'static str, join: &'static str, order: &'static str| {
        let since = since.clone();
        async move {
            let rows: Vec<R> = all(
                db,
                &format!(
                    "SELECT {expr} AS key, COUNT(*) AS calls,
                            COALESCE(SUM(COALESCE(l.input_tokens, 0) + COALESCE(l.output_tokens, 0)), 0) AS tokens,
                            COALESCE(-SUM(l.delta), 0) AS charged
                     FROM ledger l {join} WHERE l.kind = 'usage' AND l.created_at >= ?
                     GROUP BY key ORDER BY {order} LIMIT 200"
                ),
                vec![since.into()],
            )
            .await?;
            Ok::<_, AppError>(
                rows.into_iter()
                    .map(|r| api::UsageRow {
                        key: r.key,
                        calls: r.calls,
                        tokens: r.tokens,
                        charged: r.charged,
                    })
                    .collect::<Vec<_>>(),
            )
        }
    };
    let by_user = group(
        "u.display_name || '（' || u.username || '）'",
        "JOIN users u ON u.id = l.user_id",
        "tokens DESC",
    )
    .await?;
    let by_model = group("COALESCE(l.model, '未知')", "", "tokens DESC").await?;
    let by_day = group("substr(l.created_at, 1, 10)", "", "key DESC").await?;
    let platform_paid = scalar(
        db,
        "SELECT COALESCE(SUM(cost), 0) AS v FROM runs WHERE pay_mode = 'platform' AND status = 'done' AND started_at >= ?",
        vec![since.clone().into()],
    )
    .await?;
    Ok(api::UsageOverview {
        days,
        total_tokens: by_model.iter().map(|r| r.tokens).sum(),
        total_charged: by_model.iter().map(|r| r.charged).sum(),
        platform_paid,
        by_user,
        by_model,
        by_day,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_grouped_and_normalized() {
        let c = new_code();
        assert_eq!(c.len(), 19);
        assert_eq!(normalize_code(&c).len(), 16);
        assert_eq!(
            code_hash(&c),
            code_hash(&c.to_lowercase().replace('-', " "))
        );
        assert!(!c.contains('O') && !c.contains('0') && !c.contains('I') && !c.contains('1'));
    }
}
