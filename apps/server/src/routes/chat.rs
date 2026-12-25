use crate::auth::CurrentUser;
use crate::error::AppResult;
use crate::{AppState, assistants, chat, chat_tools, memory, providers, quota};
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::sse::{Event, KeepAlive, Sse};
use futures_util::Stream;
use mobot_api_types as api;
use serde::Deserialize;
use std::convert::Infallible;
use tokio_stream::StreamExt;
use tokio_stream::wrappers::ReceiverStream;

pub async fn list(
    State(s): State<AppState>,
    u: CurrentUser,
) -> AppResult<Json<Vec<api::Conversation>>> {
    Ok(Json(chat::list(&s, &u).await?))
}

pub async fn assistants(
    State(s): State<AppState>,
    u: CurrentUser,
) -> AppResult<Json<Vec<api::Assistant>>> {
    Ok(Json(assistants::list(&s, &u).await?))
}

pub async fn create_assistant(
    State(s): State<AppState>,
    u: CurrentUser,
    Json(i): Json<api::AssistantInput>,
) -> AppResult<(StatusCode, Json<api::Assistant>)> {
    Ok((
        StatusCode::CREATED,
        Json(assistants::create(&s, &u, &i).await?),
    ))
}

pub async fn update_assistant(
    State(s): State<AppState>,
    u: CurrentUser,
    Path(id): Path<i64>,
    Json(i): Json<api::AssistantInput>,
) -> AppResult<Json<api::Assistant>> {
    Ok(Json(assistants::update(&s, &u, id, &i).await?))
}

