//! 低级键盘钩子（`WH_KEYBOARD_LL`）：补抓被 `RegisterHotKey` 或系统全局热键拦截、
//! 无法到达后台 Raw Input（`WM_INPUT`）的按键与快捷键（如 QQ 截图 `Ctrl+Alt+A`、`Win+Shift+S` 等）。
//!
//! 回调里只做一次非阻塞 `PostMessageW` 并立刻 `CallNextHookEx`，绝不阻塞系统键盘管线，
//! 也不保存任何按键顺序或内容。

use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, HHOOK, KBDLLHOOKSTRUCT, PostMessageW, SetWindowsHookExW, UnhookWindowsHookEx,
    WH_KEYBOARD_LL, WM_APP,
};

pub const WM_APP_LL_KEY: u32 = WM_APP + 3;

const LLKHF_EXTENDED: u32 = 0x0001;
const LLKHF_LOWER_IL_INJECTED: u32 = 0x0002;
const LLKHF_INJECTED: u32 = 0x0010;
const LLKHF_UP: u32 = 0x0080;
const RI_KEY_E0: u16 = 0x0002;
const RI_KEY_E1: u16 = 0x0004;
/// Windows 低级钩子在 Pause 键序列（`E1 1D`）上报的扫描码高位标记（如 `0x021D`）。
const SCAN_E1_PREFIX: u16 = 0x0200;

static TARGET: AtomicIsize = AtomicIsize::new(0);
static DROPPED: AtomicBool = AtomicBool::new(false);
static CALLBACK_COUNT: AtomicU64 = AtomicU64::new(0);

pub struct KeyHook(HHOOK);

impl KeyHook {
    pub fn install(hwnd: HWND) -> Option<Self> {
        TARGET.store(hwnd as isize, Ordering::Release);
        DROPPED.store(false, Ordering::Release);
        // SAFETY: 进程模块句柄有效，回调符合 HOOKPROC 签名；线程持有标准 Win32 消息循环。
        let h = unsafe {
            let hinst = GetModuleHandleW(std::ptr::null());
            SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), hinst, 0)
        };
        if h.is_null() {
            TARGET.store(0, Ordering::Release);
            None
        } else {
            Some(KeyHook(h))
        }
    }
}

impl Drop for KeyHook {
    fn drop(&mut self) {
        TARGET.store(0, Ordering::Release);
        // SAFETY: self.0 由 SetWindowsHookExW 返回，只卸载一次。
        unsafe { UnhookWindowsHookEx(self.0) };
    }
}

/// 钩子是否发生过消息队列投递失败（需要调用 `InputTracker::reconcile_keys` 恢复按键态）。
pub fn take_dropped() -> bool {
    DROPPED.swap(false, Ordering::AcqRel)
}

/// 钩子回调累计被触发的次数（用于检测钩子是否被 Windows 超时静默移除）。
pub fn callback_count() -> u64 {
    CALLBACK_COUNT.load(Ordering::Relaxed)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LlKeyEvent {
    pub vkey: u16,
    pub scan: u16,
    pub ri_flags: u16,
    pub is_up: bool,
    /// `KBDLLHOOKSTRUCT.time`（与 Win32 `GetMessageTime()` 同源的 32 位毫秒时钟）。
    pub time_ms: u32,
}

/// 把物理低级按键事件打包为 `(WPARAM, LPARAM)`（32/64 位 Windows 均无损）：
/// - `WPARAM`: `vkey` (0..8) | `scan` (8..24，含高位 `0x0200` E1 前缀) | `flags` (24..32)
/// - `LPARAM`: `event_time`（完整 32 位物理事件时间戳）
pub fn pack_ll_key(vkey: u32, scan: u32, flags: u32, event_time: u32) -> (WPARAM, LPARAM) {
    let wp = ((vkey & 0xFF) as usize)
        | (((scan & 0xFFFF) as usize) << 8)
        | (((flags & 0xFF) as usize) << 24);
    let lp = event_time as i32 as isize;
    (wp, lp)
}

/// 解包 `WM_APP_LL_KEY` 的参数，并还原扩展键 / Pause E1 标志。
pub fn decode_ll_key(wp: WPARAM, lp: LPARAM) -> LlKeyEvent {
    let vkey = (wp & 0xFF) as u16;
    let raw_scan = ((wp >> 8) & 0xFFFF) as u16;
    let flags = ((wp >> 24) & 0xFF) as u32;
    let mut ri_flags = 0u16;
    if flags & LLKHF_EXTENDED != 0 {
        ri_flags |= RI_KEY_E0;
    }
    if raw_scan & SCAN_E1_PREFIX != 0 {
        ri_flags |= RI_KEY_E1;
    }
    LlKeyEvent {
        vkey,
        scan: raw_scan & 0xFF,
        ri_flags,
        is_up: flags & LLKHF_UP != 0,
        time_ms: lp as i32 as u32,
    }
}

unsafe extern "system" fn hook_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    CALLBACK_COUNT.fetch_add(1, Ordering::Relaxed);
    if code >= 0 && lp != 0 {
        // SAFETY: code >= 0 时系统保证 lp 指向有效的 KBDLLHOOKSTRUCT。
        let kb = unsafe { &*(lp as *const KBDLLHOOKSTRUCT) };
        let injected = kb.flags & (LLKHF_INJECTED | LLKHF_LOWER_IL_INJECTED) != 0;
        if !injected && kb.vkCode > 0 && kb.vkCode < 0xFF {
            let target = TARGET.load(Ordering::Acquire) as HWND;
            if !target.is_null() {
                let (packed_wp, packed_lp) = pack_ll_key(kb.vkCode, kb.scanCode, kb.flags, kb.time);
                // SAFETY: 异步投递给 daemon 隐藏窗口，不在钩子回调里重入业务状态。
                if unsafe { PostMessageW(target, WM_APP_LL_KEY, packed_wp, packed_lp) } == 0 {
                    DROPPED.store(true, Ordering::Release);
                }
            }
        }
    }
    // SAFETY: 无条件透传，绝不拦截任何按键。
    unsafe { CallNextHookEx(null_mut(), code, wp, lp) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_and_decode_roundtrip_and_pause_e1() {
        let (wp, lp) = pack_ll_key(0x41, 0x1E, LLKHF_EXTENDED | LLKHF_UP, 0x8123_4567);
        assert_eq!(
            decode_ll_key(wp, lp),
            LlKeyEvent {
                vkey: 0x41,
                scan: 0x1E,
                ri_flags: RI_KEY_E0,
                is_up: true,
                time_ms: 0x8123_4567,
            }
        );

        let (wp, lp) = pack_ll_key(0xA2, 0x1D, 0, 42);
        assert_eq!(
            decode_ll_key(wp, lp),
            LlKeyEvent {
                vkey: 0xA2,
                scan: 0x1D,
                ri_flags: 0,
                is_up: false,
                time_ms: 42,
            }
        );

        // Pause 序列产生的虚假 E1 Ctrl（扫描码 0x021D）必须被标上 RI_KEY_E1 并由 normalize_vk 丢弃
        let (wp, lp) = pack_ll_key(0xA2, 0x021D, 0, 999);
        let ev = decode_ll_key(wp, lp);
        assert_eq!(ev.ri_flags, RI_KEY_E1);
        assert_eq!(ev.scan, 0x1D);
        assert_eq!(
            crate::keys::normalize_vk(ev.vkey, ev.scan, ev.ri_flags),
            None
        );
    }
}
