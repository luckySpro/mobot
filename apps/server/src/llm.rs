//! 模型调用：OpenAI Chat Completions（及兼容接口）与 Anthropic Messages，统一为流式文本 + usage。
//!
//! 对话用 `converse`（流式，可调用工具，可中途停下）；定时任务用 `complete`（非流式）。

use futures_util::StreamExt;
use mobot_api_types::ProviderKind;
use mobot_core::quota::estimate_tokens;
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

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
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

fn body(t: &Target, system: &str, msgs: &[Value], specs: &[ToolSpec], max_tokens: i64) -> Value {
    let mut b = match t.kind {
        ProviderKind::Openai => {
            let mut all = vec![json!({ "role": "system", "content": system })];
            all.extend_from_slice(msgs);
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
    };
    if !specs.is_empty() {
        b["tools"] = tools_json(t.kind, specs);
    }
    b
}

fn tools_json(kind: ProviderKind, specs: &[ToolSpec]) -> Value {
    specs
        .iter()
        .map(|s| match kind {
            ProviderKind::Openai => json!({"type": "function", "function": {"name": s.name, "description": s.description, "parameters": s.parameters}}),
            ProviderKind::Anthropic => json!({"name": s.name, "description": s.description, "input_schema": s.parameters}),
        })
        .collect()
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

/// 流式发一轮，结果留在 `parser` 里；中途被取消时已收到的文本也还在。
async fn stream_step(
    http: &reqwest::Client,
    t: &Target,
    body: &Value,
    timeout: Duration,
    parser: &mut Parser,
    mut on_delta: impl FnMut(&str),
) -> Result<(), LlmError> {
    let fut = async {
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
        let mut stream = res.bytes_stream();
        // 按字节攒够一个完整事件再解码：一个汉字可能被拆在两个数据块里。
        let mut buf: Vec<u8> = Vec::new();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|e| LlmError::Network(e.without_url().to_string()))?;
            buf.extend(chunk.iter().filter(|b| **b != b'\r'));
            while let Some(pos) = buf.windows(2).position(|w| w == b"\n\n") {
                let event: Vec<u8> = buf.drain(..pos + 2).collect();
                if let Some(d) = parser.feed(&String::from_utf8_lossy(&event))? {
                    on_delta(&d);
                }
                if parser.finished {
                    return Ok(());
                }
            }
        }
        let rest = String::from_utf8_lossy(&buf);
        if !rest.trim().is_empty()
            && let Some(d) = parser.feed(&rest)?
        {
            on_delta(&d);
        }
        Ok(())
    };
    tokio::time::timeout(timeout, fut)
        .await
        .map_err(|_| LlmError::Timeout)?
}

fn plain_msgs(turns: &[Turn]) -> Vec<Value> {
    turns
        .iter()
        .map(|m| json!({ "role": m.role, "content": m.content }))
        .collect()
}

/// 流式发一轮，不带工具。返回完整文本和 usage（厂商没给时为 `None`）。
pub async fn stream_chat(
    http: &reqwest::Client,
    t: &Target,
    system: &str,
    turns: &[Turn],
    max_tokens: i64,
    timeout: Duration,
) -> Result<(String, Option<Usage>), LlmError> {
    let mut parser = Parser::new(t.kind);
    let b = body(t, system, &plain_msgs(turns), &[], max_tokens);
    stream_step(http, t, &b, timeout, &mut parser, |_| {}).await?;
    let usage = parser.usage();
    Ok((parser.text, usage))
}

/// 一次回答的进度。放在调用方手里，中途停下时已生成的文本和用量不会丢。
#[derive(Default)]
pub struct Progress {
    done_text: String,
    usage: Usage,
    /// 有任意一轮厂商没给 usage、按字数估算。
    pub estimated: bool,
    /// 正在进行的一轮，以及它的输入估算。
    current: Option<(Parser, i64)>,
}