pub async fn delete_assistant(
    State(s): State<AppState>,
    u: CurrentUser,
    Path(id): Path<i64>,
) -> AppResult<StatusCode> {
    assistants::delete(&s, &u, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// 打开助手的当前话题，没有就建一个。
pub async fn open_assistant(
    State(s): State<AppState>,
    u: CurrentUser,
    Path(id): Path<i64>,
) -> AppResult<Json<api::Conversation>> {
    let a = assistants::get(&s, &u, id).await?;
    let conv = assistants::current_topic(&s, u.user.id, a.id).await?;
    Ok(Json(chat::owned(&s, &u, conv).await?))
}

pub async fn memories(
    State(s): State<AppState>,
    u: CurrentUser,
    Path(id): Path<i64>,
) -> AppResult<Json<Vec<api::Memory>>> {
    Ok(Json(memory::list(&s, &u, id).await?))
}

pub async fn add_memory(
    State(s): State<AppState>,
    u: CurrentUser,
    Path(id): Path<i64>,
    Json(i): Json<api::MemoryInput>,
) -> AppResult<(StatusCode, Json<Vec<api::Memory>>)> {
    memory::add(&s, &u, id, &i.content).await?;
    Ok((StatusCode::CREATED, Json(memory::list(&s, &u, id).await?)))
}

pub async fn update_memory(
    State(s): State<AppState>,
    u: CurrentUser,
    Path(id): Path<i64>,
    Json(i): Json<api::MemoryInput>,
) -> AppResult<StatusCode> {
    memory::update(&s, &u, id, &i.content).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn delete_memory(
    State(s): State<AppState>,
    u: CurrentUser,
    Path(id): Path<i64>,
) -> AppResult<StatusCode> {
    memory::delete(&s, &u, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct SearchQuery {
    q: String,
}

pub async fn search(
    State(s): State<AppState>,
    u: CurrentUser,
    Query(q): Query<SearchQuery>,
) -> AppResult<Json<Vec<api::SearchHit>>> {
    Ok(Json(assistants::search(&s, &u, &q.q).await?))
}

pub async fn create(
    State(s): State<AppState>,
    u: CurrentUser,
    Json(req): Json<api::CreateConversationRequest>,
) -> AppResult<(StatusCode, Json<api::Conversation>)> {
    Ok((StatusCode::CREATED, Json(chat::create(&s, &u, &req).await?)))
}

pub async fn get(
    State(s): State<AppState>,
    u: CurrentUser,
    Path(id): Path<i64>,
) -> AppResult<Json<api::Conversation>> {
    Ok(Json(chat::owned(&s, &u, id).await?))
}

pub async fn delete(
    State(s): State<AppState>,
    u: CurrentUser,
    Path(id): Path<i64>,
) -> AppResult<StatusCode> {
    chat::delete(&s, &u, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn messages(
    State(s): State<AppState>,
    u: CurrentUser,
    Path(id): Path<i64>,
) -> AppResult<Json<Vec<api::Message>>> {
    Ok(Json(chat::messages(&s, &u, id).await?))
}

/// 发送消息，响应是 SSE：start → delta… → done | error。
pub async fn send(
    State(s): State<AppState>,
    u: CurrentUser,
    Path(id): Path<i64>,
    Json(req): Json<api::SendMessageRequest>,
) -> AppResult<Sse<impl Stream<Item = Result<Event, Infallible>>>> {
    let rx = chat::send(&s, &u, id, &req.content, req.timezone.as_deref()).await?;
    let stream = ReceiverStream::new(rx).map(|ev| {
        let name = match &ev {
            api::ChatEvent::Start { .. } => "start",
            api::ChatEvent::Delta { .. } => "delta",
            api::ChatEvent::Step { .. } => "step",
            api::ChatEvent::Done { .. } => "done",
            api::ChatEvent::Error { .. } => "error",
        };
        Ok(Event::default()
            .event(name)
            .json_data(&ev)
            .unwrap_or_else(|_| Event::default().event("error").data("{}")))
    });
    Ok(Sse::new(stream).keep_alive(KeepAlive::default()))
}

/// 停下正在生成的回答；没有在生成时什么也不做。
pub async fn stop(
    State(s): State<AppState>,
    u: CurrentUser,
    Path(id): Path<i64>,
) -> AppResult<StatusCode> {
    chat::owned(&s, &u, id).await?;
    s.replies.stop(id).await;
    Ok(StatusCode::NO_CONTENT)
}

/// 处理回答里的确认卡片。
pub async fn card(
    State(s): State<AppState>,
    u: CurrentUser,
    Path((id, index)): Path<(i64, usize)>,
    Json(a): Json<api::CardAction>,
) -> AppResult<Json<api::Message>> {
    Ok(Json(chat_tools::act(&s, &u, id, index, &a).await?))
}

#[derive(Deserialize)]
pub struct UsageQuery {
    limit: Option<u64>,
}

pub async fn usage(
    State(s): State<AppState>,
    u: CurrentUser,
    Query(q): Query<UsageQuery>,
) -> AppResult<Json<api::UsageSummary>> {
    Ok(Json(
        quota::summary(&s, u.user.id, q.limit.unwrap_or(50)).await?,
    ))
}

#[derive(serde::Serialize)]
pub struct Redeemed {
    amount: i64,
    balance: i64,
}

pub async fn redeem(
    State(s): State<AppState>,
    u: CurrentUser,
    Json(req): Json<api::RedeemRequest>,
) -> AppResult<Json<Redeemed>> {
    let amount = quota::redeem(&s, &u, &req.code).await?;
    Ok(Json(Redeemed {
        amount,
        balance: quota::balance(&s.db.write, u.user.id).await?,
    }))
}

pub async fn own_key(
    State(s): State<AppState>,
    u: CurrentUser,
) -> AppResult<Json<Option<api::OwnKey>>> {
    Ok(Json(providers::own_key(&s, &u).await?))
}

pub async fn save_own_key(
    State(s): State<AppState>,
    u: CurrentUser,
    Json(req): Json<api::OwnKeyInput>,
) -> AppResult<Json<api::OwnKey>> {
    Ok(Json(providers::save_own_key(&s, &u, &req).await?))
}

pub async fn delete_own_key(State(s): State<AppState>, u: CurrentUser) -> AppResult<StatusCode> {
    providers::delete_own_key(&s, &u).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn probe_own_key(
    State(s): State<AppState>,
    u: CurrentUser,
) -> AppResult<Json<api::ProbeResult>> {
    Ok(Json(providers::probe_own_key(&s, &u).await?))
}
