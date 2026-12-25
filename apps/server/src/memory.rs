//! 助手的记忆：用户确认过的偏好和事实，对话和任务都会带上。

use crate::AppState;
use crate::auth::CurrentUser;
use crate::error::{AppError, AppResult, field};
use crate::sql::{self, all, exec, scalar};
use mobot_api_types as api;
use sea_orm::FromQueryResult;

const MAX_ITEMS: i64 = 50;
const MAX_CHARS: usize = 300;

#[derive(FromQueryResult)]
struct Row {
    id: i64,
    content: String,
    updated_at: String,
}

/// 压成一行并检查长度：一条记忆只说一件事，也不能借换行混进别的段落。
pub fn clean(content: &str) -> AppResult<String> {
    let c = content.split_whitespace().collect::<Vec<_>>().join(" ");
    if c.is_empty() || c.chars().count() > MAX_CHARS {
        return Err(field("content", format!("每条记忆 1–{MAX_CHARS} 字")));
    }
    Ok(c)
}

pub async fn list(
    state: &AppState,
    user: &CurrentUser,
    assistant_id: i64,
) -> AppResult<Vec<api::Memory>> {
    let rows: Vec<Row> = all(
        &state.db.write,
        "SELECT m.id, m.content, m.updated_at FROM memories m JOIN assistants a ON a.id = m.assistant_id
         WHERE a.id = ? AND a.user_id = ? ORDER BY m.id",
        vec![assistant_id.into(), user.user.id.into()],
    )
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| api::Memory {
            id: r.id,
            content: r.content,
            updated_at: r.updated_at,
        })
        .collect())
}

pub async fn add(
    state: &AppState,
    user: &CurrentUser,
    assistant_id: i64,
    content: &str,
) -> AppResult<i64> {
    let content = clean(content)?;
    crate::assistants::get(state, user, assistant_id).await?;
    let same = scalar(
        &state.db.write,
        "SELECT id AS v FROM memories WHERE assistant_id = ? AND content = ?",
        vec![assistant_id.into(), content.clone().into()],
    )
    .await?;
    if same > 0 {
        return Ok(same);
    }
    let n = scalar(
        &state.db.write,
        "SELECT COUNT(*) AS v FROM memories WHERE assistant_id = ?",
        vec![assistant_id.into()],
    )
    .await?;
    if n >= MAX_ITEMS {
        return Err(AppError::Conflict(format!(
            "每个助手最多记 {MAX_ITEMS} 件事，请先在助手资料里删掉不用的"
        )));
    }
    let now = sql::now();
    Ok(exec(
        &state.db.write,
        "INSERT INTO memories (assistant_id, content, created_at, updated_at) VALUES (?, ?, ?, ?)",
        vec![
            assistant_id.into(),
            content.into(),
            now.clone().into(),
            now.into(),
        ],
    )
    .await?
    .last_insert_id() as i64)
}

const MINE: &str = "id = ? AND assistant_id IN (SELECT id FROM assistants WHERE user_id = ?)";

pub async fn update(state: &AppState, user: &CurrentUser, id: i64, content: &str) -> AppResult<()> {
    let content = clean(content)?;
    let r = exec(
        &state.db.write,
        &format!("UPDATE memories SET content = ?, updated_at = ? WHERE {MINE}"),
        vec![
            content.into(),
            sql::now().into(),
            id.into(),
            user.user.id.into(),
        ],
    )
    .await?;
    if r.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    Ok(())
}

pub async fn delete(state: &AppState, user: &CurrentUser, id: i64) -> AppResult<()> {
    let r = exec(
        &state.db.write,
        &format!("DELETE FROM memories WHERE {MINE}"),
        vec![id.into(), user.user.id.into()],
    )
    .await?;
    if r.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    Ok(())
}

/// 这个助手有没有记忆。
pub async fn any(state: &AppState, assistant_id: Option<i64>) -> AppResult<bool> {
    Ok(scalar(
        &state.db.read,
        "SELECT EXISTS (SELECT 1 FROM memories WHERE assistant_id = ?) AS v",
        vec![assistant_id.into()],
    )
    .await?
        > 0)
}

/// 写进系统提示的记忆；没有时为空。
pub async fn prompt(state: &AppState, assistant_id: i64) -> AppResult<String> {
    #[derive(FromQueryResult)]
    struct C {
        content: String,
    }
    let rows: Vec<C> = all(
        &state.db.write,
        "SELECT content FROM memories WHERE assistant_id = ? ORDER BY id",
        vec![assistant_id.into()],
    )
    .await?;
    if rows.is_empty() {
        return Ok(String::new());
    }
    let mut s = String::from("用户让你记住的事（按这些来做，不用每次提起）：\n");
    for r in rows {
        s.push_str(&format!("- {}\n", r.content));
    }
    Ok(s)
}
