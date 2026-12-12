//! 屏幕使用页的后台查询线程：只读数据库查期间内的前台区间（一次查询），当前期间再合并 daemon
//! 未落盘的增量，然后在内存里算出全部图表（[`view::build`] / [`detail::build`]）。
//!
//! 线程独占自己的数据库连接；界面线程只收到整理好的纯数据。

use std::collections::{HashMap, HashSet};

use echo_core::daytime::{self, DayStart, SystemTz};
use echo_core::ipc::{LiveDelta, Request, Response};
use echo_core::model::{AppId, FocusSpan, TimeRange};
use echo_core::{Db, stats};

use super::detail::{self, DetailInputs, DetailView};
use super::period::Period;
use super::view::{self, Inputs, ScreenView};
use crate::ipc_client;

pub struct Job {
    pub seq: u64,
    pub period: Period,
    pub detail: Option<AppId>,
    pub day_start: DayStart,
    pub pipe_name: String,
}

/// 解码好的图标（宽、高、RGBA 非预乘）；`None` 表示没有图标或解不出来。
pub type IconPixels = Option<(u32, u32, Vec<u8>)>;

pub struct Output {
    pub seq: u64,
    pub view: ScreenView,
    pub detail: Option<DetailView>,
    /// 本次新出现的应用图标（每个应用只发一次）
    pub icons: Vec<(AppId, IconPixels)>,
}

#[derive(Default)]
pub struct Worker {
    db: Option<Db>,
    names: HashMap<AppId, String>,
    excluded: HashSet<AppId>,
    first_seen: HashMap<AppId, i64>,
    earliest: Option<i64>,
    icons_sent: HashSet<AppId>,
}

pub fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// 把 daemon 还没落盘的区间并进来（裁剪到 `range`，跳过已经在库里的同一段）。
pub fn merge_live(
    spans: &mut Vec<FocusSpan>,
    delta: &LiveDelta,
    range: TimeRange,
    excluded: &HashSet<AppId>,
) {
    let before = spans.len();
    for f in &delta.focus {
        if excluded.contains(&f.app_id) {
            continue;
        }
        let Some((s, e)) = range.clip(f.start_ts, f.end_ts) else {
            continue;
        };
        let dup = spans[..before]
            .iter()
            .any(|x| x.app_id == f.app_id && x.start_ts == s);
        if !dup && e > s {
            spans.push(FocusSpan {
                app_id: f.app_id,
                start_ts: s,
                end_ts: e,
            });
        }
    }
    spans.sort_by_key(|s| (s.start_ts, s.end_ts));
}

impl Worker {
    fn db(&mut self) -> Option<&Db> {
        if self.db.is_none() {
            let path = echo_core::paths::db_path().ok().filter(|p| p.exists())?;
            match Db::open_readonly(&path) {
                Ok(db) => self.db = Some(db),
                Err(e) => {
                    echo_core::log_warn!("屏幕使用：打开数据库失败：{e}");
                    return None;
                }
            }
        }
        self.db.as_ref()
    }

