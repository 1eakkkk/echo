//! 快捷键白名单与组合键解析：要求含 `Ctrl`、`Alt` 或 `Win` 之一；纯 `Shift` 仅放行非字符功能键
//!（如 `Shift+Tab`、`Shift+Delete`、`Shift+Enter`、`Shift+F1–F24`），避免把普通打字或文本选区当作快捷键。
use serde::{Deserialize, Deserializer};

pub const MOD_CTRL: u8 = 1;
pub const MOD_SHIFT: u8 = 2;
pub const MOD_ALT: u8 = 4;
pub const MOD_WIN: u8 = 8;

const DEFAULTS: &[&str] = &[
    "Ctrl+C",
    "Ctrl+V",
    "Ctrl+X",
    "Ctrl+Z",
    "Ctrl+Y",
    "Ctrl+S",
    "Ctrl+A",
    "Ctrl+F",
    "Ctrl+T",
    "Ctrl+W",
    "Ctrl+N",
    "Ctrl+P",
    "Ctrl+R",
    "Ctrl+Tab",
    "Ctrl+Shift+T",
    "Ctrl+Shift+Z",
    "Ctrl+Shift+Esc",
    "Alt+Tab",
    "Alt+F4",
    "Win+D",
    "Win+E",
    "Win+L",
    "Win+V",
    "Win+R",
    "Win+I",
    "Win+Tab",
    "Win+Shift+S",
    "Win+.",
    "Win+A",
    "Win+Up",
    "Win+Down",
    "Win+Left",
    "Win+Right",
    "Win+Ctrl+Up",
    "Win+Ctrl+Down",
    "Win+Ctrl+Left",
    "Win+Ctrl+Right",
    "Win+Space",
    "Win+Alt+Tab",
    "Ctrl+Space",
    "Ctrl+B",
    "Ctrl+Shift+C",
    "Ctrl+Shift+Tab",
    "Ctrl+Shift+P",
    "Ctrl+/",
    "Alt+Left",
    "Alt+Right",
];

pub fn defaults() -> Vec<String> {
    DEFAULTS.iter().map(|s| s.to_string()).collect()
}

const NAMED_KEYS: &[(&str, u8)] = &[
    ("Backspace", 8),
    ("Tab", 9),
    ("Enter", 13),
    ("Pause", 19),
    ("Esc", 27),
    ("Space", 32),
    ("PgUp", 33),
    ("PgDn", 34),
    ("End", 35),
    ("Home", 36),
    ("Left", 37),
    ("Up", 38),
    ("Right", 39),
    ("Down", 40),
    ("PrtSc", 44),
    ("Insert", 45),
    ("Delete", 46),
    ("Numpad0", 0x60),
    ("Numpad1", 0x61),
    ("Numpad2", 0x62),
    ("Numpad3", 0x63),
    ("Numpad4", 0x64),
    ("Numpad5", 0x65),
    ("Numpad6", 0x66),
    ("Numpad7", 0x67),
    ("Numpad8", 0x68),
    ("Numpad9", 0x69),
    ("Numpad*", 0x6a),
    ("NumpadAdd", 0x6b),
    ("Numpad-", 0x6d),
    ("Numpad.", 0x6e),
    ("Numpad/", 0x6f),
    (";", 0xba),
    ("=", 0xbb),
    (",", 0xbc),
    ("-", 0xbd),
    (".", 0xbe),
    ("/", 0xbf),
    ("`", 0xc0),
    ("[", 0xdb),
    ("\\", 0xdc),
    ("]", 0xdd),
    ("'", 0xde),
];

/// 手动输入白名单时的常见别名映射，最终统一规范化为 `NAMED_KEYS` 里的标准名。
const KEY_ALIASES: &[(&str, &str)] = &[
    ("BS", "Backspace"),
    ("NumpadPlus", "NumpadAdd"),
    ("Return", "Enter"),
    ("Escape", "Esc"),
    ("PageUp", "PgUp"),
    ("PageDown", "PgDn"),
    ("Del", "Delete"),
    ("Ins", "Insert"),
    ("PrintScreen", "PrtSc"),
    ("PrtScr", "PrtSc"),
    ("↑", "Up"),
    ("↓", "Down"),
    ("←", "Left"),
    ("→", "Right"),
];

const MODIFIER_NAMES: [(&str, u8); 4] = [
    ("Win", MOD_WIN),
    ("Ctrl", MOD_CTRL),
    ("Alt", MOD_ALT),
    ("Shift", MOD_SHIFT),
];

/// 纯 `Shift`（不含 `Ctrl` / `Alt` / `Win`）时允许作为快捷键的主键：
/// 仅限非字符功能键，排除字母、数字、标点、空格与方向/选区键。
fn is_shift_only_key(vk: u8) -> bool {
    matches!(
        vk,
        0x09 | 0x0D | 0x13 | 0x1B | 0x2C | 0x2D | 0x2E | 0x70..=0x87
    )
}

