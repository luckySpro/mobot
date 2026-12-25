//! 定时任务：增删改查、执行一次（含共享分发与三种出钱方式）、失败重试、调度器。
//!
//! 去重：调度器用 `UPDATE … WHERE next_run_at = 旧值` 认领到期任务，同一个到期时间只会被认领一次；
//! 手动运行时如果已有运行中的记录则拒绝。

use crate::assistants;
use crate::auth::CurrentUser;
use crate::egress::Fetcher;
use crate::error::{AppError, AppResult, field};
use crate::llm;
use crate::providers::{self, Route};
use crate::sql::{self, all, exec, one, scalar};
use crate::{AppState, notify, quota, settings};
use jiff::Timestamp;
use mobot_api_types as api;
use mobot_core::quota as rules;
use mobot_core::schedule::{self, Schedule};
use sea_orm::{FromQueryResult, TransactionTrait};
use std::time::Duration;

/// jiff 时间 → 与 `sql::ts` 相同的定宽 UTC 文本。
pub fn jts(t: Timestamp) -> String {
    t.strftime("%Y-%m-%dT%H:%M:%SZ").to_string()
}

pub fn parse_ts(s: &str) -> Option<Timestamp> {
    s.parse().ok()
}

fn spec_to_schedule(s: &api::ScheduleSpec) -> Schedule {
    match s.clone() {
        api::ScheduleSpec::Daily { time } => Schedule::Daily { time },
        api::ScheduleSpec::Weekdays { time } => Schedule::Weekdays { time },
        api::ScheduleSpec::Weekly { time, days } => Schedule::Weekly { time, days },
        api::ScheduleSpec::Interval { minutes } => Schedule::Interval { minutes },
        api::ScheduleSpec::Once { at } => Schedule::Once { at },
    }
}

fn schedule_to_spec(s: Schedule) -> api::ScheduleSpec {
    match s {
        Schedule::Daily { time } => api::ScheduleSpec::Daily { time },
        Schedule::Weekdays { time } => api::ScheduleSpec::Weekdays { time },
        Schedule::Weekly { time, days } => api::ScheduleSpec::Weekly { time, days },
        Schedule::Interval { minutes } => api::ScheduleSpec::Interval { minutes },
        Schedule::Once { at } => api::ScheduleSpec::Once { at },
    }
}

pub fn describe(schedule_json: &str) -> String {
    serde_json::from_str::<Schedule>(schedule_json)
        .map(|s| s.describe())
        .unwrap_or_default()
}

#[derive(FromQueryResult)]
struct TaskRow {
    id: i64,
    user_id: i64,
    conversation_id: i64,
    assistant_id: Option<i64>,
    kind: String,
    title: String,
    prompt: String,
    skill_id: Option<i64>,
    skill_name: Option<String>,
    skill_body: Option<String>,
    schedule: String,
    timezone: String,
    enabled: bool,
    use_web: bool,
    notify_url: String,
    next_run_at: Option<String>,
    last_run_at: Option<String>,
    last_status: Option<String>,
    share_id: Option<i64>,
    confirm_web: String,
    review_mode: String,
    review_left: i64,
}

const TASK_SELECT: &str = "SELECT t.id, t.user_id, t.conversation_id, c.assistant_id, t.kind, t.title, t.prompt, t.skill_id,
    k.name AS skill_name, k.body AS skill_body, t.schedule, t.timezone, t.enabled, t.use_web, t.notify_url,
    t.next_run_at, t.last_run_at, t.last_status, s.id AS share_id,
    t.confirm_web, t.review_mode, t.review_left
    FROM tasks t JOIN conversations c ON c.id = t.conversation_id LEFT JOIN skills k ON k.id = t.skill_id LEFT JOIN shares s ON s.task_id = t.id";

fn mask_url(state: &AppState, stored: &str) -> Option<String> {
    if stored.is_empty() {
        return None;
    }
    let url = state.crypto.decrypt(stored).ok()?;
    let host = url
        .trim_start_matches("https://")
        .split('/')
        .next()
        .unwrap_or("")
        .to_owned();
    Some(format!("{host}/…"))
}

fn dto(state: &AppState, r: TaskRow) -> api::Task {
    let sched: Schedule = serde_json::from_str(&r.schedule).unwrap_or(Schedule::Daily {
        time: "09:00".into(),
    });
    api::Task {
        id: r.id,
        assistant_id: r.assistant_id,
        conversation_id: r.conversation_id,
        kind: r.kind,
        title: r.title,
        prompt: r.prompt,
        skill_id: r.skill_id,
        skill_name: r.skill_name,
        schedule_text: sched.describe(),
        schedule: schedule_to_spec(sched),
        timezone: r.timezone,
        enabled: r.enabled,
        use_web: r.use_web,
        notify_hint: mask_url(state, &r.notify_url),
        next_run_at: r.next_run_at,
        last_run_at: r.last_run_at,
        last_status: r.last_status,
        share_id: r.share_id,
        confirm_web: r.confirm_web,
        review_mode: r.review_mode,
        review_left: r.review_left,
    }
}

async fn row(state: &AppState, id: i64) -> AppResult<TaskRow> {
    let r: Option<TaskRow> = one(
        &state.db.write,
        &format!("{TASK_SELECT} WHERE t.id = ?"),
        vec![id.into()],
    )
    .await?;
    r.ok_or(AppError::NotFound)
}

async fn owned_row(state: &AppState, user: &CurrentUser, id: i64) -> AppResult<TaskRow> {
    let r = row(state, id).await?;
    if r.user_id != user.user.id {
        return Err(AppError::NotFound);
    }
    Ok(r)
}

pub async fn list(state: &AppState, user: &CurrentUser) -> AppResult<Vec<api::Task>> {
    let rows: Vec<TaskRow> = all(
        &state.db.read,
        &format!("{TASK_SELECT} WHERE t.user_id = ? ORDER BY t.id DESC"),
        vec![user.user.id.into()],
    )
    .await?;
    Ok(rows.into_iter().map(|r| dto(state, r)).collect())
}

pub async fn get(state: &AppState, user: &CurrentUser, id: i64) -> AppResult<api::Task> {
    Ok(dto(state, owned_row(state, user, id).await?))
}

struct Valid {
    title: String,
    prompt: String,
    skill_id: Option<i64>,
    schedule: Schedule,
    timezone: String,
    notify: Option<String>,
}

/// 只校验不保存，返回规范化后的规则和说明文字；对话里提议建任务时用。
pub async fn check(
    state: &AppState,
    user: &CurrentUser,
    i: &api::TaskInput,
) -> AppResult<(api::ScheduleSpec, String)> {
    let v = validate(state, user, i).await?;
    if next_run(&v.schedule, &v.timezone, true, Timestamp::now()).is_none() {
        return Err(field("schedule", "这个时间已经过去了"));
    }
    let text = describe(&serde_json::to_string(&v.schedule).unwrap_or_default());
    Ok((schedule_to_spec(v.schedule), text))
}

fn check_modes(i: &api::TaskInput) -> AppResult<()> {
    if let Some(c) = &i.confirm_web
        && !["none", "credentials", "all"].contains(&c.as_str())
    {
        return Err(field(
            "confirm_web",
            "联网确认只能是 none、credentials 或 all",
        ));
    }
    if let Some(r) = &i.review_mode
        && !["none", "first", "always"].contains(&r.as_str())
    {
        return Err(field("review_mode", "结果审核只能是 none、first 或 always"));
    }
    Ok(())
}

/// first 模式下要审核的次数。
async fn first_reviews(state: &AppState) -> AppResult<i64> {
    Ok(settings::get_i64(state, "runtime.first_reviews")
        .await?
        .max(1))
}

