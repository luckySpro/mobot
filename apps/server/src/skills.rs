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

fn check_name(name: &str) -> AppResult<String> {
    let n = name.trim();
    if n.is_empty()
        || n.chars().count() > 64
        || n.contains(char::is_whitespace) && n.starts_with('/')
    {
        return Err(field("name", "名称需要 1–64 个字"));
    }
    Ok(n.trim_start_matches('/').to_owned())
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
) -> AppResult<i64> {
    let name = check_name(&p.name)?;
    if p.body.is_empty() {
        return Err(field("text", "技能正文是空的"));
    }
    let (class, mut warnings) = classify(&p.body, files);
    warnings.extend(extra_warnings);
    let body: String = p.body.chars().take(MAX_BODY).collect();
    let name = free_name(state, user_id, &name, None).await?;
    let now = sql::now();
    Ok(exec(
        &state.db.write,
        "INSERT INTO skills (user_id, name, description, body, class, source, source_ref, warnings, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        vec![
            user_id.into(),
            name.into(),
            p.description.into(),
            body.into(),
            class.into(),
            source.into(),
            source_ref.into(),
            warnings.join("\n").into(),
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
            insert(state, uid, parse(text), "paste", "", &[], vec![]).await?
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
                vec!["只导入了 SKILL.md，同目录下的其他文件没有导入。".into()],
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
            insert(state, uid, parse(&text), "zip", name, &files, vec![]).await?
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
    )
    .await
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
