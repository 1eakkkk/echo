use super::*;
use echo_core::daytime::FixedOffset;
use echo_core::model::InputCounts;

const TZ: FixedOffset = FixedOffset(8 * 3600);

fn rec() -> Recorder {
    let mut r = Recorder::new(DayStart::default());
    r.set_shortcuts(&echo_core::shortcuts::defaults());
    r
}

fn focus(app_id: AppId, s: i64, e: i64) -> FocusSpan {
    FocusSpan {
        app_id,
        start_ts: s,
        end_ts: e,
    }
}

fn presence(state: PresenceState, s: i64, e: i64) -> PresenceSpan {
    PresenceSpan {
        start_ts: s,
        end_ts: e,
        state,
    }
}

#[test]
fn foreground_switch_and_flush_split() {
    let mut r = rec();
    r.set_foreground(Some(1), 100);
    r.set_foreground(Some(2), 160);
    r.prepare_flush(200, 210);
    assert_eq!(
        r.pending().focus,
        vec![focus(1, 100, 160), focus(2, 160, 200)]
    );
    assert_eq!(
        r.pending().presence,
        vec![presence(PresenceState::Active, 100, 200)]
    );
    r.clear_pending();
    // 进行中的区间从切点继续
    let d = r.live_delta(250);
    assert_eq!(d.focus, vec![focus(2, 200, 250)]);
    assert_eq!(d.current_app, Some(2));
}

#[test]
fn away_backdates_to_last_input_and_returns() {
    let mut r = rec();
    r.set_foreground(Some(1), 100);
    assert!(r.go_away(150, 400));
    assert!(r.is_away());
    assert_eq!(r.current_app(), None);
    assert!(r.activity(500));
    r.prepare_flush(600, 600);
    let p = r.pending();
    assert_eq!(p.focus, vec![focus(1, 100, 150), focus(1, 500, 600)]);
    assert_eq!(
        p.presence,
        vec![
            presence(PresenceState::Active, 100, 150),
            presence(PresenceState::Away, 150, 500),
            presence(PresenceState::Active, 500, 600),
        ]
    );
}

#[test]
fn away_never_starts_before_flushed_part() {
    let mut r = rec();
    r.set_foreground(Some(1), 100);
    // 全屏看视频时按 now 落盘
    r.prepare_flush(300, 300);
    r.clear_pending();
    r.go_away(150, 400);
    assert!(r.pending().focus.is_empty() && r.pending().presence.is_empty());
    assert!(r.activity(450));
    assert_eq!(
        r.pending().presence,
        vec![presence(PresenceState::Away, 300, 450)]
    );
}

#[test]
fn lock_and_pause_stop_everything() {
    let mut r = rec();
    r.set_foreground(Some(1), 100);
    r.go_away(120, 200);
    r.set_locked(true, 300);
    assert!(!r.is_recording() && !r.is_away());
    // 锁屏期间的活动和前台变化都不记录
    assert!(!r.activity(310));
    r.set_foreground(Some(2), 320);
    r.add_key(0x41, 0, 330, &TZ);
    r.set_locked(false, 400);
    assert_eq!(r.current_app(), None);
    r.set_foreground(Some(2), 400);
    r.set_paused(true, 450);
    r.add_key(0x41, 0, 460, &TZ);
    r.set_paused(false, 500);
    assert_eq!(r.current_app(), None);
    r.set_foreground(Some(2), 500);
    r.prepare_flush(520, 520);
    let p = r.pending();
    assert_eq!(
        p.focus,
        vec![focus(1, 100, 120), focus(2, 400, 450), focus(2, 500, 520)]
    );
    assert_eq!(
        p.presence,
        vec![
            presence(PresenceState::Active, 100, 120),
            presence(PresenceState::Away, 120, 300),
            presence(PresenceState::Active, 400, 450),
            presence(PresenceState::Active, 500, 520),
        ]
    );
    assert!(p.input.is_empty() && p.key_hours.is_empty());
}

#[test]
fn excluded_app_records_nothing() {
    let mut r = rec();
    r.set_foreground(None, 100);
    r.add_key(b'C', echo_core::shortcuts::MOD_CTRL, 110, &TZ);
    r.add_click(Button::Left, 110);
    r.add_mouse_mm(50.0, 110);
    r.prepare_flush(200, 200);
    let p = r.pending();
    assert!(p.focus.is_empty() && p.input.is_empty() && p.key_hours.is_empty());
    assert!(p.shortcuts.is_empty());
    assert_eq!(p.presence, vec![presence(PresenceState::Active, 100, 200)]);
}

