//! 把配置、预览和通知历史填进 `NotificationsData`。

use echo_core::Db;
use echo_core::daytime::SystemTz;
use echo_core::notifications::recent_notifications;
use slint::{ComponentHandle, ModelRc, VecModel};

use super::{State, strings, view};
use crate::app::AppCtx;
use crate::card::content::pose;
use crate::{AppChoice, AppWindow, NotifLimit, NotifPreview, NotifRecent, NotificationsData};

/// 「最近的提醒」显示几条。
const RECENT_LIMIT: usize = 8;

fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// 从配置重新填充三张卡片和预览。
pub fn refresh(ui: &AppWindow, ctx: &AppCtx, state: &State) {
    let data = ui.global::<NotificationsData>();
    {
        let cfg = ctx.config();
        let r = &cfg.reminders;
        let (rit, d) = (&cfg.rituals, &cfg.dnd);

        data.set_sedentary_on(r.sedentary.enabled);
        data.set_sedentary_desc(
            format!(
                "连续活跃 {} 后，提醒你起来走走",
                view::minutes_label(r.sedentary.minutes)
            )
            .into(),
        );
        let (v, i) = view::with_current(&view::SEDENTARY_MINUTES, r.sedentary.minutes, |m| *m);
        data.set_sedentary_options(strings(v.iter().map(|m| view::minutes_label(*m))));
        data.set_sedentary_index(i);
        *state.sedentary.borrow_mut() = v;

        data.set_eye_on(r.eye.enabled);

        data.set_late_on(r.late_night.enabled);
        data.set_late_desc(
            format!(
                "过了 {} 还在用电脑时，提醒你早点休息",
                view::clock(r.late_night.after)
            )
            .into(),
        );
        let (v, i) = view::with_current(&view::late_times(), r.late_night.after, view::night_order);
        data.set_late_options(strings(v.iter().map(|t| view::clock(*t))));
        data.set_late_index(i);
        *state.late.borrow_mut() = v;

        let apps = ctx
            .with_db(|db| db.apps().unwrap_or_default())
            .unwrap_or_default();
        let limits: Vec<NotifLimit> = r
            .app_limits
            .iter()
            .map(|l| {
                let app = apps
                    .iter()
                    .find(|a| a.exe_name.eq_ignore_ascii_case(l.exe_name.trim()));
                let label = app.map_or_else(
                    || l.exe_name.trim_end_matches(".exe").to_string(),
                    |a| a.label().to_string(),
                );
                NotifLimit {
                    exe: l.exe_name.as_str().into(),
                    initial: initial(&label).into(),
                    label: label.into(),
                    app_id: app.map_or(0, |a| a.id as i32),
                    minutes_index: view::LIMIT_MINUTES
                        .iter()
                        .position(|m| *m == l.minutes_per_day)
                        .map_or(-1, |i| i as i32),
                    minutes_text: view::minutes_label(l.minutes_per_day).into(),
                    enabled: l.enabled,
                }
            })
            .collect();
        data.set_limits(ModelRc::new(VecModel::from(limits)));

        data.set_morning_on(rit.morning);
        data.set_recap_on(rit.recap_missed_wrap_up);
        data.set_wrapup_on(rit.wrap_up);
        data.set_wrapup_desc(
            format!(
                "{} 之后第一次锁屏时，回顾今天",
                view::clock(rit.wrap_up_after)
            )
            .into(),
        );
        let (v, i) = view::with_current(&view::wrapup_times(), rit.wrap_up_after, |t| {
            t.minutes_of_day()
        });
        data.set_wrapup_options(strings(v.iter().map(|t| view::clock(*t))));
        data.set_wrapup_index(i);
        *state.wrapup.borrow_mut() = v;
        data.set_weekly_on(rit.weekly_report);
        data.set_milestone_on(rit.milestones);

        data.set_fullscreen_on(d.when_fullscreen);
        let (v, i) = view::with_current(&view::DEFER_MINUTES, d.max_defer_minutes, |m| *m);
        data.set_defer_options(strings(v.iter().map(|m| view::minutes_label(*m))));
        data.set_defer_index(i);
        *state.defer.borrow_mut() = v;
        data.set_focus_on(d.follow_focus_assist);
        data.set_quiet_on(d.quiet_hours);
        data.set_quiet_desc(
            if d.quiet_hours {
                format!(
                    "{} – {} 不弹提醒",
                    view::clock(d.quiet_start),
                    view::clock(d.quiet_end)
                )
            } else {
                "固定的时段里不弹提醒".to_string()
            }
            .into(),
        );
        let mut quiet = view::quiet_times();
        for t in [d.quiet_start, d.quiet_end] {
            if !quiet.contains(&t) {
                quiet.push(t);
            }
        }
        quiet.sort_by_key(|t| t.minutes_of_day());
        let pos = |t| quiet.iter().position(|q| *q == t).map_or(0, |i| i as i32);
        data.set_quiet_start_index(pos(d.quiet_start));
        data.set_quiet_end_index(pos(d.quiet_end));
        data.set_quiet_options(strings(quiet.iter().map(|t| view::clock(*t))));
        *state.quiet.borrow_mut() = quiet;
    }
    refresh_preview(ui, ctx);
}

