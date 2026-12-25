//! 网页推送（Web Push）：RFC 8291 加密（aes128gcm）+ RFC 8292 VAPID。
//!
//! 不需要苹果 / 谷歌开发者账号：浏览器（含添加到主屏幕的 iOS 16.4+ 网页、安卓 Chrome、
//! 桌面 Chrome / Edge / Firefox / Safari）给出订阅地址，服务端用自己的 VAPID 密钥签名后投递。
//! 密钥第一次用到时生成，加密存在 server_keys 表里。

use crate::error::{AppError, AppResult};
use crate::sql::{self, all, exec, one};
use crate::{AppState, settings};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use ring::rand::{SecureRandom, SystemRandom};
use ring::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair};
use ring::{aead, agreement, hkdf};
use sea_orm::FromQueryResult;
use serde_json::json;

/// 单条记录长度上限（RFC 8188 的 rs），通知正文远小于它。
const RS: u32 = 4096;
/// 推送服务保存消息的最长时间（秒）。
const TTL: &str = "86400";

struct Len(usize);

impl hkdf::KeyType for Len {
    fn len(&self) -> usize {
        self.0
    }
}

fn hkdf_expand(prk: &hkdf::Prk, info: &[u8], len: usize) -> Result<Vec<u8>, String> {
    let mut out = vec![0u8; len];
    prk.expand(&[info], Len(len))
        .and_then(|okm| okm.fill(&mut out))
        .map_err(|_| "hkdf".to_string())?;
    Ok(out)
}

/// 按 RFC 8291 加密：返回完整的请求体（头部 + 密文）。
/// ECDH 共享密钥由调用方算好，便于用 RFC 附录 A 的示例向量测试。
fn seal(
    plain: &[u8],
    ua_public: &[u8],
    auth_secret: &[u8],
    as_public: &[u8],
    ecdh: &[u8],
    salt: [u8; 16],
) -> Result<Vec<u8>, String> {
    // IKM = HKDF(auth_secret, ecdh, "WebPush: info\0" || ua_public || as_public, 32)
    let prk_key = hkdf::Salt::new(hkdf::HKDF_SHA256, auth_secret).extract(ecdh);
    let mut key_info = b"WebPush: info\0".to_vec();
    key_info.extend_from_slice(ua_public);
    key_info.extend_from_slice(as_public);
    let ikm = hkdf_expand(&prk_key, &key_info, 32)?;

    let prk = hkdf::Salt::new(hkdf::HKDF_SHA256, &salt).extract(&ikm);
    let cek = hkdf_expand(&prk, b"Content-Encoding: aes128gcm\0", 16)?;
    let nonce = hkdf_expand(&prk, b"Content-Encoding: nonce\0", 12)?;

    let key = aead::LessSafeKey::new(
        aead::UnboundKey::new(&aead::AES_128_GCM, &cek).map_err(|_| "cek".to_string())?,
    );
    let mut record = plain.to_vec();
    // 只有一条记录，结尾分隔符是 0x02。
    record.push(2);
    if record.len() + 16 > RS as usize {
        return Err("通知内容太长".into());
    }
    let nonce = aead::Nonce::try_assume_unique_for_key(&nonce).map_err(|_| "nonce".to_string())?;
    key.seal_in_place_append_tag(nonce, aead::Aad::empty(), &mut record)
        .map_err(|_| "加密失败".to_string())?;

    let mut body = Vec::with_capacity(16 + 4 + 1 + 65 + record.len());
    body.extend_from_slice(&salt);
    body.extend_from_slice(&RS.to_be_bytes());
    body.push(as_public.len() as u8);
    body.extend_from_slice(as_public);
    body.extend_from_slice(&record);
    Ok(body)
}

fn encrypt(plain: &[u8], ua_public: &[u8], auth_secret: &[u8]) -> Result<Vec<u8>, String> {
    if ua_public.len() != 65 || auth_secret.len() != 16 {
        return Err("订阅密钥长度不对".into());
    }
    let rng = SystemRandom::new();
    let as_private = agreement::EphemeralPrivateKey::generate(&agreement::ECDH_P256, &rng)
        .map_err(|_| "生成临时密钥失败".to_string())?;
    let as_public = as_private
        .compute_public_key()
        .map_err(|_| "生成临时公钥失败".to_string())?
        .as_ref()
        .to_vec();
    let peer = agreement::UnparsedPublicKey::new(&agreement::ECDH_P256, ua_public);
    let ecdh = agreement::agree_ephemeral(as_private, &peer, |s| s.to_vec())
        .map_err(|_| "订阅公钥无效".to_string())?;
    let mut salt = [0u8; 16];
    rng.fill(&mut salt).map_err(|_| "随机数失败".to_string())?;
    seal(plain, ua_public, auth_secret, &as_public, &ecdh, salt)
}

