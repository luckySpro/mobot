//! 出口（1.3）：模型通过 `fetch_url` 联网。服务端负责白名单、内网拦截、凭证注入与审计；
//! 凭证明文只在发请求的那一刻解密，从不进入模型上下文。

use crate::auth::CurrentUser;
use crate::error::{AppError, AppResult, field};
use crate::llm::{ToolSpec, Tools};
use crate::sql::{self, all, exec};
use crate::{AppState, settings};
use futures_util::future::BoxFuture;
use mobot_api_types as api;
use sea_orm::FromQueryResult;
use serde_json::{Value, json};
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;

const MAX_BODY: usize = 2 * 1024 * 1024;
const MAX_TEXT: usize = 20_000;

pub fn is_private(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            let o = v.octets();
            v.is_private()
                || v.is_loopback()
                || v.is_link_local()
                || v.is_unspecified()
                || v.is_broadcast()
                || v.is_multicast()
                || o[0] == 0
                || (o[0] == 100 && (64..128).contains(&o[1]))
                || (o[0] == 198 && (o[1] == 18 || o[1] == 19))
        }
        IpAddr::V6(v) => {
            if let Some(v4) = v.to_ipv4_mapped() {
                return is_private(IpAddr::V4(v4));
            }
            let s = v.segments()[0];
            v.is_loopback()
                || v.is_unspecified()
                || v.is_multicast()
                || (s & 0xfe00) == 0xfc00
                || (s & 0xffc0) == 0xfe80
        }
    }
}

/// 域名是否在白名单里（含子域名）。白名单为空表示所有公网域名都允许。
pub fn allowed(host: &str, list: &str) -> bool {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    let items: Vec<String> = list
        .split([',', '，', '\n', ' '])
        .map(|s| {
            s.trim()
                .trim_start_matches("*.")
                .trim_end_matches('.')
                .to_ascii_lowercase()
        })
        .filter(|s| !s.is_empty())
        .collect();
    items.is_empty()
        || items
            .iter()
            .any(|d| host == *d || host.ends_with(&format!(".{d}")))
}

pub fn valid_domain(d: &str) -> bool {
    let d = d.trim();
    !d.is_empty()
        && d.len() <= 253
        && d.contains('.')
        && d.split('.').all(|p| {
            !p.is_empty()
                && p.len() <= 63
                && p.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        })
}

/// 去掉 HTML 标签、脚本和样式，压缩空白。
pub fn html_to_text(html: &str) -> String {
    let lower = html.to_ascii_lowercase();
    let mut out = String::with_capacity(html.len() / 2);
    let mut i = 0;
    let bytes = html.as_bytes();
    while i < bytes.len() {
        if bytes[i] == b'<' {
            for tag in ["script", "style", "noscript", "svg"] {
                if lower[i + 1..].starts_with(tag) {
                    let close = format!("</{tag}");
                    i = lower[i..]
                        .find(&close)
                        .map(|p| i + p)
                        .unwrap_or(bytes.len());
                    break;
                }
            }
            let end = html[i..]
                .find('>')
                .map(|p| i + p + 1)
                .unwrap_or(bytes.len());
            let t = &lower[i..end.min(lower.len())];
            if t.starts_with("<br")
                || t.starts_with("<p")
                || t.starts_with("</p")
                || t.starts_with("<li")
                || t.starts_with("<h")
                || t.starts_with("</h")
                || t.starts_with("<div")
                || t.starts_with("<tr")
            {
                out.push('\n');
            }
            i = end;
        } else {
            let next = html[i..].find('<').map(|p| i + p).unwrap_or(bytes.len());
            out.push_str(&html[i..next]);
            i = next;
        }
    }
    let out = out
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'");
    let mut lines: Vec<String> = vec![];
    for l in out.lines() {
        let l = l.split_whitespace().collect::<Vec<_>>().join(" ");
        if !l.is_empty() {
            lines.push(l);
        }
    }
    lines.join("\n")
}

#[derive(FromQueryResult)]
struct Cred {
    name: String,
    domain: String,
    header_name: String,
    value: String,
}