async fn validate(state: &AppState, user: &CurrentUser, i: &api::TaskInput) -> AppResult<Valid> {
    check_modes(i)?;
    let title = i.title.trim();
    if title.is_empty() || title.chars().count() > 40 {
        return Err(field("title", "名称需要 1–40 个字"));
    }
    let prompt = i.prompt.trim();
    if prompt.is_empty() {
        return Err(field("prompt", "请写清楚每次要做什么"));
    }
    if prompt.chars().count() > 8000 {
        return Err(field("prompt", "任务说明请控制在 8000 字以内"));
    }
    if let Some(sid) = i.skill_id {
        let n = scalar(
            &state.db.read,
            "SELECT COUNT(*) AS v FROM skills WHERE id = ? AND user_id = ?",
            vec![sid.into(), user.user.id.into()],
        )
        .await?;
        if n == 0 {
            return Err(field("skill_id", "技能不存在"));
        }
    }
    let min = settings::get_i64(state, "runtime.min_interval_minutes").await?;
    let sched = spec_to_schedule(&i.schedule)
        .validate(min as u32)
        .map_err(|e| field("schedule", e.to_string()))?;
    let tz = match i
        .timezone
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
    {
        Some(t) => t.to_owned(),
        None => settings::get_string(state, "runtime.default_timezone").await?,
    };
    schedule::tz(&tz).map_err(|e| field("timezone", e.to_string()))?;
    let notify = match i.notify_url.as_deref().map(str::trim) {
        None => None,
        Some("") => Some(String::new()),
        Some(u) => {
            llm::check_base_url(u, false).map_err(|e| field("notify_url", &e))?;
            Some(state.crypto.encrypt(u)?)
        }
    };
    Ok(Valid {
        title: title.to_owned(),
        prompt: prompt.to_owned(),
        skill_id: i.skill_id,
        schedule: sched,
        timezone: tz,
        notify,
    })
}

fn next_run(s: &Schedule, tz: &str, enabled: bool, after: Timestamp) -> Option<String> {
    if !enabled {
        return None;
    }
    let zone = schedule::tz(tz).ok()?;
    s.next_after(after, &zone).map(jts)
}

pub async fn create(
    state: &AppState,
    user: &CurrentUser,
    i: &api::TaskInput,
) -> AppResult<api::Task> {
    create_kind(state, user, i, "normal").await
}

/// 种类和任务在同一个事务里写入，不会留下没标种类的半成品。
pub async fn create_kind(
    state: &AppState,
    user: &CurrentUser,
    i: &api::TaskInput,
    kind: &str,
) -> AppResult<api::Task> {
    let v = validate(state, user, i).await?;
    let aid = assistants::resolve(state, user.user.id, i.assistant_id).await?;
    let now = sql::now();
    let next = next_run(&v.schedule, &v.timezone, i.enabled, Timestamp::now());
    let txn = state.db.write.begin().await?;
    let conv = exec(
        &txn,
        "INSERT INTO conversations (user_id, assistant_id, title, kind, created_at, updated_at) VALUES (?, ?, ?, 'task', ?, ?)",
        vec![user.user.id.into(), aid.into(), v.title.clone().into(), now.clone().into(), now.clone().into()],
    )
    .await?
    .last_insert_id() as i64;
    let id = exec(
        &txn,
        "INSERT INTO tasks (user_id, conversation_id, kind, title, prompt, skill_id, schedule, timezone, enabled, use_web,
                            notify_url, next_run_at, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        vec![
            user.user.id.into(),
            conv.into(),
            kind.into(),
            v.title.into(),
            v.prompt.into(),
            v.skill_id.into(),
            serde_json::to_string(&v.schedule).unwrap_or_default().into(),
            v.timezone.into(),
            i.enabled.into(),
            i.use_web.into(),
            v.notify.unwrap_or_default().into(),
            next.into(),
            now.clone().into(),
            now.into(),
        ],
    )
    .await?
    .last_insert_id() as i64;
    exec(
        &txn,
        "UPDATE conversations SET task_id = ? WHERE id = ?",
        vec![id.into(), conv.into()],
    )
    .await?;
    txn.commit().await?;
    let review = i.review_mode.clone().unwrap_or_else(|| "none".into());
    let left = if review == "first" {
        first_reviews(state).await?
    } else {
        0
    };
    exec(
        &state.db.write,
        "UPDATE tasks SET confirm_web = ?, review_mode = ?, review_left = ? WHERE id = ?",
        vec![
            i.confirm_web
                .clone()
                .unwrap_or_else(|| "none".into())
                .into(),
            review.into(),
            left.into(),
            id.into(),
        ],
    )
    .await?;
    get(state, user, id).await
}

pub async fn update(
    state: &AppState,
    user: &CurrentUser,
    id: i64,
    i: &api::TaskInput,
) -> AppResult<api::Task> {
    let cur = owned_row(state, user, id).await?;
    let v = validate(state, user, i).await?;
    let aid = match i.assistant_id {
        Some(a) => Some(assistants::resolve(state, user.user.id, Some(a)).await?),
        None => cur.assistant_id,
    };
    let next = next_run(&v.schedule, &v.timezone, i.enabled, Timestamp::now());
    let notify = v.notify.unwrap_or(cur.notify_url);
    let now = sql::now();
    exec(
        &state.db.write,
        "UPDATE tasks SET title = ?, prompt = ?, skill_id = ?, schedule = ?, timezone = ?, enabled = ?, use_web = ?,
                          notify_url = ?, next_run_at = ?, retry_at = NULL, retry_attempt = 0, updated_at = ?
         WHERE id = ?",
        vec![
            v.title.clone().into(),
            v.prompt.into(),
            v.skill_id.into(),
            serde_json::to_string(&v.schedule).unwrap_or_default().into(),
            v.timezone.into(),
            i.enabled.into(),
            i.use_web.into(),
            notify.into(),
            next.into(),
            now.into(),
            id.into(),
        ],
    )
    .await?;
    exec(
        &state.db.write,
        "UPDATE conversations SET title = ?, assistant_id = ? WHERE id = ?",
        vec![v.title.into(), aid.into(), cur.conversation_id.into()],
    )
    .await?;
    let confirm = i.confirm_web.clone().unwrap_or(cur.confirm_web);
    let review = i.review_mode.clone().unwrap_or(cur.review_mode.clone());
    // 改成“前几次审核”时重新计数。
    let left = match (review.as_str(), cur.review_mode == review) {
        ("first", false) => first_reviews(state).await?,
        ("first", true) => cur.review_left,
        _ => 0,
    };
    exec(
        &state.db.write,
        "UPDATE tasks SET confirm_web = ?, review_mode = ?, review_left = ? WHERE id = ?",
        vec![confirm.into(), review.into(), left.into(), id.into()],
    )
    .await?;
    get(state, user, id).await
}

/// 删除任务连同它的会话；如果分享过，先提醒订阅者。
pub async fn delete(state: &AppState, user: &CurrentUser, id: i64) -> AppResult<()> {
    let cur = owned_row(state, user, id).await?;
    if let Some(sid) = cur.share_id {
        crate::shares::notify_unpublished(state, sid).await?;
    }
    exec(
        &state.db.write,
        "DELETE FROM conversations WHERE id = ?",
        vec![cur.conversation_id.into()],
    )
    .await?;
    exec(
        &state.db.write,
        "DELETE FROM tasks WHERE id = ?",
        vec![id.into()],
    )
    .await?;
    Ok(())
}

async fn running(state: &AppState, task_id: i64) -> AppResult<bool> {
    Ok(scalar(
        &state.db.write,
        "SELECT COUNT(*) AS v FROM runs WHERE task_id = ? AND status = 'running'",
        vec![task_id.into()],
    )
    .await?
        > 0)
}

/// 有一次运行停在审批上（等确认或等审核）。这期间不再开新的运行，免得同意后两次结果一起送达。
async fn paused(state: &AppState, task_id: i64) -> AppResult<bool> {
    Ok(scalar(
        &state.db.write,
        "SELECT COUNT(*) AS v FROM runs WHERE task_id = ? AND status IN ('waiting', 'review')",
        vec![task_id.into()],
    )
    .await?
        > 0)
}

