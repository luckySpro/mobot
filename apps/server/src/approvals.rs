//! 审批：任务停下来等用户确认。
//!
//! - tool：联网前确认（要用凭证，或每次联网）。模型对话状态存成检查点，等待期间不占运行名额；
//!   同意后从检查点接着跑，拒绝则告诉模型“没有同意”，让它用已有信息作答。
//! - deliver：结果送达前审核（每次，或新任务的前几次）。同意后照常送达和扣费；
//!   拒绝或超时不送达，模型已经花掉的 token 记在任务主人名下（订阅者不付）。

use crate::error::{AppError, AppResult};
use crate::sql::{self, all, exec, one, scalar};
use crate::tasks::Resume;
use crate::{AppState, llm, notify, settings};
use mobot_api_types as api;
use sea_orm::{FromQueryResult, TransactionTrait};
use serde::{Deserialize, Serialize};

/// 这次运行花掉的 token 怎么记账（拒绝或超时时用）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Spent {
    pub deduct: bool,
    pub multiplier_milli: i64,
    pub model: String,
    pub key_source: String,
}

/// 等待审核的结果。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Review {
    pub text: String,
    pub usage: llm::Usage,
    pub estimated: bool,
    pub fetches: i64,
    pub used_credential: bool,
    pub cost: i64,
}

#[derive(Serialize, Deserialize)]
struct ToolPayload {
    spent: Spent,
    /// 停下前已经完成的联网次数（工具调用次数里还有沙箱调用，不能拿来算）
    #[serde(default)]
    fetches: i64,
    checkpoint: llm::Checkpoint,
}

#[derive(Serialize, Deserialize)]
struct DeliverPayload {
    spent: Spent,
    review: Review,
}

#[allow(clippy::too_many_arguments)]
async fn create(
    state: &AppState,
    task_title: &str,
    user_id: i64,
    task_id: i64,
    conversation_id: i64,
    run_id: i64,
    kind: &str,
    detail: &str,
    payload: String,
) -> AppResult<i64> {
    let hours = settings::get_i64(state, "runtime.approval_timeout_hours")
        .await?
        .max(1);
    let expires = jiff::Timestamp::now()
        .checked_add(jiff::SignedDuration::from_hours(hours))
        .unwrap_or(jiff::Timestamp::MAX);
    let title = match kind {
        "tool" => format!("“{task_title}”要联网，需要你确认"),
        _ => format!("“{task_title}”的结果等你审核"),
    };
    let now = sql::now();
    let id = exec(
        &state.db.write,
        "INSERT INTO approvals (user_id, task_id, run_id, kind, title, detail, payload, status, expires_at, created_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, 'pending', ?, ?)",
        vec![
            user_id.into(),
            task_id.into(),
            run_id.into(),
            kind.into(),
            title.clone().into(),
            detail.into(),
            payload.into(),
            crate::tasks::jts(expires).into(),
            now.clone().into(),
        ],
    )
    .await?
    .last_insert_id() as i64;
    exec(
        &state.db.write,
        "UPDATE tasks SET last_status = ?, current_run_id = NULL WHERE id = ?",
        vec![
            (if kind == "tool" { "waiting" } else { "review" }).into(),
            task_id.into(),
        ],
    )
    .await?;
    let _ = notify::notice(
        state,
        conversation_id,
        &format!("{title}。打开“审批”处理，{hours} 小时内没处理这次运行就作废。"),
    )
    .await;
    crate::push::send(
        state,
        user_id,
        &title,
        detail,
        &format!("/approvals?id={id}"),
    )
    .await;
    // 没装推送的用户也能收到：任务设了 IM 机器人就再发一条。
    #[derive(FromQueryResult)]
    struct N {
        notify_url: String,
    }
    if let Some(N { notify_url }) = one::<N, _>(
        &state.db.read,
        "SELECT notify_url FROM tasks WHERE id = ?",
        vec![task_id.into()],
    )
    .await?
        && !notify_url.is_empty()
        && let Ok(url) = state.crypto.decrypt(&notify_url)
    {
        notify::webhook(
            state,
            &url,
            "",
            &format!("【{task_title}】{title}\n{detail}\n打开 mobot 的“审批”处理。"),
        )
        .await;
    }
    Ok(id)
}

