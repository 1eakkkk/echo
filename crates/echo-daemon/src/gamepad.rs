//! 手柄输入采集（动态加载系统自带的 XInput，零额外依赖）。
//!
//! - 无手柄连接时不开启高频定时器（仅在 5 秒 tick 或 `WM_DEVICECHANGE` 时探测）；
//! - 检测到手柄连接后开启 50 Hz（20 ms）定时器，所有手柄断开后立即关闭定时器；
//! - 只做边沿检测、扳机迟滞与摇杆死区滤波，只累加次数与行程（毫米），不保存按键顺序。

use std::ffi::c_void;

use echo_core::daytime::TimeZone;
use echo_core::model::GamepadButton;
use windows_sys::Win32::Foundation::{FreeLibrary, HMODULE, HWND};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer};

use crate::app::TIMER_GAMEPAD;
use crate::recorder::Recorder;
use crate::win::{now_unix, wide};

const MAX_SLOTS: usize = 4;
const GAMEPAD_POLL_MS: u32 = 20;
const ERROR_SUCCESS: u32 = 0;

// XInput 按钮位掩码（Win32 XInput.h）
const XINPUT_DPAD_UP: u16 = 0x0001;
const XINPUT_DPAD_DOWN: u16 = 0x0002;
const XINPUT_DPAD_LEFT: u16 = 0x0004;
const XINPUT_DPAD_RIGHT: u16 = 0x0008;
const XINPUT_START: u16 = 0x0010;
const XINPUT_BACK: u16 = 0x0020;
const XINPUT_LEFT_THUMB: u16 = 0x0040;
const XINPUT_RIGHT_THUMB: u16 = 0x0080;
const XINPUT_LEFT_SHOULDER: u16 = 0x0100;
const XINPUT_RIGHT_SHOULDER: u16 = 0x0200;
const XINPUT_A: u16 = 0x1000;
const XINPUT_B: u16 = 0x2000;
const XINPUT_X: u16 = 0x4000;
const XINPUT_Y: u16 = 0x8000;

const BUTTON_MAP: [(u16, GamepadButton); 14] = [
    (XINPUT_A, GamepadButton::South),
    (XINPUT_B, GamepadButton::East),
    (XINPUT_X, GamepadButton::West),
    (XINPUT_Y, GamepadButton::North),
    (XINPUT_LEFT_SHOULDER, GamepadButton::LeftShoulder),
    (XINPUT_RIGHT_SHOULDER, GamepadButton::RightShoulder),
    (XINPUT_BACK, GamepadButton::Back),
    (XINPUT_START, GamepadButton::Start),
    (XINPUT_LEFT_THUMB, GamepadButton::LeftThumb),
    (XINPUT_RIGHT_THUMB, GamepadButton::RightThumb),
    (XINPUT_DPAD_UP, GamepadButton::DpadUp),
    (XINPUT_DPAD_DOWN, GamepadButton::DpadDown),
    (XINPUT_DPAD_LEFT, GamepadButton::DpadLeft),
    (XINPUT_DPAD_RIGHT, GamepadButton::DpadRight),
];

/// 扳机迟滞阈值（0–255）：按下 ≥ 96 计一次，回落 ≤ 48 才允许下次触发。
const TRIGGER_PRESS: u8 = 96;
const TRIGGER_RELEASE: u8 = 48;

