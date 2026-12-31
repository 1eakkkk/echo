//! 主题：把设置里的强调色 / 浅深色，以及系统的「应用深色模式」「动画效果」同步到 Slint 的 `Theme` 全局。
//!
//! 预设颜色由 Theme 管理，自定义颜色在这里计算文字所需的对比度。

use echo_core::config::{AccentPreset, Appearance, ThemeMode, parse_hex_color};
use slint::{Color, ComponentHandle};
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
};

use crate::window::{self, wide};
use crate::{AppWindow, Theme};

/// 系统「应用」是否使用深色模式（注册表 `AppsUseLightTheme == 0`）。读不到时按浅色。
pub fn system_prefers_dark() -> bool {
    let key = wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let name = wide("AppsUseLightTheme");
    let mut value: u32 = 1;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: 输出缓冲区为 4 字节 DWORD，大小已告知
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&raw mut value).cast(),
            &mut size,
        )
    };
    status == 0 && value == 0
}

/// 系统关闭了「动画效果」（设置 → 辅助功能 → 视觉效果）时返回 true。
pub fn system_reduce_motion() -> bool {
    let mut enabled: i32 = 1;
    // SAFETY: SPI_GETCLIENTAREAANIMATION 写入一个 BOOL
    let ok = unsafe {
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut enabled).cast(), 0)
    };
    ok != 0 && enabled == 0
}

pub fn resolve_dark(mode: ThemeMode) -> bool {
    match mode {
        ThemeMode::Light => false,
        ThemeMode::Dark => true,
        ThemeMode::System => system_prefers_dark(),
    }
}

fn luminance((r, g, b): (u8, u8, u8)) -> f64 {
    let channel = |c: u8| {
        let v = f64::from(c) / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b)
}

// 对自定义色选黑白两者中对比度更高的一种，填充颜色按用户选择保留。
fn needs_dark_text(rgb: (u8, u8, u8)) -> bool {
    let l = luminance(rgb) + 0.05;
    l / 0.05 > 1.05 / l
}

// 自定义色接近背景时，为图表和文字分别派生足够醒目的同色系变体。
// 只调整显示值，保留配置中的原始 RGB。
fn accent_variant(rgb: (u8, u8, u8), dark: bool, text: bool) -> (u8, u8, u8) {
    let mut result = rgb;
    let target = if dark { 255 } else { 0 };
    let mix = |v: u8| ((u16::from(v) * 3 + target) / 4) as u8;
    loop {
        let light = luminance(result);
        let visible = match (dark, text) {
            (false, true) => light <= 0.12,
            (true, true) => light >= 0.45,
            (false, false) => light <= 0.40,
            (true, false) => light >= 0.18,
        };
        if visible {
            return result;
        }
        result = (mix(result.0), mix(result.1), mix(result.2));
    }
}

/// Windows 拾色器与文件选择器一样由系统提供，调用期间保留自定义色缓冲区。
pub fn pick_color_dialog(initial: (u8, u8, u8)) -> Option<(u8, u8, u8)> {
    use windows_sys::Win32::UI::Controls::Dialogs::{
        CC_FULLOPEN, CC_RGBINIT, CHOOSECOLORW, ChooseColorW,
    };
    let mut custom = [0x00FF_FFFF; 16];
    let mut dialog = CHOOSECOLORW {
        lStructSize: size_of::<CHOOSECOLORW>() as u32,
        rgbResult: u32::from_le_bytes([initial.0, initial.1, initial.2, 0]),
        lpCustColors: custom.as_mut_ptr(),
        Flags: CC_RGBINIT | CC_FULLOPEN,
        ..Default::default()
    };
    // SAFETY: dialog 与 16 个 COLORREF 在系统对话框退出前均有效。
    if unsafe { ChooseColorW(&mut dialog) } == 0 {
        return None;
    }
    let [r, g, b, _] = dialog.rgbResult.to_le_bytes();
    Some((r, g, b))
}

