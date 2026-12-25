//! 作品：把某次结果或回答发布到“发现”。发布的是当时那一版正文的快照，不带提示词和对话（D30）。

use crate::auth::CurrentUser;
use crate::error::{AppError, AppResult, field};
use crate::sql::{self, all, exec, one, scalar};
use crate::{AppState, shares};
use mobot_api_types as api;
use mobot_core::user::Role;
use sea_orm::FromQueryResult;

const MAX_CONTENT: usize = 20_000;

/// 生成内容时用到的私人内容，存进 `private_use`。
pub fn private_use(memory: bool, credential: bool) -> &'static str {
    match (memory, credential) {
        (true, true) => "memory,credential",
        (true, false) => "memory",
        (false, true) => "credential",
        (false, false) => "",
    }
}

#[derive(FromQueryResult)]
struct Row {
    id: i64,
    owner_id: i64,
    owner: String,
    source: String,
    title: String,
    description: String,
    category: String,
    content: String,
    enabled: bool,
    saves: i64,
    saved: i64,
    share_id: Option<i64>,
    created_at: String,
    updated_at: String,
}

/// 参数：当前用户 id。`share_id` 是同一个任务正在开放的订阅。
const SELECT: &str = "SELECT p.id, p.owner_id, u.display_name AS owner, p.source, p.title, p.description, p.category, p.content,
    p.enabled, p.created_at, p.updated_at,
    (SELECT COUNT(*) FROM post_saves x WHERE x.post_id = p.id) AS saves,
    (SELECT COUNT(*) FROM post_saves x WHERE x.post_id = p.id AND x.user_id = ?) AS saved,
    (SELECT s.id FROM shares s WHERE s.task_id = p.task_id AND s.enabled = 1) AS share_id
    FROM posts p JOIN users u ON u.id = p.owner_id";

fn dto(r: Row, me: i64, full: bool) -> api::Post {
    api::Post {
        id: r.id,
        owner: r.owner,
        owner_id: r.owner_id,
        mine: r.owner_id == me,
        source: r.source,
        title: r.title,
        description: r.description,
        category: r.category,
        content: if full {
            r.content
        } else {
            r.content.chars().take(240).collect()
        },
        enabled: r.enabled,
        saves: r.saves,
        saved: r.saved > 0,
        share_id: r.share_id,
        created_at: r.created_at,
        updated_at: r.updated_at,
    }
}

/// 发现页列表，正文只带开头一段。`q` 为空时不筛选；搜索时正文也参与匹配。
pub async fn list(state: &AppState, user: &CurrentUser, q: &str) -> AppResult<Vec<api::Post>> {
    let me = user.user.id;
    let like = sql::like(q);
    let rows: Vec<Row> = all(
        &state.db.read,
        &format!(
            "{SELECT} WHERE (p.enabled = 1 OR p.owner_id = ? OR ?)
               AND (p.title LIKE ? ESCAPE '\\' OR p.description LIKE ? ESCAPE '\\' OR p.category LIKE ? ESCAPE '\\'
                    OR p.content LIKE ? ESCAPE '\\' OR u.display_name LIKE ? ESCAPE '\\')
             ORDER BY p.id DESC LIMIT 1000"
        ),
        vec![
            me.into(),
            me.into(),
            (user.role == Role::Admin).into(),
            like.clone().into(),
            like.clone().into(),
            like.clone().into(),
            like.clone().into(),
            like.into(),
        ],
    )
    .await?;
    Ok(rows.into_iter().map(|r| dto(r, me, false)).collect())
}

async fn row(state: &AppState, me: i64, id: i64) -> AppResult<Row> {
    one(
        &state.db.write,
        &format!("{SELECT} WHERE p.id = ?"),
        vec![me.into(), id.into()],
    )
    .await?
    .ok_or(AppError::NotFound)
}

async fn mine(state: &AppState, user: &CurrentUser, id: i64) -> AppResult<Row> {
    let r = row(state, user.user.id, id).await?;
    if r.owner_id != user.user.id {
        return Err(AppError::NotFound);
    }
    Ok(r)
}

pub async fn get(state: &AppState, user: &CurrentUser, id: i64) -> AppResult<api::Post> {
    let r = row(state, user.user.id, id).await?;
    if !r.enabled && r.owner_id != user.user.id && user.role != Role::Admin {
        return Err(AppError::NotFound);
    }
    Ok(dto(r, user.user.id, true))
}