/// XInput 标准摇杆死区。
const LEFT_DEADZONE: f64 = 7849.0;
const RIGHT_DEADZONE: f64 = 8689.0;
const STICK_MAX: f64 = 32767.0;
/// 忽略死区边缘的微小抖动（归一化半径比例）。
const STICK_JITTER: f64 = 0.015;
/// 标准手柄摇杆中心推到边缘的拇指行程约 12 毫米。
const THUMBSTICK_RADIUS_MM: f64 = 12.0;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct XInputGamepad {
    pub w_buttons: u16,
    pub b_left_trigger: u8,
    pub b_right_trigger: u8,
    pub s_thumb_lx: i16,
    pub s_thumb_ly: i16,
    pub s_thumb_rx: i16,
    pub s_thumb_ry: i16,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct XInputState {
    dw_packet_number: u32,
    gamepad: XInputGamepad,
}

type XInputGetStateFn = unsafe extern "system" fn(u32, *mut XInputState) -> u32;

struct XInputLib {
    module: HMODULE,
    get_state: XInputGetStateFn,
}

impl XInputLib {
    fn load() -> Option<Self> {
        const DLLS: [&str; 3] = ["xinput1_4.dll", "xinput1_3.dll", "xinput9_1_0.dll"];
        for dll in DLLS {
            let name = wide(dll);
            // SAFETY: name 是 NUL 结尾的 UTF-16 系统 DLL 名。
            let module = unsafe { LoadLibraryW(name.as_ptr()) };
            if module.is_null() {
                continue;
            }
            // SAFETY: module 有效，符号名以 NUL 结尾。
            let proc = unsafe { GetProcAddress(module, c"XInputGetState".as_ptr().cast()) };
            if let Some(f) = proc {
                // SAFETY: XInputGetState 签名固定为 `DWORD WINAPI XInputGetState(DWORD, XINPUT_STATE*)`。
                let get_state: XInputGetStateFn =
                    unsafe { std::mem::transmute(f as *const c_void) };
                return Some(XInputLib { module, get_state });
            }
            // SAFETY: 未找到符号时立即释放模块句柄。
            unsafe { FreeLibrary(module) };
        }
        None
    }

    fn state(&self, slot: u32) -> Option<XInputState> {
        let mut state = XInputState::default();
        // SAFETY: state 是有效的输出缓冲。
        let err = unsafe { (self.get_state)(slot, &mut state) };
        (err == ERROR_SUCCESS).then_some(state)
    }
}

impl Drop for XInputLib {
    fn drop(&mut self) {
        if !self.module.is_null() {
            // SAFETY: module 由 LoadLibraryW 返回，仅释放一次。
            unsafe { FreeLibrary(self.module) };
        }
    }
}

#[derive(Debug, Default, PartialEq)]
struct SampleDelta {
    pressed: [Option<GamepadButton>; GamepadButton::COUNT],
    pressed_len: usize,
    lstick_mm: f64,
    rstick_mm: f64,
    active: bool,
}

impl SampleDelta {
    fn push(&mut self, button: GamepadButton) {
        if self.pressed_len < self.pressed.len() {
            self.pressed[self.pressed_len] = Some(button);
            self.pressed_len += 1;
            self.active = true;
        }
    }

    fn buttons(&self) -> impl Iterator<Item = GamepadButton> + '_ {
        self.pressed[..self.pressed_len].iter().flatten().copied()
    }
}

#[derive(Default)]
struct SlotState {
    initialized: bool,
    last_packet: u32,
    buttons_down: u16,
    lt_down: bool,
    rt_down: bool,
    lstick: (f64, f64),
    rstick: (f64, f64),
}

impl SlotState {
    fn clear(&mut self) {
        self.initialized = false;
        self.last_packet = 0;
        self.buttons_down = 0;
        self.lt_down = false;
        self.rt_down = false;
        self.lstick = (0.0, 0.0);
        self.rstick = (0.0, 0.0);
    }

