//! 多种 ANSI 键盘配列的静态布局表：每个键的位置、尺寸（单位 u = 一个标准键宽）、标签和对应的虚拟键码。
//!
//! daemon 记录的是规范化后的左右修饰键（`VK_LSHIFT` / `VK_RSHIFT`、`VK_LCONTROL` / `VK_RCONTROL`、
//! `VK_LMENU` / `VK_RMENU`，见 echo-daemon `keys::normalize_vk`）；旧数据或其他来源可能是通用的
//! `VK_SHIFT` / `VK_CONTROL` / `VK_MENU`，这些归到左侧键上，保证两种都能落到键盘上。
//!
//! 小键盘的 Enter 在 Raw Input 里和主键盘 Enter 是同一个 VK（只差 E0 标志，daemon 不区分），
//! 所以小键盘 Enter 不挂键码，热力全部算在主键盘 Enter 上。

use echo_core::config::KeyboardLayout;
use std::sync::LazyLock;

/// 键所在的分区（仅全尺寸在窄窗口时隐藏小键盘）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zone {
    Main,
    Numpad,
}

#[derive(Debug, Clone, Copy)]
pub struct KeyDef {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// 键帽上的字
    pub label: &'static str,
    /// tooltip 里的名字
    pub name: &'static str,
    /// 计入这个键的虚拟键码（空 = 不统计）
    pub vks: &'static [u16],
    pub zone: Zone,
}

/// 一种键盘配列的几何尺寸与键位表。
#[derive(Debug)]
pub struct LayoutSpec {
    /// 完整配列的总宽（u）
    pub width: f32,
    /// 窄窗口隐藏小键盘后的宽度（u）；仅全尺寸为 `Some`，其余配列不自动折叠
    pub width_without_numpad: Option<f32>,
    /// 总高（u）
    pub height: f32,
    pub keys: Vec<KeyDef>,
}

const fn k(
    x: f32,
    y: f32,
    w: f32,
    label: &'static str,
    name: &'static str,
    vks: &'static [u16],
) -> KeyDef {
    KeyDef {
        x,
        y,
        w,
        h: 1.0,
        label,
        name,
        vks,
        zone: Zone::Main,
    }
}

const fn n(
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    label: &'static str,
    name: &'static str,
    vks: &'static [u16],
) -> KeyDef {
    KeyDef {
        x,
        y,
        w,
        h,
        label,
        name,
        vks,
        zone: Zone::Numpad,
    }
}

const R1: f32 = 1.25;
const R2: f32 = 2.25;
const R3: f32 = 3.25;
const R4: f32 = 4.25;
const R5: f32 = 5.25;
const NAV: f32 = 15.25;

// 各配列共用字符区。坐标从数字行开始，局部变化在 build 中处理。

