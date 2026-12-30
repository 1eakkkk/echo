//! Raw Input（`RIDEV_INPUTSINK`）：按键、点击、滚轮、鼠标移动距离。
//!
//! WM_INPUT 的处理必须很轻：栈上缓冲、不分配内存。隐私红线：只计数，不保存按键顺序或内容。

use echo_core::daytime::TimeZone;
use windows_sys::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
};
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows_sys::Win32::UI::Input::{
    GetRawInputData, HRAWINPUT, MOUSE_MOVE_ABSOLUTE, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER,
    RAWKEYBOARD, RAWMOUSE, RID_INPUT, RIDEV_INPUTSINK, RIM_TYPEKEYBOARD, RIM_TYPEMOUSE,
    RegisterRawInputDevices,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CURSORINFO, GetCursorInfo, RI_KEY_BREAK, RI_MOUSE_HWHEEL, RI_MOUSE_WHEEL, WHEEL_DELTA,
};

use crate::counts::Button;
use crate::keyhook::LlKeyEvent;
use crate::keys::{self, KeyState};
use crate::recorder::Recorder;

const RI_MOUSE_LEFT_DOWN: u16 = 0x0001;
const RI_MOUSE_RIGHT_DOWN: u16 = 0x0004;
const RI_MOUSE_MIDDLE_DOWN: u16 = 0x0010;
/// 单次事件里光标跳得比这还远，认为是程序瞬移光标，不计距离
const MAX_JUMP_PX: f64 = 1500.0;
const MM_PER_INCH: f64 = 25.4;
/// Raw Input 与低级键盘钩子配对去重的时间窗口（毫秒）。
const KEY_DEDUP_WINDOW_MS: u64 = 150;

