//! 开发用的离屏截图（只在 debug 构建里）：
//!
//! ```text
//! Echo.exe --snapshot <输出目录> [--dark] [--accent <预设>] [--size <宽>x<高>] [--pages home,screen,...] [--celebrate]
//! ```
//!
//! 用软件渲染器离屏创建完整的 `AppWindow`，照常 `setup_all` 加载真实数据，依次切到每个页面，
//! 等后台查询和动画走完后各存一张 `<页面>.png`。不开窗口、不抢前台焦点，改界面时用来对照效果。
//! 用 `ECHO_DATA_DIR` 指向一份数据副本，避免改动正式数据（例如庆祝卡片看完会清空待庆祝列表）。

use std::collections::VecDeque;
use std::ffi::OsString;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use echo_core::config::AccentPreset;
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{EventLoopProxy, Platform, WindowAdapter, WindowEvent};
use slint::{ComponentHandle, EventLoopError, LogicalSize};

use crate::{AchievementData, AppWindow, DeveloperData, Page, Router, SettingsData, Theme};

pub const FLAG: &str = "--snapshot";

type Job = Box<dyn FnOnce() + Send>;

static CLOCK_OFFSET_MS: AtomicU64 = AtomicU64::new(0);

struct Proxy(Arc<Mutex<VecDeque<Job>>>);

impl EventLoopProxy for Proxy {
    fn quit_event_loop(&self) -> Result<(), EventLoopError> {
        Ok(())
    }
    fn invoke_from_event_loop(&self, event: Job) -> Result<(), EventLoopError> {
        self.0
            .lock()
            .map_err(|_| EventLoopError::EventLoopTerminated)?
            .push_back(event);
        Ok(())
    }
}

struct SnapPlatform {
    window: Rc<MinimalSoftwareWindow>,
    start: Instant,
    queue: Arc<Mutex<VecDeque<Job>>>,
}

#[cfg(test)]
thread_local! {
    static CLIPBOARD: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

impl Platform for SnapPlatform {
    #[cfg(test)]
    fn set_clipboard_text(&self, text: &str, _: slint::platform::Clipboard) {
        CLIPBOARD.with_borrow_mut(|value| text.clone_into(value));
    }

    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(self.window.clone())
    }
    fn duration_since_start(&self) -> Duration {
        self.start.elapsed() + Duration::from_millis(CLOCK_OFFSET_MS.load(Ordering::Relaxed))
    }
    fn new_event_loop_proxy(&self) -> Option<Box<dyn EventLoopProxy>> {
        Some(Box::new(Proxy(self.queue.clone())))
    }
}

struct Args {
    out: PathBuf,
    dark: bool,
    accent: Option<AccentPreset>,
    width: f32,
    height: f32,
    pages: Vec<String>,
    celebrate: bool,
}

fn parse(args: &[OsString]) -> Result<Args, String> {
    let s = |i: usize| args.get(i).and_then(|a| a.to_str()).unwrap_or_default();
    let mut a = Args {
        out: PathBuf::from(args.first().ok_or("缺少输出目录")?),
        dark: false,
        accent: None,
        width: 1200.0,
        height: 780.0,
        pages: [
            "home",
            "screen",
            "keyboard",
            "notifications",
            "settings",
            "achievements",
            "report",
        ]
        .iter()
        .map(|p| (*p).to_owned())
        .collect(),
        celebrate: false,
    };
    let mut i = 1;
    while i < args.len() {
        match s(i) {
            "--dark" => a.dark = true,
            "--celebrate" => a.celebrate = true,
            "--accent" => {
                i += 1;
                a.accent = Some(AccentPreset::parse(s(i)).ok_or("无法识别的强调色")?);
            }
            "--size" => {
                i += 1;
                let (w, h) = s(i).split_once('x').ok_or("尺寸格式是 宽x高")?;
                a.width = w.parse().map_err(|_| "宽度不是数字")?;
                a.height = h.parse().map_err(|_| "高度不是数字")?;
            }
            "--pages" => {
                i += 1;
                a.pages = s(i).split(',').map(str::to_owned).collect();
            }
            other => return Err(format!("未知参数：{other}")),
        }
        i += 1;
    }
    Ok(a)
}

fn page_of(name: &str) -> Option<Page> {
    Some(match name {
        "home" => Page::Home,
        "screen" => Page::Screen,
        "keyboard" => Page::Keyboard,
        "notifications" => Page::Notifications,
        "settings" | "settings-record" | "settings-privacy" | "settings-about" | "developer" => {
            Page::Settings
        }
        "achievements" => Page::Achievements,
        "report" => Page::Report,
        _ => return None,
    })
}

/// 命令行是 `--snapshot ...` 时截图并返回退出码；否则返回 `None`。
pub fn run_if_requested() -> Option<i32> {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    if args.first().is_none_or(|a| a != FLAG) {
        return None;
    }
    Some(match parse(&args[1..]) {
        Ok(a) => match run(&a) {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("snapshot: {e}");
                3
            }
        },
        Err(e) => {
            eprintln!("snapshot: {e}");
            1
        }
    })
}

