//! 接口级测试：在临时目录里起一份真实的 SQLite，按 HTTP 请求走完整路由。

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use mobot_core::user::Role;
use mobot_server::{AppState, Config, app, users};
use serde_json::{Value, json};
use tower::ServiceExt;

struct T {
    app: Router,
    state: AppState,
    _dir: tempfile::TempDir,
}

async fn setup() -> T {
    let dir = tempfile::tempdir().expect("tempdir");
    let state = AppState::open(&Config {
        data_dir: dir.path().to_path_buf(),
    })
    .await
    .expect("open");
    users::create(
        &state,
        None,
        "admin",
        Some("管理员"),
        "admin-pass-123",
        Role::Admin,
    )
    .await
    .expect("admin");
    T {
        app: app(state.clone()),
        state,
        _dir: dir,
    }
}

impl T {
    async fn call(
        &self,
        method: &str,
        uri: &str,
        token: Option<&str>,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let mut b = Request::builder()
            .method(method)
            .uri(uri)
            .header(header::HOST, "mobot.test");
        if let Some(t) = token {
            b = b.header(header::AUTHORIZATION, format!("Bearer {t}"));
        }
        let req = match body {
            Some(v) => b
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(v.to_string())),
            None => b.body(Body::empty()),
        }
        .expect("request");
        let res = self.app.clone().oneshot(req).await.expect("response");
        let status = res.status();
        let bytes = res.into_body().collect().await.expect("body").to_bytes();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    async fn login(&self, user: &str, pw: &str) -> String {
        let (s, v) = self
            .call(
                "POST",
                "/api/auth/login",
                None,
                Some(json!({"username": user, "password": pw, "remember": true})),
            )
            .await;
        assert_eq!(s, StatusCode::OK, "{v}");
        v["token"].as_str().expect("token").to_string()
    }
}

#[tokio::test]
async fn health_version_and_static() {
    let t = setup().await;
    assert_eq!(
        t.call("GET", "/api/health", None, None).await.0,
        StatusCode::OK
    );
    let (s, v) = t.call("GET", "/api/version", None, None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["min_client_version"], "0.1.0");
    assert_eq!(v["api_version"], 1);
    assert_eq!(
        t.call("GET", "/api/nope", None, None).await.0,
        StatusCode::NOT_FOUND
    );
    // 前端路由回到 index.html
    let req = Request::get("/chat/123").body(Body::empty()).expect("req");
    let res = t.app.clone().oneshot(req).await.expect("res");
    assert_eq!(res.status(), StatusCode::OK);
}