impl Progress {
    fn close_step(&mut self) -> Option<Parser> {
        let (p, input) = self.current.take()?;
        let u = p.usage().unwrap_or_else(|| {
            self.estimated = true;
            let args: i64 = p.calls.iter().map(|c| estimate_tokens(&c.args)).sum();
            Usage {
                input,
                output: estimate_tokens(&p.text) + args,
                cached: 0,
            }
        });
        self.usage.input += u.input;
        self.usage.output += u.output;
        self.usage.cached += u.cached;
        push_paragraph(&mut self.done_text, &p.text);
        Some(p)
    }

    /// 收尾：没跑完的那一轮按已收到的内容估算用量。
    pub fn finish(mut self) -> (String, Usage, bool) {
        // 中途停下时厂商给的 usage 可能只有开头，不可信，改用估算。
        if let Some((p, _)) = &mut self.current
            && !p.finished
        {
            p.input = None;
        }
        self.close_step();
        (self.done_text, self.usage, self.estimated)
    }
}

fn push_paragraph(all: &mut String, text: &str) {
    if text.is_empty() {
        return;
    }
    if !all.is_empty() {
        all.push_str("\n\n");
    }
    all.push_str(text);
}

/// 流式对话：模型要调用工具就执行后继续，最多 `max_steps` 轮工具。
#[allow(clippy::too_many_arguments)]
pub async fn converse(
    http: &reqwest::Client,
    t: &Target,
    system: &str,
    turns: &[Turn],
    max_tokens: i64,
    timeout: Duration,
    tools: &dyn Tools,
    max_steps: u32,
    progress: &mut Progress,
    mut on_delta: impl FnMut(&str),
) -> Result<(), LlmError> {
    let mut msgs = plain_msgs(turns);
    let mut specs = tools.specs();
    let mut input: i64 = turns
        .iter()
        .map(|x| estimate_tokens(&x.content))
        .sum::<i64>()
        + estimate_tokens(system);
    let mut step = 0;
    // 有些兼容接口认得工具，却不认 tool_choice。
    let mut no_choice = false;
    loop {
        let mut b = body(t, system, &msgs, &specs, max_tokens);
        let forbid = step >= max_steps && !specs.is_empty() && !no_choice;
        if forbid {
            // 最后一轮不许再调用工具，用已有信息作答。历史里有工具消息，所以工具说明仍要带上。
            b["tool_choice"] = match t.kind {
                ProviderKind::Openai => json!("none"),
                ProviderKind::Anthropic => json!({"type": "none"}),
            };
        }
        let mut gap = !progress.done_text.is_empty();
        let (parser, _) = progress.current.insert((Parser::new(t.kind), input));
        let res = stream_step(http, t, &b, timeout, parser, |d| {
            if std::mem::take(&mut gap) {
                on_delta("\n\n");
            }
            on_delta(d);
        })
        .await;
        if let Err(e) = res {
            if forbid
                && matches!(
                    e,
                    LlmError::Http {
                        status: 400 | 422,
                        ..
                    }
                )
            {
                no_choice = true;
                remind_to_answer(&mut msgs);
                progress.current = None;
                continue;
            }
            // 有些兼容接口不支持工具，直接报参数错误：退回普通对话。
            if step == 0
                && !specs.is_empty()
                && matches!(
                    e,
                    LlmError::Http {
                        status: 400 | 404 | 422 | 501,
                        ..
                    }
                )
            {
                tracing::warn!(error = %e, model = %t.model, "模型接口可能不支持工具，改为不带工具重试");
                specs.clear();
                progress.current = None;
                continue;
            }
            return Err(e);
        }
        let Some(p) = progress.close_step() else {
            return Ok(());
        };
        if p.calls.is_empty() || step >= max_steps {
            return Ok(());
        }
        step += 1;
        input += estimate_tokens(&p.text);
        let mut outs = Vec::with_capacity(p.calls.len());
        for c in &p.calls {
            let raw = if c.args.trim().is_empty() {
                "{}"
            } else {
                &c.args
            };
            let out = match serde_json::from_str::<Value>(raw) {
                Ok(args) => tools.call(&c.name, &args).await,
                Err(_) => "参数不是合法的 JSON，请重试".into(),
            };
            input += estimate_tokens(raw) + estimate_tokens(&out);
            outs.push(out);
        }
        p.push_round(&mut msgs, outs);
    }
}

