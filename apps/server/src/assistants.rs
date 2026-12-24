//! 助手：每个助手有名字、形象、职责、自己的话题和定时任务。每个用户有一个不能删除的默认助手（小墨）。

use crate::AppState;
use crate::auth::CurrentUser;
use crate::error::{AppError, AppResult, field};
use crate::sql::{self, all, exec, one, scalar};
use mobot_api_types as api;
use sea_orm::{ConnectionTrait, FromQueryResult, TransactionTrait};

const AVATARS: [&str; 6] = ["mo", "yun", "yin", "ye", "zi", "yue"];
const MAX_PER_USER: i64 = 50;

#[derive(FromQueryResult)]
struct Row {
    id: i64,
    name: String,
    avatar: String,
    duty: String,
    is_primary: bool,
    current_conversation_id: Option<i64>,
    last_message: Option<String>,
    updated_at: String,
    replying: bool,
    running_task: Option<String>,
    failed_task: Option<String>,
    task_count: i64,
}

const SELECT: &str = "SELECT a.id, a.name, a.avatar, a.duty, a.is_primary, a.current_conversation_id,
    (SELECT m.content FROM messages m JOIN conversations c ON c.id = m.conversation_id
      WHERE c.assistant_id = a.id AND m.content != '' ORDER BY m.id DESC LIMIT 1) AS last_message,
    COALESCE((SELECT MAX(c.updated_at) FROM conversations c WHERE c.assistant_id = a.id), a.updated_at) AS updated_at,
    EXISTS (SELECT 1 FROM messages m JOIN conversations c ON c.id = m.conversation_id
      WHERE c.assistant_id = a.id AND m.status = 'streaming') AS replying,
    (SELECT t.title FROM runs r JOIN tasks t ON t.id = r.task_id JOIN conversations c ON c.id = t.conversation_id
      WHERE c.assistant_id = a.id AND r.status = 'running' ORDER BY r.id DESC LIMIT 1) AS running_task,
    (SELECT t.title FROM tasks t JOIN conversations c ON c.id = t.conversation_id
      WHERE c.assistant_id = a.id AND t.enabled = 1 AND t.last_status = 'error' ORDER BY t.last_run_at DESC LIMIT 1) AS failed_task,
    (SELECT COUNT(*) FROM tasks t JOIN conversations c ON c.id = t.conversation_id WHERE c.assistant_id = a.id) AS task_count
    FROM assistants a";

fn dto(r: Row) -> api::Assistant {
    let (state, state_task) = if r.replying || r.running_task.is_some() {
        (api::AssistantState::Working, r.running_task)
    } else if r.failed_task.is_some() {
        (api::AssistantState::Failed, r.failed_task)
    } else {
        (api::AssistantState::Idle, None)
    };
    api::Assistant {
        id: r.id,
        name: r.name,
        avatar: r.avatar,
        duty: r.duty,
        is_primary: r.is_primary,
        conversation_id: r.current_conversation_id,
        last_message: r.last_message.map(|m| m.chars().take(80).collect()),
        updated_at: r.updated_at,
        state,
        state_task,
        task_count: r.task_count,
    }
}

/// 默认助手的 id；老账号由迁移建好，新账号第一次用到时建。
pub async fn primary_id(state: &AppState, user_id: i64) -> AppResult<i64> {
    // 先查再建：列表会被轮询，不能每次都写库（没有时 scalar 返回 0）。
    let find = || {
        scalar(
            &state.db.write,
            "SELECT id AS v FROM assistants WHERE user_id = ? AND is_primary = 1",
            vec![user_id.into()],
        )
    };
    let id = find().await?;
    if id != 0 {
        return Ok(id);
    }
    let now = sql::now();
    exec(
        &state.db.write,
        "INSERT OR IGNORE INTO assistants (user_id, name, avatar, is_primary, created_at, updated_at) VALUES (?, '小墨', 'mo', 1, ?, ?)",
        vec![user_id.into(), now.clone().into(), now.into()],
    )
    .await?;
    Ok(find().await?)
}

/// 指定的助手（校验归属），没指定就是默认助手。
pub async fn resolve(state: &AppState, user_id: i64, id: Option<i64>) -> AppResult<i64> {
    let Some(id) = id else {
        return primary_id(state, user_id).await;
    };
    let n = scalar(
        &state.db.write,
        "SELECT COUNT(*) AS v FROM assistants WHERE id = ? AND user_id = ?",
        vec![id.into(), user_id.into()],
    )
    .await?;
    if n == 0 {
        return Err(field("assistant_id", "助手不存在"));
    }
    Ok(id)
}

pub async fn list(state: &AppState, user: &CurrentUser) -> AppResult<Vec<api::Assistant>> {
    primary_id(state, user.user.id).await?;
    let rows: Vec<Row> = all(
        &state.db.write,
        &format!(
            "{SELECT} WHERE a.user_id = ? ORDER BY a.is_primary DESC, updated_at DESC, a.id DESC"
        ),
        vec![user.user.id.into()],
    )
    .await?;
    Ok(rows.into_iter().map(dto).collect())
}