/// 要发布的原文。
#[derive(FromQueryResult)]
struct Source {
    title: String,
    content: String,
    private_use: Option<String>,
    task_id: Option<i64>,
    task_kind: Option<String>,
    share_id: Option<i64>,
}

/// 只能取自己的成功结果，或自己对话里的回答。订阅会话（没有助手）里是别人的内容，
/// 追问的回答也可能复述它，都不能发布；取消或停止分享后仍然如此。
async fn source(state: &AppState, me: i64, s: api::PostSource) -> AppResult<Source> {
    let r: Option<Source> = match s {
        api::PostSource::Run { id } => {
            one(
                &state.db.read,
                "SELECT t.title, r.content, r.private_use, t.id AS task_id, t.kind AS task_kind, s.id AS share_id
                 FROM runs r JOIN tasks t ON t.id = r.task_id LEFT JOIN shares s ON s.task_id = t.id
                 WHERE r.id = ? AND t.user_id = ? AND r.status = 'done'",
                vec![id.into(), me.into()],
            )
            .await?
        }
        api::PostSource::Message { id } => {
            one(
                &state.db.read,
                "SELECT c.title, m.content, m.private_use, NULL AS task_id, NULL AS task_kind, NULL AS share_id
                 FROM messages m JOIN conversations c ON c.id = m.conversation_id
                 WHERE m.id = ? AND c.user_id = ? AND m.role = 'assistant' AND m.kind = 'chat' AND m.status = 'done'
                   AND c.assistant_id IS NOT NULL",
                vec![id.into(), me.into()],
            )
            .await?
        }
    };
    let r = r.ok_or(AppError::NotFound)?;
    if r.task_kind.as_deref() == Some("digest") {
        return Err(AppError::Conflict(
            "每日摘要包含你的私人内容，不能分享".into(),
        ));
    }
    if r.content.trim().is_empty() {
        return Err(AppError::Conflict("这条没有正文，不能分享".into()));
    }
    Ok(r)
}

fn key(s: api::PostSource) -> (&'static str, i64) {
    match s {
        api::PostSource::Run { id } => ("run", id),
        api::PostSource::Message { id } => ("message", id),
    }
}

/// 发布前的草稿：预填标题和正文，并说明这份内容用过哪些私人资料。
pub async fn draft(
    state: &AppState,
    user: &CurrentUser,
    s: api::PostSource,
) -> AppResult<api::PostDraft> {
    let src = source(state, user.user.id, s).await?;
    let (kind, id) = key(s);
    let post_id = scalar(
        &state.db.read,
        "SELECT COALESCE(MAX(id), 0) AS v FROM posts WHERE source = ? AND source_id = ?",
        vec![kind.into(), id.into()],
    )
    .await?;
    Ok(api::PostDraft {
        title: src.title.chars().take(40).collect(),
        content: src.content,
        private_use: src.private_use,
        categories: shares::categories(state).await?,
        post_id: (post_id > 0).then_some(post_id),
        can_open: src.task_id.is_some() && src.share_id.is_none(),
    })
}

/// 正文里不能出现自己保存的凭证明文。
async fn no_secrets(state: &AppState, me: i64, i: &api::PostInput) -> AppResult<()> {
    #[derive(FromQueryResult)]
    struct C {
        name: String,
        value: String,
    }
    let creds: Vec<C> = all(
        &state.db.read,
        "SELECT name, value FROM credentials WHERE user_id = ?",
        vec![me.into()],
    )
    .await?;
    for c in creds {
        let Ok(v) = state.crypto.decrypt(&c.value) else {
            continue;
        };
        // 太短的值容易误伤普通文字。
        let hit = |s: &str| s.contains(v.trim()) || s.contains(&crate::egress::pct(v.trim()));
        if v.trim().len() >= 6
            && [&i.content, &i.title, &i.description]
                .iter()
                .any(|s| hit(s))
        {
            return Err(field(
                "content",
                format!("内容里有你保存的凭证“{}”，请先删掉", c.name),
            ));
        }
    }
    Ok(())
}