/// 接口不认 tool_choice 时，在最后一条工具结果里写明不能再用工具。
/// 不另加用户消息，免得角色顺序不合接口要求。
fn remind_to_answer(msgs: &mut [Value]) {
    const NOTE: &str = "\n\n（工具次数已用完，不要再调用工具，请根据已有信息直接回答。）";
    let Some(last) = msgs.last_mut() else { return };
    // Anthropic 的工具结果是内容块数组，OpenAI 的是字符串。
    let content = if last["content"].is_array() {
        let Some(block) = last["content"].as_array_mut().and_then(|b| b.last_mut()) else {
            return;
        };
        &mut block["content"]
    } else {
        &mut last["content"]
    };
    if let Some(s) = content.as_str() {
        *content = json!(format!("{s}{NOTE}"));
    }
}

/// 模型要求的一次工具调用；参数是分段收到的 JSON 文本。
#[derive(Default)]
struct ToolCall {
    /// 流里的序号，用来把后续片段拼到同一个调用上。
    index: Option<i64>,
    id: String,
    name: String,
    args: String,
}

/// 把一个 SSE 事件块解析成文本增量。
struct Parser {
    kind: ProviderKind,
    text: String,
    /// 部分兼容接口（思考模型）要求在工具轮里原样带回。
    reasoning: String,
    calls: Vec<ToolCall>,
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
            reasoning: String::new(),
            calls: vec![],
            input: None,
            output: None,
            cached: 0,
            finished: false,
        }
    }

    /// 把这一轮的工具调用和执行结果接到消息列表后面。
    fn push_round(&self, msgs: &mut Vec<Value>, outs: Vec<String>) {
        let args = |c: &ToolCall| serde_json::from_str::<Value>(&c.args).unwrap_or(json!({}));
        match self.kind {
            ProviderKind::Openai => {
                let calls: Vec<Value> = self
                    .calls
                    .iter()
                    .map(|c| json!({"id": c.id, "type": "function", "function": {"name": c.name, "arguments": args(c).to_string()}}))
                    .collect();
                let mut m = json!({"role": "assistant", "content": self.text, "tool_calls": calls});
                if !self.reasoning.is_empty() {
                    m["reasoning_content"] = json!(self.reasoning);
                }
                msgs.push(m);
                for (c, out) in self.calls.iter().zip(outs) {
                    msgs.push(json!({"role": "tool", "tool_call_id": c.id, "content": out}));
                }
            }
            ProviderKind::Anthropic => {
                let mut blocks = vec![];
                if !self.text.trim().is_empty() {
                    blocks.push(json!({"type": "text", "text": self.text}));
                }
                let mut results = vec![];
                for (c, out) in self.calls.iter().zip(outs) {
                    blocks.push(
                        json!({"type": "tool_use", "id": c.id, "name": c.name, "input": args(c)}),
                    );
                    results
                        .push(json!({"type": "tool_result", "tool_use_id": c.id, "content": out}));
                }
                msgs.push(json!({"role": "assistant", "content": blocks}));
                msgs.push(json!({"role": "user", "content": results}));
            }
        }
    }

    fn feed_openai_calls(&mut self, delta: &Value) {
        for (n, c) in delta["tool_calls"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            let id = c["id"].as_str().filter(|x| !x.is_empty());
            let index = c["index"].as_i64();
            let pos = match index {
                Some(_) => self.calls.iter().position(|x| x.index == index),
                // 少数兼容接口不给序号：带 id 的是新调用，不带的接在最后一个后面。
                None if id.is_none() => self.calls.len().checked_sub(1),
                None => None,
            };
            let pos = pos.unwrap_or_else(|| {
                self.calls.push(ToolCall {
                    index,
                    id: format!("call_{}_{n}", self.calls.len()),
                    ..Default::default()
                });
                self.calls.len() - 1
            });
            let call = &mut self.calls[pos];
            if let Some(id) = id {
                call.id = id.to_owned();
            }
            let f = &c["function"];
            if let Some(name) = f["name"].as_str().filter(|x| !x.is_empty()) {
                call.name = name.to_owned();
            }
            match &f["arguments"] {
                Value::String(a) => call.args.push_str(a),
                o @ Value::Object(_) => call.args = o.to_string(),
                _ => {}
            }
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
                let delta = &v["choices"][0]["delta"];
                self.feed_openai_calls(delta);
                if let Some(r) = delta["reasoning_content"].as_str() {
                    self.reasoning.push_str(r);
                }
                delta["content"]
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
                Some("content_block_start") if v["content_block"]["type"] == "tool_use" => {
                    let b = &v["content_block"];
                    self.calls.push(ToolCall {
                        index: v["index"].as_i64(),
                        id: b["id"].as_str().unwrap_or("").to_owned(),
                        name: b["name"].as_str().unwrap_or("").to_owned(),
                        args: String::new(),
                    });
                    None
                }
                Some("content_block_delta") => {
                    if let Some(j) = v["delta"]["partial_json"].as_str() {
                        let index = v["index"].as_i64();
                        if let Some(c) = self.calls.iter_mut().find(|c| c.index == index) {
                            c.args.push_str(j);
                        }
                    }
                    v["delta"]["text"]
                        .as_str()
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                }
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

// ---------- 工具，以及非流式的完整回答（定时任务用） ----------

/// 模型可调用的工具。
pub struct ToolSpec {
    pub name: &'static str,
    pub description: String,
    pub parameters: Value,
}

pub trait Tools: Send + Sync {
    fn specs(&self) -> Vec<ToolSpec>;
    fn call<'a>(
        &'a self,
        name: &'a str,
        args: &'a Value,
    ) -> futures_util::future::BoxFuture<'a, String>;
    /// 这次调用要不要先停下来等用户确认；返回给用户看的说明。默认不用确认。
    fn gate<'a>(
        &'a self,
        _name: &'a str,
        _args: &'a Value,
    ) -> futures_util::future::BoxFuture<'a, Option<String>> {
        Box::pin(async { None })
    }
}

