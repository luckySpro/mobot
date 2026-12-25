//! 会话与消息。发送消息 = 记录提问 → 选路 → 流式调用模型 → 写回答 + 记账（同一事务）。
//!
//! 生成在后台任务里完成：浏览器断开也会把回答和用量记完，账本不会漏记。

use crate::assistants;
use crate::auth::CurrentUser;
use crate::chat_tools::{self, ChatTools};
use crate::egress::Fetcher;
use crate::error::{AppError, AppResult, field};
use crate::llm::{self, Turn};
use crate::providers::{self, Route};
use crate::quota::{self, UsageRecord};
use crate::sql::{self, all, exec, one};
use crate::{AppState, settings, shares};
use mobot_api_types as api;
use sea_orm::{FromQueryResult, TransactionTrait};
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use tokio::sync::{mpsc, watch};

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
    share_price: Option<i64>,
    schedule: Option<String>,
    timezone: Option<String>,
}

fn conv_dto(r: ConvRow, rules: &shares::PayRules) -> api::Conversation {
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
            .map(|_| rules.mode(r.share_pay_mode.as_deref(), r.share_price.unwrap_or(0))),
        kind: r.kind,
        task_id: r.task_id,
        share_id: r.share_id,
        schedule_text,
    }
}

const CONV_SELECT: &str = "SELECT c.id, c.assistant_id, c.title, c.updated_at, c.kind, c.task_id, c.share_id,
    (SELECT content FROM messages m WHERE m.conversation_id = c.id ORDER BY m.id DESC LIMIT 1) AS last_message,
    s.pay_mode AS share_pay_mode, s.price AS share_price, t.schedule, t.timezone
    FROM conversations c
    LEFT JOIN shares s ON s.id = c.share_id
    LEFT JOIN tasks t ON t.id = COALESCE(c.task_id, s.task_id)";

pub async fn list(state: &AppState, user: &CurrentUser) -> AppResult<Vec<api::Conversation>> {
    let rows: Vec<ConvRow> = all(
        &state.db.read,
        &format!(
            "{CONV_SELECT} WHERE c.user_id = ? ORDER BY c.updated_at DESC, c.id DESC LIMIT 200"
        ),
        vec![user.user.id.into()],
    )
    .await?;
    let dp = shares::PayRules::load(state).await?;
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
    let dp = shares::PayRules::load(state).await?;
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
    // “空”指什么都看不到：已经并进来的定时结果也算内容，要留在原来的话题里。
    let current = sql::scalar(
        &txn,
        "SELECT c.id AS v FROM assistants a JOIN conversations c ON c.id = a.current_conversation_id WHERE a.id = ?",
        vec![aid.into()],
    )
    .await?;
    let reusable = current > 0
        && title.is_none()
        && sql::scalar(
            &txn,
            &format!("SELECT EXISTS (SELECT 1 FROM messages m WHERE {TIMELINE}) AS v"),
            timeline_args(current),
        )
        .await?
            == 0;
    let id = if reusable {
        current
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
        // 退回最近的话题，之后的定时结果才有地方显示；一个都没有时，下次打开会新建。
        "UPDATE assistants SET current_conversation_id =
           (SELECT MAX(c.id) FROM conversations c WHERE c.assistant_id = assistants.id AND c.kind = 'chat')
         WHERE current_conversation_id = ?",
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
    cards: String,
    steps: String,
    stopped: bool,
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
        cards: serde_json::from_str(&r.cards).unwrap_or_default(),
        steps: serde_json::from_str(&r.steps).unwrap_or_default(),
        stopped: r.stopped,
    }
}

const MSG_COLS: &str = "id, role, content, status, model, key_source, input_tokens, output_tokens, charged, created_at, kind, run_id,
    cards, steps, stopped, (SELECT t.title FROM runs r JOIN tasks t ON t.id = r.task_id WHERE r.id = run_id) AS task_title";

/// 一个话题里能看到的消息：话题自己的，加上同一助手的定时任务在这个话题期间发来的结果和提醒。
/// 任务仍有各自的会话保存完整记录，这里只是合并显示，不复制数据。参数顺序见 `timeline_args`。
pub(crate) const TIMELINE: &str = "(m.conversation_id = ? OR (m.kind IN ('result', 'notice') AND EXISTS (
    SELECT 1 FROM conversations topic JOIN conversations tc ON tc.assistant_id = topic.assistant_id
    JOIN assistants a ON a.id = topic.assistant_id
    WHERE topic.id = ? AND topic.kind = 'chat' AND tc.id = m.conversation_id AND tc.kind = 'task'
      AND (m.created_at >= topic.created_at OR NOT EXISTS (
        SELECT 1 FROM conversations p WHERE p.assistant_id = topic.assistant_id AND p.kind = 'chat' AND p.id < topic.id))
      AND (topic.id = a.current_conversation_id OR m.created_at < COALESCE(
        (SELECT MIN(n.created_at) FROM conversations n WHERE n.assistant_id = topic.assistant_id AND n.kind = 'chat' AND n.id > topic.id),
        topic.updated_at)))))";

