//! EchoDaemon.exe：后台采集、托盘与提醒。
//!
//! 目前是空壳，阶段 2 的 2.5–2.9 在这里实现。
#![windows_subsystem = "windows"]

fn main() {
    if let Ok(dir) = echo_core::paths::logs_dir() {
        echo_core::log::init(&dir, "daemon");
    }
    echo_core::log_info!("EchoDaemon {} 启动（空壳）", env!("CARGO_PKG_VERSION"));
}
