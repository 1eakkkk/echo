//! 单个应用详情：总时长、每日序列、24 小时分布、首次见到时间、最长连续专注。

use rusqlite::{Connection, OptionalExtension, params, params_from_iter, types::Value};
use time::Date;

use super::{build_timeline, focus_spans, period::app_daily_series};
use crate::daytime::{self, DayStart, TimeZone};
use crate::db::Result;
use crate::model::{AppId, DayTotal, FocusSpan, InputCounts, TimeRange};

/// 「连续专注」允许的最大空隙：同一应用两段之间不超过 60 秒、中间没有切到别的应用，就算一次。
pub const FOCUS_STREAK_GAP_SECS: i64 = 60;

/// 一次连续专注。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FocusStreak {
    pub app_id: AppId,
    pub start: i64,
    pub end: i64,
}

impl FocusStreak {
    pub fn secs(&self) -> i64 {
        self.end - self.start
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppDetail {
    pub app_id: AppId,
    pub range: TimeRange,
    pub total_secs: i64,
    pub daily: Vec<DayTotal>,
    /// 按本地小时（0–23）的秒数
    pub hourly: [i64; 24],
    /// 第一次见到这个应用的时间（`app.first_seen`）
    pub first_seen: Option<i64>,
    /// 区间内最长的一次连续专注
    pub longest_focus: Option<FocusStreak>,
}

/// 把区间按本地整点切开，累加到 0–23 时。
pub fn hourly_secs(spans: &[FocusSpan], tz: &dyn TimeZone) -> [i64; 24] {
    let mut out = [0i64; 24];
    for s in spans {
        let mut t = s.start_ts;
        while t < s.end_ts {
            let next = (daytime::local_hour_floor(t, tz) + 3600).min(s.end_ts);
            out[usize::from(daytime::local_hour(t, tz))] += next - t;
            t = next.max(t + 1);
        }
    }
    out
}

/// 从（所有应用的）区间里找最长的连续专注；`app` 为 `Some` 时只看这个应用。
pub fn longest_streak(spans: &[FocusSpan], app: Option<AppId>, gap: i64) -> Option<FocusStreak> {
    build_timeline(spans, gap)
        .into_iter()
        .filter(|t| app.is_none_or(|a| a == t.app_id))
        .map(|t| FocusStreak {
            app_id: t.app_id,
            start: t.start,
            end: t.end,
        })
        .max_by_key(|s| (s.secs(), -s.start))
}

/// 区间内最长的连续专注。
pub fn longest_focus(
    conn: &Connection,
    range: TimeRange,
    app: Option<AppId>,
) -> Result<Option<FocusStreak>> {
    Ok(longest_streak(
        &focus_spans(conn, range)?,
        app,
        FOCUS_STREAK_GAP_SECS,
    ))
}

/// 单个应用详情（`[first, last]` 逻辑日）。
pub fn app_detail(
    conn: &Connection,
    app_id: AppId,
    first: Date,
    last: Date,
    start: DayStart,
    tz: &dyn TimeZone,
) -> Result<AppDetail> {
    let range = TimeRange::from(daytime::days_range(first, last, start, tz));
    let all = focus_spans(conn, range)?;
    let mine: Vec<FocusSpan> = all.iter().filter(|s| s.app_id == app_id).copied().collect();
    let first_seen: Option<i64> = conn
        .query_row(
            "SELECT first_seen FROM app WHERE id = ?1",
            params![app_id],
            |r| r.get(0),
        )
        .optional()?;
    Ok(AppDetail {
        app_id,
        range,
        total_secs: mine.iter().map(|s| s.end_ts - s.start_ts).sum(),
        daily: app_daily_series(conn, app_id, first, last, start, tz)?,
        hourly: hourly_secs(&mine, tz),
        first_seen,
        longest_focus: longest_streak(&all, Some(app_id), FOCUS_STREAK_GAP_SECS),
    })
}

fn placeholders(offset: usize, count: usize) -> String {
    (0..count)
        .map(|i| format!("?{}", offset + i))
        .collect::<Vec<_>>()
        .join(",")
}

/// 指定应用组在区间内的键鼠合计（按键 / 左中右键 / 滚轮 / 鼠标毫米）。
/// 排除应用不计入；包含已同步的其他设备。
pub fn app_input_totals(
    conn: &Connection,
    app_ids: &[AppId],
    range: TimeRange,
) -> Result<InputCounts> {
    if app_ids.is_empty() {
        return Ok(InputCounts::default());
    }
    let ids = placeholders(3, app_ids.len());
    let sql = format!(
        "SELECT COALESCE(SUM(keys),0), COALESCE(SUM(lclick),0), COALESCE(SUM(rclick),0),
                COALESCE(SUM(mclick),0), COALESCE(SUM(scroll),0), COALESCE(SUM(mouse_mm),0)
         FROM (
           SELECT i.keys, i.lclick, i.rclick, i.mclick, i.scroll, i.mouse_mm
           FROM input_minute i LEFT JOIN app a ON a.id = i.app_id
           WHERE COALESCE(a.excluded, 0) = 0 AND i.minute_ts >= ?1 AND i.minute_ts < ?2
             AND i.app_id IN ({ids})
           UNION ALL
           SELECT s.keys, s.lclick, s.rclick, s.mclick, s.scroll, s.mouse_mm
           FROM sync_input s LEFT JOIN app a ON a.id = s.app_id
           WHERE COALESCE(a.excluded, 0) = 0 AND s.minute_ts >= ?1 AND s.minute_ts < ?2
             AND s.app_id IN ({ids})
         )"
    );
    let args = std::iter::once(range.start)
        .chain(std::iter::once(range.end))
        .chain(app_ids.iter().copied());
    Ok(conn.query_row(&sql, params_from_iter(args), |r| {
        Ok(InputCounts {
            keys: r.get(0)?,
            lclick: r.get(1)?,
            rclick: r.get(2)?,
            mclick: r.get(3)?,
            scroll: r.get(4)?,
            mouse_mm: r.get(5)?,
        })
    })?)
}

/// 指定应用组在逻辑日 `[first, last]` 内各虚拟键码的按下次数，按次数降序。
/// 排除应用不计入。
pub fn app_key_counts(
    conn: &Connection,
    app_ids: &[AppId],
    first: Date,
    last: Date,
) -> Result<Vec<(u16, i64)>> {
    if app_ids.is_empty() {
        return Ok(Vec::new());
    }
    let ids = placeholders(3, app_ids.len());
    let sql = format!(
        "SELECT k.vk, SUM(k.count) AS n
         FROM app_key_day k LEFT JOIN app a ON a.id = k.app_id
         WHERE COALESCE(a.excluded, 0) = 0 AND k.day >= ?1 AND k.day <= ?2
           AND k.app_id IN ({ids})
         GROUP BY k.vk ORDER BY n DESC, k.vk"
    );
    let mut args = Vec::with_capacity(app_ids.len() + 2);
    args.push(Value::from(daytime::day_key(first)));
    args.push(Value::from(daytime::day_key(last)));
    args.extend(app_ids.iter().copied().map(Value::from));
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params_from_iter(args), |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
