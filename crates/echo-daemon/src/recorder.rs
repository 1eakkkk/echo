//! 记录状态机（纯逻辑，可单元测试）：前台区间、活跃 / 离开区间、待落盘数据。
//!
//! 「是否记录」= 没暂停 && 没锁屏 && 没睡眠；「活跃」= 记录中 && 没离开。
//! 只有活跃时才有前台区间，也只有这时才累加键鼠计数。排除的应用由调用方传 `None`。

use echo_core::daytime::{DayStart, TimeZone};
use echo_core::ipc::LiveDelta;
use echo_core::model::{
    AppId, FlushBatch, FocusSpan, PresenceSpan, PresenceState, SysEvent, SysEventKind,
};

use crate::counts::{Button, Counts};

pub struct Recorder {
    pending: FlushBatch,
    counts: Counts,
    paused: bool,
    locked: bool,
    sleeping: bool,
    away_since: Option<i64>,
    fg_app: Option<AppId>,
    presence_start: Option<i64>,
    focus: Option<(AppId, i64)>,
}

impl Recorder {
    pub fn new(day_start: DayStart) -> Self {
        let mut pending = FlushBatch::default();
        pending.focus.reserve(64);
        pending.presence.reserve(16);
        pending.input.reserve(128);
        pending.key_hours.reserve(256);
        pending.shortcuts.reserve(32);
        pending.sys_events.reserve(8);
        Recorder {
            pending,
            counts: Counts::new(day_start),
            paused: false,
            locked: false,
            sleeping: false,
            away_since: None,
            fg_app: None,
            presence_start: None,
            focus: None,
        }
    }

    pub fn is_recording(&self) -> bool {
        !self.paused && !self.locked && !self.sleeping
    }

    pub fn is_away(&self) -> bool {
        self.away_since.is_some()
    }

    pub fn away_since(&self) -> Option<i64> {
        self.away_since
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    pub fn is_sleeping(&self) -> bool {
        self.sleeping
    }

    pub fn current_app(&self) -> Option<AppId> {
        self.focus.map(|f| f.0)
    }

    /// 打开着的区间里最晚的起点（离开时间不能早于它，否则会和已落盘的部分重叠）。
    fn open_since(&self) -> Option<i64> {
        match (self.presence_start, self.focus.map(|f| f.1)) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        }
    }

    pub fn set_foreground(&mut self, app: Option<AppId>, now: i64) {
        self.fg_app = app;
        self.reconcile(now);
    }

    pub fn set_paused(&mut self, v: bool, t: i64) {
        self.paused = v;
        self.after_mode_change(t);
    }

    pub fn set_locked(&mut self, v: bool, t: i64) {
        self.locked = v;
        self.after_mode_change(t);
    }

    pub fn set_sleeping(&mut self, v: bool, t: i64) {
        self.sleeping = v;
        self.after_mode_change(t);
    }

    fn after_mode_change(&mut self, t: i64) {
        if !self.is_recording() {
            self.close_away(t);
        }
        self.reconcile(t);
    }

    /// 判定为离开：离开区间的起点回溯到最后一次输入（但不早于打开区间的起点）。
    pub fn go_away(&mut self, last_input: i64, now: i64) -> bool {
        if !self.is_recording() || self.is_away() {
            return false;
        }
        let lo = self.open_since().unwrap_or(i64::MIN).min(now);
        let at = last_input.clamp(lo, now);
        self.away_since = Some(at);
        self.reconcile(at);
        true
    }

    /// 有输入了：如果之前是离开状态，结束离开区间并重新开始。返回是否刚刚回来。
    pub fn activity(&mut self, now: i64) -> bool {
        if !self.is_recording() || !self.is_away() {
            return false;
        }
        self.close_away(now);
        self.reconcile(now);
        true
    }

    fn close_away(&mut self, t: i64) {
        if let Some(s) = self.away_since.take() {
            self.push_presence(PresenceState::Away, s, t.max(s));
        }
    }

