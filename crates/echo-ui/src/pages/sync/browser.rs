//! 浏览器授权和取消。耗时请求运行在后台，界面只接收当前登录任务的结果。
use super::*;
use echo_sync::login::{self, quark_agent};
use std::time::Instant;

#[derive(Debug)]
enum LoginEvent {
    Status(String),
    Token(String),
    Failed(String),
    Cancelled,
}

pub(super) fn open_in_browser(url: &str) -> bool {
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return false;
    }
    std::process::Command::new("explorer.exe")
        .arg(url)
        .spawn()
        .is_ok()
}

pub(super) fn reset_browser_login(ui: &AppWindow, state: &SyncState) {
    if let Some(cancel) = state.login_cancel.lock().unwrap().take() {
        cancel.store(true, Ordering::Relaxed);
    }
    state.login_seq.fetch_add(1, Ordering::Relaxed);
    let d = ui.global::<SyncData>();
    d.set_sync_login_busy(false);
    d.set_sync_login_text("".into());
}

pub(super) fn start_browser_login(
    ui: &AppWindow,
    state: &SyncState,
    provider: SyncProvider,
    work_dir: String,
) {
    let cancel = Arc::new(AtomicBool::new(false));
    *state.login_cancel.lock().unwrap() = Some(cancel.clone());
    let seq = state.login_seq.fetch_add(1, Ordering::Relaxed) + 1;
    let d = ui.global::<SyncData>();
    d.set_sync_login_busy(true);
    d.set_sync_login_text("正在打开默认浏览器…".into());
    let (tx, rx) = std::sync::mpsc::channel::<LoginEvent>();
    let _ = std::thread::Builder::new()
        .name("echo-browser-login".into())
        .spawn(move || browser_login_flow(provider, work_dir, cancel, tx));
    poll_login_result(ui.as_weak(), state.clone(), rx, seq, provider);
}

fn browser_login_flow(
    provider: SyncProvider,
    work_dir: String,
    cancel: Arc<AtomicBool>,
    tx: std::sync::mpsc::Sender<LoginEvent>,
) {
    let result = (|| -> Result<Option<String>, String> {
        if provider == SyncProvider::Quark {
            let session =
                quark_agent::begin("Echo Windows", &work_dir).map_err(|e| e.to_string())?;
            if cancel.load(Ordering::Relaxed) {
                return Ok(None);
            }
            if !open_in_browser(&session.url) {
                return Err("无法打开默认浏览器，请检查系统默认浏览器设置。".into());
            }
            let _ = tx.send(LoginEvent::Status(
                "已打开默认浏览器，请在浏览器中确认夸克授权…".into(),
            ));
            let token = wait_for_login_token(cancel, || quark_agent::poll(&session))?;
            match token {
                Some(token) => login::normalize_login_token(provider, &token)
                    .map(Some)
                    .map_err(|e| e.to_string()),
                None => Ok(None),
            }
        } else {
            let code = login::weiyun_login_code();
            let url = login::weiyun_login_url(&code);
            if cancel.load(Ordering::Relaxed) {
                return Ok(None);
            }
            if !open_in_browser(&url) {
                return Err("无法打开默认浏览器，请检查系统默认浏览器设置。".into());
            }
            let _ = tx.send(LoginEvent::Status(
                "已打开默认浏览器，请在浏览器中完成微云授权…".into(),
            ));
            let token = wait_for_login_token(cancel, || login::poll_weiyun_login(&code))?;
            match token {
                Some(token) => login::normalize_login_token(provider, &token)
                    .map(Some)
                    .map_err(|e| e.to_string()),
                None => Ok(None),
            }
        }
    })();
    let event = match result {
        Ok(Some(token)) => LoginEvent::Token(token),
        Ok(None) => LoginEvent::Cancelled,
        Err(error) => LoginEvent::Failed(error),
    };
    let _ = tx.send(event);
}

