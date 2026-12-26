//! 键盘统计页（DESIGN.md 11.3）：总按键数、ANSI 键盘热力图、快捷键排行、24 小时敲击分布、鼠标分区。
//!
//! 数据流：进入页面、切换期间及可见时输入变化后，向后台线程（[`data::Worker`]）发一次刷新；它查只读数据库、
//! 合并 daemon 未落盘的增量，整理成 [`view::KeyboardView`]，再用 `slint::invoke_from_event_loop`
//! 交回界面线程写入 `KeyboardData`。隐私：只有「键码 × 小时」的计数，没有内容和顺序。

mod data;
mod layout;
mod view;
#[cfg(test)]
mod view_tests;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::mpsc;

use echo_core::convert;
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use super::sync_model;
use crate::app::AppCtx;
use crate::{AppWindow, KeyboardData, KeyboardHour, KeyboardKey, KeyboardShortcut, Page, Router};
use view::Period;

struct KeyboardState {
    anchor: Cell<Option<time::Date>>,
    ui: slint::Weak<AppWindow>,
    ctx: Rc<AppCtx>,
    tx: RefCell<Option<mpsc::Sender<data::Job>>>,
    generation: Cell<u64>,
    /// 有一次刷新还没回来时为 true；期间又有新请求就记在 `pending`，回来后再发
    busy: Cell<bool>,
    pending: Cell<bool>,
    keys: Rc<VecModel<KeyboardKey>>,
    shortcuts: Rc<VecModel<KeyboardShortcut>>,
    hours: Rc<VecModel<KeyboardHour>>,
}

thread_local! {
    /// 后台线程的结果回到界面线程后，在这里找到页面状态。
    static STATE: RefCell<Option<Rc<KeyboardState>>> = const { RefCell::new(None) };
}

pub fn setup(ui: &AppWindow, ctx: &Rc<AppCtx>) {
    let state = Rc::new(KeyboardState {
        anchor: Cell::new(None),
        ui: ui.as_weak(),
        ctx: ctx.clone(),
        tx: RefCell::new(None),
        generation: Cell::new(0),
        busy: Cell::new(false),
        pending: Cell::new(false),
        keys: Rc::new(VecModel::default()),
        shortcuts: Rc::new(VecModel::default()),
        hours: Rc::new(VecModel::default()),
    });
    STATE.with(|s| *s.borrow_mut() = Some(state.clone()));
    ui.global::<crate::ArchiveData>().on_shift(shift);
    super::archive::setup(ui, ctx);

    let d = ui.global::<KeyboardData>();
    setup_shortcuts(ui, ctx);
    d.set_keys(ModelRc::from(state.keys.clone()));
    d.set_shortcuts(ModelRc::from(state.shortcuts.clone()));
    d.set_hours(ModelRc::from(state.hours.clone()));

    {
        let weak = Rc::downgrade(&state);
        d.on_period_changed(move |_| {
            if let Some(state) = weak.upgrade() {
                state.refresh(false);
            }
        });
    }

    let weak = Rc::downgrade(&state);
    ctx.on_page_shown(move |page| {
        if page == Page::Keyboard
            && let Some(state) = weak.upgrade()
        {
            state.refresh(false);
        }
    });
    super::live::subscribe(ui, ctx, Page::Keyboard, || {
        STATE.with(|slot| {
            if let Some(s) = slot.borrow().as_ref()
                && !s.busy.get()
                && s.anchor.get().is_none()
            {
                s.refresh(true);
            }
        });
    });
}

fn setup_shortcuts(ui: &AppWindow, ctx: &Rc<AppCtx>) {
    use echo_core::shortcuts::{self, Shortcut};

    let names = Rc::new(VecModel::from(
        ctx.config()
            .record
            .shortcuts
            .iter()
            .map(SharedString::from)
            .collect::<Vec<_>>(),
    ));
    let d = ui.global::<KeyboardData>();
    d.set_allowlist(ModelRc::from(names.clone()));
    d.set_capture_all_shortcuts(ctx.config().record.shortcut_capture_all);

    {
        let (weak, ctx) = (ui.as_weak(), ctx.clone());
        d.on_set_capture_all_shortcuts(move |enabled| {
            let prev = ctx.config().record.shortcut_capture_all;
            if !ctx.update_record(|record| record.shortcut_capture_all = enabled)
                && let Some(ui) = weak.upgrade()
            {
                ui.global::<KeyboardData>().set_capture_all_shortcuts(prev);
            }
        });
    }

    d.on_format_recorded_shortcut(|ctrl, shift, alt, win, text| {
        format_recorded_shortcut(ctrl, shift, alt, win, text.as_str())
            .map(SharedString::from)
            .unwrap_or_default()
    });
    d.on_poll_recorded_shortcut(|| {
        poll_recorded_shortcut()
            .map(SharedString::from)
            .unwrap_or_default()
    });

    let ctx = ctx.clone();
    d.on_edit_shortcut(move |action, value| {
        let mut next = ctx.config().record.shortcuts.clone();
        match action.as_str() {
            "add" => {
                let Some(combo) = Shortcut::parse(value.as_str()) else {
                    return "组合无效，请输入 Ctrl、Alt 或 Win 加一个主键，如 Alt+S".into();
                };
                if next.contains(&combo.name) {
                    return "白名单已包含这个组合".into();
                }
                next.insert(0, combo.name);
            }
            "remove" => next.retain(|name| name != value.as_str()),
            "restore" => next = shortcuts::defaults(),
            _ => return "操作无效".into(),
        }
        if !ctx.update_record(|record| record.shortcuts.clone_from(&next)) {
            return "保存失败，请检查配置文件是否可写".into();
        }
        names.set_vec(next.into_iter().map(SharedString::from).collect::<Vec<_>>());
        SharedString::default()
    });
}

