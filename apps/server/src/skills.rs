//! 技能：导入 SKILL.md（粘贴 / GitHub / zip），分类 A/B/C 并给出提醒。
//!
//! v1 只把技能说明交给模型，不执行技能里的脚本（B 类脚本需要沙箱，放到后续版本）。

use crate::AppState;
use crate::auth::CurrentUser;
use crate::error::{AppError, AppResult, field};
use crate::sql::{self, all, exec, one};
use base64::Engine;
use mobot_api_types as api;
use sea_orm::FromQueryResult;
use std::io::Read;
use std::time::Duration;

const MAX_BODY: usize = 20_000;
const MAX_FETCH: usize = 256 * 1024;
const MAX_ZIP: usize = 3 * 1024 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub struct Parsed {
    pub name: String,
    pub description: String,
    pub body: String,
}

fn unquote(v: &str) -> String {
    let v = v.trim();
    v.strip_prefix('"')
        .and_then(|x| x.strip_suffix('"'))
        .or_else(|| v.strip_prefix('\'').and_then(|x| x.strip_suffix('\'')))
        .unwrap_or(v)
        .to_owned()
}

/// 解析 SKILL.md：可选的 `---` frontmatter（name / description），其余是正文。
pub fn parse(text: &str) -> Parsed {
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let (mut name, mut desc, mut body) = (String::new(), String::new(), text.clone());
    if let Some(rest) = text.strip_prefix("---\n")
        && let Some(end) = rest.find("\n---")
    {
        let fm = &rest[..end];
        body = rest[end + 4..]
            .trim_start_matches(['-'])
            .trim_start_matches('\n')
            .to_owned();
        let mut cur: Option<&str> = None;
        for line in fm.lines() {
            if let Some((k, v)) = line.split_once(':')
                && !line.starts_with([' ', '\t'])
            {
                let k = k.trim();
                let v = v.trim();
                cur = Some(if k == "name" {
                    "name"
                } else if k == "description" {
                    "description"
                } else {
                    ""
                });
                let val = if v == ">" || v == "|" || v == ">-" || v == "|-" {
                    String::new()
                } else {
                    unquote(v)
                };
                match k {
                    "name" => name = val,
                    "description" => desc = val,
                    _ => {}
                }
            } else if line.starts_with([' ', '\t']) {
                // 多行值的续行。
                let piece = line.trim();
                match cur {
                    Some("description") => {
                        if !desc.is_empty() {
                            desc.push(' ');
                        }
                        desc.push_str(piece);
                    }
                    Some("name") if name.is_empty() => name = piece.to_owned(),
                    _ => {}
                }
            }
        }
    }
    if name.is_empty() {
        name = body
            .lines()
            .find_map(|l| l.strip_prefix("# "))
            .map(|s| s.trim().to_owned())
            .unwrap_or_else(|| "未命名技能".into());
    }
    Parsed {
        name: name.chars().take(64).collect(),
        description: desc.chars().take(500).collect(),
        body: body.trim().to_owned(),
    }
}

/// A 纯提示词；B 带脚本；C 需要外部服务或密钥。返回分类和提醒。
pub fn classify(body: &str, files: &[String]) -> (String, Vec<String>) {
    let mut warnings = vec![];
    let lower = body.to_lowercase();
    let script_ext = [".py", ".sh", ".js", ".ts", ".rb", ".ps1", ".bat", ".exe"];
    let scripts: Vec<&String> = files
        .iter()
        .filter(|f| script_ext.iter().any(|e| f.to_lowercase().ends_with(e)))
        .collect();
    let mentions_script =
        lower.contains("scripts/") || lower.contains("python3 ") || lower.contains("bash ");
    let needs_service = [
        "api key",
        "api_key",
        "apikey",
        "access token",
        "oauth",
        "环境变量",
        "mcp",
        "secret",
    ]
    .iter()
    .any(|k| lower.contains(k));
    let class = if !scripts.is_empty() || mentions_script {
        warnings.push(format!(
            "这个技能带有脚本{}。当前版本不会执行脚本，只把说明交给模型，效果可能打折扣。",
            if scripts.is_empty() {
                String::new()
            } else {
                format!(
                    "（{}）",
                    scripts
                        .iter()
                        .take(5)
                        .map(|s| s.as_str())
                        .collect::<Vec<_>>()
                        .join("、")
                )
            }
        ));
        "B"
    } else if needs_service {
        warnings.push("这个技能提到需要 API Key 或外部服务。请在“凭证”里为对应域名保存密钥，并在任务里开启联网。".into());
        "C"
    } else {
        "A"
    };
    if body.chars().count() > MAX_BODY {
        warnings.push(format!("说明超过 {MAX_BODY} 字，已截断。"));
    }
    (class.into(), warnings)
}