/// 一次待执行的工具调用（与模型厂商格式无关）。
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct PendingCall {
    pub id: String,
    pub name: String,
    pub args: Value,
}

/// 检查点：工具调用前停下时的完整对话状态，存进数据库，用户同意后从这里接着跑。
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Checkpoint {
    pub msgs: Vec<Value>,
    pub usage: Option<Usage>,
    pub calls: u32,
    pub step: u32,
    pub pending: Vec<PendingCall>,
    /// 每个需要确认的调用的说明
    pub reasons: Vec<String>,
    /// 对话消息的格式（存下来的消息只能发回同一种接口）。旧检查点没有这一项。
    #[serde(default)]
    pub kind: Option<ProviderKind>,
}

pub enum Outcome {
    Done(Completion),
    Suspended(Box<Checkpoint>),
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
    let msgs = first_msgs(t.kind, system, prompt);
    let fut = drive(
        http, t, system, msgs, None, 0, 0, max_tokens, tools, max_steps, false,
    );
    match tokio::time::timeout(timeout, fut)
        .await
        .map_err(|_| LlmError::Timeout)??
    {
        Outcome::Done(c) => Ok(c),
        // 没有闸门的工具不会停下。
        Outcome::Suspended(_) => Err(LlmError::Protocol("工具调用需要确认".into())),
    }
}

