//! 恢复密钥只在用户主动点击时复制。通知 Windows 跳过剪贴板历史和跨设备漫游。
use echo_sync::encryption::SyncKey;
use slint::ComponentHandle;
use windows_sys::Win32::Foundation::GlobalFree;
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows_sys::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use zeroize::Zeroizing;

use crate::window::{hwnd, wide};
use crate::{AppWindow, SyncData};

pub(super) fn setup(ui: &AppWindow) {
    let d = ui.global::<SyncData>();
    let weak = ui.as_weak();
    d.on_generate_key(move || {
        let Some(ui) = weak.upgrade() else { return };
        let d = ui.global::<SyncData>();
        if !d.get_encrypt_draft() || d.get_sync_busy() || !d.get_recovery_key().is_empty() {
            return;
        }
        match SyncKey::generate() {
            Ok(k) => {
                d.set_recovery_key(k.recovery_code().as_str().into());
                d.set_key_generated(true);
                d.set_key_backed_up(false);
                d.set_key_feedback("请把密钥保存在密码管理器中。丢失后无法找回。".into());
            }
            Err(e) => d.set_key_feedback(e.to_string().into()),
        }
    });
    let weak = ui.as_weak();
    d.on_copy_key(move || {
        let Some(ui) = weak.upgrade() else { return };
        let d = ui.global::<SyncData>();
        if !d.get_encrypt_draft() || d.get_sync_busy() {
            return;
        }
        let message = match SyncKey::parse(&d.get_recovery_key()) {
            Ok(key) if copy(&key) => "已复制。请妥善保管，用完后复制其他内容覆盖剪贴板。",
            Ok(_) => "剪贴板暂不可用，请稍后重试。",
            Err(_) => "请先生成或粘贴完整的恢复密钥。",
        };
        d.set_key_feedback(message.into());
    });
}

fn put(format: u32, data: &[u16]) -> bool {
    // SAFETY: 系统在 SetClipboardData 成功后接管可移动内存。失败时由本函数释放。
    unsafe {
        let mem = GlobalAlloc(GMEM_MOVEABLE, size_of_val(data));
        if mem.is_null() {
            return false;
        }
        let p = GlobalLock(mem).cast::<u16>();
        if !p.is_null() {
            p.copy_from_nonoverlapping(data.as_ptr(), data.len());
            GlobalUnlock(mem);
            if !SetClipboardData(format, mem).is_null() {
                return true;
            }
        }
        GlobalFree(mem);
        false
    }
}

fn copy(key: &SyncKey) -> bool {
    const CF_UNICODETEXT: u32 = 13;
    let Some(owner) = hwnd() else { return false };
    let marker = wide("ExcludeClipboardContentFromMonitorProcessing");
    let text = Zeroizing::new(wide(&key.recovery_code()));
    // SAFETY: HWND 属于本进程的主窗口，成功打开后在同一线程恰好关闭一次。
    unsafe {
        let private = RegisterClipboardFormatW(marker.as_ptr());
        if private == 0 || OpenClipboard(owner) == 0 {
            return false;
        }
        let ok = EmptyClipboard() != 0 && put(private, &[1, 0]) && put(CF_UNICODETEXT, &text);
        CloseClipboard();
        ok
    }
}
