//! Echo.exe：Slint 界面。
//!
//! 目前是空壳，阶段 2 的 2.10–2.13 在这里实现。
#![windows_subsystem = "windows"]

fn main() {
    if let Ok(dir) = echo_core::paths::logs_dir() {
        echo_core::log::init(&dir, "ui");
    }
    echo_core::log_info!("Echo {} 启动（空壳）", env!("CARGO_PKG_VERSION"));
}
