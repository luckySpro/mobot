//! B 类技能脚本沙箱：Docker + gVisor（runsc），断网、只读、非 root、限内存 / CPU / 进程数 / 时长。
//!
//! 技能 zip 解压到临时目录后只读挂进容器；脚本输出截断后交回模型。默认关闭，需要管理员在设置中心开启。

use crate::llm::{ToolSpec, Tools};
use crate::{AppState, settings};
use futures_util::future::BoxFuture;
use mobot_api_types as api;
use serde_json::{Value, json};
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

const MAX_FILES: usize = 500;
const MAX_TOTAL: u64 = 20 * 1024 * 1024;
const MAX_OUTPUT: usize = 20_000;
const MAX_RUNS: u32 = 5;

#[derive(Debug, Clone)]
pub struct Cfg {
    pub runtime: String,
    pub image: String,
    pub memory_mb: i64,
    pub cpus: i64,
    pub timeout_secs: i64,
}

pub async fn cfg(state: &AppState) -> Option<Cfg> {
    let on = settings::get(state, "egress.sandbox_enabled")
        .await
        .ok()?
        .as_bool()
        .unwrap_or(false);
    if !on {
        return None;
    }
    Some(Cfg {
        runtime: settings::get_string(state, "egress.sandbox_runtime")
            .await
            .ok()?,
        image: settings::get_string(state, "egress.sandbox_image")
            .await
            .ok()?,
        memory_mb: settings::get_i64(state, "egress.sandbox_memory_mb")
            .await
            .ok()?,
        cpus: settings::get_i64(state, "egress.sandbox_cpus").await.ok()?,
        timeout_secs: settings::get_i64(state, "egress.sandbox_timeout_secs")
            .await
            .ok()?,
    })
}

/// 安全解压：拒绝绝对路径、`..`、符号链接，限制文件数和总大小。返回相对路径列表。
pub fn safe_extract(bundle: &[u8], dest: &Path) -> Result<Vec<String>, String> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bundle))
        .map_err(|_| "技能包不是有效的 zip".to_string())?;
    if z.len() > MAX_FILES {
        return Err("技能包文件太多".into());
    }
    let mut total = 0u64;
    let mut names = vec![];
    for i in 0..z.len() {
        let mut f = z.by_index(i).map_err(|_| "技能包损坏".to_string())?;
        if f.is_symlink() {
            return Err("技能包里不能有符号链接".into());
        }
        let rel = f.enclosed_name().ok_or("技能包里有不安全的路径")?;
        if rel.components().any(|c| !matches!(c, Component::Normal(_))) {
            return Err("技能包里有不安全的路径".into());
        }
        let out = dest.join(&rel);
        if f.is_dir() {
            std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            continue;
        }
        total += f.size();
        if total > MAX_TOTAL {
            return Err("技能包解压后超过 20 MB".into());
        }
        if let Some(p) = out.parent() {
            std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
        }
        let mut buf = Vec::new();
        (&mut f)
            .take(MAX_TOTAL)
            .read_to_end(&mut buf)
            .map_err(|e| e.to_string())?;
        std::fs::write(&out, buf).map_err(|e| e.to_string())?;
        names.push(rel.to_string_lossy().replace('\\', "/"));
    }
    Ok(names)
}

/// 去掉 zip 顶层的公共目录，返回脚本在挂载目录里的相对路径。
pub fn resolve_script(files: &[String], wanted: &str) -> Option<String> {
    let wanted = wanted
        .trim()
        .trim_start_matches("./")
        .trim_start_matches('/');
    if wanted.is_empty() || wanted.split('/').any(|p| p == "..") {
        return None;
    }
    files
        .iter()
        .find(|f| *f == wanted || f.ends_with(&format!("/{wanted}")))
        .cloned()
}

pub fn interpreter(path: &str) -> Option<&'static str> {
    let p = path.to_ascii_lowercase();
    if p.ends_with(".py") {
        Some("python3")
    } else if p.ends_with(".sh") {
        Some("sh")
    } else if p.ends_with(".js") || p.ends_with(".mjs") {
        Some("node")
    } else {
        None
    }
}

/// docker run 参数。全部用参数数组，不经过 shell。
pub fn docker_args(c: &Cfg, dir: &Path, script: &str, args: &[String]) -> Vec<String> {
    let mut v: Vec<String> = vec!["run".into(), "--rm".into(), "-i".into()];
    if !c.runtime.trim().is_empty() {
        v.push(format!("--runtime={}", c.runtime.trim()));
    }
    v.extend([
        "--network=none".into(),
        "--read-only".into(),
        "--tmpfs".into(),
        "/tmp:rw,size=64m,mode=1777".into(),
        format!("--memory={}m", c.memory_mb),
        format!("--memory-swap={}m", c.memory_mb),
        format!("--cpus={}", c.cpus),
        "--pids-limit=128".into(),
        "--cap-drop=ALL".into(),
        "--security-opt=no-new-privileges".into(),
        "--user=65534:65534".into(),
        "-e".into(),
        "HOME=/tmp".into(),
        "-v".into(),
        format!("{}:/skill:ro", dir.display()),
        "-w".into(),
        "/skill".into(),
        c.image.clone(),
        "timeout".into(),
        c.timeout_secs.to_string(),
        interpreter(script).unwrap_or("sh").into(),
        script.into(),
    ]);
    v.extend(
        args.iter()
            .take(20)
            .map(|a| a.chars().take(500).collect::<String>()),
    );
    v
}

