use super::*;
use echo_core::daytime::FixedOffset;
use echo_core::model::InputCounts;

const TZ: FixedOffset = FixedOffset(8 * 3600);

fn rec() -> Recorder {
    Recorder::new(DayStart::default())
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
    r.add_key(0x41, None, 330, &TZ);
    r.set_locked(false, 400);
    r.set_paused(true, 450);
    r.add_key(0x41, None, 460, &TZ);
    r.set_paused(false, 500);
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
    r.add_key(0x41, Some(0), 110, &TZ);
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
    r.add_key(0x41, None, t0 + 1, &TZ);
    r.add_key(0x41, Some(0), t0 + 2, &TZ);
    r.add_click(Button::Left, t0 + 3);
    r.add_scroll(2, t0 + 4);
    r.add_mouse_mm(10.6, t0 + 5);
    r.add_key(0x42, None, t0 + 61, &TZ);
    r.add_mouse_mm(0.6, t0 + 62);
    // 直播增量里有桶里的数据
    let d = r.live_delta(t0 + 63);
    assert_eq!(d.input.len(), 2);
    assert_eq!(d.key_hours.iter().map(|k| k.count).sum::<i64>(), 3);
    assert_eq!(d.shortcuts.len(), 1);
    assert_eq!(d.shortcuts[0].combo, "Ctrl+C");
    assert!(r.pending().key_hours.is_empty());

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
    r.add_key(0x41, Some(0), t0 + 1, &TZ);
    r.set_foreground(Some(8), t0 + 30);
    r.push_event(SysEventKind::Lock, t0 + 31);
    r.reset_data(t0 + 40);
    assert!(r.pending().is_empty());
    assert_eq!(r.current_app(), None);
    assert!(r.app_ids().is_empty());
    let d = r.live_delta(t0 + 50);
    assert!(d.focus.is_empty() && d.input.is_empty() && d.key_hours.is_empty());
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
    r.set_foreground(Some(4), t0 + 10);
    r.add_click(Button::Left, t0 + 11);
    assert_eq!(r.app_ids(), vec![3, 4]);
    r.remap_app(4, Some(9));
    r.remap_app(3, None);
    assert_eq!(r.app_ids(), vec![9]);
    assert_eq!(r.current_app(), Some(9));
    r.prepare_flush(t0 + 20, t0 + 20);
    assert_eq!(r.pending().focus, vec![focus(9, t0 + 10, t0 + 20)]);
    assert!(r.pending().input.iter().all(|m| m.app_id == 9));
    assert_eq!(r.pending().input.len(), 1);
}