/// 立即运行（或换模型重跑）。在后台执行，马上返回。
pub async fn run_now(
    state: &AppState,
    user: &CurrentUser,
    id: i64,
    model_id: Option<i64>,
) -> AppResult<()> {
    owned_row(state, user, id).await?;
    if running(state, id).await? {
        return Err(AppError::Conflict("这个任务正在运行，请稍等".into()));
    }
    if paused(state, id).await? {
        return Err(AppError::Conflict(
            "这个任务有一次运行在等你确认，请先在“审批”里处理".into(),
        ));
    }
    if let Some(m) = model_id {
        // 提前确认模型可用，免得后台才失败。
        providers::platform_route(state, Some(m)).await?;
    }
    let st = state.clone();
    tokio::spawn(async move {
        if let Err(e) = execute(&st, id, "manual", 0, model_id).await {
            tracing::error!(error = ?e, task = id, "手动运行失败");
        }
    });
    Ok(())
}

#[derive(FromQueryResult)]
struct RunRow {
    id: i64,
    task_id: i64,
    task_title: String,
    assistant_id: Option<i64>,
    trigger: String,
    status: String,
    attempt: i64,
    model: Option<String>,
    pay_mode: Option<String>,
    input_tokens: Option<i64>,
    output_tokens: Option<i64>,
    cost: Option<i64>,
    recipients: i64,
    fetches: i64,
    content: String,
    error: Option<String>,
    started_at: String,
    finished_at: Option<String>,
    parent_id: Option<i64>,
    instruction: Option<String>,
    current: bool,
}

fn run_dto(r: RunRow) -> api::Run {
    api::Run {
        id: r.id,
        task_id: r.task_id,
        task_title: r.task_title,
        assistant_id: r.assistant_id,
        trigger: r.trigger,
        status: r.status,
        attempt: r.attempt,
        model: r.model,
        pay_mode: r.pay_mode,
        input_tokens: r.input_tokens,
        output_tokens: r.output_tokens,
        cost: r.cost,
        recipients: r.recipients,
        fetches: r.fetches,
        content: r.content,
        error: r.error,
        started_at: r.started_at,
        finished_at: r.finished_at,
        parent_id: r.parent_id,
        instruction: r.instruction,
        current: r.current,
    }
}

/// 结果库：我的任务的运行记录（含历史版本），可按任务过滤。
pub async fn runs(
    state: &AppState,
    user: &CurrentUser,
    task_id: Option<i64>,
    assistant_id: Option<i64>,
    limit: i64,
) -> AppResult<Vec<api::Run>> {
    let rows: Vec<RunRow> = all(
        &state.db.read,
        "SELECT r.id, r.task_id, t.title AS task_title, c.assistant_id, r.trigger, r.status, r.attempt, r.model, r.pay_mode,
                r.input_tokens, r.output_tokens, r.cost, r.recipients, r.fetches, r.content, r.error,
                r.started_at, r.finished_at, r.parent_id, r.instruction,
                COALESCE(r.id = COALESCE(t.current_run_id, (SELECT MAX(x.id) FROM runs x WHERE x.task_id = t.id AND x.status = 'done')), 0) AS current
         FROM runs r JOIN tasks t ON t.id = r.task_id JOIN conversations c ON c.id = t.conversation_id
         WHERE t.user_id = ? AND (? IS NULL OR r.task_id = ?) AND (? IS NULL OR c.assistant_id = ?)
         ORDER BY r.id DESC LIMIT ?",
        vec![user.user.id.into(), task_id.into(), task_id.into(), assistant_id.into(), assistant_id.into(), limit.clamp(1, 500).into()],
    )
    .await?;
    Ok(rows.into_iter().map(run_dto).collect())
}

// ---------- 执行 ----------

#[derive(FromQueryResult, Clone)]
struct ShareRow {
    id: i64,
    title: String,
    pay_mode: Option<String>,
    price: i64,
    enabled: bool,
}

#[derive(FromQueryResult, Clone)]
struct Sub {
    user_id: i64,
    conversation_id: i64,
    agreed_price: i64,
    agreed_schedule: String,
    asked: String,
}

/// 一位收件人：谁、发到哪个会话、扣多少。
struct Recipient {
    user_id: i64,
    conversation_id: i64,
    pays: bool,
    portion: i64,
    /// 付费订阅这次要付给分享者的 token。
    price: i64,
}

fn system_prompt(persona: &str, t: &TaskRow, use_web: bool) -> String {
    let now = schedule::tz(&t.timezone)
        .ok()
        .map(|z| {
            Timestamp::now()
                .to_zoned_datetime(z)
                .strftime("%Y-%m-%d %H:%M（%A）")
                .to_string()
        })
        .unwrap_or_default();
    let mut s = format!(
        "{persona}\n现在正在执行用户设定的定时任务“{}”。现在是 {now}，时区 {}。\n\
         直接给出这次的结果，适合在手机上阅读：先给结论，再分点列细节；不要寒暄，不要反问。",
        t.title, t.timezone
    );
    if use_web {
        s.push_str(
            "\n需要最新信息时，用 fetch_url 工具抓取网页；拿不到的信息直说拿不到，不要编造。",
        );
    } else {
        s.push_str("\n这次没有联网能力；涉及实时数据时说明信息可能不是最新的。");
    }
    if let (Some(name), Some(body)) = (&t.skill_name, &t.skill_body) {
        s.push_str(&format!("\n\n按下面的技能“{name}”的说明来做：\n{body}"));
    }
    s
}

/// 本月（UTC）平台承担的共享运行已花多少。
async fn platform_month_spend(state: &AppState) -> AppResult<i64> {
    let now = mobot_storage::now();
    let month_start = format!(
        "{:04}-{:02}-01T00:00:00Z",
        now.year(),
        u8::from(now.month())
    );
    Ok(scalar(
        &state.db.read,
        "SELECT COALESCE(SUM(cost), 0) AS v FROM runs WHERE pay_mode = 'platform' AND status = 'done' AND started_at >= ?",
        vec![month_start.into()],
    )
    .await?)
}

async fn can_spend(state: &AppState, user_id: i64) -> AppResult<bool> {
    Ok(quota::ensure_can_spend(state, user_id).await.is_ok())
}

/// 把一次运行要扣的额度分给付费的人：平均分，余数给前几位，总和正好等于 cost。
fn split_cost(cost: i64, n: usize) -> Vec<i64> {
    if n == 0 {
        return vec![];
    }
    let n_i = n as i64;
    let (base, rem) = (cost / n_i, cost % n_i);
    (0..n_i).map(|i| base + i64::from(i < rem)).collect()
}

/// 执行一次任务。返回 run id；失败时已经记好状态、安排好重试。
pub async fn execute(
    state: &AppState,
    task_id: i64,
    trigger: &str,
    attempt: i64,
    model_id: Option<i64>,
) -> AppResult<i64> {
    execute_with(state, task_id, trigger, attempt, model_id, None).await
}

/// 从审批处接着跑：工具确认后继续，或结果审核通过后送达。
pub enum Resume {
    Tool {
        run_id: i64,
        approved: bool,
        /// 停下前已经完成的联网次数
        fetches: i64,
        checkpoint: llm::Checkpoint,
    },
    Deliver {
        run_id: i64,
        review: crate::approvals::Review,
    },
}

impl Resume {
    fn run_id(&self) -> i64 {
        match self {
            Resume::Tool { run_id, .. } | Resume::Deliver { run_id, .. } => *run_id,
        }
    }
}