    fn reconcile(&mut self, t: i64) {
        let active = self.is_recording() && !self.is_away();
        if active {
            self.presence_start.get_or_insert(t);
        } else if let Some(s) = self.presence_start.take() {
            self.push_presence(PresenceState::Active, s, t);
        }
        let want = if active { self.fg_app } else { None };
        if self.current_app() != want {
            if let Some((app, s)) = self.focus.take() {
                self.push_focus(app, s, t);
            }
            self.focus = want.map(|a| (a, t));
        }
    }

    fn push_focus(&mut self, app_id: AppId, s: i64, e: i64) {
        if e > s {
            self.pending.focus.push(FocusSpan {
                app_id,
                start_ts: s,
                end_ts: e,
            });
        }
    }

    fn push_presence(&mut self, state: PresenceState, s: i64, e: i64) {
        if e > s {
            self.pending.presence.push(PresenceSpan {
                start_ts: s,
                end_ts: e,
                state,
            });
        }
    }

    pub fn push_event(&mut self, kind: SysEventKind, ts: i64) {
        self.pending.sys_events.push(SysEvent { ts, kind });
    }

    /// 落盘前：把打开着的区间在 `cut` 处切开（已结束的部分进待落盘），所有计数桶也推进去。
    pub fn prepare_flush(&mut self, cut: i64, now: i64) {
        if let Some((app, s)) = self.focus {
            let c = cut.min(now).max(s);
            if c > s {
                self.push_focus(app, s, c);
                self.focus = Some((app, c));
            }
        }
        if let Some(s) = self.presence_start {
            let c = cut.min(now).max(s);
            if c > s {
                self.push_presence(PresenceState::Active, s, c);
                self.presence_start = Some(c);
            }
        }
        self.counts.roll_all(&mut self.pending);
    }

    pub fn pending(&self) -> &FlushBatch {
        &self.pending
    }

    pub fn pending_len(&self) -> usize {
        let p = &self.pending;
        p.focus.len() + p.presence.len() + p.input.len() + p.key_hours.len() + p.shortcuts.len()
    }

    pub fn clear_pending(&mut self) {
        self.pending.clear();
    }

    // ------------------------------------------------------------ 键鼠

    pub fn add_key(&mut self, vk: u8, combo: Option<usize>, now: i64, tz: &dyn TimeZone) {
        if let Some(app) = self.current_app() {
            self.counts
                .add_key(&mut self.pending, app, vk, combo, now, tz);
        }
    }

    pub fn add_click(&mut self, b: Button, now: i64) {
        if let Some(app) = self.current_app() {
            self.counts.add_click(&mut self.pending, app, b, now);
        }
    }

    pub fn add_scroll(&mut self, ticks: i64, now: i64) {
        if let Some(app) = self.current_app() {
            self.counts.add_scroll(&mut self.pending, app, ticks, now);
        }
    }

    pub fn add_mouse_mm(&mut self, mm: f64, now: i64) {
        if let Some(app) = self.current_app() {
            self.counts.add_mouse_mm(&mut self.pending, app, mm, now);
        }
    }

    pub fn set_day_start(&mut self, ds: DayStart) {
        self.counts.set_day_start(&mut self.pending, ds);
    }

    pub fn invalidate_time(&mut self) {
        self.counts.invalidate_time(&mut self.pending);
    }

    /// 内存里还没落盘的数据（含进行中的前台区间，结束时间填 `now`）。
    pub fn live_delta(&self, now: i64) -> LiveDelta {
        let p = &self.pending;
        let mut d = LiveDelta {
            now,
            paused: self.paused,
            current_app: self.current_app(),
            focus: p.focus.clone(),
            input: p.input.clone(),
            key_hours: p.key_hours.clone(),
            shortcuts: p.shortcuts.clone(),
        };
        if let Some((app_id, s)) = self.focus
            && now > s
        {
            d.focus.push(FocusSpan {
                app_id,
                start_ts: s,
                end_ts: now,
            });
        }
        self.counts.append_live(&mut d);
        d
    }
}

#[cfg(test)]
#[path = "recorder_tests.rs"]
mod tests;
