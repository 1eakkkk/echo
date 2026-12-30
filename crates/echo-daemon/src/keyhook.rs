//! 低级键盘钩子（`WH_KEYBOARD_LL`）：补抓被 `RegisterHotKey` 或系统全局热键拦截、
//! 无法到达后台 Raw Input（`WM_INPUT`）的按键与快捷键（如 QQ 截图 `Ctrl+Alt+A`、`Win+Shift+S` 等）。
//!
//! 回调里只做一次非阻塞 `PostMessageW` 并立刻 `CallNextHookEx`，绝不阻塞系统键盘管线，
//! 也不保存任何按键顺序或内容。

use std::ptr::null_mut;
use std::sync::atomic::{AtomicIsize, Ordering};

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

static TARGET: AtomicIsize = AtomicIsize::new(0);

pub struct KeyHook(HHOOK);

impl KeyHook {
    pub fn install(hwnd: HWND) -> Option<Self> {
        TARGET.store(hwnd as isize, Ordering::Release);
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LlKeyEvent {
    pub vkey: u16,
    pub scan: u16,
    pub ri_flags: u16,
    pub is_up: bool,
}

/// 解包 `WM_APP_LL_KEY` 的参数。
pub fn decode_ll_key(wp: WPARAM, lp: LPARAM) -> LlKeyEvent {
    let vkey = (wp & 0xFFFF) as u16;
    let scan = ((wp >> 16) & 0xFFFF) as u16;
    let flags = lp as u32;
    let ri_flags = if flags & LLKHF_EXTENDED != 0 {
        RI_KEY_E0
    } else {
        0
    };
    let is_up = flags & LLKHF_UP != 0;
    LlKeyEvent {
        vkey,
        scan,
        ri_flags,
        is_up,
    }
}

unsafe extern "system" fn hook_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code >= 0 && lp != 0 {
        // SAFETY: code >= 0 时系统保证 lp 指向有效的 KBDLLHOOKSTRUCT。
        let kb = unsafe { &*(lp as *const KBDLLHOOKSTRUCT) };
        let injected = kb.flags & (LLKHF_INJECTED | LLKHF_LOWER_IL_INJECTED) != 0;
        if !injected && kb.vkCode > 0 && kb.vkCode < 0xFF {
            let target = TARGET.load(Ordering::Acquire) as HWND;
            if !target.is_null() {
                let packed_wp =
                    ((kb.vkCode & 0xFFFF) as usize) | (((kb.scanCode & 0xFFFF) as usize) << 16);
                let packed_lp = kb.flags as isize;
                // SAFETY: 异步投递给 daemon 隐藏窗口，不在钩子回调里重入业务状态。
                unsafe { PostMessageW(target, WM_APP_LL_KEY, packed_wp, packed_lp) };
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
    fn pack_and_decode_roundtrip() {
        let wp = (0x41usize) | (0x1Eusize << 16);
        let lp = (LLKHF_EXTENDED | LLKHF_UP) as isize;
        assert_eq!(
            decode_ll_key(wp, lp),
            LlKeyEvent {
                vkey: 0x41,
                scan: 0x1E,
                ri_flags: RI_KEY_E0,
                is_up: true,
            }
        );
        assert_eq!(
            decode_ll_key(0xA2, 0),
            LlKeyEvent {
                vkey: 0xA2,
                scan: 0,
                ri_flags: 0,
                is_up: false,
            }
        );
    }
}
