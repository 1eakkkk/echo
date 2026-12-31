//! 后台同步只在用户配置后启动。手动模式阻塞等待通知，不定时读取配置或唤醒磁盘。

use std::path::PathBuf;
use std::sync::mpsc::{self, RecvTimeoutError, SyncSender, TrySendError};
use std::time::Duration;

use echo_core::config::Sync as Settings;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

use crate::win::now_unix;

pub const WM_APP_SYNC_RELOAD: u32 = WM_APP + 3;
const AUTO_INTERVAL: Duration = Duration::from_secs(120);

pub struct SyncWorker {
    tx: Option<SyncSender<()>>,
    db_path: PathBuf,
}

impl SyncWorker {
    pub fn new(db_path: PathBuf) -> Self {
        Self { tx: None, db_path }
    }

    pub fn configure(&mut self, hwnd: HWND, config_path: &std::path::Path, settings: &Settings) {
        self.tx = None;
        if !settings.enabled || !settings.is_configured() {
            return;
        }
        let (tx, rx) = mpsc::sync_channel(1);
        let config_path = config_path.to_owned();
        let db_path = self.db_path.clone();
        let hwnd = hwnd as usize;
        let auto = settings.auto_sync;
        let worker = std::thread::Builder::new()
            .name("echo-sync".into())
            .spawn(move || {
                let mut failures = 0;
                let mut delay = Duration::from_secs(5);
                loop {
                    if auto {
                        if let Err(RecvTimeoutError::Disconnected) = rx.recv_timeout(delay) {
                            break;
                        }
                    } else if rx.recv().is_err() {
                        break;
                    }
                    match echo_sync::service::sync_now(&config_path, &db_path, now_unix()) {
                        Ok(outcome) => {
                            failures = 0;
                            if outcome.config_changed {
                                // SAFETY: 只投递无参数消息，窗口已销毁时 PostMessageW 返回失败。
                                unsafe {
                                    PostMessageW(hwnd as HWND, WM_APP_SYNC_RELOAD, 0, 0);
                                }
                            }
                        }
                        Err(e) => {
                            failures += 1;
                            echo_core::log_warn!("多端同步未完成（第 {failures} 次）：{e}");
                        }
                    }
                    delay = backoff(failures);
                }
            });
        match worker {
            Ok(_) => self.tx = Some(tx),
            Err(e) => echo_core::log_warn!("启动同步线程失败：{e}"),
        }
    }

    /// 连续点击只排队一次。
    pub fn wake(&self) -> bool {
        self.tx
            .as_ref()
            .is_some_and(|tx| matches!(tx.try_send(()), Ok(()) | Err(TrySendError::Full(()))))
    }
}

fn backoff(failures: u32) -> Duration {
    match failures {
        0 => AUTO_INTERVAL,
        1..=4 => Duration::from_secs(30 << (failures - 1)),
        _ => Duration::from_secs(300),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_delays_and_default_off() {
        let mut worker = SyncWorker::new(PathBuf::new());
        worker.configure(
            std::ptr::null_mut(),
            std::path::Path::new(""),
            &Settings::default(),
        );
        assert!(!worker.wake());
        assert_eq!(
            [0, 1, 2, 3, 4, 5, 6].map(|n| backoff(n).as_secs()),
            [120, 30, 60, 120, 240, 300, 300]
        );
    }
}
