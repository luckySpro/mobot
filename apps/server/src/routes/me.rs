use crate::auth::CurrentUser;
use crate::error::AppResult;
use crate::{AppState, users};
use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use mobot_api_types as api;

pub async fn me(u: CurrentUser) -> Json<api::User> {
    Json(users::to_dto(&u.user))
}

pub async fn logout(State(state): State<AppState>, u: CurrentUser) -> AppResult<StatusCode> {
    users::revoke_device(&state, &u, u.token_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn devices(
    State(state): State<AppState>,
    u: CurrentUser,
) -> AppResult<Json<Vec<api::Device>>> {
    Ok(Json(users::devices(&state, &u).await?))
}

pub async fn revoke_device(
    State(state): State<AppState>,
    u: CurrentUser,
    Path(id): Path<i64>,
) -> AppResult<StatusCode> {
    users::revoke_device(&state, &u, id).await?;
    Ok(StatusCode::NO_CONTENT)
}
