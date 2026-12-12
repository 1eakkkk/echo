//! daemon 的全部状态，以及启动、定时 tick、落盘、托盘刷新。事件处理见 `events.rs`。

use std::collections::HashMap;
use std::path::PathBuf;

use echo_core::config::Config;
use echo_core::daytime;
use echo_core::model::{AppId, SysEventKind, TimeRange};
use echo_core::reminder::ritual::SessionEvent;
use echo_core::{Db, stats};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::System::Power::RegisterSuspendResumeNotification;
use windows_sys::Win32::System::RemoteDesktop::{
    NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification, WTSUnRegisterSessionNotification,
};
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DEVICE_NOTIFY_WINDOW_HANDLE, GetForegroundWindow, KillTimer, SetCoalescableTimer,
};

use crate::foreground::Hook;
use crate::input::InputTracker;
use crate::pipe::PipeServer;
use crate::recorder::Recorder;
use crate::scheduler::Scheduler;
use crate::toast::Toaster;
use crate::tray::{Tray, format_duration};
use crate::tz::Win32Tz;
use crate::win::now_unix;
use crate::{appinfo, idle, input};

pub const TIMER_TICK: usize = 1;
pub const TIMER_UWP: usize = 2;
const TICK_MS: u32 = 5_000;
const FLUSH_SECS: i64 = 60;
/// 两次 tick 间隔超过这么多秒，说明系统挂起过（例如现代待机没有发 PBT_APMSUSPEND）
const GAP_SECS: i64 = 60;
const MAX_PENDING: usize = 200_000;
const META_BOOT: &str = "daemon.boot_ts";
pub const META_PAUSE: &str = "daemon.paused_until";

pub struct Daemon {
    pub hwnd: HWND,
    pub own_pid: u32,
    pub db: Db,
    pub config: Config,
    pub config_path: PathBuf,
    pub tz: Win32Tz,
    pub rec: Recorder,
    pub input: InputTracker,
    /// 小写 exe 路径 → app_id（只缓存没被排除的应用）
    pub apps: HashMap<String, AppId>,
    pub tray: Tray,
    pub pipe: Option<PipeServer>,
    pub hook: Option<Hook>,
    pub scheduler: Scheduler,
    pub toaster: Toaster,
    pub started_at: i64,
    pub last_flush: Option<i64>,
    last_flush_try: i64,
    last_tick: i64,
    last_minute: i64,
    pub paused_until: Option<i64>,
    pub last_fg: HWND,
    pub uwp_retries: u32,
    pub quitting: bool,
}

impl Daemon {
    pub fn new(hwnd: HWND, db: Db, config: Config, config_path: PathBuf) -> Self {
        let now = now_unix();
        Daemon {
            hwnd,
            own_pid: std::process::id(),
            db,
            rec: Recorder::new(config.day_start()),
            config,
            config_path,
            tz: Win32Tz::load(),
            input: InputTracker::default(),
            apps: HashMap::new(),
            tray: Tray::new(hwnd),
            pipe: None,
            hook: None,
            scheduler: Scheduler::default(),
            toaster: Toaster::default(),
            started_at: now,
            last_flush: None,
            last_flush_try: now,
            last_tick: now,
            last_minute: now / 60,
            paused_until: None,
            last_fg: std::ptr::null_mut(),
            uwp_retries: 0,
            quitting: false,
        }
    }

    pub fn start(&mut self) {
        let now = now_unix();
        let hwnd = self.hwnd;
        if !input::register(hwnd) {
            echo_core::log_error!("注册 Raw Input 失败");
        }
        self.hook = Hook::install(hwnd);
        if self.hook.is_none() {
            echo_core::log_error!("SetWinEventHook 失败");
        }
        unsafe {
            WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION);
            RegisterSuspendResumeNotification(hwnd, DEVICE_NOTIFY_WINDOW_HANDLE);
            SetCoalescableTimer(hwnd, TIMER_TICK, TICK_MS, None, 1_000);
        }
        self.pipe = PipeServer::start(&echo_core::ipc::pipe_name_for_current_user());
        self.tray.set_night(self.is_night(now));
        if !self.tray.add() {
            echo_core::log_warn!("添加托盘图标失败（Explorer 可能还没启动，等 TaskbarCreated）");
        }

