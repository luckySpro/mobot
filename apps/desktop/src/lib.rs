//! mobot 桌面客户端：打开用户自己的 mobot 服务器，常驻托盘，负责通知和强制升级。
//! 页面来自服务器（网页版同一套界面），所以界面更新随服务器走；客户端本身的升级走签名更新包。

pub mod config;
pub mod policy;
pub mod update;

use policy::Status;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, RwLock};
use std::time::Duration;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::webview::{NewWindowResponse, PageLoadEvent};
use tauri::{
    AppHandle, Emitter, Manager, Runtime, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
    WindowEvent,
};
use url::Url;

const MAIN: &str = "main";
const UPDATE: &str = "update";
const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);

/// 当前连接的服务器源地址；导航守卫和远端权限都按它判断。
#[derive(Default, Clone)]
pub struct Server(Arc<RwLock<Option<Url>>>);

impl Server {
    fn get(&self) -> Option<Url> {
        self.0.read().ok().and_then(|g| g.clone())
    }
    fn set(&self, u: Option<Url>) {
        if let Ok(mut g) = self.0.write() {
            *g = u;
        }
    }
}

#[derive(Serialize)]
struct ConfigView {
    server: Option<String>,
    version: String,
    os: String,
}

/// 应用版本以 tauri.conf.json 为准（updater 也按它比较）。
fn app_version<R: Runtime>(app: &AppHandle<R>) -> String {
    app.package_info().version.to_string()
}

#[tauri::command]
fn get_config<R: Runtime>(app: AppHandle<R>, server: State<'_, Server>) -> ConfigView {
    ConfigView {
        server: server.get().map(|u| u.to_string()),
        version: app_version(&app),
        os: std::env::consts::OS.into(),
    }
}

#[derive(Deserialize)]
struct VersionInfo {
    server_version: String,
}

/// 校验地址是一台 mobot 服务器（能拿到 /api/version），保存后打开它。
#[tauri::command]
async fn set_server<R: Runtime>(
    app: AppHandle<R>,
    server: State<'_, Server>,
    url: String,
) -> Result<String, String> {
    if upgrade_required(&app) {
        return Err("需要先升级到新版本".into());
    }
    let u = config::normalize_server(&url)?;
    let c = reqwest::Client::builder()
        .timeout(Duration::from_secs(8))
        .build()
        .map_err(|e| e.to_string())?;
    let v: VersionInfo = c
        .get(u.join("api/version").map_err(|e| e.to_string())?)
        .send()
        .await
        .map_err(|_| "连不上这个地址，请检查网络或地址".to_string())?
        .error_for_status()
        .map_err(|e| {
            format!(
                "服务器返回错误：{}",
                e.status().map(|s| s.as_u16()).unwrap_or(0)
            )
        })?
        .json()
        .await
        .map_err(|_| "这个地址不是 mobot 服务器".to_string())?;
    let dir = app.path().app_config_dir().map_err(|e| e.to_string())?;
    config::save(
        &dir,
        &config::Config {
            server: Some(u.to_string()),
        },
    )
    .map_err(|e| format!("保存失败：{e}"))?;
    open_server(&app, &server, u)?;
    Ok(v.server_version)
}

#[derive(Deserialize)]
struct DesktopStatus {
    /// 等你确认的事项数
    pending: u32,
    /// 未读的结果和回答数
    unread: u32,
}

/// 调用来自当前连接的服务器页面。换过服务器后，旧服务器的页面即使还拿着权限也不能再调用。
fn from_current_server<R: Runtime>(app: &AppHandle<R>, w: &tauri::Webview<R>) -> bool {
    let Ok(u) = w.url() else { return false };
    app.try_state::<Server>()
        .and_then(|s| s.get())
        .is_some_and(|s| config::same_origin(&s, &u))
}