fn valid_mods_for_vk(mods: u8, vk: u8) -> bool {
    mods & (MOD_CTRL | MOD_ALT | MOD_WIN) != 0 || (mods == MOD_SHIFT && is_shift_only_key(vk))
}

/// 判断 `(mods, vk)` 是否可作为有效组合键统计（零分配，供 daemon 热路径调用）。
///
/// 含 `Ctrl` / `Alt` / `Win` 时接受所有已知非修饰主键；纯 `Shift` 仅接受非字符功能键。
pub fn is_capturable(mods: u8, vk: u8) -> bool {
    if !valid_mods_for_vk(mods, vk) {
        return false;
    }
    matches!(vk, b'A'..=b'Z' | b'0'..=b'9' | 0x70..=0x87)
        || NAMED_KEYS.iter().any(|&(_, code)| code == vk)
}

/// 将 `(mods, vk)` 格式化为规范组合名（如 `Win+Ctrl+Left`、`Shift+Tab`）。不合法时返回 `None`。
pub fn format_combo(mods: u8, vk: u8) -> Option<String> {
    if !valid_mods_for_vk(mods, vk) {
        return None;
    }
    let mut name = String::with_capacity(20);
    for (label, bit) in MODIFIER_NAMES {
        if mods & bit != 0 {
            name.push_str(label);
            name.push('+');
        }
    }
    match vk {
        b'A'..=b'Z' | b'0'..=b'9' => name.push(vk as char),
        0x70..=0x87 => {
            use std::fmt::Write;
            write!(name, "F{}", vk - 0x6f).ok()?;
        }
        _ => {
            let &(label, _) = NAMED_KEYS.iter().find(|&&(_, code)| code == vk)?;
            name.push_str(label);
        }
    }
    Some(name)
}

#[derive(Debug, PartialEq, Eq)]
pub struct Shortcut {
    pub mods: u8,
    pub vk: u8,
    pub name: String,
}

impl Shortcut {
    /// 规范化大小写和修饰键顺序。只允许最后一项是主键。
    pub fn parse(s: &str) -> Option<Self> {
        let text = s.trim();
        let (prefix, key) = if let Some(prefix) = text.strip_suffix('+') {
            let (prefix, key) = prefix.rsplit_once('+')?;
            if !key.trim().eq_ignore_ascii_case("numpad") {
                return None;
            }
            (prefix, "NumpadAdd")
        } else {
            text.rsplit_once('+')?
        };
        let mut mods = 0;
        for m in prefix.split('+') {
            let &(_, bit) = MODIFIER_NAMES
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(m.trim()))?;
            if mods & bit != 0 {
                return None;
            }
            mods |= bit;
        }
        let key = key.trim().to_ascii_uppercase();
        let vk = if let [b'A'..=b'Z' | b'0'..=b'9'] = key.as_bytes() {
            key.as_bytes()[0]
        } else if let Some(n) = key.strip_prefix('F') {
            let i = n.parse::<u8>().ok()?;
            if !(1..=24).contains(&i) || n.starts_with('0') {
                return None;
            }
            0x6f + i
        } else {
            let resolved = KEY_ALIASES
                .iter()
                .find(|(alias, _)| alias.eq_ignore_ascii_case(&key))
                .map_or(key.as_str(), |&(_, canonical)| canonical);
            let &(_, code) = NAMED_KEYS
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(resolved))?;
            code
        };
        Some(Self {
            mods,
            vk,
            name: format_combo(mods, vk)?,
        })
    }
}