        // 开机 / daemon 启动事件
        let boot_ts = now - (unsafe { GetTickCount64() } / 1000) as i64;
        let known: Option<i64> = self
            .db
            .meta_get(META_BOOT)
            .ok()
            .flatten()
            .and_then(|v| v.parse().ok());
        if known.is_none_or(|k| (k - boot_ts).abs() > 120) {
            self.rec.push_event(SysEventKind::Boot, boot_ts);
            let _ = self.db.meta_set(META_BOOT, &boot_ts.to_string());
        }
        self.rec.push_event(SysEventKind::DaemonStart, now);

        // 恢复跨重启的暂停
        let paused: Option<i64> = self
            .db
            .meta_get(META_PAUSE)
            .ok()
            .flatten()
            .and_then(|v| v.parse().ok());
        if let Some(until) = paused.filter(|&u| u > now) {
            self.paused_until = Some(until);
            self.rec.set_paused(true, now);
        }

        // Toast / 提醒状态要在第一次落盘（会评估成就）之前就绪；WinRT 出错只记日志
        self.toaster = Toaster::init();
        self.scheduler = Scheduler::load(&self.db);

        let fg = unsafe { GetForegroundWindow() };
        if !fg.is_null() {
            self.on_foreground(fg);
        }
        self.flush(now, now);
        self.refresh_tray(now);