#[test]
fn input_buckets_by_minute_app_hour_and_day() {
    let mut r = rec();
    let t0 = 1_765_500_000; // 整分钟（能被 60 整除）
    r.set_foreground(Some(1), t0);
    r.add_key(0x41, 0, t0 + 1, &TZ);
    r.add_key(b'C', echo_core::shortcuts::MOD_CTRL, t0 + 2, &TZ);
    r.add_click(Button::Left, t0 + 3);
    r.add_scroll(2, t0 + 4);
    r.add_mouse_mm(10.6, t0 + 5);
    r.add_key(0x42, 0, t0 + 61, &TZ);
    r.add_mouse_mm(0.6, t0 + 62);
    // 直播增量里有桶里的数据
    let d = r.live_delta(t0 + 63);
    assert_eq!(d.input.len(), 2);
    assert_eq!(d.key_hours.iter().map(|k| k.count).sum::<i64>(), 3);
    assert_eq!(d.app_key_days.iter().map(|k| k.count).sum::<i64>(), 3);
    assert!(d.app_key_days.iter().all(|k| k.app_id == 1));
    assert_eq!(d.shortcuts.len(), 1);
    assert_eq!(d.shortcuts[0].combo, "Ctrl+C");
    assert!(r.pending().key_hours.is_empty());
    assert!(r.pending().app_key_days.is_empty());

    r.prepare_flush(t0 + 63, t0 + 63);
    let p = r.pending();
    assert_eq!(p.input.len(), 2);
    assert_eq!(p.input[0].minute_ts, t0);
    assert_eq!(
        p.input[0].counts,
        InputCounts {
            keys: 2,
            lclick: 1,
            scroll: 2,
            mouse_mm: 10,
            ..Default::default()
        }
    );
    // 0.6 的余数带到下一分钟：0.6 + 0.6 = 1.2 → 1
    assert_eq!(p.input[1].counts.keys, 1);
    assert_eq!(p.input[1].counts.mouse_mm, 1);
    let hour = echo_core::daytime::local_hour_floor(t0, &TZ);
    assert!(p.key_hours.iter().all(|k| k.hour_ts == hour));
    assert_eq!(p.app_key_days.iter().map(|k| k.count).sum::<i64>(), 3);
    assert!(
        p.app_key_days
            .iter()
            .all(|k| k.app_id == 1 && k.day.len() == 10)
    );
    assert_eq!(p.shortcuts[0].count, 1);
    assert_eq!(p.shortcuts[0].day.len(), 10);
}

#[test]
fn sys_events_are_pending() {
    let mut r = rec();
    r.push_event(SysEventKind::DaemonStart, 5);
    assert_eq!(r.pending().sys_events.len(), 1);
    assert_eq!(r.pending_len(), 0);
    r.clear_pending();
    assert!(r.pending().is_empty());
}

#[test]
fn reset_data_drops_everything_and_forgets_app() {
    let mut r = rec();
    let t0 = 1_765_500_000;
    r.set_foreground(Some(7), t0);
    r.add_key(b'C', echo_core::shortcuts::MOD_CTRL, t0 + 1, &TZ);
    r.set_foreground(Some(8), t0 + 30);
    r.push_event(SysEventKind::Lock, t0 + 31);
    r.reset_data(t0 + 40);
    assert!(r.pending().is_empty());
    assert_eq!(r.current_app(), None);
    assert!(r.app_ids().is_empty());
    let d = r.live_delta(t0 + 50);
    assert!(
        d.focus.is_empty()
            && d.input.is_empty()
            && d.key_hours.is_empty()
            && d.app_key_days.is_empty()
    );
    // 活跃区间从重置时刻重新开始
    r.set_foreground(Some(1), t0 + 45);
    r.prepare_flush(t0 + 60, t0 + 60);
    assert_eq!(r.pending().focus, vec![focus(1, t0 + 45, t0 + 60)]);
    assert_eq!(
        r.pending().presence,
        vec![presence(PresenceState::Active, t0 + 40, t0 + 60)]
    );
}

