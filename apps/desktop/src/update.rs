//! 升级检查与安装（强制升级默认实现）：
//! - 启动约 3 秒后检查一次，之后每 6 小时检查；托盘菜单可手动检查。
//! - 先官方 GitHub Release，再镜像；10 秒超时，64 KB 上限。
//! - 只缓存验签通过的策略；合并时版本与最低版本取较大者。
//! - MOBOT_UPDATE_BASE 指向本地目录或 http 地址，供测试使用。

use crate::policy::{self, Policy, Status};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Manager, Runtime};

pub const REPO_RELEASES: &str = "https://github.com/luckySpro/mobot/releases";
const MIRROR: &str = "https://gh-proxy.com/";

#[derive(Debug, Clone, Serialize)]
pub struct State {
    pub current: String,
    pub status: Status,
    pub policy: Option<Policy>,
    /// 当前可用的升级方式：有 updater 公钥的发行版才能应用内升级
    pub can_install: bool,
    pub checked_at: Option<u64>,
    pub error: Option<String>,
}

pub struct Updates {
    pub state: Mutex<State>,
    pub pubkey: Option<String>,
    cache: PathBuf,
}

/// 读取升级来源：测试目录优先，其次官方，最后镜像。返回 policy.json 与 .sig 的地址对。
pub fn sources() -> Vec<String> {
    if let Ok(b) = std::env::var("MOBOT_UPDATE_BASE") {
        return vec![b.trim_end_matches('/').to_string()];
    }
    let official = format!("{REPO_RELEASES}/latest/download");
    vec![official.clone(), format!("{MIRROR}{official}")]
}

async fn fetch(url: &str) -> Result<Vec<u8>, String> {
    if let Some(path) = url
        .strip_prefix("file://")
        .or_else(|| (!url.contains("://")).then_some(url))
    {
        let b = std::fs::read(path).map_err(|e| e.to_string())?;
        return if b.len() > policy::MAX_BYTES {
            Err("过大".into())
        } else {
            Ok(b)
        };
    }
    let c = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .user_agent(concat!("mobot-desktop/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())?;
    let mut r = c.get(url).send().await.map_err(|e| e.to_string())?;
    if !r.status().is_success() {
        return Err(format!("HTTP {}", r.status()));
    }
    let mut out = Vec::new();
    while let Some(chunk) = r.chunk().await.map_err(|e| e.to_string())? {
        out.extend_from_slice(&chunk);
        if out.len() > policy::MAX_BYTES {
            return Err("过大".into());
        }
    }
    Ok(out)
}

impl Updates {
    pub fn new(current: &str, pubkey: Option<String>, data_dir: PathBuf) -> Self {
        let cache = data_dir.join("update-policy.json");
        // 缓存里存的是验签通过时的原文与签名，启动时重新验签再用。
        let cached = pubkey.as_deref().and_then(|k| load_cache(&cache, k));
        Updates {
            state: Mutex::new(State {
                current: current.into(),
                status: policy::decide(current, cached.as_ref()),
                policy: cached,
                can_install: pubkey.is_some(),
                checked_at: None,
                error: None,
            }),
            pubkey,
            cache,
        }
    }

    pub fn snapshot(&self) -> State {
        self.state
            .lock()
            .map(|s| s.clone())
            .unwrap_or_else(|e| e.into_inner().clone())
    }

    pub async fn check(&self) -> State {
        let Some(key) = self.pubkey.clone() else {
            let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
            s.error = Some("这个安装包没有升级签名，请到下载页面手动安装新版本".into());
            return s.clone();
        };
        let mut last_err = None;
        let mut fresh = None;
        for base in sources() {
            let got = async {
                let body = fetch(&format!("{base}/policy.json")).await?;
                let sig = fetch(&format!("{base}/policy.json.sig")).await?;
                let sig = String::from_utf8(sig).map_err(|_| "签名不是文本".to_string())?;
                policy::verify(&key, &body, &sig).map(|p| (p, body, sig))
            }
            .await;
            match got {
                Ok(v) => {
                    fresh = Some(v);
                    break;
                }
                Err(e) => last_err = Some(e),
            }
        }
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        s.checked_at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()
            .map(|d| d.as_secs());
        match fresh {
            Some((p, body, sig)) => {
                let mut entries = load_entries(&self.cache, &key);
                entries.push((
                    p.clone(),
                    Cached {
                        body: String::from_utf8_lossy(&body).into(),
                        sig,
                    },
                ));
                let entries = keep(entries);
                let _ = save_entries(&self.cache, &entries);
                let merged = policy::merge(s.policy.as_ref(), &merged(&entries).unwrap_or(p));
                s.status = policy::decide(&s.current, Some(&merged));
                s.policy = Some(merged);
                s.error = None;
            }
            None => {
                // 网络或验签失败：保留已有结论（可能来自缓存），不升级为强制。
                if s.policy.is_none() {
                    s.status = Status::Unknown;
                }
                s.error = last_err;
            }
        }
        s.clone()
    }
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Cached {
    body: String,
    sig: String,
}

/// 缓存文件：旧版本只存一份，现在最多两份（版本最高的一份、最低版本最高的一份）。
#[derive(serde::Deserialize)]
#[serde(untagged)]
enum CacheFile {
    Many(Vec<Cached>),
    One(Cached),
}

/// 读出缓存里每份签过名的策略，逐份重新验签，验不过的丢掉。
fn load_entries(path: &PathBuf, key: &str) -> Vec<(Policy, Cached)> {
    let Some(f) = std::fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice::<CacheFile>(&b).ok())
    else {
        return vec![];
    };
    let list = match f {
        CacheFile::Many(v) => v,
        CacheFile::One(c) => vec![c],
    };
    list.into_iter()
        .filter_map(|c| {
            policy::verify(key, c.body.as_bytes(), &c.sig)
                .ok()
                .map(|p| (p, c))
        })
        .collect()
}

fn merged(entries: &[(Policy, Cached)]) -> Option<Policy> {
    entries.iter().fold(None, |acc: Option<Policy>, (p, _)| {
        Some(policy::merge(acc.as_ref(), p))
    })
}

fn load_cache(path: &PathBuf, key: &str) -> Option<Policy> {
    merged(&load_entries(path, key))
}

/// 只留两份原文：版本最高的和最低版本最高的。合并结果不是签过名的原文，不能直接存；
/// 存这两份，重启后各自验签再合并，提高过的最低版本就不会丢。
fn keep(entries: Vec<(Policy, Cached)>) -> Vec<(Policy, Cached)> {
    let key = |s: &str| policy::ver(s);
    let by_version = entries
        .iter()
        .max_by(|a, b| key(&a.0.version).cmp(&key(&b.0.version)))
        .cloned();
    let by_minimum = entries
        .iter()
        .max_by(|a, b| key(&a.0.minimum).cmp(&key(&b.0.minimum)))
        .cloned();
    let mut out: Vec<(Policy, Cached)> = by_version.into_iter().collect();
    if let Some(m) = by_minimum
        && !out.iter().any(|(_, c)| c.body == m.1.body)
    {
        out.push(m);
    }
    out
}

fn save_entries(path: &PathBuf, entries: &[(Policy, Cached)]) -> std::io::Result<()> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let list: Vec<&Cached> = entries.iter().map(|(_, c)| c).collect();
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_vec(&list).unwrap_or_default())?;
    std::fs::rename(tmp, path)
}