    pub fn run(&mut self, job: &Job) -> Output {
        let tz = SystemTz;
        let start = job.day_start;
        let p = job.period;
        let now = now_unix();
        let today = daytime::logical_day(now, start, &tz);
        let current = p.contains(today);

        // 只有当前期间才可能有未落盘的数据
        let delta = if current {
            match ipc_client::request(
                &job.pipe_name,
                &Request::GetLiveDelta,
                ipc_client::DEFAULT_TIMEOUT,
            ) {
                Ok(Response::LiveDelta(d)) => Some(d),
                _ => None,
            }
        } else {
            None
        };
        let now = delta.as_ref().map_or(now, |d| d.now.max(now));

        let range = TimeRange::from(daytime::days_range(p.first, p.last, start, &tz));
        let prev = p.prev();
        let mut prev_range =
            TimeRange::from(daytime::days_range(prev.first, prev.last, start, &tz));
        if current {
            // 同期：上一期只比到同样的进度
            let elapsed = (now - range.start).clamp(0, prev_range.len());
            prev_range = TimeRange::new(prev_range.start, prev_range.start + elapsed);
        }

        let mut spans = Vec::new();
        let mut prev_secs = 0;
        let mut detail_spans: Option<Vec<FocusSpan>> = None;
        let detail_days = job.detail.map(|_| {
            let (f, l) = detail::daily_range(p.mode, p.first, p.last);
            stats::period::day_ranges(f, l, start, &tz)
        });

        let queried = self.query(range, prev_range, detail_days.as_deref(), p.mode);
        if let Some((s, ps, ds)) = queried {
            spans = s;
            prev_secs = ps;
            detail_spans = ds;
        }
        if let Some(d) = &delta {
            merge_live(&mut spans, d, range, &self.excluded);
            prev_secs += d.focus_secs_in(prev_range);
            if let (Some(ds), Some(days)) = (detail_spans.as_mut(), detail_days.as_deref())
                && let (Some(a), Some(b)) = (days.first(), days.last())
            {
                merge_live(ds, d, TimeRange::new(a.1.start, b.1.end), &self.excluded);
            }
        }

        let ids: Vec<AppId> = view::usage(&spans).iter().map(|a| a.app_id).collect();
        let mut want = ids.clone();
        want.extend(job.detail);
        self.load_names(&want);

        let view = view::build(&Inputs {
            period: p,
            today,
            now,
            day_start: start,
            tz: &tz,
            spans: &spans,
            prev_secs,
            earliest: self.earliest,
            names: &self.names,
        });

        let detail = job.detail.map(|app_id| {
            let days = detail_days.as_deref().unwrap_or_default();
            let daily = detail::per_day(detail_spans.as_deref().unwrap_or(&spans), app_id, days);
            detail::build(&DetailInputs {
                app_id,
                mode: p.mode,
                today,
                day_start: start,
                tz: &tz,
                spans: &spans,
                period_total: view.total_secs,
                daily: &daily,
                first_seen: self.first_seen.get(&app_id).copied(),
                names: &self.names,
            })
        });

        let icons = self.load_icons(&want);
        Output {
            seq: job.seq,
            view,
            detail,
            icons,
        }
    }

    /// 期间内的区间、对比期间的秒数、（日视图打开详情时）所在那一周的区间。
    #[allow(clippy::type_complexity, reason = "只在这里用一次")]
    fn query(
        &mut self,
        range: TimeRange,
        prev_range: TimeRange,
        detail_days: Option<&[(time::Date, TimeRange)]>,
        mode: super::period::Mode,
    ) -> Option<(Vec<FocusSpan>, i64, Option<Vec<FocusSpan>>)> {
        let conn = self.db()?.conn();
        let result = (|| -> echo_core::db::Result<_> {
            let spans = stats::focus_spans(conn, range)?;
            let prev = stats::screen_secs(conn, prev_range)?;
            let week = match detail_days {
                Some(days) if mode == super::period::Mode::Day => match (days.first(), days.last())
                {
                    (Some(a), Some(b)) => Some(stats::focus_spans(
                        conn,
                        TimeRange::new(a.1.start, b.1.end),
                    )?),
                    _ => None,
                },
                _ => None,
            };
            let earliest = stats::together::earliest_record(conn)?;
            Ok((spans, prev, week, earliest))
        })();
        match result {
            Ok((spans, prev, week, earliest)) => {
                self.earliest = earliest;
                Some((spans, prev, week))
            }
            Err(e) => {
                echo_core::log_warn!("屏幕使用：查询失败：{e}");
                self.db = None;
                None
            }
        }
    }

    /// 有不认识的应用 id 时重新读一次应用表（不含图标，很快）。
    fn load_names(&mut self, ids: &[AppId]) {
        if ids.iter().all(|id| self.names.contains_key(id)) && !self.names.is_empty() {
            return;
        }
        let Some(db) = self.db() else { return };
        match db.apps() {
            Ok(apps) => {
                self.names = apps.iter().map(|a| (a.id, a.label().to_string())).collect();
                self.excluded = apps.iter().filter(|a| a.excluded).map(|a| a.id).collect();
                self.first_seen = apps.iter().map(|a| (a.id, a.first_seen)).collect();
            }
            Err(e) => echo_core::log_warn!("屏幕使用：读取应用列表失败：{e}"),
        }
    }

    fn load_icons(&mut self, ids: &[AppId]) -> Vec<(AppId, IconPixels)> {
        let ids: Vec<AppId> = ids
            .iter()
            .copied()
            .filter(|id| !self.icons_sent.contains(id))
            .collect();
        if ids.is_empty() {
            return Vec::new();
        }
        let Some(db) = self.db() else {
            return Vec::new();
        };
        let out: Vec<(AppId, IconPixels)> = ids
            .into_iter()
            .map(|id| {
                let px = db
                    .app_icon(id)
                    .ok()
                    .flatten()
                    .and_then(|png| super::png::decode_rgba(&png));
                (id, px)
            })
            .collect();
        self.icons_sent.extend(out.iter().map(|(id, _)| *id));
        out
    }
}