pub async fn execute_with(
    state: &AppState,
    task_id: i64,
    trigger: &str,
    attempt: i64,
    model_id: Option<i64>,
    resume: Option<Resume>,
) -> AppResult<i64> {
    let _permit = state.run_slots.acquire().await.ok();
    if resume.is_none() && paused(state, task_id).await? {
        let now = sql::now();
        return Ok(exec(
            &state.db.write,
            "INSERT INTO runs (task_id, trigger, status, attempt, error, started_at, finished_at) VALUES (?, ?, 'skipped', ?, ?, ?, ?)",
            vec![
                task_id.into(),
                trigger.into(),
                attempt.into(),
                "上一次运行还在等你确认，这次跳过".into(),
                now.clone().into(),
                now.into(),
            ],
        )
        .await?
        .last_insert_id() as i64);
    }
    let resume_id = resume.as_ref().map(Resume::run_id);
    let mut t = row(state, task_id).await?;
    let digest = t.kind == "digest";
    if digest {
        // 用户写的是对摘要的要求，材料在运行时现取。
        let m = crate::digest::material(state, t.user_id, &t.timezone).await?;
        t.prompt = format!("{m}\n【摘要要求】\n{}", t.prompt);
    }
    let started = sql::now();

    let share: Option<ShareRow> = one(
        &state.db.read,
        "SELECT id, title, pay_mode, price, enabled FROM shares WHERE task_id = ?",
        vec![task_id.into()],
    )
    .await?;
    let subs: Vec<Sub> = match &share {
        Some(s) if s.enabled => {
            all(
                &state.db.read,
                "SELECT s.user_id, s.conversation_id, s.agreed_price, s.agreed_schedule, s.asked FROM subscriptions s JOIN users u ON u.id = s.user_id
                 WHERE s.share_id = ? AND u.disabled = 0 ORDER BY s.id",
                vec![s.id.into()],
            )
            .await?
        }
        _ => vec![],
    };
    let shared = !subs.is_empty();

    let insert_run = |status: &'static str,
                      pay: Option<String>,
                      recipients: i64,
                      model: Option<String>,
                      err: Option<String>| {
        let started = started.clone();
        async move {
            let finished = (status != "running").then(sql::now);
            if let Some(id) = resume_id {
                // 接着跑的是原来那次运行：失败也记在它身上，不另开一条。
                exec(
                    &state.db.write,
                    "UPDATE runs SET status = ?, pay_mode = ?, recipients = ?, model = ?, error = ?, finished_at = ? WHERE id = ?",
                    vec![
                        status.into(),
                        pay.into(),
                        recipients.into(),
                        model.into(),
                        err.into(),
                        finished.into(),
                        id.into(),
                    ],
                )
                .await?;
                return Ok(id);
            }
            Ok::<i64, AppError>(
                exec(
                    &state.db.write,
                    "INSERT INTO runs (task_id, trigger, status, attempt, model, pay_mode, recipients, error, started_at, finished_at)
                     VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                    vec![
                        task_id.into(),
                        trigger.into(),
                        status.into(),
                        attempt.into(),
                        model.into(),
                        pay.into(),
                        recipients.into(),
                        err.into(),
                        started.into(),
                        finished.into(),
                    ],
                )
                .await?
                .last_insert_id() as i64,
            )
        }
    };

    // 选路。
    let route: Route = match if shared || model_id.is_some() {
        providers::platform_route(state, model_id).await
    } else {
        providers::route_for(state, t.user_id).await
    } {
        Ok(r) => r,
        Err(e) => {
            let run = insert_run("error", None, 1, None, Some(e.message())).await?;
            fail(state, &t, run, attempt, &e.message(), true).await?;
            return Ok(run);
        }
    };

    // 出钱方式与收件人。
    let mut pay_mode: Option<String> = None;
    let mut recipients: Vec<Recipient> = vec![Recipient {
        user_id: t.user_id,
        conversation_id: t.conversation_id,
        pays: route.deduct,
        portion: 0,
        price: 0,
    }];
    let mut skipped_subs: Vec<Sub> = vec![];
    // 价格或频率变了、还没重新确认的付费订阅者。
    let mut waiting_subs: Vec<Sub> = vec![];
    if shared {
        let (admin, price) = share
            .as_ref()
            .map(|s| (s.pay_mode.as_deref(), s.price))
            .unwrap_or_default();
        let mut mode = crate::shares::PayRules::load(state)
            .await?
            .mode(admin, price);
        if mode == "platform" {
            let cap = settings::get_i64(state, "runtime.share_platform_cap").await?;
            if cap > 0 && platform_month_spend(state).await? >= cap {
                mode = "split".into();
                notify::admin(
                    state,
                    "平台承担的共享运行已达本月上限，之后的共享运行改为订阅者平摊。",
                )
                .await;
            }
        }
        for s in &subs {
            recipients.push(Recipient {
                user_id: s.user_id,
                conversation_id: s.conversation_id,
                pays: false,
                portion: 0,
                price: 0,
            });
        }
        match mode.as_str() {
            "platform" => {
                for r in &mut recipients {
                    r.pays = false;
                }
            }
            "owner" => {
                for r in &mut recipients {
                    r.pays = r.user_id == t.user_id;
                }
            }
            "paid" => {
                // 付费订阅：模型费用由分享者付，订阅者按同意过的价格付给分享者。
                // 分享者手动运行（包括它的重试）不收费，免得多点几次就多收几次。
                let free = trigger == "manual"
                    || (trigger == "retry" && retries_manual(state, task_id).await?);
                recipients.truncate(1);
                recipients[0].pays = can_spend(state, t.user_id).await?;
                for s in &subs {
                    if !crate::shares::terms_ok(
                        s.agreed_price,
                        &s.agreed_schedule,
                        price,
                        &t.schedule,
                    ) {
                        waiting_subs.push(s.clone());
                    } else if !free && quota::balance(&state.db.write, s.user_id).await? < price {
                        skipped_subs.push(s.clone());
                    } else {
                        recipients.push(Recipient {
                            user_id: s.user_id,
                            conversation_id: s.conversation_id,
                            pays: false,
                            portion: 0,
                            price: if free { 0 } else { price },
                        });
                    }
                }
            }
            _ => {
                // 订阅者平摊：额度不足的订阅者这次不推送，也不扣。
                let mut kept = vec![];
                for (i, mut r) in recipients.into_iter().enumerate() {
                    let ok = can_spend(state, r.user_id).await?;
                    if i == 0 {
                        r.pays = ok;
                        kept.push(r);
                    } else if ok {
                        r.pays = true;
                        kept.push(r);
                    } else {
                        skipped_subs.push(subs[i - 1].clone());
                    }
                }
                recipients = kept;
                mode = "split".into();
            }
        }
        if !recipients.iter().any(|r| r.pays) && mode != "platform" {
            let msg = "参与付费的人额度都已用完，这次没有运行".to_string();
            let run = insert_run(
                "error",
                Some(mode),
                recipients.len() as i64,
                Some(route.label.clone()),
                Some(msg.clone()),
            )
            .await?;
            fail(state, &t, run, attempt, &msg, false).await?;
            return Ok(run);
        }
        pay_mode = Some(mode);
    } else if route.deduct && !can_spend(state, t.user_id).await? {
        let msg =
            "额度已用完，这次没有运行。可以在“用量与充值”里兑换额度，或填写自己的 Key".to_string();
        let run = insert_run(
            "error",
            None,
            1,
            Some(route.label.clone()),
            Some(msg.clone()),
        )
        .await?;
        fail(state, &t, run, attempt, &msg, false).await?;
        return Ok(run);
    }

    let run_id = insert_run(
        "running",
        pay_mode.clone(),
        recipients.len() as i64,
        Some(route.label.clone()),
        None,
    )
    .await?;

    let max_fetches = settings::get_i64(state, "egress.max_fetches").await?;
    let use_web = t.use_web && !digest && max_fetches > 0;
    let mut fetcher = Fetcher::new(
        state,
        t.user_id,
        Some(run_id),
        max_fetches.max(0) as u32,
        // 和记忆一样，只要分享着就不用，这样分享后的结果都能给别人看。
        share.is_none(),
    );
    fetcher.deduct = route.deduct && pay_mode.as_deref() != Some("platform");
    fetcher.payers = recipients
        .iter()
        .filter(|r| r.pays)
        .map(|r| r.user_id)
        .collect();
    fetcher.load_names().await;
    fetcher.confirm = t.confirm_web.clone();
    if let Some(Resume::Tool {
        approved, fetches, ..
    }) = &resume
    {
        // 用户同意过，这次运行剩下的联网不再问；已用掉的联网次数接着算。
        fetcher
            .approved
            .store(*approved, std::sync::atomic::Ordering::SeqCst);
        fetcher.used.store(
            (*fetches).clamp(0, u32::MAX as i64) as u32,
            std::sync::atomic::Ordering::SeqCst,
        );
    }
    // B 类技能：管理员开了沙箱、技能带 zip 包时，提供 run_script。
    let sandbox = match (t.skill_id, crate::sandbox::cfg(state).await) {
        (Some(sid), Some(cfg)) => {
            #[derive(FromQueryResult)]
            struct B {
                class: String,
                bundle: Option<Vec<u8>>,
            }
            let b: Option<B> = one(
                &state.db.read,
                "SELECT class, bundle FROM skills WHERE id = ?",
                vec![sid.into()],
            )
            .await?;
            match b {
                Some(B {
                    class,
                    bundle: Some(bytes),
                }) if class == "B" => crate::sandbox::Sandbox::prepare(cfg, &bytes)
                    .map_err(|e| tracing::warn!(error = %e, "技能包解压失败"))
                    .ok(),
                _ => None,
            }
        }
        _ => None,
    };
    let memory = share.is_none() && crate::memory::any(state, t.assistant_id).await?;
    let persona = assistants::persona(state, t.assistant_id, share.is_none()).await?;
    let mut system = system_prompt(&persona, &t, use_web);
    if sandbox.is_some() {
        system.push_str("\n技能自带的脚本可以用 run_script 工具在沙箱里运行（没有网络）。");
    }
    let mut parts: Vec<&dyn llm::Tools> = vec![];
    if use_web {
        parts.push(&fetcher);
    }
    if let Some(sb) = &sandbox {
        parts.push(sb);
    }
    let toolset = crate::sandbox::ToolSet { parts };
    let max_tokens = settings::get_i64(state, "models.max_output_tokens").await?;
    let run_timeout = settings::get_i64(state, "runtime.run_timeout_secs").await?;
    let max_steps = max_fetches.max(0) as u32 + sandbox.as_ref().map(|_| 5).unwrap_or(0) + 2;
    let timeout = Duration::from_secs(run_timeout.max(30) as u64);
    let gated = use_web && t.confirm_web != "none";
    let mut reviewed: Option<crate::approvals::Review> = None;
    let outcome = match resume {
        Some(Resume::Deliver { review, .. }) => {
            let c = llm::Completion {
                text: review.text.clone(),
                usage: Some(review.usage),
                tool_calls: 0,
            };
            reviewed = Some(review);
            Ok(llm::Outcome::Done(c))
        }
        Some(Resume::Tool {
            approved,
            checkpoint,
            ..
        }) => {
            llm::resume(
                &state.http,
                &route.target,
                &system,
                checkpoint,
                approved,
                max_tokens,
                timeout,
                &toolset,
                max_steps,
            )
            .await
        }
        None if gated => {
            llm::complete_gated(
                &state.http,
                &route.target,
                &system,
                &t.prompt,
                max_tokens,
                timeout,
                &toolset,
                max_steps,
            )
            .await
        }
        None => llm::complete(
            &state.http,
            &route.target,
            &system,
            &t.prompt,
            max_tokens,
            timeout,
            if toolset.parts.is_empty() {
                None
            } else {
                Some(&toolset as &dyn llm::Tools)
            },
            max_steps,
        )
        .await
        .map(llm::Outcome::Done),
    };
    let fetches = match &reviewed {
        Some(r) => r.fetches,
        None => fetcher
            .used
            .load(std::sync::atomic::Ordering::SeqCst)
            .min(fetcher.max) as i64,
    };
    let spent = crate::approvals::Spent {
        deduct: route.deduct && pay_mode.as_deref() != Some("platform"),
        multiplier_milli: route.multiplier_milli,
        model: route.target.model.clone(),
        key_source: quota::key_source_str(route.key_source).to_string(),
    };

    let c = match outcome {
        Ok(llm::Outcome::Suspended(cp)) => {
            crate::approvals::pause_for_tool(
                state,
                &t.title,
                t.user_id,
                task_id,
                t.conversation_id,
                run_id,
                fetches,
                *cp,
                spent,
            )
            .await?;
            return Ok(run_id);
        }
        Ok(llm::Outcome::Done(c)) if !c.text.trim().is_empty() => c,
        Ok(_) => {
            finish_error(state, run_id, fetches, "模型没有返回内容").await?;
            fail(state, &t, run_id, attempt, "模型没有返回内容", true).await?;
            return Ok(run_id);
        }
        Err(e) => {
            finish_error(state, run_id, fetches, &e.to_string()).await?;
            fail(state, &t, run_id, attempt, &e.to_string(), true).await?;
            return Ok(run_id);
        }
    };

    let (u, estimated) = match (&reviewed, c.usage) {
        (Some(r), _) => (r.usage, r.estimated),
        (None, Some(u)) => (u, false),
        (None, None) => (
            llm::Usage {
                input: rules::estimate_tokens(&system) + rules::estimate_tokens(&t.prompt),
                output: rules::estimate_tokens(&c.text),
                cached: 0,
            },
            true,
        ),
    };
    let cost = if route.deduct {
        rules::charge(u.input, u.output, route.multiplier_milli)
    } else {
        0
    };
    let used_credential = match &reviewed {
        Some(r) => r.used_credential,
        None => fetcher
            .used_credential
            .load(std::sync::atomic::Ordering::SeqCst),
    };
    // 结果审核：送达前先给任务主人看。
    let need_review = reviewed.is_none()
        && match t.review_mode.as_str() {
            "always" => true,
            "first" => t.review_left > 0,
            _ => false,
        };
    if need_review {
        crate::approvals::hold_for_review(
            state,
            &t.title,
            t.user_id,
            task_id,
            t.conversation_id,
            run_id,
            crate::approvals::Review {
                text: c.text.clone(),
                usage: u,
                estimated,
                fetches,
                used_credential,
                cost,
            },
            spent,
        )
        .await?;
        return Ok(run_id);
    }
    let payers = recipients.iter().filter(|r| r.pays).count();
    let mut portions = split_cost(cost, payers).into_iter();
    for r in recipients.iter_mut().filter(|r| r.pays) {
        r.portion = portions.next().unwrap_or(0);
    }

    let before: Vec<(i64, i64)> = {
        let mut v = vec![];
        for r in recipients.iter().filter(|r| r.portion + r.price > 0) {
            v.push((r.user_id, quota::balance(&state.db.write, r.user_id).await?));
        }
        v
    };

    let now = sql::now();
    let key_source = quota::key_source_str(route.key_source);
    let note = match pay_mode.as_deref() {
        Some("split") => Some(format!("共享运行，{payers} 人平摊")),
        Some("owner") => Some("共享运行，分享者承担".to_string()),
        Some("platform") => Some("共享运行，平台承担".to_string()),
        Some("paid") => Some("共享运行，付费订阅".to_string()),
        _ => None,
    };
    let n_div = (payers.max(1)) as i64;
    let share_id = share.as_ref().map(|s| s.id);
    let share_title = share
        .as_ref()
        .map_or(t.title.as_str(), |s| s.title.as_str());
    let fee_percent = settings::get_i64(state, "runtime.share_fee_percent").await?;
    // 摘要汇总了各个助手的内容，按用过私人内容算。
    let private = crate::posts::private_use(memory || digest, used_credential);
    let mut income = (0, 0);
    let mut delivered = 0_i64;
    let mut pushed: Vec<(i64, i64)> = vec![];
    let txn = state.db.write.begin().await?;
    for r in &recipients {
        // 运行期间余额可能已经花掉，扣款前再看一次。
        if r.price > 0 && quota::balance(&txn, r.user_id).await? < r.price {
            skipped_subs.extend(subs.iter().find(|s| s.user_id == r.user_id).cloned());
            continue;
        }
        delivered += 1;
        pushed.push((r.user_id, r.conversation_id));
        let msg_id = exec(
            &txn,
            "INSERT INTO messages (conversation_id, role, content, status, model, key_source, input_tokens, output_tokens,
                                   charged, kind, run_id, private_use, created_at)
             VALUES (?, 'assistant', ?, 'done', ?, ?, ?, ?, ?, 'result', ?, ?, ?)",
            vec![
                r.conversation_id.into(),
                c.text.clone().into(),
                route.label.clone().into(),
                key_source.into(),
                u.input.into(),
                u.output.into(),
                (r.portion + r.price).into(),
                run_id.into(),
                private.into(),
                now.clone().into(),
            ],
        )
        .await?
        .last_insert_id() as i64;
        exec(
            &txn,
            "UPDATE conversations SET updated_at = ? WHERE id = ?",
            vec![now.clone().into(), r.conversation_id.into()],
        )
        .await?;
        if r.price > 0 {
            income.0 += r.price;
            income.1 += 1;
            share_entry(
                &txn,
                r.user_id,
                "purchase",
                -r.price,
                &format!("订阅“{share_title}”"),
                run_id,
                share_id,
            )
            .await?;
        }
        // 账本：付费的人各记一条；平台承担 / 自有 Key 只给任务主人记一条 0 扣减，方便核对 token。
        let record = r.pays
            || (r.user_id == t.user_id
                && (pay_mode.as_deref() == Some("platform") || !route.deduct));
        if record {
            let (inp, out) = if r.pays {
                (u.input / n_div, u.output / n_div)
            } else {
                (u.input, u.output)
            };
            exec(
                &txn,
                "INSERT INTO ledger (user_id, kind, delta, key_source, model, input_tokens, output_tokens, cached_tokens,
                                     multiplier_milli, estimated, message_id, note, run_id, share_id, created_at)
                 VALUES (?, 'usage', ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                vec![
                    r.user_id.into(),
                    (-r.portion).into(),
                    key_source.into(),
                    route.target.model.clone().into(),
                    inp.into(),
                    out.into(),
                    u.cached.into(),
                    route.multiplier_milli.into(),
                    estimated.into(),
                    msg_id.into(),
                    note.clone().into(),
                    run_id.into(),
                    share.as_ref().filter(|_| shared).map(|s| s.id).into(),
                    now.clone().into(),
                ],
            )
            .await?;
        }
    }
    if income.0 > 0 {
        let fee = income.0 * fee_percent / 100;
        let note = format!("“{share_title}”{} 人付费订阅", income.1);
        share_entry(
            &txn,
            t.user_id,
            "earn",
            income.0 - fee,
            &note,
            run_id,
            share_id,
        )
        .await?;
    }
    exec(
        &txn,
        "UPDATE runs SET status = 'done', input_tokens = ?, output_tokens = ?, cost = ?, fetches = ?, content = ?,
                         finished_at = ?, recipients = ?, private_use = ? WHERE id = ?",
        vec![u.input.into(), u.output.into(), cost.into(), fetches.into(), c.text.clone().into(), now.clone().into(), delivered.into(), private.into(), run_id.into()],
    )
    .await?;
    exec(
        &txn,
        "UPDATE tasks SET last_run_at = ?, last_status = 'done', retry_at = NULL, retry_attempt = 0, current_run_id = NULL WHERE id = ?",
        vec![now.into(), task_id.into()],
    )
    .await?;
    if reviewed.is_some() {
        // 审核通过并真正送达后，“前几次先审核”才少一次。
        exec(
            &txn,
            "UPDATE tasks SET review_left = MAX(review_left - 1, 0) WHERE id = ? AND review_mode = 'first'",
            vec![task_id.into()],
        )
        .await?;
    }
    txn.commit().await?;

    let price = share.as_ref().map_or(0, |s| s.price);
    for s in &waiting_subs {
        // 同样的条件只问一次。
        let terms = format!("{price}|{}", t.schedule);
        if s.asked == terms {
            continue;
        }
        exec(
            &state.db.write,
            "UPDATE subscriptions SET asked = ? WHERE conversation_id = ?",
            vec![terms.into(), s.conversation_id.into()],
        )
        .await?;
        let _ = notify::notice(
            state,
            s.conversation_id,
            &format!(
                "“{share_title}”现在是 {}，每次更新 {price} token。你确认之前不会收到更新，也不会扣费。请到“发现”里打开它确认。",
                describe(&t.schedule)
            ),
        )
        .await;
    }
    for s in &skipped_subs {
        let title = share_title;
        let _ = notify::notice(
            state,
            s.conversation_id,
            &format!("“{title}”这次更新了，但你的额度已用完，没有推送。兑换额度后下次会照常收到。"),
        )
        .await;
    }
    for (uid, b0) in before {
        low_balance_notice(state, uid, b0).await;
    }
    let preview: String = c.text.chars().take(120).collect();
    for (uid, conv) in pushed {
        crate::push::send(
            state,
            uid,
            &format!("“{share_title}”有新结果"),
            &preview,
            &format!("/chat/{conv}"),
        )
        .await;
    }
    if !t.notify_url.is_empty()
        && let Ok(url) = state.crypto.decrypt(&t.notify_url)
    {
        notify::webhook(state, &url, "", &format!("【{}】\n{}", t.title, c.text)).await;
    }
    Ok(run_id)
}