fn run(a: &Args) -> Result<(), String> {
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    let queue = Arc::new(Mutex::new(VecDeque::new()));
    slint::platform::set_platform(Box::new(SnapPlatform {
        window: window.clone(),
        start: Instant::now(),
        queue: queue.clone(),
    }))
    .map_err(|e| e.to_string())?;

    let family = crate::fonts::register();
    let ctx = crate::app::AppCtx::load();
    let ui = AppWindow::new().map_err(|e| e.to_string())?;
    ui.global::<Theme>().set_font_family(family.into());
    crate::theme::apply(&ui, &ctx.config().appearance);
    let theme = ui.global::<Theme>();
    theme.set_dark(a.dark);
    if let Some(acc) = a.accent {
        theme.set_accent_preset(acc.index() as i32);
    }
    {
        let c = ctx.clone();
        ui.global::<Router>()
            .on_navigated(move |page| c.page_shown(page));
    }
    crate::pages::setup_all(&ui, &ctx);
    if !a.celebrate {
        ui.global::<AchievementData>().set_celebrate_visible(false);
    }

    window.dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: 1.0 });
    window.set_size(LogicalSize::new(a.width, a.height));
    ui.show().map_err(|e| e.to_string())?;
    ctx.page_shown(Page::Home);

    let pump = |ms: u64| {
        let end = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < end {
            let jobs: Vec<Job> = queue
                .lock()
                .map(|mut q| q.drain(..).collect())
                .unwrap_or_default();
            for j in jobs {
                j();
            }
            CLOCK_OFFSET_MS.fetch_add(200, Ordering::Relaxed);
            slint::platform::update_timers_and_animations();
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    pump(600);

    std::fs::create_dir_all(&a.out).map_err(|e| e.to_string())?;
    for name in &a.pages {
        let Some(page) = page_of(name) else {
            return Err(format!("未知页面：{name}"));
        };
        if page == Page::Settings {
            ui.global::<SettingsData>()
                .set_section(match name.as_str() {
                    "settings-record" => 1,
                    "settings-privacy" => 2,
                    "settings-about" => 3,
                    "developer" => {
                        let dev = ui.global::<DeveloperData>();
                        dev.set_enabled(true);
                        4
                    }
                    _ => 0,
                });
        }
        if page == Page::Report {
            crate::pages::report::open(&ui, 0, Page::Screen);
        } else {
            ui.global::<Router>().invoke_go(page);
        }
        pump(900);
        let shot = ui.window().take_snapshot().map_err(|e| e.to_string())?;
        let path = a.out.join(format!("{name}.png"));
        crate::pages::report::png_out::write_rgb(
            &path,
            shot.width(),
            shot.height(),
            shot.as_bytes(),
        )
        .map_err(|e| e.to_string())?;
        println!("{}", path.display());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Layout;
    use slint::{LogicalPosition, platform::PointerEventButton};

    #[test]
    fn sidebar_and_settings_interactions() {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        slint::platform::set_platform(Box::new(SnapPlatform {
            window: window.clone(),
            start: Instant::now(),
            queue: Arc::default(),
        }))
        .unwrap();
        let ui = AppWindow::new().unwrap();
        ui.global::<Theme>().set_system_reduce_motion(true);
        window.dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: 1. });
        window.set_size(LogicalSize::new(1200., 780.));
        ui.show().unwrap();
        let layout = ui.global::<Layout>();
        let click = |x: f32, y: f32| {
            let position = LogicalPosition::new(x, y);
            let button = PointerEventButton::Left;
            window.dispatch_event(WindowEvent::PointerMoved { position });
            window.dispatch_event(WindowEvent::PointerPressed { position, button });
            window.dispatch_event(WindowEvent::PointerReleased { position, button });
            CLOCK_OFFSET_MS.fetch_add(600, Ordering::Relaxed);
            slint::platform::update_timers_and_animations();
        };
        slint::platform::update_timers_and_animations();
        ui.window().take_snapshot().unwrap();
        assert_eq!(layout.get_content_width(), 1071.);
        click(32., 120.);
        assert_eq!(ui.global::<Router>().get_current(), Page::Screen);
        click(32., 752.);
        assert_eq!(ui.global::<Router>().get_current(), Page::Settings);
        click(150., 220.);
        assert_eq!(ui.global::<SettingsData>().get_section(), 2);
        click(150., 128.);
        assert_eq!(ui.global::<SettingsData>().get_section(), 0);
        let chosen = Rc::new(std::cell::Cell::new(-1));
        let selected = chosen.clone();
        ui.global::<SettingsData>()
            .on_set_theme(move |i| selected.set(i));
        click(740., 200.);
        assert_eq!(chosen.get(), 1);
        click(150., 312.);
        assert_eq!(ui.global::<SettingsData>().get_section(), 4);
        let dev = ui.global::<DeveloperData>();
        assert!(!dev.get_enabled());
        click(1148., 140.);
        assert!(dev.get_enabled());
        click(1110., 254.);
        CLIPBOARD.with_borrow(|text| assert!(text.contains("1200 × 780"), "{text:?}"));
        ui.global::<Theme>().set_system_reduce_motion(false);
        click(1148., 444.);
        assert!(dev.get_show_size());
        click(1148., 508.);
        assert!(ui.global::<Theme>().get_reduce_motion());
        click(1110., 572.);
        assert!(dev.get_preview());
        assert!(!ui.global::<AchievementData>().get_celebrate_visible());
        window.dispatch_event(WindowEvent::KeyPressed {
            text: slint::platform::Key::Escape.into(),
        });
        assert!(!dev.get_preview());
        click(1148., 140.);
        assert!(!dev.get_enabled());
        assert!(!dev.get_show_size());
        assert!(!ui.global::<Theme>().get_preview_reduce_motion());
        window.set_size(LogicalSize::new(960., 640.));
        slint::platform::update_timers_and_animations();
        assert!(layout.get_compact());
        assert_eq!(layout.get_content_width(), 831.);
    }
}