/// 按当前选中的项重算右栏预览。
pub fn refresh_preview(ui: &AppWindow, ctx: &AppCtx) {
    let data = ui.global::<NotificationsData>();
    let key = data.get_selected();
    let cfg = ctx.config().clone();
    let p = ctx
        .with_db(|db| view::preview(&key, &cfg, Some(db), now_unix(), &SystemTz))
        .unwrap_or_else(|| view::preview(&key, &cfg, None, now_unix(), &SystemTz));
    data.set_preview(NotifPreview {
        card: p.card,
        pose: pose(p.illustration),
        title: p.title.into(),
        body: p.body.into(),
        buttons: strings(p.buttons.into_iter()),
        button: p.button.into(),
        link: p.link.into(),
        badge: p.badge.into(),
        note: p.note.into(),
    });
}

/// 最近的提醒（通知历史）。
pub fn refresh_recent(ui: &AppWindow, ctx: &AppCtx) {
    let now = now_unix();
    let list = ctx
        .with_db(|db| recent_notifications(db.conn(), RECENT_LIMIT).unwrap_or_default())
        .unwrap_or_default();
    let items: Vec<NotifRecent> = list
        .into_iter()
        .map(|n| NotifRecent {
            kind: n.kind.into(),
            title: n.title.into(),
            body: n.body.replace('\n', "，").into(),
            time: view::relative_time(n.ts, now, &SystemTz).into(),
        })
        .collect();
    ui.global::<NotificationsData>()
        .set_recent(ModelRc::new(VecModel::from(items)));
}

fn initial(label: &str) -> String {
    label
        .chars()
        .find(|c| !c.is_whitespace())
        .map_or_else(|| "?".into(), |c| c.to_uppercase().collect())
}

/// 数据库里的应用，最近使用的在前；同名 exe 只留一个。
pub fn load_candidates(db: &Db) -> Vec<(i64, String, String)> {
    let Ok(apps) = db.apps() else {
        return Vec::new();
    };
    let last_used: std::collections::HashMap<i64, i64> = db
        .conn()
        .prepare("SELECT app_id, MAX(end_ts) FROM focus_span GROUP BY app_id")
        .and_then(|mut stmt| {
            stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect()
        })
        .unwrap_or_default();
    let mut list: Vec<(i64, (i64, String, String))> = apps
        .iter()
        .map(|a| {
            let recent = last_used.get(&a.id).copied().unwrap_or(a.first_seen);
            (recent, (a.id, a.exe_name.clone(), a.label().to_string()))
        })
        .collect();
    list.sort_by(|a, b| b.0.cmp(&a.0));
    let mut seen = std::collections::HashSet::new();
    list.into_iter()
        .map(|(_, c)| c)
        .filter(|c| seen.insert(c.1.to_lowercase()))
        .collect()
}

/// 过滤掉已经设了额度的应用，按搜索词推给界面。
pub fn show_candidates(ui: &AppWindow, ctx: &AppCtx, state: &State, query: &str) {
    let cfg = ctx.config();
    let q = query.trim().to_lowercase();
    let all = state.candidates.borrow();
    let items: Vec<AppChoice> = all
        .iter()
        .filter(|(_, exe, label)| {
            !super::has_limit(&cfg, exe)
                && (q.is_empty()
                    || label.to_lowercase().contains(&q)
                    || exe.to_lowercase().contains(&q))
        })
        .map(|(id, exe, label)| AppChoice {
            id: *id as i32,
            exe: exe.as_str().into(),
            label: label.as_str().into(),
            initial: initial(label).into(),
        })
        .collect();
    let data = ui.global::<NotificationsData>();
    data.set_candidates_empty(
        if all.is_empty() {
            "还没有记录到任何应用"
        } else {
            "没有找到应用"
        }
        .into(),
    );
    data.set_candidates(ModelRc::new(VecModel::from(items)));
}