/// VAPID 的 JWT（ES256）。aud 是推送服务的源。
fn vapid_jwt(
    key: &EcdsaKeyPair,
    endpoint: &str,
    subject: &str,
    now: i64,
) -> Result<String, String> {
    let url = reqwest::Url::parse(endpoint).map_err(|_| "订阅地址无效".to_string())?;
    let aud = url.origin().ascii_serialization();
    let header = B64.encode(br#"{"typ":"JWT","alg":"ES256"}"#);
    let claims = B64.encode(
        json!({"aud": aud, "exp": now + 12 * 3600, "sub": subject})
            .to_string()
            .as_bytes(),
    );
    let input = format!("{header}.{claims}");
    let sig = key
        .sign(&SystemRandom::new(), input.as_bytes())
        .map_err(|_| "签名失败".to_string())?;
    Ok(format!("{input}.{}", B64.encode(sig.as_ref())))
}

#[derive(FromQueryResult)]
struct KeyRow {
    value: String,
}

/// 服务端 VAPID 密钥；没有就生成一把。
async fn vapid_key(state: &AppState) -> AppResult<EcdsaKeyPair> {
    let rng = SystemRandom::new();
    let row: Option<KeyRow> = one(
        &state.db.write,
        "SELECT value FROM server_keys WHERE name = 'vapid'",
        vec![],
    )
    .await?;
    let pkcs8 = match row {
        Some(r) => B64
            .decode(state.crypto.decrypt(&r.value)?)
            .map_err(|e| AppError::Internal(anyhow::anyhow!(e)))?,
        None => {
            let doc = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng)
                .map_err(|_| AppError::Internal(anyhow::anyhow!("生成 VAPID 密钥失败")))?;
            let enc = state.crypto.encrypt(&B64.encode(doc.as_ref()))?;
            // 并发时只留第一把。
            exec(
                &state.db.write,
                "INSERT OR IGNORE INTO server_keys (name, value, created_at) VALUES ('vapid', ?, ?)",
                vec![enc.into(), sql::now().into()],
            )
            .await?;
            return Box::pin(vapid_key(state)).await;
        }
    };
    EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &pkcs8, &rng)
        .map_err(|_| AppError::Internal(anyhow::anyhow!("VAPID 密钥损坏")))
}

/// 给浏览器订阅用的公钥（base64url，未压缩点）。
pub async fn public_key(state: &AppState) -> AppResult<String> {
    Ok(B64.encode(vapid_key(state).await?.public_key().as_ref()))
}

/// 订阅地址必须是公网 https，防止借推送去打内网。
pub fn check_endpoint(endpoint: &str) -> Result<(), String> {
    if !endpoint.starts_with("https://") || endpoint.len() > 1024 {
        return Err("订阅地址必须是 https".into());
    }
    crate::llm::check_base_url(endpoint, false)
}