        // 安装后第一次运行弹欢迎卡片；否则按「开机」判定今天的早安
        self.check_welcome(now);
        self.on_ritual_event(SessionEvent::Boot);
        echo_core::log_info!(
            "daemon 已启动，管道 {}",
            if self.pipe.is_some() {
                "就绪"
            } else {
                "不可用"
            }
        );
    }

    pub fn is_night(&self, now: i64) -> bool {
        let h = daytime::local_hour(now, &self.tz);
        !(6..23).contains(&h)
    }

    /// 落盘时进行中的区间切到哪里：有输入时切到最后一次输入；看视频等「无输入但在场」时切到现在。
    /// 没切到的部分留在内存，之后要么继续延长，要么在判定离开时正好结束在最后一次输入。
    pub fn commit_point(&self, now: i64) -> i64 {
        let last = idle::last_input_ts(now);
        if now - last <= 2 || idle::idle_exempt() {
            now
        } else {
            last
        }
    }

    pub fn flush(&mut self, now: i64, cut: i64) {
        self.last_flush_try = now;
        self.rec.prepare_flush(cut, now);
        if self.rec.pending().is_empty() {
            self.last_flush = Some(now);
            self.after_flush(now);
            return;
        }
        // 删除全部数据后没收到 DataReset 时，内存里的 app_id 可能已经失效或指向别的应用
        self.heal_app_ids(now);
        let mut result = self.db.write_batch(self.rec.pending());
        if result.is_err() && self.heal_app_ids(now) {
            result = self.db.write_batch(self.rec.pending());
        }
        match result {
            Ok(()) => {
                self.rec.clear_pending();
                self.last_flush = Some(now);
                self.after_flush(now);
            }
            Err(e) => {
                echo_core::log_error!("落盘失败，下次重试：{e}");
                if self.rec.pending_len() > MAX_PENDING {
                    echo_core::log_error!("待落盘数据过多，丢弃");
                    self.rec.clear_pending();
                }
            }
        }
    }

    /// 落盘成功后（退出途中不做）：增量评估成就。
    fn after_flush(&mut self, now: i64) {
        if !self.quitting {
            self.evaluate_achievements(now);
        }
    }

    /// 检查内存里引用的 app_id 是否还和库里一致（几次主键查询）。不一致说明数据被删过：
    /// 按缓存的路径重新登记、改写内存数据，并清空整个缓存（之后按需重新查库）。返回是否有改动。
    pub fn heal_app_ids(&mut self, now: i64) -> bool {
        let mut stale: Vec<(AppId, Option<String>)> = Vec::new();
        for id in self.rec.app_ids() {
            let path = self
                .apps
                .iter()
                .find(|(_, v)| **v == id)
                .map(|(k, _)| k.clone());
            let ok = match self.db.app(id) {
                Ok(Some(info)) => path
                    .as_ref()
                    .is_none_or(|p| info.exe_path.eq_ignore_ascii_case(p)),
                Ok(None) => false,
                Err(_) => true, // 查不了就不动
            };
            if !ok {
                stale.push((id, path));
            }
        }
        if stale.is_empty() {
            return false;
        }
        echo_core::log_warn!("{} 个 app_id 已失效，重新登记", stale.len());
        self.apps.clear();
        // 先换成临时负数 id，避免新分配的 id 和另一个失效 id 撞车
        for (i, (id, _)) in stale.iter().enumerate() {
            self.rec.remap_app(*id, Some(-1 - i as AppId));
        }
        for (i, (_, path)) in stale.iter().enumerate() {
            let new = path
                .as_ref()
                .and_then(|p| self.db.ensure_app(&appinfo::describe(p), now).ok());
            if let (Some(p), Some(n)) = (path, new) {
                self.apps.insert(p.clone(), n);
            }
            self.rec.remap_app(-1 - i as AppId, new);
        }
        true
    }

    /// 今天（逻辑日）的屏幕时长：已落盘 + 内存中。
    pub fn today_secs(&self, now: i64) -> i64 {
        let ds = self.config.day_start();
        let day = daytime::logical_day(now, ds, &self.tz);
        let range = TimeRange::from(daytime::day_range(day, ds, &self.tz));
        let stored = stats::screen_secs(self.db.conn(), range).unwrap_or(0);
        stored + self.rec.live_delta(now).focus_secs_in(range)
    }

    pub fn refresh_tray(&mut self, now: i64) {
        let tip = if self.rec.is_paused() {
            "Echo · 已暂停".to_string()
        } else {
            format!("Echo · 今天 {}", format_duration(self.today_secs(now)))
        };
        self.tray.set_tip(&tip);
    }

    pub fn tick(&mut self) {
        let now = now_unix();
        if now - self.last_tick > GAP_SECS && !self.rec.is_sleeping() {
            echo_core::log_info!("检测到 {} 秒的挂起，按睡眠处理", now - self.last_tick);
            self.rec.set_sleeping(true, self.last_tick);
            self.input.reset();
            self.rec.set_sleeping(false, now);
        }
        self.last_tick = now;

        if self.paused_until.is_some_and(|u| now >= u) {
            self.resume(now);
        }
        let fg = unsafe { GetForegroundWindow() };
        if !fg.is_null() && fg != self.last_fg {
            self.on_foreground(fg);
        }

        if self.rec.is_recording() {
            let last = idle::last_input_ts(now);
            match self.rec.away_since() {
                Some(since) if last > since => {
                    self.rec.activity(now);
                }
                Some(_) => {}
                None => {
                    let idle_secs = self.config.record.idle_secs() as i64;
                    if now - last >= idle_secs && !idle::idle_exempt() {
                        self.rec.go_away(last, now);
                    }
                }
            }
        }
        self.input.reconcile_keys();

        if now - self.last_flush_try >= FLUSH_SECS || now < self.last_flush_try {
            let cut = self.commit_point(now);
            self.flush(now, cut);
            self.refresh_tray(now);
        }
        if now / 60 != self.last_minute {
            self.last_minute = now / 60;
            self.tray.set_night(self.is_night(now));
            self.run_reminders(now);
        }
    }

    /// 退出前：记事件、结束区间、落盘、移除托盘。
    pub fn shutdown(&mut self, kind: SysEventKind) {
        if self.quitting {
            return;
        }
        self.quitting = true;
        let now = now_unix();
        self.rec.push_event(kind, now);
        let cut = self.commit_point(now);
        self.rec.set_sleeping(true, cut);
        self.flush(now, now);
        self.tray.remove();
        unsafe {
            KillTimer(self.hwnd, TIMER_TICK);
            KillTimer(self.hwnd, TIMER_UWP);
            WTSUnRegisterSessionNotification(self.hwnd);
        }
        self.hook = None;
        echo_core::log_info!("daemon 退出（{kind:?}）");
    }
}
