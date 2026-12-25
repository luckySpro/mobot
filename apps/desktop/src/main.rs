// 发行版在 Windows 上不弹命令行窗口。
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    mobot_desktop_lib::run()
}
