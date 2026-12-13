//! 用户与设备：管理员建号（D14）、登录、设备令牌管理。

use crate::auth::{self, CurrentUser};
use crate::error::{AppError, AppResult, field};
use crate::{AppState, fmt_time, settings};
use mobot_api_types as api;
use mobot_core::user::{Role, validate_password, validate_username};
use mobot_storage::entity::{device_token, user};
use sea_orm::{ActiveModelTrait, ColumnTrait, EntityTrait, QueryFilter, QueryOrder, Set};

pub fn role_dto(r: Role) -> api::Role {
    match r {
        Role::Admin => api::Role::Admin,
        Role::Member => api::Role::Member,
    }
}

pub fn role_core(r: api::Role) -> Role {
    match r {
        api::Role::Admin => Role::Admin,
        api::Role::Member => Role::Member,
    }
}

pub fn to_dto(u: &user::Model) -> api::User {
    api::User {
        id: u.id,
        username: u.username.clone(),
        display_name: u.display_name.clone(),
        role: role_dto(Role::parse(&u.role).unwrap_or(Role::Member)),
        disabled: u.disabled,
        created_at: fmt_time(u.created_at),
    }
}

async fn min_password_len(state: &AppState) -> AppResult<usize> {
    Ok(settings::get_i64(state, "users.min_password_len")
        .await?
        .max(8) as usize)
}

/// 创建用户。`actor` 为空表示命令行初始化。
pub async fn create(
    state: &AppState,
    actor: Option<&CurrentUser>,
    username: &str,
    display_name: Option<&str>,
    password: &str,
    role: Role,
) -> AppResult<user::Model> {
    let username = username.trim();
    validate_username(username).map_err(|e| field("username", e))?;
    validate_password(password, min_password_len(state).await?)
        .map_err(|e| field("password", e))?;
    if user::Entity::find()
        .filter(user::Column::Username.eq(username))
        .one(&state.db.read)
        .await?
        .is_some()
    {
        return Err(AppError::Conflict(format!("用户名 {username} 已存在")));
    }
    let display = display_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(username);
    if display.chars().count() > 64 {
        return Err(field("display_name", "显示名不能超过 64 字"));
    }
    let now = mobot_storage::now();
    let u = user::ActiveModel {
        username: Set(username.into()),
        display_name: Set(display.into()),
        password_hash: Set(auth::hash_password(password)?),
        role: Set(role.as_str().into()),
        disabled: Set(false),
        created_at: Set(now),
        updated_at: Set(now),
        ..Default::default()
    }
    .insert(&state.db.write)
    .await?;
    crate::quota::grant_signup(state, u.id).await?;
    tracing::info!(user = %u.username, role = role.as_str(), by = actor.map(|a| a.user.username.as_str()).unwrap_or("cli"), "创建用户");
    Ok(u)
}

pub async fn list(state: &AppState) -> AppResult<Vec<api::User>> {
    Ok(user::Entity::find()
        .order_by_asc(user::Column::Id)
        .all(&state.db.read)
        .await?
        .iter()
        .map(to_dto)
        .collect())
}

pub async fn update(
    state: &AppState,
    actor: &CurrentUser,
    id: i64,
    req: &api::UpdateUserRequest,
) -> AppResult<api::User> {
    let u = user::Entity::find_by_id(id)
        .one(&state.db.read)
        .await?
        .ok_or(AppError::NotFound)?;
    let demoting_or_disabling_self = id == actor.user.id
        && (req.disabled == Some(true) || req.role.is_some_and(|r| role_core(r) != Role::Admin));
    if demoting_or_disabling_self {
        return Err(AppError::Conflict(
            "不能停用自己或取消自己的管理员身份".into(),
        ));
    }
    let mut am: user::ActiveModel = u.clone().into();
    if let Some(d) = &req.display_name {
        let d = d.trim();
        if d.is_empty() || d.chars().count() > 64 {
            return Err(field("display_name", "显示名需为 1–64 字"));
        }
        am.display_name = Set(d.into());
    }
    if let Some(r) = req.role {
        am.role = Set(role_core(r).as_str().into());
    }
    if let Some(d) = req.disabled {
        am.disabled = Set(d);
    }
    if let Some(pw) = &req.password {
        validate_password(pw, min_password_len(state).await?).map_err(|e| field("password", e))?;
        am.password_hash = Set(auth::hash_password(pw)?);
    }
    am.updated_at = Set(mobot_storage::now());
    let u = am.update(&state.db.write).await?;
    // 停用或改密后，让该用户所有设备重新登录。
    if req.disabled == Some(true) || req.password.is_some() {
        device_token::Entity::delete_many()
            .filter(device_token::Column::UserId.eq(id))
            .exec(&state.db.write)
            .await?;
    }
    Ok(to_dto(&u))
}

pub async fn login(state: &AppState, req: &api::LoginRequest) -> AppResult<api::LoginResponse> {
    let username = req.username.trim().to_ascii_lowercase();
    state.login_guard.check(&username)?;
    let found = user::Entity::find()
        .filter(user::Column::Username.eq(&username))
        .one(&state.db.read)
        .await?;
    let ok_user = match found {
        Some(u) if auth::verify_password(&req.password, &u.password_hash) && !u.disabled => Some(u),
        Some(_) => None,
        None => {
            auth::dummy_verify(&req.password);
            None
        }
    };
    let Some(u) = ok_user else {
        state.login_guard.fail(&username);
        return Err(AppError::BadRequest("用户名或密码不正确".into()));
    };
    state.login_guard.success(&username);
    let days = if req.remember {
        settings::get_i64(state, "users.device_token_days")
            .await?
            .clamp(1, 365)
    } else {
        1
    };
    let now = mobot_storage::now();
    let expires = now + time::Duration::days(days);
    let (plain, digest) = auth::new_token();
    let name = req
        .device_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("未命名设备");
    device_token::ActiveModel {
        user_id: Set(u.id),
        token_hash: Set(digest),
        name: Set(name.chars().take(64).collect()),
        created_at: Set(now),
        expires_at: Set(expires),
        last_used_at: Set(Some(now)),
        ..Default::default()
    }
    .insert(&state.db.write)
    .await?;
    Ok(api::LoginResponse {
        token: plain,
        expires_at: fmt_time(expires),
        user: to_dto(&u),
    })
}

/// 当前用户的设备列表——只查自己的 user_id。
pub async fn devices(state: &AppState, me: &CurrentUser) -> AppResult<Vec<api::Device>> {
    Ok(device_token::Entity::find()
        .filter(device_token::Column::UserId.eq(me.user.id))
        .filter(device_token::Column::ExpiresAt.gt(mobot_storage::now()))
        .order_by_desc(device_token::Column::Id)
        .all(&state.db.read)
        .await?
        .into_iter()
        .map(|t| api::Device {
            id: t.id,
            name: t.name,
            created_at: fmt_time(t.created_at),
            expires_at: fmt_time(t.expires_at),
            last_used_at: t.last_used_at.map(fmt_time),
            current: t.id == me.token_id,
        })
        .collect())
}

/// 注销自己的某台设备。别人的设备 id 一律当作不存在。
pub async fn revoke_device(state: &AppState, me: &CurrentUser, id: i64) -> AppResult<()> {
    let res = device_token::Entity::delete_many()
        .filter(device_token::Column::Id.eq(id))
        .filter(device_token::Column::UserId.eq(me.user.id))
        .exec(&state.db.write)
        .await?;
    if res.rows_affected == 0 {
        return Err(AppError::NotFound);
    }
    Ok(())
}