pub async fn get(state: &AppState, user: &CurrentUser, id: i64) -> AppResult<api::Assistant> {
    let r: Option<Row> = one(
        &state.db.write,
        &format!("{SELECT} WHERE a.id = ? AND a.user_id = ?"),
        vec![id.into(), user.user.id.into()],
    )
    .await?;
    r.map(dto).ok_or(AppError::NotFound)
}

fn validate(i: &api::AssistantInput) -> AppResult<(String, String)> {
    let name = i.name.trim();
    if name.is_empty() || name.chars().count() > 20 {
        return Err(field("name", "名字需要 1–20 个字"));
    }
    let duty = i.duty.trim();
    if duty.chars().count() > 2000 {
        return Err(field("duty", "职责请控制在 2000 字以内"));
    }
    if !AVATARS.contains(&i.avatar.as_str()) {
        return Err(field("avatar", "没有这个形象"));
    }
    Ok((name.to_owned(), duty.to_owned()))
}

pub async fn create(
    state: &AppState,
    user: &CurrentUser,
    i: &api::AssistantInput,
) -> AppResult<api::Assistant> {
    let (name, duty) = validate(i)?;
    primary_id(state, user.user.id).await?;
    let n = scalar(
        &state.db.write,
        "SELECT COUNT(*) AS v FROM assistants WHERE user_id = ?",
        vec![user.user.id.into()],
    )
    .await?;
    if n >= MAX_PER_USER {
        return Err(AppError::Conflict(format!("最多 {MAX_PER_USER} 个助手")));
    }
    let now = sql::now();
    let id = exec(
        &state.db.write,
        "INSERT INTO assistants (user_id, name, avatar, duty, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?)",
        vec![user.user.id.into(), name.into(), i.avatar.clone().into(), duty.into(), now.clone().into(), now.into()],
    )
    .await?
    .last_insert_id() as i64;
    get(state, user, id).await
}

pub async fn update(
    state: &AppState,
    user: &CurrentUser,
    id: i64,
    i: &api::AssistantInput,
) -> AppResult<api::Assistant> {
    let (name, duty) = validate(i)?;
    let r = exec(
        &state.db.write,
        "UPDATE assistants SET name = ?, avatar = ?, duty = ?, updated_at = ? WHERE id = ? AND user_id = ?",
        vec![name.into(), i.avatar.clone().into(), duty.into(), sql::now().into(), id.into(), user.user.id.into()],
    )
    .await?;
    if r.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    get(state, user, id).await
}

/// 删除助手：话题和定时任务转给默认助手，不丢内容，任务照常运行。
pub async fn delete(state: &AppState, user: &CurrentUser, id: i64) -> AppResult<()> {
    let a = get(state, user, id).await?;
    if a.is_primary {
        return Err(AppError::Conflict("默认助手不能删除".into()));
    }
    let primary = primary_id(state, user.user.id).await?;
    let txn = state.db.write.begin().await?;
    exec(
        &txn,
        "UPDATE conversations SET assistant_id = ? WHERE assistant_id = ?",
        vec![primary.into(), id.into()],
    )
    .await?;
    exec(&txn, "DELETE FROM assistants WHERE id = ?", vec![id.into()]).await?;
    txn.commit().await?;
    Ok(())
}

/// 新建话题并设为当前话题。
pub async fn new_topic<C: ConnectionTrait>(
    c: &C,
    user_id: i64,
    assistant_id: i64,
    title: &str,
) -> AppResult<i64> {
    let now = sql::now();
    let conv = exec(
        c,
        "INSERT INTO conversations (user_id, assistant_id, title, created_at, updated_at) VALUES (?, ?, ?, ?, ?)",
        vec![user_id.into(), assistant_id.into(), title.into(), now.clone().into(), now.into()],
    )
    .await?
    .last_insert_id() as i64;
    exec(
        c,
        "UPDATE assistants SET current_conversation_id = ? WHERE id = ?",
        vec![conv.into(), assistant_id.into()],
    )
    .await?;
    Ok(conv)
}

/// 助手的当前话题，没有就建一个。
pub async fn current_topic(state: &AppState, user_id: i64, assistant_id: i64) -> AppResult<i64> {
    let txn = state.db.write.begin().await?;
    let cur = scalar(
        &txn,
        "SELECT c.id AS v FROM assistants a JOIN conversations c ON c.id = a.current_conversation_id WHERE a.id = ?",
        vec![assistant_id.into()],
    )
    .await?;
    let id = if cur > 0 {
        cur
    } else {
        new_topic(&txn, user_id, assistant_id, "新会话").await?
    };
    txn.commit().await?;
    Ok(id)
}

