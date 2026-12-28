//! 键鼠计数的内存累加：分钟 × 应用、小时 × 键码、逻辑日 × 白名单快捷键。
//!
//! 热路径（WM_INPUT）只做数组加法；跨分钟 / 小时 / 天时才把旧桶推进待落盘的 [`FlushBatch`]
//! （它的 Vec 预留了容量，落盘后 `clear()` 保留容量，平时不分配）。

use echo_core::daytime::{self, DayStart, TimeZone};
use echo_core::ipc::LiveDelta;
use echo_core::model::{
    AppId, FlushBatch, GamepadButton, GamepadButtonHourCount, GamepadCounts, GamepadMinute,
    InputCounts, InputMinute, KeyHourCount, ShortcutCount,
};

use echo_core::shortcuts::Shortcut;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
    Middle,
}

struct MinuteBucket {
    minute_ts: i64,
    app_id: AppId,
    counts: InputCounts,
    /// 本桶的鼠标移动（毫米，带小数）
    mm: f64,
}

struct GamepadBucket {
    minute_ts: i64,
    app_id: AppId,
    counts: GamepadCounts,
    lstick_mm: f64,
    rstick_mm: f64,
}

pub struct Counts {
    bucket: Option<MinuteBucket>,
    /// 取整后剩下的不足 1 毫米，带到下一个桶
    mm_carry: f64,
    keys: [u32; 256],
    hour: (i64, i64),
    shortcuts: Vec<(Shortcut, u32)>,
    day: (i64, i64),
    day_key: String,
    day_start: DayStart,
    gp_bucket: Option<GamepadBucket>,
    lstick_carry: f64,
    rstick_carry: f64,
    gp_buttons: [u32; GamepadButton::COUNT],
    gp_hour: (i64, i64),
}

impl Counts {
    pub fn new(day_start: DayStart) -> Self {
        Counts {
            bucket: None,
            mm_carry: 0.0,
            keys: [0; 256],
            hour: (0, 0),
            shortcuts: Vec::new(),
            day: (0, 0),
            day_key: String::new(),
            day_start,
            gp_bucket: None,
            lstick_carry: 0.0,
            rstick_carry: 0.0,
            gp_buttons: [0; GamepadButton::COUNT],
            gp_hour: (0, 0),
        }
    }

    /// 必须按旧名称结算后才能替换名单，包括尚未成功落盘的增量。
    pub fn set_shortcuts(&mut self, out: &mut FlushBatch, names: &[String]) {
        self.roll_shortcuts(out);
        self.shortcuts = names
            .iter()
            .filter_map(|name| Shortcut::parse(name))
            .map(|sc| (sc, 0))
            .collect();
    }

    pub fn add_key(
        &mut self,
        out: &mut FlushBatch,
        app: AppId,
        vk: u8,
        mods: u8,
        now: i64,
        tz: &dyn TimeZone,
    ) {
        self.bucket(out, app, now).counts.keys += 1;
        if !(self.hour.0 <= now && now < self.hour.1) {
            self.roll_keys(out);
            let s = daytime::local_hour_floor(now, tz);
            self.hour = (s, s + 3600);
        }
        self.keys[vk as usize] += 1;
        if mods != 0
            && let Some(i) = self
                .shortcuts
                .iter()
                .position(|(sc, _)| sc.mods == mods && sc.vk == vk)
        {
            if !(self.day.0 <= now && now < self.day.1) {
                self.roll_shortcuts(out);
                let d = daytime::logical_day(now, self.day_start, tz);
                self.day = daytime::day_range(d, self.day_start, tz);
                self.day_key = daytime::day_key(d);
            }
            self.shortcuts[i].1 += 1;
        }
    }

    pub fn add_click(&mut self, out: &mut FlushBatch, app: AppId, b: Button, now: i64) {
        let c = &mut self.bucket(out, app, now).counts;
        match b {
            Button::Left => c.lclick += 1,
            Button::Right => c.rclick += 1,
            Button::Middle => c.mclick += 1,
        }
    }

    pub fn add_scroll(&mut self, out: &mut FlushBatch, app: AppId, ticks: i64, now: i64) {
        self.bucket(out, app, now).counts.scroll += ticks;
    }

    pub fn add_mouse_mm(&mut self, out: &mut FlushBatch, app: AppId, mm: f64, now: i64) {
        self.bucket(out, app, now).mm += mm;
    }

