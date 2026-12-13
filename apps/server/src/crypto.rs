//! 敏感配置的加密存储（XChaCha20-Poly1305）。
//!
//! 主密钥优先取环境变量 `MOBOT_MASTER_KEY`（base64，32 字节）；没有时在数据目录生成
//! `master.key`（权限 0600）。丢失主密钥 = 已存密钥无法解密，需重新填写。

use anyhow::{Context, bail};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use chacha20poly1305::aead::{Aead, AeadCore, KeyInit, OsRng};
use chacha20poly1305::{Key, XChaCha20Poly1305, XNonce};
use std::path::Path;

const PREFIX: &str = "enc:v1:";

pub struct Crypto {
    cipher: XChaCha20Poly1305,
}

impl Crypto {
    pub fn from_key(key: &[u8; 32]) -> Self {
        Crypto {
            cipher: XChaCha20Poly1305::new(Key::from_slice(key)),
        }
    }

    pub fn load_or_create(data_dir: &Path) -> anyhow::Result<Self> {
        if let Ok(v) = std::env::var("MOBOT_MASTER_KEY") {
            return Self::from_b64(v.trim()).context("MOBOT_MASTER_KEY 无效");
        }
        let path = data_dir.join("master.key");
        if path.exists() {
            let s = std::fs::read_to_string(&path)
                .with_context(|| format!("读取 {}", path.display()))?;
            return Self::from_b64(s.trim()).with_context(|| format!("{} 无效", path.display()));
        }
        std::fs::create_dir_all(data_dir)?;
        let key = XChaCha20Poly1305::generate_key(&mut OsRng);
        write_private(&path, &B64.encode(key))?;
        tracing::warn!(path = %path.display(), "已生成新的主密钥，请离线备份");
        Ok(Crypto {
            cipher: XChaCha20Poly1305::new(&key),
        })
    }

    fn from_b64(s: &str) -> anyhow::Result<Self> {
        let bytes = B64.decode(s)?;
        let key: [u8; 32] = bytes
            .try_into()
            .map_err(|_| anyhow::anyhow!("主密钥必须是 32 字节"))?;
        Ok(Self::from_key(&key))
    }

    pub fn encrypt(&self, plain: &str) -> anyhow::Result<String> {
        let nonce = XChaCha20Poly1305::generate_nonce(&mut OsRng);
        let ct = self
            .cipher
            .encrypt(&nonce, plain.as_bytes())
            .map_err(|_| anyhow::anyhow!("加密失败"))?;
        let mut buf = nonce.to_vec();
        buf.extend_from_slice(&ct);
        Ok(format!("{PREFIX}{}", B64.encode(buf)))
    }

    pub fn decrypt(&self, stored: &str) -> anyhow::Result<String> {
        let Some(b) = stored.strip_prefix(PREFIX) else {
            bail!("不是密文")
        };
        let buf = B64.decode(b)?;
        if buf.len() < 24 {
            bail!("密文过短");
        }
        let (n, ct) = buf.split_at(24);
        let pt = self
            .cipher
            .decrypt(XNonce::from_slice(n), ct)
            .map_err(|_| anyhow::anyhow!("解密失败：主密钥不匹配或数据损坏"))?;
        Ok(String::from_utf8(pt)?)
    }
}

#[cfg(unix)]
fn write_private(path: &Path, content: &str) -> anyhow::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    f.write_all(content.as_bytes())?;
    Ok(())
}

#[cfg(not(unix))]
fn write_private(path: &Path, content: &str) -> anyhow::Result<()> {
    std::fs::write(path, content)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_tamper() {
        let c = Crypto::from_key(&[7u8; 32]);
        let e = c.encrypt("秘密").expect("encrypt");
        assert!(e.starts_with(PREFIX));
        assert_eq!(c.decrypt(&e).expect("decrypt"), "秘密");
        assert_ne!(c.encrypt("秘密").expect("encrypt"), e, "每次随机 nonce");
        let mut bad = e.clone();
        bad.pop();
        bad.push('A');
        assert!(c.decrypt(&bad).is_err());
        assert!(Crypto::from_key(&[8u8; 32]).decrypt(&e).is_err());
    }
}
