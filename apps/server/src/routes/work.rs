//! 1.2–1.4 的接口：定时任务、结果库、共享能力、技能、凭证、联网记录、用量总览。

use crate::auth::{AdminUser, CurrentUser};
use crate::error::AppResult;
use crate::{AppState, egress, posts, quota, shares, skills, tasks};
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use mobot_api_types as api;
use serde::Deserialize;

type S = State<AppState>;

pub async fn list_tasks(State(s): S, u: CurrentUser) -> AppResult<Json<Vec<api::Task>>> {
    Ok(Json(tasks::list(&s, &u).await?))
}

pub async fn create_task(
    State(s): S,
    u: CurrentUser,
    Json(i): Json<api::TaskInput>,
) -> AppResult<(StatusCode, Json<api::Task>)> {
    Ok((StatusCode::CREATED, Json(tasks::create(&s, &u, &i).await?)))
}

pub async fn get_task(
    State(s): S,
    u: CurrentUser,
    Path(id): Path<i64>,
) -> AppResult<Json<api::Task>> {
    Ok(Json(tasks::get(&s, &u, id).await?))
}

pub async fn update_task(
    State(s): S,
    u: CurrentUser,
    Path(id): Path<i64>,
    Json(i): Json<api::TaskInput>,
) -> AppResult<Json<api::Task>> {
    Ok(Json(tasks::update(&s, &u, id, &i).await?))
}

