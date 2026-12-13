//! 通知：会话里的系统提醒，以及飞书 / 企业微信 / 钉钉 / 通用 Webhook 推送。

use crate::error::AppResult;
use crate::sql::{self, exec};
use crate::{AppState, settings};
use base64::Engine;
use hmac::{Hmac, Mac};
use serde_json::{Value, json};
use sha2::Sha256;
use std::time::Duration;

/// 在会话里放一条系统提醒（不进入模型上下文）。
pub async fn notice(state: &AppState, conversation_id: i64, text: &str) -> AppResult<()> {
    let now = sql::now();
    exec(
        &state.db.write,
        "INSERT INTO messages (conversation_id, role, content, status, kind, created_at) VALUES (?, 'assistant', ?, 'done', 'notice', ?)",
        vec![conversation_id.into(), text.into(), now.clone().into()],
    )
    .await?;
    exec(
        &state.db.write,
        "UPDATE conversations SET updated_at = ? WHERE id = ?",
        vec![now.into(), conversation_id.into()],
    )
    .await?;
    Ok(())
}

/// 用户的“我的助手”主会话：没有就建一个，用于额度提醒等。
pub async fn user_notice(state: &AppState, user_id: i64, text: &str) -> AppResult<()> {
    #[derive(sea_orm::FromQueryResult)]
    struct R {
        id: i64,
    }
    let c: Option<R> = sql::one(
        &state.db.read,
        "SELECT id FROM conversations WHERE user_id = ? AND kind = 'chat' ORDER BY updated_at DESC LIMIT 1",
        vec![user_id.into()],
    )
    .await?;
    let id = match c {
        Some(c) => c.id,
        None => {
            let now = sql::now();
            exec(
                &state.db.write,
                "INSERT INTO conversations (user_id, assistant, title, created_at, updated_at) VALUES (?, 'mo', '系统提醒', ?, ?)",
                vec![user_id.into(), now.clone().into(), now.into()],
            )
            .await?
            .last_insert_id() as i64
        }
    };
    notice(state, id, text).await
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Feishu,
    Wecom,
    Dingtalk,
    Generic,
}

pub fn kind_of(url: &str) -> Kind {
    let host = url
        .trim()
        .trim_start_matches("https://")
        .split(['/', '?', ':'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if host.ends_with("feishu.cn") || host.ends_with("larksuite.com") {
        Kind::Feishu
    } else if host == "qyapi.weixin.qq.com" {
        Kind::Wecom
    } else if host == "oapi.dingtalk.com" {
        Kind::Dingtalk
    } else {
        Kind::Generic
    }
}

type HmacSha256 = Hmac<Sha256>;

fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// 生成请求地址与正文。`secret` 为空时不签名。
pub fn build(url: &str, text: &str, secret: &str, now_ms: i64) -> (String, Value) {
    let text: String = text.chars().take(3000).collect();
    match kind_of(url) {
        Kind::Feishu => {
            let mut body = json!({"msg_type": "text", "content": {"text": text}});
            if !secret.is_empty() {
                // 飞书：key = "timestamp\nsecret"，对空消息做 HMAC-SHA256。
                let ts = now_ms / 1000;
                let key = format!("{ts}\n{secret}");
                if let Ok(mac) = HmacSha256::new_from_slice(key.as_bytes()) {
                    body["timestamp"] = json!(ts.to_string());
                    body["sign"] = json!(b64(&mac.finalize().into_bytes()));
                }
            }
            (url.to_owned(), body)
        }
        Kind::Dingtalk => {
            let body = json!({"msgtype": "text", "text": {"content": text}});
            let mut u = url.to_owned();
            if !secret.is_empty()
                && let Ok(mut mac) = HmacSha256::new_from_slice(secret.as_bytes())
            {
                mac.update(format!("{now_ms}\n{secret}").as_bytes());
                let sign = b64(&mac.finalize().into_bytes());
                let enc: String = sign
                    .bytes()
                    .map(|b| match b {
                        b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                            (b as char).to_string()
                        }
                        _ => format!("%{b:02X}"),
                    })
                    .collect();
                u.push(if u.contains('?') { '&' } else { '?' });
                u.push_str(&format!("timestamp={now_ms}&sign={enc}"));
            }
            (u, body)
        }
        Kind::Wecom => (
            url.to_owned(),
            json!({"msgtype": "text", "text": {"content": text}}),
        ),
        Kind::Generic => (url.to_owned(), json!({"text": text})),
    }
}

/// 推送一条文本；失败只记日志，不影响任务结果。
pub async fn webhook(state: &AppState, url: &str, secret: &str, text: &str) -> bool {
    if url.trim().is_empty() || crate::llm::check_base_url(url, false).is_err() {
        return false;
    }
    let now_ms = time::OffsetDateTime::now_utc().unix_timestamp() * 1000;
    let (u, body) = build(url, text, secret, now_ms);
    match state
        .http
        .post(u)
        .json(&body)
        .timeout(Duration::from_secs(10))
        .send()
        .await
    {
        Ok(r) if r.status().is_success() => true,
        Ok(r) => {
            tracing::warn!(status = r.status().as_u16(), "Webhook 推送失败");
            false
        }
        Err(e) => {
            tracing::warn!(error = %e, "Webhook 推送失败");
            false
        }
    }
}

/// 推送到管理员在设置中心配置的 IM 机器人。
pub async fn admin(state: &AppState, text: &str) {
    let url = settings::get_string(state, "notify.im_webhook_url")
        .await
        .unwrap_or_default();
    if url.is_empty() {
        return;
    }
    let secret = settings::get_string(state, "notify.im_secret")
        .await
        .unwrap_or_default();
    webhook(state, &url, &secret, &format!("[mobot] {text}")).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_platforms() {
        assert_eq!(
            kind_of("https://open.feishu.cn/open-apis/bot/v2/hook/x"),
            Kind::Feishu
        );
        assert_eq!(
            kind_of("https://qyapi.weixin.qq.com/cgi-bin/webhook/send?key=1"),
            Kind::Wecom
        );
        assert_eq!(
            kind_of("https://oapi.dingtalk.com/robot/send?access_token=1"),
            Kind::Dingtalk
        );
        assert_eq!(kind_of("https://example.com/hook"), Kind::Generic);
        assert_eq!(kind_of("https://evil.com/open.feishu.cn"), Kind::Generic);
    }

    #[test]
    fn signs_feishu_and_dingtalk() {
        let (_, b) = build("https://open.feishu.cn/x", "hi", "sec", 1_700_000_000_000);
        assert_eq!(b["timestamp"], "1700000000");
        assert!(b["sign"].as_str().is_some_and(|s| s.len() == 44));
        let (u, b) = build(
            "https://oapi.dingtalk.com/robot/send?access_token=t",
            "hi",
            "sec",
            1_700_000_000_000,
        );
        assert!(u.contains("&timestamp=1700000000000&sign="));
        assert_eq!(b["text"]["content"], "hi");
        let (u, _) = build(
            "https://oapi.dingtalk.com/robot/send?access_token=t",
            "hi",
            "",
            1,
        );
        assert!(!u.contains("sign"));
    }
}