fn first_msgs(kind: ProviderKind, system: &str, prompt: &str) -> Vec<Value> {
    match kind {
        ProviderKind::Openai => vec![
            json!({"role": "system", "content": system}),
            json!({"role": "user", "content": prompt}),
        ],
        ProviderKind::Anthropic => vec![json!({"role": "user", "content": prompt})],
    }
}

/// 和 complete 一样，但工具的闸门要求确认时停下，返回检查点。
#[allow(clippy::too_many_arguments)]
pub async fn complete_gated(
    http: &reqwest::Client,
    t: &Target,
    system: &str,
    prompt: &str,
    max_tokens: i64,
    timeout: Duration,
    tools: &dyn Tools,
    max_steps: u32,
) -> Result<Outcome, LlmError> {
    let msgs = first_msgs(t.kind, system, prompt);
    let fut = drive(
        http,
        t,
        system,
        msgs,
        None,
        0,
        0,
        max_tokens,
        Some(tools),
        max_steps,
        true,
    );
    tokio::time::timeout(timeout, fut)
        .await
        .map_err(|_| LlmError::Timeout)?
}

/// 从检查点接着跑。approved 为 false 时告诉模型用户没有同意，让它用已有信息作答。
#[allow(clippy::too_many_arguments)]
pub async fn resume(
    http: &reqwest::Client,
    t: &Target,
    system: &str,
    cp: Checkpoint,
    approved: bool,
    max_tokens: i64,
    timeout: Duration,
    tools: &dyn Tools,
    max_steps: u32,
) -> Result<Outcome, LlmError> {
    if cp.kind.is_some_and(|k| k != t.kind) {
        return Err(LlmError::Protocol(
            "等待确认期间模型换成了另一种接口，这次运行无法接着做，请重新运行".into(),
        ));
    }
    let fut = async move {
        let mut msgs = cp.msgs;
        let mut calls = cp.calls;
        let mut outs = vec![];
        for c in &cp.pending {
            calls += 1;
            let out = if approved {
                tools.call(&c.name, &c.args).await
            } else {
                "用户没有同意这次操作。不要再尝试，请根据已有信息作答，并说明哪些内容因此没有拿到。"
                    .to_string()
            };
            outs.push(out);
        }
        push_results(t.kind, &mut msgs, &cp.pending, outs);
        drive(
            http,
            t,
            system,
            msgs,
            cp.usage,
            calls,
            cp.step + 1,
            max_tokens,
            Some(tools),
            max_steps,
            true,
        )
        .await
    };
    tokio::time::timeout(timeout, fut)
        .await
        .map_err(|_| LlmError::Timeout)?
}

fn push_results(
    kind: ProviderKind,
    msgs: &mut Vec<Value>,
    calls: &[PendingCall],
    outs: Vec<String>,
) {
    match kind {
        ProviderKind::Openai => {
            for (c, out) in calls.iter().zip(outs) {
                msgs.push(json!({"role": "tool", "tool_call_id": c.id, "content": out}));
            }
        }
        ProviderKind::Anthropic => {
            let results: Vec<Value> = calls
                .iter()
                .zip(outs)
                .map(|(c, out)| json!({"type": "tool_result", "tool_use_id": c.id, "content": out}))
                .collect();
            msgs.push(json!({"role": "user", "content": results}));
        }
    }
}

