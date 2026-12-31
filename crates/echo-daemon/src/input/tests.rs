use super::*;
use windows_sys::Win32::UI::WindowsAndMessaging::CURSOR_SHOWING;

#[test]
fn shortcut_raw_input_requires_a_fresh_trigger_in_a_recorded_app() {
    use echo_core::daytime::{DayStart, FixedOffset};
    let mut r = Recorder::new(DayStart::default());
    r.set_shortcuts(&echo_core::shortcuts::defaults());
    let mut tracker = InputTracker::default();
    let mut send = |rec: &mut Recorder, vk, flags| {
        tracker.on_key_at(
            RAWKEYBOARD {
                VKey: vk,
                Flags: flags,
                ..Default::default()
            },
            rec,
            101,
            1000,
            &FixedOffset(0),
        );
    };
    let up = RI_KEY_BREAK as u16;
    r.set_foreground(Some(1), 100);
    send(&mut r, 0x12, 2); // 右 Alt
    r.set_foreground(Some(2), 101);
    send(&mut r, 9, 0);
    send(&mut r, 9, 0); // 长按
    send(&mut r, 9, up);
    send(&mut r, 0x12, 2 | up);
    send(&mut r, 0x5c, 2);
    send(&mut r, 9, 0);
    send(&mut r, 9, up);
    send(&mut r, 0x44, 0);
    send(&mut r, 0x44, up);
    send(&mut r, 0x5c, 2 | up);
    r.set_foreground(None, 101);
    send(&mut r, 0x5b, 2);
    send(&mut r, 9, 0);
    send(&mut r, 9, up);
    r.set_foreground(Some(2), 101);
    send(&mut r, 0x44, 0); // 排除期间按下的 Win 不参与匹配
    send(&mut r, 0x44, up);
    send(&mut r, 0x5b, 2 | up);
    send(&mut r, 0x11, 2);
    send(&mut r, 0x10, 0);
    send(&mut r, 0x43, 0);
    let shortcuts = r.live_delta(102).shortcuts;
    assert_eq!(shortcuts.len(), 4);
    for name in ["Alt+Tab", "Win+Tab", "Win+D", "Ctrl+Shift+C"] {
        assert!(shortcuts.iter().any(|sc| sc.combo == name && sc.count == 1));
    }
}