/// 工具调用前停下：存检查点，运行记为 waiting。
#[allow(clippy::too_many_arguments)]
pub async fn pause_for_tool(
    state: &AppState,
    task_title: &str,
    user_id: i64,
    task_id: i64,
    conversation_id: i64,
    run_id: i64,
    fetches: i64,
    checkpoint: llm::Checkpoint,
    spent: Spent,
) -> AppResult<()> {
    let detail = checkpoint.reasons.join("\n");
    exec(
        &state.db.write,
        "UPDATE runs SET status = 'waiting', fetches = ? WHERE id = ?",
        vec![fetches.into(), run_id.into()],
    )
    .await?;
    let payload = serde_json::to_string(&ToolPayload {
        spent,
        fetches,
        checkpoint,
    })
    .map_err(|e| AppError::Internal(anyhow::anyhow!(e)))?;
    create(
        state,
        task_title,
        user_id,
        task_id,
        conversation_id,
        run_id,
        "tool",
        &detail,
        payload,
    )
    .await?;
    Ok(())
}

/// 结果送达前停下：结果先存在运行记录里，运行记为 review。
#[allow(clippy::too_many_arguments)]
pub async fn hold_for_review(
    state: &AppState,
    task_title: &str,
    user_id: i64,
    task_id: i64,
    conversation_id: i64,
    run_id: i64,
    review: Review,
    spent: Spent,
) -> AppResult<()> {
    exec(
        &state.db.write,
        "UPDATE runs SET status = 'review', content = ?, input_tokens = ?, output_tokens = ?, cost = ?, fetches = ? WHERE id = ?",
        vec![
            review.text.clone().into(),
            review.usage.input.into(),
            review.usage.output.into(),
            review.cost.into(),
            review.fetches.into(),
            run_id.into(),
        ],
    )
    .await?;
    let detail: String = review.text.chars().take(200).collect();
    let payload = serde_json::to_string(&DeliverPayload { spent, review })
        .map_err(|e| AppError::Internal(anyhow::anyhow!(e)))?;
    create(
        state,
        task_title,
        user_id,
        task_id,
        conversation_id,
        run_id,
        "deliver",
        &detail,
        payload,
    )
    .await?;
    Ok(())
}

#[derive(FromQueryResult)]
struct Row {
    id: i64,
    user_id: i64,
    task_id: i64,
    run_id: i64,
    task_title: String,
    conversation_id: i64,
    kind: String,
    title: String,
    detail: String,
    payload: String,
    status: String,
    created_at: String,
    expires_at: String,
    decided_at: Option<String>,
}

const SELECT: &str = "SELECT a.id, a.user_id, a.task_id, a.run_id, t.title AS task_title, t.conversation_id, a.kind, a.title,
    a.detail, a.payload, a.status, a.created_at, a.expires_at, a.decided_at
    FROM approvals a JOIN tasks t ON t.id = a.task_id";

fn dto(r: Row) -> api::Approval {
    let preview = (r.kind == "deliver")
        .then(|| serde_json::from_str::<DeliverPayload>(&r.payload).ok())
        .flatten()
        .map(|p| p.review.text.chars().take(4000).collect());
    api::Approval {
        id: r.id,
        task_id: r.task_id,
        run_id: r.run_id,
        task_title: r.task_title,
        kind: r.kind,
        title: r.title,
        detail: r.detail,
        preview,
        status: r.status,
        created_at: r.created_at,
        expires_at: r.expires_at,
        decided_at: r.decided_at,
    }
}

pub async fn list(
    state: &AppState,
    user_id: i64,
    status: Option<&str>,
) -> AppResult<Vec<api::Approval>> {
    let rows: Vec<Row> = match status {
        Some(s) => {
            all(
                &state.db.read,
                &format!("{SELECT} WHERE a.user_id = ? AND a.status = ? ORDER BY a.id DESC LIMIT 200"),
                vec![user_id.into(), s.into()],
            )
            .await?
        }
        None => {
            all(
                &state.db.read,
                &format!("{SELECT} WHERE a.user_id = ? ORDER BY a.status = 'pending' DESC, a.id DESC LIMIT 200"),
                vec![user_id.into()],
            )
            .await?
        }
    };
    Ok(rows.into_iter().map(dto).collect())
}