    fn process(&mut self, packet: u32, gp: XInputGamepad) -> SampleDelta {
        let lpos = normalize_stick(gp.s_thumb_lx, gp.s_thumb_ly, LEFT_DEADZONE);
        let rpos = normalize_stick(gp.s_thumb_rx, gp.s_thumb_ry, RIGHT_DEADZONE);

        if !self.initialized {
            // 首次采样（刚连接或刚恢复记录）只同步基线状态，不把按住的键误计为新按下。
            self.initialized = true;
            self.last_packet = packet;
            self.buttons_down = gp.w_buttons;
            self.lt_down = gp.b_left_trigger >= TRIGGER_PRESS;
            self.rt_down = gp.b_right_trigger >= TRIGGER_PRESS;
            self.lstick = lpos;
            self.rstick = rpos;
            return SampleDelta::default();
        }
        if packet == self.last_packet {
            return SampleDelta::default();
        }
        self.last_packet = packet;

        let mut delta = SampleDelta::default();
        let rising = gp.w_buttons & !self.buttons_down;
        self.buttons_down = gp.w_buttons;
        if rising != 0 {
            for &(mask, btn) in &BUTTON_MAP {
                if rising & mask != 0 {
                    delta.push(btn);
                }
            }
        }

        if !self.lt_down && gp.b_left_trigger >= TRIGGER_PRESS {
            self.lt_down = true;
            delta.push(GamepadButton::LeftTrigger);
        } else if self.lt_down && gp.b_left_trigger <= TRIGGER_RELEASE {
            self.lt_down = false;
        }

        if !self.rt_down && gp.b_right_trigger >= TRIGGER_PRESS {
            self.rt_down = true;
            delta.push(GamepadButton::RightTrigger);
        } else if self.rt_down && gp.b_right_trigger <= TRIGGER_RELEASE {
            self.rt_down = false;
        }

        let dl = (lpos.0 - self.lstick.0).hypot(lpos.1 - self.lstick.1);
        if dl >= STICK_JITTER {
            delta.lstick_mm = dl * THUMBSTICK_RADIUS_MM;
            delta.active = true;
            self.lstick = lpos;
        } else if lpos == (0.0, 0.0) {
            self.lstick = (0.0, 0.0);
        }

        let dr = (rpos.0 - self.rstick.0).hypot(rpos.1 - self.rstick.1);
        if dr >= STICK_JITTER {
            delta.rstick_mm = dr * THUMBSTICK_RADIUS_MM;
            delta.active = true;
            self.rstick = rpos;
        } else if rpos == (0.0, 0.0) {
            self.rstick = (0.0, 0.0);
        }

        delta
    }
}

fn normalize_stick(x: i16, y: i16, deadzone: f64) -> (f64, f64) {
    let fx = f64::from(x);
    let fy = f64::from(y);
    let mag = fx.hypot(fy);
    if mag <= deadzone || mag <= 0.0 {
        return (0.0, 0.0);
    }
    let norm = ((mag - deadzone) / (STICK_MAX - deadzone)).clamp(0.0, 1.0);
    (fx / mag * norm, fy / mag * norm)
}

pub struct GamepadTracker {
    xinput: Option<XInputLib>,
    slots: [SlotState; MAX_SLOTS],
    polling: bool,
    last_input_ts: i64,
}

impl GamepadTracker {
    pub fn new() -> Self {
        let xinput = XInputLib::load();
        if xinput.is_none() {
            echo_core::log_info!("未加载到 XInput DLL，手柄统计将保持静默");
        }
        GamepadTracker {
            xinput,
            slots: std::array::from_fn(|_| SlotState::default()),
            polling: false,
            last_input_ts: 0,
        }
    }

    pub fn last_input_ts(&self) -> i64 {
        self.last_input_ts
    }

    /// 定时探测或收到设备变更消息时调用：发现已连接手柄就开启 50 Hz 轮询，全部断开就停止。
    pub fn probe(&mut self, hwnd: HWND, rec: &mut Recorder, tz: &dyn TimeZone, idle_secs: i64) {
        self.poll(hwnd, rec, tz, idle_secs);
    }