/// 发送用的客户端：先解析域名、确认每个地址都不是内网或本机，再把连接固定到检查过的地址，
/// 并且不跟随跳转，免得公网地址解析或跳转到内网服务。
async fn pinned_client(endpoint: &str) -> Result<reqwest::Client, String> {
    let url = reqwest::Url::parse(endpoint).map_err(|_| "订阅地址格式不对".to_string())?;
    let host = url
        .host_str()
        .ok_or_else(|| "订阅地址缺少域名".to_string())?
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_owned();
    let port = url.port_or_known_default().unwrap_or(443);
    let addrs: Vec<std::net::SocketAddr> = tokio::net::lookup_host((host.as_str(), port))
        .await
        .map_err(|_| format!("解析不到 {host}"))?
        .collect();
    let first = *addrs.first().ok_or_else(|| format!("解析不到 {host}"))?;
    if addrs.iter().any(|a| crate::egress::is_private(a.ip())) {
        return Err("推送地址指向内网或本机，已拒绝".into());
    }
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .resolve(&host, first)
        .connect_timeout(std::time::Duration::from_secs(8))
        .timeout(std::time::Duration::from_secs(10))
        .user_agent(concat!("mobot/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| format!("推送客户端初始化失败：{e}"))
}

pub async fn subscribe(
    state: &AppState,
    user_id: i64,
    endpoint: &str,
    p256dh: &str,
    auth: &str,
    label: &str,
) -> AppResult<()> {
    check_endpoint(endpoint).map_err(|m| crate::error::field("endpoint", m))?;
    let ok = matches!(B64.decode(p256dh.trim_end_matches('=')), Ok(k) if k.len() == 65)
        && matches!(B64.decode(auth.trim_end_matches('=')), Ok(a) if a.len() == 16);
    if !ok {
        return Err(crate::error::field("keys", "订阅密钥格式不对"));
    }
    let label: String = label.chars().take(80).collect();
    // 同一个地址换了账号登录，归新账号。
    exec(
        &state.db.write,
        "INSERT INTO push_subscriptions (user_id, endpoint, p256dh, auth, label, created_at) VALUES (?, ?, ?, ?, ?, ?)
         ON CONFLICT(endpoint) DO UPDATE SET user_id = excluded.user_id, p256dh = excluded.p256dh, auth = excluded.auth,
                                             label = excluded.label, failures = 0",
        vec![
            user_id.into(),
            endpoint.into(),
            p256dh.trim_end_matches('=').into(),
            auth.trim_end_matches('=').into(),
            label.into(),
            sql::now().into(),
        ],
    )
    .await?;
    Ok(())
}

pub async fn unsubscribe(state: &AppState, user_id: i64, endpoint: &str) -> AppResult<()> {
    exec(
        &state.db.write,
        "DELETE FROM push_subscriptions WHERE user_id = ? AND endpoint = ?",
        vec![user_id.into(), endpoint.into()],
    )
    .await?;
    Ok(())
}

pub async fn count(state: &AppState, user_id: i64) -> AppResult<i64> {
    Ok(crate::sql::scalar(
        &state.db.read,
        "SELECT COUNT(*) AS v FROM push_subscriptions WHERE user_id = ?",
        vec![user_id.into()],
    )
    .await?)
}

#[derive(FromQueryResult)]
struct SubRow {
    id: i64,
    endpoint: String,
    p256dh: String,
    auth: String,
}

/// 投递一条。返回 Ok(true) 表示订阅已失效（404 / 410），应删除。
async fn deliver(
    key: &EcdsaKeyPair,
    subject: &str,
    s: &SubRow,
    payload: &[u8],
) -> Result<bool, String> {
    check_endpoint(&s.endpoint)?;
    let ua = B64.decode(&s.p256dh).map_err(|_| "p256dh".to_string())?;
    let auth = B64.decode(&s.auth).map_err(|_| "auth".to_string())?;
    let body = encrypt(payload, &ua, &auth)?;
    let jwt = vapid_jwt(
        key,
        &s.endpoint,
        subject,
        jiff::Timestamp::now().as_second(),
    )?;
    let k = B64.encode(key.public_key().as_ref());
    let res = pinned_client(&s.endpoint)
        .await?
        .post(&s.endpoint)
        .header("TTL", TTL)
        .header("Urgency", "high")
        .header("Content-Encoding", "aes128gcm")
        .header("Content-Type", "application/octet-stream")
        .header("Authorization", format!("vapid t={jwt}, k={k}"))
        .body(body)
        .send()
        .await
        .map_err(|e| format!("连不上推送服务：{e}"))?;
    match res.status().as_u16() {
        200..=299 => Ok(false),
        404 | 410 => Ok(true),
        c => Err(format!("推送服务返回 {c}")),
    }
}

/// 给用户的所有设备推送一条通知。失败只记日志；连续失败 5 次的订阅会被删掉。
pub async fn send(state: &AppState, user_id: i64, title: &str, body: &str, url: &str) {
    if let Err(e) = try_send(state, user_id, title, body, url).await {
        tracing::warn!(error = %e, "网页推送失败");
    }
}

/// 返回成功送达的设备数。
pub async fn try_send(
    state: &AppState,
    user_id: i64,
    title: &str,
    body: &str,
    url: &str,
) -> AppResult<usize> {
    if !settings::get_bool(state, "notify.web_push").await? {
        return Ok(0);
    }
    let subs: Vec<SubRow> = all(
        &state.db.read,
        "SELECT id, endpoint, p256dh, auth FROM push_subscriptions WHERE user_id = ?",
        vec![user_id.into()],
    )
    .await?;
    if subs.is_empty() {
        return Ok(0);
    }
    let key = vapid_key(state).await?;
    let mut subject = settings::get_string(state, "notify.push_subject").await?;
    if !mobot_core::settings::push_contact_ok(&subject) {
        // 旧版本存下的值可能不合规：推送服务会拒收，不能让设备因此被当成失效删掉。
        tracing::warn!(subject = %subject, "推送联系方式格式不对，改用默认值");
        subject = "mailto:473276@qq.com".into();
    }
    let body: String = body.chars().take(300).collect();
    let payload = json!({"title": title, "body": body, "url": url}).to_string();
    let mut ok = 0;
    for s in subs {
        match deliver(&key, &subject, &s, payload.as_bytes()).await {
            Ok(false) => {
                ok += 1;
                exec(
                    &state.db.write,
                    "UPDATE push_subscriptions SET failures = 0, last_ok_at = ? WHERE id = ?",
                    vec![sql::now().into(), s.id.into()],
                )
                .await?;
            }
            Ok(true) => {
                exec(
                    &state.db.write,
                    "DELETE FROM push_subscriptions WHERE id = ?",
                    vec![s.id.into()],
                )
                .await?;
            }
            Err(e) => {
                tracing::warn!(error = %e, sub = s.id, "推送失败");
                exec(
                    &state.db.write,
                    "UPDATE push_subscriptions SET failures = failures + 1 WHERE id = ?",
                    vec![s.id.into()],
                )
                .await?;
                exec(
                    &state.db.write,
                    "DELETE FROM push_subscriptions WHERE id = ? AND failures >= 5",
                    vec![s.id.into()],
                )
                .await?;
            }
        }
    }
    Ok(ok)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use ring::signature::{ECDSA_P256_SHA256_FIXED, UnparsedPublicKey};

    /// RFC 8291 附录 A 的示例向量。
    #[test]
    fn matches_rfc8291_example() {
        let d = |x: &str| B64.decode(x).unwrap();
        let as_private = d("yfWPiYE-n46HLnH0KqZOF1fJJU3MYrct3AELtAQ-oRw");
        let as_public = d(
            "BP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A8",
        );
        let ua_public = d(
            "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4",
        );
        let auth = d("BTBZMqHH6r4Tts7J_aSIgg");
        let salt: [u8; 16] = d("DGv6ra1nlYgDCS1FRnbzlw").try_into().unwrap();
        let sk = p256::SecretKey::from_slice(&as_private).unwrap();
        let pk = p256::PublicKey::from_sec1_bytes(&ua_public).unwrap();
        let ecdh = p256::ecdh::diffie_hellman(sk.to_nonzero_scalar(), pk.as_affine());
        let body = seal(
            b"When I grow up, I want to be a watermelon",
            &ua_public,
            &auth,
            &as_public,
            ecdh.raw_secret_bytes(),
            salt,
        )
        .unwrap();
        assert_eq!(
            B64.encode(body),
            "DGv6ra1nlYgDCS1FRnbzlwAAEABBBP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A_yl95bQpu6cVPTpK4Mqgkf1CXztLVBSt2Ks3oZwbuwXPXLWyouBWLVWGNWQexSgSxsj_Qulcy4a-fN"
        );
    }

    #[test]
    fn rejects_bad_keys_and_long_payloads() {
        let rng = SystemRandom::new();
        let ua = agreement::EphemeralPrivateKey::generate(&agreement::ECDH_P256, &rng).unwrap();
        let ua_public = ua.compute_public_key().unwrap().as_ref().to_vec();
        let auth = [7u8; 16];
        assert!(encrypt(b"hi", &ua_public, &auth).unwrap().len() > 86);
        assert!(encrypt(b"hi", &ua_public[..64], &auth).is_err());
        assert!(encrypt(&[b'x'; 5000], &ua_public, &auth).is_err());
    }

    #[test]
    fn vapid_jwt_verifies_and_targets_the_push_origin() {
        let rng = SystemRandom::new();
        let doc = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
        let key =
            EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, doc.as_ref(), &rng).unwrap();
        let jwt = vapid_jwt(
            &key,
            "https://fcm.googleapis.com/fcm/send/abc",
            "mailto:x@example.com",
            1000,
        )
        .unwrap();
        let parts: Vec<&str> = jwt.split('.').collect();
        assert_eq!(parts.len(), 3);
        let claims: serde_json::Value =
            serde_json::from_slice(&B64.decode(parts[1]).unwrap()).unwrap();
        assert_eq!(claims["aud"], "https://fcm.googleapis.com");
        assert_eq!(claims["exp"], 1000 + 12 * 3600);
        let sig = B64.decode(parts[2]).unwrap();
        UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, key.public_key().as_ref())
            .verify(format!("{}.{}", parts[0], parts[1]).as_bytes(), &sig)
            .unwrap();
    }

    #[test]
    fn endpoints_must_be_public_https() {
        assert!(check_endpoint("https://fcm.googleapis.com/fcm/send/x").is_ok());
        assert!(check_endpoint("http://fcm.googleapis.com/x").is_err());
        assert!(check_endpoint("https://127.0.0.1/x").is_err());
        assert!(check_endpoint("https://10.0.0.2/x").is_err());
    }
}
