//! 统一错误：稳定的 `code` + 给人看的 `message`。内部错误只记日志，不把细节返回客户端。

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use mobot_api_types::{ApiError, FieldError};

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("请先登录")]
    Unauthorized,
    #[error("没有权限")]
    Forbidden,
    #[error("找不到对象")]
    NotFound,
    #[error("{0}")]
    BadRequest(String),
    #[error("输入校验未通过")]
    Validation(Vec<FieldError>),
    #[error("{0}")]
    Conflict(String),
    #[error("尝试次数过多，请 {0} 分钟后再试")]
    TooManyAttempts(u64),
    #[error("服务器内部错误")]
    Internal(#[from] anyhow::Error),
}

impl AppError {
    pub fn message(&self) -> String {
        match self {
            AppError::Validation(d) if d.len() == 1 => format!("{}：{}", d[0].field, d[0].message),
            other => other.to_string(),
        }
    }

    fn parts(&self) -> (StatusCode, &'static str) {
        match self {
            AppError::Unauthorized => (StatusCode::UNAUTHORIZED, "unauthorized"),
            AppError::Forbidden => (StatusCode::FORBIDDEN, "forbidden"),
            AppError::NotFound => (StatusCode::NOT_FOUND, "not_found"),
            AppError::BadRequest(_) => (StatusCode::BAD_REQUEST, "bad_request"),
            AppError::Validation(_) => (StatusCode::UNPROCESSABLE_ENTITY, "validation"),
            AppError::Conflict(_) => (StatusCode::CONFLICT, "conflict"),
            AppError::TooManyAttempts(_) => (StatusCode::TOO_MANY_REQUESTS, "too_many_attempts"),
            AppError::Internal(_) => (StatusCode::INTERNAL_SERVER_ERROR, "internal"),
        }
    }
}

impl From<sea_orm::DbErr> for AppError {
    fn from(e: sea_orm::DbErr) -> Self {
        AppError::Internal(e.into())
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        if let AppError::Internal(e) = &self {
            tracing::error!(error = ?e, "内部错误");
        }
        let (status, code) = self.parts();
        let details = match &self {
            AppError::Validation(d) => d.clone(),
            _ => vec![],
        };
        (
            status,
            Json(ApiError {
                code: code.into(),
                message: self.message(),
                details,
            }),
        )
            .into_response()
    }
}

pub type AppResult<T> = Result<T, AppError>;

pub fn field(field: &str, message: impl ToString) -> AppError {
    AppError::Validation(vec![FieldError {
        field: field.into(),
        message: message.to_string(),
    }])
}
