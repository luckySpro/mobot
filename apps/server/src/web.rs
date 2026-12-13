//! 内嵌前端资源：发行构建把 `web/dist` 编进二进制。
//! 没有先构建前端时（例如只跑 Rust 测试），回落到 `static/index.html` 的提示页。

use axum::http::{StatusCode, Uri, header};
use axum::response::{Html, IntoResponse, Response};
use rust_embed::RustEmbed;

#[derive(RustEmbed)]
#[folder = "../../web/dist/"]
#[allow_missing = true]
struct Assets;

const FALLBACK: &str = include_str!("../static/index.html");

pub async fn serve(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    if path.starts_with("api/") {
        return StatusCode::NOT_FOUND.into_response();
    }
    if let Some(file) = Assets::get(path).filter(|_| !path.is_empty()) {
        let mime = file.metadata.mimetype().to_string();
        // Vite 产物文件名带内容哈希，可以长期缓存。
        let cache = if path.starts_with("assets/") {
            "public, max-age=31536000, immutable"
        } else {
            "no-cache"
        };
        return (
            [
                (header::CONTENT_TYPE, mime),
                (header::CACHE_CONTROL, cache.to_string()),
            ],
            file.data,
        )
            .into_response();
    }
    // 单页应用：未知路径回到 index.html。带扩展名的缺失资源直接 404，避免把 HTML 当脚本返回。
    if path.rsplit('/').next().is_some_and(|f| f.contains('.')) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let index = Assets::get("index.html");
    let body = match &index {
        Some(f) => String::from_utf8_lossy(&f.data).into_owned(),
        None => FALLBACK.to_owned(),
    };
    ([(header::CACHE_CONTROL, "no-cache")], Html(body)).into_response()
}