#[tokio::test]
async fn login_logout_and_errors() {
    let t = setup().await;
    let (s, v) = t
        .call(
            "POST",
            "/api/auth/login",
            None,
            Some(json!({"username": "admin", "password": "wrong-pass"})),
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(v["code"], "bad_request");
    let (s, _) = t
        .call(
            "POST",
            "/api/auth/login",
            None,
            Some(json!({"username": "ghost", "password": "whatever-123"})),
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    let tok = t.login("ADMIN", "admin-pass-123").await;
    let (s, v) = t.call("GET", "/api/me", Some(&tok), None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["username"], "admin");
    assert_eq!(v["role"], "admin");

    assert_eq!(
        t.call("GET", "/api/me", Some("mb_forged"), None).await.0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        t.call("GET", "/api/me", None, None).await.0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        t.call("POST", "/api/auth/logout", Some(&tok), None).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        t.call("GET", "/api/me", Some(&tok), None).await.0,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn login_lockout_after_repeated_failures() {
    let t = setup().await;
    for _ in 0..10 {
        t.call(
            "POST",
            "/api/auth/login",
            None,
            Some(json!({"username": "admin", "password": "bad-bad-bad"})),
        )
        .await;
    }
    let (s, v) = t
        .call(
            "POST",
            "/api/auth/login",
            None,
            Some(json!({"username": "admin", "password": "admin-pass-123"})),
        )
        .await;
    assert_eq!(s, StatusCode::TOO_MANY_REQUESTS, "{v}");
}

#[tokio::test]
async fn admin_creates_member_and_member_is_isolated() {
    let t = setup().await;
    let admin = t.login("admin", "admin-pass-123").await;

    let (s, v) = t
        .call(
            "POST",
            "/api/admin/users",
            Some(&admin),
            Some(json!({"username": "alice", "password": "alice-pass-1", "role": "member"})),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let alice_id = v["id"].as_i64().expect("id");
    let (s, _) = t
        .call(
            "POST",
            "/api/admin/users",
            Some(&admin),
            Some(json!({"username": "alice", "password": "alice-pass-1", "role": "member"})),
        )
        .await;
    assert_eq!(s, StatusCode::CONFLICT);
    let (s, v) = t
        .call(
            "POST",
            "/api/admin/users",
            Some(&admin),
            Some(json!({"username": "bob", "password": "short", "role": "member"})),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(v["details"][0]["field"], "password");

    let alice = t.login("alice", "alice-pass-1").await;
    // 成员不能进管理接口
    assert_eq!(
        t.call("GET", "/api/admin/settings", Some(&alice), None)
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        t.call("GET", "/api/admin/users", Some(&alice), None)
            .await
            .0,
        StatusCode::FORBIDDEN
    );

    // 设备列表只含自己的；注销别人的设备视为不存在
    let (_, mine) = t.call("GET", "/api/me/devices", Some(&alice), None).await;
    assert_eq!(mine.as_array().expect("arr").len(), 1);
    assert_eq!(mine[0]["current"], true);
    let (_, admin_devs) = t.call("GET", "/api/me/devices", Some(&admin), None).await;
    let admin_dev = admin_devs[0]["id"].as_i64().expect("id");
    let (s, _) = t
        .call(
            "DELETE",
            &format!("/api/me/devices/{admin_dev}"),
            Some(&alice),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert_eq!(
        t.call("GET", "/api/me", Some(&admin), None).await.0,
        StatusCode::OK
    );

    // 停用后立即失效
    let (s, _) = t
        .call(
            "PATCH",
            &format!("/api/admin/users/{alice_id}"),
            Some(&admin),
            Some(json!({"disabled": true})),
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        t.call("GET", "/api/me", Some(&alice), None).await.0,
        StatusCode::UNAUTHORIZED
    );

    // 管理员不能停用自己
    let (_, me) = t.call("GET", "/api/me", Some(&admin), None).await;
    let (s, _) = t
        .call(
            "PATCH",
            &format!("/api/admin/users/{}", me["id"]),
            Some(&admin),
            Some(json!({"disabled": true})),
        )
        .await;
    assert_eq!(s, StatusCode::CONFLICT);
}

fn item<'a>(cats: &'a Value, key: &str) -> &'a Value {
    cats.as_array()
        .expect("cats")
        .iter()
        .flat_map(|c| c["items"].as_array().expect("items"))
        .find(|i| i["key"] == key)
        .expect("item")
}

#[tokio::test]
async fn settings_validate_audit_rollback() {
    let t = setup().await;
    let admin = t.login("admin", "admin-pass-123").await;

    let (s, cats) = t
        .call("GET", "/api/admin/settings", Some(&admin), None)
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(cats.as_array().expect("arr").len(), 7);
    assert_eq!(item(&cats, "quota.signup_grant")["value"], 1_000_000);
    assert_eq!(item(&cats, "quota.signup_grant")["is_default"], true);

    // 一项非法，整批都不写
    let (s, v) = t
        .call(
            "PUT",
            "/api/admin/settings",
            Some(&admin),
            Some(json!({"changes": [{"key": "quota.warn_ratio", "value": 10}, {"key": "quota.overdraft_tokens", "value": -5}]})),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(v["details"][0]["field"], "quota.overdraft_tokens");
    let (_, cats) = t
        .call("GET", "/api/admin/settings", Some(&admin), None)
        .await;
    assert_eq!(item(&cats, "quota.warn_ratio")["value"], 20);

    let (s, v) = t
        .call("PUT", "/api/admin/settings", Some(&admin), Some(json!({"changes": [{"key": "quota.warn_ratio", "value": 10}, {"key": "client.min_version", "value": "0.2.0"}]})))
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["changed"], 2);
    // 立即生效
    assert_eq!(
        t.call("GET", "/api/version", None, None).await.1["min_client_version"],
        "0.2.0"
    );
    // 重复提交相同值不记日志
    let (_, v) = t
        .call(
            "PUT",
            "/api/admin/settings",
            Some(&admin),
            Some(json!({"changes": [{"key": "quota.warn_ratio", "value": 10}]})),
        )
        .await;
    assert_eq!(v["changed"], 0);

    let (_, log) = t
        .call(
            "GET",
            "/api/admin/settings/audit?key=quota.warn_ratio",
            Some(&admin),
            None,
        )
        .await;
    let entry = &log[0];
    assert_eq!(entry["old_value"], 20);
    assert_eq!(entry["new_value"], 10);
    assert_eq!(entry["actor"], "admin");

    // 回滚
    let (s, v) = t
        .call(
            "POST",
            &format!("/api/admin/settings/audit/{}/rollback", entry["id"]),
            Some(&admin),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let (_, cats) = t
        .call("GET", "/api/admin/settings", Some(&admin), None)
        .await;
    assert_eq!(item(&cats, "quota.warn_ratio")["value"], 20);
    assert_eq!(item(&cats, "quota.warn_ratio")["is_default"], true);
    let (_, log) = t
        .call(
            "GET",
            "/api/admin/settings/audit?key=quota.warn_ratio",
            Some(&admin),
            None,
        )
        .await;
    assert_eq!(log[0]["rollback_of"], entry["id"]);

    // null = 恢复默认
    t.call(
        "PUT",
        "/api/admin/settings",
        Some(&admin),
        Some(json!({"changes": [{"key": "client.min_version", "value": null}]})),
    )
    .await;
    assert_eq!(
        t.call("GET", "/api/version", None, None).await.1["min_client_version"],
        "0.1.0"
    );
}

#[tokio::test]
async fn secret_settings_are_encrypted_and_masked() {
    let t = setup().await;
    let admin = t.login("admin", "admin-pass-123").await;
    let (s, _) = t
        .call(
            "PUT",
            "/api/admin/settings",
            Some(&admin),
            Some(json!({"changes": [{"key": "notify.im_secret", "value": "s3cr3t-value"}]})),
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    let (_, cats) = t
        .call("GET", "/api/admin/settings", Some(&admin), None)
        .await;
    assert_eq!(item(&cats, "notify.im_secret")["value"], "********");
    // 原样提交掩码 = 不改
    let (_, v) = t
        .call(
            "PUT",
            "/api/admin/settings",
            Some(&admin),
            Some(json!({"changes": [{"key": "notify.im_secret", "value": "********"}]})),
        )
        .await;
    assert_eq!(v["changed"], 0);
    // 服务内部读到明文，数据库里是密文
    assert_eq!(
        mobot_server::settings::get_string(&t.state, "notify.im_secret")
            .await
            .expect("get"),
        "s3cr3t-value"
    );
    use sea_orm::EntityTrait;
    let row = mobot_storage::entity::setting::Entity::find_by_id("notify.im_secret".to_string())
        .one(&t.state.db.read)
        .await
        .expect("q")
        .expect("row");
    assert!(row.value.starts_with("enc:v1:") && !row.value.contains("s3cr3t"));
    // 日志与导出都不泄露
    let (_, log) = t
        .call("GET", "/api/admin/settings/audit", Some(&admin), None)
        .await;
    assert!(!log.to_string().contains("s3cr3t"));
    let (_, exp) = t
        .call("GET", "/api/admin/settings/export", Some(&admin), None)
        .await;
    assert!(exp["values"].get("notify.im_secret").is_none());
    // 导入敏感项被拒
    let (s, _) = t
        .call("PUT", "/api/admin/settings/import", Some(&admin), Some(json!({"exported_at": "", "server_version": "", "values": {"notify.im_secret": "x"}})))
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn export_import_roundtrip() {
    let t = setup().await;
    let admin = t.login("admin", "admin-pass-123").await;
    t.call(
        "PUT",
        "/api/admin/settings",
        Some(&admin),
        Some(json!({"changes": [{"key": "quota.signup_grant", "value": 500000}]})),
    )
    .await;
    let (_, exp) = t
        .call("GET", "/api/admin/settings/export", Some(&admin), None)
        .await;
    assert_eq!(exp["values"]["quota.signup_grant"], 500000);
    t.call(
        "PUT",
        "/api/admin/settings",
        Some(&admin),
        Some(json!({"changes": [{"key": "quota.signup_grant", "value": null}]})),
    )
    .await;
    let (s, v) = t
        .call("PUT", "/api/admin/settings/import", Some(&admin), Some(exp))
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(
        mobot_server::settings::get_i64(&t.state, "quota.signup_grant")
            .await
            .expect("get"),
        500000
    );
}

#[tokio::test]
async fn cross_origin_writes_are_rejected() {
    let t = setup().await;
    let req = Request::post("/api/auth/login")
        .header(header::HOST, "mobot.test")
        .header(header::ORIGIN, "https://evil.example")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({"username": "admin", "password": "admin-pass-123"}).to_string(),
        ))
        .expect("req");
    assert_eq!(
        t.app.clone().oneshot(req).await.expect("res").status(),
        StatusCode::FORBIDDEN
    );
    let req = Request::post("/api/auth/login")
        .header(header::HOST, "mobot.test")
        .header(header::ORIGIN, "https://mobot.test")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({"username": "admin", "password": "admin-pass-123"}).to_string(),
        ))
        .expect("req");
    assert_eq!(
        t.app.clone().oneshot(req).await.expect("res").status(),
        StatusCode::OK
    );
}

#[tokio::test]
async fn data_survives_restart() {
    let dir = tempfile::tempdir().expect("tempdir");
    {
        let s = AppState::open(&Config {
            data_dir: dir.path().to_path_buf(),
        })
        .await
        .expect("open");
        users::create(&s, None, "admin", None, "admin-pass-123", Role::Admin)
            .await
            .expect("admin");
    }
    let s = AppState::open(&Config {
        data_dir: dir.path().to_path_buf(),
    })
    .await
    .expect("reopen");
    assert_eq!(users::list(&s).await.expect("list").len(), 1);
    assert!(dir.path().join("master.key").exists());
}