const RISKY: [(&str, &str); 16] = [
    ("rm -rf", "删除文件"),
    ("curl ", "下载或上传数据"),
    ("wget ", "下载数据"),
    ("| sh", "下载后直接执行"),
    ("|sh", "下载后直接执行"),
    ("base64 -d", "解码隐藏内容"),
    ("eval(", "动态执行代码"),
    ("exec(", "动态执行代码"),
    ("os.system", "调用系统命令"),
    ("subprocess", "调用系统命令"),
    ("/etc/passwd", "读取系统文件"),
    (".ssh/", "读取 SSH 密钥"),
    (".aws/credentials", "读取云凭证"),
    ("nc -e", "反弹连接"),
    ("chmod 777", "放开文件权限"),
    ("sudo ", "提权"),
];

/// 安全扫描：找出可疑的写法，给出提醒（不阻止导入，脚本只在断网沙箱里运行）。
pub fn scan(name: &str, text: &str) -> Vec<String> {
    let lower = text.to_lowercase();
    let mut hits: Vec<&str> = RISKY
        .iter()
        .filter(|(k, _)| lower.contains(k))
        .map(|(_, why)| *why)
        .collect();
    hits.dedup();
    if hits.is_empty() {
        vec![]
    } else {
        vec![format!(
            "安全扫描：{name} 里有可疑写法（{}）。脚本只会在断网沙箱里运行，仍请确认来源可信。",
            hits.join("、")
        )]
    }
}

/// 扫描 zip 里的所有文本文件（每个最多读 64 KB）。
pub fn scan_zip(bytes: &[u8]) -> Vec<String> {
    let Ok(mut z) = zip::ZipArchive::new(std::io::Cursor::new(bytes)) else {
        return vec![];
    };
    let mut out = vec![];
    for i in 0..z.len().min(500) {
        let Ok(f) = z.by_index(i) else { continue };
        if f.is_dir() {
            continue;
        }
        let name = f.name().to_owned();
        let mut buf = Vec::new();
        if f.take(64 * 1024).read_to_end(&mut buf).is_ok()
            && let Ok(text) = String::from_utf8(buf)
        {
            out.extend(scan(&name, &text));
        }
    }
    out
}

/// GitHub 地址转成 SKILL.md 的 raw 地址。
pub fn raw_url(url: &str) -> Result<String, String> {
    let url = url.trim().trim_end_matches('/');
    if let Some(rest) = url.strip_prefix("https://raw.githubusercontent.com/") {
        let base = format!("https://raw.githubusercontent.com/{rest}");
        return Ok(if rest.to_lowercase().ends_with(".md") {
            base
        } else {
            format!("{base}/SKILL.md")
        });
    }
    let rest = url
        .strip_prefix("https://github.com/")
        .ok_or("请填写 github.com 或 raw.githubusercontent.com 上的地址")?;
    let parts: Vec<&str> = rest.split('/').filter(|p| !p.is_empty()).collect();
    if parts.len() < 2 || parts.contains(&"..") {
        return Err("地址格式不对".into());
    }
    let (owner, repo) = (parts[0], parts[1].trim_end_matches(".git"));
    match parts.get(2).copied() {
        None => Ok(format!(
            "https://raw.githubusercontent.com/{owner}/{repo}/HEAD/SKILL.md"
        )),
        Some("blob") | Some("tree") if parts.len() >= 4 => {
            let path = parts[3..].join("/");
            Ok(if path.to_lowercase().ends_with(".md") {
                format!("https://raw.githubusercontent.com/{owner}/{repo}/{path}")
            } else {
                format!("https://raw.githubusercontent.com/{owner}/{repo}/{path}/SKILL.md")
            })
        }
        _ => Err("请填写仓库、目录或 SKILL.md 文件的地址".into()),
    }
}

