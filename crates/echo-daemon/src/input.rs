//! Raw Input（`RIDEV_INPUTSINK`）：按键、点击、滚轮、鼠标移动距离。
//!
//! 键盘与只读低级钩子按键位和事件时间配对，只计数，不保存按键顺序或内容。

use echo_core::daytime::TimeZone;
use windows_sys::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
};
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows_sys::Win32::UI::Input::{
    GetRawInputData, HRAWINPUT, MOUSE_MOVE_ABSOLUTE, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER,
    RAWKEYBOARD, RAWMOUSE, RID_INPUT, RIDEV_INPUTSINK, RIM_TYPEKEYBOARD, RIM_TYPEMOUSE,
    RegisterRawInputDevices,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CURSORINFO, GetCursorInfo, GetMessageTime, RI_KEY_BREAK, RI_MOUSE_HWHEEL, RI_MOUSE_WHEEL,
    WHEEL_DELTA,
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
/// Raw Input 与低级键盘钩子配对去重的时间窗口（毫秒，基于物理事件捕获时间戳）。
const KEY_DEDUP_WINDOW_MS: u32 = 150;
/// 连续这么多条物理 Raw 按键期间钩子回调计数毫无变化，判定钩子已被系统静默移除。
const STALE_HOOK_RAW_STREAK: u8 = 4;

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
    /// 更新单路按键状态；返回 `true` 表示这是一次新的物理按下（非抬起、非长按重复）。
    fn update(&mut self, vk: u8, is_up: bool, recording_app: bool) -> bool {
        if is_up {
            self.release(vk);
            return false;
        }
        if !self.keys.press(vk) {
            return false; // 长按重复
        }
        if keys::is_modifier(vk) && !recording_app {
            self.excluded_modifiers.press(vk);
        }
        true
    }

    fn release(&mut self, vk: u8) {
        self.keys.release(vk);
        self.excluded_modifiers.release(vk);
    }

    fn modifiers(&self) -> u8 {
        self.keys.modifiers()
    }

    fn excluded_down(&self) -> bool {
        self.excluded_modifiers.any_down()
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
                self.release(vk);
            }
        }
    }
}

fn within_dedup_window(a: u32, b: u32) -> bool {
    a.wrapping_sub(b) <= KEY_DEDUP_WINDOW_MS || b.wrapping_sub(a) <= KEY_DEDUP_WINDOW_MS
}

/// 每个键仅保留一份尚未配对的来源、次数和最近时间，不保存输入序列。
#[derive(Clone, Copy)]
struct Unmatched {
    source: KeySource,
    count: u8,
    time_ms: u32,
}

struct KeyDedup([Option<Unmatched>; 256]);

impl Default for KeyDedup {
    fn default() -> Self {
        Self([None; 256])
    }
}

impl KeyDedup {
    fn should_record(&mut self, source: KeySource, vk: u8, event_ms: u32) -> bool {
        let slot = &mut self.0[usize::from(vk)];
        if let Some(previous) = slot.as_mut()
            && within_dedup_window(previous.time_ms, event_ms)
        {
            if previous.source != source {
                previous.count -= 1;
                if previous.count == 0 {
                    *slot = None;
                }
                return false;
            }
            previous.count = previous.count.saturating_add(1);
            previous.time_ms = event_ms;
        } else {
            *slot = Some(Unmatched {
                source,
                count: 1,
                time_ms: event_ms,
            });
        }
        true
    }
}

#[derive(Default)]
pub struct InputTracker {
    raw_keys: KeyStream,
    ll_keys: KeyStream,
    dedup: KeyDedup,
    last_ll_cb_count: u64,
    raw_only_streak: u8,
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
                // SAFETY: 仅读取当前消息入队时的系统毫秒时间戳。
                let event_ms = unsafe { GetMessageTime() as u32 };
                self.observe_hook_health(crate::keyhook::callback_count());
                self.on_key_at(unsafe { raw.data.keyboard }, rec, now, event_ms, tz);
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
        self.raw_only_streak = 0;
        self.last_ll_cb_count = crate::keyhook::callback_count();
        self.on_ll_key_at(ev, rec, now, tz);
    }

    /// 结合双流计算当前有效修饰键：避免某修饰键只到达低级钩子时，先到的 Raw 主键漏判快捷键。
    fn effective_modifiers(&self, vk: u8) -> u8 {
        if keys::is_modifier(vk) || self.raw_keys.excluded_down() || self.ll_keys.excluded_down() {
            0
        } else {
            self.raw_keys.modifiers() | self.ll_keys.modifiers()
        }
    }

    fn on_ll_key_at(&mut self, ev: LlKeyEvent, rec: &mut Recorder, now: i64, tz: &dyn TimeZone) {
        let Some(vk) = keys::normalize_vk(ev.vkey, ev.scan, ev.ri_flags) else {
            return;
        };
        if let Some(mods) = self.key_press(
            KeySource::LowLevel,
            vk,
            ev.is_up,
            ev.time_ms,
            rec.current_app().is_some(),
        ) {
            rec.add_key(vk, mods, now, tz);
        }
    }

    fn on_key_at(
        &mut self,
        kb: RAWKEYBOARD,
        rec: &mut Recorder,
        now: i64,
        event_ms: u32,
        tz: &dyn TimeZone,
    ) {
        let Some(vk) = keys::normalize_vk(kb.VKey, kb.MakeCode, kb.Flags) else {
            return;
        };
        let is_up = kb.Flags as u32 & RI_KEY_BREAK != 0;
        if let Some(mods) = self.key_press(
            KeySource::Raw,
            vk,
            is_up,
            event_ms,
            rec.current_app().is_some(),
        ) {
            rec.add_key(vk, mods, now, tz);
        }
    }

    /// 两路共享按下、抬起和排除规则。只在首个有效按下时返回修饰键。
    fn key_press(
        &mut self,
        source: KeySource,
        vk: u8,
        is_up: bool,
        time_ms: u32,
        recording: bool,
    ) -> Option<u8> {
        let (stream, other) = match source {
            KeySource::Raw => (&mut self.raw_keys, &mut self.ll_keys),
            KeySource::LowLevel => (&mut self.ll_keys, &mut self.raw_keys),
        };
        if is_up && keys::is_modifier(vk) {
            other.release(vk);
        }
        if !stream.update(vk, is_up, recording) || !self.dedup.should_record(source, vk, time_ms) {
            return None;
        }
        recording.then(|| self.effective_modifiers(vk))
    }

    fn observe_hook_health(&mut self, cb_count: u64) {
        if cb_count != self.last_ll_cb_count {
            self.last_ll_cb_count = cb_count;
            self.raw_only_streak = 0;
        } else {
            self.raw_only_streak = self.raw_only_streak.saturating_add(1);
        }
    }

    /// 连续多次仅收到 Raw 键盘事件且低级钩子回调计数纹丝不动，说明可能被 Windows 超时移除。
    pub fn needs_hook_reinstall(&self) -> bool {
        self.raw_only_streak >= STALE_HOOK_RAW_STREAK
    }

    pub fn mark_hook_reinstalled(&mut self, cb_count: u64) {
        self.last_ll_cb_count = cb_count;
        self.raw_only_streak = 0;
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
        self.dedup = KeyDedup::default();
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
mod tests;
