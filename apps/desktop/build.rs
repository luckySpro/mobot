fn main() {
    // 声明应用命令，生成 allow-* 权限；远端页面（用户的 mobot 服务器）只拿到其中两条。
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(
        tauri_build::AppManifest::new().commands(&[
            "get_config",
            "set_server",
            "desktop_status",
            "desktop_notify",
            "update_state",
            "update_check",
            "update_install",
            "open_download_page",
        ]),
    ))
    .expect("tauri build");
}
