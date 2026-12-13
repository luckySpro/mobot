//! 模型调用：OpenAI Chat Completions（及兼容接口）与 Anthropic Messages，统一为流式文本 + usage。
//!
//! 只做“发一轮、收文本”这一件事；工具调用循环在后续切片接入。

use futures_util::StreamExt;
use mobot_api_types::ProviderKind;
use serde_json::{Value, json};
use std::net::IpAddr;
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct Target {
    pub kind: ProviderKind,
    pub base_url: String,
    pub api_key: String,
    pub model: String,
}

#[derive(Debug, Clone)]
pub struct Turn {
    /// `user` 或 `assistant`。
    pub role: &'static str,
    pub content: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Usage {
    pub input: i64,
    pub output: i64,
    pub cached: i64,
}

#[derive(Debug, thiserror::Error)]
pub enum LlmError {
    #[error("模型服务拒绝了 Key（{0}），请检查 Key 是否正确、是否有该模型的权限")]
    Auth(u16),
    #[error("模型服务限流或余额不足（429），请稍后再试")]
    RateLimited,
    #[error("模型服务返回错误 {status}：{message}")]
    Http { status: u16, message: String },
    #[error("等待模型回复超时")]
    Timeout,
    #[error("连不上模型服务：{0}")]
    Network(String),
    #[error("模型服务返回了无法识别的内容：{0}")]
    Protocol(String),
}

impl LlmError {
    pub fn code(&self) -> &'static str {
        match self {
            LlmError::Auth(_) => "provider_auth",
            LlmError::RateLimited => "provider_rate_limited",
            LlmError::Http { .. } => "provider_error",
            LlmError::Timeout => "provider_timeout",
            LlmError::Network(_) => "provider_unreachable",
            LlmError::Protocol(_) => "provider_protocol",
        }
    }
}

pub fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .user_agent(concat!("mobot/", env!("CARGO_PKG_VERSION")))
        .build()
        .unwrap_or_default()
}

fn endpoint(t: &Target) -> String {
    let base = t.base_url.trim().trim_end_matches('/');
    match t.kind {
        ProviderKind::Openai => format!("{base}/chat/completions"),
        ProviderKind::Anthropic if base.ends_with("/v1") => format!("{base}/messages"),
        ProviderKind::Anthropic => format!("{base}/v1/messages"),
    }
}

pub fn default_base_url(kind: ProviderKind) -> &'static str {
    match kind {
        ProviderKind::Openai => "https://api.openai.com/v1",
        ProviderKind::Anthropic => "https://api.anthropic.com",
    }
}

/// 校验接口地址。`allow_private` 只给管理员配置的平台厂商（可指向本机或内网模型）；
/// 用户自有 Key 只允许公网 https，防止借服务器访问内网。
pub fn check_base_url(url: &str, allow_private: bool) -> Result<(), String> {
    let url = url.trim();
    let rest = if let Some(r) = url.strip_prefix("https://") {
        r
    } else if let Some(r) = url.strip_prefix("http://") {
        if !allow_private {
            return Err("只支持 https:// 地址".into());
        }
        r
    } else {
        return Err("地址要以 https:// 开头".into());
    };
    let host_port = rest.split(['/', '?', '#']).next().unwrap_or("");
    if host_port.is_empty() || host_port.contains('@') || url.chars().any(char::is_whitespace) {
        return Err("地址格式不对".into());
    }
    if !allow_private {
        let host = host_port
            .strip_prefix('[')
            .and_then(|h| h.split(']').next())
            .unwrap_or_else(|| {
                host_port
                    .rsplit_once(':')
                    .map(|(h, _)| h)
                    .unwrap_or(host_port)
            })
            .to_ascii_lowercase();
        let private_ip = host.parse::<IpAddr>().is_ok_and(|ip| match ip {
            IpAddr::V4(v) => {
                v.is_private()
                    || v.is_loopback()
                    || v.is_link_local()
                    || v.is_unspecified()
                    || v.octets()[0] == 100 && (64..128).contains(&v.octets()[1])
            }
            IpAddr::V6(v) => {
                v.is_loopback()
                    || v.is_unspecified()
                    || (v.segments()[0] & 0xfe00) == 0xfc00
                    || (v.segments()[0] & 0xffc0) == 0xfe80
            }
        });
        if private_ip
            || host == "localhost"
            || host.ends_with(".localhost")
            || host.ends_with(".internal")
            || host.ends_with(".local")
        {
            return Err("不能使用本机或内网地址".into());
        }
    }
    Ok(())
}