pub(super) fn show_date(date: time::Date) {
    STATE.with(|s| {
        if let Some(s) = s.borrow().as_ref()
            && let Some(ui) = s.ui.upgrade()
        {
            ui.global::<KeyboardData>().set_period(0);
            s.anchor.set(Some(date));
            s.refresh(false);
        }
    });
}

fn shift(delta: i32) {
    use super::screen::period::{Mode, Period as Span};
    STATE.with(|s| {
        if let Some(s) = s.borrow().as_ref() {
            let cfg = s.ctx.config();
            let today = echo_core::daytime::logical_day(
                crate::clock::now_unix(),
                cfg.day_start(),
                &cfg.record.time_zone(),
            );
            let mode = match s.period() {
                Period::Today => Mode::Day,
                Period::Week => Mode::Week,
                Period::Month => Mode::Month,
            };
            let current = Span::containing(mode, s.anchor.get().unwrap_or(today));
            let next = if delta < 0 {
                current.prev()
            } else {
                current.next()
            };
            if next.first.year() >= 1970 {
                s.anchor.set(
                    (delta != 0 && !next.contains(today) && next.first < today)
                        .then_some(next.first),
                );
                s.refresh(false);
            }
        }
    });
}

impl KeyboardState {
    fn period(&self) -> Period {
        self.ui.upgrade().map_or(Period::Today, |ui| {
            Period::from_index(ui.global::<KeyboardData>().get_period())
        })
    }

    fn refresh(&self, periodic: bool) {
        if self.busy.get() {
            self.pending.set(true);
            return;
        }
        let job = data::Job {
            anchor: self.anchor.get(),
            record: self.ctx.config().record.clone(),
            periodic,
            period: self.period(),
            day_start: self.ctx.config().day_start(),
            tz: self.ctx.config().record.time_zone(),
            pipe_name: self.ctx.pipe.name().to_string(),
        };
        let mut tx = self.tx.borrow_mut();
        let sender = tx.get_or_insert_with(|| spawn_worker(self.generation.get()));
        if sender.send(job).is_err() {
            // 后台线程意外退出：下次重新起一个
            *tx = None;
            return;
        }
        self.busy.set(true);
    }