async fn fetch_git(state: &AppState, url: &str) -> AppResult<(String, String)> {
    let raw = raw_url(url).map_err(|e| field("url", &e))?;
    let res = state
        .http
        .get(&raw)
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .map_err(|_| field("url", "连不上 GitHub，请稍后再试"))?;
    if !res.status().is_success() {
        return Err(field(
            "url",
            format!("没有找到 SKILL.md（状态 {}）", res.status().as_u16()),
        ));
    }
    let bytes = res.bytes().await.map_err(|_| field("url", "下载中断"))?;
    if bytes.len() > MAX_FETCH {
        return Err(field("url", "SKILL.md 太大（超过 256 KB）"));
    }
    Ok((String::from_utf8_lossy(&bytes).into_owned(), raw))
}

/// 从 zip 里找最浅的 SKILL.md，并列出其他文件用于分类。
pub fn read_zip(bytes: &[u8]) -> Result<(String, Vec<String>), String> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes))
        .map_err(|_| "不是有效的 zip 文件".to_string())?;
    let mut names = vec![];
    let mut best: Option<(usize, usize)> = None;
    for i in 0..z.len().min(2000) {
        let f = z.by_index(i).map_err(|_| "zip 文件损坏".to_string())?;
        let name = f.name().to_owned();
        if f.is_dir() {
            continue;
        }
        let depth = name.matches('/').count();
        if name
            .rsplit('/')
            .next()
            .is_some_and(|b| b.eq_ignore_ascii_case("SKILL.md"))
            && best.is_none_or(|(d, _)| depth < d)
        {
            best = Some((depth, i));
        }
        names.push(name);
    }
    let (_, idx) = best.ok_or("zip 里没有 SKILL.md")?;
    let f = z.by_index(idx).map_err(|_| "zip 文件损坏".to_string())?;
    if f.size() as usize > MAX_FETCH {
        return Err("SKILL.md 太大（超过 256 KB）".into());
    }
    let mut s = String::new();
    f.take(MAX_FETCH as u64)
        .read_to_string(&mut s)
        .map_err(|_| "SKILL.md 不是 UTF-8 文本".to_string())?;
    Ok((s, names))
}

#[derive(FromQueryResult)]
struct Row {
    id: i64,
    name: String,
    description: String,
    body: String,
    class: String,
    source: String,
    source_ref: String,
    warnings: String,
    updated_at: String,
}

fn dto(r: Row) -> api::Skill {
    api::Skill {
        id: r.id,
        name: r.name,
        description: r.description,
        body: r.body,
        class: r.class,
        source: r.source,
        source_ref: r.source_ref,
        warnings: r
            .warnings
            .lines()
            .filter(|l| !l.is_empty())
            .map(str::to_owned)
            .collect(),
        updated_at: r.updated_at,
    }
}

const COLS: &str = "id, name, description, body, class, source, source_ref, warnings, updated_at";

pub async fn list(state: &AppState, user: &CurrentUser) -> AppResult<Vec<api::Skill>> {
    let rows: Vec<Row> = all(
        &state.db.read,
        &format!("SELECT {COLS} FROM skills WHERE user_id = ? ORDER BY name"),
        vec![user.user.id.into()],
    )
    .await?;
    Ok(rows.into_iter().map(dto).collect())
}

async fn get(state: &AppState, user_id: i64, id: i64) -> AppResult<api::Skill> {
    let r: Option<Row> = one(
        &state.db.write,
        &format!("SELECT {COLS} FROM skills WHERE id = ? AND user_id = ?"),
        vec![id.into(), user_id.into()],
    )
    .await?;
    r.map(dto).ok_or(AppError::NotFound)
}

/// 同名时自动加序号。
async fn free_name(
    state: &AppState,
    user_id: i64,
    name: &str,
    except: Option<i64>,
) -> AppResult<String> {
    let mut candidate = name.to_owned();
    for n in 2..100 {
        let taken = sql::scalar(
            &state.db.write,
            "SELECT COUNT(*) AS v FROM skills WHERE user_id = ? AND name = ? AND id IS NOT ?",
            vec![user_id.into(), candidate.clone().into(), except.into()],
        )
        .await?;
        if taken == 0 {
            return Ok(candidate);
        }
        candidate = format!("{name}-{n}");
    }
    Err(field("name", "同名技能太多了"))
}

