//! 空闲检测：`GetLastInputInfo`；全屏 / 演示 / D3D 全屏，或有程序请求「保持显示器常亮」时不算离开。

use windows_sys::Win32::System::Power::{
    CallNtPowerInformation, ES_DISPLAY_REQUIRED, SystemExecutionState,
};
use windows_sys::Win32::System::SystemInformation::GetTickCount;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows_sys::Win32::UI::Shell::{
    QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState,
};

/// 最后一次输入的 unix 秒（整个会话范围，包括管理员窗口的输入）。
pub fn last_input_ts(now: i64) -> i64 {
    let mut lii = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    if unsafe { GetLastInputInfo(&mut lii) } == 0 {
        return now;
    }
    let idle_ms = unsafe { GetTickCount() }.wrapping_sub(lii.dwTime);
    now - (idle_ms / 1000) as i64
}

/// 现在没有输入也应视为「在场」吗（看视频、演示、玩全屏游戏）。
pub fn idle_exempt() -> bool {
    let mut st = 0;
    if unsafe { SHQueryUserNotificationState(&mut st) } == 0
        && matches!(
            st,
            QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE
        )
    {
        return true;
    }
    let mut es: u32 = 0;
    let status = unsafe {
        CallNtPowerInformation(
            SystemExecutionState,
            std::ptr::null(),
            0,
            (&mut es as *mut u32).cast(),
            size_of::<u32>() as u32,
        )
    };
    status == 0 && es & ES_DISPLAY_REQUIRED != 0
}
