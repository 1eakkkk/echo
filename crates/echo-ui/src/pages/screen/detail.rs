//! 单个应用详情（同页二级视图）：基础时长属性、键鼠输入、按键热力图、每日柱、24 小时分布。

use std::collections::HashMap;

use echo_core::config::KeyboardLayout;
use echo_core::convert::{self, format_duration};
use echo_core::daytime::{DayStart, TimeZone};
use echo_core::model::{AppId, FocusSpan, InputCounts, TimeRange};
use echo_core::stats::app_detail;
use time::Date;

use super::charts::{SimpleBar, short_duration};
use super::period::{Mode, month_day, weekday_name};
use super::view::{app_name, clock, hours_from_start, percent};
use crate::pages::input_stats::{self, Period as InputPeriod};
use crate::pages::keyboard::view::{self as keyboard_view, KeyView};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct DetailView {
    pub app_id: AppId,
    pub name: String,
    pub total: String,
    pub share: String,
    pub first_seen: String,
    pub first_seen_sub: String,
    pub longest: String,
    pub longest_sub: String,
    pub daily_title: String,
    pub daily: Vec<SimpleBar>,
    pub hourly: Vec<SimpleBar>,
    pub has_input: bool,
    pub keys_count: i64,
    pub keys_line: String,
    pub clicks: i64,
    pub clicks_detail: String,
    pub clicks_line: String,
    pub scroll: i64,
    pub scroll_line: String,
    pub distance: f32,
    pub distance_decimals: i32,
    pub distance_unit: &'static str,
    pub distance_line: String,
    pub has_key_heatmap: bool,
    pub key_heatmap_note: String,
    pub board_width: f32,
    pub board_width_compact: f32,
    pub board_height: f32,
    pub collapsible_numpad: bool,
    pub key_heatmap: Vec<KeyView>,
    pub top_key: String,
    pub unmapped_note: String,
    pub has_data: bool,
}

pub struct DetailInputs<'a> {
    pub app_id: AppId,
    /// 当前期间的视图模式（日视图的每日柱改看所在那一周）
    pub mode: Mode,
    /// 当前期间的最后一天（用于判断是否为历史期间）
    pub last: Date,
    pub today: Date,
    pub day_start: DayStart,
    pub tz: &'a dyn TimeZone,
    /// 期间内所有应用的区间（找连续专注时要知道中间有没有切走）
    pub spans: &'a [FocusSpan],
    /// 期间内所有应用的总秒数
    pub period_total: i64,
    /// 每日柱：（日期，这个应用当天的秒数）
    pub daily: &'a [(Date, i64)],
    pub first_seen: Option<i64>,
    pub names: &'a HashMap<AppId, String>,
    pub layout: KeyboardLayout,
    pub input: InputCounts,
    pub key_counts: &'a [(u16, i64)],
}

fn detail_line(line: String, mode: Mode, past: bool) -> String {
    let period = match mode {
        Mode::Day => InputPeriod::Today,
        Mode::Week => InputPeriod::Week,
        Mode::Month => InputPeriod::Month,
    };
    let text = input_stats::retime(line, period);
    if past {
        text.replace("今天", "这天")
            .replace("本周", "这周")
            .replace("这个月", "该月")
    } else {
        text
    }
}