/// 服务器页面上报待处理数，显示在托盘提示和 Dock / 任务栏角标上。
#[tauri::command]
fn desktop_status<R: Runtime>(
    app: AppHandle<R>,
    webview: tauri::Webview<R>,
    status: DesktopStatus,
) {
    if !from_current_server(&app, &webview) {
        return;
    }
    let total = status.pending + status.unread;
    if let Some(tray) = app.tray_by_id("main") {
        let tip = match (status.pending, status.unread) {
            (0, 0) => "mobot".to_string(),
            (p, 0) => format!("mobot · {p} 项等你确认"),
            (0, u) => format!("mobot · {u} 条未读"),
            (p, u) => format!("mobot · {p} 项等你确认 · {u} 条未读"),
        };
        let _ = tray.set_tooltip(Some(&tip));
        #[cfg(target_os = "macos")]
        let _ = tray.set_title(if total > 0 {
            Some(total.to_string())
        } else {
            None
        });
    }
    if let Some(w) = app.get_webview_window(MAIN) {
        let _ = w.set_badge_count(if total > 0 { Some(total as i64) } else { None });
    }
}

/// 页面在后台时发系统通知。只显示标题和一句摘要，正文留在服务器上。
#[tauri::command]
fn desktop_notify<R: Runtime>(
    app: AppHandle<R>,
    webview: tauri::Webview<R>,
    title: String,
    body: String,
) {
    if !from_current_server(&app, &webview) {
        return;
    }
    use tauri_plugin_notification::NotificationExt;
    let cut = |s: &str, n: usize| s.chars().take(n).collect::<String>();
    let _ = app
        .notification()
        .builder()
        .title(cut(&title, 60))
        .body(cut(&body, 140))
        .show();
}

#[tauri::command]
fn update_state(u: State<'_, update::Updates>) -> update::State {
    u.snapshot()
}

#[tauri::command]
async fn update_check<R: Runtime>(app: AppHandle<R>) -> Result<update::State, String> {
    Ok(run_check(&app, true).await)
}

#[tauri::command]
async fn update_install<R: Runtime>(
    app: AppHandle<R>,
    on_event: tauri::ipc::Channel<update::Progress>,
) -> Result<(), String> {
    if app
        .try_state::<update::Updates>()
        .map(|u| u.pubkey.is_none())
        .unwrap_or(true)
    {
        return Err("这个安装包不支持应用内升级，请前往下载页面".into());
    }
    update::install(&app, on_event).await
}

#[tauri::command]
fn open_download_page<R: Runtime>(app: AppHandle<R>) {
    use tauri_plugin_opener::OpenerExt;
    let _ = app
        .opener()
        .open_url(format!("{}/latest", update::REPO_RELEASES), None::<&str>);
}

/// 给服务器源地址开远端权限：只允许上报状态和发通知两条命令。
fn grant_remote<R: Runtime>(app: &AppHandle<R>, u: &Url) {
    let origin = u.origin().ascii_serialization();
    // 用源地址的十六进制做标识：不同地址不会撞成同一个名字。
    let id: String = origin.bytes().map(|b| format!("{b:02x}")).collect();
    let cap = tauri::ipc::CapabilityBuilder::new(format!("remote-{id}"))
        .remote(format!("{origin}/*"))
        .window(MAIN)
        .permission("allow-desktop-status")
        .permission("allow-desktop-notify");
    if let Err(e) = app.add_capability(cap) {
        log::warn!("remote capability: {e}");
    }
}

fn open_server<R: Runtime>(app: &AppHandle<R>, server: &Server, u: Url) -> Result<(), String> {
    grant_remote(app, &u);
    server.set(Some(u.clone()));
    let w = main_window(app).map_err(|e| e.to_string())?;
    w.navigate(u).map_err(|e| e.to_string())?;
    let _ = w.show();
    let _ = w.set_focus();
    Ok(())
}

fn show_setup<R: Runtime>(app: &AppHandle<R>) {
    // 强制升级期间不能借“更换服务器”把主窗口打开。
    if upgrade_required(app) {
        show_update_window(app, true);
        return;
    }
    if let Ok(w) = main_window(app) {
        // 本地页面的地址：Windows 是 http://tauri.localhost，其他平台是 tauri://localhost。
        let base = if cfg!(windows) {
            "http://tauri.localhost"
        } else {
            "tauri://localhost"
        };
        if let Ok(u) = format!("{base}/index.html?change=1").parse() {
            let _ = w.navigate(u);
        }
        let _ = w.show();
        let _ = w.set_focus();
    }
}