/// 一次运行的联网工具。
pub struct Fetcher {
    pub state: AppState,
    pub user_id: i64,
    pub run_id: Option<i64>,
    pub max: u32,
    pub used: AtomicU32,
    /// 共享运行的结果会发给别人，不注入分享者的私人凭证。
    pub inject_credentials: bool,
    /// 谁为这次运行付费：每次联网前检查，额度用完就停，透支不超过一轮。
    pub payers: Vec<i64>,
    pub deduct: bool,
    /// 可在地址里引用的凭证名（只给名字，不给值）。
    pub cred_names: Vec<String>,
    /// 是否真的用过私人凭证，发布结果时据此提醒。
    pub used_credential: AtomicBool,
    /// 本次替换进地址的明文，写访问记录前遮住。
    pub secrets: std::sync::Mutex<Vec<(String, String)>>,
    /// 联网前要不要先问用户：none / credentials（要用凭证时）/ all（每次联网）。
    pub confirm: String,
    /// 用户已同意过，本次运行剩下的联网不再问。
    pub approved: AtomicBool,
}

/// 百分号编码（RFC 3986 非保留字符之外都编码），用于把凭证放进地址。
pub fn pct(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// 找出地址里的 `{{cred:名称}}` 占位符。
pub fn placeholders(raw: &str) -> Vec<String> {
    let mut out = vec![];
    let mut rest = raw;
    while let Some(i) = rest.find("{{cred:") {
        let after = &rest[i + 7..];
        match after.find("}}") {
            Some(j) => {
                let name = after[..j].trim().to_owned();
                if !out.contains(&name) {
                    out.push(name);
                }
                rest = &after[j + 2..];
            }
            None => break,
        }
    }
    out
}

fn host_matches(host: &str, domain: &str) -> bool {
    let host = host.to_ascii_lowercase();
    host == domain || host.ends_with(&format!(".{domain}"))
}

/// 站点级别：block / public / auth。按最长后缀匹配站点策略表，没有则用默认级别。
pub async fn site_level(state: &AppState, host: &str) -> String {
    #[derive(FromQueryResult)]
    struct P {
        domain: String,
        level: String,
    }
    let ps: Vec<P> = all(
        &state.db.read,
        "SELECT domain, level FROM site_policies",
        vec![],
    )
    .await
    .unwrap_or_default();
    ps.into_iter()
        .filter(|p| host_matches(host, &p.domain))
        .max_by_key(|p| p.domain.len())
        .map(|p| p.level)
        .unwrap_or(
            settings::get_string(state, "egress.default_level")
                .await
                .unwrap_or_else(|_| "auth".into()),
        )
}

impl Fetcher {
    pub fn new(
        state: &AppState,
        user_id: i64,
        run_id: Option<i64>,
        max: u32,
        inject_credentials: bool,
    ) -> Self {
        Fetcher {
            state: state.clone(),
            user_id,
            run_id,
            max,
            used: AtomicU32::new(0),
            inject_credentials,
            payers: vec![],
            deduct: false,
            cred_names: vec![],
            used_credential: AtomicBool::new(false),
            secrets: std::sync::Mutex::new(vec![]),
            confirm: "none".into(),
            approved: AtomicBool::new(false),
        }
    }

    /// 预先读出可用的凭证名，写进工具说明。
    pub async fn load_names(&mut self) {
        if !self.inject_credentials {
            return;
        }
        #[derive(FromQueryResult)]
        struct N {
            name: String,
        }
        let ns: Vec<N> = all(
            &self.state.db.read,
            "SELECT name FROM credentials WHERE user_id = ? ORDER BY name",
            vec![self.user_id.into()],
        )
        .await
        .unwrap_or_default();
        self.cred_names = ns.into_iter().map(|n| n.name).collect();
    }

    fn mask(&self, s: &str) -> String {
        let mut s = s.to_owned();
        if let Ok(list) = self.secrets.lock() {
            for (name, v) in list.iter() {
                if !v.is_empty() {
                    s = s.replace(v.as_str(), &format!("{{{{cred:{name}}}}}"));
                }
            }
        }
        s
    }

    async fn budget_ok(&self) -> bool {
        if !self.deduct || self.payers.is_empty() {
            return true;
        }
        for p in &self.payers {
            if crate::quota::ensure_can_spend(&self.state, *p)
                .await
                .is_ok()
            {
                return true;
            }
        }
        false
    }

    /// 把 `{{cred:名称}}` 换成明文；只允许用在凭证登记的域名上，且站点允许带凭证。
    async fn substitute(&self, raw: &str) -> Result<String, String> {
        let names = placeholders(raw);
        if names.is_empty() {
            return Ok(raw.to_owned());
        }
        if !self.inject_credentials {
            return Err("共享运行不能使用私人凭证".into());
        }
        let mut probe = raw.to_owned();
        for n in &names {
            probe = probe.replace(&format!("{{{{cred:{n}}}}}"), "x");
        }
        let host = reqwest::Url::parse(probe.trim())
            .ok()
            .and_then(|u| u.host_str().map(str::to_owned))
            .ok_or("地址格式不对")?;
        if site_level(&self.state, &host).await != "auth" {
            return Err(format!("站点策略不允许在 {host} 上使用凭证"));
        }
        let mut out = raw.to_owned();
        for n in names {
            let c: Option<Cred> = crate::sql::one(
                &self.state.db.read,
                "SELECT name, domain, header_name, value FROM credentials WHERE user_id = ? AND name = ?",
                vec![self.user_id.into(), n.clone().into()],
            )
            .await
            .ok()
            .flatten();
            let c = c.ok_or_else(|| format!("没有名为“{n}”的凭证"))?;
            if !host_matches(&host, &c.domain) {
                return Err(format!("凭证“{n}”只能用于 {}", c.domain));
            }
            let v = self
                .state
                .crypto
                .decrypt(&c.value)
                .map_err(|_| "凭证无法解密".to_string())?;
            let enc = pct(&v);
            if let Ok(mut list) = self.secrets.lock() {
                list.push((n.clone(), enc.clone()));
                list.push((n.clone(), v.clone()));
            }
            self.used_credential.store(true, Ordering::SeqCst);
            out = out.replace(&format!("{{{{cred:{n}}}}}"), &enc);
        }
        Ok(out)
    }
}

impl Fetcher {
    async fn audit(
        &self,
        url_raw: &str,
        status: Option<u16>,
        cred: Option<&str>,
        blocked: bool,
        reason: Option<&str>,
        bytes: Option<usize>,
    ) {
        let url = &self.mask(url_raw);
        let _ = exec(
            &self.state.db.write,
            "INSERT INTO egress_audit (user_id, run_id, url, status, credential, blocked, reason, bytes, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
            vec![
                self.user_id.into(),
                self.run_id.into(),
                url.chars().take(500).collect::<String>().into(),
                status.map(i64::from).into(),
                cred.map(str::to_owned).into(),
                blocked.into(),
                reason.map(str::to_owned).into(),
                bytes.map(|b| b as i64).into(),
                sql::now().into(),
            ],
        )
        .await;
    }

    async fn check(&self, url: &reqwest::Url) -> Result<SocketAddr, String> {
        if !matches!(url.scheme(), "http" | "https") {
            return Err("只支持 http 和 https 地址".into());
        }
        if !url.username().is_empty() || url.password().is_some() {
            return Err("地址里不能带用户名密码".into());
        }
        let host = url.host_str().ok_or("地址没有主机名")?;
        let list = settings::get_string(&self.state, "egress.allowed_domains")
            .await
            .unwrap_or_default();
        if !allowed(host, &list) {
            return Err(format!("{host} 不在联网白名单里"));
        }
        if site_level(&self.state, host).await == "block" {
            return Err(format!("{host} 被站点策略禁止访问"));
        }
        let port = url.port_or_known_default().unwrap_or(443);
        let host_owned = host
            .trim_start_matches('[')
            .trim_end_matches(']')
            .to_owned();
        let addrs: Vec<SocketAddr> = tokio::net::lookup_host((host_owned.as_str(), port))
            .await
            .map_err(|_| format!("解析不到 {host}"))?
            .collect();
        let first = addrs
            .first()
            .copied()
            .ok_or_else(|| format!("解析不到 {host}"))?;
        if addrs.iter().any(|a| is_private(a.ip())) {
            return Err("不允许访问内网或本机地址".into());
        }
        Ok(first)
    }

    async fn credential_for(&self, host: &str) -> Option<Cred> {
        if !self.inject_credentials || site_level(&self.state, host).await != "auth" {
            return None;
        }
        let creds: Vec<Cred> = all(
            &self.state.db.read,
            "SELECT name, domain, header_name, value FROM credentials WHERE user_id = ?",
            vec![self.user_id.into()],
        )
        .await
        .ok()?;
        let host = host.to_ascii_lowercase();
        // 最长匹配优先，避免宽泛的域名抢走更具体的凭证。
        creds
            .into_iter()
            .filter(|c| host == c.domain || host.ends_with(&format!(".{}", c.domain)))
            .max_by_key(|c| c.domain.len())
    }

    pub async fn fetch(&self, raw: &str) -> String {
        if self.used.fetch_add(1, Ordering::SeqCst) >= self.max {
            return format!(
                "已达到本次运行的联网上限（{} 次），请根据已有信息作答。",
                self.max
            );
        }
        if !self.budget_ok().await {
            return "额度已用完，本次不再联网，请根据已有信息作答。".into();
        }
        let real = match self.substitute(raw).await {
            Ok(r) => r,
            Err(reason) => {
                self.audit(raw, None, None, true, Some(&reason), None).await;
                return format!("没有访问：{reason}");
            }
        };
        let mut url = match reqwest::Url::parse(real.trim()) {
            Ok(u) => u,
            Err(_) => return "地址格式不对".into(),
        };
        for _hop in 0..4 {
            let addr = match self.check(&url).await {
                Ok(a) => a,
                Err(reason) => {
                    self.audit(url.as_str(), None, None, true, Some(&reason), None)
                        .await;
                    return format!("没有访问：{reason}");
                }
            };
            let host = url.host_str().unwrap_or("").to_owned();
            // 固定到已检查过的地址，防止 DNS 重绑定。
            let client = match reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .resolve(&host, addr)
                .connect_timeout(Duration::from_secs(8))
                .timeout(Duration::from_secs(20))
                .user_agent(concat!("mobot/", env!("CARGO_PKG_VERSION")))
                .build()
            {
                Ok(c) => c,
                Err(_) => return "联网客户端初始化失败".into(),
            };
            let cred = self.credential_for(&host).await;
            let mut req = client.get(url.clone());
            if let Some(c) = &cred
                && let Ok(v) = self.state.crypto.decrypt(&c.value)
            {
                self.used_credential.store(true, Ordering::SeqCst);
                req = req.header(c.header_name.as_str(), v);
            }
            let res = match req.send().await {
                Ok(r) => r,
                Err(e) => {
                    let reason = if e.is_timeout() {
                        "超时".to_string()
                    } else {
                        "连接失败".to_string()
                    };
                    self.audit(
                        url.as_str(),
                        None,
                        cred.as_ref().map(|c| c.name.as_str()),
                        false,
                        Some(&reason),
                        None,
                    )
                    .await;
                    return format!("访问失败：{reason}");
                }
            };
            let status = res.status();
            if status.is_redirection() {
                let loc = res
                    .headers()
                    .get("location")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|l| url.join(l).ok());
                self.audit(
                    url.as_str(),
                    Some(status.as_u16()),
                    cred.as_ref().map(|c| c.name.as_str()),
                    false,
                    Some("跳转"),
                    None,
                )
                .await;
                match loc {
                    Some(next) => {
                        url = next;
                        continue;
                    }
                    None => return format!("状态 {}，没有跳转地址", status.as_u16()),
                }
            }
            let ctype = res
                .headers()
                .get("content-type")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_ascii_lowercase();
            let mut body: Vec<u8> = Vec::new();
            let mut stream = res.bytes_stream();
            use futures_util::StreamExt;
            while let Some(Ok(chunk)) = stream.next().await {
                body.extend_from_slice(&chunk);
                if body.len() > MAX_BODY {
                    body.truncate(MAX_BODY);
                    break;
                }
            }
            self.audit(
                url.as_str(),
                Some(status.as_u16()),
                cred.as_ref().map(|c| c.name.as_str()),
                false,
                None,
                Some(body.len()),
            )
            .await;
            if !(ctype.is_empty()
                || ctype.contains("text")
                || ctype.contains("json")
                || ctype.contains("xml"))
            {
                return format!(
                    "状态 {}，内容类型 {ctype}，不是文本，已忽略。",
                    status.as_u16()
                );
            }
            let text = String::from_utf8_lossy(&body);
            let text = if ctype.contains("html") || text.trim_start().starts_with('<') {
                html_to_text(&text)
            } else {
                text.into_owned()
            };
            let mut text: String = text.chars().take(MAX_TEXT).collect();
            if text.chars().count() >= MAX_TEXT {
                text.push_str("\n……（内容过长，已截断）");
            }
            return format!("状态 {}\n{}", status.as_u16(), text);
        }
        "跳转次数过多".into()
    }
}