/// 工具循环。gated 为 true 时，某一轮里任何调用要确认，就在执行前停下（整轮一起确认）。
#[allow(clippy::too_many_arguments)]
async fn drive(
    http: &reqwest::Client,
    t: &Target,
    system: &str,
    mut msgs: Vec<Value>,
    mut usage: Option<Usage>,
    mut calls: u32,
    start: u32,
    max_tokens: i64,
    tools: Option<&dyn Tools>,
    max_steps: u32,
    gated: bool,
) -> Result<Outcome, LlmError> {
    let specs = tools.map(|x| x.specs()).unwrap_or_default();
    for step in start..=max_steps {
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
            body["tools"] = tools_json(t.kind, &specs);
        }
        let v = post_json(http, t, &body).await?;
        add_usage(&mut usage, t.kind, &v["usage"]);
        // 这一轮的工具调用，统一成 PendingCall；同时把模型这一轮的消息记进对话。
        let pending: Vec<PendingCall> = match t.kind {
            ProviderKind::Openai => {
                let m = &v["choices"][0]["message"];
                let tc = m["tool_calls"].as_array().cloned().unwrap_or_default();
                if tc.is_empty() || !allow_tools {
                    return Ok(Outcome::Done(Completion {
                        text: m["content"].as_str().unwrap_or("").to_owned(),
                        usage,
                        tool_calls: calls,
                    }));
                }
                msgs.push(
                    json!({"role": "assistant", "content": m["content"].clone(), "tool_calls": tc}),
                );
                tc.iter()
                    .map(|c| PendingCall {
                        id: c["id"].as_str().unwrap_or("").to_owned(),
                        name: c["function"]["name"].as_str().unwrap_or("").to_owned(),
                        args: serde_json::from_str(
                            c["function"]["arguments"].as_str().unwrap_or("{}"),
                        )
                        .unwrap_or(Value::Null),
                    })
                    .collect()
            }
            ProviderKind::Anthropic => {
                let blocks = v["content"].as_array().cloned().unwrap_or_default();
                let uses: Vec<PendingCall> = blocks
                    .iter()
                    .filter(|b| b["type"] == "tool_use")
                    .map(|u| PendingCall {
                        id: u["id"].as_str().unwrap_or("").to_owned(),
                        name: u["name"].as_str().unwrap_or("").to_owned(),
                        args: u["input"].clone(),
                    })
                    .collect();
                if uses.is_empty() || !allow_tools {
                    let text: String = blocks
                        .iter()
                        .filter(|b| b["type"] == "text")
                        .filter_map(|b| b["text"].as_str())
                        .collect::<Vec<_>>()
                        .join("");
                    return Ok(Outcome::Done(Completion {
                        text,
                        usage,
                        tool_calls: calls,
                    }));
                }
                msgs.push(json!({"role": "assistant", "content": blocks}));
                uses
            }
        };
        if gated && let Some(x) = tools {
            let mut reasons = vec![];
            for c in &pending {
                if let Some(r) = x.gate(&c.name, &c.args).await {
                    reasons.push(r);
                }
            }
            if !reasons.is_empty() {
                return Ok(Outcome::Suspended(Box::new(Checkpoint {
                    msgs,
                    usage,
                    calls,
                    step,
                    pending,
                    reasons,
                    kind: Some(t.kind),
                })));
            }
        }
        let mut outs = vec![];
        for c in &pending {
            calls += 1;
            outs.push(match tools {
                Some(x) => x.call(&c.name, &c.args).await,
                None => "工具不可用".into(),
            });
        }
        push_results(t.kind, &mut msgs, &pending, outs);
    }
    Err(LlmError::Protocol("工具调用轮数超出上限".into()))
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
    fn reminder_goes_into_last_tool_result() {
        let mut a = vec![json!({"role": "tool", "content": "x"})];
        remind_to_answer(&mut a);
        let s = a[0]["content"].as_str().expect("openai");
        assert!(s.starts_with("x\n") && s.contains("直接回答"), "{s}");
        let mut b =
            vec![json!({"role": "user", "content": [{"type": "tool_result", "content": "y"}]})];
        remind_to_answer(&mut b);
        let s = b[0]["content"][0]["content"].as_str().expect("anthropic");
        assert!(s.starts_with("y\n") && s.contains("直接回答"), "{s}");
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