pub fn register(hwnd: HWND) -> bool {
    let dev = |usage| RAWINPUTDEVICE {
        usUsagePage: 0x01,
        usUsage: usage,
        dwFlags: RIDEV_INPUTSINK,
        hwndTarget: hwnd,
    };
    let rid = [dev(0x06), dev(0x02)]; // 键盘、鼠标
    unsafe {
        RegisterRawInputDevices(
            rid.as_ptr(),
            rid.len() as u32,
            size_of::<RAWINPUTDEVICE>() as u32,
        ) != 0
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum KeySource {
    Raw,
    LowLevel,
}

#[derive(Default)]
struct KeyStream {
    keys: KeyState,
    /// 被排除应用里按住的修饰键不参与后续应用的快捷键匹配。
    excluded_modifiers: KeyState,
}

impl KeyStream {
    fn on_event(&mut self, vk: u8, is_up: bool, recording_app: bool) -> Option<u8> {
        if is_up {
            self.keys.release(vk);
            self.excluded_modifiers.release(vk);
            return None;
        }
        if !self.keys.press(vk) {
            return None; // 长按重复
        }
        let mods = if keys::is_modifier(vk) {
            if !recording_app {
                self.excluded_modifiers.press(vk);
            }
            0
        } else if self.excluded_modifiers.any_down() {
            0
        } else {
            self.keys.modifiers()
        };
        Some(mods)
    }

    fn clear(&mut self) {
        self.keys.clear();
        self.excluded_modifiers.clear();
    }

    fn reconcile(&mut self) {
        if !self.keys.any_down() {
            return;
        }
        for vk in 1..=254u8 {
            if self.keys.is_down(vk) && unsafe { GetAsyncKeyState(vk as i32) } as u16 & 0x8000 == 0
            {
                self.keys.release(vk);
                self.excluded_modifiers.release(vk);
            }
        }
    }
}

/// Raw Input 与 `WH_KEYBOARD_LL` 双路按键配对消元：
/// 同一物理按键同时到达两路时只计一次；被全局热键拦截、只到达钩子的一路照常计入。
struct KeyDedup {
    raw_unmatched: [(u8, u64); 256],
    ll_unmatched: [(u8, u64); 256],
}

impl Default for KeyDedup {
    fn default() -> Self {
        KeyDedup {
            raw_unmatched: [(0, 0); 256],
            ll_unmatched: [(0, 0); 256],
        }
    }
}

impl KeyDedup {
    fn should_record(&mut self, source: KeySource, vk: u8, now_ms: u64) -> bool {
        let idx = usize::from(vk);
        let (mine, other) = match source {
            KeySource::Raw => (&mut self.raw_unmatched[idx], &mut self.ll_unmatched[idx]),
            KeySource::LowLevel => (&mut self.ll_unmatched[idx], &mut self.raw_unmatched[idx]),
        };
        if other.0 > 0 {
            if now_ms.saturating_sub(other.1) <= KEY_DEDUP_WINDOW_MS {
                other.0 -= 1;
                return false;
            }
            other.0 = 0;
        }
        if mine.0 > 0 && now_ms.saturating_sub(mine.1) > KEY_DEDUP_WINDOW_MS {
            mine.0 = 0;
        }
        mine.0 = mine.0.saturating_add(1);
        mine.1 = now_ms;
        true
    }

    fn clear(&mut self) {
        self.raw_unmatched = [(0, 0); 256];
        self.ll_unmatched = [(0, 0); 256];
    }
}

#[derive(Default)]
pub struct InputTracker {
    raw_keys: KeyStream,
    ll_keys: KeyStream,
    dedup: KeyDedup,
    wheel_acc: i32,
    last_pt: Option<POINT>,
    monitor: Option<(RECT, f64)>,
}

impl InputTracker {
    pub fn on_wm_input(
        &mut self,
        lparam: LPARAM,
        rec: &mut Recorder,
        tz: &dyn TimeZone,
        idle_secs: i64,
    ) {
        let mut raw: RAWINPUT = unsafe { std::mem::zeroed() };
        let mut size = size_of::<RAWINPUT>() as u32;
        let n = unsafe {
            GetRawInputData(
                lparam as HRAWINPUT,
                RID_INPUT,
                (&mut raw as *mut RAWINPUT).cast(),
                &mut size,
                size_of::<RAWINPUTHEADER>() as u32,
            )
        };
        if n == 0 || n == u32::MAX {
            return;
        }
        let now = crate::win::now_unix();
        if !rec.is_recording() {
            return;
        }
        rec.note_input(now, idle_secs);
        match raw.header.dwType {
            RIM_TYPEKEYBOARD => {
                let tick = unsafe { GetTickCount64() };
                self.on_key_at(unsafe { raw.data.keyboard }, rec, now, tick, tz);
            }
            RIM_TYPEMOUSE => self.on_mouse(unsafe { raw.data.mouse }, rec, now),
            _ => {}
        }
    }

    /// 来自 `WH_KEYBOARD_LL` 的异步按键通知（补抓被 `RegisterHotKey` 占用的全局热键）。
    pub fn on_ll_key(
        &mut self,
        ev: LlKeyEvent,
        rec: &mut Recorder,
        tz: &dyn TimeZone,
        idle_secs: i64,
    ) {
        let now = crate::win::now_unix();
        if !rec.is_recording() {
            return;
        }
        rec.note_input(now, idle_secs);
        let tick = unsafe { GetTickCount64() };
        self.on_ll_key_at(ev, rec, now, tick, tz);
    }

    fn on_ll_key_at(
        &mut self,
        ev: LlKeyEvent,
        rec: &mut Recorder,
        now: i64,
        tick_ms: u64,
        tz: &dyn TimeZone,
    ) {
        let Some(vk) = keys::normalize_vk(ev.vkey, ev.scan, ev.ri_flags) else {
            return;
        };
        let Some(mods) = self
            .ll_keys
            .on_event(vk, ev.is_up, rec.current_app().is_some())
        else {
            return;
        };
        if self.dedup.should_record(KeySource::LowLevel, vk, tick_ms) {
            rec.add_key(vk, mods, now, tz);
        }
    }

    fn on_key_at(
        &mut self,
        kb: RAWKEYBOARD,
        rec: &mut Recorder,
        now: i64,
        tick_ms: u64,
        tz: &dyn TimeZone,
    ) {
        let Some(vk) = keys::normalize_vk(kb.VKey, kb.MakeCode, kb.Flags) else {
            return;
        };
        let is_up = kb.Flags as u32 & RI_KEY_BREAK != 0;
        let Some(mods) = self
            .raw_keys
            .on_event(vk, is_up, rec.current_app().is_some())
        else {
            return;
        };
        if self.dedup.should_record(KeySource::Raw, vk, tick_ms) {
            rec.add_key(vk, mods, now, tz);
        }
    }

    fn on_mouse(&mut self, m: RAWMOUSE, rec: &mut Recorder, now: i64) {
        let (flags, data) = unsafe {
            let b = m.Anonymous.Anonymous;
            (b.usButtonFlags, b.usButtonData)
        };
        if flags & RI_MOUSE_LEFT_DOWN != 0 {
            rec.add_click(Button::Left, now);
        }
        if flags & RI_MOUSE_RIGHT_DOWN != 0 {
            rec.add_click(Button::Right, now);
        }
        if flags & RI_MOUSE_MIDDLE_DOWN != 0 {
            rec.add_click(Button::Middle, now);
        }
        if flags as u32 & (RI_MOUSE_WHEEL | RI_MOUSE_HWHEEL) != 0 {
            self.wheel_acc += (data as i16 as i32).abs();
            let ticks = self.wheel_acc / WHEEL_DELTA as i32;
            if ticks > 0 {
                self.wheel_acc %= WHEEL_DELTA as i32;
                rec.add_scroll(ticks as i64, now);
            }
        }
        if m.lLastX != 0 || m.lLastY != 0 || m.usFlags & MOUSE_MOVE_ABSOLUTE != 0 {
            self.on_move(m, rec, now);
        }
    }

    fn on_move(&mut self, m: RAWMOUSE, rec: &mut Recorder, now: i64) {
        if rec.current_app().is_none() {
            self.last_pt = None;
            return;
        }
        let mut cursor = CURSORINFO {
            cbSize: size_of::<CURSORINFO>() as u32,
            ..Default::default()
        };
        if unsafe { GetCursorInfo(&mut cursor) } == 0 {
            self.last_pt = None;
            return;
        }
        let p = cursor.ptScreenPos;
        let Some(last) = self.last_pt.replace(p) else {
            return;
        };
        let mm = move_mm(last, &cursor, &m, || self.dpi_at(p));
        if mm > 0.0 {
            rec.add_mouse_mm(mm, now);
        }
    }

    /// 光标所在显示器的有效 DPI（缓存显示器矩形，离开矩形才重新查）。
    fn dpi_at(&mut self, p: POINT) -> f64 {
        if let Some((r, dpi)) = self.monitor
            && p.x >= r.left
            && p.x < r.right
            && p.y >= r.top
            && p.y < r.bottom
        {
            return dpi;
        }
        unsafe {
            let mon = MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST);
            let mut mi: MONITORINFO = std::mem::zeroed();
            mi.cbSize = size_of::<MONITORINFO>() as u32;
            let (mut x, mut y) = (96u32, 96u32);
            let dpi = if GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut x, &mut y) == 0 && x > 0 {
                x as f64
            } else {
                96.0
            };
            if GetMonitorInfoW(mon, &mut mi) != 0 {
                self.monitor = Some((mi.rcMonitor, dpi));
            }
            dpi
        }
    }

    /// 显示器布局或 DPI 变了。
    pub fn invalidate_monitors(&mut self) {
        self.monitor = None;
        self.last_pt = None;
    }

    /// 锁屏 / 睡眠 / 暂停时清空按下状态和光标位置。
    pub fn reset(&mut self) {
        self.raw_keys.clear();
        self.ll_keys.clear();
        self.dedup.clear();
        self.wheel_acc = 0;
        self.invalidate_monitors();
    }

    /// 定时校正：丢了抬起事件（例如管理员窗口在前台时松开）的键，按系统真实状态清掉。
    pub fn reconcile_keys(&mut self) {
        self.raw_keys.reconcile();
        self.ll_keys.reconcile();
    }
}

