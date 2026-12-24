//! 会话与消息。发送消息 = 记录提问 → 选路 → 流式调用模型 → 写回答 + 记账（同一事务）。
//!
//! 生成在后台任务里完成：浏览器断开也会把回答和用量记完，账本不会漏记。

use crate::assistants;
use crate::auth::CurrentUser;
use crate::error::{AppError, AppResult, field};
use crate::llm::{self, Turn};
use crate::providers::{self, Route};
use crate::quota::{self, UsageRecord};
use crate::sql::{self, all, exec, one};
use crate::{AppState, settings};
use mobot_api_types as api;
use mobot_core::quota as rules;
use sea_orm::{FromQueryResult, TransactionTrait};
use std::time::Duration;
use tokio::sync::mpsc;

#[derive(FromQueryResult)]
struct ConvRow {
    id: i64,
    assistant_id: Option<i64>,
    title: String,
    last_message: Option<String>,
    updated_at: String,
    kind: String,
    task_id: Option<i64>,
    share_id: Option<i64>,
    share_pay_mode: Option<String>,
    schedule: Option<String>,
    timezone: Option<String>,
}

fn conv_dto(r: ConvRow, default_pay: &str) -> api::Conversation {
    let schedule_text = r.schedule.as_deref().and_then(|s| {
        serde_json::from_str::<mobot_core::schedule::Schedule>(s)
            .ok()
            .map(|sc| sc.describe())
    });
    let _ = &r.timezone;
    api::Conversation {
        id: r.id,
        assistant_id: r.assistant_id,
        title: r.title,
        last_message: r.last_message.map(|m| m.chars().take(80).collect()),
        updated_at: r.updated_at,
        pay_mode: r
            .share_id
            .map(|_| r.share_pay_mode.unwrap_or_else(|| default_pay.to_owned())),
        kind: r.kind,
        task_id: r.task_id,
        share_id: r.share_id,
        schedule_text,
    }
}

const CONV_SELECT: &str = "SELECT c.id, c.assistant_id, c.title, c.updated_at, c.kind, c.task_id, c.share_id,
    (SELECT content FROM messages m WHERE m.conversation_id = c.id ORDER BY m.id DESC LIMIT 1) AS last_message,
    s.pay_mode AS share_pay_mode, t.schedule, t.timezone
    FROM conversations c
    LEFT JOIN shares s ON s.id = c.share_id
    LEFT JOIN tasks t ON t.id = COALESCE(c.task_id, s.task_id)";

pub async fn default_pay_mode(state: &AppState) -> AppResult<String> {
    settings::get_string(state, "runtime.share_pay_mode").await
}

pub async fn list(state: &AppState, user: &CurrentUser) -> AppResult<Vec<api::Conversation>> {
    let rows: Vec<ConvRow> = all(
        &state.db.read,
        &format!(
            "{CONV_SELECT} WHERE c.user_id = ? ORDER BY c.updated_at DESC, c.id DESC LIMIT 200"
        ),
        vec![user.user.id.into()],
    )
    .await?;
    let dp = default_pay_mode(state).await?;
    Ok(rows.into_iter().map(|r| conv_dto(r, &dp)).collect())
}

pub async fn owned(state: &AppState, user: &CurrentUser, id: i64) -> AppResult<api::Conversation> {
    let r: Option<ConvRow> = one(
        &state.db.read,
        &format!("{CONV_SELECT} WHERE c.id = ? AND c.user_id = ?"),
        vec![id.into(), user.user.id.into()],
    )
    .await?;
    // 别人的会话和不存在的会话一样返回 404，不泄露是否存在。
    let dp = default_pay_mode(state).await?;
    r.map(|r| conv_dto(r, &dp)).ok_or(AppError::NotFound)
}