#[test]
fn ll_hook_captures_swallowed_global_hotkeys_and_dedups_normal_keys() {
    use echo_core::daytime::{DayStart, FixedOffset};
    let mut r = Recorder::new(DayStart::default());
    r.set_shortcuts(&[
        "Ctrl+Alt+A".to_string(),
        "Ctrl+C".to_string(),
        "Win+V".to_string(),
    ]);
    r.set_foreground(Some(1), 100);
    let tz = FixedOffset(0);
    let mut t = InputTracker::default();
    let up = RI_KEY_BREAK as u16;

    let ll = |vkey, scan, is_up, time_ms| LlKeyEvent {
        vkey,
        scan,
        ri_flags: 0,
        is_up,
        time_ms,
    };

    // 1. 普通 Ctrl+C：即便消息延迟 1 秒才被处理，只要物理捕获时间差 ≤ 150ms 仍去重为 1 次
    t.on_ll_key_at(ll(0xA2, 0x1D, false, 1000), &mut r, 101, &tz);
    t.on_key_at(
        RAWKEYBOARD {
            VKey: 0x11,
            MakeCode: 0x1D,
            Flags: 0,
            ..Default::default()
        },
        &mut r,
        102,
        1002,
        &tz,
    );
    t.on_ll_key_at(ll(b'C' as u16, 0x2E, false, 1010), &mut r, 101, &tz);
    t.on_key_at(
        RAWKEYBOARD {
            VKey: b'C' as u16,
            MakeCode: 0x2E,
            Flags: 0,
            ..Default::default()
        },
        &mut r,
        102,
        1011,
        &tz,
    );
    t.on_ll_key_at(ll(b'C' as u16, 0x2E, true, 1030), &mut r, 101, &tz);
    t.on_key_at(
        RAWKEYBOARD {
            VKey: b'C' as u16,
            MakeCode: 0x2E,
            Flags: up,
            ..Default::default()
        },
        &mut r,
        102,
        1031,
        &tz,
    );
    t.on_ll_key_at(ll(0xA2, 0x1D, true, 1040), &mut r, 101, &tz);
    t.on_key_at(
        RAWKEYBOARD {
            VKey: 0x11,
            MakeCode: 0x1D,
            Flags: up,
            ..Default::default()
        },
        &mut r,
        102,
        1041,
        &tz,
    );

    // 2. 全局热键 Ctrl+Alt+A（如 QQ 截图）：Ctrl 和 Alt 到达两路，但主键 A 被 RegisterHotKey 拦截只到 LL
    t.on_ll_key_at(ll(0xA2, 0x1D, false, 2000), &mut r, 102, &tz);
    t.on_key_at(
        RAWKEYBOARD {
            VKey: 0x11,
            MakeCode: 0x1D,
            Flags: 0,
            ..Default::default()
        },
        &mut r,
        102,
        2001,
        &tz,
    );
    t.on_ll_key_at(ll(0xA4, 0x38, false, 2010), &mut r, 102, &tz);
    t.on_key_at(
        RAWKEYBOARD {
            VKey: 0x12,
            MakeCode: 0x38,
            Flags: 0,
            ..Default::default()
        },
        &mut r,
        102,
        2011,
        &tz,
    );
    t.on_ll_key_at(ll(b'A' as u16, 0x1E, false, 2020), &mut r, 102, &tz);
    t.on_ll_key_at(ll(b'A' as u16, 0x1E, true, 2050), &mut r, 102, &tz);
    t.on_ll_key_at(ll(0xA4, 0x38, true, 2060), &mut r, 102, &tz);
    t.on_ll_key_at(ll(0xA2, 0x1D, true, 2070), &mut r, 102, &tz);

    // 3. 跨流修饰键合并：Win 修饰键仅到达 LL，主键 V 先到达 Raw 再到达 LL，仍应准确命中 Win+V
    t.on_ll_key_at(ll(0x5B, 0x5B, false, 2500), &mut r, 103, &tz);
    t.on_key_at(
        RAWKEYBOARD {
            VKey: b'V' as u16,
            MakeCode: 0x2F,
            Flags: 0,
            ..Default::default()
        },
        &mut r,
        103,
        2510,
        &tz,
    );
    t.on_ll_key_at(ll(b'V' as u16, 0x2F, false, 2511), &mut r, 103, &tz);
    t.on_key_at(
        RAWKEYBOARD {
            VKey: b'V' as u16,
            MakeCode: 0x2F,
            Flags: up,
            ..Default::default()
        },
        &mut r,
        103,
        2530,
        &tz,
    );
    t.on_ll_key_at(ll(b'V' as u16, 0x2F, true, 2531), &mut r, 103, &tz);
    t.on_ll_key_at(ll(0x5B, 0x5B, true, 2540), &mut r, 103, &tz);

    // 4. 极速双击 A（即使两路消息乱序到达）：精确计 2 次
    t.on_ll_key_at(ll(b'A' as u16, 0x1E, false, 3000), &mut r, 103, &tz);
    t.on_ll_key_at(ll(b'A' as u16, 0x1E, true, 3020), &mut r, 103, &tz);
    t.on_ll_key_at(ll(b'A' as u16, 0x1E, false, 3050), &mut r, 103, &tz);
    t.on_key_at(
        RAWKEYBOARD {
            VKey: b'A' as u16,
            MakeCode: 0x1E,
            Flags: 0,
            ..Default::default()
        },
        &mut r,
        103,
        3052,
        &tz,
    );
    t.on_key_at(
        RAWKEYBOARD {
            VKey: b'A' as u16,
            MakeCode: 0x1E,
            Flags: up,
            ..Default::default()
        },
        &mut r,
        103,
        3053,
        &tz,
    );
    t.on_key_at(
        RAWKEYBOARD {
            VKey: b'A' as u16,
            MakeCode: 0x1E,
            Flags: 0,
            ..Default::default()
        },
        &mut r,
        103,
        3054,
        &tz,
    );

    let delta = r.live_delta(104);
    for name in ["Ctrl+C", "Ctrl+Alt+A", "Win+V"] {
        assert_eq!(
            delta
                .shortcuts
                .iter()
                .find(|s| s.combo == name)
                .map(|s| s.count),
            Some(1),
            "{name}"
        );
    }
    // 总按键：Ctrl+C(2) + Ctrl+Alt+A(3) + Win+V(2) + 双击A(2) = 9
    let total_keys: i64 = delta.input.iter().map(|m| m.counts.keys).sum();
    assert_eq!(total_keys, 9);
}

