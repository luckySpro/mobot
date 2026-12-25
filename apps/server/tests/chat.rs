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

fn sse_body(events: &[Value]) -> ([(header::HeaderName, &'static str); 1], String) {
    let mut s: String = events.iter().map(|e| format!("data: {e}\n\n")).collect();
    s.push_str("data: [DONE]\n\n");
    ([(header::CONTENT_TYPE, "text/event-stream")], s)
}

/// 按最后一条用户消息决定调哪个工具；工具结果回来后把它原样说出来。
fn tool_for(text: &str) -> (&'static str, Value) {
    if text.contains("定时") {
        (
            "propose_task",
            json!({"title": "每日早报", "prompt": "整理新闻", "schedule": {"kind": "daily", "time": "9:00"}, "use_web": true}),
        )
    } else if text.contains("技能") {
        (
            "propose_skill",
            json!({"name": "周报", "description": "写周报", "body": "分三段写"}),
        )
    } else if text.contains("凭证") {
        (
            "request_credential",
            json!({"domain": "api.example.com", "reason": "接口要登录"}),
        )
    } else if text.contains("记住") {
        ("remember", json!({"content": "汇报先说\n结论"}))
    } else if text.contains("错误规则") {
        (
            "propose_task",
            json!({"title": "x", "prompt": "y", "schedule": {"kind": "interval", "minutes": 1}}),
        )
    } else {
        ("fetch_url", json!({"url": "http://127.0.0.1/x"}))
    }
}

async fn tools_openai(axum::Json(b): axum::Json<Value>) -> impl axum::response::IntoResponse {
    let last = b["messages"]
        .as_array()
        .and_then(|m| m.last())
        .cloned()
        .unwrap_or_default();
    let usage = json!({"choices": [], "usage": {"prompt_tokens": 100, "completion_tokens": 10}});
    let text = last["content"].as_str().unwrap_or("").to_owned();
    if b["tool_choice"] == "none" {
        return sse_body(&[
            json!({"choices": [{"delta": {"content": "只能说到这里"}}]}),
            usage,
        ]);
    }
    if last["role"] == "tool" && !b["messages"].to_string().contains("一直查") {
        return sse_body(&[
            json!({"choices": [{"delta": {"content": format!("结果：{text}")}}]}),
            usage,
        ]);
    }
    let (name, args) = tool_for(&text);
    let args = args.to_string();
    let cut = args.char_indices().nth(8).map_or(args.len(), |(i, _)| i);
    sse_body(&[
        json!({"choices": [{"delta": {"content": "我看看"}}]}),
        json!({"choices": [{"delta": {"tool_calls": [{"index": 0, "id": "c1", "function": {"name": name, "arguments": &args[..cut]}}]}}]}),
        json!({"choices": [{"delta": {"tool_calls": [{"index": 0, "function": {"arguments": &args[cut..]}}]}}]}),
        usage,
    ])
}

async fn tools_anthropic(axum::Json(b): axum::Json<Value>) -> impl axum::response::IntoResponse {
    let last = b["messages"]
        .as_array()
        .and_then(|m| m.last())
        .cloned()
        .unwrap_or_default();
    let start = json!({"type": "message_start", "message": {"usage": {"input_tokens": 50, "output_tokens": 1}}});
    let end = json!({"type": "message_delta", "usage": {"output_tokens": 5}});
    if let Some(r) = last["content"][0]["content"].as_str() {
        assert_eq!(last["content"][0]["tool_use_id"], "t1");
        return sse_body(&[
            start,
            json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": format!("结果：{r}")}}),
            end,
        ]);
    }
    let (name, args) = tool_for(last["content"].as_str().unwrap_or(""));
    sse_body(&[
        start,
        json!({"type": "content_block_start", "index": 0, "content_block": {"type": "tool_use", "id": "t1", "name": name, "input": {}}}),
        json!({"type": "content_block_delta", "index": 0, "delta": {"type": "input_json_delta", "partial_json": args.to_string()}}),
        end,
    ])
}

/// 带工具就报错；不带工具时一直慢慢说，直到对方断开。
async fn slow(axum::Json(b): axum::Json<Value>) -> axum::response::Response {
    use axum::response::IntoResponse;
    if b.get("tools").is_some() {
        return (
            StatusCode::BAD_REQUEST,
            "{\"error\":{\"message\":\"tools unsupported\"}}",
        )
            .into_response();
    }
    let last = b["messages"]
        .as_array()
        .and_then(|m| m.last())
        .cloned()
        .unwrap_or_default();
    if last["content"]
        .as_str()
        .is_some_and(|c| c.contains("改主意"))
    {
        let seen = b["messages"].to_string().contains("慢慢说");
        return sse_body(&[
            json!({"choices": [{"delta": {"content": format!("看到前文：{seen}")}}]}),
        ])
        .into_response();
    }
    let s = futures_util::stream::unfold(0, |n| async move {
        if n > 0 {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        let e = json!({"choices": [{"delta": {"content": "慢慢说"}}]});
        Some((
            Ok::<_, std::convert::Infallible>(format!("data: {e}\n\n")),
            n + 1,
        ))
    });
    (
        [(header::CONTENT_TYPE, "text/event-stream")],
        Body::from_stream(s),
    )
        .into_response()
}

/// 把收到的系统提示和提问原样说回来，用来检查带了什么材料。
async fn echo(axum::Json(b): axum::Json<Value>) -> axum::response::Response {
    use axum::response::IntoResponse;
    let text = b["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| m["content"].as_str())
        .collect::<Vec<_>>()
        .join("\n");
    if b["stream"] == true {
        return sse_body(&[json!({"choices": [{"delta": {"content": text}}]})]).into_response();
    }
    axum::Json(json!({"choices": [{"message": {"content": text}}], "usage": {"prompt_tokens": 9, "completion_tokens": 9}})).into_response()
}

async fn mock_server() -> String {
    let sse = |body: &'static str| {
        move || async move { ([(header::CONTENT_TYPE, "text/event-stream")], body) }
    };
    let router = Router::new()
        .route("/ok/v1/chat/completions", post(sse(OPENAI_SSE)))
        .route("/ok/v1/messages", post(sse(ANTHROPIC_SSE)))
        .route("/nousage/v1/chat/completions", post(sse(NO_USAGE_SSE)))
        .route("/tools/v1/chat/completions", post(tools_openai))
        .route("/tools/v1/messages", post(tools_anthropic))
        .route("/slow/v1/chat/completions", post(slow))
        .route("/echo/v1/chat/completions", post(echo))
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

#[tokio::test]
async fn chat_cards_need_confirmation() {
    let t = setup().await;
    let admin = t.login("admin", "admin-pass-123").await;
    let alice = t.login("alice", "alice-pass-123").await;
    let bob = t.login("bob", "bob-pass-1234").await;
    for kind in ["openai", "anthropic"] {
        t.provider(&admin, kind, "tools", "1").await;
        let conv = t.conversation(&alice).await;
        let before = t.call("GET", "/api/tasks", Some(&alice), None).await.1;
        let before = before.as_array().expect("tasks").len();

        let (_, ev) = t.send(&alice, conv, "帮我定时整理新闻").await;
        let done = &ev.last().expect("done").1["message"];
        let card = &done["cards"][0];
        assert_eq!(card["state"], "pending", "{done}");
        assert_eq!(card["data"]["schedule"]["time"], "09:00");
        // 两轮的用量加在一起。
        let input = if kind == "openai" { 200 } else { 100 };
        assert_eq!(done["input_tokens"], input);
        let (_, v) = t.call("GET", "/api/tasks", Some(&alice), None).await;
        assert_eq!(
            v.as_array().expect("tasks").len(),
            before,
            "确认前不能建任务"
        );

        let uri = format!("/api/messages/{}/cards/0", done["id"]);
        let yes = json!({"accept": true});
        let (s, _) = t.call("POST", &uri, Some(&bob), Some(yes.clone())).await;
        assert_eq!(s, StatusCode::NOT_FOUND);
        let (s, m) = t.call("POST", &uri, Some(&alice), Some(yes.clone())).await;
        assert_eq!(s, StatusCode::OK, "{m}");
        assert_eq!(m["cards"][0]["state"], "done");
        let (_, v) = t.call("GET", "/api/tasks", Some(&alice), None).await;
        let task = v
            .as_array()
            .expect("tasks")
            .iter()
            .find(|x| x["id"] == m["cards"][0]["result_id"])
            .expect("task");
        assert_eq!(task["use_web"], true);
        let (s, _) = t.call("POST", &uri, Some(&alice), Some(yes)).await;
        assert_eq!(s, StatusCode::CONFLICT, "同一张卡片只能确认一次");
    }

    let conv = t.conversation(&alice).await;
    // 不合规的规则退回给模型，不出卡片。
    let (_, ev) = t.send(&alice, conv, "错误规则").await;
    let done = &ev.last().expect("done").1["message"];
    assert_eq!(done["cards"], json!([]));
    assert!(
        done["content"]
            .as_str()
            .expect("text")
            .contains("间隔不能少于"),
        "{done}"
    );

    let (_, ev) = t.send(&alice, conv, "存成技能").await;
    let id = ev.last().expect("done").1["message"]["id"].clone();
    let (_, m) = t
        .call(
            "POST",
            &format!("/api/messages/{id}/cards/0"),
            Some(&alice),
            Some(json!({"accept": false})),
        )
        .await;
    assert_eq!(m["cards"][0]["state"], "dismissed");
    let (_, v) = t.call("GET", "/api/skills", Some(&alice), None).await;
    assert_eq!(v, json!([]));

    // 凭证：没填值时退回待处理；填了就保存，值不出现在消息里。
    let (_, ev) = t.send(&alice, conv, "需要凭证").await;
    let id = ev.last().expect("done").1["message"]["id"].clone();
    let uri = format!("/api/messages/{id}/cards/0");
    let (s, _) = t
        .call("POST", &uri, Some(&alice), Some(json!({"accept": true})))
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let (s, m) = t
        .call(
            "POST",
            &uri,
            Some(&alice),
            Some(json!({"accept": true, "value": "Bearer s3cret"})),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{m}");
    assert!(!m.to_string().contains("s3cret"));
    let (_, v) = t.call("GET", "/api/credentials", Some(&alice), None).await;
    assert_eq!(v[0]["domain"], "api.example.com");
    // 再填一次是换新值，不会因为同名存不进去。
    let (_, ev) = t.send(&alice, conv, "凭证过期了").await;
    let id = ev.last().expect("done").1["message"]["id"].clone();
    let (s, m) = t
        .call(
            "POST",
            &format!("/api/messages/{id}/cards/0"),
            Some(&alice),
            Some(json!({"accept": true, "value": "Bearer new"})),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{m}");
    let (_, v) = t.call("GET", "/api/credentials", Some(&alice), None).await;
    assert_eq!(v.as_array().expect("credentials").len(), 1);
}

#[tokio::test]
async fn chat_fetch_keeps_private_addresses_out() {
    let t = setup().await;
    let admin = t.login("admin", "admin-pass-123").await;
    let alice = t.login("alice", "alice-pass-123").await;
    t.provider(&admin, "openai", "tools", "1").await;
    let conv = t.conversation(&alice).await;
    let (_, ev) = t.send(&alice, conv, "看看这个网页").await;
    let step = ev.iter().find(|(n, _)| n == "step").expect("step");
    assert_eq!(step.1["step"]["ok"], false);
    let done = &ev.last().expect("done").1["message"];
    assert_eq!(done["steps"][0]["url"], "http://127.0.0.1/x");
    assert!(
        done["content"]
            .as_str()
            .expect("text")
            .starts_with("我看看\n\n结果：没有访问"),
        "{done}"
    );
}

#[tokio::test]
async fn stop_keeps_partial_answer_and_new_message_takes_over() {
    let t = std::sync::Arc::new(setup().await);
    let admin = t.login("admin", "admin-pass-123").await;
    let alice = t.login("alice", "alice-pass-123").await;
    let bob = t.login("bob", "bob-pass-1234").await;
    t.provider(&admin, "openai", "slow", "1").await;
    let conv = t.conversation(&alice).await;
    let start = |text: &'static str| {
        let (t, alice) = (t.clone(), alice.clone());
        tokio::spawn(async move { t.send(&alice, conv, text).await.1 })
    };
    let pause = || tokio::time::sleep(std::time::Duration::from_millis(400));

    let first = start("讲个长故事");
    pause().await;
    let uri = format!("/api/conversations/{conv}/stop");
    let (s, _) = t.call("POST", &uri, Some(&bob), None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = t.call("POST", &uri, Some(&alice), None).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let ev = first.await.expect("join");
    let done = &ev.last().expect("done").1["message"];
    assert_eq!(done["stopped"], true, "{done}");
    assert_eq!(done["status"], "done");
    assert!(
        done["content"]
            .as_str()
            .expect("text")
            .starts_with("慢慢说")
    );
    // 停下也按已生成的内容扣额度。
    assert!(done["charged"].as_i64().expect("charged") > 0);

    let second = start("再讲一个");
    pause().await;
    let (_, ev) = t.send(&alice, conv, "改主意了").await;
    assert_eq!(
        ev.last().expect("done").1["message"]["content"],
        "看到前文：true"
    );
    let ev = second.await.expect("join");
    assert_eq!(ev.last().expect("done").1["message"]["stopped"], true);
    // 没有在生成时，停止什么也不做。
    let (s, _) = t.call("POST", &uri, Some(&alice), None).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn memory_is_confirmed_private_and_used() {
    let t = setup().await;
    let admin = t.login("admin", "admin-pass-123").await;
    let alice = t.login("alice", "alice-pass-123").await;
    let bob = t.login("bob", "bob-pass-1234").await;
    t.provider(&admin, "openai", "tools", "1").await;
    let conv = t.conversation(&alice).await;
    let (_, v) = t.call("GET", "/api/assistants", Some(&alice), None).await;
    let aid = v[0]["id"].clone();
    let list = format!("/api/assistants/{aid}/memories");

    let (_, ev) = t.send(&alice, conv, "记住我的习惯").await;
    let done = &ev.last().expect("done").1["message"];
    assert_eq!(
        done["cards"][0]["data"]["content"], "汇报先说 结论",
        "换行要压平"
    );
    assert_eq!(
        t.call("GET", &list, Some(&alice), None).await.1,
        json!([]),
        "确认前不记"
    );
    let uri = format!("/api/messages/{}/cards/0", done["id"]);
    let (s, _) = t
        .call("POST", &uri, Some(&alice), Some(json!({"accept": true})))
        .await;
    assert_eq!(s, StatusCode::OK);

    let (s, v) = t
        .call(
            "POST",
            &list,
            Some(&alice),
            Some(json!({"content": "住在台北"})),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED);
    assert_eq!(v.as_array().expect("list").len(), 2);
    let mid = v[1]["id"].clone();
    // 别人看不到、改不了、删不掉。
    assert_eq!(t.call("GET", &list, Some(&bob), None).await.1, json!([]));
    let one = format!("/api/memories/{mid}");
    for (m, b) in [("PUT", Some(json!({"content": "x"}))), ("DELETE", None)] {
        assert_eq!(
            t.call(m, &one, Some(&bob), b).await.0,
            StatusCode::NOT_FOUND
        );
    }
    let (s, _) = t
        .call("POST", &list, Some(&bob), Some(json!({"content": "x"})))
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = t
        .call(
            "PUT",
            &one,
            Some(&alice),
            Some(json!({"content": "住在高雄"})),
        )
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);

    t.provider(&admin, "openai", "echo", "1").await;
    let (_, ev) = t.send(&alice, conv, "你好").await;
    let text = ev.last().expect("done").1["message"]["content"].to_string();
    assert!(
        text.contains("汇报先说 结论") && text.contains("住在高雄"),
        "{text}"
    );
    assert!(!text.contains("住在台北"));

    // 任务也带记忆；一旦分享出去就不带。
    let (_, task) = t
        .call("POST", "/api/tasks", Some(&alice), Some(json!({"title": "早报", "prompt": "整理", "skill_id": null,
            "schedule": {"kind": "daily", "time": "09:00"}, "timezone": null, "enabled": true, "use_web": false, "notify_url": null})))
        .await;
    let tid = task["id"].as_i64().expect("id");
    let run = async || {
        let id = mobot_server::tasks::execute(&t.state, tid, "manual", 0, None)
            .await
            .expect("run");
        let (_, v) = t.call("GET", "/api/runs", Some(&alice), None).await;
        v.as_array()
            .expect("runs")
            .iter()
            .find(|r| r["id"] == id)
            .expect("run")["content"]
            .to_string()
    };
    assert!(run().await.contains("住在高雄"));
    let (s, v) = t
        .call(
            "POST",
            "/api/shares",
            Some(&alice),
            Some(json!({"task_id": tid, "title": "早报", "description": "", "category": "资讯"})),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert!(!run().await.contains("住在高雄"));
}

#[tokio::test]
async fn digest_collects_progress_and_pending_cards() {
    let t = setup().await;
    let admin = t.login("admin", "admin-pass-123").await;
    let alice = t.login("alice", "alice-pass-123").await;
    t.provider(&admin, "openai", "tools", "1").await;
    let conv = t.conversation(&alice).await;
    t.send(&alice, conv, "帮我定时整理新闻").await;
    t.provider(&admin, "openai", "echo", "1").await;
    let (_, task) = t
        .call("POST", "/api/tasks", Some(&alice), Some(json!({"title": "查汇率", "prompt": "美元走势", "skill_id": null,
            "schedule": {"kind": "daily", "time": "09:00"}, "timezone": null, "enabled": true, "use_web": false, "notify_url": null})))
        .await;
    let run = async |id: i64| {
        mobot_server::tasks::execute(&t.state, id, "manual", 0, None)
            .await
            .expect("run")
    };
    run(task["id"].as_i64().expect("id")).await;

    let body = json!({"timezone": "Asia/Taipei"});
    let (s, d) = t
        .call("POST", "/api/me/digest", Some(&alice), Some(body.clone()))
        .await;
    assert_eq!(s, StatusCode::OK, "{d}");
    assert_eq!(
        (&d["kind"], &d["timezone"]),
        (&json!("digest"), &json!("Asia/Taipei"))
    );
    let (_, again) = t
        .call("POST", "/api/me/digest", Some(&alice), Some(body))
        .await;
    assert_eq!(again["id"], d["id"], "每人只有一个");
    let did = d["id"].as_i64().expect("id");
    let rid = run(did).await;
    let (_, runs) = t.call("GET", "/api/runs", Some(&alice), None).await;
    let text = runs
        .as_array()
        .expect("runs")
        .iter()
        .find(|r| r["id"] == rid)
        .expect("run")["content"]
        .to_string();
    assert!(
        text.contains("小墨｜查汇率：") && text.contains("美元走势"),
        "{text}"
    );
    assert!(text.contains("等你确认：建定时任务“每日早报”"), "{text}");
    // 反复修改、回滚过的结果只算当前那一版；没指定时算最新的一版。
    for (id, content, parent) in [
        (9001_i64, "旧版内容", None),
        (9002, "新版内容", Some(9001_i64)),
        (9003, "再改一次", Some(9002)),
        (9004, "另改一次", Some(9001)),
    ] {
        sql::exec(
            &t.state.db.write,
            "INSERT INTO runs (id, task_id, trigger, status, attempt, recipients, content, parent_id, started_at) VALUES (?, ?, 'manual', 'done', 0, 1, ?, ?, ?)",
            vec![id.into(), task["id"].as_i64().into(), content.into(), parent.into(), sql::now().into()],
        )
        .await
        .expect("insert");
    }
    let uid = 2;
    let all = ["旧版内容", "新版内容", "再改一次", "另改一次"];
    for (current, want) in [
        (Some(9001_i64), "旧版内容"),
        (Some(9002), "新版内容"),
        (None, "另改一次"),
    ] {
        sql::exec(
            &t.state.db.write,
            "UPDATE tasks SET current_run_id = ? WHERE id = ?",
            vec![current.into(), task["id"].as_i64().into()],
        )
        .await
        .expect("set current");
        let m = mobot_server::digest::material(&t.state, uid, "UTC")
            .await
            .expect("material");
        let seen: Vec<_> = all.into_iter().filter(|x| m.contains(x)).collect();
        assert_eq!(seen, [want], "{m}");
    }
    // 第二次摘要不把上一次摘要算进材料。
    let rid = run(did).await;
    let (_, runs) = t.call("GET", "/api/runs", Some(&alice), None).await;
    let text = runs
        .as_array()
        .expect("runs")
        .iter()
        .find(|r| r["id"] == rid)
        .expect("run")["content"]
        .to_string();
    assert!(!text.contains("小墨｜每日摘要"), "{text}");
    let (s, _) = t
        .call(
            "POST",
            "/api/shares",
            Some(&alice),
            Some(json!({"task_id": did, "title": "x", "description": "", "category": "资讯"})),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "摘要不能分享");
}

#[tokio::test]
async fn tool_rounds_end_with_an_answer() {
    let t = setup().await;
    let admin = t.login("admin", "admin-pass-123").await;
    let alice = t.login("alice", "alice-pass-123").await;
    t.provider(&admin, "openai", "tools", "1").await;
    let conv = t.conversation(&alice).await;
    let (_, ev) = t.send(&alice, conv, "一直查").await;
    let done = &ev.last().expect("done").1["message"];
    assert!(
        done["content"]
            .as_str()
            .expect("text")
            .ends_with("只能说到这里"),
        "{done}"
    );
}

#[tokio::test]
async fn answers_after_unrecorded_content_stay_unrecorded() {
    let t = setup().await;
    let admin = t.login("admin", "admin-pass-123").await;
    let alice = t.login("alice", "alice-pass-123").await;
    t.provider(&admin, "openai", "ok", "1").await;
    let conv = t.conversation(&alice).await;
    let ask = async || {
        let (_, ev) = t.send(&alice, conv, "你好").await;
        let id = ev.last().expect("done").1["message"]["id"].clone();
        let (s, d) = t
            .call(
                "POST",
                "/api/posts/draft",
                Some(&alice),
                Some(json!({"source": "message", "id": id})),
            )
            .await;
        assert_eq!(s, StatusCode::OK, "{d}");
        d["private_use"].clone()
    };
    assert_eq!(ask().await, "");
    // 升级前的回答没有记录，之后的回答可能复述它，发布时也要确认。
    sql::exec(
        &t.state.db.write,
        "UPDATE messages SET private_use = NULL",
        vec![],
    )
    .await
    .expect("legacy");
    assert_eq!(ask().await, Value::Null);
}
