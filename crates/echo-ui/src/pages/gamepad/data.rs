//! 手柄统计页的后台查询线程：查只读数据库并合并 daemon 内存中尚未落盘的增量。

use std::collections::HashMap;

use echo_core::daytime::{self, ConfiguredTz, DayStart, TimeZone};
use echo_core::ipc::LiveDelta;
use echo_core::model::{AppId, GamepadCounts, TimeRange};
use echo_core::stats::{self, GamepadAppUsage, GamepadSummary, to_button_heat};
use echo_core::{Db, app_display};
use time::Date;

use super::layout::LayoutPreset;
use super::view::{self, GamepadView};
use crate::clock::now_unix;
use crate::ipc_client;
use crate::pages::keyboard::data::period_days;
use crate::pages::keyboard::view::Period;
use crate::pages::live::Stored;

pub struct Job {
    pub anchor: Option<Date>,
    pub periodic: bool,
    pub period: Period,
    pub preset: LayoutPreset,
    pub day_start: DayStart,
    pub tz: ConfiguredTz,
    pub pipe_name: String,
}

pub struct Output {
    pub past: bool,
    pub defer: bool,
    pub period: Period,
    pub preset: LayoutPreset,
    pub view: GamepadView,
}

#[derive(Default)]
pub struct Worker {
    db: Option<Db>,
    stored: Option<Stored<GamepadSummary>>,
}

fn empty_summary(range: TimeRange) -> GamepadSummary {
    GamepadSummary {
        range,
        totals: GamepadCounts::default(),
        buttons: Vec::new(),
        hourly: [0; 24],
        apps: Vec::new(),
    }
}

/// 把 daemon 内存中尚未落盘的手柄计数合并进汇总。
pub fn merge_delta(s: &mut GamepadSummary, d: &LiveDelta, tz: &dyn TimeZone) {
    let range = s.range;
    let delta_totals = d.gamepad_in(range);
    s.totals.add(&delta_totals);

    let mut apps_dirty = false;
    for m in d
        .gamepad_input
        .iter()
        .filter(|m| range.contains(m.minute_ts) && !m.counts.is_zero())
    {
        apps_dirty = true;
        match s.apps.iter_mut().find(|a| a.app_id == m.app_id) {
            Some(row) => row.counts.add(&m.counts),
            None => s.apps.push(GamepadAppUsage {
                app_id: m.app_id,
                counts: m.counts,
            }),
        }
    }
    if apps_dirty {
        s.apps.sort_by(|a, b| {
            b.counts
                .buttons
                .cmp(&a.counts.buttons)
                .then(b.counts.stick_mm().cmp(&a.counts.stick_mm()))
                .then(a.app_id.cmp(&b.app_id))
        });
    }

    let in_range: Vec<_> = d
        .gamepad_button_hours
        .iter()
        .filter(|b| range.contains(b.hour_ts) && b.count > 0)
        .collect();
    if !in_range.is_empty() {
        let mut counts: HashMap<u8, i64> = s.buttons.iter().map(|b| (b.button, b.count)).collect();
        for b in &in_range {
            *counts.entry(b.button).or_default() += b.count;
            s.hourly[usize::from(daytime::local_hour(b.hour_ts, tz))] += b.count;
        }
        let mut list: Vec<(u8, i64)> = counts.into_iter().collect();
        list.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        s.buttons = to_button_heat(&list);
    }
}

impl Worker {
    fn db(&mut self) -> Option<&Db> {
        if self.db.is_none() {
            let path = echo_core::paths::db_path().ok().filter(|p| p.exists())?;
            match Db::open_readonly(&path) {
                Ok(db) => self.db = Some(db),
                Err(e) => {
                    echo_core::log_warn!("手柄统计：打开数据库失败：{e}");
                    return None;
                }
            }
        }
        self.db.as_ref()
    }