    fn apply(&self, out: data::Output) {
        self.busy.set(false);
        let pending = self.pending.replace(false);
        let Some(ui) = self.ui.upgrade() else { return };
        if ui.global::<Router>().get_current() != Page::Keyboard {
            return;
        }
        if pending || out.period != self.period() {
            // 查询期间用户又切换了期间：丢掉旧结果，按当前期间重查
            self.refresh(false);
            return;
        }
        if out.defer {
            return;
        }
        ui.global::<crate::ArchiveData>().set_past(out.past);
        if let Some((first, last, archive)) = out.archive {
            super::archive::keyboard(&ui, archive, first, last);
        }
        let v = out.view;
        let d = ui.global::<KeyboardData>();
        d.set_has_data(v.has_data);
        d.set_range_label(v.range_label.into());
        d.set_total_keys(v.total_keys as f32);
        d.set_keys_line(v.keys_line.into());
        d.set_top_key(v.top_key.into());
        d.set_peak_hour(v.peak_hour.into());

        let m = &v.mouse;
        d.set_clicks(m.clicks as f32);
        d.set_clicks_detail(
            format!(
                "左键 {} · 右键 {} · 中键 {}",
                convert::format_count(m.lclick),
                convert::format_count(m.rclick),
                convert::format_count(m.mclick)
            )
            .into(),
        );
        d.set_clicks_line(m.clicks_line.clone().into());
        d.set_scroll(m.scroll as f32);
        d.set_scroll_line(m.scroll_line.clone().into());
        d.set_distance(m.distance);
        d.set_distance_decimals(m.distance_decimals);
        d.set_distance_unit(m.distance_unit.into());
        d.set_distance_line(m.distance_line.clone().into());

        sync_model(
            &self.keys,
            v.keys
                .into_iter()
                .map(|k| KeyboardKey {
                    x: k.x,
                    y: k.y,
                    w: k.w,
                    h: k.h,
                    label: k.label.into(),
                    level: k.level,
                    tip: k.tip.into(),
                    numpad: k.numpad,
                })
                .collect(),
        );
        sync_model(
            &self.shortcuts,
            v.shortcuts
                .into_iter()
                .enumerate()
                .map(|(i, s)| {
                    // 嵌套的 ModelRc 按身份判等；组合键没变时复用原来的键帽列表。
                    let keys = self
                        .shortcuts
                        .row_data(i)
                        .map(|row| row.keys)
                        .filter(|keys| keys.iter().eq(s.keys.iter().map(String::as_str)))
                        .unwrap_or_else(|| {
                            ModelRc::new(VecModel::from(
                                s.keys
                                    .into_iter()
                                    .map(SharedString::from)
                                    .collect::<Vec<_>>(),
                            ))
                        });
                    KeyboardShortcut {
                        keys,
                        count: s.count.into(),
                        value: s.value,
                        tip: s.tip.into(),
                    }
                })
                .collect(),
        );
        sync_model(
            &self.hours,
            v.hours
                .into_iter()
                .map(|h| KeyboardHour {
                    value: h.value,
                    tip: h.tip.into(),
                })
                .collect(),
        );
        d.set_loading(false);
    }
}

/// 维护提交后断开缓存旧应用 ID 的查询线程，忽略已经投递到 UI 的旧结果。
pub(super) fn data_changed() {
    STATE.with(|slot| {
        let Some(state) = slot.borrow().clone() else {
            return;
        };
        state.generation.set(state.generation.get().wrapping_add(1));
        state.tx.borrow_mut().take();
        state.busy.set(false);
    });
}

/// 将 Slint `KeyEvent` 的修饰键和按键文本规范化为白名单快捷键名。
///
/// Windows 下部分组合（如 `Ctrl+1`）的 `event.text` 可能为空，或 `Ctrl+Shift+1` 传回 `!`，
/// 这里同时处理 Shift 符号还原、ASCII 控制字符还原，并在文本为空时通过 `GetAsyncKeyState` 兜底识别物理键码。
fn format_recorded_shortcut(
    ctrl: bool,
    shift: bool,
    alt: bool,
    win: bool,
    text: &str,
) -> Option<String> {
    if !ctrl && !alt && !win && !shift {
        return None;
    }
    let key = match text.chars().next() {
        Some(ch) => key_name_from_char(ch),
        None => current_pressed_key_name(),
    }?;
    let mut raw = String::new();
    if win {
        raw.push_str("Win+");
    }
    if ctrl {
        raw.push_str("Ctrl+");
    }
    if alt {
        raw.push_str("Alt+");
    }
    if shift {
        raw.push_str("Shift+");
    }
    raw.push_str(&key);
    echo_core::shortcuts::Shortcut::parse(&raw).map(|s| s.name)
}

fn key_name_from_char(ch: char) -> Option<String> {
    let s = match ch {
        '\u{0008}' => "Backspace",
        '\u{0009}' => "Tab",
        '\u{000a}' | '\u{000d}' => "Enter",
        '\u{001b}' => "Esc",
        ' ' => "Space",
        '\u{007f}' => "Delete",
        // Ctrl+A..Z 在部分事件中以 ASCII 1..=26 传入（排除已处理的 BS/Tab/LF/CR/Esc）
        '\u{0001}'..='\u{001a}' => {
            let letter = (b'A' + (ch as u8) - 1) as char;
            return Some(letter.to_string());
        }
        '\u{f700}' => "Up",
        '\u{f701}' => "Down",
        '\u{f702}' => "Left",
        '\u{f703}' => "Right",
        '\u{f704}'..='\u{f71b}' => return Some(format!("F{}", (ch as u32) - 0xf704 + 1)),
        '\u{f727}' => "Insert",
        '\u{f728}' => "Delete",
        '\u{f729}' => "Home",
        '\u{f72b}' => "End",
        '\u{f72c}' => "PgUp",
        '\u{f72d}' => "PgDn",
        // Shift 转换后的数字行与标点还原为物理主键
        '!' => "1",
        '@' => "2",
        '#' => "3",
        '$' => "4",
        '%' => "5",
        '^' => "6",
        '&' => "7",
        '*' => "8",
        '(' => "9",
        ')' => "0",
        '_' => "-",
        '+' => "=",
        '{' => "[",
        '}' => "]",
        '|' => "\\",
        ':' => ";",
        '"' => "'",
        '<' => ",",
        '>' => ".",
        '?' => "/",
        '~' => "`",
        c if c.is_ascii_alphanumeric() => return Some(c.to_ascii_uppercase().to_string()),
        ';' | '=' | ',' | '-' | '.' | '/' | '`' | '[' | '\\' | ']' | '\'' => {
            return Some(ch.to_string());
        }
        _ => return None,
    };
    Some(s.to_string())
}