async fn check(
    state: &AppState,
    me: i64,
    i: &api::PostInput,
) -> AppResult<(String, String, String, String)> {
    let (title, desc, cat) =
        shares::check_fields(state, &i.title, &i.description, &i.category).await?;
    let content = i.content.trim();
    if content.is_empty() || content.chars().count() > MAX_CONTENT {
        return Err(field("content", "正文需要 1–20000 个字"));
    }
    no_secrets(state, me, i).await?;
    Ok((title, desc, cat, content.to_owned()))
}

pub async fn publish(
    state: &AppState,
    user: &CurrentUser,
    i: &api::PostInput,
) -> AppResult<api::Post> {
    let me = user.user.id;
    let s = i.source.ok_or(AppError::NotFound)?;
    let src = source(state, me, s).await?;
    let (title, desc, cat, content) = check(state, me, i).await?;
    if src.private_use.as_deref() != Some("") && !i.confirm_private {
        return Err(field("confirm_private", "请先确认正文里没有不想公开的内容"));
    }
    let (kind, sid) = key(s);
    let now = sql::now();
    let r = exec(
        &state.db.write,
        "INSERT INTO posts (owner_id, source, source_id, task_id, title, description, category, content, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?) ON CONFLICT (source, source_id) DO NOTHING",
        vec![
            me.into(),
            kind.into(),
            sid.into(),
            src.task_id.into(),
            title.clone().into(),
            desc.clone().into(),
            cat.clone().into(),
            content.into(),
            now.clone().into(),
            now.into(),
        ],
    )
    .await?;
    if r.rows_affected() == 0 {
        return Err(AppError::Conflict("这条内容已经发布过了".into()));
    }
    let id = r.last_insert_id() as i64;
    if let (true, Some(task_id), None) = (i.open_subscription, src.task_id, src.share_id) {
        let opened = shares::publish(
            state,
            user,
            &api::ShareInput {
                task_id,
                title,
                description: desc,
                category: cat,
                price: 0,
                allow_copy: false,
            },
        )
        .await;
        if let Err(e) = opened {
            remove(state, user, id).await?;
            return Err(e);
        }
    }
    get(state, user, id).await
}

pub async fn update(
    state: &AppState,
    user: &CurrentUser,
    id: i64,
    i: &api::PostInput,
) -> AppResult<api::Post> {
    mine(state, user, id).await?;
    let (title, desc, cat, content) = check(state, user.user.id, i).await?;
    exec(
        &state.db.write,
        "UPDATE posts SET title = ?, description = ?, category = ?, content = ?, updated_at = ? WHERE id = ?",
        vec![
            title.into(),
            desc.into(),
            cat.into(),
            content.into(),
            sql::now().into(),
            id.into(),
        ],
    )
    .await?;
    get(state, user, id).await
}

/// 作者撤下：直接删除快照，原来的结果和对话不受影响。
pub async fn remove(state: &AppState, user: &CurrentUser, id: i64) -> AppResult<()> {
    mine(state, user, id).await?;
    exec(
        &state.db.write,
        "DELETE FROM posts WHERE id = ?",
        vec![id.into()],
    )
    .await?;
    Ok(())
}

pub async fn save(state: &AppState, user: &CurrentUser, id: i64, on: bool) -> AppResult<()> {
    get(state, user, id).await?;
    let (q, mut v): (_, Vec<sea_orm::Value>) = if on {
        (
            "INSERT OR IGNORE INTO post_saves (post_id, user_id, created_at) VALUES (?, ?, ?)",
            vec![id.into(), user.user.id.into()],
        )
    } else {
        (
            "DELETE FROM post_saves WHERE post_id = ? AND user_id = ?",
            vec![id.into(), user.user.id.into()],
        )
    };
    if on {
        v.push(sql::now().into());
    }
    exec(&state.db.write, q, v).await?;
    Ok(())
}

/// 管理员上架或下架。
pub async fn admin_enable(
    state: &AppState,
    admin: &CurrentUser,
    id: i64,
    enabled: bool,
) -> AppResult<api::Post> {
    row(state, admin.user.id, id).await?;
    exec(
        &state.db.write,
        "UPDATE posts SET enabled = ? WHERE id = ?",
        vec![enabled.into(), id.into()],
    )
    .await?;
    get(state, admin, id).await
}