#[test]
fn remap_app_rewrites_or_drops_ids() {
    let mut r = rec();
    let t0 = 1_765_500_000;
    r.set_foreground(Some(3), t0);
    r.add_click(Button::Left, t0 + 1);
    r.add_key(0x41, 0, t0 + 2, &TZ);
    r.set_foreground(Some(4), t0 + 10);
    r.add_click(Button::Left, t0 + 11);
    r.add_key(0x42, 0, t0 + 12, &TZ);
    assert_eq!(r.app_ids(), vec![3, 4]);
    r.remap_app(4, Some(9));
    r.remap_app(3, None);
    assert_eq!(r.app_ids(), vec![9]);
    assert_eq!(r.current_app(), Some(9));
    r.prepare_flush(t0 + 20, t0 + 20);
    assert_eq!(r.pending().focus, vec![focus(9, t0 + 10, t0 + 20)]);
    assert!(r.pending().input.iter().all(|m| m.app_id == 9));
    assert_eq!(r.pending().input.len(), 1);
    assert_eq!(r.pending().app_key_days.len(), 1);
    assert_eq!(r.pending().app_key_days[0].app_id, 9);
    assert_eq!(r.pending().app_key_days[0].vk, 0x42);
}

#[test]
fn idle_undoes_automatic_switches_even_across_flushes() {
    let mut r = rec();
    r.set_foreground(Some(1), 0);
    r.note_input(60, 300);
    r.set_foreground(Some(2), 97);
    r.prepare_flush(60, 120);
    assert_eq!(r.pending().focus, vec![focus(1, 0, 60)]);
    r.clear_pending();
    r.set_foreground(None, 140);
    r.set_foreground(Some(3), 240);
    r.prepare_flush(60, 300);
    assert!(r.pending().focus.is_empty());
    assert_eq!(
        r.live_delta(300).focus,
        vec![focus(1, 60, 97), focus(2, 97, 140), focus(3, 240, 300)]
    );
    r.go_away(60, 360);
    assert_eq!(r.away_since(), Some(60));
    assert!(r.live_delta(360).focus.is_empty());
    r.note_input(450, 300);
    r.prepare_flush(460, 460);
    assert_eq!(r.pending().focus, vec![focus(3, 450, 460)]);
}

#[test]
fn short_break_confirms_all_apps_once_and_ignores_excluded_time() {
    let mut r = rec();
    r.set_foreground(Some(1), 0);
    r.note_input(60, 300);
    r.set_foreground(None, 105);
    r.set_foreground(Some(2), 135);
    r.prepare_flush(60, 150);
    r.clear_pending();
    r.note_input(200, 300);
    r.prepare_flush(200, 210);
    assert_eq!(
        r.pending().focus,
        vec![focus(1, 60, 105), focus(2, 135, 200)]
    );
    r.clear_pending();
    assert_eq!(r.live_delta(220).focus, vec![focus(2, 200, 220)]);
}

#[test]
fn first_input_after_threshold_cannot_resurrect_an_idle_period() {
    let mut r = rec();
    r.set_foreground(Some(1), 0);
    r.note_input(10, 300);
    r.note_input(312, 300);
    assert_eq!(
        r.live_delta(320).focus,
        vec![focus(1, 0, 10), focus(1, 312, 320)]
    );
    assert!(
        r.pending()
            .presence
            .contains(&presence(PresenceState::Away, 10, 312))
    );
}

#[test]
fn missing_suspend_is_cut_before_first_foreground_change_or_input() {
    let mut r = rec();
    r.set_foreground(Some(1), 0);
    r.interrupt(60, 3660);
    assert_eq!(r.current_app(), None);
    r.set_foreground(Some(2), 3660);
    r.note_input(3660, 300);
    r.prepare_flush(3670, 3670);
    assert_eq!(
        r.pending().focus,
        vec![focus(1, 0, 60), focus(2, 3660, 3670)]
    );
}

#[test]
fn display_lock_and_pause_must_all_clear_before_counting() {
    let mut r = rec();
    r.set_foreground(Some(1), 0);
    r.set_display_off(true, 30);
    r.set_locked(true, 60);
    r.set_paused(true, 70);
    r.set_display_off(false, 80);
    r.set_locked(false, 90);
    r.set_foreground(Some(2), 100);
    r.add_key(65, 0, 105, &TZ);
    r.set_paused(false, 110);
    assert_eq!(r.current_app(), None);
    r.set_foreground(Some(3), 120);
    r.prepare_flush(150, 150);
    assert_eq!(r.pending().focus, vec![focus(1, 0, 30), focus(3, 120, 150)]);
    assert!(r.pending().input.is_empty());
}

#[test]
fn playback_confirmation_survives_automatic_pause_and_old_input() {
    let mut r = rec();
    r.set_foreground(Some(1), 0);
    r.note_input(10, 300);
    r.confirm(900);
    r.set_foreground(Some(2), 902);
    r.go_away(10, 905);
    assert_eq!(r.pending().focus, vec![focus(1, 0, 900)]);
    assert_eq!(r.away_since(), Some(900));
}