/// 付费订阅的一笔收支。
async fn share_entry<C: sea_orm::ConnectionTrait>(
    c: &C,
    user_id: i64,
    kind: &str,
    delta: i64,
    note: &str,
    run_id: i64,
    share_id: Option<i64>,
) -> AppResult<()> {
    exec(
        c,
        "INSERT INTO ledger (user_id, kind, delta, note, run_id, share_id, created_at) VALUES (?, ?, ?, ?, ?, ?, ?)",
        vec![
            user_id.into(),
            kind.into(),
            delta.into(),
            note.into(),
            run_id.into(),
            share_id.into(),
            sql::now().into(),
        ],
    )
    .await?;
    Ok(())
}

/// 这次重试的源头是不是手动运行。
async fn retries_manual(state: &AppState, task_id: i64) -> AppResult<bool> {
    Ok(crate::sql::scalar(
        &state.db.write,
        "SELECT COALESCE((SELECT trigger = 'manual' FROM runs WHERE task_id = ? AND trigger <> 'retry' AND parent_id IS NULL
                          ORDER BY id DESC LIMIT 1), 0) AS v",
        vec![task_id.into()],
    )
    .await?
        > 0)
}

/// 余额跨过提醒线或用完时，在用户会话里提醒一次。
async fn low_balance_notice(state: &AppState, user_id: i64, before: i64) {
    let Ok(after) = quota::balance(&state.db.write, user_id).await else {
        return;
    };
    let overdraft = settings::get_i64(state, "quota.overdraft_tokens")
        .await
        .unwrap_or(0);
    let line = quota::warn_line(state, user_id).await.unwrap_or(0);
    let text = if rules::can_spend(before, overdraft) && !rules::can_spend(after, overdraft) {
        Some("你的额度已经用完，定时任务和对话会暂停。可以在“用量与充值”里兑换额度，或填写自己的 Key。".to_string())
    } else if before >= line && after < line {
        Some(format!(
            "额度剩余不多了（还剩 {after} token），定时任务会继续消耗额度，记得及时充值。"
        ))
    } else {
        None
    };
    if let Some(text) = text {
        let _ = notify::user_notice(state, user_id, &text).await;
    }
}