pub fn check_name(name: &str) -> AppResult<String> {
    let n = name.trim();
    if n.is_empty()
        || n.chars().count() > 64
        || n.contains(char::is_whitespace) && n.starts_with('/')
    {
        return Err(field("name", "名称需要 1–64 个字"));
    }
    Ok(n.trim_start_matches('/').to_owned())
}

/// 对话里确认存下的技能。
pub async fn save_from_chat(
    state: &AppState,
    user: &CurrentUser,
    name: String,
    description: String,
    body: String,
) -> AppResult<api::Skill> {
    let p = Parsed {
        name,
        description,
        body,
    };
    let id = insert(state, user.user.id, p, "chat", "", &[], vec![], None).await?;
    get(state, user.user.id, id).await
}

#[allow(clippy::too_many_arguments)]
async fn insert(
    state: &AppState,
    user_id: i64,
    p: Parsed,
    source: &str,
    source_ref: &str,
    files: &[String],
    extra_warnings: Vec<String>,
    bundle: Option<Vec<u8>>,
) -> AppResult<i64> {
    let name = check_name(&p.name)?;
    if p.body.is_empty() {
        return Err(field("text", "技能正文是空的"));
    }
    let (class, mut warnings) = classify(&p.body, files);
    warnings.extend(scan("SKILL.md", &p.body));
    warnings.extend(extra_warnings);
    let body: String = p.body.chars().take(MAX_BODY).collect();
    let name = free_name(state, user_id, &name, None).await?;
    let now = sql::now();
    Ok(exec(
        &state.db.write,
        "INSERT INTO skills (user_id, name, description, body, class, source, source_ref, warnings, bundle, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        vec![
            user_id.into(),
            name.into(),
            p.description.into(),
            body.into(),
            class.into(),
            source.into(),
            source_ref.into(),
            warnings.join("\n").into(),
            bundle.into(),
            now.clone().into(),
            now.into(),
        ],
    )
    .await?
    .last_insert_id() as i64)
}

pub async fn import(
    state: &AppState,
    user: &CurrentUser,
    i: &api::SkillImport,
) -> AppResult<api::Skill> {
    let uid = user.user.id;
    let id = match i {
        api::SkillImport::Paste { text } => {
            if text.len() > MAX_FETCH {
                return Err(field("text", "内容太长（超过 256 KB）"));
            }
            insert(state, uid, parse(text), "paste", "", &[], vec![], None).await?
        }
        api::SkillImport::Git { url } => {
            let (text, raw) = fetch_git(state, url).await?;
            insert(
                state,
                uid,
                parse(&text),
                "git",
                &raw,
                &[],
                vec![
                    "只导入了 SKILL.md，同目录下的其他文件没有导入；需要脚本请用 zip 包导入。"
                        .into(),
                ],
                None,
            )
            .await?
        }
        api::SkillImport::Zip { name, data } => {
            if data.len() > MAX_ZIP * 4 / 3 + 16 {
                return Err(field("data", "zip 太大（超过 3 MB）"));
            }
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(data.trim())
                .map_err(|_| field("data", "文件编码不对"))?;
            let (text, files) = read_zip(&bytes).map_err(|e| field("data", &e))?;
            let mut extra: Vec<String> = scan_zip(&bytes)
                .into_iter()
                .filter(|w| !w.contains("SKILL.md"))
                .collect();
            let has_scripts = files
                .iter()
                .any(|f| crate::sandbox::interpreter(f).is_some());
            if has_scripts && crate::sandbox::cfg(state).await.is_some() {
                extra.push("脚本会在 Docker + gVisor 沙箱里运行（断网、只读、限资源）。".into());
            }
            insert(
                state,
                uid,
                parse(&text),
                "zip",
                name,
                &files,
                extra,
                Some(bytes),
            )
            .await?
        }
    };
    get(state, uid, id).await
}