impl Tools for Fetcher {
    fn specs(&self) -> Vec<ToolSpec> {
        vec![ToolSpec {
            name: "fetch_url",
            description: {
                let mut d = String::from(
                    "用 GET 抓取一个网页或接口，返回纯文本（HTML 会转成文字，最长约 2 万字）。需要登录的网站，服务端会自动带上用户保存的凭证。",
                );
                if !self.cred_names.is_empty() {
                    d.push_str(&format!(
                        "需要把密钥放进地址时，写 {{{{cred:名称}}}}，服务端会替换成真实值（你看不到明文）。可用的凭证：{}。",
                        self.cred_names.join("、")
                    ));
                }
                d
            },
            parameters: json!({"type": "object", "properties": {"url": {"type": "string", "description": "完整的 http(s) 地址"}}, "required": ["url"]}),
        }]
    }

    fn gate<'a>(&'a self, name: &'a str, args: &'a Value) -> BoxFuture<'a, Option<String>> {
        Box::pin(async move {
            if name != "fetch_url" || self.confirm == "none" || self.approved.load(Ordering::SeqCst)
            {
                return None;
            }
            let raw = args["url"].as_str().unwrap_or("").trim();
            // 说明里不出现凭证明文：占位符原样显示，不替换。
            let shown: String = raw.chars().take(300).collect();
            if self.confirm == "all" {
                return Some(format!("访问 {shown}"));
            }
            let names = placeholders(raw);
            if self.inject_credentials && !names.is_empty() {
                return Some(format!(
                    "访问 {shown}，地址里要用凭证“{}”",
                    names.join("”“")
                ));
            }
            let host = reqwest::Url::parse(raw).ok()?.host_str()?.to_owned();
            let c = self.credential_for(&host).await?;
            Some(format!("访问 {shown}，会带上凭证“{}”", c.name))
        })
    }

    fn call<'a>(&'a self, name: &'a str, args: &'a Value) -> BoxFuture<'a, String> {
        Box::pin(async move {
            match name {
                "fetch_url" => match args["url"].as_str() {
                    Some(u) => self.fetch(u).await,
                    None => "缺少 url 参数".into(),
                },
                _ => format!("没有名为 {name} 的工具"),
            }
        })
    }
}