fn is_local(u: &Url) -> bool {
    matches!(u.scheme(), "tauri" | "asset")
        || (u.scheme() == "http" && u.host_str() == Some("tauri.localhost"))
}

fn main_window<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<WebviewWindow<R>> {
    if let Some(w) = app.get_webview_window(MAIN) {
        return Ok(w);
    }
    let server = app.state::<Server>().inner().clone();
    let start = match server.get() {
        Some(u) => WebviewUrl::External(u),
        None => WebviewUrl::App("index.html".into()),
    };
    let guard = server.clone();
    let opener = app.clone();
    let open_external = move |u: &Url| {
        use tauri_plugin_opener::OpenerExt;
        if matches!(u.scheme(), "http" | "https" | "mailto") {
            let _ = opener.opener().open_url(u.as_str(), None::<&str>);
        }
    };
    let open_new = open_external.clone();
    WebviewWindowBuilder::new(app, MAIN, start)
        .title("mobot")
        .inner_size(1180.0, 800.0)
        .min_inner_size(380.0, 560.0)
        .on_navigation(move |u| {
            // 只在本地设置页和已连接的服务器之间跳转，其余链接交给系统浏览器。
            let ok = is_local(u) || guard.get().is_some_and(|s| config::same_origin(&s, u));
            if !ok {
                open_external(u);
            }
            ok
        })
        .on_new_window(move |u, _| {
            open_new(&u);
            NewWindowResponse::Deny
        })
        .on_page_load(|w, p| {
            if p.event() == PageLoadEvent::Finished {
                let _ = w.emit("mobot://loaded", p.url().to_string());
            }
        })
        .build()
}

fn upgrade_required<R: Runtime>(app: &AppHandle<R>) -> bool {
    app.try_state::<update::Updates>()
        .is_some_and(|u| u.snapshot().status == Status::Required)
}

fn show_update_window<R: Runtime>(app: &AppHandle<R>, required: bool) {
    if let Some(w) = app.get_webview_window(UPDATE) {
        if required {
            // 窗口可能是可选升级时开的：改成强制的样子。
            let _ = w.set_title("mobot 需要升级");
            let _ = w.set_always_on_top(true);
            let _ = w.set_closable(false);
            let _ = w.set_minimizable(false);
            let _ = w.unminimize();
        }
        let _ = w.show();
        let _ = w.set_focus();
        return;
    }
    let b = WebviewWindowBuilder::new(app, UPDATE, WebviewUrl::App("update.html".into()))
        .title(if required {
            "mobot 需要升级"
        } else {
            "mobot 有新版本"
        })
        .inner_size(440.0, 420.0)
        .resizable(false)
        .center()
        .always_on_top(required)
        .closable(!required)
        .minimizable(!required)
        .focused(true);
    if let Ok(w) = b.build() {
        let _ = w.set_focus();
    }
}

async fn run_check<R: Runtime>(app: &AppHandle<R>, manual: bool) -> update::State {
    let Some(u) = app.try_state::<update::Updates>() else {
        return update::State {
            current: app_version(app),
            status: Status::Unknown,
            policy: None,
            can_install: false,
            checked_at: None,
            error: None,
        };
    };
    let s = u.check().await;
    match s.status {
        Status::Required => {
            // 强制升级：主窗口隐藏，升级窗口置顶且不能关闭。
            if let Some(w) = app.get_webview_window(MAIN) {
                let _ = w.hide();
            }
            show_update_window(app, true);
        }
        Status::Optional => {
            let seen = update::data_dir(app).join("optional-seen");
            let v = s
                .policy
                .as_ref()
                .map(|p| p.version.clone())
                .unwrap_or_default();
            if manual || std::fs::read_to_string(&seen).ok().as_deref() != Some(v.as_str()) {
                let _ = std::fs::create_dir_all(update::data_dir(app));
                let _ = std::fs::write(&seen, &v);
                show_update_window(app, false);
            }
        }
        _ if manual => show_update_window(app, false),
        _ => {}
    }
    let _ = app.emit("mobot://update", &s);
    s
}