pub async fn delete_task(
    State(s): S,
    u: CurrentUser,
    Path(id): Path<i64>,
) -> AppResult<StatusCode> {
    tasks::delete(&s, &u, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn run_task(
    State(s): S,
    u: CurrentUser,
    Path(id): Path<i64>,
    Json(i): Json<api::RunNowRequest>,
) -> AppResult<StatusCode> {
    tasks::run_now(&s, &u, id, i.model_id).await?;
    Ok(StatusCode::ACCEPTED)
}

#[derive(Deserialize)]
pub struct RunsQuery {
    task_id: Option<i64>,
    assistant_id: Option<i64>,
    limit: Option<i64>,
}

pub async fn list_runs(
    State(s): S,
    u: CurrentUser,
    Query(q): Query<RunsQuery>,
) -> AppResult<Json<Vec<api::Run>>> {
    Ok(Json(
        tasks::runs(&s, &u, q.task_id, q.assistant_id, q.limit.unwrap_or(100)).await?,
    ))
}

#[derive(Deserialize)]
pub struct DiscoverQuery {
    #[serde(default)]
    q: String,
}

pub async fn discover(
    State(s): S,
    u: CurrentUser,
    Query(q): Query<DiscoverQuery>,
) -> AppResult<Json<api::DiscoverPage>> {
    let q: String = q.q.trim().chars().take(100).collect();
    Ok(Json(shares::discover(&s, &u, &q).await?))
}

pub async fn get_share(
    State(s): S,
    u: CurrentUser,
    Path(id): Path<i64>,
) -> AppResult<Json<api::Share>> {
    Ok(Json(shares::detail(&s, &u, id).await?))
}

pub async fn accept_share(
    State(s): S,
    u: CurrentUser,
    Path(id): Path<i64>,
    Json(i): Json<api::SubscribeInput>,
) -> AppResult<Json<api::Share>> {
    Ok(Json(shares::accept(&s, &u, id, &i).await?))
}

pub async fn draft_post(
    State(s): S,
    u: CurrentUser,
    Json(i): Json<api::PostSource>,
) -> AppResult<Json<api::PostDraft>> {
    Ok(Json(posts::draft(&s, &u, i).await?))
}

pub async fn publish_post(
    State(s): S,
    u: CurrentUser,
    Json(i): Json<api::PostInput>,
) -> AppResult<(StatusCode, Json<api::Post>)> {
    Ok((StatusCode::CREATED, Json(posts::publish(&s, &u, &i).await?)))
}

pub async fn get_post(
    State(s): S,
    u: CurrentUser,
    Path(id): Path<i64>,
) -> AppResult<Json<api::Post>> {
    Ok(Json(posts::get(&s, &u, id).await?))
}

pub async fn update_post(
    State(s): S,
    u: CurrentUser,
    Path(id): Path<i64>,
    Json(i): Json<api::PostInput>,
) -> AppResult<Json<api::Post>> {
    Ok(Json(posts::update(&s, &u, id, &i).await?))
}

pub async fn remove_post(
    State(s): S,
    u: CurrentUser,
    Path(id): Path<i64>,
) -> AppResult<StatusCode> {
    posts::remove(&s, &u, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn save_post(State(s): S, u: CurrentUser, Path(id): Path<i64>) -> AppResult<StatusCode> {
    posts::save(&s, &u, id, true).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn unsave_post(
    State(s): S,
    u: CurrentUser,
    Path(id): Path<i64>,
) -> AppResult<StatusCode> {
    posts::save(&s, &u, id, false).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn admin_post(
    State(s): S,
    AdminUser(a): AdminUser,
    Path(id): Path<i64>,
    Json(i): Json<api::EnabledInput>,
) -> AppResult<Json<api::Post>> {
    Ok(Json(posts::admin_enable(&s, &a, id, i.enabled).await?))
}

pub async fn publish(
    State(s): S,
    u: CurrentUser,
    Json(i): Json<api::ShareInput>,
) -> AppResult<(StatusCode, Json<api::Share>)> {
    Ok((
        StatusCode::CREATED,
        Json(shares::publish(&s, &u, &i).await?),
    ))
}

pub async fn update_share(
    State(s): S,
    u: CurrentUser,
    Path(id): Path<i64>,
    Json(i): Json<api::ShareInput>,
) -> AppResult<Json<api::Share>> {
    Ok(Json(shares::update_mine(&s, &u, id, &i).await?))
}

pub async fn unpublish(State(s): S, u: CurrentUser, Path(id): Path<i64>) -> AppResult<StatusCode> {
    shares::unpublish(&s, &u, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn subscribe(
    State(s): S,
    u: CurrentUser,
    Path(id): Path<i64>,
    body: Option<Json<api::SubscribeInput>>,
) -> AppResult<(StatusCode, Json<api::Conversation>)> {
    let i = body.map(|Json(i)| i).unwrap_or_default();
    Ok((
        StatusCode::CREATED,
        Json(shares::subscribe(&s, &u, id, &i).await?),
    ))
}

pub async fn copy_share(
    State(s): S,
    u: CurrentUser,
    Path(id): Path<i64>,
) -> AppResult<(StatusCode, Json<api::Task>)> {
    Ok((StatusCode::CREATED, Json(shares::copy(&s, &u, id).await?)))
}

pub async fn admin_share(
    State(s): S,
    AdminUser(a): AdminUser,
    Path(id): Path<i64>,
    Json(i): Json<api::ShareAdminInput>,
) -> AppResult<Json<api::Share>> {
    Ok(Json(shares::admin_update(&s, &a, id, &i).await?))
}

pub async fn list_skills(State(s): S, u: CurrentUser) -> AppResult<Json<Vec<api::Skill>>> {
    Ok(Json(skills::list(&s, &u).await?))
}

pub async fn import_skill(
    State(s): S,
    u: CurrentUser,
    Json(i): Json<api::SkillImport>,
) -> AppResult<(StatusCode, Json<api::Skill>)> {
    Ok((StatusCode::CREATED, Json(skills::import(&s, &u, &i).await?)))
}

pub async fn update_skill(
    State(s): S,
    u: CurrentUser,
    Path(id): Path<i64>,
    Json(i): Json<api::SkillUpdate>,
) -> AppResult<Json<api::Skill>> {
    Ok(Json(skills::update(&s, &u, id, &i).await?))
}

pub async fn delete_skill(
    State(s): S,
    u: CurrentUser,
    Path(id): Path<i64>,
) -> AppResult<StatusCode> {
    skills::delete(&s, &u, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn list_credentials(
    State(s): S,
    u: CurrentUser,
) -> AppResult<Json<Vec<api::Credential>>> {
    Ok(Json(egress::list_credentials(&s, &u).await?))
}

pub async fn create_credential(
    State(s): S,
    u: CurrentUser,
    Json(i): Json<api::CredentialInput>,
) -> AppResult<StatusCode> {
    egress::save_credential(&s, &u, None, &i).await?;
    Ok(StatusCode::CREATED)
}

pub async fn update_credential(
    State(s): S,
    u: CurrentUser,
    Path(id): Path<i64>,
    Json(i): Json<api::CredentialInput>,
) -> AppResult<StatusCode> {
    egress::save_credential(&s, &u, Some(id), &i).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn delete_credential(
    State(s): S,
    u: CurrentUser,
    Path(id): Path<i64>,
) -> AppResult<StatusCode> {
    egress::delete_credential(&s, &u, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn egress_log(State(s): S, u: CurrentUser) -> AppResult<Json<Vec<api::EgressEntry>>> {
    Ok(Json(egress::audit_log(&s, &u).await?))
}

#[derive(Deserialize)]
pub struct DaysQuery {
    days: Option<u32>,
}

pub async fn usage_overview(
    State(s): S,
    _a: AdminUser,
    Query(q): Query<DaysQuery>,
) -> AppResult<Json<api::UsageOverview>> {
    Ok(Json(quota::overview(&s, q.days.unwrap_or(30)).await?))
}

pub async fn model_options(State(s): S, _u: CurrentUser) -> AppResult<Json<Vec<api::ModelOption>>> {
    Ok(Json(crate::providers::options(&s).await?))
}

pub async fn revise_run(
    State(s): S,
    u: CurrentUser,
    Path(id): Path<i64>,
    Json(i): Json<api::ReviseRequest>,
) -> AppResult<(StatusCode, Json<api::Run>)> {
    Ok((
        StatusCode::CREATED,
        Json(tasks::revise(&s, &u, id, &i.instruction, i.model_id).await?),
    ))
}

pub async fn restore_run(
    State(s): S,
    u: CurrentUser,
    Path(id): Path<i64>,
) -> AppResult<StatusCode> {
    tasks::restore(&s, &u, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn trial_skill(
    State(s): S,
    u: CurrentUser,
    Path(id): Path<i64>,
    Json(i): Json<api::SkillTrialRequest>,
) -> AppResult<Json<api::SkillTrialResult>> {
    Ok(Json(skills::trial(&s, &u, id, &i.input).await?))
}

pub async fn list_policies(State(s): S, _a: AdminUser) -> AppResult<Json<Vec<api::SitePolicy>>> {
    Ok(Json(egress::list_policies(&s).await?))
}

pub async fn create_policy(
    State(s): S,
    _a: AdminUser,
    Json(i): Json<api::SitePolicyInput>,
) -> AppResult<(StatusCode, Json<api::SitePolicy>)> {
    Ok((
        StatusCode::CREATED,
        Json(egress::save_policy(&s, None, &i).await?),
    ))
}

pub async fn update_policy(
    State(s): S,
    _a: AdminUser,
    Path(id): Path<i64>,
    Json(i): Json<api::SitePolicyInput>,
) -> AppResult<Json<api::SitePolicy>> {
    Ok(Json(egress::save_policy(&s, Some(id), &i).await?))
}

pub async fn delete_policy(
    State(s): S,
    _a: AdminUser,
    Path(id): Path<i64>,
) -> AppResult<StatusCode> {
    egress::delete_policy(&s, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn sandbox_check(State(s): S, _a: AdminUser) -> AppResult<Json<api::SandboxCheck>> {
    Ok(Json(crate::sandbox::check(&s).await))
}

/// 开启小墨的每日摘要。
pub async fn enable_digest(
    State(s): State<AppState>,
    u: CurrentUser,
    Json(r): Json<api::DigestRequest>,
) -> AppResult<Json<api::Task>> {
    Ok(Json(crate::digest::enable(&s, &u, r.timezone).await?))
}

// ---------- 2.1 审批 ----------

#[derive(Deserialize)]
pub struct ApprovalQuery {
    status: Option<String>,
}

pub async fn list_approvals(
    State(s): S,
    u: CurrentUser,
    Query(q): Query<ApprovalQuery>,
) -> AppResult<Json<Vec<api::Approval>>> {
    Ok(Json(
        crate::approvals::list(&s, u.user.id, q.status.as_deref()).await?,
    ))
}

pub async fn approval_count(State(s): S, u: CurrentUser) -> AppResult<Json<api::ApprovalCount>> {
    Ok(Json(api::ApprovalCount {
        pending: crate::approvals::pending_count(&s, u.user.id).await?,
    }))
}

async fn decide(
    s: AppState,
    u: CurrentUser,
    id: i64,
    approve: bool,
) -> AppResult<Json<api::Approval>> {
    let a = crate::approvals::decide(&s, u.user.id, id, approve).await?;
    // 接着跑可能要几分钟，放到后台；页面轮询运行状态即可。
    tokio::spawn(async move {
        if let Err(e) = crate::approvals::apply(&s, id).await {
            tracing::warn!(error = %e, approval = id, "审批后继续执行失败");
        }
    });
    Ok(Json(a))
}

pub async fn approve(
    State(s): S,
    u: CurrentUser,
    Path(id): Path<i64>,
) -> AppResult<Json<api::Approval>> {
    decide(s, u, id, true).await
}

pub async fn reject(
    State(s): S,
    u: CurrentUser,
    Path(id): Path<i64>,
) -> AppResult<Json<api::Approval>> {
    decide(s, u, id, false).await
}

// ---------- 2.1 网页推送 ----------

pub async fn push_info(State(s): S, u: CurrentUser) -> AppResult<Json<api::PushInfo>> {
    let enabled = crate::settings::get_bool(&s, "notify.web_push").await?;
    Ok(Json(api::PushInfo {
        enabled,
        public_key: if enabled {
            crate::push::public_key(&s).await?
        } else {
            String::new()
        },
        devices: crate::push::count(&s, u.user.id).await?,
    }))
}

pub async fn push_subscribe(
    State(s): S,
    u: CurrentUser,
    Json(i): Json<api::PushSubscribeRequest>,
) -> AppResult<StatusCode> {
    crate::push::subscribe(
        &s,
        u.user.id,
        &i.endpoint,
        &i.keys.p256dh,
        &i.keys.auth,
        &i.label,
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn push_unsubscribe(
    State(s): S,
    u: CurrentUser,
    Json(i): Json<api::PushUnsubscribeRequest>,
) -> AppResult<StatusCode> {
    crate::push::unsubscribe(&s, u.user.id, &i.endpoint).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn push_test(State(s): S, u: CurrentUser) -> AppResult<Json<api::PushTestResult>> {
    let n = crate::push::try_send(
        &s,
        u.user.id,
        "mobot 测试通知",
        "能看到这条，说明推送已经通了。",
        "/",
    )
    .await?;
    Ok(Json(api::PushTestResult {
        delivered: n as i64,
    }))
}

// ---------- 2.2 对话沉淀为技能 ----------

pub async fn distill(
    State(s): S,
    u: CurrentUser,
    Path(id): Path<i64>,
    Json(r): Json<api::DistillRequest>,
) -> AppResult<Json<api::SkillDraft>> {
    Ok(Json(skills::distill(&s, &u, id, &r).await?))
}

pub async fn replay_skill(
    State(s): S,
    u: CurrentUser,
    Json(r): Json<api::SkillReplayRequest>,
) -> AppResult<Json<api::SkillTrialResult>> {
    Ok(Json(skills::replay(&s, &u, &r).await?))
}