    /// 50 Hz 定时器回调：读取全部已连接手柄并记录增量。
    pub fn poll(&mut self, hwnd: HWND, rec: &mut Recorder, tz: &dyn TimeZone, idle_secs: i64) {
        let Some(xinput) = &self.xinput else {
            return;
        };
        let mut any_connected = false;
        let now = now_unix();
        let recording = rec.is_recording();

        for (i, slot) in self.slots.iter_mut().enumerate() {
            let Some(state) = xinput.state(i as u32) else {
                slot.clear();
                continue;
            };
            any_connected = true;
            if !recording {
                slot.clear();
                continue;
            }
            let delta = slot.process(state.dw_packet_number, state.gamepad);
            if !delta.active {
                continue;
            }
            self.last_input_ts = self.last_input_ts.max(now);
            rec.note_input(now, idle_secs);
            for button in delta.buttons() {
                rec.add_gamepad_button(button, now, tz);
            }
            if delta.lstick_mm > 0.0 || delta.rstick_mm > 0.0 {
                rec.add_gamepad_stick_mm(delta.lstick_mm, delta.rstick_mm, now);
            }
        }

        if any_connected && !self.polling {
            if !hwnd.is_null() {
                // SAFETY: hwnd 为 daemon 隐藏主窗口句柄。
                unsafe { SetTimer(hwnd, TIMER_GAMEPAD, GAMEPAD_POLL_MS, None) };
            }
            self.polling = true;
        } else if !any_connected && self.polling {
            self.stop(hwnd);
        }
    }

    /// 锁屏 / 睡眠 / 暂停时清空按键与摇杆基线，避免恢复后产生幽灵边沿。
    pub fn reset(&mut self) {
        for slot in &mut self.slots {
            slot.clear();
        }
    }

    /// 退出或全部手柄断开时关闭高频定时器。
    pub fn stop(&mut self, hwnd: HWND) {
        if self.polling {
            if !hwnd.is_null() {
                // SAFETY: hwnd 为 daemon 隐藏主窗口句柄。
                unsafe { KillTimer(hwnd, TIMER_GAMEPAD) };
            }
            self.polling = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slot_detects_rising_edges_trigger_hysteresis_and_deadzone() {
        let mut slot = SlotState::default();
        // 初始状态：A 已按住，不计为新按下
        let init = XInputGamepad {
            w_buttons: XINPUT_A,
            b_left_trigger: 120,
            ..Default::default()
        };
        assert!(!slot.process(1, init).active);

        // 相同 packet 直接跳过
        assert!(!slot.process(1, init).active);

        // 松开 A 和左扳机（跌破迟滞释放阈值），同时按下 B 和右扳机
        let next = XInputGamepad {
            w_buttons: XINPUT_B,
            b_left_trigger: 20,
            b_right_trigger: 140,
            s_thumb_lx: 3000, // 在死区内
            s_thumb_ly: -2000,
            ..Default::default()
        };
        let d = slot.process(2, next);
        assert!(d.active);
        let btns: Vec<_> = d.buttons().collect();
        assert_eq!(btns, vec![GamepadButton::East, GamepadButton::RightTrigger]);
        assert_eq!(d.lstick_mm, 0.0);

        // 扳机小幅回落仍在迟滞区间内（> 48），再拉起不重复计数
        let held = XInputGamepad {
            w_buttons: XINPUT_B,
            b_right_trigger: 60,
            ..Default::default()
        };
        assert!(!slot.process(3, held).active);
        let repull_blocked = XInputGamepad {
            w_buttons: XINPUT_B,
            b_right_trigger: 200,
            ..Default::default()
        };
        assert!(!slot.process(4, repull_blocked).active);

        // 推满左摇杆到右侧，行程应约等于 THUMBSTICK_RADIUS_MM
        let pushed = XInputGamepad {
            w_buttons: XINPUT_B,
            b_right_trigger: 200,
            s_thumb_lx: i16::MAX,
            ..Default::default()
        };
        let d = slot.process(5, pushed);
        assert!(d.active);
        assert!((d.lstick_mm - THUMBSTICK_RADIUS_MM).abs() < 0.05);
    }
}