// ---------- 凭证管理 ----------

#[derive(FromQueryResult)]
struct CredRow {
    id: i64,
    name: String,
    domain: String,
    header_name: String,
    value: String,
    updated_at: String,
}

fn hint(state: &AppState, enc: &str) -> String {
    state
        .crypto
        .decrypt(enc)
        .map(|v| {
            let c: Vec<char> = v.chars().collect();
            c[c.len().saturating_sub(4)..].iter().collect()
        })
        .unwrap_or_default()
}

pub async fn list_credentials(
    state: &AppState,
    user: &CurrentUser,
) -> AppResult<Vec<api::Credential>> {
    let rows: Vec<CredRow> = all(
        &state.db.read,
        "SELECT id, name, domain, header_name, value, updated_at FROM credentials WHERE user_id = ? ORDER BY id",
        vec![user.user.id.into()],
    )
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| api::Credential {
            id: r.id,
            value_hint: hint(state, &r.value),
            name: r.name,
            domain: r.domain,
            header_name: r.header_name,
            updated_at: r.updated_at,
        })
        .collect())
}

pub async fn save_credential(
    state: &AppState,
    user: &CurrentUser,
    id: Option<i64>,
    i: &api::CredentialInput,
) -> AppResult<()> {
    let name = i.name.trim();
    if name.is_empty() || name.chars().count() > 40 {
        return Err(field("name", "名称 1 到 40 字"));
    }
    let domain = i
        .domain
        .trim()
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .trim_end_matches('/')
        .to_ascii_lowercase();
    if !valid_domain(&domain) {
        return Err(field("domain", "请填写域名，如 api.github.com"));
    }
    let header = i.header_name.trim();
    if header.is_empty()
        || header.len() > 64
        || !header
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return Err(field(
            "header_name",
            "请求头名只能是字母、数字和横线，如 Authorization",
        ));
    }
    if ["host", "content-length", "transfer-encoding", "connection"]
        .contains(&header.to_ascii_lowercase().as_str())
    {
        return Err(field("header_name", "不能使用这个请求头"));
    }
    let value = i.value.as_deref().map(str::trim).filter(|v| !v.is_empty());
    if value.is_some_and(|v| v.len() > 4000 || v.contains(['\r', '\n'])) {
        return Err(field("value", "值太长或含有换行"));
    }
    let enc = value.map(|v| state.crypto.encrypt(v)).transpose()?;
    let now = sql::now();
    match id {
        None => {
            let enc = enc.ok_or_else(|| field("value", "请填写凭证的值"))?;
            exec(
                &state.db.write,
                "INSERT INTO credentials (user_id, name, domain, header_name, value, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?)",
                vec![user.user.id.into(), name.into(), domain.into(), header.into(), enc.into(), now.clone().into(), now.into()],
            )
            .await
            .map_err(|e| if e.to_string().contains("UNIQUE") { field("name", "已有同名凭证") } else { e.into() })?;
        }
        Some(id) => {
            let r = exec(
                &state.db.write,
                "UPDATE credentials SET name = ?, domain = ?, header_name = ?, value = COALESCE(?, value), updated_at = ? WHERE id = ? AND user_id = ?",
                vec![name.into(), domain.into(), header.into(), enc.into(), now.into(), id.into(), user.user.id.into()],
            )
            .await
            .map_err(|e| if e.to_string().contains("UNIQUE") { field("name", "已有同名凭证") } else { e.into() })?;
            if r.rows_affected() == 0 {
                return Err(AppError::NotFound);
            }
        }
    }
    Ok(())
}

