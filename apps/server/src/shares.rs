//! 共享能力：把自己的定时任务公开到“发现”，别人订阅后同一次运行的结果分发给所有订阅者（D21）。

use crate::auth::CurrentUser;
use crate::error::{AppError, AppResult, field};
use crate::sql::{self, all, exec, one, scalar};
use crate::{AppState, chat, notify, posts, settings, tasks};
use mobot_api_types as api;
use mobot_core::user::Role;
use sea_orm::{FromQueryResult, TransactionTrait};

pub const PAY_MODES: [&str; 3] = ["split", "owner", "platform"];

pub async fn categories(state: &AppState) -> AppResult<Vec<String>> {
    Ok(settings::get_string(state, "runtime.share_categories")
        .await?
        .split([',', '，'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect())
}

/// 出钱方式的全局规则。付费订阅的开关关着时，定过价的分享按默认方式处理。
pub struct PayRules {
    pub default: String,
    pub paid_enabled: bool,
}

impl PayRules {
    pub async fn load(state: &AppState) -> AppResult<Self> {
        Ok(PayRules {
            default: settings::get_string(state, "runtime.share_pay_mode").await?,
            paid_enabled: settings::get_bool(state, "runtime.share_paid_enabled").await?,
        })
    }

    /// 实际生效的方式：管理员单独设置 > 分享者定价 > 全局默认。
    pub fn mode(&self, admin: Option<&str>, price: i64) -> String {
        match admin {
            Some(m) => m.to_owned(),
            None if self.paid_enabled && price > 0 => "paid".to_owned(),
            None => self.default.clone(),
        }
    }
}

/// 订阅者同意过的条件是否仍然有效：没涨价，更新频率也没变。
pub fn terms_ok(agreed_price: i64, agreed_schedule: &str, price: i64, schedule: &str) -> bool {
    agreed_price >= price && agreed_schedule == schedule
}

/// 可以给别人看的运行结果：分享之后才跑的、没用过私人内容的原始结果。
/// 分享者自己改过的版本不算，订阅者本来也收不到。参数：任务 id、`after_run_id`。
const PUBLIC_RUN: &str =
    "SELECT id, content, model FROM runs WHERE task_id = ? AND id > ? AND status = 'done'
    AND private_use = '' AND parent_id IS NULL ORDER BY id DESC LIMIT 1";

#[derive(FromQueryResult)]
struct PublicRun {
    id: i64,
    content: String,
    model: Option<String>,
}

async fn public_run(state: &AppState, r: &Row) -> AppResult<Option<PublicRun>> {
    Ok(one(
        &state.db.read,
        PUBLIC_RUN,
        vec![r.task_id.into(), r.after_run_id.into()],
    )
    .await?)
}

#[derive(FromQueryResult)]
struct Row {
    id: i64,
    task_id: i64,
    owner_id: i64,
    owner: String,
    title: String,
    description: String,
    category: String,
    pay_mode: Option<String>,
    price: i64,
    allow_copy: bool,
    after_run_id: i64,
    agreed_price: Option<i64>,
    agreed_schedule: Option<String>,
    enabled: bool,
    created_at: String,
    schedule: String,
    last_run_at: Option<String>,
    subscribers: i64,
    subscribed: i64,
    avg_cost: Option<i64>,
}

const SELECT: &str = "SELECT s.id, s.task_id, s.owner_id, u.display_name AS owner, s.title, s.description, s.category,
    s.pay_mode, s.price, s.allow_copy, s.after_run_id, me.agreed_price, me.agreed_schedule, s.enabled, s.created_at, t.schedule, t.last_run_at,
    (SELECT COUNT(*) FROM subscriptions x WHERE x.share_id = s.id) AS subscribers,
    me.id IS NOT NULL AS subscribed,
    (SELECT CAST(AVG(cost) AS INTEGER) FROM (SELECT cost FROM runs r WHERE r.task_id = s.task_id AND r.status = 'done'
        ORDER BY r.id DESC LIMIT 5)) AS avg_cost
    FROM shares s JOIN users u ON u.id = s.owner_id JOIN tasks t ON t.id = s.task_id
    LEFT JOIN subscriptions me ON me.share_id = s.id AND me.user_id = ?";

fn dto(r: Row, me: i64, rules: &PayRules) -> api::Share {
    let mode = rules.mode(r.pay_mode.as_deref(), r.price);
    let needs_accept = mode == "paid"
        && r.subscribed > 0
        && !terms_ok(
            r.agreed_price.unwrap_or(0),
            r.agreed_schedule.as_deref().unwrap_or(""),
            r.price,
            &r.schedule,
        );
    api::Share {
        id: r.id,
        task_id: r.task_id,
        owner: r.owner,
        owner_id: r.owner_id,
        mine: r.owner_id == me,
        title: r.title,
        description: r.description,
        category: r.category,
        pay_mode_override: r.pay_mode.is_some(),
        pay_mode: mode,
        price: r.price,
        allow_copy: r.allow_copy,
        needs_accept,
        sample: None,
        schedule_text: tasks::describe(&r.schedule),
        enabled: r.enabled,
        subscribers: r.subscribers,
        subscribed: r.subscribed > 0,
        avg_cost: r.avg_cost,
        last_run_at: r.last_run_at,
        created_at: r.created_at,
    }
}

async fn get_row(state: &AppState, me: i64, id: i64) -> AppResult<Row> {
    let r: Option<Row> = one(
        &state.db.write,
        &format!("{SELECT} WHERE s.id = ?"),
        vec![me.into(), id.into()],
    )
    .await?;
    r.ok_or(AppError::NotFound)
}

pub async fn get(state: &AppState, user: &CurrentUser, id: i64) -> AppResult<api::Share> {
    let r = get_row(state, user.user.id, id).await?;
    if !r.enabled && r.owner_id != user.user.id && user.role != Role::Admin {
        return Err(AppError::NotFound);
    }
    let rules = PayRules::load(state).await?;
    Ok(dto(r, user.user.id, &rules))
}

/// 详情：比列表多一份最近更新的样例。付费的只给开头。
pub async fn detail(state: &AppState, user: &CurrentUser, id: i64) -> AppResult<api::Share> {
    let mut s = get(state, user, id).await?;
    let r = get_row(state, user.user.id, id).await?;
    let limit = if s.pay_mode == "paid" && !s.mine {
        200
    } else {
        usize::MAX
    };
    let sample = match public_run(state, &r).await? {
        Some(x) => Some(x.content),
        // 分享后还没更新过，就用这个任务已经公开的作品。
        None => {
            #[derive(FromQueryResult)]
            struct P {
                content: String,
            }
            let p: Option<P> = one(
                &state.db.read,
                "SELECT content FROM posts WHERE task_id = ? AND enabled = 1 ORDER BY id DESC LIMIT 1",
                vec![r.task_id.into()],
            )
            .await?;
            p.map(|p| p.content)
        }
    };
    s.sample = sample.map(|x| x.chars().take(limit).collect());
    Ok(s)
}

/// 发现页：分类、出钱规则、订阅和作品。`q` 在这里筛（作品正文也参与），分类和排序在前端做（数量在千级以内）。
pub async fn discover(
    state: &AppState,
    user: &CurrentUser,
    q: &str,
) -> AppResult<api::DiscoverPage> {
    let admin = user.role == Role::Admin;
    let like = sql::like(q);
    let rows: Vec<Row> = all(
        &state.db.read,
        &format!(
            "{SELECT} WHERE (s.enabled = 1 OR s.owner_id = ? OR ?)
               AND (s.title LIKE ? ESCAPE '\\' OR s.description LIKE ? ESCAPE '\\' OR s.category LIKE ? ESCAPE '\\'
                    OR u.display_name LIKE ? ESCAPE '\\')
             ORDER BY s.id DESC LIMIT 1000"
        ),
        vec![
            user.user.id.into(),
            user.user.id.into(),
            admin.into(),
            like.clone().into(),
            like.clone().into(),
            like.clone().into(),
            like.into(),
        ],
    )
    .await?;
    let rules = PayRules::load(state).await?;
    Ok(api::DiscoverPage {
        categories: categories(state).await?,
        default_pay_mode: rules.default.clone(),
        posts: posts::list(state, user, q).await?,
        paid_enabled: rules.paid_enabled,
        price_max: settings::get_i64(state, "runtime.share_price_max").await?,
        fee_percent: settings::get_i64(state, "runtime.share_fee_percent").await?,
        items: rows
            .into_iter()
            .map(|r| dto(r, user.user.id, &rules))
            .collect(),
    })
}

/// 新定价或改价：开关打开时才能定价，且不超过上限。
async fn check_price(state: &AppState, price: i64) -> AppResult<()> {
    if price == 0 {
        return Ok(());
    }
    if !settings::get_bool(state, "runtime.share_paid_enabled").await? {
        return Err(field("price", "付费订阅还没有开放"));
    }
    let max = settings::get_i64(state, "runtime.share_price_max").await?;
    if price < 0 || price > max {
        return Err(field(
            "price",
            format!("每次更新的价格在 0 到 {max} token 之间"),
        ));
    }
    Ok(())
}

pub async fn check_fields(
    state: &AppState,
    title: &str,
    description: &str,
    category: &str,
) -> AppResult<(String, String, String)> {
    let title = title.trim();
    if title.is_empty() || title.chars().count() > 40 {
        return Err(field("title", "名称需要 1–40 个字"));
    }
    let desc = description.trim();
    if desc.chars().count() > 300 {
        return Err(field("description", "简介请控制在 300 字以内"));
    }
    let cat = category.trim();
    if !categories(state).await?.iter().any(|c| c == cat) {
        return Err(field("category", "请选择一个分类"));
    }
    Ok((title.into(), desc.into(), cat.into()))
}

pub async fn publish(
    state: &AppState,
    user: &CurrentUser,
    i: &api::ShareInput,
) -> AppResult<api::Share> {
    let (title, desc, cat) = check_fields(state, &i.title, &i.description, &i.category).await?;
    check_price(state, i.price).await?;
    let owner = scalar(
        &state.db.read,
        "SELECT COUNT(*) AS v FROM tasks WHERE id = ? AND user_id = ?",
        vec![i.task_id.into(), user.user.id.into()],
    )
    .await?;
    if owner == 0 {
        return Err(field("task_id", "只能分享自己的定时任务"));
    }
    let digest = scalar(
        &state.db.read,
        "SELECT COUNT(*) AS v FROM tasks WHERE id = ? AND kind = 'digest'",
        vec![i.task_id.into()],
    )
    .await?;
    if digest > 0 {
        return Err(field("task_id", "每日摘要包含你的私人内容，不能分享"));
    }
    let now = sql::now();
    let r = exec(
        &state.db.write,
        "INSERT INTO shares (owner_id, task_id, title, description, category, price, allow_copy, after_run_id, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, COALESCE((SELECT MAX(id) FROM runs), 0), ?, ?)
         ON CONFLICT (task_id) DO NOTHING",
        vec![user.user.id.into(), i.task_id.into(), title.into(), desc.into(), cat.into(), i.price.into(), i.allow_copy.into(), now.clone().into(), now.into()],
    )
    .await?;
    if r.rows_affected() == 0 {
        return Err(AppError::Conflict("这个任务已经分享过了".into()));
    }
    get(state, user, r.last_insert_id() as i64).await
}

async fn mine(state: &AppState, user: &CurrentUser, id: i64) -> AppResult<Row> {
    let r = get_row(state, user.user.id, id).await?;
    if r.owner_id != user.user.id {
        return Err(AppError::NotFound);
    }
    Ok(r)
}

pub async fn update_mine(
    state: &AppState,
    user: &CurrentUser,
    id: i64,
    i: &api::ShareInput,
) -> AppResult<api::Share> {
    let cur = mine(state, user, id).await?;
    let (title, desc, cat) = check_fields(state, &i.title, &i.description, &i.category).await?;
    if i.price != cur.price {
        check_price(state, i.price).await?;
    }
    exec(
        &state.db.write,
        "UPDATE shares SET title = ?, description = ?, category = ?, price = ?, allow_copy = ?, updated_at = ? WHERE id = ?",
        vec![
            title.clone().into(),
            desc.into(),
            cat.into(),
            i.price.into(),
            i.allow_copy.into(),
            sql::now().into(),
            id.into(),
        ],
    )
    .await?;
    exec(
        &state.db.write,
        "UPDATE conversations SET title = ? WHERE share_id = ? AND kind = 'subscription'",
        vec![title.into(), id.into()],
    )
    .await?;
    get(state, user, id).await
}

/// 在订阅者会话里说明已停止分享，并解除订阅（会话保留，便于看历史结果）。
pub async fn notify_unpublished(state: &AppState, share_id: i64) -> AppResult<()> {
    #[derive(FromQueryResult)]
    struct S {
        conversation_id: i64,
    }
    let subs: Vec<S> = all(
        &state.db.read,
        "SELECT conversation_id FROM subscriptions WHERE share_id = ?",
        vec![share_id.into()],
    )
    .await?;
    for s in subs {
        notify::notice(
            state,
            s.conversation_id,
            "分享者已停止分享这个能力，之后不会再收到更新。",
        )
        .await?;
        exec(
            &state.db.write,
            "UPDATE conversations SET share_id = NULL, kind = 'chat' WHERE id = ?",
            vec![s.conversation_id.into()],
        )
        .await?;
    }
    Ok(())
}

pub async fn unpublish(state: &AppState, user: &CurrentUser, id: i64) -> AppResult<()> {
    let r = get_row(state, user.user.id, id).await?;
    if r.owner_id != user.user.id && user.role != Role::Admin {
        return Err(AppError::NotFound);
    }
    notify_unpublished(state, id).await?;
    exec(
        &state.db.write,
        "DELETE FROM shares WHERE id = ?",
        vec![id.into()],
    )
    .await?;
    Ok(())
}

/// 管理员：单独设置出钱方式、上下架、改分类。
pub async fn admin_update(
    state: &AppState,
    admin: &CurrentUser,
    id: i64,
    i: &api::ShareAdminInput,
) -> AppResult<api::Share> {
    get_row(state, admin.user.id, id).await?;
    if let Some(m) = &i.pay_mode
        && !PAY_MODES.contains(&m.as_str())
    {
        return Err(field("pay_mode", "出钱方式只能是 split、owner 或 platform"));
    }
    if let Some(c) = &i.category
        && !categories(state).await?.iter().any(|x| x == c)
    {
        return Err(field("category", "分类不存在"));
    }
    exec(
        &state.db.write,
        "UPDATE shares SET pay_mode = ?, enabled = ?, category = COALESCE(?, category), updated_at = ? WHERE id = ?",
        vec![i.pay_mode.clone().into(), i.enabled.into(), i.category.clone().into(), sql::now().into(), id.into()],
    )
    .await?;
    get(state, admin, id).await
}

/// 按现在的价格订阅或重新确认，返回同意的价格（不收费时为 0）。
/// 界面显示的价格更低，或频率不一样，说明中途变过，要让用户重新看过。
async fn agree(state: &AppState, r: &Row, i: &api::SubscribeInput) -> AppResult<i64> {
    let rules = PayRules::load(state).await?;
    if rules.mode(r.pay_mode.as_deref(), r.price) != "paid" {
        return Ok(0);
    }
    let schedule = tasks::describe(&r.schedule);
    if i.price < r.price || i.schedule_text != schedule {
        return Err(AppError::Conflict(format!(
            "现在是 {schedule}，每次更新 {} token，请看过后重新确认",
            r.price
        )));
    }
    Ok(r.price)
}

/// 价格或更新频率变了以后重新确认，确认后才继续收到更新。
pub async fn accept(
    state: &AppState,
    user: &CurrentUser,
    id: i64,
    i: &api::SubscribeInput,
) -> AppResult<api::Share> {
    let r = get_row(state, user.user.id, id).await?;
    if r.subscribed == 0 {
        return Err(AppError::NotFound);
    }
    let price = agree(state, &r, i).await?;
    exec(
        &state.db.write,
        "UPDATE subscriptions SET agreed_price = ?, agreed_schedule = ? WHERE share_id = ? AND user_id = ?",
        vec![price.into(), r.schedule.into(), id.into(), user.user.id.into()],
    )
    .await?;
    detail(state, user, id).await
}

/// 订阅：建一个订阅会话，之后每次运行的结果都发到这里。
pub async fn subscribe(
    state: &AppState,
    user: &CurrentUser,
    id: i64,
    i: &api::SubscribeInput,
) -> AppResult<api::Conversation> {
    let r = get_row(state, user.user.id, id).await?;
    if !r.enabled {
        return Err(AppError::NotFound);
    }
    if r.owner_id == user.user.id {
        return Err(AppError::Conflict(
            "这是你自己分享的能力，结果已经在你的任务会话里".into(),
        ));
    }
    if r.subscribed > 0 {
        return Err(AppError::Conflict("已经订阅过了".into()));
    }
    let price = agree(state, &r, i).await?;
    let now = sql::now();
    let txn = state.db.write.begin().await?;
    let conv = exec(
        &txn,
        "INSERT INTO conversations (user_id, title, kind, share_id, created_at, updated_at) VALUES (?, ?, 'subscription', ?, ?, ?)",
        vec![user.user.id.into(), r.title.clone().into(), id.into(), now.clone().into(), now.clone().into()],
    )
    .await?
    .last_insert_id() as i64;
    exec(
        &txn,
        "INSERT INTO subscriptions (share_id, user_id, conversation_id, agreed_price, agreed_schedule, created_at) VALUES (?, ?, ?, ?, ?, ?)",
        vec![id.into(), user.user.id.into(), conv.into(), price.into(), r.schedule.clone().into(), now.into()],
    )
    .await?;
    txn.commit().await?;
    // 把最近一次能公开的结果先放进去，订阅后马上有内容可看；付费的从下一次更新开始。
    let last = if price > 0 {
        None
    } else {
        public_run(state, &r).await?
    };
    if let Some(l) = last {
        exec(
            &state.db.write,
            "INSERT INTO messages (conversation_id, role, content, status, model, charged, kind, run_id, private_use, created_at)
             VALUES (?, 'assistant', ?, 'done', ?, 0, 'result', ?, '', ?)",
            vec![conv.into(), l.content.into(), l.model.into(), l.id.into(), sql::now().into()],
        )
        .await?;
    }
    notify::notice(
        state,
        conv,
        &format!(
            "已订阅“{}”（{}{}）。之后每次更新会自动发到这里。",
            r.title,
            tasks::describe(&r.schedule),
            if price > 0 {
                format!("，每次 {price} token")
            } else {
                String::new()
            }
        ),
    )
    .await?;
    chat::owned(state, user, conv).await
}

/// 复制成自己的助手：新建一个助手并把任务放在它名下，之后随意修改，单独运行、自己付费。
pub async fn copy(state: &AppState, user: &CurrentUser, id: i64) -> AppResult<api::Task> {
    let r = get_row(state, user.user.id, id).await?;
    if !r.enabled && r.owner_id != user.user.id {
        return Err(AppError::NotFound);
    }
    if !r.allow_copy && r.owner_id != user.user.id {
        return Err(AppError::Conflict("分享者没有开放复制".into()));
    }
    #[derive(FromQueryResult)]
    struct T {
        prompt: String,
        schedule: String,
        timezone: String,
        use_web: bool,
        skill_name: Option<String>,
        skill_desc: Option<String>,
        skill_body: Option<String>,
    }
    let t: T = one(
        &state.db.read,
        "SELECT t.prompt, t.schedule, t.timezone, t.use_web, k.name AS skill_name, k.description AS skill_desc, k.body AS skill_body
         FROM tasks t LEFT JOIN skills k ON k.id = t.skill_id WHERE t.id = ?",
        vec![r.task_id.into()],
    )
    .await?
    .ok_or(AppError::NotFound)?;
    let sched: mobot_core::schedule::Schedule =
        serde_json::from_str(&t.schedule).map_err(|e| AppError::Internal(e.into()))?;
    let spec: api::ScheduleSpec =
        serde_json::from_value(serde_json::to_value(&sched).unwrap_or_default())
            .map_err(|e| AppError::Internal(e.into()))?;
    let desc = if r.description.trim().is_empty() {
        &r.title
    } else {
        &r.description
    };
    let assistant = crate::assistants::create(
        state,
        user,
        &api::AssistantInput {
            name: r.title.trim().chars().take(20).collect(),
            avatar: "yun".into(),
            duty: desc.chars().take(2000).collect(),
        },
    )
    .await?;
    let skill_id = match (t.skill_name, t.skill_body) {
        (Some(name), Some(body)) => {
            let copied = crate::skills::insert_copy(
                state,
                user.user.id,
                &name,
                t.skill_desc.as_deref().unwrap_or(""),
                &body,
            )
            .await;
            if copied.is_err() {
                crate::assistants::delete(state, user, assistant.id).await?;
            }
            Some(copied?)
        }
        _ => None,
    };
    let made = tasks::create(
        state,
        user,
        &api::TaskInput {
            assistant_id: Some(assistant.id),
            title: format!("{}（副本）", r.title).chars().take(40).collect(),
            prompt: t.prompt,
            skill_id,
            schedule: spec,
            timezone: Some(t.timezone),
            enabled: false,
            use_web: t.use_web,
            notify_url: None,
            confirm_web: None,
            review_mode: None,
        },
    )
    .await;
    if made.is_err() {
        // 任务没建成就把刚建的助手和技能副本收回，不留半成品。
        crate::assistants::delete(state, user, assistant.id).await?;
        if let Some(id) = skill_id {
            crate::skills::delete(state, user, id).await?;
        }
    }
    made
}