pub(crate) fn timeline_args(conv: i64) -> Vec<sea_orm::Value> {
    vec![conv.into(), conv.into()]
}

pub async fn message(state: &AppState, id: i64) -> AppResult<api::Message> {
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
    timezone: Option<&str>,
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
    let memory = crate::memory::any(state, c.assistant_id).await?;
    let mut system = assistants::persona(state, c.assistant_id, true).await?;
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

    let timezone = match timezone.filter(|z| mobot_core::schedule::tz(z).is_ok()) {
        Some(z) => z.to_owned(),
        None => settings::get_string(state, "runtime.default_timezone").await?,
    };
    let max_fetches = settings::get_i64(state, "egress.max_fetches").await?.max(0) as u32;
    let fetcher = if max_fetches > 0 {
        let mut f = Fetcher::new(state, user.user.id, None, max_fetches, true);
        f.deduct = route.deduct;
        f.payers = vec![user.user.id];
        f.load_names().await;
        Some(f)
    } else {
        None
    };
    system.push_str(&chat_tools::guide(
        fetcher.is_some(),
        &chat_tools::local_now(&timezone),
        &timezone,
    ));

    // 上一条还在生成就先停下它，这样下面读到的历史包含它已说出的部分。
    let guard = state.replies.begin(conv).await;

    // 历史：只带已完成的消息，保持 user/assistant 交替从 user 开始。
    #[derive(FromQueryResult)]
    struct H {
        role: String,
        content: String,
        cards: String,
    }
    let hist: Vec<H> = all(
        &state.db.read,
        &format!("SELECT role, content, cards FROM (SELECT m.id, m.role, m.content, m.cards FROM messages m WHERE {TIMELINE} AND m.status = 'done' AND m.kind != 'notice' AND (m.content != '' OR m.cards != '[]') ORDER BY m.id DESC LIMIT ?) ORDER BY id"),
        {
            let mut v = timeline_args(conv);
            v.push(history_n.into());
            v
        },
    )
    .await?;
    let mut turns: Vec<Turn> = Vec::new();
    for mut h in hist {
        h.content.push_str(&chat_tools::cards_note(&h.cards));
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
        tools: ChatTools {
            state: state.clone(),
            user: user.clone(),
            assistant_id: c.assistant_id,
            conversation_id: conv,
            reply_id: asst_id,
            timezone,
            fetcher,
            cards: Mutex::default(),
            steps: Mutex::default(),
            tx: tx.clone(),
        },
        max_steps: max_fetches + 4,
        memory,
        guard,
    };
    tokio::spawn(job.run(tx));
    Ok(rx)
}

/// 登记正在生成的回答，每个会话同时最多一条。
#[derive(Clone, Default)]
pub struct Replies(Arc<Mutex<HashMap<i64, Active>>>);

struct Active {
    stop: watch::Sender<bool>,
    /// 回答收尾后随 `ReplyGuard` 一起关闭。
    done: watch::Receiver<()>,
}

struct ReplyGuard {
    replies: Replies,
    conv: i64,
    stop: watch::Receiver<bool>,
    _done: watch::Sender<()>,
}

impl Drop for ReplyGuard {
    fn drop(&mut self) {
        self.replies.lock().remove(&self.conv);
    }
}

impl Replies {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<i64, Active>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 停下该会话正在生成的回答，并等它把已有内容和用量记完。
    pub async fn stop(&self, conv: i64) {
        let done = self.lock().get(&conv).map(|a| {
            let _ = a.stop.send(true);
            a.done.clone()
        });
        if let Some(mut done) = done {
            // 发送端关闭即收尾完成。
            while done.changed().await.is_ok() {}
        }
    }

    /// 开始新回答；上一条还没说完就先停下它（用户中途补充了要求）。
    async fn begin(&self, conv: i64) -> ReplyGuard {
        loop {
            self.stop(conv).await;
            if let Entry::Vacant(e) = self.lock().entry(conv) {
                let (stop, stop_rx) = watch::channel(false);
                let (done_tx, done) = watch::channel(());
                e.insert(Active { stop, done });
                return ReplyGuard {
                    replies: self.clone(),
                    conv,
                    stop: stop_rx,
                    _done: done_tx,
                };
            }
        }
    }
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
    tools: ChatTools,
    max_steps: u32,
    /// 系统提示里带了助手的记忆。
    memory: bool,
    guard: ReplyGuard,
}

