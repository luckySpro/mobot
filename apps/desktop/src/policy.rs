//! 升级策略文件 policy.json：发布时用 updater 同一把 minisign 私钥签名。
//! 只有验签通过的策略才会被使用和缓存；网络失败、验签失败一律当作“未知”，绝不触发强制升级。

use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use semver::Version;
use serde::{Deserialize, Serialize};

pub const MAX_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Policy {
    /// 最新版本
    pub version: String,
    /// 最低可用版本；低于它必须升级
    pub minimum: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub pub_date: String,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    UpToDate,
    Optional,
    Required,
    Unknown,
}

pub(crate) fn ver(s: &str) -> Option<Version> {
    Version::parse(s.trim().trim_start_matches('v')).ok()
}

/// tauri 配置里的 pubkey 是整份 minisign 公钥文件的 base64；签名文件同理。
fn decode_text(b64: &str) -> Result<String, String> {
    let raw = B64
        .decode(b64.trim())
        .map_err(|_| "base64 解码失败".to_string())?;
    String::from_utf8(raw).map_err(|_| "不是文本".to_string())
}

pub fn verify(pubkey_b64: &str, body: &[u8], sig_b64: &str) -> Result<Policy, String> {
    if body.len() > MAX_BYTES {
        return Err("策略文件过大".into());
    }
    let key_text = decode_text(pubkey_b64)?;
    let key_line = key_text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with("untrusted comment"))
        .ok_or("公钥格式不对")?;
    let pk =
        minisign_verify::PublicKey::from_base64(key_line).map_err(|e| format!("公钥无效：{e}"))?;
    let sig = minisign_verify::Signature::decode(&decode_text(sig_b64)?)
        .map_err(|e| format!("签名格式不对：{e}"))?;
    pk.verify(body, &sig, false)
        .map_err(|_| "签名不匹配".to_string())?;
    let p: Policy =
        serde_json::from_slice(body).map_err(|_| "策略内容不是有效 JSON".to_string())?;
    let (v, m) = (
        ver(&p.version).ok_or("version 不是版本号")?,
        ver(&p.minimum).ok_or("minimum 不是版本号")?,
    );
    if m > v {
        return Err("minimum 不能高于 version".into());
    }
    Ok(p)
}

/// 和缓存合并：版本与最低版本都取较大者，旧镜像或离线不能把最低版本降下来。
pub fn merge(cached: Option<&Policy>, fresh: &Policy) -> Policy {
    let Some(c) = cached else {
        return fresh.clone();
    };
    let pick = |a: &str, b: &str| match (ver(a), ver(b)) {
        (Some(x), Some(y)) if x >= y => a.to_string(),
        (Some(_), None) => a.to_string(),
        _ => b.to_string(),
    };
    let version = pick(&c.version, &fresh.version);
    let newer_is_fresh = version == fresh.version;
    Policy {
        minimum: pick(&c.minimum, &fresh.minimum),
        notes: if newer_is_fresh {
            fresh.notes.clone()
        } else {
            c.notes.clone()
        },
        pub_date: if newer_is_fresh {
            fresh.pub_date.clone()
        } else {
            c.pub_date.clone()
        },
        version,
    }
}

pub fn decide(current: &str, p: Option<&Policy>) -> Status {
    let (Some(cur), Some(p)) = (ver(current), p) else {
        return Status::Unknown;
    };
    let (Some(latest), Some(min)) = (ver(&p.version), ver(&p.minimum)) else {
        return Status::Unknown;
    };
    if cur < min {
        Status::Required
    } else if cur < latest {
        Status::Optional
    } else {
        Status::UpToDate
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // 测试用密钥对，由 `tauri signer generate --ci -p ''` 生成，只用于单元测试。
    const PUB: &str = include_str!("../tests/fixtures/test.key.pub");
    const POLICY: &[u8] = include_bytes!("../tests/fixtures/policy.json");
    const SIG: &str = include_str!("../tests/fixtures/policy.json.sig");

    fn p(v: &str, m: &str) -> Policy {
        Policy {
            version: v.into(),
            minimum: m.into(),
            notes: String::new(),
            pub_date: String::new(),
        }
    }

    #[test]
    fn semver_not_string_order() {
        assert_eq!(
            decide("0.9.0", Some(&p("0.10.0", "0.1.0"))),
            Status::Optional
        );
        assert_eq!(
            decide("0.9.0", Some(&p("0.10.0", "0.10.0"))),
            Status::Required
        );
        assert_eq!(
            decide("0.10.0", Some(&p("0.10.0", "0.9.0"))),
            Status::UpToDate
        );
        assert_eq!(
            decide("1.0.0", Some(&p("0.10.0", "0.9.0"))),
            Status::UpToDate
        );
    }

    #[test]
    fn failure_never_forces() {
        assert_eq!(decide("0.1.0", None), Status::Unknown);
        assert_eq!(decide("0.1.0", Some(&p("x", "y"))), Status::Unknown);
    }

    #[test]
    fn cache_never_lowers_minimum() {
        let cached = p("0.5.0", "0.4.0");
        let old_mirror = p("0.3.0", "0.1.0");
        let m = merge(Some(&cached), &old_mirror);
        assert_eq!(m, p("0.5.0", "0.4.0"));
        let newer = p("0.6.0", "0.2.0");
        let m = merge(Some(&cached), &newer);
        assert_eq!((m.version.as_str(), m.minimum.as_str()), ("0.6.0", "0.4.0"));
    }

    #[test]
    fn verifies_signature_and_rejects_tampering() {
        let ok = verify(PUB, POLICY, SIG).expect("valid");
        assert_eq!(ok.minimum, "0.2.0");
        let mut tampered = POLICY.to_vec();
        let i = tampered.iter().position(|b| *b == b'2').unwrap();
        tampered[i] = b'1';
        assert!(verify(PUB, &tampered, SIG).is_err());
        assert!(verify(PUB, POLICY, "bm90IGEgc2ln").is_err());
        assert!(verify(PUB, &vec![b' '; MAX_BYTES + 1], SIG).is_err());
    }
}
