use crate::error::AppResult;
use crate::{AppState, settings, users};
use axum::Json;
use axum::extract::State;
use mobot_api_types as api;

/// 健康检查：数据库可用、调度器心跳、积压任务数。外部监控（见 deploy/heartbeat.sh）据此告警。
pub async fn health(State(state): State<AppState>) -> AppResult<Json<api::Health>> {
    use sea_orm::ConnectionTrait;
    state.db.read.execute_unprepared("SELECT 1").await?;
    let age = crate::tasks::heartbeat_age(&state);
    let minutes = crate::settings::get_i64(&state, "notify.overdue_minutes").await?;
    let overdue = crate::tasks::overdue(&state, minutes).await?;
    let ok = age.is_none_or(|a| a <= 120) && overdue == 0;
    Ok(Json(api::Health {
        status: if ok { "ok".into() } else { "degraded".into() },
        scheduler_age_secs: age,
        overdue_tasks: overdue,
    }))
}

pub async fn version(State(state): State<AppState>) -> AppResult<Json<api::VersionInfo>> {
    Ok(Json(api::VersionInfo {
        server_version: env!("CARGO_PKG_VERSION").into(),
        api_version: 1,
        min_client_version: settings::get_string(&state, "client.min_version").await?,
    }))
}

pub async fn login(
    State(state): State<AppState>,
    Json(req): Json<api::LoginRequest>,
) -> AppResult<Json<api::LoginResponse>> {
    Ok(Json(users::login(&state, &req).await?))
}