/// 写进系统提示的身份说明。记忆是私人的，结果会发给别人的共享运行不带。
pub async fn persona(
    state: &AppState,
    assistant_id: Option<i64>,
    with_memory: bool,
) -> AppResult<String> {
    #[derive(FromQueryResult)]
    struct P {
        name: String,
        duty: String,
    }
    let p: Option<P> = match assistant_id {
        Some(id) => {
            one(
                &state.db.read,
                "SELECT name, duty FROM assistants WHERE id = ?",
                vec![id.into()],
            )
            .await?
        }
        None => None,
    };
    let mut s = match p {
        Some(p) if !p.duty.is_empty() => format!(
            "你是“{}”，用户在 mobot 里的助手。你的职责：\n{}\n",
            p.name, p.duty
        ),
        Some(p) => format!("你是{}，mobot 的通用助手。", p.name),
        None => "你是小墨，mobot 的通用助手。".into(),
    };
    if with_memory && let Some(id) = assistant_id {
        let m = crate::memory::prompt(state, id).await?;
        if !m.is_empty() {
            s.push_str(&format!("\n{m}"));
        }
    }
    Ok(s)
}

fn like(q: &str) -> String {
    let e = q
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    format!("%{e}%")
}

/// 命中位置前后各取一段，方便在列表里看出为什么命中。
fn snippet(text: &str, q: &str) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let chars: Vec<char> = flat.chars().collect();
    let lower: Vec<char> = chars.iter().map(|c| c.to_ascii_lowercase()).collect();
    let needle: Vec<char> = q.chars().map(|c| c.to_ascii_lowercase()).collect();
    let at = lower
        .windows(needle.len().max(1))
        .position(|w| w == needle)
        .unwrap_or(0);
    let start = at.saturating_sub(16);
    let end = (at + needle.len() + 44).min(chars.len());
    let mut s: String = chars[start..end].iter().collect();
    if start > 0 {
        s.insert(0, '…');
    }
    if end < chars.len() {
        s.push('…');
    }
    s
}

/// 搜索全部对话和运行结果。结果只从运行记录里出，避免同一份内容出现两次。
pub async fn search(
    state: &AppState,
    user: &CurrentUser,
    q: &str,
) -> AppResult<Vec<api::SearchHit>> {
    let q = q.trim();
    if q.is_empty() {
        return Ok(vec![]);
    }
    if q.chars().count() > 100 {
        return Err(field("q", "搜索词太长"));
    }
    #[derive(FromQueryResult)]
    struct H {
        conversation_id: Option<i64>,
        task_id: Option<i64>,
        run_id: Option<i64>,
        assistant_id: Option<i64>,
        title: String,
        content: String,
        created_at: String,
    }
    let pat = like(q);
    let mut rows: Vec<H> = all(
        &state.db.read,
        "SELECT c.id AS conversation_id, NULL AS task_id, NULL AS run_id, c.assistant_id, c.title, m.content, m.created_at
         FROM messages m JOIN conversations c ON c.id = m.conversation_id
         WHERE c.user_id = ? AND m.kind != 'notice' AND NOT (m.kind = 'result' AND c.kind = 'task')
           AND m.content LIKE ? ESCAPE '\\' ORDER BY m.id DESC LIMIT 30",
        vec![user.user.id.into(), pat.clone().into()],
    )
    .await?;
    let runs: Vec<H> = all(
        &state.db.read,
        "SELECT NULL AS conversation_id, t.id AS task_id, r.id AS run_id, c.assistant_id, t.title, r.content, r.started_at AS created_at
         FROM runs r JOIN tasks t ON t.id = r.task_id JOIN conversations c ON c.id = t.conversation_id
         WHERE t.user_id = ? AND r.status = 'done' AND (r.content LIKE ? ESCAPE '\\' OR t.title LIKE ? ESCAPE '\\')
         ORDER BY r.id DESC LIMIT 30",
        vec![user.user.id.into(), pat.clone().into(), pat.into()],
    )
    .await?;
    rows.extend(runs);
    rows.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    Ok(rows
        .into_iter()
        .map(|h| api::SearchHit {
            snippet: snippet(&h.content, q),
            conversation_id: h.conversation_id,
            task_id: h.task_id,
            run_id: h.run_id,
            assistant_id: h.assistant_id,
            title: h.title,
            created_at: h.created_at,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn like_escapes_wildcards() {
        assert_eq!(like(r"100%_a\"), r"%100\%\_a\\%");
    }

    #[test]
    fn snippet_centers_on_the_hit() {
        let text = format!("{}目标词{}", "前".repeat(50), "后".repeat(80));
        let s = snippet(&text, "目标词");
        assert!(s.starts_with('…') && s.ends_with('…') && s.contains("目标词"));
        assert_eq!(snippet("Hello World", "world"), "Hello World");
        assert_eq!(snippet("短", "没有这个词"), "短");
    }
}