const MAIN: &[KeyDef] = &[
    k(0.0, 0.0, 1.0, "`", "`", &[0xC0]),
    k(1.0, 0.0, 1.0, "1", "1", &[0x31]),
    k(2.0, 0.0, 1.0, "2", "2", &[0x32]),
    k(3.0, 0.0, 1.0, "3", "3", &[0x33]),
    k(4.0, 0.0, 1.0, "4", "4", &[0x34]),
    k(5.0, 0.0, 1.0, "5", "5", &[0x35]),
    k(6.0, 0.0, 1.0, "6", "6", &[0x36]),
    k(7.0, 0.0, 1.0, "7", "7", &[0x37]),
    k(8.0, 0.0, 1.0, "8", "8", &[0x38]),
    k(9.0, 0.0, 1.0, "9", "9", &[0x39]),
    k(10.0, 0.0, 1.0, "0", "0", &[0x30]),
    k(11.0, 0.0, 1.0, "-", "-", &[0xBD]),
    k(12.0, 0.0, 1.0, "=", "=", &[0xBB]),
    k(13.0, 0.0, 2.0, "Backspace", "Backspace", &[0x08]),
    k(0.0, 1.0, 1.5, "Tab", "Tab", &[0x09]),
    k(1.5, 1.0, 1.0, "Q", "Q", &[0x51]),
    k(2.5, 1.0, 1.0, "W", "W", &[0x57]),
    k(3.5, 1.0, 1.0, "E", "E", &[0x45]),
    k(4.5, 1.0, 1.0, "R", "R", &[0x52]),
    k(5.5, 1.0, 1.0, "T", "T", &[0x54]),
    k(6.5, 1.0, 1.0, "Y", "Y", &[0x59]),
    k(7.5, 1.0, 1.0, "U", "U", &[0x55]),
    k(8.5, 1.0, 1.0, "I", "I", &[0x49]),
    k(9.5, 1.0, 1.0, "O", "O", &[0x4F]),
    k(10.5, 1.0, 1.0, "P", "P", &[0x50]),
    k(11.5, 1.0, 1.0, "[", "[", &[0xDB]),
    k(12.5, 1.0, 1.0, "]", "]", &[0xDD]),
    k(13.5, 1.0, 1.5, "\\", "\\", &[0xDC]),
    k(0.0, 2.0, 1.75, "Caps", "Caps Lock", &[0x14]),
    k(1.75, 2.0, 1.0, "A", "A", &[0x41]),
    k(2.75, 2.0, 1.0, "S", "S", &[0x53]),
    k(3.75, 2.0, 1.0, "D", "D", &[0x44]),
    k(4.75, 2.0, 1.0, "F", "F", &[0x46]),
    k(5.75, 2.0, 1.0, "G", "G", &[0x47]),
    k(6.75, 2.0, 1.0, "H", "H", &[0x48]),
    k(7.75, 2.0, 1.0, "J", "J", &[0x4A]),
    k(8.75, 2.0, 1.0, "K", "K", &[0x4B]),
    k(9.75, 2.0, 1.0, "L", "L", &[0x4C]),
    k(10.75, 2.0, 1.0, ";", ";", &[0xBA]),
    k(11.75, 2.0, 1.0, "'", "'", &[0xDE]),
    k(12.75, 2.0, 2.25, "Enter", "Enter", &[0x0D]),
    k(0.0, 3.0, 2.25, "Shift", "左 Shift", &[0xA0, 0x10]),
    k(2.25, 3.0, 1.0, "Z", "Z", &[0x5A]),
    k(3.25, 3.0, 1.0, "X", "X", &[0x58]),
    k(4.25, 3.0, 1.0, "C", "C", &[0x43]),
    k(5.25, 3.0, 1.0, "V", "V", &[0x56]),
    k(6.25, 3.0, 1.0, "B", "B", &[0x42]),
    k(7.25, 3.0, 1.0, "N", "N", &[0x4E]),
    k(8.25, 3.0, 1.0, "M", "M", &[0x4D]),
    k(9.25, 3.0, 1.0, ",", ",", &[0xBC]),
    k(10.25, 3.0, 1.0, ".", ".", &[0xBE]),
    k(11.25, 3.0, 1.0, "/", "/", &[0xBF]),
    k(0.0, 4.0, 1.25, "Ctrl", "左 Ctrl", &[0xA2, 0x11]),
    k(1.25, 4.0, 1.25, "Win", "左 Win", &[0x5B]),
    k(2.5, 4.0, 1.25, "Alt", "左 Alt", &[0xA4, 0x12]),
    k(3.75, 4.0, 6.25, "", "空格", &[0x20]),
];

const FUNCTION_KEYS: &[KeyDef] = &[
    k(0.0, 0.0, 1.0, "F1", "F1", &[0x70]),
    k(1.0, 0.0, 1.0, "F2", "F2", &[0x71]),
    k(2.0, 0.0, 1.0, "F3", "F3", &[0x72]),
    k(3.0, 0.0, 1.0, "F4", "F4", &[0x73]),
    k(4.0, 0.0, 1.0, "F5", "F5", &[0x74]),
    k(5.0, 0.0, 1.0, "F6", "F6", &[0x75]),
    k(6.0, 0.0, 1.0, "F7", "F7", &[0x76]),
    k(7.0, 0.0, 1.0, "F8", "F8", &[0x77]),
    k(8.0, 0.0, 1.0, "F9", "F9", &[0x78]),
    k(9.0, 0.0, 1.0, "F10", "F10", &[0x79]),
    k(10.0, 0.0, 1.0, "F11", "F11", &[0x7A]),
    k(11.0, 0.0, 1.0, "F12", "F12", &[0x7B]),
];