    pub fn add_gamepad_button(
        &mut self,
        out: &mut FlushBatch,
        app: AppId,
        button: GamepadButton,
        now: i64,
        tz: &dyn TimeZone,
    ) {
        let c = &mut self.gp_bucket(out, app, now).counts;
        c.buttons += 1;
        match button {
            GamepadButton::LeftTrigger => c.lt_pulls += 1,
            GamepadButton::RightTrigger => c.rt_pulls += 1,
            _ => {}
        }
        if !(self.gp_hour.0 <= now && now < self.gp_hour.1) {
            self.roll_gp_buttons(out);
            let s = daytime::local_hour_floor(now, tz);
            self.gp_hour = (s, s + 3600);
        }
        self.gp_buttons[usize::from(button.code())] += 1;
    }

    pub fn add_gamepad_stick_mm(
        &mut self,
        out: &mut FlushBatch,
        app: AppId,
        left_mm: f64,
        right_mm: f64,
        now: i64,
    ) {
        let b = self.gp_bucket(out, app, now);
        b.lstick_mm += left_mm;
        b.rstick_mm += right_mm;
    }

    fn gp_bucket(&mut self, out: &mut FlushBatch, app: AppId, now: i64) -> &mut GamepadBucket {
        let m = daytime::minute_floor(now);
        if !matches!(&self.gp_bucket, Some(b) if b.minute_ts == m && b.app_id == app) {
            self.roll_gp_bucket(out);
        }
        self.gp_bucket.get_or_insert(GamepadBucket {
            minute_ts: m,
            app_id: app,
            counts: GamepadCounts::default(),
            lstick_mm: 0.0,
            rstick_mm: 0.0,
        })
    }

    fn roll_gp_bucket(&mut self, out: &mut FlushBatch) {
        if let Some(b) = self.gp_bucket.take() {
            let mut counts = b.counts;
            let lt = b.lstick_mm + self.lstick_carry;
            let lw = lt.floor();
            self.lstick_carry = lt - lw;
            counts.lstick_mm += lw as i64;
            let rt = b.rstick_mm + self.rstick_carry;
            let rw = rt.floor();
            self.rstick_carry = rt - rw;
            counts.rstick_mm += rw as i64;
            if !counts.is_zero() {
                out.gamepad_input.push(GamepadMinute {
                    minute_ts: b.minute_ts,
                    app_id: b.app_id,
                    counts,
                });
            }
        }
    }

    fn roll_gp_buttons(&mut self, out: &mut FlushBatch) {
        for (btn, c) in self.gp_buttons.iter_mut().enumerate() {
            if *c > 0 {
                out.gamepad_button_hours.push(GamepadButtonHourCount {
                    hour_ts: self.gp_hour.0,
                    button: btn as u8,
                    count: *c as i64,
                });
                *c = 0;
            }
        }
    }

    fn bucket(&mut self, out: &mut FlushBatch, app: AppId, now: i64) -> &mut MinuteBucket {
        let m = daytime::minute_floor(now);
        if !matches!(&self.bucket, Some(b) if b.minute_ts == m && b.app_id == app) {
            self.roll_bucket(out);
        }
        self.bucket.get_or_insert(MinuteBucket {
            minute_ts: m,
            app_id: app,
            counts: InputCounts::default(),
            mm: 0.0,
        })
    }

    fn roll_bucket(&mut self, out: &mut FlushBatch) {
        if let Some(b) = self.bucket.take() {
            let mut counts = b.counts;
            let total = b.mm + self.mm_carry;
            let whole = total.floor();
            self.mm_carry = total - whole;
            counts.mouse_mm += whole as i64;
            if !counts.is_zero() {
                out.input.push(InputMinute {
                    minute_ts: b.minute_ts,
                    app_id: b.app_id,
                    counts,
                });
            }
        }
    }

    fn roll_keys(&mut self, out: &mut FlushBatch) {
        for (vk, c) in self.keys.iter_mut().enumerate() {
            if *c > 0 {
                out.key_hours.push(KeyHourCount {
                    hour_ts: self.hour.0,
                    vk: vk as u16,
                    count: *c as i64,
                });
                *c = 0;
            }
        }
    }

    fn roll_shortcuts(&mut self, out: &mut FlushBatch) {
        for (sc, c) in &mut self.shortcuts {
            if *c > 0 {
                out.shortcuts.push(ShortcutCount {
                    day: self.day_key.clone(),
                    combo: sc.name.clone(),
                    count: *c as i64,
                });
                *c = 0;
            }
        }
    }