/// 新话题。当前话题还是空的就直接用它，避免攒下一堆空话题。
pub async fn create(
    state: &AppState,
    user: &CurrentUser,
    req: &api::CreateConversationRequest,
) -> AppResult<api::Conversation> {
    let aid = assistants::resolve(state, user.user.id, req.assistant_id).await?;
    let title = req
        .title
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(|t| t.chars().take(40).collect::<String>());
    let txn = state.db.write.begin().await?;
    let empty = sql::scalar(
        &txn,
        "SELECT c.id AS v FROM assistants a JOIN conversations c ON c.id = a.current_conversation_id
         WHERE a.id = ? AND NOT EXISTS (SELECT 1 FROM messages m WHERE m.conversation_id = c.id)",
        vec![aid.into()],
    )
    .await?;
    let id = if empty > 0 && title.is_none() {
        // 让“新话题”从现在开始：之前的定时结果留在上一个话题里。
        exec(
            &txn,
            "UPDATE conversations SET created_at = ? WHERE id = ?",
            vec![sql::now().into(), empty.into()],
        )
        .await?;
        empty
    } else {
        assistants::new_topic(
            &txn,
            user.user.id,
            aid,
            title.as_deref().unwrap_or("新会话"),
        )
        .await?
    };
    txn.commit().await?;
    owned(state, user, id).await
}

pub async fn delete(state: &AppState, user: &CurrentUser, id: i64) -> AppResult<()> {
    let r = exec(
        &state.db.write,
        "DELETE FROM conversations WHERE id = ? AND user_id = ?",
        vec![id.into(), user.user.id.into()],
    )
    .await?;
    if r.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    exec(
        &state.db.write,
        "UPDATE assistants SET current_conversation_id = NULL WHERE current_conversation_id = ?",
        vec![id.into()],
    )
    .await?;
    Ok(())
}

#[derive(FromQueryResult)]
struct MsgRow {
    id: i64,
    role: String,
    content: String,
    status: String,
    model: Option<String>,
    key_source: Option<String>,
    input_tokens: Option<i64>,
    output_tokens: Option<i64>,
    charged: Option<i64>,
    created_at: String,
    kind: String,
    run_id: Option<i64>,
    task_title: Option<String>,
}

fn msg_dto(r: MsgRow) -> api::Message {
    api::Message {
        id: r.id,
        role: if r.role == "user" {
            api::MessageRole::User
        } else {
            api::MessageRole::Assistant
        },
        content: r.content,
        status: match r.status.as_str() {
            "streaming" => api::MessageStatus::Streaming,
            "error" => api::MessageStatus::Error,
            _ => api::MessageStatus::Done,
        },
        model: r.model,
        key_source: r.key_source.as_deref().and_then(quota::key_source_parse),
        input_tokens: r.input_tokens,
        output_tokens: r.output_tokens,
        charged: r.charged,
        created_at: r.created_at,
        kind: r.kind,
        run_id: r.run_id,
        task_title: r.task_title,
    }
}

const MSG_COLS: &str = "id, role, content, status, model, key_source, input_tokens, output_tokens, charged, created_at, kind, run_id,
    (SELECT t.title FROM runs r JOIN tasks t ON t.id = r.task_id WHERE r.id = run_id) AS task_title";

/// 一个话题里能看到的消息：话题自己的，加上同一助手的定时任务在这个话题期间发来的结果和提醒。
/// 任务仍有各自的会话保存完整记录，这里只是合并显示，不复制数据。参数顺序见 `timeline_args`。
const TIMELINE: &str = "(m.conversation_id = ? OR (m.kind IN ('result', 'notice') AND EXISTS (
    SELECT 1 FROM conversations topic JOIN conversations tc ON tc.assistant_id = topic.assistant_id
    JOIN assistants a ON a.id = topic.assistant_id
    WHERE topic.id = ? AND topic.kind = 'chat' AND tc.id = m.conversation_id AND tc.kind = 'task'
      AND (m.created_at >= topic.created_at OR NOT EXISTS (
        SELECT 1 FROM conversations p WHERE p.assistant_id = topic.assistant_id AND p.kind = 'chat' AND p.id < topic.id))
      AND (topic.id = a.current_conversation_id OR m.created_at < COALESCE(
        (SELECT MIN(n.created_at) FROM conversations n WHERE n.assistant_id = topic.assistant_id AND n.kind = 'chat' AND n.id > topic.id),
        topic.updated_at)))))";

fn timeline_args(conv: i64) -> Vec<sea_orm::Value> {
    vec![conv.into(), conv.into()]
}

async fn message(state: &AppState, id: i64) -> AppResult<api::Message> {
    let r: Option<MsgRow> = one(
        &state.db.write,
        &format!("SELECT {MSG_COLS} FROM messages WHERE id = ?"),
        vec![id.into()],
    )
    .await?;
    r.map(msg_dto).ok_or(AppError::NotFound)
}