pub async fn pending_count(state: &AppState, user_id: i64) -> AppResult<i64> {
    Ok(scalar(
        &state.db.read,
        "SELECT COUNT(*) AS v FROM approvals WHERE user_id = ? AND status = 'pending'",
        vec![user_id.into()],
    )
    .await?)
}

/// 把待处理改成已同意 / 已拒绝；只有一个调用能改成功，重复点击不会跑两次。
pub async fn decide(
    state: &AppState,
    user_id: i64,
    id: i64,
    approve: bool,
) -> AppResult<api::Approval> {
    let now = sql::now();
    let n = exec(
        &state.db.write,
        "UPDATE approvals SET status = ?, decided_at = ? WHERE id = ? AND user_id = ? AND status = 'pending' AND expires_at > ?",
        vec![
            (if approve { "approved" } else { "rejected" }).into(),
            now.clone().into(),
            id.into(),
            user_id.into(),
            now.into(),
        ],
    )
    .await?
    .rows_affected();
    if n == 0 {
        // 过了期限但调度还没来得及作废：现在就作废，不再接受决定。
        expire(state).await?;
    }
    let r: Row = one(
        &state.db.write,
        &format!("{SELECT} WHERE a.id = ? AND a.user_id = ?"),
        vec![id.into(), user_id.into()],
    )
    .await?
    .ok_or(AppError::NotFound)?;
    if n == 0 {
        return Err(AppError::Conflict(match r.status.as_str() {
            "expired" => "已经超时，这次运行已作废".into(),
            _ => "已经处理过了".into(),
        }));
    }
    Ok(dto(r))
}

/// 按决定接着执行。拒绝结果时不再调模型。
pub async fn apply(state: &AppState, id: i64) -> AppResult<()> {
    let r: Row = one(
        &state.db.write,
        &format!("{SELECT} WHERE a.id = ?"),
        vec![id.into()],
    )
    .await?
    .ok_or(AppError::NotFound)?;
    let approved = r.status == "approved";
    let resume = match r.kind.as_str() {
        "tool" => {
            let p: ToolPayload = serde_json::from_str(&r.payload)
                .map_err(|e| AppError::Internal(anyhow::anyhow!(e)))?;
            Resume::Tool {
                run_id: r.run_id,
                approved,
                fetches: p.fetches,
                checkpoint: p.checkpoint,
            }
        }
        _ => {
            let p: DeliverPayload = serde_json::from_str(&r.payload)
                .map_err(|e| AppError::Internal(anyhow::anyhow!(e)))?;
            if !approved {
                drop_run(
                    state,
                    &r,
                    "rejected",
                    &p.spent,
                    p.review.usage,
                    p.review.estimated,
                )
                .await?;
                return Ok(());
            }
            Resume::Deliver {
                run_id: r.run_id,
                review: p.review,
            }
        }
    };
    let trigger: String = one::<TriggerRow, _>(
        &state.db.write,
        "SELECT trigger, attempt FROM runs WHERE id = ?",
        vec![r.run_id.into()],
    )
    .await?
    .map(|t| t.trigger)
    .unwrap_or_else(|| "manual".into());
    if let Err(e) =
        crate::tasks::execute_with(state, r.task_id, &trigger, 0, None, Some(resume)).await
    {
        // 接着跑时出错：别让运行一直停在等待状态。
        exec(
            &state.db.write,
            "UPDATE runs SET status = 'error', error = ?, finished_at = ? WHERE id = ? AND status IN ('waiting', 'review', 'running')",
            vec![
                format!("确认后接着运行失败：{}", e.message()).into(),
                sql::now().into(),
                r.run_id.into(),
            ],
        )
        .await?;
        return Err(e);
    }
    Ok(())
}

/// 服务重启后补做：已经同意或拒绝、但运行还停在等待上的审批（决定后、接着跑之前服务停了）。
pub async fn recover(state: &AppState) -> AppResult<usize> {
    #[derive(FromQueryResult)]
    struct Id {
        id: i64,
    }
    let ids: Vec<Id> = all(
        &state.db.write,
        "SELECT a.id FROM approvals a JOIN runs r ON r.id = a.run_id
         WHERE a.status IN ('approved', 'rejected') AND r.status IN ('waiting', 'review')",
        vec![],
    )
    .await?;
    let n = ids.len();
    for Id { id } in ids {
        let st = state.clone();
        tokio::spawn(async move {
            if let Err(e) = apply(&st, id).await {
                tracing::error!(error = ?e, approval = id, "重启后补做审批失败");
            }
        });
    }
    Ok(n)
}

