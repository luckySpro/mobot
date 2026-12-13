//! 路由表。所有写接口只收 JSON；带 Origin 的跨站写请求直接拒绝。

mod admin;
mod me;
mod public;

use crate::AppState;
use crate::error::AppError;
use axum::Router;
use axum::extract::Request;
use axum::http::{HeaderValue, Method, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use tower_http::limit::RequestBodyLimitLayer;
use tower_http::set_header::SetResponseHeaderLayer;
use tower_http::trace::TraceLayer;

pub fn app(state: AppState) -> Router {
    let api = Router::new()
        .route("/health", get(public::health))
        .route("/version", get(public::version))
        .route("/auth/login", post(public::login))
        .route("/auth/logout", post(me::logout))
        .route("/me", get(me::me))
        .route("/me/devices", get(me::devices))
        .route("/me/devices/{id}", axum::routing::delete(me::revoke_device))
        .route(
            "/admin/users",
            get(admin::list_users).post(admin::create_user),
        )
        .route(
            "/admin/users/{id}",
            axum::routing::patch(admin::update_user),
        )
        .route(
            "/admin/settings",
            get(admin::list_settings).put(admin::update_settings),
        )
        .route("/admin/settings/audit", get(admin::settings_audit))
        .route(
            "/admin/settings/audit/{id}/rollback",
            post(admin::rollback_setting),
        )
        .route("/admin/settings/export", get(admin::export_settings))
        .route("/admin/settings/import", put(admin::import_settings))
        .fallback(|| async { AppError::NotFound });

    Router::new()
        .nest("/api", api)
        .fallback(crate::web::serve)
        .layer(middleware::from_fn(same_origin_writes))
        .layer(RequestBodyLimitLayer::new(1024 * 1024))
        .layer(SetResponseHeaderLayer::overriding(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::REFERRER_POLICY,
            HeaderValue::from_static("same-origin"),
        ))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

/// 写请求若带 Origin，必须与 Host 一致（同源）。没有 Origin 的请求（命令行、原生客户端）放行，
/// 它们仍需 Bearer 令牌。
async fn same_origin_writes(req: Request, next: Next) -> Response {
    let write = !matches!(*req.method(), Method::GET | Method::HEAD | Method::OPTIONS);
    if write
        && let Some(origin) = req
            .headers()
            .get(header::ORIGIN)
            .and_then(|v| v.to_str().ok())
    {
        let host = req
            .headers()
            .get(header::HOST)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default();
        let origin_host = origin.split_once("://").map(|(_, h)| h).unwrap_or(origin);
        if origin_host != host {
            return AppError::Forbidden.into_response();
        }
    }
    next.run(req).await
}