async fn finish_error(state: &AppState, run_id: i64, fetches: i64, err: &str) -> AppResult<()> {
    exec(
        &state.db.write,
        "UPDATE runs SET status = 'error', error = ?, fetches = ?, finished_at = ? WHERE id = ?",
        vec![err.into(), fetches.into(), sql::now().into(), run_id.into()],
    )
    .await?;
    Ok(())
}

const BACKOFF_MIN: [i64; 3] = [1, 5, 15];

/// 失败后安排重试；不能重试或用完次数时提醒用户。
async fn fail(
    state: &AppState,
    t: &TaskRow,
    _run_id: i64,
    attempt: i64,
    err: &str,
    retryable: bool,
) -> AppResult<()> {
    let max = settings::get_i64(state, "runtime.max_retries").await?;
    if retryable && attempt < max {
        let wait = BACKOFF_MIN[(attempt as usize).min(BACKOFF_MIN.len() - 1)];
        let at = Timestamp::now()
            .checked_add(jiff::SignedDuration::from_mins(wait))
            .map(jts)
            .unwrap_or_else(|_| sql::now());
        exec(
            &state.db.write,
            "UPDATE tasks SET retry_at = ?, retry_attempt = ?, last_status = 'retrying', last_run_at = ? WHERE id = ?",
            vec![at.into(), (attempt + 1).into(), sql::now().into(), t.id.into()],
        )
        .await?;
        return Ok(());
    }
    exec(
        &state.db.write,
        "UPDATE tasks SET retry_at = NULL, retry_attempt = 0, last_status = 'error', last_run_at = ? WHERE id = ?",
        vec![sql::now().into(), t.id.into()],
    )
    .await?;
    let text = format!("“{}”运行失败：{err}", t.title);
    notify::notice(state, t.conversation_id, &text).await?;
    if !t.notify_url.is_empty()
        && let Ok(url) = state.crypto.decrypt(&t.notify_url)
    {
        notify::webhook(state, &url, "", &text).await;
    }
    Ok(())
}

