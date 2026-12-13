use crate::auth::AdminUser;
use crate::error::AppResult;
use crate::{AppState, settings, users};
use axum::Json;
use axum::extract::{Path, Query, State};
use mobot_api_types as api;
use serde::Deserialize;

pub async fn list_users(
    State(state): State<AppState>,
    _a: AdminUser,
) -> AppResult<Json<Vec<api::User>>> {
    Ok(Json(users::list(&state).await?))
}

pub async fn create_user(
    State(state): State<AppState>,
    AdminUser(a): AdminUser,
    Json(req): Json<api::CreateUserRequest>,
) -> AppResult<(axum::http::StatusCode, Json<api::User>)> {
    let u = users::create(
        &state,
        Some(&a),
        &req.username,
        req.display_name.as_deref(),
        &req.password,
        users::role_core(req.role),
    )
    .await?;
    Ok((axum::http::StatusCode::CREATED, Json(users::to_dto(&u))))
}

pub async fn update_user(
    State(state): State<AppState>,
    AdminUser(a): AdminUser,
    Path(id): Path<i64>,
    Json(req): Json<api::UpdateUserRequest>,
) -> AppResult<Json<api::User>> {
    Ok(Json(users::update(&state, &a, id, &req).await?))
}

pub async fn list_settings(
    State(state): State<AppState>,
    _a: AdminUser,
) -> AppResult<Json<Vec<api::SettingCategory>>> {
    Ok(Json(settings::list(&state).await?))
}

#[derive(serde::Serialize)]
pub struct Changed {
    changed: usize,
}

pub async fn update_settings(
    State(state): State<AppState>,
    AdminUser(a): AdminUser,
    Json(req): Json<api::UpdateSettingsRequest>,
) -> AppResult<Json<Changed>> {
    Ok(Json(Changed {
        changed: settings::apply(&state, &a, &req.changes).await?,
    }))
}

#[derive(Deserialize)]
pub struct AuditQuery {
    key: Option<String>,
    limit: Option<u64>,
}

pub async fn settings_audit(
    State(state): State<AppState>,
    _a: AdminUser,
    Query(q): Query<AuditQuery>,
) -> AppResult<Json<Vec<api::SettingAuditEntry>>> {
    Ok(Json(
        settings::audit(&state, q.key.as_deref(), q.limit.unwrap_or(100)).await?,
    ))
}

pub async fn rollback_setting(
    State(state): State<AppState>,
    AdminUser(a): AdminUser,
    Path(id): Path<i64>,
) -> AppResult<Json<Changed>> {
    let changed = settings::rollback(&state, &a, id).await?;
    Ok(Json(Changed {
        changed: usize::from(changed),
    }))
}

pub async fn export_settings(
    State(state): State<AppState>,
    _a: AdminUser,
) -> AppResult<Json<api::SettingsExport>> {
    Ok(Json(settings::export(&state).await?))
}

pub async fn import_settings(
    State(state): State<AppState>,
    AdminUser(a): AdminUser,
    Json(req): Json<api::SettingsExport>,
) -> AppResult<Json<Changed>> {
    Ok(Json(Changed {
        changed: settings::import(&state, &a, &req).await?,
    }))
}

// ---------- 1.1 模型与额度 ----------

pub async fn list_providers(
    State(s): State<AppState>,
    _a: AdminUser,
) -> AppResult<Json<Vec<api::Provider>>> {
    Ok(Json(crate::providers::list(&s).await?))
}

#[derive(serde::Serialize)]
pub struct Created {
    id: i64,
}

pub async fn create_provider(
    State(s): State<AppState>,
    _a: AdminUser,
    Json(req): Json<api::ProviderInput>,
) -> AppResult<(axum::http::StatusCode, Json<Created>)> {
    let id = crate::providers::create_provider(&s, &req).await?;
    Ok((axum::http::StatusCode::CREATED, Json(Created { id })))
}

pub async fn update_provider(
    State(s): State<AppState>,
    _a: AdminUser,
    Path(id): Path<i64>,
    Json(req): Json<api::ProviderInput>,
) -> AppResult<axum::http::StatusCode> {
    crate::providers::update_provider(&s, id, &req).await?;
    Ok(axum::http::StatusCode::NO_CONTENT)
}

pub async fn delete_provider(
    State(s): State<AppState>,
    _a: AdminUser,
    Path(id): Path<i64>,
) -> AppResult<axum::http::StatusCode> {
    crate::providers::delete_provider(&s, id).await?;
    Ok(axum::http::StatusCode::NO_CONTENT)
}

pub async fn create_model(
    State(s): State<AppState>,
    _a: AdminUser,
    Json(req): Json<api::ModelInput>,
) -> AppResult<(axum::http::StatusCode, Json<Created>)> {
    let id = crate::providers::save_model(&s, None, &req).await?;
    Ok((axum::http::StatusCode::CREATED, Json(Created { id })))
}

pub async fn update_model(
    State(s): State<AppState>,
    _a: AdminUser,
    Path(id): Path<i64>,
    Json(req): Json<api::ModelInput>,
) -> AppResult<axum::http::StatusCode> {
    crate::providers::save_model(&s, Some(id), &req).await?;
    Ok(axum::http::StatusCode::NO_CONTENT)
}

pub async fn delete_model(
    State(s): State<AppState>,
    _a: AdminUser,
    Path(id): Path<i64>,
) -> AppResult<axum::http::StatusCode> {
    crate::providers::delete_model(&s, id).await?;
    Ok(axum::http::StatusCode::NO_CONTENT)
}

pub async fn probe_model(
    State(s): State<AppState>,
    _a: AdminUser,
    Path(id): Path<i64>,
) -> AppResult<Json<api::ProbeResult>> {
    Ok(Json(crate::providers::probe_model(&s, id).await?))
}

pub async fn user_quotas(
    State(s): State<AppState>,
    _a: AdminUser,
) -> AppResult<Json<Vec<api::UserQuota>>> {
    Ok(Json(crate::quota::user_quotas(&s).await?))
}

pub async fn user_usage(
    State(s): State<AppState>,
    _a: AdminUser,
    Path(id): Path<i64>,
) -> AppResult<Json<api::UsageSummary>> {
    Ok(Json(crate::quota::summary(&s, id, 100).await?))
}

#[derive(serde::Serialize)]
pub struct Balance {
    balance: i64,
}

pub async fn adjust_quota(
    State(s): State<AppState>,
    AdminUser(a): AdminUser,
    Path(id): Path<i64>,
    Json(req): Json<api::AdjustQuotaRequest>,
) -> AppResult<Json<Balance>> {
    let balance = crate::quota::adjust(&s, &a, id, req.amount, req.note.as_deref()).await?;
    Ok(Json(Balance { balance }))
}

pub async fn list_codes(
    State(s): State<AppState>,
    _a: AdminUser,
) -> AppResult<Json<Vec<api::RedeemCode>>> {
    Ok(Json(crate::quota::list_codes(&s).await?))
}

pub async fn create_codes(
    State(s): State<AppState>,
    AdminUser(a): AdminUser,
    Json(req): Json<api::CreateRedeemCodesRequest>,
) -> AppResult<(axum::http::StatusCode, Json<Vec<api::RedeemCode>>)> {
    Ok((
        axum::http::StatusCode::CREATED,
        Json(crate::quota::create_codes(&s, &a, &req).await?),
    ))
}