async fn docker(
    args: &[String],
    timeout: Duration,
    stdin: Option<&str>,
) -> Result<(i32, String), String> {
    let mut cmd = tokio::process::Command::new("docker");
    cmd.args(args)
        .stdin(if stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let mut child = cmd.spawn().map_err(|e| format!("无法启动 docker：{e}"))?;
    if let (Some(input), Some(mut si)) = (stdin, child.stdin.take()) {
        use tokio::io::AsyncWriteExt;
        let _ = si.write_all(input.as_bytes()).await;
    }
    let out = tokio::time::timeout(timeout, child.wait_with_output())
        .await
        .map_err(|_| "脚本超时，已强制结束".to_string())?
        .map_err(|e| e.to_string())?;
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    let err = String::from_utf8_lossy(&out.stderr);
    if !err.trim().is_empty() {
        text.push_str("\n[stderr]\n");
        text.push_str(&err);
    }
    let mut text: String = text.chars().take(MAX_OUTPUT).collect();
    if text.chars().count() >= MAX_OUTPUT {
        text.push_str("\n……（输出过长，已截断）");
    }
    Ok((out.status.code().unwrap_or(-1), text))
}

/// 一次运行里可用的脚本工具。
pub struct Sandbox {
    pub cfg: Cfg,
    dir: tempfile::TempDir,
    files: Vec<String>,
    used: AtomicU32,
}

impl Sandbox {
    pub fn prepare(cfg: Cfg, bundle: &[u8]) -> Result<Self, String> {
        let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
        let files = safe_extract(bundle, dir.path())?;
        // 容器里用 65534 运行，只需要读权限。
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o755));
            fn walk(p: &Path) {
                if let Ok(rd) = std::fs::read_dir(p) {
                    for e in rd.flatten() {
                        let path: PathBuf = e.path();
                        let mode = if path.is_dir() { 0o755 } else { 0o644 };
                        let _ =
                            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode));
                        if path.is_dir() {
                            walk(&path);
                        }
                    }
                }
            }
            walk(dir.path());
        }
        Ok(Sandbox {
            cfg,
            dir,
            files,
            used: AtomicU32::new(0),
        })
    }

    pub fn scripts(&self) -> Vec<&String> {
        self.files
            .iter()
            .filter(|f| interpreter(f).is_some())
            .collect()
    }

    pub fn runs(&self) -> u32 {
        self.used.load(Ordering::SeqCst).min(MAX_RUNS)
    }

    pub async fn run(&self, script: &str, args: &[String], stdin: Option<&str>) -> String {
        if self.used.fetch_add(1, Ordering::SeqCst) >= MAX_RUNS {
            return format!("本次运行最多执行 {MAX_RUNS} 次脚本，请根据已有结果作答。");
        }
        let Some(path) = resolve_script(&self.files, script) else {
            return format!("技能包里没有脚本 {script}");
        };
        if interpreter(&path).is_none() {
            return "只支持 .py、.sh、.js 脚本".into();
        }
        let a = docker_args(&self.cfg, self.dir.path(), &path, args);
        match docker(
            &a,
            Duration::from_secs(self.cfg.timeout_secs as u64 + 15),
            stdin,
        )
        .await
        {
            Ok((code, out)) => format!("退出码 {code}\n{out}"),
            Err(e) => format!("脚本没有运行：{e}"),
        }
    }
}

impl Tools for Sandbox {
    fn specs(&self) -> Vec<ToolSpec> {
        let list: Vec<&str> = self
            .scripts()
            .into_iter()
            .map(|s| s.as_str())
            .take(30)
            .collect();
        vec![ToolSpec {
            name: "run_script",
            description: format!(
                "在隔离沙箱里运行技能自带的脚本（断网、只读，最长 {} 秒），返回输出。可用脚本：{}。",
                self.cfg.timeout_secs,
                list.join("、")
            ),
            parameters: json!({"type": "object", "properties": {
                "script": {"type": "string", "description": "脚本路径"},
                "args": {"type": "array", "items": {"type": "string"}, "description": "命令行参数"},
                "stdin": {"type": "string", "description": "可选的标准输入"}
            }, "required": ["script"]}),
        }]
    }