#[test]
fn raw_only_records_keys_and_shortcuts_without_ll_hook() {
    use echo_core::daytime::{DayStart, FixedOffset};
    let mut r = Recorder::new(DayStart::default());
    r.set_shortcuts(&["Ctrl+S".to_string()]);
    r.set_foreground(Some(1), 100);
    let tz = FixedOffset(0);
    let mut t = InputTracker::default();
    let up = RI_KEY_BREAK as u16;

    t.on_key_at(
        RAWKEYBOARD {
            VKey: 0x11,
            MakeCode: 0x1D,
            Flags: 0,
            ..Default::default()
        },
        &mut r,
        101,
        100,
        &tz,
    );
    t.on_key_at(
        RAWKEYBOARD {
            VKey: b'S' as u16,
            MakeCode: 0x1F,
            Flags: 0,
            ..Default::default()
        },
        &mut r,
        101,
        110,
        &tz,
    );
    t.on_key_at(
        RAWKEYBOARD {
            VKey: b'S' as u16,
            MakeCode: 0x1F,
            Flags: up,
            ..Default::default()
        },
        &mut r,
        101,
        130,
        &tz,
    );
    t.on_key_at(
        RAWKEYBOARD {
            VKey: 0x11,
            MakeCode: 0x1D,
            Flags: up,
            ..Default::default()
        },
        &mut r,
        101,
        140,
        &tz,
    );

    let delta = r.live_delta(102);
    assert_eq!(delta.input.iter().map(|m| m.counts.keys).sum::<i64>(), 2);
    assert_eq!(
        delta
            .shortcuts
            .iter()
            .find(|s| s.combo == "Ctrl+S")
            .map(|s| s.count),
        Some(1)
    );
}

#[test]
fn detects_stale_hook_after_consecutive_raw_only_keys() {
    let mut t = InputTracker::default();
    t.observe_hook_health(1);
    assert!(!t.needs_hook_reinstall());
    for _ in 0..STALE_HOOK_RAW_STREAK {
        t.observe_hook_health(1);
    }
    assert!(t.needs_hook_reinstall());
    t.mark_hook_reinstalled(1);
    assert!(!t.needs_hook_reinstall());
    t.observe_hook_health(2);
    assert!(!t.needs_hook_reinstall());
}

#[test]
fn raw_motion_requires_a_hidden_stationary_cursor_and_relative_input() {
    let center = POINT { x: 960, y: 540 };
    let mut cursor = CURSORINFO {
        ptScreenPos: center,
        ..Default::default()
    };
    let mut mouse = RAWMOUSE {
        lLastX: 3,
        lLastY: 4,
        ..Default::default()
    };
    assert_eq!(
        move_mm(center, &cursor, &mouse, || 192.0),
        5.0 / 800.0 * MM_PER_INCH
    );
    mouse.usFlags = MOUSE_MOVE_ABSOLUTE;
    assert_eq!(move_mm(center, &cursor, &mouse, || 96.0), 0.0);
    mouse.usFlags = 0;
    cursor.flags = CURSOR_SHOWING;
    let edge = POINT { x: 0, y: 100 };
    cursor.ptScreenPos = edge;
    assert_eq!(move_mm(edge, &cursor, &mouse, || 96.0), 0.0);
    assert_eq!(
        move_mm(POINT { x: 6, y: 108 }, &cursor, &mouse, || 96.0),
        10.0 / 96.0 * MM_PER_INCH
    );
    assert_eq!(
        move_mm(POINT { x: 2000, y: 100 }, &cursor, &mouse, || 96.0),
        0.0
    );
}

#[test]
fn dedup_handles_time_wrap_late_repeats_and_distinct_keys() {
    use KeySource::*;
    let mut d = KeyDedup::default();
    assert!(d.should_record(Raw, b'A', u32::MAX - 1));
    assert!(!d.should_record(LowLevel, b'A', 1));
    assert!(d.should_record(LowLevel, b'B', 1));
    assert!(d.should_record(Raw, b'B', 1 + KEY_DEDUP_WINDOW_MS + 1));
    assert!(d.should_record(Raw, b'C', 500));
    assert!(d.should_record(Raw, b'C', 520));
    assert!(!d.should_record(LowLevel, b'C', 523));
    assert!(!d.should_record(LowLevel, b'C', 503));
}

#[test]
fn excluded_key_cannot_reappear_when_the_second_source_arrives() {
    let mut input = InputTracker::default();
    assert_eq!(
        input.key_press(KeySource::LowLevel, b'C', false, 510, false),
        None
    );
    assert_eq!(
        input.key_press(KeySource::Raw, b'C', false, 512, true),
        None
    );
    input.reset();
    assert_eq!(
        input.key_press(KeySource::Raw, b'C', false, 600, true),
        Some(0)
    );
}