pub fn build(i: &DetailInputs) -> DetailView {
    let mine: Vec<FocusSpan> = i
        .spans
        .iter()
        .filter(|s| s.app_id == i.app_id)
        .copied()
        .collect();
    let total: i64 = mine.iter().map(|s| s.end_ts - s.start_ts).sum();
    let share = if i.period_total > 0 {
        total as f64 / i.period_total as f64
    } else {
        0.0
    };

    let (first_seen, first_seen_sub) = match i.first_seen {
        Some(ts) => {
            let d = echo_core::daytime::logical_day(ts, i.day_start, i.tz);
            let days = echo_core::daytime::days_diff(d, i.today).max(0);
            (
                month_day(d, i.today.year()),
                if days == 0 {
                    "今天第一次见到".to_string()
                } else {
                    format!("已经认识 {days} 天")
                },
            )
        }
        None => ("—".to_string(), String::new()),
    };

    let streak =
        app_detail::longest_streak(i.spans, Some(i.app_id), app_detail::FOCUS_STREAK_GAP_SECS);
    let (longest, longest_sub) = match streak {
        Some(s) => {
            let d = echo_core::daytime::logical_day(s.start, i.day_start, i.tz);
            let when = if i.mode == Mode::Day {
                format!("{} – {}", clock(s.start, i.tz), clock(s.end, i.tz))
            } else {
                format!(
                    "{} {} 开始",
                    month_day(d, i.today.year()),
                    clock(s.start, i.tz)
                )
            };
            (format_duration(s.secs()), when)
        }
        None => ("—".to_string(), String::new()),
    };

    let max_day = i.daily.iter().map(|d| d.1).max().unwrap_or(0).max(1);
    let daily = i
        .daily
        .iter()
        .enumerate()
        .map(|(k, &(d, secs))| SimpleBar {
            value: secs as f32 / max_day as f32,
            label: if i.daily.len() <= 7 {
                weekday_name(d).to_string()
            } else if k == 0 || (d.day() - 1) % 5 == 0 {
                d.day().to_string()
            } else {
                String::new()
            },
            tip: format!(
                "{} {} · {}",
                month_day(d, i.today.year()),
                weekday_name(d),
                short_duration(secs)
            ),
            highlight: d == i.today,
            future: d > i.today,
        })
        .collect();

    let hours = hours_from_start(&mine, i.day_start, i.tz);
    let max_h = hours.iter().copied().max().unwrap_or(0).max(1);
    let hourly = hours
        .iter()
        .enumerate()
        .map(|(k, &secs)| {
            let h = (usize::from(i.day_start.hour) + k) % 24;
            SimpleBar {
                value: secs as f32 / max_h as f32,
                label: if k % 6 == 0 {
                    format!("{h}:00")
                } else {
                    String::new()
                },
                tip: format!("{h}:00 – {}:00 · {}", (h + 1) % 24, short_duration(secs)),
                highlight: false,
                future: false,
            }
        })
        .collect();

    let past = i.last < i.today;
    let clicks = i.input.clicks();
    let clicks_detail = format!(
        "左键 {} · 右键 {} · 中键 {}",
        convert::format_count(i.input.lclick),
        convert::format_count(i.input.rclick),
        convert::format_count(i.input.mclick)
    );
    let (distance, distance_decimals, distance_unit) = keyboard_view::distance(i.input.mouse_mm);
    let hm = keyboard_view::build_heatmap(i.layout, i.key_counts);
    let key_heatmap_note = if !hm.has_keys && i.input.keys > 0 {
        "按应用的键位热力图从当前版本起开始统计，此前的历史记录无法拆分到单个应用。".to_string()
    } else {
        String::new()
    };

    DetailView {
        app_id: i.app_id,
        name: app_name(i.names, i.app_id),
        total: format_duration(total),
        share: percent(share),
        first_seen,
        first_seen_sub,
        longest,
        longest_sub,
        daily_title: if i.mode == Mode::Month {
            "每天".to_string()
        } else {
            "这一周每天".to_string()
        },
        daily,
        hourly,
        has_input: !i.input.is_zero(),
        keys_count: i.input.keys,
        keys_line: detail_line(convert::pick_keys(i.input.keys, i.today), i.mode, past),
        clicks,
        clicks_detail,
        clicks_line: detail_line(convert::pick_clicks(clicks, i.today), i.mode, past),
        scroll: i.input.scroll,
        scroll_line: detail_line(convert::pick_scroll(i.input.scroll, i.today), i.mode, past),
        distance,
        distance_decimals,
        distance_unit,
        distance_line: detail_line(convert::pick_mouse(i.input.mouse_mm, i.today), i.mode, past),
        has_key_heatmap: hm.has_keys,
        key_heatmap_note,
        board_width: hm.board_width,
        board_width_compact: hm.board_width_compact,
        board_height: hm.board_height,
        collapsible_numpad: hm.collapsible_numpad,
        key_heatmap: if hm.has_keys { hm.keys } else { Vec::new() },
        top_key: hm.top_key,
        unmapped_note: hm.unmapped_note,
        has_data: total > 0 || !i.input.is_zero() || hm.has_keys,
    }
}