/// 将外观配置中的强调色（预设或自定义）、字体家族与文字大小同步到任意窗口的 `Theme` 全局。
pub fn apply_appearance(theme: &Theme<'_>, appearance: &Appearance) {
    theme.on_contrast_ink(|bg| {
        let v = if needs_dark_text((bg.red(), bg.green(), bg.blue())) {
            0
        } else {
            255
        };
        Color::from_rgb_u8(v, v, v)
    });
    theme.set_accent_preset(appearance.accent.index() as i32);
    let custom = appearance
        .custom_accent
        .as_deref()
        .and_then(parse_hex_color);
    theme.set_use_custom_accent(custom.is_some());
    if let Some(rgb) = custom {
        let color = |(r, g, b)| Color::from_rgb_u8(r, g, b);
        theme.set_custom_accent_color(color(rgb));
        let light = accent_variant(rgb, false, false);
        let dark = accent_variant(rgb, true, false);
        theme.set_custom_fill_light(color(light));
        theme.set_custom_fill_dark(color(dark));
        theme.set_custom_accent_dark_text(needs_dark_text(light));
        theme.set_custom_ink_light(color(accent_variant(rgb, false, true)));
        theme.set_custom_ink_dark(color(accent_variant(rgb, true, true)));
    }

    let family = crate::fonts::resolve_family(appearance.font_family.as_deref());
    if theme.get_font_family().as_str() != family {
        theme.set_font_family(family.into());
    }
    let scale = appearance.font_size.scale();
    if (theme.get_font_scale() - scale).abs() > 1e-4 {
        theme.set_font_scale(scale);
    }
}

/// 应用外观设置（启动时、设置页修改时调用；仅对发生变化的属性写入，避免不必要的整树重排）。
pub fn apply(ui: &AppWindow, appearance: &Appearance) {
    let theme = ui.global::<Theme>();
    apply_appearance(&theme, appearance);

    let dark = resolve_dark(appearance.theme);
    if theme.get_dark() != dark {
        theme.set_dark(dark);
        window::set_dark_frame(dark);
    }
    let reduce = system_reduce_motion();
    if theme.get_system_reduce_motion() != reduce {
        theme.set_system_reduce_motion(reduce);
    }
}

/// 设置页里的序号 ↔ 配置值。顺序与 `SettingsData` 的分段控件一致：浅色 / 深色 / 跟随系统。
pub fn theme_mode_index(mode: ThemeMode) -> i32 {
    match mode {
        ThemeMode::Light => 0,
        ThemeMode::Dark => 1,
        ThemeMode::System => 2,
    }
}

pub fn theme_mode_from_index(i: i32) -> ThemeMode {
    match i {
        0 => ThemeMode::Light,
        1 => ThemeMode::Dark,
        _ => ThemeMode::System,
    }
}

pub fn accent_from_index(i: i32) -> AccentPreset {
    usize::try_from(i)
        .ok()
        .and_then(|i| AccentPreset::ALL.get(i).copied())
        .unwrap_or_default()
}

/// 应用在数据可视化色板里的颜色序号，与 Slint 里 `Theme.data-color(app-id)` 的算法一致。
/// 同一个应用在所有图表里颜色相同。
#[allow(dead_code, reason = "图表页面接入后使用")]
pub fn data_color_index(app_id: i64) -> usize {
    app_id.rem_euclid(8) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_roundtrip() {
        for m in ThemeMode::ALL {
            assert_eq!(theme_mode_from_index(theme_mode_index(m)), m);
        }
        for a in AccentPreset::ALL {
            assert_eq!(accent_from_index(a.index() as i32), a);
        }
        assert_eq!(accent_from_index(-1), AccentPreset::default());
        assert_eq!(accent_from_index(99), AccentPreset::default());
    }

    #[test]
    fn custom_colors_keep_text_legible() {
        for r in (0..=255).step_by(17) {
            for g in (0..=255).step_by(17) {
                for b in (0..=255).step_by(17) {
                    let rgb = (r, g, b);
                    for dark in [false, true] {
                        let fill = accent_variant(rgb, dark, false);
                        let l = luminance(fill) + 0.05;
                        let contrast = if needs_dark_text(fill) {
                            l / 0.05
                        } else {
                            1.05 / l
                        };
                        assert!(contrast >= 4.5);
                        if dark {
                            assert!(needs_dark_text(fill));
                        }
                    }
                    assert!(luminance(accent_variant(rgb, false, true)) <= 0.12);
                    assert!(luminance(accent_variant(rgb, true, true)) >= 0.45);
                }
            }
        }
    }

    #[test]
    fn data_colors_are_stable() {
        assert_eq!(data_color_index(0), 0);
        assert_eq!(data_color_index(9), 1);
        assert_eq!(data_color_index(-1), 7);
    }

    #[test]
    fn system_queries_do_not_panic() {
        let _ = system_prefers_dark();
        let _ = system_reduce_motion();
    }
}