fn wait_for_login_token<F>(cancel: Arc<AtomicBool>, mut poll: F) -> Result<Option<String>, String>
where
    F: FnMut() -> echo_sync::Result<Option<String>>,
{
    let deadline = Instant::now() + Duration::from_secs(300);
    let mut first = true;
    loop {
        let delay = if first { 1200 } else { 3000 };
        first = false;
        let until = Instant::now() + Duration::from_millis(delay);
        while Instant::now() < until {
            if cancel.load(Ordering::Relaxed) {
                return Ok(None);
            }
            std::thread::sleep(Duration::from_millis(150));
        }
        if Instant::now() >= deadline {
            return Err("等待浏览器授权超时，请重新点击登录。".into());
        }
        if cancel.load(Ordering::Relaxed) {
            return Ok(None);
        }
        if let Ok(Some(token)) = poll() {
            return Ok(Some(token));
        }
    }
}

fn poll_login_result(
    weak: slint::Weak<AppWindow>,
    state: SyncState,
    rx: std::sync::mpsc::Receiver<LoginEvent>,
    seq: u64,
    provider: SyncProvider,
) {
    use std::sync::mpsc::TryRecvError;
    let Some(ui) = weak.upgrade() else { return };
    if seq != state.login_seq.load(Ordering::Relaxed) {
        return;
    }
    match rx.try_recv() {
        Ok(LoginEvent::Status(text)) => {
            ui.global::<SyncData>().set_sync_login_text(text.into());
            reschedule_login(weak, state, rx, seq, provider);
        }
        Ok(LoginEvent::Token(token)) => {
            let d = ui.global::<SyncData>();
            *state.login_cancel.lock().unwrap() = None;
            d.set_sync_login_busy(false);
            *state.stored.lock().unwrap() = Some(StoredCredentials {
                provider: Some(provider),
                creds: Credentials {
                    username: String::new(),
                    password: token,
                },
            });
            d.set_sync_token("".into());
            d.set_sync_password("".into());
            d.set_sync_token_placeholder("已通过浏览器授权，留空沿用".into());
            d.set_sync_login_text("浏览器授权成功，凭据已填入。".into());
            d.set_sync_preview_ok(false);
            d.set_sync_preview_text("正在连接存储服务并预览合并…".into());
            ui.global::<SyncData>().invoke_sync_preview();
        }
        Ok(LoginEvent::Failed(error)) => {
            *state.login_cancel.lock().unwrap() = None;
            let d = ui.global::<SyncData>();
            d.set_sync_login_busy(false);
            d.set_sync_login_text(format!("浏览器登录失败：{error}").into());
        }
        Ok(LoginEvent::Cancelled) => {
            *state.login_cancel.lock().unwrap() = None;
            let d = ui.global::<SyncData>();
            d.set_sync_login_busy(false);
            d.set_sync_login_text("已取消登录。".into());
        }
        Err(TryRecvError::Empty) => reschedule_login(weak, state, rx, seq, provider),
        Err(TryRecvError::Disconnected) => {
            *state.login_cancel.lock().unwrap() = None;
            let d = ui.global::<SyncData>();
            d.set_sync_login_busy(false);
            d.set_sync_login_text("浏览器登录流程意外中断，请重试。".into());
        }
    }
}

fn reschedule_login(
    weak: slint::Weak<AppWindow>,
    state: SyncState,
    rx: std::sync::mpsc::Receiver<LoginEvent>,
    seq: u64,
    provider: SyncProvider,
) {
    slint::Timer::single_shot(Duration::from_millis(120), move || {
        poll_login_result(weak, state, rx, seq, provider);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_login_rejects_non_http_urls() {
        assert!(!open_in_browser("file:///C:/temp/login.html"));
        assert!(!open_in_browser("javascript:alert(1)"));
        assert!(!open_in_browser("quark://open"));
    }

    #[test]
    fn browser_login_cancel_returns_none() {
        let cancel = Arc::new(AtomicBool::new(true));
        let result = wait_for_login_token(cancel, || Ok(None)).unwrap();
        assert_eq!(result, None);
    }

    #[test]
    fn browser_login_polls_until_token() {
        let cancel = Arc::new(AtomicBool::new(false));
        let result = wait_for_login_token(cancel, || Ok(Some("token".into()))).unwrap();
        assert_eq!(result.as_deref(), Some("token"));
    }
}