// ---------- 结果版本：局部修改与回滚 ----------

#[derive(FromQueryResult)]
struct OwnedRun {
    id: i64,
    task_id: i64,
    content: String,
    status: String,
    conversation_id: i64,
    title: String,
}

async fn owned_run(state: &AppState, user: &CurrentUser, run_id: i64) -> AppResult<OwnedRun> {
    let r: Option<OwnedRun> = one(
        &state.db.write,
        "SELECT r.id, r.task_id, r.content, r.status, t.conversation_id, t.title FROM runs r JOIN tasks t ON t.id = r.task_id
         WHERE r.id = ? AND t.user_id = ?",
        vec![run_id.into(), user.user.id.into()],
    )
    .await?;
    r.ok_or(AppError::NotFound)
}

/// 按要求修改某个版本，生成新版本（只改要求涉及的部分）。由任务主人付费，结果发到任务会话。
pub async fn revise(
    state: &AppState,
    user: &CurrentUser,
    run_id: i64,
    instruction: &str,
    model_id: Option<i64>,
) -> AppResult<api::Run> {
    let base = owned_run(state, user, run_id).await?;
    let instruction = instruction.trim();
    if instruction.is_empty() || instruction.chars().count() > 2000 {
        return Err(field("instruction", "请写清楚要怎么改（2000 字以内）"));
    }
    if base.status != "done" || base.content.trim().is_empty() {
        return Err(field("instruction", "这个版本没有内容可改"));
    }
    let route = match model_id {
        Some(m) => providers::platform_route(state, Some(m)).await?,
        None => providers::route_for(state, user.user.id).await?,
    };
    if route.deduct {
        quota::ensure_can_spend(state, user.user.id).await?;
    }
    let now = sql::now();
    let new_id = exec(
        &state.db.write,
        "INSERT INTO runs (task_id, trigger, status, attempt, model, recipients, parent_id, instruction, private_use, started_at)
         VALUES (?, 'manual', 'running', 0, ?, 1, ?, ?, (SELECT private_use FROM runs WHERE id = ?), ?)",
        vec![base.task_id.into(), route.label.clone().into(), base.id.into(), instruction.into(), base.id.into(), now.into()],
    )
    .await?
    .last_insert_id() as i64;
    let system = "你在修改一份已有的结果。只按用户的修改要求改动相关部分，其余内容和格式保持原样，输出修改后的完整版本，不要解释改了什么。";
    let prompt = format!(
        "【原结果】\n{}\n\n【修改要求】\n{instruction}",
        base.content
    );
    let max_tokens = settings::get_i64(state, "models.max_output_tokens").await?;
    let run_timeout = settings::get_i64(state, "runtime.run_timeout_secs").await?;
    let res = llm::complete(
        &state.http,
        &route.target,
        system,
        &prompt,
        max_tokens,
        Duration::from_secs(run_timeout.max(30) as u64),
        None,
        0,
    )
    .await;
    let c = match res {
        Ok(c) if !c.text.trim().is_empty() => c,
        Ok(_) => {
            finish_error(state, new_id, 0, "模型没有返回内容").await?;
            return Err(AppError::Unavailable("模型没有返回内容，请重试".into()));
        }
        Err(e) => {
            finish_error(state, new_id, 0, &e.to_string()).await?;
            return Err(AppError::Unavailable(format!("修改失败：{e}")));
        }
    };
    let (u, estimated) = match c.usage {
        Some(u) => (u, false),
        None => (
            llm::Usage {
                input: rules::estimate_tokens(system) + rules::estimate_tokens(&prompt),
                output: rules::estimate_tokens(&c.text),
                cached: 0,
            },
            true,
        ),
    };
    let cost = if route.deduct {
        rules::charge(u.input, u.output, route.multiplier_milli)
    } else {
        0
    };
    let before = quota::balance(&state.db.write, user.user.id).await?;
    let now = sql::now();
    let txn = state.db.write.begin().await?;
    let msg = exec(
        &txn,
        "INSERT INTO messages (conversation_id, role, content, status, model, key_source, input_tokens, output_tokens, charged, kind, run_id, private_use, created_at)
         VALUES (?, 'assistant', ?, 'done', ?, ?, ?, ?, ?, 'result', ?, (SELECT private_use FROM runs WHERE id = ?), ?)",
        vec![
            base.conversation_id.into(),
            c.text.clone().into(),
            route.label.clone().into(),
            quota::key_source_str(route.key_source).into(),
            u.input.into(),
            u.output.into(),
            cost.into(),
            new_id.into(),
            new_id.into(),
            now.clone().into(),
        ],
    )
    .await?
    .last_insert_id() as i64;
    exec(
        &txn,
        "INSERT INTO ledger (user_id, kind, delta, key_source, model, input_tokens, output_tokens, cached_tokens, multiplier_milli,
                             estimated, message_id, note, run_id, created_at)
         VALUES (?, 'usage', ?, ?, ?, ?, ?, ?, ?, ?, ?, '修改结果', ?, ?)",
        vec![
            user.user.id.into(),
            (-cost).into(),
            quota::key_source_str(route.key_source).into(),
            route.target.model.clone().into(),
            u.input.into(),
            u.output.into(),
            u.cached.into(),
            route.multiplier_milli.into(),
            estimated.into(),
            msg.into(),
            new_id.into(),
            now.clone().into(),
        ],
    )
    .await?;
    exec(
        &txn,
        "UPDATE runs SET status = 'done', input_tokens = ?, output_tokens = ?, cost = ?, content = ?, finished_at = ? WHERE id = ?",
        vec![u.input.into(), u.output.into(), cost.into(), c.text.into(), now.clone().into(), new_id.into()],
    )
    .await?;
    exec(
        &txn,
        "UPDATE tasks SET current_run_id = ? WHERE id = ?",
        vec![new_id.into(), base.task_id.into()],
    )
    .await?;
    exec(
        &txn,
        "UPDATE conversations SET updated_at = ? WHERE id = ?",
        vec![now.into(), base.conversation_id.into()],
    )
    .await?;
    txn.commit().await?;
    if cost > 0 {
        low_balance_notice(state, user.user.id, before).await;
    }
    runs(state, user, Some(base.task_id), None, 500)
        .await?
        .into_iter()
        .find(|r| r.id == new_id)
        .ok_or(AppError::NotFound)
}

/// 回滚：把某个版本设为当前版本，并在任务会话里重新发一次。
pub async fn restore(state: &AppState, user: &CurrentUser, run_id: i64) -> AppResult<()> {
    let r = owned_run(state, user, run_id).await?;
    if r.status != "done" {
        return Err(AppError::Conflict("只能回滚到成功的版本".into()));
    }
    exec(
        &state.db.write,
        "UPDATE tasks SET current_run_id = ? WHERE id = ?",
        vec![r.id.into(), r.task_id.into()],
    )
    .await?;
    notify::notice(
        state,
        r.conversation_id,
        &format!("已回滚“{}”到版本 #{}", r.title, r.id),
    )
    .await?;
    exec(
        &state.db.write,
        "INSERT INTO messages (conversation_id, role, content, status, charged, kind, run_id, private_use, created_at)
         VALUES (?, 'assistant', ?, 'done', 0, 'result', ?, (SELECT private_use FROM runs WHERE id = ?), ?)",
        vec![r.conversation_id.into(), r.content.into(), r.id.into(), r.id.into(), sql::now().into()],
    )
    .await?;
    Ok(())
}