/// 每日柱的范围：日视图看所在那一周，周 / 月视图看期间本身。
pub fn daily_range(mode: Mode, first: Date, last: Date) -> (Date, Date) {
    if mode == Mode::Day {
        let p = super::period::Period::containing(Mode::Week, first);
        (p.first, p.last)
    } else {
        (first, last)
    }
}

/// 区间里某个应用每天的秒数。
pub fn per_day(spans: &[FocusSpan], app_id: AppId, days: &[(Date, TimeRange)]) -> Vec<(Date, i64)> {
    let mine: Vec<FocusSpan> = spans
        .iter()
        .filter(|s| s.app_id == app_id)
        .copied()
        .collect();
    echo_core::stats::period::split_by_days(&mine, days)
        .iter()
        .zip(days.iter())
        .map(|(m, (d, _))| (*d, m.get(&app_id).copied().unwrap_or(0)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use echo_core::daytime::FixedOffset;
    use time::macros::date;

    #[test]
    fn detail_includes_per_app_input_and_keyboard_heatmap() {
        let today = date!(2026 - 12 - 11);
        let tz = FixedOffset(8 * 3600);
        let names = HashMap::from([(1, "Code".to_string())]);
        let spans = [FocusSpan {
            app_id: 1,
            start_ts: 1_000,
            end_ts: 2_800,
        }];
        let view = build(&DetailInputs {
            app_id: 1,
            mode: Mode::Day,
            last: today,
            today,
            day_start: DayStart::default(),
            tz: &tz,
            spans: &spans,
            period_total: 3_600,
            daily: &[(today, 1_800)],
            first_seen: Some(1_000),
            names: &names,
            layout: KeyboardLayout::default(),
            input: InputCounts {
                keys: 120,
                lclick: 30,
                rclick: 12,
                mclick: 2,
                scroll: 45,
                mouse_mm: 1_500_000,
            },
            key_counts: &[(0x20, 50), (0x41, 25)],
        });
        assert!(view.has_data);
        assert!(view.has_input);
        assert_eq!(view.keys_count, 120);
        assert_eq!(view.clicks, 44);
        assert_eq!(view.clicks_detail, "左键 30 · 右键 12 · 中键 2");
        assert_eq!(view.scroll, 45);
        assert_eq!(view.distance_unit, "km");
        assert!(view.has_key_heatmap);
        assert!(view.key_heatmap_note.is_empty());
        assert!(!view.key_heatmap.is_empty());
        assert!(view.top_key.contains("空格"));
    }

    #[test]
    fn historical_keys_without_per_app_breakdown_show_note() {
        let today = date!(2026 - 12 - 12);
        let past = date!(2026 - 12 - 10);
        let tz = FixedOffset(8 * 3600);
        let names = HashMap::from([(1, "Code".to_string())]);
        let view = build(&DetailInputs {
            app_id: 1,
            mode: Mode::Day,
            last: past,
            today,
            day_start: DayStart::default(),
            tz: &tz,
            spans: &[],
            period_total: 0,
            daily: &[(past, 0)],
            first_seen: None,
            names: &names,
            layout: KeyboardLayout::default(),
            input: InputCounts {
                keys: 80,
                ..Default::default()
            },
            key_counts: &[],
        });
        assert!(view.has_data);
        assert!(view.has_input);
        assert!(!view.has_key_heatmap);
        assert!(view.key_heatmap.is_empty());
        assert!(!view.key_heatmap_note.is_empty());
        assert!(!view.keys_line.contains("今天"));
    }
}