#[test]
fn same_app_windows_and_simultaneous_switches_never_double_count() {
    let mut r = rec();
    r.set_foreground(Some(1), 0);
    r.set_foreground(Some(1), 20);
    r.set_foreground(Some(2), 40);
    r.set_foreground(Some(3), 40);
    r.set_foreground(Some(3), 50);
    r.prepare_flush(60, 60);
    assert_eq!(r.pending().focus, vec![focus(1, 0, 40), focus(3, 40, 60)]);
}

#[test]
fn clock_rollback_cannot_reassign_seconds_after_flush_or_switch() {
    let mut r = rec();
    r.set_foreground(Some(1), 100);
    r.prepare_flush(160, 160);
    r.clear_pending();
    r.set_foreground(Some(2), 150);
    r.set_foreground(Some(3), 170);
    r.set_foreground(None, 165);
    r.set_foreground(Some(4), 166);
    assert_eq!(
        r.live_delta(180).focus,
        vec![focus(2, 160, 170), focus(4, 170, 180)]
    );
}

#[test]
fn database_and_live_focus_partition_each_day_across_flushes() {
    use echo_core::{
        Db, daytime,
        model::{NewApp, TimeRange},
        stats,
    };

    for ds in [
        DayStart::new(0, 0),
        DayStart::new(4, 0),
        DayStart::new(4, 30),
    ] {
        let mut db = Db::open_in_memory().unwrap();
        let app = |name: &str| {
            db.ensure_app(
                &NewApp {
                    exe_path: format!("C:\\{name}"),
                    exe_name: name.into(),
                    display_name: None,
                    icon: None,
                },
                0,
            )
            .unwrap()
        };
        let chat = app("WeChat.exe");
        let editor = app("editor.exe");
        let day = daytime::logical_day(1_765_500_000, ds, &TZ);
        let (start, end) = daytime::day_range(day, ds, &TZ);
        let previous = TimeRange::new(start - 86400, start);
        let today = TimeRange::new(start, end);
        let mut r = Recorder::new(ds);
        r.set_foreground(Some(chat), start - 20);
        r.set_foreground(Some(editor), start - 10);
        r.set_foreground(None, start + 10);
        r.set_foreground(Some(editor), start + 12);
        for cut in [start - 15, start, start + 20, start + 25] {
            r.confirm(cut);
            r.prepare_flush(cut, start + 25);
            db.write_batch(r.pending()).unwrap();
            r.clear_pending();
            let d = r.live_delta(start + 25);
            assert_eq!(d, r.live_delta(start + 25));
            for (range, expected) in [(previous, 20), (today, 23)] {
                assert_eq!(
                    stats::screen_secs(db.conn(), range).unwrap() + d.focus_secs_in(range),
                    expected
                );
            }
        }
        let usage = stats::app_usage(db.conn(), today).unwrap();
        assert_eq!(usage.len(), 1);
        assert_eq!(usage[0].app_id, editor);
    }
}

#[test]
fn shortcut_reload_keeps_live_and_pending_counts_under_original_names() {
    use echo_core::shortcuts::MOD_ALT;
    let mut r = rec();
    r.set_foreground(Some(1), 100);
    r.set_shortcuts(&["Alt+X".into()]);
    r.add_key(b'X', MOD_ALT, 101, &TZ);
    r.set_shortcuts(&["Alt+A".into()]);
    r.add_key(b'X', MOD_ALT, 102, &TZ);
    r.add_key(b'A', MOD_ALT, 103, &TZ);
    let live = r.live_delta(104).shortcuts;
    assert_eq!(live.len(), 2);
    assert_eq!(live[0].combo, "Alt+X");
    assert_eq!(live[1].combo, "Alt+A");
    assert!(live.iter().all(|s| s.count == 1));
    r.set_shortcuts(&[]);
    r.add_key(b'A', MOD_ALT, 105, &TZ);
    r.prepare_flush(106, 106);
    assert_eq!(r.pending().shortcuts, live);
}