pub(crate) fn deserialize_list<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    let mut names = Vec::new();
    for raw in Vec::<String>::deserialize(d)? {
        if let Some(combo) = Shortcut::parse(&raw)
            && !names.contains(&combo.name)
        {
            names.push(combo.name);
        }
    }
    Ok(names)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    #[test]
    fn all_capturable_combos_roundtrip() {
        for mods in 0..=15 {
            for vk in 0..=255 {
                let combo = format_combo(mods, vk);
                assert_eq!(is_capturable(mods, vk), combo.is_some());
                if let Some(name) = combo {
                    let parsed = Shortcut::parse(&name).unwrap();
                    assert_eq!((parsed.mods, parsed.vk, parsed.name), (mods, vk, name));
                }
            }
        }
        assert_eq!(
            Shortcut::parse("Ctrl+Numpad+").unwrap().name,
            "Ctrl+NumpadAdd"
        );
        assert_ne!(
            Shortcut::parse("Ctrl+Numpad1").unwrap().vk,
            Shortcut::parse("Ctrl+1").unwrap().vk
        );
    }

    #[test]
    fn shortcuts_preserve_defaults_and_canonicalize_user_lists() {
        let old: Config = toml::from_str("[record]\nidle_minutes=10").unwrap();
        assert_eq!(old.record.shortcuts, defaults());
        let mut seen = std::collections::HashSet::new();
        for &name in DEFAULTS {
            let combo = Shortcut::parse(name).unwrap();
            assert_eq!(combo.name, name);
            assert!(seen.insert((combo.mods, combo.vk)));
        }
        let c: Config = toml::from_str(
            r#"[record]
shortcuts=[" shift + CTRL + c ", "Ctrl+Shift+C", "a", "ctrl+win+LEFT", "alt+1"]"#,
        )
        .unwrap();
        assert_eq!(
            c.record.shortcuts,
            ["Ctrl+Shift+C", "Win+Ctrl+Left", "Alt+1"]
        );
        assert_eq!(
            toml::from_str::<Config>(&toml::to_string(&c).unwrap()).unwrap(),
            c
        );
        assert!(
            toml::from_str::<Config>("[record]\nshortcuts=[]")
                .unwrap()
                .record
                .shortcuts
                .is_empty()
        );
    }

    #[test]
    fn shortcuts_require_an_unambiguous_non_typing_chord() {
        for s in [
            "",
            "A",
            "Shift+A",
            "Ctrl",
            "Ctrl+Alt",
            "Ctrl+Ctrl+A",
            "Alt++A",
            "Win+A+B",
            "Win+F0",
            "Alt+F25",
            "Alt+F01",
            "Ctrl+中文",
        ] {
            assert!(Shortcut::parse(s).is_none(), "{s}");
        }
        assert_eq!(Shortcut::parse("Ctrl+/").unwrap().vk, 0xbf);
        assert_eq!(Shortcut::parse("ALT+f24").unwrap().vk, 0x87);
        assert_eq!(Shortcut::parse("Ctrl+Del").unwrap().name, "Ctrl+Delete");
        assert_eq!(Shortcut::parse("Alt+PageUp").unwrap().name, "Alt+PgUp");
        assert_eq!(Shortcut::parse("Win+↑").unwrap().name, "Win+Up");
        assert_eq!(Shortcut::parse("Alt+PrtSc").unwrap().vk, 0x2c);
        assert_eq!(Shortcut::parse("Ctrl+Numpad0").unwrap().vk, 0x60);
        assert_eq!(
            Shortcut::parse("Ctrl+NumpadAdd").unwrap().name,
            "Ctrl+NumpadAdd"
        );
        // 所有规范键名不能含 '+'，且经 format_combo 生成后都能无损解析回原键码
        for &(name, vk) in NAMED_KEYS {
            assert!(!name.contains('+'), "key name contains '+': {name}");
            let formatted = format_combo(MOD_CTRL, vk).unwrap();
            let parsed = Shortcut::parse(&formatted).unwrap();
            assert_eq!(parsed.vk, vk, "{formatted}");
            assert_eq!(parsed.name, formatted);
        }
        // 纯 Shift 仅放行非字符功能键
        assert_eq!(Shortcut::parse("Shift+Tab").unwrap().name, "Shift+Tab");
        assert_eq!(Shortcut::parse("Shift+Del").unwrap().name, "Shift+Delete");
        assert_eq!(Shortcut::parse("Shift+F6").unwrap().name, "Shift+F6");
        assert!(Shortcut::parse("Shift+Left").is_none());
        assert!(Shortcut::parse("Shift+1").is_none());
        assert!(Shortcut::parse("Shift+/").is_none());
    }

    #[test]
    fn format_combo_filters_typing_and_formats_all_valid_chords() {
        assert!(!is_capturable(0, b'A'));
        assert!(!is_capturable(MOD_SHIFT, b'A'));
        assert!(!is_capturable(MOD_SHIFT, 0x25)); // Shift+Left
        assert_eq!(format_combo(MOD_SHIFT, b'A'), None);
        assert!(is_capturable(MOD_SHIFT, 0x09)); // Shift+Tab
        assert_eq!(format_combo(MOD_SHIFT, 0x09).as_deref(), Some("Shift+Tab"));
        assert_eq!(format_combo(MOD_SHIFT, 0x75).as_deref(), Some("Shift+F6"));
        assert_eq!(format_combo(MOD_CTRL, 0xFF), None);
        assert!(is_capturable(MOD_CTRL | MOD_ALT, b'K'));
        assert_eq!(
            format_combo(MOD_CTRL | MOD_ALT, b'K').as_deref(),
            Some("Ctrl+Alt+K")
        );
        assert_eq!(
            format_combo(MOD_WIN | MOD_CTRL, 0x7B).as_deref(),
            Some("Win+Ctrl+F12")
        );
        assert_eq!(format_combo(MOD_ALT, 0x2C).as_deref(), Some("Alt+PrtSc"));
    }
}