    fn call<'a>(&'a self, name: &'a str, args: &'a Value) -> BoxFuture<'a, String> {
        Box::pin(async move {
            if name != "run_script" {
                return format!("没有名为 {name} 的工具");
            }
            let script = args["script"].as_str().unwrap_or("");
            let a: Vec<String> = args["args"]
                .as_array()
                .map(|x| {
                    x.iter()
                        .filter_map(|v| v.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            self.run(script, &a, args["stdin"].as_str()).await
        })
    }
}

/// 管理员自检：docker 是否可用、运行时是否存在、镜像能否跑起来。
pub async fn check(state: &AppState) -> api::SandboxCheck {
    let c = Cfg {
        runtime: settings::get_string(state, "egress.sandbox_runtime")
            .await
            .unwrap_or_default(),
        image: settings::get_string(state, "egress.sandbox_image")
            .await
            .unwrap_or_default(),
        memory_mb: settings::get_i64(state, "egress.sandbox_memory_mb")
            .await
            .unwrap_or(256),
        cpus: settings::get_i64(state, "egress.sandbox_cpus")
            .await
            .unwrap_or(1),
        timeout_secs: 20,
    };
    let dir = match tempfile::tempdir() {
        Ok(d) => d,
        Err(e) => {
            return api::SandboxCheck {
                ok: false,
                message: e.to_string(),
            };
        }
    };
    let _ = std::fs::write(
        dir.path().join("check.py"),
        "import os\nprint('ok', os.getuid())\n",
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o755));
        let _ = std::fs::set_permissions(
            dir.path().join("check.py"),
            std::fs::Permissions::from_mode(0o644),
        );
    }
    let a = docker_args(&c, dir.path(), "check.py", &[]);
    match docker(&a, Duration::from_secs(120), None).await {
        Ok((0, out)) if out.contains("ok 65534") => api::SandboxCheck {
            ok: true,
            message: format!(
                "沙箱可用（运行时 {}，镜像 {}）",
                if c.runtime.is_empty() {
                    "默认"
                } else {
                    &c.runtime
                },
                c.image
            ),
        },
        Ok((code, out)) => api::SandboxCheck {
            ok: false,
            message: format!(
                "退出码 {code}：{}",
                out.chars().take(500).collect::<String>()
            ),
        },
        Err(e) => api::SandboxCheck {
            ok: false,
            message: e,
        },
    }
}

/// 多个工具合在一起给模型。
pub struct ToolSet<'a> {
    pub parts: Vec<&'a dyn Tools>,
}

impl Tools for ToolSet<'_> {
    fn specs(&self) -> Vec<ToolSpec> {
        self.parts.iter().flat_map(|t| t.specs()).collect()
    }

    fn call<'b>(&'b self, name: &'b str, args: &'b Value) -> BoxFuture<'b, String> {
        Box::pin(async move {
            for t in &self.parts {
                if t.specs().iter().any(|s| s.name == name) {
                    return t.call(name, args).await;
                }
            }
            format!("没有名为 {name} 的工具")
        })
    }

    fn gate<'b>(&'b self, name: &'b str, args: &'b Value) -> BoxFuture<'b, Option<String>> {
        Box::pin(async move {
            for t in &self.parts {
                if t.specs().iter().any(|s| s.name == name) {
                    return t.gate(name, args).await;
                }
            }
            None
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::io::Write;

    fn zip_of(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut w = zip::ZipWriter::new(&mut buf);
            let o = zip::write::SimpleFileOptions::default();
            for (n, d) in entries {
                w.start_file(*n, o).unwrap();
                w.write_all(d).unwrap();
            }
            w.finish().unwrap();
        }
        buf.into_inner()
    }

    #[test]
    fn extracts_and_resolves() {
        let z = zip_of(&[("pkg/SKILL.md", b"x"), ("pkg/scripts/run.py", b"print(1)")]);
        let d = tempfile::tempdir().unwrap();
        let files = safe_extract(&z, d.path()).unwrap();
        assert!(d.path().join("pkg/scripts/run.py").exists());
        assert_eq!(
            resolve_script(&files, "scripts/run.py").as_deref(),
            Some("pkg/scripts/run.py")
        );
        assert_eq!(resolve_script(&files, "../etc/passwd"), None);
        assert_eq!(resolve_script(&files, "nope.py"), None);
    }

    #[test]
    fn rejects_traversal() {
        let z = zip_of(&[("../evil.sh", b"x")]);
        let d = tempfile::tempdir().unwrap();
        assert!(safe_extract(&z, d.path()).is_err());
    }

    #[test]
    fn docker_args_are_locked_down() {
        let c = Cfg {
            runtime: "runsc".into(),
            image: "python:3.12-slim".into(),
            memory_mb: 256,
            cpus: 1,
            timeout_secs: 60,
        };
        let a = docker_args(
            &c,
            Path::new("/tmp/x"),
            "pkg/run.py",
            &["--n".into(), "3".into()],
        );
        for must in [
            "--runtime=runsc",
            "--network=none",
            "--read-only",
            "--memory=256m",
            "--cap-drop=ALL",
            "--user=65534:65534",
            "/tmp/x:/skill:ro",
            "python3",
        ] {
            assert!(a.iter().any(|x| x == must), "缺少 {must}: {a:?}");
        }
        assert_eq!(&a[a.len() - 3..], ["pkg/run.py", "--n", "3"]);
        let c2 = Cfg {
            runtime: String::new(),
            ..c
        };
        assert!(
            !docker_args(&c2, Path::new("/x"), "a.sh", &[])
                .iter()
                .any(|x| x.starts_with("--runtime"))
        );
    }
}