pub async fn delete_credential(state: &AppState, user: &CurrentUser, id: i64) -> AppResult<()> {
    let r = exec(
        &state.db.write,
        "DELETE FROM credentials WHERE id = ? AND user_id = ?",
        vec![id.into(), user.user.id.into()],
    )
    .await?;
    if r.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    Ok(())
}

pub async fn audit_log(state: &AppState, user: &CurrentUser) -> AppResult<Vec<api::EgressEntry>> {
    #[derive(FromQueryResult)]
    struct R {
        id: i64,
        url: String,
        status: Option<i64>,
        credential: Option<String>,
        blocked: bool,
        reason: Option<String>,
        created_at: String,
    }
    let rows: Vec<R> = all(
        &state.db.read,
        "SELECT id, url, status, credential, blocked, reason, created_at FROM egress_audit WHERE user_id = ? ORDER BY id DESC LIMIT 100",
        vec![user.user.id.into()],
    )
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| api::EgressEntry {
            id: r.id,
            url: r.url,
            status: r.status,
            credential: r.credential,
            blocked: r.blocked,
            reason: r.reason,
            created_at: r.created_at,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_ranges() {
        for ip in [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "::1",
            "fd00::1",
            "fe80::1",
            "::ffff:127.0.0.1",
        ] {
            assert!(is_private(ip.parse().expect("ip")), "{ip}");
        }
        for ip in ["8.8.8.8", "1.1.1.1", "2606:4700::1111"] {
            assert!(!is_private(ip.parse().expect("ip")), "{ip}");
        }
    }

    #[test]
    fn allowlist() {
        assert!(allowed("api.github.com", ""));
        assert!(allowed("api.github.com", "github.com, example.org"));
        assert!(allowed("github.com", "*.github.com"));
        assert!(!allowed("evilgithub.com", "github.com"));
        assert!(!allowed("example.com", "github.com"));
    }

    #[test]
    fn html_cleanup() {
        let t = html_to_text(
            "<html><head><style>a{}</style><script>alert(1)</script></head><body><h1>标题</h1><p>第一段&nbsp;文字</p><ul><li>甲</li><li>乙</li></ul></body></html>",
        );
        assert_eq!(t, "标题\n第一段 文字\n甲\n乙");
    }

    #[test]
    fn credential_placeholders() {
        assert_eq!(
            placeholders("https://a.com/x?k={{cred:甲}}&t={{cred: b }}&u={{cred:甲}}"),
            vec!["甲".to_string(), "b".to_string()]
        );
        assert!(placeholders("https://a.com/{{cred:open").is_empty());
        assert_eq!(pct("a b/&=~"), "a%20b%2F%26%3D~");
        assert!(host_matches("API.Example.com", "example.com"));
        assert!(!host_matches("badexample.com", "example.com"));
    }

    #[test]
    fn domains() {
        assert!(valid_domain("api.github.com"));
        assert!(!valid_domain("localhost"));
        assert!(!valid_domain("a b.com"));
    }
}

// ---------- 站点策略（管理员） ----------

#[derive(FromQueryResult)]
struct PolicyRow {
    id: i64,
    domain: String,
    level: String,
    note: String,
    updated_at: String,
}

pub async fn list_policies(state: &AppState) -> AppResult<Vec<api::SitePolicy>> {
    let rows: Vec<PolicyRow> = all(
        &state.db.read,
        "SELECT id, domain, level, note, updated_at FROM site_policies ORDER BY domain",
        vec![],
    )
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| api::SitePolicy {
            id: r.id,
            domain: r.domain,
            level: r.level,
            note: r.note,
            updated_at: r.updated_at,
        })
        .collect())
}