#[derive(FromQueryResult)]
struct TriggerRow {
    trigger: String,
    #[allow(dead_code)]
    attempt: i64,
}

/// 运行作废（拒绝或超时）：不送达；已经花掉的 token 记在任务主人名下。
async fn drop_run(
    state: &AppState,
    r: &Row,
    status: &str,
    spent: &Spent,
    usage: llm::Usage,
    estimated: bool,
) -> AppResult<()> {
    let cost = if spent.deduct {
        mobot_core::quota::charge(usage.input, usage.output, spent.multiplier_milli)
    } else {
        0
    };
    let now = sql::now();
    let note = match status {
        "rejected" => "结果被拒绝，没有送达",
        _ => "审批超时，没有送达",
    };
    // 一个事务里做完，并且只在运行还停着时才记账：重启后补做也不会重复扣。
    let txn = state.db.write.begin().await?;
    let changed = exec(
        &txn,
        "UPDATE runs SET status = ?, error = ?, cost = ?, input_tokens = ?, output_tokens = ?, finished_at = ?
         WHERE id = ? AND status IN ('waiting', 'review')",
        vec![
            status.into(),
            note.into(),
            cost.into(),
            usage.input.into(),
            usage.output.into(),
            now.clone().into(),
            r.run_id.into(),
        ],
    )
    .await?
    .rows_affected();
    if changed == 0 {
        txn.rollback().await?;
        return Ok(());
    }
    if usage.input + usage.output > 0 {
        exec(
            &txn,
            "INSERT INTO ledger (user_id, kind, delta, key_source, model, input_tokens, output_tokens, cached_tokens,
                                 multiplier_milli, estimated, note, run_id, created_at)
             VALUES (?, 'usage', ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            vec![
                r.user_id.into(),
                (-cost).into(),
                spent.key_source.clone().into(),
                spent.model.clone().into(),
                usage.input.into(),
                usage.output.into(),
                usage.cached.into(),
                spent.multiplier_milli.into(),
                estimated.into(),
                note.into(),
                r.run_id.into(),
                now.clone().into(),
            ],
        )
        .await?;
    }
    exec(
        &txn,
        "UPDATE tasks SET last_status = ?, last_run_at = ?, current_run_id = NULL WHERE id = ?",
        vec![status.into(), now.into(), r.task_id.into()],
    )
    .await?;
    txn.commit().await?;
    Ok(())
}

/// 把超时的审批作废。调度每一拍调用一次。
pub async fn expire(state: &AppState) -> AppResult<u64> {
    let now = sql::now();
    let rows: Vec<Row> = all(
        &state.db.write,
        &format!("{SELECT} WHERE a.status = 'pending' AND a.expires_at <= ? LIMIT 200"),
        vec![now.clone().into()],
    )
    .await?;
    let mut n = 0;
    for r in rows {
        let changed = exec(
            &state.db.write,
            "UPDATE approvals SET status = 'expired', decided_at = ? WHERE id = ? AND status = 'pending'",
            vec![now.clone().into(), r.id.into()],
        )
        .await?
        .rows_affected();
        if changed == 0 {
            continue;
        }
        n += 1;
        let (spent, usage, estimated) = match r.kind.as_str() {
            "tool" => match serde_json::from_str::<ToolPayload>(&r.payload) {
                Ok(p) => (p.spent, p.checkpoint.usage.unwrap_or_default(), false),
                Err(_) => continue,
            },
            _ => match serde_json::from_str::<DeliverPayload>(&r.payload) {
                Ok(p) => (p.spent, p.review.usage, p.review.estimated),
                Err(_) => continue,
            },
        };
        drop_run(state, &r, "expired", &spent, usage, estimated).await?;
        let _ = notify::notice(
            state,
            r.conversation_id,
            &format!(
                "“{}”等你确认超时了，这次运行已作废，没有送达。",
                r.task_title
            ),
        )
        .await;
    }
    Ok(n)
}