pub async fn update(
    state: &AppState,
    user: &CurrentUser,
    id: i64,
    i: &api::SkillUpdate,
) -> AppResult<api::Skill> {
    get(state, user.user.id, id).await?;
    let name = check_name(&i.name)?;
    let name = free_name(state, user.user.id, &name, Some(id)).await?;
    let body = i.body.trim();
    if body.is_empty() {
        return Err(field("body", "技能正文是空的"));
    }
    let (class, warnings) = classify(body, &[]);
    exec(
        &state.db.write,
        "UPDATE skills SET name = ?, description = ?, body = ?, class = ?, warnings = ?, updated_at = ? WHERE id = ?",
        vec![
            name.into(),
            i.description.trim().chars().take(500).collect::<String>().into(),
            body.chars().take(MAX_BODY).collect::<String>().into(),
            class.into(),
            warnings.join("\n").into(),
            sql::now().into(),
            id.into(),
        ],
    )
    .await?;
    get(state, user.user.id, id).await
}

pub async fn delete(state: &AppState, user: &CurrentUser, id: i64) -> AppResult<()> {
    let r = exec(
        &state.db.write,
        "DELETE FROM skills WHERE id = ? AND user_id = ?",
        vec![id.into(), user.user.id.into()],
    )
    .await?;
    if r.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    Ok(())
}

/// 复制共享能力时，把技能也复制一份给新主人。
pub async fn insert_copy(
    state: &AppState,
    user_id: i64,
    name: &str,
    desc: &str,
    body: &str,
) -> AppResult<i64> {
    insert(
        state,
        user_id,
        Parsed {
            name: name.into(),
            description: desc.into(),
            body: body.into(),
        },
        "paste",
        "",
        &[],
        vec![],
        None,
    )
    .await
}

/// 试运行：用这个技能处理一段输入，马上看到效果。按正常对话计费。
pub async fn trial(
    state: &AppState,
    user: &CurrentUser,
    id: i64,
    input: &str,
) -> AppResult<api::SkillTrialResult> {
    #[derive(FromQueryResult)]
    struct S {
        name: String,
        body: String,
        class: String,
        bundle: Option<Vec<u8>>,
    }
    let s: S = one(
        &state.db.read,
        "SELECT name, body, class, bundle FROM skills WHERE id = ? AND user_id = ?",
        vec![id.into(), user.user.id.into()],
    )
    .await?
    .ok_or(AppError::NotFound)?;
    let bundle = match (s.class.as_str(), s.bundle) {
        ("B", Some(b)) => Some(b),
        _ => None,
    };
    let note = format!("技能试运行：{}", s.name);
    run_with(state, user, &s.name, &s.body, bundle, input, &note).await
}

/// 回放：用还没保存的技能草稿跑一次当初的请求，和当初的回答对比。
pub async fn replay(
    state: &AppState,
    user: &CurrentUser,
    r: &api::SkillReplayRequest,
) -> AppResult<api::SkillTrialResult> {
    let name = check_name(r.name.trim())?;
    if r.body.trim().is_empty() || r.body.chars().count() > 8000 {
        return Err(field("body", "技能正文需要 1–8000 字"));
    }
    let note = format!("技能回放：{name}");
    run_with(state, user, &name, &r.body, None, &r.input, &note).await
}

async fn run_with(
    state: &AppState,
    user: &CurrentUser,
    name: &str,
    body: &str,
    bundle: Option<Vec<u8>>,
    input: &str,
    note: &str,
) -> AppResult<api::SkillTrialResult> {
    let input = input.trim();
    if input.is_empty() || input.chars().count() > 8000 {
        return Err(field("input", "请输入 1–8000 字的试运行内容"));
    }
    let route = crate::providers::route_for(state, user.user.id).await?;
    if route.deduct {
        crate::quota::ensure_can_spend(state, user.user.id).await?;
    }
    let sandbox = match (bundle, crate::sandbox::cfg(state).await) {
        (Some(b), Some(cfg)) => crate::sandbox::Sandbox::prepare(cfg, &b).ok(),
        _ => None,
    };
    let mut system = format!("你是小墨。按用户的技能“{name}”的说明完成请求：\n{body}");
    if sandbox.is_some() {
        system.push_str("\n技能自带的脚本可以用 run_script 工具在沙箱里运行（没有网络）。");
    }
    let max_tokens = crate::settings::get_i64(state, "models.max_output_tokens").await?;
    let timeout = crate::settings::get_i64(state, "runtime.run_timeout_secs").await?;
    let c = crate::llm::complete(
        &state.http,
        &route.target,
        &system,
        input,
        max_tokens,
        Duration::from_secs(timeout.max(30) as u64),
        sandbox.as_ref().map(|x| x as &dyn crate::llm::Tools),
        if sandbox.is_some() { 6 } else { 0 },
    )
    .await
    .map_err(|e| AppError::Unavailable(format!("试运行失败：{e}")))?;
    let (inp, out, charged) =
        charge_usage(state, user.user.id, &route, &system, input, &c, note).await?;
    Ok(api::SkillTrialResult {
        text: c.text,
        model: route.label,
        input_tokens: inp,
        output_tokens: out,
        charged,
        script_runs: sandbox.as_ref().map(|x| x.runs()).unwrap_or(0),
    })
}

