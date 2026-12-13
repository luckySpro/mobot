use crate::error::AppResult;
use crate::{AppState, settings, users};
use axum::Json;
use axum::extract::State;
use mobot_api_types as api;

pub async fn health(State(state): State<AppState>) -> AppResult<Json<serde_json::Value>> {
    use sea_orm::ConnectionTrait;
    state.db.read.execute_unprepared("SELECT 1").await?;
    Ok(Json(serde_json::json!({ "status": "ok" })))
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