// ---------- 调度器 ----------

#[derive(FromQueryResult)]
struct Due {
    id: i64,
    next_run_at: String,
    schedule: String,
    timezone: String,
}

#[derive(FromQueryResult)]
struct RetryDue {
    id: i64,
    retry_at: String,
    retry_attempt: i64,
}

/// 处理一次到期检查，返回启动的执行任务（测试里可以等它们结束）。
pub async fn tick(state: &AppState, now: Timestamp) -> AppResult<Vec<tokio::task::JoinHandle<()>>> {
    state.last_tick.store(
        Timestamp::now().as_second(),
        std::sync::atomic::Ordering::SeqCst,
    );
    let now_s = jts(now);
    if let Err(e) = crate::approvals::expire(state).await {
        tracing::warn!(error = %e, "作废超时审批失败");
    }
    let catchup_h = settings::get_i64(state, "runtime.catchup_hours").await?;
    let mut handles = vec![];

    let due: Vec<Due> = all(
        &state.db.write,
        "SELECT id, next_run_at, schedule, timezone FROM tasks
         WHERE enabled = 1 AND next_run_at IS NOT NULL AND next_run_at <= ? ORDER BY next_run_at LIMIT 200",
        vec![now_s.clone().into()],
    )
    .await?;
    for d in due {
        let sched: Option<Schedule> = serde_json::from_str(&d.schedule).ok();
        let next = sched
            .as_ref()
            .and_then(|s| next_run(s, &d.timezone, true, now));
        // 认领：只有把 next_run_at 从这个旧值改走的那一个调用会执行。
        let claimed = exec(
            &state.db.write,
            "UPDATE tasks SET next_run_at = ? WHERE id = ? AND next_run_at = ?",
            vec![next.into(), d.id.into(), d.next_run_at.clone().into()],
        )
        .await?
        .rows_affected()
            == 1;
        if !claimed {
            continue;
        }
        let due_at = parse_ts(&d.next_run_at).unwrap_or(now);
        let late = now.duration_since(due_at).as_secs();
        if late > catchup_h * 3600 {
            exec(
                &state.db.write,
                "INSERT INTO runs (task_id, trigger, status, error, started_at, finished_at) VALUES (?, 'catchup', 'skipped', ?, ?, ?)",
                vec![
                    d.id.into(),
                    format!("错过了 {} 的运行，超过补跑时限 {catchup_h} 小时，已跳过", d.next_run_at).into(),
                    now_s.clone().into(),
                    now_s.clone().into(),
                ],
            )
            .await?;
            continue;
        }
        let trigger = if late > 120 { "catchup" } else { "schedule" };
        let st = state.clone();
        let id = d.id;
        handles.push(tokio::spawn(async move {
            if let Err(e) = execute(&st, id, trigger, 0, None).await {
                tracing::error!(error = ?e, task = id, "定时运行出错");
            }
        }));
    }

    let retries: Vec<RetryDue> = all(
        &state.db.write,
        "SELECT id, retry_at, retry_attempt FROM tasks WHERE retry_at IS NOT NULL AND retry_at <= ? LIMIT 200",
        vec![now_s.into()],
    )
    .await?;
    for r in retries {
        let claimed = exec(
            &state.db.write,
            "UPDATE tasks SET retry_at = NULL WHERE id = ? AND retry_at = ?",
            vec![r.id.into(), r.retry_at.into()],
        )
        .await?
        .rows_affected()
            == 1;
        if !claimed {
            continue;
        }
        let st = state.clone();
        handles.push(tokio::spawn(async move {
            if let Err(e) = execute(&st, r.id, "retry", r.retry_attempt, None).await {
                tracing::error!(error = ?e, task = r.id, "重试出错");
            }
        }));
    }
    Ok(handles)
}

/// 过了运行时间还没开始的任务数（超过 `minutes` 分钟）。
pub async fn overdue(state: &AppState, minutes: i64) -> AppResult<i64> {
    let line = Timestamp::now()
        .checked_sub(jiff::SignedDuration::from_mins(minutes))
        .map(jts)
        .unwrap_or_else(|_| sql::now());
    Ok(scalar(
        &state.db.read,
        "SELECT COUNT(*) AS v FROM tasks WHERE (enabled = 1 AND next_run_at IS NOT NULL AND next_run_at < ?) OR (retry_at IS NOT NULL AND retry_at < ?)",
        vec![line.clone().into(), line.into()],
    )
    .await?)
}

/// 调度器心跳距今秒数。
pub fn heartbeat_age(state: &AppState) -> Option<i64> {
    let t = state.last_tick.load(std::sync::atomic::Ordering::SeqCst);
    (t > 0).then(|| Timestamp::now().as_second() - t)
}

/// 看门狗：调度器停了或任务积压时，提醒管理员（30 分钟内不重复）。返回是否发出了告警。
pub async fn watchdog(state: &AppState) -> AppResult<Option<String>> {
    let minutes = settings::get_i64(state, "notify.overdue_minutes").await?;
    let n = overdue(state, minutes).await?;
    let age = heartbeat_age(state);
    let msg = if age.is_some_and(|a| a > 120) {
        Some(format!(
            "调度器已经 {} 秒没有心跳，定时任务可能没有运行。",
            age.unwrap_or(0)
        ))
    } else if n > 0 {
        Some(format!(
            "有 {n} 个定时任务超过 {minutes} 分钟还没开始运行，请检查服务负载和模型连接。"
        ))
    } else {
        None
    };
    let Some(m) = msg else {
        return Ok(None);
    };
    let now = Timestamp::now().as_second();
    let last = state.last_alert.load(std::sync::atomic::Ordering::SeqCst);
    if now - last < 1800 {
        return Ok(None);
    }
    state
        .last_alert
        .store(now, std::sync::atomic::Ordering::SeqCst);
    tracing::warn!(message = %m, "调度告警");
    notify::admin(state, &m).await;
    Ok(Some(m))
}

/// 后台每 15 秒检查一次；看门狗每分钟检查一次。
pub fn spawn_scheduler(state: AppState) {
    let st = state.clone();
    tokio::spawn(async move {
        let mut iv = tokio::time::interval(Duration::from_secs(60));
        iv.tick().await;
        loop {
            iv.tick().await;
            if let Err(e) = watchdog(&st).await {
                tracing::error!(error = ?e, "看门狗检查失败");
            }
        }
    });
    tokio::spawn(async move {
        let mut iv = tokio::time::interval(Duration::from_secs(15));
        iv.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            iv.tick().await;
            if let Err(e) = tick(&state, Timestamp::now()).await {
                tracing::error!(error = ?e, "调度检查失败");
            }
        }
    });
}

/// 重启时把卡在 running 的运行记录标记为中断。
pub async fn mark_interrupted(state: &AppState) -> AppResult<u64> {
    Ok(exec(
        &state.db.write,
        "UPDATE runs SET status = 'error', error = '服务重启，运行被中断', finished_at = ? WHERE status = 'running'",
        vec![sql::now().into()],
    )
    .await?
    .rows_affected())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn split_sums_exactly() {
        assert_eq!(split_cost(10, 3), vec![4, 3, 3]);
        assert_eq!(split_cost(9, 3), vec![3, 3, 3]);
        assert_eq!(split_cost(1, 3), vec![1, 0, 0]);
        assert!(split_cost(5, 0).is_empty());
        assert_eq!(split_cost(1001, 7).iter().sum::<i64>(), 1001);
    }

    #[test]
    fn ts_format_matches_sql() {
        let t: Timestamp = "2026-12-13T12:05:09.5Z".parse().unwrap();
        assert_eq!(jts(t), "2026-12-13T12:05:09Z");
    }
}