/// 记一笔用量；返回（输入 token，输出 token，扣了多少）。
async fn charge_usage(
    state: &AppState,
    user_id: i64,
    route: &crate::providers::Route,
    system: &str,
    input: &str,
    c: &crate::llm::Completion,
    note: &str,
) -> AppResult<(i64, i64, i64)> {
    let (inp, out, estimated) = match c.usage {
        Some(u) => (u.input, u.output, false),
        None => (
            mobot_core::quota::estimate_tokens(system) + mobot_core::quota::estimate_tokens(input),
            mobot_core::quota::estimate_tokens(&c.text),
            true,
        ),
    };
    let charged = if route.deduct {
        mobot_core::quota::charge(inp, out, route.multiplier_milli)
    } else {
        0
    };
    exec(
        &state.db.write,
        "INSERT INTO ledger (user_id, kind, delta, key_source, model, input_tokens, output_tokens, multiplier_milli, estimated, note, created_at)
         VALUES (?, 'usage', ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        vec![
            user_id.into(),
            (-charged).into(),
            crate::quota::key_source_str(route.key_source).into(),
            route.target.model.clone().into(),
            inp.into(),
            out.into(),
            route.multiplier_milli.into(),
            estimated.into(),
            note.into(),
            sql::now().into(),
        ],
    )
    .await?;
    Ok((inp, out, charged))
}

#[derive(FromQueryResult)]
struct Msg {
    role: String,
    content: String,
}

#[derive(FromQueryResult)]
struct TimelineMsg {
    role: String,
    content: String,
    cards: String,
}

/// 从对话里找回放样例：最近一组“用户请求 → 有实际内容的回答”。
fn pick_sample(msgs: &[Msg]) -> Option<(String, String)> {
    let pairs: Vec<(&Msg, &Msg)> = msgs
        .windows(2)
        .filter(|w| w[0].role == "user" && w[1].role == "assistant")
        .map(|w| (&w[0], &w[1]))
        .collect();
    pairs
        .iter()
        .rev()
        .find(|(_, a)| a.content.chars().count() >= 80)
        .or(pairs.last())
        .map(|(u, a)| (u.content.clone(), a.content.clone()))
}

/// 从 JSON 回答里取出技能草稿；模型偶尔会包一层代码块、前后加说明（说明里也可能有花括号）。
fn parse_draft(text: &str) -> Option<api::SkillDraftIn> {
    text.match_indices('{').find_map(|(i, _)| {
        // 从这个花括号开始读一个完整的 JSON 值，后面的文字不管。
        let v: serde_json::Value = serde_json::Deserializer::from_str(&text[i..])
            .into_iter()
            .next()?
            .ok()?;
        let get = |k: &str| v[k].as_str().unwrap_or("").trim().to_owned();
        let d = api::SkillDraftIn {
            name: get("name"),
            description: get("description"),
            body: get("body"),
        };
        (!d.name.is_empty() && !d.body.is_empty()).then_some(d)
    })
}

/// 把一段对话沉淀成技能草稿（不保存），并给出回放样例。
pub async fn distill(
    state: &AppState,
    user: &CurrentUser,
    conversation_id: i64,
    r: &api::DistillRequest,
) -> AppResult<api::SkillDraft> {
    crate::chat::owned(state, user, conversation_id).await?;
    // 和对话页看到的一样：话题自己的消息，加上合并显示进来的任务结果；不含系统提醒；
    // 只有卡片的回答也算一轮，卡片写成文字说明。
    let rows: Vec<TimelineMsg> = all(
        &state.db.read,
        &format!(
            "SELECT role, content, cards FROM messages m
             WHERE {} AND m.status = 'done' AND m.kind != 'notice' AND m.id <= COALESCE(?, m.id)
               AND (m.content != '' OR m.cards != '[]')
             ORDER BY m.id DESC LIMIT 30",
            crate::chat::TIMELINE
        ),
        {
            let mut v = crate::chat::timeline_args(conversation_id);
            v.push(r.message_id.into());
            v
        },
    )
    .await?;
    let msgs: Vec<Msg> = rows
        .into_iter()
        .rev()
        .map(|m| Msg {
            role: m.role,
            content: format!("{}{}", m.content, crate::chat_tools::cards_note(&m.cards)),
        })
        .collect();
    let (sample_input, original_output) = pick_sample(&msgs).unwrap_or_default();
    let (draft, charged) = match &r.draft {
        Some(d) => (d.clone(), 0),
        None => {
            if msgs.iter().all(|m| m.role != "user") {
                return Err(field(
                    "conversation",
                    "这段对话还没有内容，先聊几句再存成技能",
                ));
            }
            let route = crate::providers::route_for(state, user.user.id).await?;
            if route.deduct {
                crate::quota::ensure_can_spend(state, user.user.id).await?;
            }
            let transcript: String = msgs
                .iter()
                .map(|m| {
                    let c: String = m.content.chars().take(2000).collect();
                    format!(
                        "【{}】{c}\n",
                        if m.role == "user" { "用户" } else { "助手" }
                    )
                })
                .collect();
            let system = "你把一段对话里用户反复要的做法整理成一个可复用的技能（SKILL.md 正文）。\
                只写做法：目标、步骤、输出格式、注意事项；不要写这次对话的具体内容、人名、密钥或网址里的令牌；\
                不要把用户的个人偏好写成技能（那属于记忆）。\
                只输出 JSON：{\"name\": \"简短、不含空格\", \"description\": \"一句话用途\", \"body\": \"Markdown 正文\"}";
            let max_tokens = crate::settings::get_i64(state, "models.max_output_tokens").await?;
            let c = crate::llm::complete(
                &state.http,
                &route.target,
                system,
                &transcript,
                max_tokens,
                Duration::from_secs(120),
                None,
                0,
            )
            .await
            .map_err(|e| AppError::Unavailable(format!("生成技能失败：{e}")))?;
            let (_, _, charged) = charge_usage(
                state,
                user.user.id,
                &route,
                system,
                &transcript,
                &c,
                "从对话生成技能",
            )
            .await?;
            let d = parse_draft(&c.text).ok_or_else(|| {
                AppError::Unavailable("模型没有给出可用的技能草稿，请重试".into())
            })?;
            (d, charged)
        }
    };
    // 和保存时一样去掉开头的 /，界面上显示和调用的名字才对得上。
    let name: String = draft
        .name
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("")
        .trim_start_matches('/')
        .chars()
        .take(40)
        .collect();
    let body: String = draft.body.chars().take(8000).collect();
    let warnings = scan("SKILL.md", &body);
    Ok(api::SkillDraft {
        name,
        description: draft.description.chars().take(200).collect(),
        body,
        sample_input: sample_input.chars().take(8000).collect(),
        original_output: original_output.chars().take(8000).collect(),
        warnings,
        charged,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod distill_tests {
    use super::*;

    #[test]
    fn draft_parses_from_fenced_json() {
        let d = parse_draft("好的：\n```json\n{\"name\":\"周报\",\"description\":\"写周报\",\"body\":\"1. 完成\"}\n```").unwrap();
        assert_eq!(d.name, "周报");
        assert!(parse_draft("{\"name\":\"\",\"body\":\"x\"}").is_none());
        assert!(parse_draft("没有 JSON").is_none());
        // 草稿后面跟着带花括号的说明，也能取出来。
        let d = parse_draft("{\"name\":\"周报\",\"body\":\"x\"}\n说明：{0} 是占位符").unwrap();
        assert_eq!(d.name, "周报");
        // 前面的说明里有花括号也行。
        let d = parse_draft("格式是 {name, body}：{\"name\":\"日报\",\"body\":\"y\"}").unwrap();
        assert_eq!(d.name, "日报");
    }

    #[test]
    fn sample_prefers_substantive_answers() {
        let m = |_id: i32, role: &str, c: &str| Msg {
            role: role.into(),
            content: c.into(),
        };
        let long = "很长的回答".repeat(20);
        let msgs = vec![
            m(1, "user", "写周报"),
            m(2, "assistant", &long),
            m(3, "user", "记住这个格式"),
            m(4, "assistant", "好"),
        ];
        assert_eq!(pick_sample(&msgs).unwrap().0, "写周报");
        assert_eq!(pick_sample(&msgs[2..]).unwrap().0, "记住这个格式");
        assert!(pick_sample(&[]).is_none());
    }
}

/// 对话里以 `/技能名` 开头时使用该技能。返回（技能名，正文，去掉前缀后的提问）。
pub async fn from_message(
    state: &AppState,
    user_id: i64,
    content: &str,
) -> AppResult<Option<(String, String, String)>> {
    let Some(rest) = content.strip_prefix('/') else {
        return Ok(None);
    };
    let (name, question) = match rest.split_once(char::is_whitespace) {
        Some((n, q)) => (n, q.trim()),
        None => (rest, ""),
    };
    #[derive(FromQueryResult)]
    struct S {
        name: String,
        body: String,
    }
    let s: Option<S> = one(
        &state.db.read,
        "SELECT name, body FROM skills WHERE user_id = ? AND name = ?",
        vec![user_id.into(), name.into()],
    )
    .await?;
    Ok(s.map(|s| {
        let q = if question.is_empty() {
            "请按这个技能开始。".to_owned()
        } else {
            question.to_owned()
        };
        (s.name, s.body, q)
    }))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn parses_frontmatter() {
        let p = parse(
            "---\nname: daily-news\ndescription: >\n  每天早上\n  汇总新闻\n---\n# 标题\n正文",
        );
        assert_eq!(p.name, "daily-news");
        assert_eq!(p.description, "每天早上 汇总新闻");
        assert_eq!(p.body, "# 标题\n正文");
        let p = parse("# 周报助手\n写周报");
        assert_eq!(p.name, "周报助手");
        let p = parse("---\nname: \"q\"\n---\nbody");
        assert_eq!((p.name.as_str(), p.body.as_str()), ("q", "body"));
    }

    #[test]
    fn classifies() {
        assert_eq!(classify("写一首诗", &[]).0, "A");
        assert_eq!(classify("运行 scripts/run.py", &[]).0, "B");
        assert_eq!(classify("x", &["a/run.sh".into()]).0, "B");
        assert_eq!(classify("需要 API key 才能调用", &[]).0, "C");
    }

    #[test]
    fn github_urls() {
        assert_eq!(
            raw_url("https://github.com/a/b/blob/main/skills/x/SKILL.md").unwrap(),
            "https://raw.githubusercontent.com/a/b/main/skills/x/SKILL.md"
        );
        assert_eq!(
            raw_url("https://github.com/a/b/tree/main/skills/x/").unwrap(),
            "https://raw.githubusercontent.com/a/b/main/skills/x/SKILL.md"
        );
        assert_eq!(
            raw_url("https://github.com/a/b.git").unwrap(),
            "https://raw.githubusercontent.com/a/b/HEAD/SKILL.md"
        );
        assert!(raw_url("https://evil.com/a/b").is_err());
        assert!(raw_url("http://github.com/a/b").is_err());
    }

    #[test]
    fn zip_finds_shallowest_skill() {
        use std::io::Write;
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut w = zip::ZipWriter::new(&mut buf);
            let o = zip::write::SimpleFileOptions::default();
            w.start_file("pkg/deep/SKILL.md", o).unwrap();
            w.write_all(b"deep").unwrap();
            w.start_file("pkg/SKILL.md", o).unwrap();
            w.write_all(b"---\nname: top\n---\nshallow").unwrap();
            w.start_file("pkg/scripts/run.py", o).unwrap();
            w.write_all(b"print(1)").unwrap();
            w.finish().unwrap();
        }
        let (text, files) = read_zip(buf.get_ref()).unwrap();
        assert!(text.contains("shallow"));
        assert!(files.iter().any(|f| f.ends_with("run.py")));
        assert!(read_zip(b"nope").is_err());
    }
}