fn build_tray<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "打开 mobot", true, None::<&str>)?;
    let reload = MenuItem::with_id(app, "reload", "刷新页面", true, None::<&str>)?;
    let server = MenuItem::with_id(app, "server", "更换服务器…", true, None::<&str>)?;
    let check = MenuItem::with_id(app, "check", "检查更新", true, None::<&str>)?;
    let ver = MenuItem::with_id(
        app,
        "ver",
        format!("版本 {}", app_version(app)),
        false,
        None::<&str>,
    )?;
    let quit = MenuItem::with_id(app, "quit", "退出 mobot", true, None::<&str>)?;
    let sep = || PredefinedMenuItem::separator(app);
    let menu = Menu::with_items(
        app,
        &[
            &open,
            &reload,
            &sep()?,
            &server,
            &check,
            &ver,
            &sep()?,
            &quit,
        ],
    )?;
    TrayIconBuilder::with_id("main")
        .icon(app.default_window_icon().cloned().expect("icon"))
        .tooltip("mobot")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, e| match e.id.as_ref() {
            "open" => focus_main(app),
            "reload" => {
                if let Some(w) = app.get_webview_window(MAIN) {
                    let _ = w.eval("location.reload()");
                }
            }
            "server" => show_setup(app),
            "check" => {
                let a = app.clone();
                tauri::async_runtime::spawn(async move {
                    run_check(&a, true).await;
                });
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, e| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = e
            {
                focus_main(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}

fn focus_main<R: Runtime>(app: &AppHandle<R>) {
    // 强制升级期间只把升级窗口拿到前面。
    if upgrade_required(app) {
        show_update_window(app, true);
        return;
    }
    if let Ok(w) = main_window(app) {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

pub fn run() {
    let context = tauri::generate_context!();
    // 只有带 updater 公钥构建的发行版才启用应用内升级；没有公钥时仍可手动下载新版本。
    let pubkey = context
        .config()
        .plugins
        .0
        .get("updater")
        .and_then(|u| u.get("pubkey"))
        .and_then(|k| k.as_str())
        .filter(|k| !k.trim().is_empty())
        .map(str::to_owned);
    let mut builder = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            focus_main(app)
        }))
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init());
    if pubkey.is_some() {
        builder = builder.plugin(tauri_plugin_updater::Builder::new().build());
    }
    builder
        .manage(Server::default())
        .setup(move |app| {
            let handle = app.handle().clone();
            let dir = handle.path().app_config_dir()?;
            let saved = config::load(&dir)
                .server
                .and_then(|s| config::normalize_server(&s).ok());
            if let Some(u) = &saved {
                grant_remote(&handle, u);
            }
            app.state::<Server>().set(saved);
            app.manage(update::Updates::new(
                &app_version(&handle),
                pubkey.clone(),
                update::data_dir(&handle),
            ));
            // 上次缓存的策略已经要求升级时，一启动就拦住。
            if app.state::<update::Updates>().snapshot().status == Status::Required {
                show_update_window(&handle, true);
            } else {
                main_window(&handle)?;
            }
            build_tray(&handle)?;
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(Duration::from_secs(3)).await;
                loop {
                    run_check(&handle, false).await;
                    tokio::time::sleep(CHECK_EVERY).await;
                }
            });
            Ok(())
        })
        .on_window_event(|w, e| {
            if let WindowEvent::CloseRequested { api, .. } = e {
                match w.label() {
                    // 关主窗口只是收到托盘，定时任务在服务器上照常运行。
                    MAIN => {
                        api.prevent_close();
                        let _ = w.hide();
                    }
                    UPDATE => {
                        let required = w
                            .app_handle()
                            .try_state::<update::Updates>()
                            .is_some_and(|u| u.snapshot().status == Status::Required);
                        if required {
                            api.prevent_close();
                        }
                    }
                    _ => {}
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_config,
            set_server,
            desktop_status,
            desktop_notify,
            update_state,
            update_check,
            update_install,
            open_download_page
        ])
        .build(context)
        .expect("启动 mobot 失败")
        .run(|app, e| {
            // macOS 点 Dock 图标时重新打开主窗口。
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = e {
                focus_main(app);
            }
            let _ = (app, e);
        });
}