const NAVIGATION: &[KeyDef] = &[
    k(NAV, 0.0, 1.0, "PrtSc", "Print Screen", &[0x2C]),
    k(NAV + 1.0, 0.0, 1.0, "ScrLk", "Scroll Lock", &[0x91]),
    k(NAV + 2.0, 0.0, 1.0, "Pause", "Pause", &[0x13]),
    k(NAV, R1, 1.0, "Ins", "Insert", &[0x2D]),
    k(NAV + 1.0, R1, 1.0, "Home", "Home", &[0x24]),
    k(NAV + 2.0, R1, 1.0, "PgUp", "Page Up", &[0x21]),
    k(NAV, R2, 1.0, "Del", "Delete", &[0x2E]),
    k(NAV + 1.0, R2, 1.0, "End", "End", &[0x23]),
    k(NAV + 2.0, R2, 1.0, "PgDn", "Page Down", &[0x22]),
];

const NUMPAD: &[KeyDef] = &[
    n(0.0, R1, 1.0, 1.0, "Num", "Num Lock", &[0x90]),
    n(1.0, R1, 1.0, 1.0, "/", "小键盘 /", &[0x6F]),
    n(2.0, R1, 1.0, 1.0, "*", "小键盘 *", &[0x6A]),
    n(3.0, R1, 1.0, 1.0, "-", "小键盘 -", &[0x6D]),
    n(0.0, R2, 1.0, 1.0, "7", "小键盘 7", &[0x67]),
    n(1.0, R2, 1.0, 1.0, "8", "小键盘 8", &[0x68]),
    n(2.0, R2, 1.0, 1.0, "9", "小键盘 9", &[0x69]),
    n(3.0, R2, 1.0, 2.0, "+", "小键盘 +", &[0x6B]),
    n(0.0, R3, 1.0, 1.0, "4", "小键盘 4", &[0x64]),
    n(1.0, R3, 1.0, 1.0, "5", "小键盘 5", &[0x65]),
    n(2.0, R3, 1.0, 1.0, "6", "小键盘 6", &[0x66]),
    n(0.0, R4, 1.0, 1.0, "1", "小键盘 1", &[0x61]),
    n(1.0, R4, 1.0, 1.0, "2", "小键盘 2", &[0x62]),
    n(2.0, R4, 1.0, 1.0, "3", "小键盘 3", &[0x63]),
    n(3.0, R4, 1.0, 2.0, "Enter", "小键盘 Enter", &[]),
    n(0.0, R5, 2.0, 1.0, "0", "小键盘 0", &[0x60]),
    n(2.0, R5, 1.0, 1.0, ".", "小键盘 .", &[0x6E]),
];

pub fn spec(layout: KeyboardLayout) -> &'static LayoutSpec {
    static LAYOUTS: LazyLock<[LayoutSpec; KeyboardLayout::ALL.len()]> =
        LazyLock::new(|| KeyboardLayout::ALL.map(build));
    &LAYOUTS[layout.index()]
}