pub async fn save_policy(
    state: &AppState,
    id: Option<i64>,
    i: &api::SitePolicyInput,
) -> AppResult<api::SitePolicy> {
    let domain = i
        .domain
        .trim()
        .trim_start_matches("*.")
        .to_ascii_lowercase();
    if !valid_domain(&domain) {
        return Err(field("domain", "域名格式不对，如 example.com"));
    }
    if !["block", "public", "auth"].contains(&i.level.as_str()) {
        return Err(field("level", "级别只能是 block、public 或 auth"));
    }
    let note: String = i.note.trim().chars().take(200).collect();
    let now = sql::now();
    let r = match id {
        None => {
            exec(
                &state.db.write,
                "INSERT INTO site_policies (domain, level, note, updated_at) VALUES (?, ?, ?, ?) ON CONFLICT (domain) DO NOTHING",
                vec![domain.clone().into(), i.level.clone().into(), note.into(), now.into()],
            )
            .await?
        }
        Some(id) => exec(
            &state.db.write,
            "UPDATE site_policies SET domain = ?, level = ?, note = ?, updated_at = ? WHERE id = ?",
            vec![domain.clone().into(), i.level.clone().into(), note.into(), now.into(), id.into()],
        )
        .await
        .map_err(|e| {
            if e.to_string().contains("UNIQUE") {
                AppError::Conflict("这个域名已经有策略了".into())
            } else {
                e.into()
            }
        })?,
    };
    if r.rows_affected() == 0 {
        return Err(if id.is_some() {
            AppError::NotFound
        } else {
            AppError::Conflict("这个域名已经有策略了".into())
        });
    }
    list_policies(state)
        .await?
        .into_iter()
        .find(|p| p.domain == domain)
        .ok_or(AppError::NotFound)
}

pub async fn delete_policy(state: &AppState, id: i64) -> AppResult<()> {
    let r = exec(
        &state.db.write,
        "DELETE FROM site_policies WHERE id = ?",
        vec![id.into()],
    )
    .await?;
    if r.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    Ok(())
}