#[test]
fn shortcut_capture_all_records_unlisted_chords_and_skips_plain_shift() {
    use echo_core::shortcuts::{MOD_ALT, MOD_CTRL, MOD_SHIFT};
    let mut r = rec();
    r.set_foreground(Some(1), 100);
    r.set_shortcuts(&[]);
    r.set_shortcut_capture_all(true);
    r.add_key(b'K', MOD_CTRL | MOD_ALT, 101, &TZ);
    r.add_key(b'K', MOD_CTRL | MOD_ALT, 102, &TZ);
    // 纯 Shift + 非字符功能键放行；纯 Shift+A 属于普通打字，绝不计入快捷键
    r.add_key(0x09, MOD_SHIFT, 103, &TZ);
    r.add_key(b'A', MOD_SHIFT, 104, &TZ);
    // 未知键码也不计入
    r.add_key(0xFF, MOD_CTRL, 105, &TZ);
    let mut live = r.live_delta(106).shortcuts;
    live.sort_by(|a, b| a.combo.cmp(&b.combo));
    assert_eq!(live.len(), 2);
    assert_eq!(live[0].combo, "Ctrl+Alt+K");
    assert_eq!(live[0].count, 2);
    assert_eq!(live[1].combo, "Shift+Tab");
    assert_eq!(live[1].count, 1);

    // 切回白名单模式时，已采集的增量必须保留
    r.set_shortcut_capture_all(false);
    r.add_key(b'K', MOD_CTRL | MOD_ALT, 107, &TZ);
    r.prepare_flush(108, 108);
    let mut pending = r.pending().shortcuts.clone();
    pending.sort_by(|a, b| a.combo.cmp(&b.combo));
    assert_eq!(pending, live);
}

#[test]
fn shortcut_capture_all_enforces_daily_cap_across_flushes() {
    use echo_core::shortcuts::{MOD_ALT, MOD_CTRL, MOD_SHIFT, MOD_WIN};
    let mut r = rec();
    r.set_foreground(Some(1), 100);
    r.set_shortcut_capture_all(true);

    // 构造 256 个不同组合，并在中途落盘一次，验证清空缓冲后仍受单日上限约束
    let mod_sets = [
        MOD_CTRL,
        MOD_ALT,
        MOD_WIN,
        MOD_CTRL | MOD_SHIFT,
        MOD_CTRL | MOD_ALT,
        MOD_ALT | MOD_SHIFT,
        MOD_WIN | MOD_SHIFT,
        MOD_WIN | MOD_CTRL,
        MOD_CTRL | MOD_ALT | MOD_SHIFT,
        MOD_WIN | MOD_ALT,
    ];
    let mut total = 0usize;
    let mut t = 101;
    'outer: for &mods in &mod_sets {
        for vk in b'A'..=b'Z' {
            r.add_key(vk, mods, t, &TZ);
            t += 1;
            total += 1;
            if total == 128 {
                r.prepare_flush(t, t);
                r.clear_pending();
            }
            if total == 256 {
                break 'outer;
            }
        }
    }
    r.prepare_flush(t, t);
    assert_eq!(r.pending().shortcuts.len(), 128);
    r.clear_pending();

    // 第 257 个新组合被忽略，但当天已记录过的组合仍可继续累加
    r.add_key(b'0', MOD_CTRL | MOD_ALT | MOD_WIN, t + 1, &TZ);
    r.add_key(b'A', MOD_CTRL, t + 2, &TZ);
    r.prepare_flush(t + 3, t + 3);
    assert_eq!(r.pending().shortcuts.len(), 1);
    assert_eq!(r.pending().shortcuts[0].combo, "Ctrl+A");
    assert_eq!(r.pending().shortcuts[0].count, 1);
    r.clear_pending();

    // 跨到下一天后上限重置，新组合可以重新记录
    let next_day = 86_400 + 100;
    r.add_key(b'0', MOD_CTRL | MOD_ALT | MOD_WIN, next_day, &TZ);
    r.prepare_flush(next_day + 1, next_day + 1);
    assert_eq!(r.pending().shortcuts.len(), 1);
    assert_eq!(r.pending().shortcuts[0].combo, "Win+Ctrl+Alt+0");
}

#[test]
fn shortcut_limit_survives_restart_without_replaying_counts() {
    use echo_core::shortcuts::{MOD_CTRL, MOD_WIN, format_combo};
    let mut r = rec();
    r.set_foreground(Some(1), 100);
    r.set_shortcut_capture_all(true);
    let names = (1..=15)
        .flat_map(|mods| (0..=255).filter_map(move |vk| format_combo(mods, vk)))
        .take(256)
        .collect::<Vec<_>>();
    assert_eq!(names.len(), 256);
    r.restore_shortcuts(&names, 101, &TZ);
    r.add_key(
        b'Z',
        MOD_CTRL | MOD_WIN | echo_core::shortcuts::MOD_ALT,
        102,
        &TZ,
    );
    r.add_key(b'A', MOD_CTRL, 103, &TZ);
    let seen = r.live_delta(104).shortcuts;
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].combo, "Ctrl+A");
    assert_eq!(seen[0].count, 1);
}