    /// 落盘前把所有桶推进 `out`（桶边界保留，下次继续累加，写入时 UPSERT 合并）。
    pub fn roll_all(&mut self, out: &mut FlushBatch) {
        self.roll_bucket(out);
        self.roll_keys(out);
        self.roll_shortcuts(out);
        self.roll_gp_bucket(out);
        self.roll_gp_buttons(out);
    }

    /// 一天起点改了：旧的快捷键计数按旧逻辑日结算，下次按新起点重新划分。
    pub fn set_day_start(&mut self, out: &mut FlushBatch, ds: DayStart) {
        if ds != self.day_start {
            self.roll_shortcuts(out);
            self.day = (0, 0);
            self.day_start = ds;
        }
    }

    /// 系统时间或时区变了：重新计算小时 / 天边界。
    pub fn invalidate_time(&mut self, out: &mut FlushBatch) {
        self.roll_keys(out);
        self.roll_shortcuts(out);
        self.roll_gp_buttons(out);
        self.hour = (0, 0);
        self.gp_hour = (0, 0);
        self.day = (0, 0);
    }

    /// 丢掉所有还没推进待落盘的计数（删除全部数据后用）。时间边界保留。
    pub fn reset(&mut self) {
        self.bucket = None;
        self.mm_carry = 0.0;
        self.keys = [0; 256];
        for (_, count) in &mut self.shortcuts {
            *count = 0;
        }
        self.gp_bucket = None;
        self.lstick_carry = 0.0;
        self.rstick_carry = 0.0;
        self.gp_buttons = [0; GamepadButton::COUNT];
    }

    /// 当前分钟桶属于哪个应用。
    pub fn app_ids(&self) -> [Option<AppId>; 2] {
        [
            self.bucket.as_ref().map(|b| b.app_id),
            self.gp_bucket.as_ref().map(|b| b.app_id),
        ]
    }

    /// 分钟桶的 app_id 失效时换成新的（`None` 丢掉这个桶）。
    pub fn remap_app(&mut self, old: AppId, new: Option<AppId>) {
        match (self.bucket.as_mut(), new) {
            (Some(b), Some(n)) if b.app_id == old => b.app_id = n,
            (Some(b), None) if b.app_id == old => self.bucket = None,
            _ => {}
        }
        match (self.gp_bucket.as_mut(), new) {
            (Some(b), Some(n)) if b.app_id == old => b.app_id = n,
            (Some(b), None) if b.app_id == old => self.gp_bucket = None,
            _ => {}
        }
    }

    /// 把还在桶里的计数追加进实时增量（不改变状态）。
    pub fn append_live(&self, d: &mut LiveDelta) {
        if let Some(b) = &self.bucket {
            let mut counts = b.counts;
            counts.mouse_mm += (b.mm + self.mm_carry).floor() as i64;
            if !counts.is_zero() {
                d.input.push(InputMinute {
                    minute_ts: b.minute_ts,
                    app_id: b.app_id,
                    counts,
                });
            }
        }
        for (vk, &c) in self.keys.iter().enumerate().filter(|(_, c)| **c > 0) {
            d.key_hours.push(KeyHourCount {
                hour_ts: self.hour.0,
                vk: vk as u16,
                count: c as i64,
            });
        }
        for (sc, c) in self.shortcuts.iter().filter(|(_, c)| *c > 0) {
            d.shortcuts.push(ShortcutCount {
                day: self.day_key.clone(),
                combo: sc.name.clone(),
                count: *c as i64,
            });
        }
        if let Some(b) = &self.gp_bucket {
            let mut counts = b.counts;
            counts.lstick_mm += (b.lstick_mm + self.lstick_carry).floor() as i64;
            counts.rstick_mm += (b.rstick_mm + self.rstick_carry).floor() as i64;
            if !counts.is_zero() {
                d.gamepad_input.push(GamepadMinute {
                    minute_ts: b.minute_ts,
                    app_id: b.app_id,
                    counts,
                });
            }
        }
        for (btn, &c) in self.gp_buttons.iter().enumerate().filter(|(_, c)| **c > 0) {
            d.gamepad_button_hours.push(GamepadButtonHourCount {
                hour_ts: self.gp_hour.0,
                button: btn as u8,
                count: c as i64,
            });
        }
    }
}