fn body(t: &Target, system: &str, turns: &[Turn], max_tokens: i64) -> Value {
    let msgs: Vec<Value> = turns
        .iter()
        .map(|m| json!({ "role": m.role, "content": m.content }))
        .collect();
    match t.kind {
        ProviderKind::Openai => {
            let mut all = vec![json!({ "role": "system", "content": system })];
            all.extend(msgs);
            json!({
                "model": t.model,
                "messages": all,
                "stream": true,
                "stream_options": { "include_usage": true },
                "max_tokens": max_tokens,
            })
        }
        ProviderKind::Anthropic => json!({
            "model": t.model,
            "system": system,
            "messages": msgs,
            "stream": true,
            "max_tokens": max_tokens,
        }),
    }
}

fn error_message(body: &str) -> String {
    let v: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let msg = v["error"]["message"]
        .as_str()
        .or_else(|| v["message"].as_str())
        .or_else(|| v["error"].as_str())
        .map(str::to_owned)
        .unwrap_or_else(|| body.chars().take(200).collect());
    msg.chars().take(300).collect()
}

/// 流式对话。每收到一段文本调用一次 `on_delta`；返回完整文本和 usage（厂商没给时为 `None`）。
pub async fn stream_chat(
    http: &reqwest::Client,
    t: &Target,
    system: &str,
    turns: &[Turn],
    max_tokens: i64,
    timeout: Duration,
    mut on_delta: impl FnMut(&str),
) -> Result<(String, Option<Usage>), LlmError> {
    let fut = async {
        let mut req = http
            .post(endpoint(t))
            .header("content-type", "application/json")
            .json(&body(t, system, turns, max_tokens));
        req = match t.kind {
            ProviderKind::Openai => req.bearer_auth(&t.api_key),
            ProviderKind::Anthropic => req
                .header("x-api-key", &t.api_key)
                .header("anthropic-version", "2023-06-01"),
        };
        let res = req.send().await.map_err(|e| {
            if e.is_timeout() {
                LlmError::Timeout
            } else {
                LlmError::Network(e.without_url().to_string())
            }
        })?;
        let status = res.status().as_u16();
        if !(200..300).contains(&status) {
            let text = res.text().await.unwrap_or_default();
            return Err(match status {
                401 | 403 => LlmError::Auth(status),
                429 => LlmError::RateLimited,
                _ => LlmError::Http {
                    status,
                    message: error_message(&text),
                },
            });
        }
        let mut parser = Parser::new(t.kind);
        let mut stream = res.bytes_stream();
        let mut buf = String::new();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|e| LlmError::Network(e.without_url().to_string()))?;
            buf.push_str(&String::from_utf8_lossy(&chunk));
            buf = buf.replace("\r\n", "\n");
            while let Some(pos) = buf.find("\n\n") {
                let event: String = buf.drain(..pos + 2).collect();
                if let Some(d) = parser.feed(&event)? {
                    on_delta(&d);
                }
                if parser.finished {
                    break;
                }
            }
            if parser.finished {
                break;
            }
        }
        if !buf.trim().is_empty()
            && let Some(d) = parser.feed(&buf)?
        {
            on_delta(&d);
        }
        let usage = parser.usage();
        Ok((parser.text, usage))
    };
    tokio::time::timeout(timeout, fut)
        .await
        .map_err(|_| LlmError::Timeout)?
}

/// 把一个 SSE 事件块解析成文本增量。
struct Parser {
    kind: ProviderKind,
    text: String,
    input: Option<i64>,
    output: Option<i64>,
    cached: i64,
    finished: bool,
}

impl Parser {
    fn new(kind: ProviderKind) -> Self {
        Parser {
            kind,
            text: String::new(),
            input: None,
            output: None,
            cached: 0,
            finished: false,
        }
    }

    fn usage(&self) -> Option<Usage> {
        match (self.input, self.output) {
            (Some(i), Some(o)) => Some(Usage {
                input: i,
                output: o,
                cached: self.cached,
            }),
            _ => None,
        }
    }