pub async fn messages(
    state: &AppState,
    user: &CurrentUser,
    conv: i64,
) -> AppResult<Vec<api::Message>> {
    owned(state, user, conv).await?;
    let rows: Vec<MsgRow> = all(
        &state.db.read,
        &format!("SELECT {MSG_COLS} FROM (SELECT m.* FROM messages m WHERE {TIMELINE} ORDER BY m.id DESC LIMIT 500) ORDER BY id"),
        timeline_args(conv),
    )
    .await?;
    Ok(rows.into_iter().map(msg_dto).collect())
}

/// 校验、选路、记录提问，返回事件流的接收端。生成本身在后台任务里跑。
pub async fn send(
    state: &AppState,
    user: &CurrentUser,
    conv: i64,
    content: &str,
) -> AppResult<mpsc::Receiver<api::ChatEvent>> {
    let content = content.trim();
    if content.is_empty() {
        return Err(field("content", "消息不能为空"));
    }
    if content.chars().count() > 20_000 {
        return Err(field("content", "消息太长，请控制在 2 万字以内"));
    }
    let c = owned(state, user, conv).await?;
    // “/技能名 问题”：用该技能的说明作为本次的系统提示。
    let skill = crate::skills::from_message(state, user.user.id, content).await?;
    let mut system = assistants::persona(state, c.assistant_id).await?;
    system.push_str("用用户使用的语言回答，先给结论，再给必要的细节；不确定的事直说不确定。");
    let question = match &skill {
        Some((name, body, q)) => {
            system.push_str(&format!("\n\n这次按用户的技能“{name}”来做：\n{body}"));
            q.as_str()
        }
        None => content,
    };
    let route = providers::route_for(state, user.user.id).await?;
    if route.deduct {
        quota::ensure_can_spend(state, user.user.id).await?;
    }
    let history_n = settings::get_i64(state, "models.history_messages").await?;
    let max_tokens = settings::get_i64(state, "models.max_output_tokens").await?;
    let timeout = settings::get_i64(state, "models.request_timeout_secs").await?;

    // 历史：只带已完成的消息，保持 user/assistant 交替从 user 开始。
    #[derive(FromQueryResult)]
    struct H {
        role: String,
        content: String,
    }
    let hist: Vec<H> = all(
        &state.db.read,
        &format!("SELECT role, content FROM (SELECT m.id, m.role, m.content FROM messages m WHERE {TIMELINE} AND m.status = 'done' AND m.kind != 'notice' ORDER BY m.id DESC LIMIT ?) ORDER BY id"),
        {
            let mut v = timeline_args(conv);
            v.push(history_n.into());
            v
        },
    )
    .await?;
    let mut turns: Vec<Turn> = Vec::new();
    for h in hist {
        let role = if h.role == "user" {
            "user"
        } else {
            "assistant"
        };
        match turns.last_mut() {
            Some(last) if last.role == role => {
                last.content.push_str("\n\n");
                last.content.push_str(&h.content);
            }
            None if role == "assistant" => {}
            _ => turns.push(Turn {
                role,
                content: h.content,
            }),
        }
    }
    match turns.last_mut() {
        Some(last) if last.role == "user" => {
            last.content.push_str("\n\n");
            last.content.push_str(question);
        }
        _ => turns.push(Turn {
            role: "user",
            content: question.into(),
        }),
    }

    let now = sql::now();
    let txn = state.db.write.begin().await?;
    let user_msg_id = exec(
        &txn,
        "INSERT INTO messages (conversation_id, role, content, status, created_at) VALUES (?, 'user', ?, 'done', ?)",
        vec![conv.into(), content.into(), now.clone().into()],
    )
    .await?
    .last_insert_id() as i64;
    let asst_id = exec(
        &txn,
        "INSERT INTO messages (conversation_id, role, content, status, model, key_source, created_at) VALUES (?, 'assistant', '', 'streaming', ?, ?, ?)",
        vec![conv.into(), route.label.clone().into(), quota::key_source_str(route.key_source).into(), now.clone().into()],
    )
    .await?
    .last_insert_id() as i64;
    let title = if c.title == "新会话" {
        Some(
            content
                .lines()
                .next()
                .unwrap_or("")
                .chars()
                .take(24)
                .collect::<String>(),
        )
    } else {
        None
    };
    exec(
        &txn,
        "UPDATE conversations SET updated_at = ?, title = COALESCE(?, title) WHERE id = ?",
        vec![now.into(), title.into(), conv.into()],
    )
    .await?;
    txn.commit().await?;

    let (tx, rx) = mpsc::channel(256);
    let _ = tx
        .send(api::ChatEvent::Start {
            user_message: message(state, user_msg_id).await?,
            assistant_id: asst_id,
            model: route.label.clone(),
            key_source: route.key_source,
        })
        .await;
    let job = Job {
        state: state.clone(),
        user_id: user.user.id,
        system,
        asst_id,
        route,
        turns,
        max_tokens,
        timeout: Duration::from_secs(timeout.max(10) as u64),
    };
    tokio::spawn(job.run(tx));
    Ok(rx)
}