/// 按屏幕像素计算里程。只有光标隐藏且被固定时才估算原始移动距离。
/// Raw Input 不提供鼠标的实际 CPI，锁定时按 800 CPI 估算，避免受显示缩放影响。
fn move_mm(last: POINT, cursor: &CURSORINFO, m: &RAWMOUSE, dpi: impl FnOnce() -> f64) -> f64 {
    let p = cursor.ptScreenPos;
    let px = (f64::from(p.x) - f64::from(last.x)).hypot(f64::from(p.y) - f64::from(last.y));
    if px > 0.0 {
        return if px < MAX_JUMP_PX {
            px / dpi() * MM_PER_INCH
        } else {
            0.0
        };
    }
    if cursor.flags != 0 || m.usFlags & MOUSE_MOVE_ABSOLUTE != 0 {
        return 0.0;
    }
    const ESTIMATED_CPI: f64 = 800.0;
    let counts = f64::from(m.lLastX).hypot(f64::from(m.lLastY));
    counts / ESTIMATED_CPI * MM_PER_INCH
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::CURSOR_SHOWING;

    #[test]
    fn shortcut_raw_input_requires_a_fresh_trigger_in_a_recorded_app() {
        use echo_core::daytime::{DayStart, FixedOffset};
        let mut r = Recorder::new(DayStart::default());
        r.set_shortcuts(&echo_core::shortcuts::defaults());
        let mut tracker = InputTracker::default();
        let mut send = |rec: &mut Recorder, vk, flags| {
            tracker.on_key_at(
                RAWKEYBOARD {
                    VKey: vk,
                    Flags: flags,
                    ..Default::default()
                },
                rec,
                101,
                1000,
                &FixedOffset(0),
            );
        };
        let up = RI_KEY_BREAK as u16;
        r.set_foreground(Some(1), 100);
        send(&mut r, 0x12, 2); // 右 Alt
        r.set_foreground(Some(2), 101);
        send(&mut r, 9, 0);
        send(&mut r, 9, 0); // 长按
        send(&mut r, 9, up);
        send(&mut r, 0x12, 2 | up);
        send(&mut r, 0x5c, 2);
        send(&mut r, 9, 0);
        send(&mut r, 9, up);
        send(&mut r, 0x44, 0);
        send(&mut r, 0x44, up);
        send(&mut r, 0x5c, 2 | up);
        r.set_foreground(None, 101);
        send(&mut r, 0x5b, 2);
        send(&mut r, 9, 0);
        send(&mut r, 9, up);
        r.set_foreground(Some(2), 101);
        send(&mut r, 0x44, 0); // 排除期间按下的 Win 不参与匹配
        send(&mut r, 0x44, up);
        send(&mut r, 0x5b, 2 | up);
        send(&mut r, 0x11, 2);
        send(&mut r, 0x10, 0);
        send(&mut r, 0x43, 0);
        let shortcuts = r.live_delta(102).shortcuts;
        assert_eq!(shortcuts.len(), 4);
        for name in ["Alt+Tab", "Win+Tab", "Win+D", "Ctrl+Shift+C"] {
            assert!(shortcuts.iter().any(|sc| sc.combo == name && sc.count == 1));
        }
    }

    #[test]
    fn ll_hook_captures_swallowed_global_hotkeys_and_dedups_normal_keys() {
        use echo_core::daytime::{DayStart, FixedOffset};
        let mut r = Recorder::new(DayStart::default());
        r.set_shortcuts(&["Ctrl+Alt+A".to_string(), "Ctrl+C".to_string()]);
        r.set_foreground(Some(1), 100);
        let tz = FixedOffset(0);
        let mut t = InputTracker::default();
        let up = RI_KEY_BREAK as u16;

        let ll = |vkey, scan, is_up| LlKeyEvent {
            vkey,
            scan,
            ri_flags: 0,
            is_up,
        };

        // 1. 普通 Ctrl+C：LL 与 Raw Input 同时到达，应只计 1 次快捷键与 2 次按键（Ctrl + C）
        t.on_ll_key_at(ll(0xA2, 0x1D, false), &mut r, 101, 1000, &tz);
        t.on_key_at(
            RAWKEYBOARD {
                VKey: 0x11,
                MakeCode: 0x1D,
                Flags: 0,
                ..Default::default()
            },
            &mut r,
            101,
            1002,
            &tz,
        );
        t.on_ll_key_at(ll(b'C' as u16, 0x2E, false), &mut r, 101, 1010, &tz);
        t.on_key_at(
            RAWKEYBOARD {
                VKey: b'C' as u16,
                MakeCode: 0x2E,
                Flags: 0,
                ..Default::default()
            },
            &mut r,
            101,
            1011,
            &tz,
        );
        t.on_ll_key_at(ll(b'C' as u16, 0x2E, true), &mut r, 101, 1030, &tz);
        t.on_key_at(
            RAWKEYBOARD {
                VKey: b'C' as u16,
                MakeCode: 0x2E,
                Flags: up,
                ..Default::default()
            },
            &mut r,
            101,
            1031,
            &tz,
        );
        t.on_ll_key_at(ll(0xA2, 0x1D, true), &mut r, 101, 1040, &tz);
        t.on_key_at(
            RAWKEYBOARD {
                VKey: 0x11,
                MakeCode: 0x1D,
                Flags: up,
                ..Default::default()
            },
            &mut r,
            101,
            1041,
            &tz,
        );

        // 2. 全局热键 Ctrl+Alt+A（如 QQ 截图）：Ctrl 和 Alt 到达两路，但主键 A 被 RegisterHotKey 拦截只到 LL
        t.on_ll_key_at(ll(0xA2, 0x1D, false), &mut r, 102, 2000, &tz);
        t.on_key_at(
            RAWKEYBOARD {
                VKey: 0x11,
                MakeCode: 0x1D,
                Flags: 0,
                ..Default::default()
            },
            &mut r,
            102,
            2001,
            &tz,
        );
        t.on_ll_key_at(ll(0xA4, 0x38, false), &mut r, 102, 2010, &tz);
        t.on_key_at(
            RAWKEYBOARD {
                VKey: 0x12,
                MakeCode: 0x38,
                Flags: 0,
                ..Default::default()
            },
            &mut r,
            102,
            2011,
            &tz,
        );
        t.on_ll_key_at(ll(b'A' as u16, 0x1E, false), &mut r, 102, 2020, &tz);
        t.on_ll_key_at(ll(b'A' as u16, 0x1E, true), &mut r, 102, 2050, &tz);
        t.on_ll_key_at(ll(0xA4, 0x38, true), &mut r, 102, 2060, &tz);
        t.on_ll_key_at(ll(0xA2, 0x1D, true), &mut r, 102, 2070, &tz);

        // 3. 极速双击 A（即使两路消息乱序到达）：精确计 2 次
        t.on_ll_key_at(ll(b'A' as u16, 0x1E, false), &mut r, 103, 3000, &tz);
        t.on_ll_key_at(ll(b'A' as u16, 0x1E, true), &mut r, 103, 3020, &tz);
        t.on_ll_key_at(ll(b'A' as u16, 0x1E, false), &mut r, 103, 3050, &tz);
        t.on_key_at(
            RAWKEYBOARD {
                VKey: b'A' as u16,
                MakeCode: 0x1E,
                Flags: 0,
                ..Default::default()
            },
            &mut r,
            103,
            3052,
            &tz,
        );
        t.on_key_at(
            RAWKEYBOARD {
                VKey: b'A' as u16,
                MakeCode: 0x1E,
                Flags: up,
                ..Default::default()
            },
            &mut r,
            103,
            3053,
            &tz,
        );
        t.on_key_at(
            RAWKEYBOARD {
                VKey: b'A' as u16,
                MakeCode: 0x1E,
                Flags: 0,
                ..Default::default()
            },
            &mut r,
            103,
            3054,
            &tz,
        );

        let delta = r.live_delta(104);
        assert_eq!(
            delta
                .shortcuts
                .iter()
                .find(|s| s.combo == "Ctrl+C")
                .map(|s| s.count),
            Some(1)
        );
        assert_eq!(
            delta
                .shortcuts
                .iter()
                .find(|s| s.combo == "Ctrl+Alt+A")
                .map(|s| s.count),
            Some(1)
        );
        // 总按键：Ctrl+C(2) + Ctrl+Alt+A(3) + 双击A(2) = 7
        let total_keys: i64 = delta.input.iter().map(|m| m.counts.keys).sum();
        assert_eq!(total_keys, 7);
    }

    #[test]
    fn raw_motion_requires_a_hidden_stationary_cursor_and_relative_input() {
        let center = POINT { x: 960, y: 540 };
        let mut cursor = CURSORINFO {
            ptScreenPos: center,
            ..Default::default()
        };
        let mut mouse = RAWMOUSE {
            lLastX: 3,
            lLastY: 4,
            ..Default::default()
        };
        assert_eq!(
            move_mm(center, &cursor, &mouse, || 192.0),
            5.0 / 800.0 * MM_PER_INCH
        );
        mouse.usFlags = MOUSE_MOVE_ABSOLUTE;
        assert_eq!(move_mm(center, &cursor, &mouse, || 96.0), 0.0);
        mouse.usFlags = 0;
        cursor.flags = CURSOR_SHOWING;
        let edge = POINT { x: 0, y: 100 };
        cursor.ptScreenPos = edge;
        assert_eq!(move_mm(edge, &cursor, &mouse, || 96.0), 0.0);
        assert_eq!(
            move_mm(POINT { x: 6, y: 108 }, &cursor, &mouse, || 96.0),
            10.0 / 96.0 * MM_PER_INCH
        );
        assert_eq!(
            move_mm(POINT { x: 2000, y: 100 }, &cursor, &mouse, || 96.0),
            0.0
        );
    }
}