    fn feed(&mut self, event: &str) -> Result<Option<String>, LlmError> {
        let data: String = event
            .lines()
            .filter_map(|l| l.strip_prefix("data:"))
            .map(|l| l.strip_prefix(' ').unwrap_or(l))
            .collect::<Vec<_>>()
            .join("\n");
        if data.is_empty() {
            return Ok(None);
        }
        if data.trim() == "[DONE]" {
            self.finished = true;
            return Ok(None);
        }
        let v: Value = serde_json::from_str(&data)
            .map_err(|_| LlmError::Protocol(data.chars().take(120).collect()))?;
        if v.get("error").is_some_and(|e| !e.is_null()) || v["type"] == "error" {
            return Err(LlmError::Http {
                status: 200,
                message: error_message(&data),
            });
        }
        let delta = match self.kind {
            ProviderKind::Openai => {
                if let Some(u) = v.get("usage").filter(|u| u.is_object()) {
                    self.input = u["prompt_tokens"].as_i64().or(self.input);
                    self.output = u["completion_tokens"].as_i64().or(self.output);
                    self.cached = u["prompt_tokens_details"]["cached_tokens"]
                        .as_i64()
                        .unwrap_or(self.cached);
                }
                v["choices"][0]["delta"]["content"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
            }
            ProviderKind::Anthropic => match v["type"].as_str() {
                Some("message_start") => {
                    let u = &v["message"]["usage"];
                    let read = u["cache_read_input_tokens"].as_i64().unwrap_or(0);
                    let write = u["cache_creation_input_tokens"].as_i64().unwrap_or(0);
                    self.input = Some(u["input_tokens"].as_i64().unwrap_or(0) + read + write);
                    self.cached = read;
                    self.output = u["output_tokens"].as_i64();
                    None
                }
                Some("content_block_delta") => v["delta"]["text"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned),
                Some("message_delta") => {
                    if let Some(o) = v["usage"]["output_tokens"].as_i64() {
                        self.output = Some(o);
                    }
                    None
                }
                Some("message_stop") => {
                    self.finished = true;
                    None
                }
                _ => None,
            },
        };
        if let Some(d) = &delta {
            self.text.push_str(d);
        }
        Ok(delta)
    }
}

// ---------- 非流式 + 工具调用（定时任务用） ----------

/// 模型可调用的工具。
pub struct ToolSpec {
    pub name: &'static str,
    pub description: &'static str,
    pub parameters: Value,
}

pub trait Tools: Send + Sync {
    fn specs(&self) -> Vec<ToolSpec>;
    fn call<'a>(
        &'a self,
        name: &'a str,
        args: &'a Value,
    ) -> futures_util::future::BoxFuture<'a, String>;
}

pub struct Completion {
    pub text: String,
    pub usage: Option<Usage>,
    pub tool_calls: u32,
}

async fn post_json(http: &reqwest::Client, t: &Target, body: &Value) -> Result<Value, LlmError> {
    let mut req = http
        .post(endpoint(t))
        .header("content-type", "application/json")
        .json(body);
    req = match t.kind {
        ProviderKind::Openai => req.bearer_auth(&t.api_key),
        ProviderKind::Anthropic => req
            .header("x-api-key", &t.api_key)
            .header("anthropic-version", "2023-06-01"),
    };
    let res = req.send().await.map_err(|e| {
        if e.is_timeout() {
            LlmError::Timeout
        } else {
            LlmError::Network(e.without_url().to_string())
        }
    })?;
    let status = res.status().as_u16();
    let text = res
        .text()
        .await
        .map_err(|e| LlmError::Network(e.without_url().to_string()))?;
    if !(200..300).contains(&status) {
        return Err(match status {
            401 | 403 => LlmError::Auth(status),
            429 => LlmError::RateLimited,
            _ => LlmError::Http {
                status,
                message: error_message(&text),
            },
        });
    }
    serde_json::from_str(&text).map_err(|_| LlmError::Protocol(text.chars().take(120).collect()))
}