fn build(layout: KeyboardLayout) -> LayoutSpec {
    use KeyboardLayout::*;
    let mut keys = Vec::with_capacity(104);
    let function_row = match layout {
        Full104 | Tkl87 => Some((2.0, 0.5)),
        Compact98 => Some((1.5, 0.25)),
        Compact75_82 | Compact75_81 => Some((1.25, 0.25)),
        Compact75_84 => Some((1.0, 0.0)),
        Compact65 | Compact60 => None,
    };
    if let Some((start, gap)) = function_row {
        keys.push(k(0.0, 0.0, 1.0, "Esc", "Esc", &[0x1B]));
        for (i, mut key) in FUNCTION_KEYS.iter().copied().enumerate() {
            key.x += start + (i / 4) as f32 * gap;
            keys.push(key);
        }
    }
    let y = match layout {
        Compact65 | Compact60 => 0.0,
        Compact75_84 => 1.0,
        _ => R1,
    };
    for mut key in MAIN.iter().copied() {
        if function_row.is_none() && key.vks == [0xC0] {
            key = k(0.0, 0.0, 1.0, "Esc", "Esc / `", &[0x1B, 0xC0]);
        }
        key.y += y;
        keys.push(key);
    }

    // 右 Shift、空格右侧修饰键和方向键一起决定紧凑配列的底部形状。
    let bottom = y + 4.0;
    let wide = matches!(layout, Full104 | Tkl87 | Compact60);
    keys.push(k(
        12.25,
        bottom - 1.0,
        if wide { 2.75 } else { 1.75 },
        "Shift",
        "右 Shift",
        &[0xA1],
    ));
    if wide {
        keys.extend([
            k(10.0, bottom, 1.25, "Alt", "右 Alt", &[0xA5]),
            k(11.25, bottom, 1.25, "Win", "右 Win", &[0x5C]),
            k(12.5, bottom, 1.25, "Menu", "Menu", &[0x5D]),
            k(13.75, bottom, 1.25, "Ctrl", "右 Ctrl", &[0xA3]),
        ]);
    } else if layout == Compact75_81 {
        keys.extend([
            k(10.0, bottom, 1.25, "Alt", "右 Alt", &[0xA5]),
            k(11.25, bottom, 1.25, "Ctrl", "右 Ctrl", &[0xA3]),
        ]);
    } else {
        keys.extend([
            k(10.0, bottom, 1.0, "Alt", "右 Alt", &[0xA5]),
            k(11.0, bottom, 1.0, "Win", "右 Win", &[0x5C]),
            k(12.0, bottom, 1.0, "Ctrl", "右 Ctrl", &[0xA3]),
        ]);
    }
    if layout != Compact60 {
        let x = match layout {
            Full104 | Tkl87 => NAV,
            Compact75_82 => 13.25,
            _ => 13.0,
        };
        keys.extend([
            k(x + 1.0, bottom - 1.0, 1.0, "↑", "↑", &[0x26]),
            k(x, bottom, 1.0, "←", "←", &[0x25]),
            k(x + 1.0, bottom, 1.0, "↓", "↓", &[0x28]),
            k(x + 2.0, bottom, 1.0, "→", "→", &[0x27]),
        ]);
    }
    if matches!(layout, Full104 | Compact98) {
        for mut key in NUMPAD.iter().copied() {
            if layout == Compact98 && key.vks == [0x60] {
                key.x = 1.0;
                key.w = 1.0;
            }
            key.x += if layout == Full104 { 18.5 } else { NAV };
            keys.push(key);
        }
    }
    match layout {
        Full104 | Tkl87 => keys.extend_from_slice(NAVIGATION),
        Compact98 => keys.extend([
            k(NAV, 0.0, 1.0, "Del", "Delete", &[0x2E]),
            k(NAV + 1.0, 0.0, 1.0, "Home", "Home", &[0x24]),
            k(NAV + 2.0, 0.0, 1.0, "PgUp", "Page Up", &[0x21]),
            k(NAV + 3.0, 0.0, 1.0, "PgDn", "Page Down", &[0x22]),
        ]),
        Compact75_84 => keys.extend([
            k(13.0, 0.0, 1.0, "PrtSc", "Print Screen", &[0x2C]),
            k(14.0, 0.0, 1.0, "Ins", "Insert", &[0x2D]),
            k(15.0, 0.0, 1.0, "Del", "Delete", &[0x2E]),
            k(15.0, 1.0, 1.0, "Home", "Home", &[0x24]),
            k(15.0, 2.0, 1.0, "PgUp", "Page Up", &[0x21]),
            k(15.0, 3.0, 1.0, "PgDn", "Page Down", &[0x22]),
            k(15.0, 4.0, 1.0, "End", "End", &[0x23]),
        ]),
        Compact75_82 => keys.extend([
            k(14.0, 0.0, 1.0, "Del", "Delete", &[0x2E]),
            k(15.25, 0.0, 1.0, "Home", "Home", &[0x24]),
            k(15.25, R1, 1.0, "PgUp", "Page Up", &[0x21]),
            k(15.25, R2, 1.0, "PgDn", "Page Down", &[0x22]),
            k(15.25, R3, 1.0, "End", "End", &[0x23]),
        ]),
        Compact75_81 => keys.extend([
            k(14.0, 0.0, 1.0, "Del", "Delete", &[0x2E]),
            k(15.0, 0.0, 1.0, "Home", "Home", &[0x24]),
            k(15.0, R1, 1.0, "End", "End", &[0x23]),
            k(15.0, R2, 1.0, "PgUp", "Page Up", &[0x21]),
            k(15.0, R3, 1.0, "PgDn", "Page Down", &[0x22]),
        ]),
        Compact65 => keys.extend([
            k(15.0, 0.0, 1.0, "Del", "Delete", &[0x2E]),
            k(15.0, 1.0, 1.0, "Home", "Home", &[0x24]),
            k(15.0, 2.0, 1.0, "PgUp", "Page Up", &[0x21]),
            k(15.0, 3.0, 1.0, "PgDn", "Page Down", &[0x22]),
        ]),
        Compact60 => {}
    }
    keys.sort_by(|a, b| a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x)));
    let width = keys.iter().map(|k| k.x + k.w).fold(0.0, f32::max);
    LayoutSpec {
        width,
        width_without_numpad: (layout == Full104).then_some(NAV + 3.0),
        height: bottom + 1.0,
        keys,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn main_rows_are_fifteen_units_wide_in_full_and_tkl() {
        for layout in [KeyboardLayout::Full104, KeyboardLayout::Tkl87] {
            let s = spec(layout);
            for y in [R1, R2, R3, R4, R5] {
                let w: f32 = s
                    .keys
                    .iter()
                    .filter(|k| k.y == y && k.x < 15.0)
                    .map(|k| k.w)
                    .sum();
                assert!((w - 15.0).abs() < 1e-4, "{layout:?} row {y}: {w}");
            }
        }
        // 60% 每行恰好 15u
        let s60 = spec(KeyboardLayout::Compact60);
        for y in [0., 1., 2., 3., 4.] {
            let w: f32 = s60.keys.iter().filter(|k| k.y == y).map(|k| k.w).sum();
            assert!((w - 15.0).abs() < 1e-4, "60% row {y}: {w}");
        }
        // 75% (84 / 82 / 81 键) 键数与宽度校验
        let s84 = spec(KeyboardLayout::Compact75_84);
        assert_eq!(s84.keys.len(), 84);
        for y in [0., 1., 2., 3., 4., 5.] {
            let w: f32 = s84.keys.iter().filter(|k| k.y == y).map(|k| k.w).sum();
            assert!((w - 16.0).abs() < 1e-4, "84-key row {y}: {w}");
        }
        assert_eq!(spec(KeyboardLayout::Compact75_82).keys.len(), 82);
        assert_eq!(spec(KeyboardLayout::Compact75_81).keys.len(), 81);
    }

    #[test]
    fn physical_key_counts_match_the_picker() {
        for (layout, expected) in KeyboardLayout::ALL
            .into_iter()
            .zip([104, 98, 87, 84, 82, 81, 68, 61])
        {
            assert_eq!(spec(layout).keys.len(), expected, "{layout:?}");
        }
    }

    #[test]
    fn all_layouts_fit_and_do_not_overlap() {
        for layout in KeyboardLayout::ALL {
            let s = spec(layout);
            for (i, a) in s.keys.iter().enumerate() {
                let right = match (a.zone, s.width_without_numpad) {
                    (Zone::Main, Some(w)) => w,
                    _ => s.width,
                };
                assert!(
                    a.x >= -1e-4
                        && a.y >= -1e-4
                        && a.x + a.w <= right + 1e-4
                        && a.y + a.h <= s.height + 1e-4,
                    "{layout:?} key {} out of bounds",
                    a.name
                );
                for b in &s.keys[i + 1..] {
                    let overlap = a.x < b.x + b.w - 1e-4
                        && b.x < a.x + a.w - 1e-4
                        && a.y < b.y + b.h - 1e-4
                        && b.y < a.y + a.h - 1e-4;
                    assert!(!overlap, "{layout:?}: {} / {}", a.name, b.name);
                }
            }
        }
    }

    #[test]
    fn each_vk_maps_to_one_key_per_layout() {
        for layout in KeyboardLayout::ALL {
            let s = spec(layout);
            let mut seen = std::collections::HashSet::new();
            for key in &s.keys {
                for vk in key.vks {
                    assert!(seen.insert(*vk), "{layout:?}: vk {vk:#x} 出现了两次");
                }
            }
            // 左右修饰键两种记录方式都能映射
            for vk in [0x10, 0xA0, 0xA1, 0x11, 0xA2, 0xA3, 0x12, 0xA4, 0xA5] {
                assert!(seen.contains(&vk), "{layout:?}: missing {vk:#x}");
            }
        }
    }
}