struct Job {
    state: AppState,
    user_id: i64,
    system: String,
    asst_id: i64,
    route: Route,
    turns: Vec<Turn>,
    max_tokens: i64,
    timeout: Duration,
}

impl Job {
    async fn run(self, tx: mpsc::Sender<api::ChatEvent>) {
        let tx2 = tx.clone();
        let result = llm::stream_chat(
            &self.state.http,
            &self.route.target,
            &self.system,
            &self.turns,
            self.max_tokens,
            self.timeout,
            |d| {
                // 浏览器断开时发送失败，忽略即可，生成继续。
                let _ = tx2.try_send(api::ChatEvent::Delta { text: d.to_owned() });
            },
        )
        .await;
        let ev = match self.finish(result).await {
            Ok(ev) => ev,
            Err(e) => {
                tracing::error!(error = ?e, message_id = self.asst_id, "记录回答失败");
                api::ChatEvent::Error {
                    code: e.code().into(),
                    message: e.message(),
                }
            }
        };
        let _ = tx.send(ev).await;
    }

    async fn finish(
        &self,
        result: Result<(String, Option<llm::Usage>), llm::LlmError>,
    ) -> AppResult<api::ChatEvent> {
        let st = &self.state;
        match result {
            Ok((text, usage)) => {
                let (u, estimated) = match usage {
                    Some(u) => (u, false),
                    None => {
                        let input: i64 = self
                            .turns
                            .iter()
                            .map(|t| rules::estimate_tokens(&t.content))
                            .sum::<i64>()
                            + rules::estimate_tokens(&self.system);
                        (
                            llm::Usage {
                                input,
                                output: rules::estimate_tokens(&text),
                                cached: 0,
                            },
                            true,
                        )
                    }
                };
                let txn = st.db.write.begin().await?;
                let charged = quota::record_usage(
                    &txn,
                    &UsageRecord {
                        user_id: self.user_id,
                        key_source: self.route.key_source,
                        model: &self.route.target.model,
                        input: u.input,
                        output: u.output,
                        cached: u.cached,
                        multiplier_milli: self.route.multiplier_milli,
                        estimated,
                        message_id: self.asst_id,
                        deduct: self.route.deduct,
                    },
                )
                .await?;
                exec(
                    &txn,
                    "UPDATE messages SET content = ?, status = 'done', input_tokens = ?, output_tokens = ?, charged = ? WHERE id = ?",
                    vec![text.into(), u.input.into(), u.output.into(), charged.into(), self.asst_id.into()],
                )
                .await?;
                txn.commit().await?;
                Ok(api::ChatEvent::Done {
                    message: message(st, self.asst_id).await?,
                    balance: quota::balance(&st.db.write, self.user_id).await?,
                })
            }
            Err(e) => {
                tracing::warn!(error = %e, model = %self.route.target.model, "模型调用失败");
                // 失败不扣额度：厂商没有给出 usage，也就没有可核对的用量。
                exec(
                    &st.db.write,
                    "UPDATE messages SET content = ?, status = 'error', charged = 0 WHERE id = ?",
                    vec![e.to_string().into(), self.asst_id.into()],
                )
                .await?;
                Ok(api::ChatEvent::Error {
                    code: e.code().into(),
                    message: e.to_string(),
                })
            }
        }
    }
}

/// 服务重启时把卡在 streaming 的回答标记为中断。
pub async fn mark_interrupted(state: &AppState) -> AppResult<u64> {
    Ok(exec(
        &state.db.write,
        "UPDATE messages SET status = 'error', content = CASE WHEN content = '' THEN '服务重启，回答被中断' ELSE content END WHERE status = 'streaming'",
        vec![],
    )
    .await?
    .rows_affected())
}