fn add_usage(total: &mut Option<Usage>, kind: ProviderKind, u: &Value) {
    let (i, o, c) = match kind {
        ProviderKind::Openai => (
            u["prompt_tokens"].as_i64(),
            u["completion_tokens"].as_i64(),
            u["prompt_tokens_details"]["cached_tokens"]
                .as_i64()
                .unwrap_or(0),
        ),
        ProviderKind::Anthropic => {
            let read = u["cache_read_input_tokens"].as_i64().unwrap_or(0);
            let write = u["cache_creation_input_tokens"].as_i64().unwrap_or(0);
            (
                u["input_tokens"].as_i64().map(|x| x + read + write),
                u["output_tokens"].as_i64(),
                read,
            )
        }
    };
    if let (Some(i), Some(o)) = (i, o) {
        let t = total.get_or_insert_with(Usage::default);
        t.input += i;
        t.output += o;
        t.cached += c;
    }
}

/// 一次完整回答：模型要调用工具就执行工具再继续，最多 `max_steps` 轮。usage 为各轮之和。
#[allow(clippy::too_many_arguments)]
pub async fn complete(
    http: &reqwest::Client,
    t: &Target,
    system: &str,
    prompt: &str,
    max_tokens: i64,
    timeout: Duration,
    tools: Option<&dyn Tools>,
    max_steps: u32,
) -> Result<Completion, LlmError> {
    let fut = async {
        let specs = tools.map(|x| x.specs()).unwrap_or_default();
        let mut usage: Option<Usage> = None;
        let mut calls = 0u32;
        let mut msgs: Vec<Value> = match t.kind {
            ProviderKind::Openai => vec![
                json!({"role": "system", "content": system}),
                json!({"role": "user", "content": prompt}),
            ],
            ProviderKind::Anthropic => vec![json!({"role": "user", "content": prompt})],
        };
        for step in 0..=max_steps {
            let allow_tools = !specs.is_empty() && step < max_steps;
            let mut body = match t.kind {
                ProviderKind::Openai => {
                    json!({"model": t.model, "messages": msgs, "max_tokens": max_tokens})
                }
                ProviderKind::Anthropic => {
                    json!({"model": t.model, "system": system, "messages": msgs, "max_tokens": max_tokens})
                }
            };
            if allow_tools {
                body["tools"] = match t.kind {
                    ProviderKind::Openai => specs
                        .iter()
                        .map(|s| json!({"type": "function", "function": {"name": s.name, "description": s.description, "parameters": s.parameters}}))
                        .collect(),
                    ProviderKind::Anthropic => specs
                        .iter()
                        .map(|s| json!({"name": s.name, "description": s.description, "input_schema": s.parameters}))
                        .collect(),
                };
            }
            let v = post_json(http, t, &body).await?;
            add_usage(&mut usage, t.kind, &v["usage"]);
            match t.kind {
                ProviderKind::Openai => {
                    let m = &v["choices"][0]["message"];
                    let tc = m["tool_calls"].as_array().cloned().unwrap_or_default();
                    if tc.is_empty() || !allow_tools {
                        return Ok(Completion {
                            text: m["content"].as_str().unwrap_or("").to_owned(),
                            usage,
                            tool_calls: calls,
                        });
                    }
                    msgs.push(json!({"role": "assistant", "content": m["content"].clone(), "tool_calls": tc}));
                    for c in &tc {
                        let name = c["function"]["name"].as_str().unwrap_or("");
                        let args: Value = serde_json::from_str(
                            c["function"]["arguments"].as_str().unwrap_or("{}"),
                        )
                        .unwrap_or(Value::Null);
                        calls += 1;
                        let out = match tools {
                            Some(x) => x.call(name, &args).await,
                            None => "工具不可用".into(),
                        };
                        msgs.push(json!({"role": "tool", "tool_call_id": c["id"], "content": out}));
                    }
                }
                ProviderKind::Anthropic => {
                    let blocks = v["content"].as_array().cloned().unwrap_or_default();
                    let uses: Vec<&Value> =
                        blocks.iter().filter(|b| b["type"] == "tool_use").collect();
                    if uses.is_empty() || !allow_tools {
                        let text: String = blocks
                            .iter()
                            .filter(|b| b["type"] == "text")
                            .filter_map(|b| b["text"].as_str())
                            .collect::<Vec<_>>()
                            .join("");
                        return Ok(Completion {
                            text,
                            usage,
                            tool_calls: calls,
                        });
                    }
                    let mut results = vec![];
                    for u in &uses {
                        calls += 1;
                        let name = u["name"].as_str().unwrap_or("");
                        let out = match tools {
                            Some(x) => x.call(name, &u["input"]).await,
                            None => "工具不可用".into(),
                        };
                        results.push(
                            json!({"type": "tool_result", "tool_use_id": u["id"], "content": out}),
                        );
                    }
                    msgs.push(json!({"role": "assistant", "content": blocks}));
                    msgs.push(json!({"role": "user", "content": results}));
                }
            }
        }
        Err(LlmError::Protocol("工具调用轮数超出上限".into()))
    };
    tokio::time::timeout(timeout, fut)
        .await
        .map_err(|_| LlmError::Timeout)?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn openai_stream_with_usage() {
        let mut p = Parser::new(ProviderKind::Openai);
        let a = p
            .feed(r#"data: {"choices":[{"delta":{"content":"你"}}]}"#)
            .expect("ok");
        assert_eq!(a.as_deref(), Some("你"));
        p.feed(r#"data: {"choices":[{"delta":{"content":"好"}}],"usage":null}"#)
            .expect("ok");
        p.feed(r#"data: {"choices":[],"usage":{"prompt_tokens":12,"completion_tokens":3,"prompt_tokens_details":{"cached_tokens":4}}}"#)
            .expect("ok");
        p.feed("data: [DONE]").expect("ok");
        assert!(p.finished);
        assert_eq!(p.text, "你好");
        assert_eq!(
            p.usage(),
            Some(Usage {
                input: 12,
                output: 3,
                cached: 4
            })
        );
    }

    #[test]
    fn anthropic_stream_with_cache() {
        let mut p = Parser::new(ProviderKind::Anthropic);
        p.feed("event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":10,\"cache_read_input_tokens\":5,\"output_tokens\":1}}}")
            .expect("ok");
        p.feed("event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"hi\"}}")
            .expect("ok");
        p.feed("event: message_delta\ndata: {\"type\":\"message_delta\",\"usage\":{\"output_tokens\":7}}")
            .expect("ok");
        p.feed("event: message_stop\ndata: {\"type\":\"message_stop\"}")
            .expect("ok");
        assert_eq!(p.text, "hi");
        assert_eq!(
            p.usage(),
            Some(Usage {
                input: 15,
                output: 7,
                cached: 5
            })
        );
    }

    #[test]
    fn missing_usage_is_none() {
        let mut p = Parser::new(ProviderKind::Openai);
        p.feed(r#"data: {"choices":[{"delta":{"content":"x"}}]}"#)
            .expect("ok");
        assert_eq!(p.usage(), None);
    }

    #[test]
    fn in_stream_error_is_reported() {
        let mut p = Parser::new(ProviderKind::Anthropic);
        let e = p
            .feed(r#"data: {"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}"#)
            .expect_err("error");
        assert!(e.to_string().contains("Overloaded"));
    }

    #[test]
    fn base_url_rules() {
        assert!(check_base_url("https://api.openai.com/v1", false).is_ok());
        assert!(check_base_url("http://api.openai.com/v1", false).is_err());
        assert!(check_base_url("http://127.0.0.1:11434/v1", true).is_ok());
        assert!(check_base_url("https://127.0.0.1/v1", false).is_err());
        assert!(check_base_url("https://169.254.169.254/latest", false).is_err());
        assert!(check_base_url("https://10.0.0.8:8443/v1", false).is_err());
        assert!(check_base_url("https://[::1]:8080/v1", false).is_err());
        assert!(check_base_url("https://localhost/v1", false).is_err());
        assert!(check_base_url("https://user@evil.com/v1", false).is_err());
        assert!(check_base_url("ftp://x", true).is_err());
    }

    #[test]
    fn endpoints() {
        let mut t = Target {
            kind: ProviderKind::Anthropic,
            base_url: "https://api.anthropic.com/".into(),
            api_key: String::new(),
            model: String::new(),
        };
        assert_eq!(endpoint(&t), "https://api.anthropic.com/v1/messages");
        t.base_url = "https://proxy.example/v1".into();
        assert_eq!(endpoint(&t), "https://proxy.example/v1/messages");
        t.kind = ProviderKind::Openai;
        assert_eq!(endpoint(&t), "https://proxy.example/v1/chat/completions");
    }
}
