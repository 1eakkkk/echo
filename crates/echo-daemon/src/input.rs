//! Raw Input（`RIDEV_INPUTSINK`）：按键、点击、滚轮、鼠标移动距离。
//!
//! WM_INPUT 的处理必须很轻：栈上缓冲、不分配内存。隐私红线：只计数，不保存按键顺序或内容。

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
    GetCursorPos, RI_KEY_BREAK, RI_MOUSE_HWHEEL, RI_MOUSE_WHEEL, WHEEL_DELTA,
};

use crate::counts::Button;
use crate::keys::{self, KeyState};
use crate::recorder::Recorder;

const RI_MOUSE_LEFT_DOWN: u16 = 0x0001;
const RI_MOUSE_RIGHT_DOWN: u16 = 0x0004;
const RI_MOUSE_MIDDLE_DOWN: u16 = 0x0010;
/// 单次事件里光标跳得比这还远，认为是程序瞬移光标，不计距离
const MAX_JUMP_PX: f64 = 1500.0;
const MM_PER_INCH: f64 = 25.4;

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

#[derive(Default)]
pub struct InputTracker {
    keys: KeyState,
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
            RIM_TYPEKEYBOARD => self.on_key(unsafe { raw.data.keyboard }, rec, now, tz),
            RIM_TYPEMOUSE => self.on_mouse(unsafe { raw.data.mouse }, rec, now),
            _ => {}
        }
    }

    fn on_key(&mut self, kb: RAWKEYBOARD, rec: &mut Recorder, now: i64, tz: &dyn TimeZone) {
        let Some(vk) = keys::normalize_vk(kb.VKey, kb.MakeCode, kb.Flags) else {
            return;
        };
        if kb.Flags as u32 & RI_KEY_BREAK != 0 {
            self.keys.release(vk);
            return;
        }
        if !self.keys.press(vk) {
            return; // 长按重复
        }
        let combo = if keys::is_modifier(vk) {
            None
        } else {
            keys::match_shortcut(self.keys.modifiers(), vk)
        };
        rec.add_key(vk, combo, now, tz);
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
        let mut p = POINT { x: 0, y: 0 };
        if unsafe { GetCursorPos(&mut p) } == 0 {
            self.last_pt = None;
            return;
        }
        let px = move_delta_px(
            self.last_pt,
            p,
            m.lLastX,
            m.lLastY,
            m.usFlags & MOUSE_MOVE_ABSOLUTE != 0,
        );
        if px > 0.0 && px < MAX_JUMP_PX {
            let dpi = self.dpi_at(p);
            rec.add_mouse_mm(px / dpi * MM_PER_INCH, now);
        }
        self.last_pt = Some(p);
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
        self.keys.clear();
        self.wheel_acc = 0;
        self.invalidate_monitors();
    }

    /// 定时校正：丢了抬起事件（例如管理员窗口在前台时松开）的键，按系统真实状态清掉。
    pub fn reconcile_keys(&mut self) {
        if !self.keys.any_down() {
            return;
        }
        for vk in 1..=254u8 {
            if self.keys.is_down(vk) && unsafe { GetAsyncKeyState(vk as i32) } as u16 & 0x8000 == 0
            {
                self.keys.release(vk);
            }
        }
    }
}

/// 计算本次鼠标移动的像素距离。
/// 优先使用光标屏幕坐标差（与显示器 DPI 对应）；当 3D / FPS 游戏把光标锁在屏幕中心
/// 导致 `GetCursorPos` 不变时，退回 Raw Input 相对位移（`lLastX` / `lLastY`）。
fn move_delta_px(last: Option<POINT>, cur: POINT, raw_dx: i32, raw_dy: i32, absolute: bool) -> f64 {
    let Some(last) = last else {
        return 0.0;
    };
    let px = ((cur.x - last.x) as f64).hypot((cur.y - last.y) as f64);
    if px > 0.0 {
        px
    } else if !absolute {
        (raw_dx as f64).hypot(raw_dy as f64)
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn move_delta_uses_cursor_and_falls_back_to_raw_when_cursor_locked() {
        let center = POINT { x: 960, y: 540 };
        assert_eq!(move_delta_px(None, center, 10, 0, false), 0.0);
        assert_eq!(
            move_delta_px(Some(center), POINT { x: 963, y: 544 }, 1, 1, false),
            5.0
        );
        // FPS 锁定光标在中心：光标坐标不变，退回相对位移
        assert_eq!(move_delta_px(Some(center), center, 3, 4, false), 5.0);
        // 绝对坐标设备不动时不误用原始坐标
        assert_eq!(move_delta_px(Some(center), center, 32768, 32768, true), 0.0);
    }
}
