//! 1.1：模型调用、额度账本、兑换码。用本机的模拟模型服务，核对账本与 usage 完全一致。

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use axum::routing::post;
use http_body_util::BodyExt;
use mobot_core::user::Role;
use mobot_server::{AppState, Config, app, sql, users};
use serde_json::{Value, json};
use tower::ServiceExt;

struct T {
    app: Router,
    state: AppState,
    mock: String,
    _dir: tempfile::TempDir,
}

const OPENAI_SSE: &str = concat!(
    "data: {\"choices\":[{\"delta\":{\"role\":\"assistant\"}}]}\n\n",
    "data: {\"choices\":[{\"delta\":{\"content\":\"你好\"}}]}\n\n",
    "data: {\"choices\":[{\"delta\":{\"content\":\"世界\"}}]}\n\n",
    "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":12,\"completion_tokens\":4,\"prompt_tokens_details\":{\"cached_tokens\":2}}}\n\n",
    "data: [DONE]\n\n"
);

const ANTHROPIC_SSE: &str = concat!(
    "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":10,\"cache_read_input_tokens\":5,\"cache_creation_input_tokens\":2,\"output_tokens\":1}}}\n\n",
    "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Hi \"}}\n\n",
    "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"there\"}}\n\n",
    "event: message_delta\ndata: {\"type\":\"message_delta\",\"usage\":{\"output_tokens\":7}}\n\n",
    "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n"
);

const NO_USAGE_SSE: &str = concat!(
    "data: {\"choices\":[{\"delta\":{\"content\":\"abcdefgh\"}}]}\n\n",
    "data: [DONE]\n\n"
);