impl Job {
    async fn run(self, tx: mpsc::Sender<api::ChatEvent>) {
        let mut progress = llm::Progress::default();
        let mut stop = self.guard.stop.clone();
        let result = tokio::select! {
            r = llm::converse(
                &self.state.http,
                &self.route.target,
                &self.system,
                &self.turns,
                self.max_tokens,
                self.timeout,
                &self.tools,
                self.max_steps,
                &mut progress,
                |d| {
                    // 浏览器断开时发送失败，忽略即可，生成继续。
                    let _ = tx.try_send(api::ChatEvent::Delta { text: d.to_owned() });
                },
            ) => r.map(|()| false),
            _ = stop.wait_for(|s| *s) => Ok(true),
        };
        let ev = match self.finish(result, progress).await {
            Ok(ev) => ev,
            Err(e) => {
                tracing::error!(error = ?e, message_id = self.asst_id, "记录回答失败");
                api::ChatEvent::Error {
                    code: e.code().into(),
                    message: e.message(),
                }
            }
        };
        // 先放开会话再发最后一个事件：浏览器可能已经不在读了。
        drop(self);
        let _ = tx.send(ev).await;
    }

    /// `result` 为 `Ok(true)` 表示被用户停下：已生成的内容保留，用量照记。
    async fn finish(
        &self,
        result: Result<bool, llm::LlmError>,
        progress: llm::Progress,
    ) -> AppResult<api::ChatEvent> {
        let st = &self.state;
        let take = |r: Result<String, serde_json::Error>| r.unwrap_or_else(|_| "[]".into());
        let steps = take(serde_json::to_string(&*lock(&self.tools.steps)));
        match result {
            Ok(stopped) => {
                let (mut text, u, estimated) = progress.finish();
                let cards = lock(&self.tools.cards).clone();
                if text.trim().is_empty() && cards.is_empty() && !stopped {
                    text = "模型没有返回内容，请换个说法再试。".into();
                }
                // 同一话题里前面的回答会带进上下文，用过的私人内容也算进来。
                let earlier_sql = format!(
                    "SELECT EXISTS (SELECT 1 FROM messages m WHERE ({TIMELINE}) AND m.id < ? AND m.private_use LIKE ?) AS v"
                );
                // 升级前的内容没有记录，跟着它说的话也按没有记录算。
                let unknown = sql::scalar(
                    &st.db.read,
                    &format!(
                        "SELECT EXISTS (SELECT 1 FROM messages m WHERE ({TIMELINE}) AND m.id < ? AND m.private_use IS NULL
                           AND m.role = 'assistant' AND m.kind IN ('chat', 'result') AND m.status = 'done') AS v"
                    ),
                    [
                        timeline_args(self.tools.conversation_id),
                        vec![self.asst_id.into()],
                    ]
                    .concat(),
                )
                .await?
                    > 0;
                let earlier = |kind: &'static str| {
                    sql::scalar(
                        &st.db.read,
                        &earlier_sql,
                        [
                            timeline_args(self.tools.conversation_id),
                            vec![self.asst_id.into(), sql::like(kind).into()],
                        ]
                        .concat(),
                    )
                };
                let used =
                    self.tools.fetcher.as_ref().is_some_and(|f| {
                        f.used_credential.load(std::sync::atomic::Ordering::SeqCst)
                    });
                let private = crate::posts::private_use(
                    self.memory || earlier("memory").await? > 0,
                    used || earlier("credential").await? > 0,
                );
                let private = (!unknown || !private.is_empty()).then_some(private);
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
                    "UPDATE messages SET content = ?, status = 'done', input_tokens = ?, output_tokens = ?, charged = ?,
                                         cards = ?, steps = ?, stopped = ?, private_use = ? WHERE id = ?",
                    vec![
                        text.into(),
                        u.input.into(),
                        u.output.into(),
                        charged.into(),
                        take(serde_json::to_string(&cards)).into(),
                        steps.into(),
                        stopped.into(),
                        private.into(),
                        self.asst_id.into(),
                    ],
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
                // 失败不扣额度。
                exec(
                    &st.db.write,
                    "UPDATE messages SET content = ?, status = 'error', charged = 0, steps = ? WHERE id = ?",
                    vec![e.to_string().into(), steps.into(), self.asst_id.into()],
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

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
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
