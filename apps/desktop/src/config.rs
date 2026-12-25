//! 本机配置：连接哪台 mobot 服务器。保存在系统的应用配置目录里。

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use url::Url;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Config {
    /// 服务器地址，只保留协议、主机和端口，如 https://mobot.example.com
    pub server: Option<String>,
}

pub fn path(dir: &Path) -> PathBuf {
    dir.join("config.json")
}

pub fn load(dir: &Path) -> Config {
    std::fs::read(path(dir))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

/// 原子写入：先写临时文件再改名，避免写到一半断电留下坏文件。
pub fn save(dir: &Path, c: &Config) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join("config.json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(c).unwrap_or_default())?;
    std::fs::rename(tmp, path(dir))
}

/// 本机或局域网地址可以用 http，其余必须 https。
fn plain_http_ok(host: &url::Host<&str>) -> bool {
    match host {
        url::Host::Domain(d) => *d == "localhost" || d.ends_with(".local"),
        url::Host::Ipv4(ip) => ip.is_loopback() || ip.is_private() || ip.is_link_local(),
        // 唯一本地地址 fc00::/7（fc 和 fd 开头都算）。
        url::Host::Ipv6(ip) => {
            ip.is_loopback() || (ip.segments()[0] & 0xfe00) == 0xfc00 || ip.is_unicast_link_local()
        }
    }
}

/// 把用户输入整理成服务器源地址。没写协议时默认 https。
pub fn normalize_server(input: &str) -> Result<Url, String> {
    let s = input.trim().trim_end_matches('/');
    if s.is_empty() {
        return Err("请填写服务器地址".into());
    }
    let with_scheme = if s.contains("://") {
        s.to_string()
    } else {
        format!("https://{s}")
    };
    let u = Url::parse(&with_scheme)
        .map_err(|_| "地址格式不对，例如 https://mobot.example.com".to_string())?;
    let host = u.host().ok_or("地址里没有主机名")?;
    match u.scheme() {
        "https" => {}
        "http" if plain_http_ok(&host) => {}
        "http" => return Err("公网地址必须使用 https".into()),
        _ => return Err("只支持 http 或 https 地址".into()),
    }
    if !u.username().is_empty() || u.password().is_some() {
        return Err("地址里不能带用户名或密码".into());
    }
    let origin = u.origin().ascii_serialization();
    Url::parse(&format!("{origin}/")).map_err(|e| e.to_string())
}

/// 两个地址是否同源（协议、主机、端口都相同）。
pub fn same_origin(a: &Url, b: &Url) -> bool {
    a.origin() == b.origin()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_and_restricts_http() {
        assert_eq!(
            normalize_server("mobot.example.com/").unwrap().as_str(),
            "https://mobot.example.com/"
        );
        assert_eq!(
            normalize_server(" https://a.com:8443/x/y ")
                .unwrap()
                .as_str(),
            "https://a.com:8443/"
        );
        assert!(normalize_server("http://127.0.0.1:8080").is_ok());
        assert!(normalize_server("http://[fd12::1]:8080").is_ok());
        assert!(normalize_server("http://[fc00::5]").is_ok());
        assert!(normalize_server("http://[2001:db8::1]").is_err());
        assert!(normalize_server("http://192.168.1.5").is_ok());
        assert!(normalize_server("http://nas.local:8080").is_ok());
        assert!(normalize_server("http://mobot.example.com").is_err());
        assert!(normalize_server("ftp://a.com").is_err());
        assert!(normalize_server("https://u:p@a.com").is_err());
        assert!(normalize_server("").is_err());
    }

    #[test]
    fn saves_atomically() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(load(d.path()), Config::default());
        let c = Config {
            server: Some("https://a.com/".into()),
        };
        save(d.path(), &c).unwrap();
        assert_eq!(load(d.path()), c);
        std::fs::write(path(d.path()), b"{broken").unwrap();
        assert_eq!(load(d.path()), Config::default());
    }
}