#[derive(Clone, Serialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Progress {
    Started { total: Option<u64> },
    Chunk { downloaded: u64 },
    Verifying,
    Installing,
}

/// 下载、验签、安装并重启。签名校验由 updater 插件完成，失败直接返回错误，不会安装。
#[cfg(desktop)]
pub async fn install<R: Runtime>(
    app: &AppHandle<R>,
    on: tauri::ipc::Channel<Progress>,
) -> Result<(), String> {
    use tauri_plugin_updater::UpdaterExt;
    let mut endpoints = Vec::new();
    for base in sources() {
        // 升级插件只支持 http(s)：本地目录只能用来检查策略。
        if let Ok(u) = url::Url::parse(&format!("{base}/latest.json"))
            && matches!(u.scheme(), "http" | "https")
        {
            endpoints.push(u);
        }
    }
    if endpoints.is_empty() {
        return Err(
            "MOBOT_UPDATE_BASE 是本地目录时只能检查更新；要测试安装，请在该目录启动一个 http 服务并改用 http 地址"
                .into(),
        );
    }
    let updater = app
        .updater_builder()
        .endpoints(endpoints)
        .map_err(|e| e.to_string())?
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())?;
    let update = updater
        .check()
        .await
        .map_err(|e| format!("检查更新失败：{e}"))?
        .ok_or("服务器上没有可用的新版本")?;
    let mut downloaded = 0u64;
    let mut started = false;
    update
        .download_and_install(
            |chunk, total| {
                if !started {
                    started = true;
                    let _ = on.send(Progress::Started { total });
                }
                downloaded += chunk as u64;
                let _ = on.send(Progress::Chunk { downloaded });
            },
            || {
                let _ = on.send(Progress::Verifying);
            },
        )
        .await
        .map_err(|e| format!("下载或安装失败：{e}"))?;
    let _ = on.send(Progress::Installing);
    app.restart();
}

pub fn data_dir<R: Runtime>(app: &AppHandle<R>) -> PathBuf {
    app.path()
        .app_data_dir()
        .unwrap_or_else(|_| std::env::temp_dir().join("mobot-desktop"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(v: &str, m: &str) -> (Policy, Cached) {
        (
            Policy {
                version: v.into(),
                minimum: m.into(),
                notes: String::new(),
                pub_date: String::new(),
            },
            Cached {
                body: format!("{v}/{m}"),
                sig: String::new(),
            },
        )
    }

    #[test]
    fn keeps_raised_minimum_alongside_newer_version() {
        // 缓存里最低版本 0.4.0；新拿到的版本更高但最低版本只有 0.2.0：两份都要留。
        let kept = keep(vec![e("0.5.0", "0.4.0"), e("0.6.0", "0.2.0")]);
        assert_eq!(kept.len(), 2);
        let m = merged(&kept).unwrap();
        assert_eq!((m.version.as_str(), m.minimum.as_str()), ("0.6.0", "0.4.0"));
        // 同一份既是最高版本又是最高最低版本：只留一份。
        let kept = keep(vec![e("0.5.0", "0.4.0"), e("0.6.0", "0.6.0")]);
        assert_eq!(kept.len(), 1);
        // 历史上多份也只留两份。
        let kept = keep(vec![
            e("0.3.0", "0.1.0"),
            e("0.5.0", "0.5.0"),
            e("0.7.0", "0.2.0"),
        ]);
        assert_eq!(kept.len(), 2);
    }
}
