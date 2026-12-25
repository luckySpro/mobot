//! 路由表。所有写接口只收 JSON；带 Origin 的跨站写请求直接拒绝。

mod admin;
mod chat;
mod me;
mod public;
mod work;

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
        .route(
            "/assistants",
            get(chat::assistants).post(chat::create_assistant),
        )
        .route(
            "/assistants/{id}",
            put(chat::update_assistant).delete(chat::delete_assistant),
        )
        .route("/assistants/{id}/open", post(chat::open_assistant))
        .route(
            "/assistants/{id}/memories",
            get(chat::memories).post(chat::add_memory),
        )
        .route(
            "/memories/{id}",
            put(chat::update_memory).delete(chat::delete_memory),
        )
        .route("/me/digest", post(work::enable_digest))
        .route("/search", get(chat::search))
        .route("/conversations", get(chat::list).post(chat::create))
        .route("/conversations/{id}", get(chat::get).delete(chat::delete))
        .route(
            "/conversations/{id}/messages",
            get(chat::messages).post(chat::send),
        )
        .route("/conversations/{id}/stop", post(chat::stop))
        .route("/messages/{id}/cards/{index}", post(chat::card))
        .route("/me/usage", get(chat::usage))
        .route("/me/redeem", post(chat::redeem))
        .route(
            "/me/key",
            get(chat::own_key)
                .put(chat::save_own_key)
                .delete(chat::delete_own_key),
        )
        .route("/me/key/probe", post(chat::probe_own_key))
        .route(
            "/admin/providers",
            get(admin::list_providers).post(admin::create_provider),
        )
        .route(
            "/admin/providers/{id}",
            put(admin::update_provider).delete(admin::delete_provider),
        )
        .route("/admin/models", post(admin::create_model))
        .route(
            "/admin/models/{id}",
            put(admin::update_model).delete(admin::delete_model),
        )
        .route("/admin/models/{id}/probe", post(admin::probe_model))
        .route("/admin/quotas", get(admin::user_quotas))
        .route("/admin/users/{id}/usage", get(admin::user_usage))
        .route("/admin/users/{id}/quota", post(admin::adjust_quota))
        .route(
            "/admin/redeem-codes",
            get(admin::list_codes).post(admin::create_codes),
        )
        .route("/tasks", get(work::list_tasks).post(work::create_task))
        .route(
            "/tasks/{id}",
            get(work::get_task)
                .put(work::update_task)
                .delete(work::delete_task),
        )
        .route("/tasks/{id}/run", post(work::run_task))
        .route("/runs", get(work::list_runs))
        .route("/approvals", get(work::list_approvals))
        .route("/push", get(work::push_info))
        .route("/push/subscribe", post(work::push_subscribe))
        .route("/push/unsubscribe", post(work::push_unsubscribe))
        .route("/push/test", post(work::push_test))
        .route("/approvals/count", get(work::approval_count))
        .route("/approvals/{id}/approve", post(work::approve))
        .route("/approvals/{id}/reject", post(work::reject))
        .route("/discover", get(work::discover))
        .route("/shares", post(work::publish))
        .route(
            "/shares/{id}",
            get(work::get_share)
                .put(work::update_share)
                .delete(work::unpublish),
        )
        .route("/shares/{id}/subscribe", post(work::subscribe))
        .route("/shares/{id}/copy", post(work::copy_share))
        .route("/shares/{id}/accept", post(work::accept_share))
        .route("/posts", post(work::publish_post))
        .route("/posts/draft", post(work::draft_post))
        .route(
            "/posts/{id}",
            get(work::get_post)
                .put(work::update_post)
                .delete(work::remove_post),
        )
        .route(
            "/posts/{id}/save",
            post(work::save_post).delete(work::unsave_post),
        )
        .route("/admin/posts/{id}", put(work::admin_post))
        .route("/admin/shares/{id}", put(work::admin_share))
        .route("/skills", get(work::list_skills).post(work::import_skill))
        .route(
            "/skills/{id}",
            put(work::update_skill).delete(work::delete_skill),
        )
        .route(
            "/credentials",
            get(work::list_credentials).post(work::create_credential),
        )
        .route(
            "/credentials/{id}",
            put(work::update_credential).delete(work::delete_credential),
        )
        .route("/egress-log", get(work::egress_log))
        .route("/admin/usage-overview", get(work::usage_overview))
        .route("/models", get(work::model_options))
        .route("/runs/{id}/revise", post(work::revise_run))
        .route("/runs/{id}/restore", post(work::restore_run))
        .route("/skills/{id}/trial", post(work::trial_skill))
        .route("/skills/replay", post(work::replay_skill))
        .route("/conversations/{id}/distill", post(work::distill))
        .route(
            "/admin/site-policies",
            get(work::list_policies).post(work::create_policy),
        )
        .route(
            "/admin/site-policies/{id}",
            put(work::update_policy).delete(work::delete_policy),
        )
        .route("/admin/sandbox/check", post(work::sandbox_check))
        .fallback(|| async { AppError::NotFound });

    Router::new()
        .nest("/api", api)
        .fallback(crate::web::serve)
        .layer(middleware::from_fn(same_origin_writes))
        .layer(RequestBodyLimitLayer::new(5 * 1024 * 1024))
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