/// 录制框聚焦期间直接读取 Win32 物理按键状态，绕过 Slint/winit 丢失 `Ctrl+数字` 或拦截 `Shift+Tab` 的限制。
fn poll_recorded_shortcut() -> Option<String> {
    use echo_core::shortcuts::{MOD_ALT, MOD_CTRL, MOD_SHIFT, MOD_WIN, format_combo};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    let down = |vk: u8| -> bool {
        // SAFETY: Win32 只读查询当前按键状态，高位为 1 表示正在按下。
        unsafe { GetAsyncKeyState(i32::from(vk)) < 0 }
    };
    let mut mods = 0u8;
    if down(0x11) || down(0xA2) || down(0xA3) {
        mods |= MOD_CTRL;
    }
    if down(0x10) || down(0xA0) || down(0xA1) {
        mods |= MOD_SHIFT;
    }
    if down(0x12) || down(0xA4) || down(0xA5) {
        mods |= MOD_ALT;
    }
    if down(0x5B) || down(0x5C) {
        mods |= MOD_WIN;
    }
    if mods == 0 {
        return None;
    }
    let vk = current_pressed_key_vk()?;
    format_combo(mods, vk)
}

/// 当 Slint 的 `event.text` 为空（例如 Windows 下按下 `Ctrl+数字`）时，查询当前按下的物理非修饰键。
fn current_pressed_key_name() -> Option<String> {
    let vk = current_pressed_key_vk()?;
    let combo = echo_core::shortcuts::format_combo(echo_core::shortcuts::MOD_CTRL, vk)?;
    combo.strip_prefix("Ctrl+").map(str::to_string)
}

fn current_pressed_key_vk() -> Option<u8> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    let candidates: &[u8] = &[
        b'0', b'1', b'2', b'3', b'4', b'5', b'6', b'7', b'8', b'9', b'A', b'B', b'C', b'D', b'E',
        b'F', b'G', b'H', b'I', b'J', b'K', b'L', b'M', b'N', b'O', b'P', b'Q', b'R', b'S', b'T',
        b'U', b'V', b'W', b'X', b'Y', b'Z', 0x70, 0x71, 0x72, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78,
        0x79, 0x7A, 0x7B, 0x7C, 0x7D, 0x7E, 0x7F, 0x80, 0x81, 0x82, 0x83, 0x84, 0x85, 0x86, 0x87,
        0x60, 0x61, 0x62, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69, 0x6A, 0x6B, 0x6D, 0x6E, 0x6F,
        0x08, 0x09, 0x0D, 0x13, 0x1B, 0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28, 0x2C,
        0x2D, 0x2E, 0xBA, 0xBB, 0xBC, 0xBD, 0xBE, 0xBF, 0xC0, 0xDB, 0xDC, 0xDD, 0xDE,
    ];
    candidates.iter().copied().find(|&vk| {
        // SAFETY: Win32 只读查询当前按键状态，高位为 1 表示正在按下。
        unsafe { GetAsyncKeyState(i32::from(vk)) < 0 }
    })
}

/// 起后台线程：串行处理刷新请求（积压时只做最新的一次），结果交回界面线程。
fn spawn_worker(generation: u64) -> mpsc::Sender<data::Job> {
    let (tx, rx) = mpsc::channel::<data::Job>();
    let spawned = std::thread::Builder::new()
        .name("keyboard-data".into())
        .spawn(move || {
            let mut worker = data::Worker::default();
            while let Ok(mut job) = rx.recv() {
                while let Ok(newer) = rx.try_recv() {
                    job = newer;
                }
                let out = worker.run(&job);
                let sent = slint::invoke_from_event_loop(move || {
                    STATE.with(|s| {
                        if let Some(state) = s.borrow().as_ref()
                            && state.generation.get() == generation
                        {
                            state.apply(out);
                        }
                    });
                });
                if sent.is_err() {
                    break; // 事件循环已经结束
                }
            }
        });
    if let Err(e) = spawned {
        echo_core::log_error!("键盘统计：启动后台查询线程失败：{e}");
    }
    tx
}