async fn mock_server() -> String {
    let sse = |body: &'static str| {
        move || async move { ([(header::CONTENT_TYPE, "text/event-stream")], body) }
    };
    let router = Router::new()
        .route("/ok/v1/chat/completions", post(sse(OPENAI_SSE)))
        .route("/ok/v1/messages", post(sse(ANTHROPIC_SSE)))
        .route("/nousage/v1/chat/completions", post(sse(NO_USAGE_SSE)))
        .route(
            "/bad/v1/chat/completions",
            post(|| async {
                (
                    StatusCode::UNAUTHORIZED,
                    "{\"error\":{\"message\":\"bad key\"}}",
                )
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move { axum::serve(listener, router).await });
    format!("http://{addr}")
}

async fn setup() -> T {
    let dir = tempfile::tempdir().expect("tempdir");
    let state = AppState::open(&Config {
        data_dir: dir.path().to_path_buf(),
    })
    .await
    .expect("open");
    users::create(&state, None, "admin", None, "admin-pass-123", Role::Admin)
        .await
        .expect("admin");
    users::create(&state, None, "alice", None, "alice-pass-123", Role::Member)
        .await
        .expect("alice");
    users::create(&state, None, "bob", None, "bob-pass-1234", Role::Member)
        .await
        .expect("bob");
    T {
        app: app(state.clone()),
        state,
        mock: mock_server().await,
        _dir: dir,
    }
}

impl T {
    async fn raw(
        &self,
        method: &str,
        uri: &str,
        token: Option<&str>,
        body: Option<Value>,
    ) -> (StatusCode, String) {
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
        (status, String::from_utf8_lossy(&bytes).into_owned())
    }

    async fn call(
        &self,
        method: &str,
        uri: &str,
        token: Option<&str>,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let (s, t) = self.raw(method, uri, token, body).await;
        (s, serde_json::from_str(&t).unwrap_or(Value::Null))
    }

    async fn login(&self, user: &str, pw: &str) -> String {
        let (s, v) = self
            .call(
                "POST",
                "/api/auth/login",
                None,
                Some(json!({"username": user, "password": pw, "remember": false})),
            )
            .await;
        assert_eq!(s, StatusCode::OK, "{v}");
        v["token"].as_str().expect("token").to_string()
    }

    /// 配一个平台厂商 + 默认模型。
    async fn provider(&self, admin: &str, kind: &str, path: &str, multiplier: &str) -> i64 {
        let (s, v) = self
            .call("POST", "/api/admin/providers", Some(admin), Some(json!({
                "name": format!("{kind}-{path}"), "kind": kind,
                "base_url": format!("{}/{path}/v1", self.mock), "api_key": "sk-test", "enabled": true
            })))
            .await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
        let pid = v["id"].as_i64().expect("id");
        let (s, v) = self
            .call(
                "POST",
                "/api/admin/models",
                Some(admin),
                Some(json!({
                    "provider_id": pid, "model": "m-1", "label": "测试模型",
                    "multiplier": multiplier, "enabled": true, "is_default": true
                })),
            )
            .await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
        v["id"].as_i64().expect("id")
    }

    async fn conversation(&self, token: &str) -> i64 {
        let (s, v) = self
            .call("POST", "/api/conversations", Some(token), Some(json!({})))
            .await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
        v["id"].as_i64().expect("id")
    }

    /// 发送并返回 SSE 事件列表 (事件名, 数据)。
    async fn send(&self, token: &str, conv: i64, text: &str) -> (StatusCode, Vec<(String, Value)>) {
        let (s, body) = self
            .raw(
                "POST",
                &format!("/api/conversations/{conv}/messages"),
                Some(token),
                Some(json!({"content": text})),
            )
            .await;
        if s != StatusCode::OK {
            return (
                s,
                vec![(
                    "http".into(),
                    serde_json::from_str(&body).unwrap_or(Value::Null),
                )],
            );
        }
        let mut out = vec![];
        for block in body.split("\n\n") {
            let mut ev = String::new();
            let mut data = String::new();
            for line in block.lines() {
                if let Some(e) = line.strip_prefix("event:") {
                    ev = e.trim().into();
                } else if let Some(d) = line.strip_prefix("data:") {
                    data.push_str(d.trim_start());
                }
            }
            if !ev.is_empty() {
                out.push((ev, serde_json::from_str(&data).unwrap_or(Value::Null)));
            }
        }
        (s, out)
    }

    async fn balance(&self, token: &str) -> i64 {
        let (_, v) = self.call("GET", "/api/me/usage", Some(token), None).await;
        v["balance"].as_i64().expect("balance")
    }
}

fn last(evs: &[(String, Value)]) -> &(String, Value) {
    evs.last().expect("events")
}

#[tokio::test]
async fn signup_grant_follows_setting() {
    let t = setup().await;
    let admin = t.login("admin", "admin-pass-123").await;
    let alice = t.login("alice", "alice-pass-123").await;
    assert_eq!(t.balance(&alice).await, 1_000_000);
    let (s, _) = t
        .call(
            "PUT",
            "/api/admin/settings",
            Some(&admin),
            Some(json!({"changes": [{"key": "quota.signup_grant", "value": 5000}]})),
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    let (s, _) = t.call("POST", "/api/admin/users", Some(&admin), Some(json!({"username": "carol", "display_name": null, "password": "carol-pass-123", "role": "member"}))).await;
    assert_eq!(s, StatusCode::CREATED);
    let carol = t.login("carol", "carol-pass-123").await;
    assert_eq!(t.balance(&carol).await, 5000);
    // 已有账号不受影响
    assert_eq!(t.balance(&alice).await, 1_000_000);
}

#[tokio::test]
async fn openai_chat_charges_exact_usage_times_multiplier() {
    let t = setup().await;
    let admin = t.login("admin", "admin-pass-123").await;
    let alice = t.login("alice", "alice-pass-123").await;
    t.provider(&admin, "openai", "ok", "1.5").await;
    let conv = t.conversation(&alice).await;
    let (s, evs) = t.send(&alice, conv, "介绍一下你自己").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(evs[0].0, "start");
    let text: String = evs
        .iter()
        .filter(|e| e.0 == "delta")
        .map(|e| e.1["text"].as_str().unwrap_or(""))
        .collect();
    assert_eq!(text, "你好世界");
    let (name, done) = last(&evs);
    assert_eq!(name, "done", "{evs:?}");
    // (12 + 4) × 1.5 = 24
    assert_eq!(done["message"]["charged"], 24);
    assert_eq!(done["message"]["input_tokens"], 12);
    assert_eq!(done["message"]["output_tokens"], 4);
    assert_eq!(done["balance"], 1_000_000 - 24);
    assert_eq!(t.balance(&alice).await, 1_000_000 - 24);

    let (_, u) = t.call("GET", "/api/me/usage", Some(&alice), None).await;
    assert_eq!(u["used_24h"], 24);
    let usage = &u["recent"][0];
    assert_eq!(usage["kind"], "usage");
    assert_eq!(usage["delta"], -24);
    assert_eq!(usage["key_source"], "platform");
    assert_eq!(usage["multiplier"], "1.5");
    assert_eq!(usage["estimated"], false);

    // 消息与会话标题已保存
    let (_, msgs) = t
        .call(
            "GET",
            &format!("/api/conversations/{conv}/messages"),
            Some(&alice),
            None,
        )
        .await;
    assert_eq!(msgs.as_array().map(Vec::len), Some(2));
    assert_eq!(msgs[1]["content"], "你好世界");
    assert_eq!(msgs[1]["status"], "done");
    let (_, convs) = t
        .call("GET", "/api/conversations", Some(&alice), None)
        .await;
    assert_eq!(convs[0]["title"], "介绍一下你自己");
    assert_eq!(convs[0]["last_message"], "你好世界");
}

#[tokio::test]
async fn anthropic_counts_cache_tokens_as_input() {
    let t = setup().await;
    let admin = t.login("admin", "admin-pass-123").await;
    let alice = t.login("alice", "alice-pass-123").await;
    t.provider(&admin, "anthropic", "ok", "1").await;
    let conv = t.conversation(&alice).await;
    let (_, evs) = t.send(&alice, conv, "hi").await;
    let (name, done) = last(&evs);
    assert_eq!(name, "done", "{evs:?}");
    assert_eq!(done["message"]["content"], "Hi there");
    // 10 + 5（缓存读）+ 2（缓存写）= 17 输入，7 输出
    assert_eq!(done["message"]["input_tokens"], 17);
    assert_eq!(done["message"]["charged"], 24);
}

#[tokio::test]
async fn missing_usage_is_estimated_and_flagged() {
    let t = setup().await;
    let admin = t.login("admin", "admin-pass-123").await;
    let alice = t.login("alice", "alice-pass-123").await;
    t.provider(&admin, "openai", "nousage", "1").await;
    let conv = t.conversation(&alice).await;
    let (_, evs) = t.send(&alice, conv, "hello").await;
    assert_eq!(last(&evs).0, "done", "{evs:?}");
    let (_, u) = t.call("GET", "/api/me/usage", Some(&alice), None).await;
    assert_eq!(u["recent"][0]["estimated"], true);
    assert_eq!(u["recent"][0]["output_tokens"], 2);
}

#[tokio::test]
async fn provider_failure_does_not_charge() {
    let t = setup().await;
    let admin = t.login("admin", "admin-pass-123").await;
    let alice = t.login("alice", "alice-pass-123").await;
    t.provider(&admin, "openai", "bad", "1").await;
    let conv = t.conversation(&alice).await;
    let (_, evs) = t.send(&alice, conv, "hello").await;
    let (name, err) = last(&evs);
    assert_eq!(name, "error");
    assert_eq!(err["code"], "provider_auth");
    assert_eq!(t.balance(&alice).await, 1_000_000);
    let (_, msgs) = t
        .call(
            "GET",
            &format!("/api/conversations/{conv}/messages"),
            Some(&alice),
            None,
        )
        .await;
    assert_eq!(msgs[1]["status"], "error");
    // 失败的回答不作为下一轮的上下文，但用户可以继续发
    let (s, _) = t.send(&alice, conv, "again").await;
    assert_eq!(s, StatusCode::OK);
}

#[tokio::test]
async fn exhausted_quota_blocks_until_redeemed() {
    let t = setup().await;
    let admin = t.login("admin", "admin-pass-123").await;
    let alice = t.login("alice", "alice-pass-123").await;
    t.provider(&admin, "openai", "ok", "1").await;
    let alice_id = 2;
    let (s, v) = t
        .call(
            "POST",
            &format!("/api/admin/users/{alice_id}/quota"),
            Some(&admin),
            Some(json!({"amount": -1_000_000, "note": "测试清零"})),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["balance"], 0);
    let conv = t.conversation(&alice).await;
    let (s, evs) = t.send(&alice, conv, "hello").await;
    assert_eq!(s, StatusCode::PAYMENT_REQUIRED);
    assert_eq!(evs[0].1["code"], "quota_exhausted");
    let (_, u) = t.call("GET", "/api/me/usage", Some(&alice), None).await;
    assert_eq!(u["exhausted"], true);

    let (s, codes) = t
        .call(
            "POST",
            "/api/admin/redeem-codes",
            Some(&admin),
            Some(json!({"count": 2, "amount": 100, "note": "活动"})),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{codes}");
    let code = codes[0]["code"].as_str().expect("code").to_string();
    // 兑换码大小写和分隔符不敏感
    let (s, v) = t
        .call(
            "POST",
            "/api/me/redeem",
            Some(&alice),
            Some(json!({"code": code.to_lowercase().replace('-', " ")})),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["balance"], 100);
    let (s, v) = t
        .call(
            "POST",
            "/api/me/redeem",
            Some(&alice),
            Some(json!({"code": code})),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(v["message"].as_str().unwrap_or("").contains("用过"));
    let (s, _) = t
        .call(
            "POST",
            "/api/me/redeem",
            Some(&alice),
            Some(json!({"code": "AAAA-BBBB-CCCC-DDDD"})),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let (_, list) = t
        .call("GET", "/api/admin/redeem-codes", Some(&admin), None)
        .await;
    assert!(
        list.as_array()
            .expect("list")
            .iter()
            .all(|c| c["code"].is_null())
    );
    assert_eq!(
        list.as_array()
            .expect("list")
            .iter()
            .filter(|c| c["used_by"] == "alice")
            .count(),
        1
    );

    let (_, evs) = t.send(&alice, conv, "hello").await;
    assert_eq!(last(&evs).0, "done");
    assert_eq!(t.balance(&alice).await, 100 - 16);
}

#[tokio::test]
async fn conversations_are_private() {
    let t = setup().await;
    let alice = t.login("alice", "alice-pass-123").await;
    let bob = t.login("bob", "bob-pass-1234").await;
    let conv = t.conversation(&alice).await;
    let (s, _) = t
        .call(
            "GET",
            &format!("/api/conversations/{conv}/messages"),
            Some(&bob),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = t.send(&bob, conv, "hi").await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = t
        .call(
            "DELETE",
            &format!("/api/conversations/{conv}"),
            Some(&bob),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (_, v) = t.call("GET", "/api/conversations", Some(&bob), None).await;
    assert_eq!(v.as_array().map(Vec::len), Some(0));
    let (s, _) = t
        .call("GET", "/api/admin/providers", Some(&bob), None)
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn no_model_configured_is_explained() {
    let t = setup().await;
    let alice = t.login("alice", "alice-pass-123").await;
    let conv = t.conversation(&alice).await;
    let (s, evs) = t.send(&alice, conv, "hi").await;
    assert_eq!(s, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(evs[0].1["code"], "unavailable");
}

#[tokio::test]
async fn own_key_is_recorded_but_not_deducted() {
    let t = setup().await;
    let alice = t.login("alice", "alice-pass-123").await;
    // 自有 Key 只能是公网 https
    let (s, v) = t.call("PUT", "/api/me/key", Some(&alice), Some(json!({"kind": "openai", "base_url": format!("{}/ok/v1", t.mock), "model": "m", "enabled": true, "api_key": "sk-own-1234"}))).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    let (s, v) = t.call("PUT", "/api/me/key", Some(&alice), Some(json!({"kind": "openai", "base_url": "https://api.example.com/v1", "model": "m", "enabled": true, "api_key": "sk-own-1234"}))).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["key_hint"], "1234");
    // 测试里把地址直接改到本机模拟服务（绕过接口校验）
    sql::exec(
        &t.state.db.write,
        "UPDATE user_keys SET base_url = ?",
        vec![format!("{}/ok/v1", t.mock).into()],
    )
    .await
    .expect("update");
    let conv = t.conversation(&alice).await;
    let (_, evs) = t.send(&alice, conv, "hi").await;
    let (name, done) = last(&evs);
    assert_eq!(name, "done", "{evs:?}");
    assert_eq!(done["message"]["key_source"], "own");
    assert_eq!(done["message"]["charged"], 0);
    assert_eq!(t.balance(&alice).await, 1_000_000);
    let (_, u) = t.call("GET", "/api/me/usage", Some(&alice), None).await;
    assert_eq!(u["own_tokens_30d"], 16);
    assert_eq!(u["recent"][0]["key_source"], "own");
}

#[tokio::test]
async fn admin_probe_and_validation() {
    let t = setup().await;
    let admin = t.login("admin", "admin-pass-123").await;
    let mid = t.provider(&admin, "openai", "ok", "1").await;
    let (s, v) = t
        .call(
            "POST",
            &format!("/api/admin/models/{mid}/probe"),
            Some(&admin),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["ok"], true, "{v}");
    assert_eq!(v["input_tokens"], 12);
    let (s, v) = t.call("POST", "/api/admin/models", Some(&admin), Some(json!({"provider_id": 1, "model": "x", "label": "", "multiplier": "abc", "enabled": true, "is_default": false}))).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(v["details"][0]["field"], "multiplier");
    let (_, list) = t
        .call("GET", "/api/admin/providers", Some(&admin), None)
        .await;
    assert_eq!(list[0]["has_key"], true);
    assert!(list[0].get("api_key").is_none());
    assert_eq!(list[0]["models"][0]["multiplier"], "1");
}
