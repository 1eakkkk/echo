//! 把 [`GamepadSummary`] 整理成手柄统计页的视图数据（纯函数，可单元测试）。

use std::collections::HashMap;

use echo_core::convert;
use echo_core::model::{AppId, GamepadButton};
use echo_core::stats::{GamepadSummary, heat_level};
use time::Date;

use super::layout::{self, LayoutPreset};
use crate::pages::keyboard::view::{HourView, Period, percent, range_label};

#[derive(Debug, Clone, PartialEq)]
pub struct ControlView {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub label: &'static str,
    pub level: i32,
    pub tip: String,
    pub round: bool,
    pub stick: bool,
    pub shoulder: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ZoneStatView {
    pub label: String,
    pub value: String,
    pub sub: String,
    pub level: i32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RankRowView {
    pub keycap: &'static str,
    pub name: &'static str,
    pub count: String,
    pub share: String,
    pub value: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AppRowView {
    pub name: String,
    pub count: String,
    pub detail: String,
    pub value: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StickView {
    pub distance: f32,
    pub decimals: i32,
    pub unit: &'static str,
    pub detail: String,
    pub line: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GamepadView {
    pub has_data: bool,
    pub range_label: String,
    pub total_buttons: i64,
    pub buttons_line: String,
    pub controls: Vec<ControlView>,
    pub left_zones: Vec<ZoneStatView>,
    pub right_zones: Vec<ZoneStatView>,
    pub top_button: String,
    pub ranked_buttons: Vec<RankRowView>,
    pub hours: Vec<HourView>,
    pub peak_hour: String,
    pub lstick: StickView,
    pub rstick: StickView,
    pub triggers: i64,
    pub triggers_detail: String,
    pub triggers_line: String,
    pub apps: Vec<AppRowView>,
}

fn distance(mm: i64) -> (f32, i32, &'static str) {
    let m = mm.max(0) as f64 / 1000.0;
    if m < 1000.0 {
        if m < 10.0 && mm > 0 {
            (m as f32, 1, "m")
        } else {
            (m.floor() as f32, 0, "m")
        }
    } else {
        ((m / 1000.0) as f32, 1, "km")
    }
}

fn retime(line: String, period: Period) -> String {
    match period {
        Period::Today => line,
        Period::Week => line.replacen("今天", "本周", 1),
        Period::Month => line.replacen("今天", "这个月", 1),
    }
}

fn hour_range(h: usize) -> String {
    format!("{h}:00–{}:00", h + 1)
}

pub fn build(
    period: Period,
    preset: LayoutPreset,
    today: Date,
    first: Date,
    last: Date,
    s: &GamepadSummary,
    app_names: &HashMap<AppId, String>,
) -> GamepadView {
    let mut by_button = [0i64; GamepadButton::COUNT];
    for b in &s.buttons {
        if let Some(slot) = by_button.get_mut(usize::from(b.button)) {
            *slot += b.count;
        }
    }
    let button_total: i64 = by_button.iter().sum();
    let max_btn = by_button.iter().copied().max().unwrap_or(0);
    let count_of = |b: GamepadButton| by_button[usize::from(b.code())];
    let label_of = |b: GamepadButton| {
        layout::find(b.code())
            .map(|d| d.label(preset))
            .unwrap_or_default()
    };

    let controls = layout::CONTROLS
        .iter()
        .map(|def| {
            let count = count_of(def.button);
            let share = if button_total > 0 {
                count as f64 / button_total as f64
            } else {
                0.0
            };
            let tip = match def.button {
                GamepadButton::LeftThumb if s.totals.lstick_mm > 0 => format!(
                    "{} · {} 次（{}）· 摇杆行程 {}",
                    def.name(preset),
                    convert::format_count(count),
                    percent(share),
                    convert::format_distance(s.totals.lstick_mm)
                ),
                GamepadButton::RightThumb if s.totals.rstick_mm > 0 => format!(
                    "{} · {} 次（{}）· 摇杆行程 {}",
                    def.name(preset),
                    convert::format_count(count),
                    percent(share),
                    convert::format_distance(s.totals.rstick_mm)
                ),
                _ => format!(
                    "{} · {} 次 · {}",
                    def.name(preset),
                    convert::format_count(count),
                    percent(share)
                ),
            };
            ControlView {
                x: def.x,
                y: def.y,
                w: def.w,
                h: def.h,
                label: def.label(preset),
                level: i32::from(heat_level(count, max_btn)),
                tip,
                round: def.round,
                stick: def.stick,
                shoulder: def.shoulder,
            }
        })
        .collect();

    let lt_count = count_of(GamepadButton::LeftTrigger);
    let lb_count = count_of(GamepadButton::LeftShoulder);
    let ls_clicks = count_of(GamepadButton::LeftThumb);
    let dpad_count = count_of(GamepadButton::DpadUp)
        + count_of(GamepadButton::DpadDown)
        + count_of(GamepadButton::DpadLeft)
        + count_of(GamepadButton::DpadRight);
    let dpad_max = [
        GamepadButton::DpadUp,
        GamepadButton::DpadDown,
        GamepadButton::DpadLeft,
        GamepadButton::DpadRight,
    ]
    .into_iter()
    .map(count_of)
    .max()
    .unwrap_or(0);

    let rt_count = count_of(GamepadButton::RightTrigger);
    let rb_count = count_of(GamepadButton::RightShoulder);
    let rs_clicks = count_of(GamepadButton::RightThumb);
    let face_count = count_of(GamepadButton::South)
        + count_of(GamepadButton::East)
        + count_of(GamepadButton::West)
        + count_of(GamepadButton::North);
    let face_max = [
        GamepadButton::South,
        GamepadButton::East,
        GamepadButton::West,
        GamepadButton::North,
    ]
    .into_iter()
    .map(count_of)
    .max()
    .unwrap_or(0);
    let face_group_label = match preset {
        LayoutPreset::Xbox | LayoutPreset::Switch => "动作键 ABXY",
        LayoutPreset::PlayStation => "动作键 △○×□",
    };

    let share_text = |n: i64| {
        if n > 0 && button_total > 0 {
            percent(n as f64 / button_total as f64)
        } else {
            String::new()
        }
    };

    let left_zones = vec![
        ZoneStatView {
            label: format!("左扳机 {}", label_of(GamepadButton::LeftTrigger)),
            value: format!("{} 次", convert::format_count(lt_count)),
            sub: share_text(lt_count),
            level: i32::from(heat_level(lt_count, max_btn)),
        },
        ZoneStatView {
            label: format!("左肩键 {}", label_of(GamepadButton::LeftShoulder)),
            value: format!("{} 次", convert::format_count(lb_count)),
            sub: share_text(lb_count),
            level: i32::from(heat_level(lb_count, max_btn)),
        },
        ZoneStatView {
            label: format!("左摇杆 {}", label_of(GamepadButton::LeftThumb)),
            value: convert::format_distance(s.totals.lstick_mm),
            sub: format!("按下 {} 次", convert::format_count(ls_clicks)),
            level: i32::from(heat_level(ls_clicks, max_btn)),
        },
        ZoneStatView {
            label: "十字键".to_string(),
            value: format!("{} 次", convert::format_count(dpad_count)),
            sub: share_text(dpad_count),
            level: i32::from(heat_level(dpad_max, max_btn)),
        },
    ];

    let right_zones = vec![
        ZoneStatView {
            label: format!("右扳机 {}", label_of(GamepadButton::RightTrigger)),
            value: format!("{} 次", convert::format_count(rt_count)),
            sub: share_text(rt_count),
            level: i32::from(heat_level(rt_count, max_btn)),
        },
        ZoneStatView {
            label: format!("右肩键 {}", label_of(GamepadButton::RightShoulder)),
            value: format!("{} 次", convert::format_count(rb_count)),
            sub: share_text(rb_count),
            level: i32::from(heat_level(rb_count, max_btn)),
        },
        ZoneStatView {
            label: face_group_label.to_string(),
            value: format!("{} 次", convert::format_count(face_count)),
            sub: share_text(face_count),
            level: i32::from(heat_level(face_max, max_btn)),
        },
        ZoneStatView {
            label: format!("右摇杆 {}", label_of(GamepadButton::RightThumb)),
            value: convert::format_distance(s.totals.rstick_mm),
            sub: format!("按下 {} 次", convert::format_count(rs_clicks)),
            level: i32::from(heat_level(rs_clicks, max_btn)),
        },
    ];

    let mut ranked: Vec<(&layout::ControlDef, i64)> = layout::CONTROLS
        .iter()
        .map(|def| (def, count_of(def.button)))
        .filter(|(_, c)| *c > 0)
        .collect();
    ranked.sort_by(|a, b| {
        b.1.cmp(&a.1)
            .then(a.0.button.code().cmp(&b.0.button.code()))
    });

    let top_button = ranked
        .first()
        .map(|(def, c)| {
            format!(
                "最常按 {} · {}",
                def.name(preset),
                percent(*c as f64 / button_total.max(1) as f64)
            )
        })
        .unwrap_or_default();

    let rank_max = ranked.first().map_or(1, |(_, c)| (*c).max(1));
    let ranked_buttons = ranked
        .iter()
        .map(|(def, c)| RankRowView {
            keycap: def.label(preset),
            name: def.role,
            count: convert::format_count(*c),
            share: percent(*c as f64 / button_total.max(1) as f64),
            value: (*c as f64 / rank_max as f64) as f32,
        })
        .collect();

    let hour_max = s.hourly.iter().copied().max().unwrap_or(0);
    let hours = s
        .hourly
        .iter()
        .enumerate()
        .map(|(h, &n)| HourView {
            value: if hour_max > 0 {
                (n as f64 / hour_max as f64) as f32
            } else {
                0.0
            },
            tip: format!("{} · {} 次", hour_range(h), convert::format_count(n)),
        })
        .collect();
    let peak_hour = if hour_max > 0 {
        let h = s.hourly.iter().position(|&n| n == hour_max).unwrap_or(0);
        format!("最忙 {}", hour_range(h))
    } else {
        String::new()
    };

    let (l_dist, l_dec, l_unit) = distance(s.totals.lstick_mm);
    let (r_dist, r_dec, r_unit) = distance(s.totals.rstick_mm);
    let ls_label = label_of(GamepadButton::LeftThumb);
    let rs_label = label_of(GamepadButton::RightThumb);
    let lt_label = label_of(GamepadButton::LeftTrigger);
    let rt_label = label_of(GamepadButton::RightTrigger);

    let lstick = StickView {
        distance: l_dist,
        decimals: l_dec,
        unit: l_unit,
        detail: format!("按下 {ls_label} {} 次", convert::format_count(ls_clicks)),
        line: retime(
            convert::pick_gamepad_stick(s.totals.lstick_mm, today),
            period,
        ),
    };
    let rstick = StickView {
        distance: r_dist,
        decimals: r_dec,
        unit: r_unit,
        detail: format!("按下 {rs_label} {} 次", convert::format_count(rs_clicks)),
        line: retime(
            convert::pick_gamepad_stick(s.totals.rstick_mm, today),
            period,
        ),
    };

    let triggers = s.totals.triggers();
    let triggers_detail = format!(
        "{lt_label} {} · {rt_label} {}",
        convert::format_count(s.totals.lt_pulls),
        convert::format_count(s.totals.rt_pulls)
    );
    let triggers_line = retime(convert::pick_gamepad_triggers(triggers, today), period);

    let app_max = s.apps.first().map_or(1, |a| a.counts.buttons.max(1));
    let apps = s
        .apps
        .iter()
        .filter(|a| !a.counts.is_zero())
        .take(5)
        .map(|a| {
            let name = app_names
                .get(&a.app_id)
                .cloned()
                .unwrap_or_else(|| format!("应用 #{}", a.app_id));
            AppRowView {
                name,
                count: format!("{} 次", convert::format_count(a.counts.buttons)),
                detail: format!("摇杆 {}", convert::format_distance(a.counts.stick_mm())),
                value: if a.counts.buttons > 0 {
                    (a.counts.buttons as f64 / app_max as f64) as f32
                } else {
                    0.0
                },
            }
        })
        .collect();

    let total_buttons = s.totals.buttons.max(button_total);
    GamepadView {
        has_data: total_buttons > 0
            || s.totals.lstick_mm > 0
            || s.totals.rstick_mm > 0
            || triggers > 0,
        range_label: range_label(period, first, last),
        total_buttons,
        buttons_line: retime(convert::pick_gamepad_buttons(total_buttons, today), period),
        controls,
        left_zones,
        right_zones,
        top_button,
        ranked_buttons,
        hours,
        peak_hour,
        lstick,
        rstick,
        triggers,
        triggers_detail,
        triggers_line,
        apps,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use echo_core::model::{GamepadCounts, TimeRange};
    use echo_core::stats::{GamepadAppUsage, GamepadButtonHeat};
    use time::macros::date;

    #[test]
    fn preset_switches_labels_and_builds_ranked_rows() {
        let mut hourly = [0; 24];
        hourly[21] = 120;
        let summary = GamepadSummary {
            range: TimeRange::new(0, 86_400),
            totals: GamepadCounts {
                buttons: 120,
                lstick_mm: 2400,
                rstick_mm: 800,
                lt_pulls: 10,
                rt_pulls: 30,
            },
            buttons: vec![
                GamepadButtonHeat {
                    button: GamepadButton::South.code(),
                    count: 80,
                    share: 80.0 / 120.0,
                    level: 4,
                },
                GamepadButtonHeat {
                    button: GamepadButton::RightTrigger.code(),
                    count: 30,
                    share: 30.0 / 120.0,
                    level: 2,
                },
                GamepadButtonHeat {
                    button: GamepadButton::LeftTrigger.code(),
                    count: 10,
                    share: 10.0 / 120.0,
                    level: 1,
                },
            ],
            hourly,
            apps: vec![GamepadAppUsage {
                app_id: 7,
                counts: GamepadCounts {
                    buttons: 120,
                    lstick_mm: 2400,
                    rstick_mm: 800,
                    lt_pulls: 10,
                    rt_pulls: 30,
                },
            }],
        };
        let names = HashMap::from([(7, "原神".to_string())]);
        let d = date!(2026 - 12 - 28);

        let xbox = build(Period::Today, LayoutPreset::Xbox, d, d, d, &summary, &names);
        assert!(xbox.has_data);
        assert_eq!(xbox.total_buttons, 120);
        assert!(xbox.top_button.contains("A 键"));
        assert_eq!(xbox.ranked_buttons[0].keycap, "A");
        assert_eq!(xbox.ranked_buttons[0].name, "动作键 · 下");
        assert_eq!(xbox.left_zones.len(), 4);
        assert_eq!(xbox.right_zones.len(), 4);
        assert_eq!(xbox.peak_hour, "最忙 21:00–22:00");
        assert_eq!(xbox.triggers_detail, "LT 10 · RT 30");
        assert_eq!(xbox.apps[0].name, "原神");

        let ps = build(
            Period::Today,
            LayoutPreset::PlayStation,
            d,
            d,
            d,
            &summary,
            &names,
        );
        assert!(ps.top_button.contains("× 键"));
        assert_eq!(ps.ranked_buttons[0].keycap, "×");
        assert_eq!(ps.triggers_detail, "L2 10 · R2 30");

        let sw = build(
            Period::Today,
            LayoutPreset::Switch,
            d,
            d,
            d,
            &summary,
            &names,
        );
        assert!(sw.top_button.contains("B 键"));
        assert_eq!(sw.ranked_buttons[0].keycap, "B");
        assert_eq!(sw.triggers_detail, "ZL 10 · ZR 30");
    }
}
