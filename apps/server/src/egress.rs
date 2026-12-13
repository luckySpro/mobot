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
use std::sync::atomic::{AtomicU32, Ordering};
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
}

impl Fetcher {
    async fn audit(
        &self,
        url: &str,
        status: Option<u16>,
        cred: Option<&str>,
        blocked: bool,
        reason: Option<&str>,
        bytes: Option<usize>,
    ) {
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
        if !self.inject_credentials {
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
        let mut url = match reqwest::Url::parse(raw.trim()) {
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
            description: "用 GET 抓取一个网页或接口，返回纯文本（HTML 会转成文字，最长约 2 万字）。需要登录的网站，服务端会自动带上用户保存的凭证。",
            parameters: json!({"type": "object", "properties": {"url": {"type": "string", "description": "完整的 http(s) 地址"}}, "required": ["url"]}),
        }]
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
    fn domains() {
        assert!(valid_domain("api.github.com"));
        assert!(!valid_domain("localhost"));
        assert!(!valid_domain("a b.com"));
    }
}