    pub fn run(&mut self, job: &Job) -> Output {
        let tz = job.tz;
        let start = job.day_start;

        let mut stored = self.stored.take();
        let db = self.db();
        let (snapshot, daemon_running, delta) = ipc_client::live_snapshot(db, &job.pipe_name);
        let now = delta.as_ref().map_or_else(now_unix, |d| {
            if crate::clock::simulated() {
                now_unix()
            } else {
                d.now.max(now_unix())
            }
        });
        let today = daytime::logical_day(now, start, &tz);
        let (first, last) = period_days(job.period, job.anchor.unwrap_or(today));

        let range = TimeRange::from(daytime::days_range(first, last, start, &tz));
        let queried = db.and_then(|db| {
            Stored::read(&mut stored, db, range, || {
                stats::gamepad_summary(db.conn(), first, last, start, &tz)
            })
            .map_err(|e| echo_core::log_warn!("手柄统计：查询失败：{e}"))
            .ok()
        });
        let rules = db
            .and_then(|db| app_display::DisplayRules::read(db.conn()).ok())
            .unwrap_or_default();
        let app_names: HashMap<AppId, String> = db
            .map(|db| {
                db.apps()
                    .unwrap_or_default()
                    .into_iter()
                    .map(|a| (a.id, rules.label(&a).to_string()))
                    .collect()
            })
            .unwrap_or_default();

        let defer = job.periodic
            && ((daemon_running && delta.is_none())
                || (db.is_some() && (snapshot.is_none() || queried.is_none())));
        drop(snapshot);
        self.stored = stored;

        let mut summary = queried.unwrap_or_else(|| empty_summary(range));
        if let Some(d) = &delta {
            merge_delta(&mut summary, d, &tz);
        }
        // 按应用展示规则把成员应用并入主应用
        if !summary.apps.is_empty() {
            let mut merged: HashMap<AppId, GamepadCounts> = HashMap::new();
            for row in &summary.apps {
                merged
                    .entry(rules.primary(row.app_id))
                    .or_default()
                    .add(&row.counts);
            }
            summary.apps = merged
                .into_iter()
                .map(|(app_id, counts)| GamepadAppUsage { app_id, counts })
                .collect();
            summary.apps.sort_by(|a, b| {
                b.counts
                    .buttons
                    .cmp(&a.counts.buttons)
                    .then(b.counts.stick_mm().cmp(&a.counts.stick_mm()))
                    .then(a.app_id.cmp(&b.app_id))
            });
        }

        let mut view = view::build(
            job.period, job.preset, today, first, last, &summary, &app_names,
        );
        let past = last < today;
        if past {
            view.range_label = if first == last {
                first.to_string()
            } else {
                format!("{first} – {last}")
            };
            for text in [
                &mut view.buttons_line,
                &mut view.lstick.line,
                &mut view.rstick.line,
                &mut view.triggers_line,
            ] {
                *text = text
                    .replace("今天", "这天")
                    .replace("本周", "这周")
                    .replace("这个月", "该月");
            }
        }

        Output {
            past,
            defer,
            period: job.period,
            preset: job.preset,
            view,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use echo_core::daytime::FixedOffset;
    use echo_core::model::{
        FlushBatch, GamepadButton, GamepadButtonHourCount, GamepadCounts, GamepadMinute, NewApp,
    };
    use time::macros::date;

    #[test]
    fn cached_gamepad_counts_merge_live_delta_once() {
        let path =
            std::env::temp_dir().join(format!("echo-live-gamepad-{}.db", std::process::id()));
        let mut writer = Db::open(&path).unwrap();
        let app_id = writer
            .ensure_app(
                &NewApp {
                    exe_path: r"C:\Games\Demo.exe".into(),
                    exe_name: "Demo.exe".into(),
                    display_name: Some("Demo Game".into()),
                    icon: None,
                },
                0,
            )
            .unwrap();
        let reader = Db::open_readonly(&path).unwrap();
        let batch = FlushBatch {
            gamepad_input: vec![GamepadMinute {
                minute_ts: 36_000,
                app_id,
                counts: GamepadCounts {
                    buttons: 12,
                    lstick_mm: 300,
                    rstick_mm: 150,
                    lt_pulls: 2,
                    rt_pulls: 4,
                },
            }],
            gamepad_button_hours: vec![GamepadButtonHourCount {
                hour_ts: 36_000,
                button: GamepadButton::South.code(),
                count: 12,
            }],
            ..Default::default()
        };
        let live = LiveDelta {
            gamepad_input: batch.gamepad_input.clone(),
            gamepad_button_hours: batch.gamepad_button_hours.clone(),
            ..Default::default()
        };
        let day = date!(1970 - 01 - 01);
        let start = DayStart { hour: 0, minute: 0 };
        let tz = FixedOffset(0);
        let range = TimeRange::from(daytime::day_range(day, start, &tz));
        let mut stored = None;
        let mut read = |delta: &LiveDelta| {
            let (_tx, _) = reader.snapshot_with(|| ()).unwrap();
            let mut summary = Stored::read(&mut stored, &reader, range, || {
                stats::gamepad_summary(reader.conn(), day, day, start, &tz)
            })
            .unwrap();
            merge_delta(&mut summary, delta, &tz);
            summary
        };
        let initial = read(&live);
        assert_eq!(initial.totals.buttons, 12);
        assert_eq!(initial.hourly[10], 12);
        assert_eq!(initial.apps[0].app_id, app_id);
        writer.write_batch(&batch).unwrap();
        assert_eq!(read(&LiveDelta::default()), initial);
        assert_eq!(read(&live).totals.buttons, 24);
        drop(reader);
        drop(writer);
        std::fs::remove_file(path).unwrap();
    }
}
