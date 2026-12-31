//! 时长拼图（矩形树图）：把各应用的使用时长换算成面积，用 squarified treemap 铺满一块矩形。
//!
//! 纯计算，不碰界面：先由 [`blocks`] 挑出要单独成块的应用（前 12 个，太小的并入「其他」），
//! 再由 [`layout`] 按可用宽高算出每块的像素位置。界面线程收到后台查询结果和拼图区域尺寸变化时
//! 各算一次，结果直接写进 `ScreenData.treemap`。

use echo_core::convert::format_duration;

use super::period::Mode;
use super::view::{AppRow, percent};

/// 最多单独成块的应用数（不含「其他」）。
pub const MAX_APPS: usize = 12;
/// 占比低于这个值的小应用不单独成块，并入「其他」（第一名除外）。
pub const MIN_SHARE: f64 = 0.015;
/// 块与块之间的间隙（像素）。
pub const GAP: f32 = 3.0;

/// 拼图里的一块（纯数据，带时长占比）。
#[derive(Debug, Clone, PartialEq)]
pub struct TreemapBlock {
    /// `None` 表示「其他」（不可点击）
    pub app_id: Option<i64>,
    pub name: String,
    pub secs: i64,
    /// 占期间总时长的比例（0–1）
    pub share: f64,
    pub duration: String,
    pub percent: String,
}

/// 一块的像素位置（相对拼图区域左上角）。
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// 从按使用时长降序排列的应用列表里挑出拼图块：
/// 前 [`MAX_APPS`] 个应用各占一块，占比低于 [`MIN_SHARE`] 的（第一名除外）和其余应用合并成「其他」。
/// 没有剩余时长时不出现「其他」。
pub fn blocks(apps: &[AppRow]) -> Vec<TreemapBlock> {
    let total: i64 = apps.iter().map(|a| a.secs.max(0)).sum();
    if total <= 0 {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut shown = 0i64;
    for (i, app) in apps.iter().take(MAX_APPS).enumerate() {
        if app.secs <= 0 {
            break;
        }
        let share = app.secs as f64 / total as f64;
        // 列表按时长降序，后面的只会更小，可以提前结束
        if i > 0 && share < MIN_SHARE {
            break;
        }
        out.push(TreemapBlock {
            app_id: Some(app.app_id),
            name: app.name.clone(),
            secs: app.secs,
            share,
            duration: app.duration.clone(),
            percent: percent(share),
        });
        shown += app.secs;
    }
    let rest = total - shown;
    if rest > 0 {
        let share = rest as f64 / total as f64;
        out.push(TreemapBlock {
            app_id: None,
            name: "其他".into(),
            secs: rest,
            share,
            duration: format_duration(rest),
            percent: percent(share),
        });
    }
    out
}

/// 只计算实际应用的集中度，避免把「其他」当作一个应用。
pub fn summary(apps: &[AppRow], mode: Mode) -> String {
    let period = match mode {
        Mode::Day => "当天",
        Mode::Week => "该周",
        Mode::Month => "当月",
    };
    let count = apps.len();
    let total: i64 = apps.iter().map(|row| row.secs).sum();
    if total == 0 {
        return String::new();
    }
    let mut text = format!("{period}共使用 {count} 个应用");
    if count > 3 {
        let top: i64 = apps[..3].iter().map(|row| row.secs).sum();
        text.push_str(&format!(
            "，前三个占总时长的 {}",
            percent(top as f64 / total as f64)
        ));
    }
    text
}

/// 计算每块的像素位置；`width` / `height` 是拼图区域大小。块之间留 [`GAP`] 的间隙。
/// 区域太小时返回空 vec 或宽高为 0 的块（界面侧按尺寸决定是否画文字）。
pub fn layout(blocks: &[TreemapBlock], width: f32, height: f32) -> Vec<Rect> {
    if blocks.is_empty() || width <= 0.0 || height <= 0.0 {
        return Vec::new();
    }
    let area = f64::from(width) * f64::from(height);
    let areas: Vec<_> = blocks.iter().map(|b| b.share * area).collect();
    let raw = squarify(&areas, f64::from(width), f64::from(height));
    let half = f64::from(GAP) / 2.0;
    let gap = f64::from(GAP);
    raw.into_iter()
        .map(|r| Rect {
            x: (r.x + half) as f32,
            y: (r.y + half) as f32,
            w: (r.w - gap).max(0.0) as f32,
            h: (r.h - gap).max(0.0) as f32,
        })
        .collect()
}

#[derive(Debug, Clone, Copy)]
struct RawRect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

/// 一行的最差长宽比（越小越接近正方形）。`side` 是当前剩余区域的短边。
fn worst(row: &[f64], side: f64) -> f64 {
    let sum: f64 = row.iter().sum();
    if sum <= 0.0 || side <= 0.0 {
        return f64::INFINITY;
    }
    let max = row.iter().copied().fold(f64::MIN, f64::max);
    let min = row.iter().copied().fold(f64::MAX, f64::min);
    let s2 = sum * sum;
    let side2 = side * side;
    (side2 * max / s2).max(s2 / (side2 * min))
}

/// Bruls 等人的 squarified treemap：按给定顺序（从大到小）逐行铺，每行沿剩余区域的短边排开。
fn squarify(areas: &[f64], width: f64, height: f64) -> Vec<RawRect> {
    let mut out = Vec::with_capacity(areas.len());
    let mut x = 0.0;
    let mut y = 0.0;
    let mut w = width;
    let mut h = height;
    let mut i = 0;
    while i < areas.len() {
        let side = w.min(h);
        if side <= f64::EPSILON {
            break;
        }
        // 贪心地把后续元素加进同一行，直到长宽比变差
        let mut end = i + 1;
        let mut row_worst = worst(&areas[i..end], side);
        while end < areas.len() {
            let candidate = worst(&areas[i..=end], side);
            if candidate > row_worst {
                break;
            }
            row_worst = candidate;
            end += 1;
        }
        let row = &areas[i..end];
        let sum: f64 = row.iter().sum();
        if w >= h {
            // 左侧竖条：宽 sum / h，行内从上到下
            let strip_w = sum / h;
            let mut cy = y;
            for &a in row {
                let rh = a / strip_w;
                out.push(RawRect {
                    x,
                    y: cy,
                    w: strip_w,
                    h: rh,
                });
                cy += rh;
            }
            x += strip_w;
            w = (w - strip_w).max(0.0);
        } else {
            // 顶部横条：高 sum / w，行内从左到右
            let strip_h = sum / w;
            let mut cx = x;
            for &a in row {
                let rw = a / strip_h;
                out.push(RawRect {
                    x: cx,
                    y,
                    w: rw,
                    h: strip_h,
                });
                cx += rw;
            }
            y += strip_h;
            h = (h - strip_h).max(0.0);
        }
        i = end;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: i64, secs: i64, name: &str) -> AppRow {
        AppRow {
            app_id: id,
            name: name.into(),
            secs,
            duration: format_duration(secs),
            percent: percent(secs as f64 / 10_000.0),
            share: 0.0,
            trend: String::new(),
        }
    }

    fn area(r: &Rect) -> f32 {
        r.w.max(0.0) * r.h.max(0.0)
    }

    fn overlap(a: &Rect, b: &Rect) -> bool {
        a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
    }

    #[test]
    fn top_twelve_plus_other() {
        // 20 个应用，每个占比都够大：前 12 个单独成块，其余进「其他」
        let apps: Vec<AppRow> = (0..20)
            .map(|i| row(i + 1, 1000 - i * 20, &format!("App {i}")))
            .collect();
        let b = blocks(&apps);
        assert_eq!(b.len(), 13);
        assert!(b[..12].iter().all(|x| x.app_id.is_some()));
        let other = b.last().unwrap();
        assert!(other.app_id.is_none());
        assert_eq!(other.name, "其他");
        let tail: i64 = apps[12..].iter().map(|a| a.secs).sum();
        assert_eq!(other.secs, tail);
        assert!(
            (other.share - tail as f64 / apps.iter().map(|a| a.secs).sum::<i64>() as f64).abs()
                < 1e-9
        );
    }

    #[test]
    fn fewer_apps_have_no_other() {
        let apps = vec![row(1, 5000, "A"), row(2, 3000, "B"), row(3, 2000, "C")];
        let b = blocks(&apps);
        assert_eq!(b.len(), 3);
        assert!(b.iter().all(|x| x.app_id.is_some()));
        assert!((b[0].share - 0.5).abs() < 1e-9);
        assert_eq!(b[0].percent, "50%");
    }

    #[test]
    fn tiny_apps_are_merged_into_other() {
        // 总时长 9090；第 2 个只有 0.55%（低于 1.5%），它和之后的应用都并入「其他」
        let mut apps = vec![row(1, 9000, "Big"), row(2, 50, "Tiny")];
        apps.push(row(3, 40, "Tiny2"));
        let b = blocks(&apps);
        assert_eq!(b.len(), 2);
        assert_eq!(b[0].name, "Big");
        assert!(b[1].app_id.is_none());
        assert_eq!(b[1].secs, 90);
    }

    #[test]
    fn first_app_is_kept_even_when_everything_is_tiny() {
        // 100 个应用各 10 秒：每个都只占 1%，第一名仍保留，其余全部并入「其他」
        let apps: Vec<AppRow> = (0..100).map(|i| row(i + 1, 10, "Many")).collect();
        let b = blocks(&apps);
        assert_eq!(b.len(), 2);
        assert_eq!(b[0].app_id, Some(1));
        assert!(b[1].app_id.is_none());
        assert_eq!(b[1].secs, 990);
    }

    #[test]
    fn no_data_or_zero_duration_gives_no_blocks() {
        assert!(blocks(&[]).is_empty());
        assert!(blocks(&[row(1, 0, "Zero")]).is_empty());
    }

    #[test]
    fn layout_areas_are_proportional_without_overlap() {
        let apps = vec![
            row(1, 5000, "A"),
            row(2, 3000, "B"),
            row(3, 1500, "C"),
            row(4, 500, "D"),
        ];
        let b = blocks(&apps);
        let (w, h) = (800.0f32, 280.0f32);
        let rects = layout(&b, w, h);
        assert_eq!(rects.len(), b.len());
        for r in &rects {
            assert!(r.w > 0.0 && r.h > 0.0);
            assert!(r.x >= 0.0 && r.y >= 0.0);
            assert!(r.x + r.w <= w + 0.01 && r.y + r.h <= h + 0.01);
        }
        for i in 0..rects.len() {
            for j in (i + 1)..rects.len() {
                assert!(!overlap(&rects[i], &rects[j]), "{i} 与 {j} 重叠");
            }
        }
        // 越大的块面积越大；面积比接近时长比（扣除间隙后允许少量误差）
        for i in 0..rects.len() {
            for j in (i + 1)..rects.len() {
                assert!(area(&rects[i]) > area(&rects[j]));
            }
        }
        // 所有两两组合的面积比都应接近时长比（3px 间隙对小块的占比影响稍大，给 12% 容差）
        for i in 0..rects.len() {
            for j in (i + 1)..rects.len() {
                let ratio = area(&rects[i]) / area(&rects[j]);
                let expected = b[i].secs as f32 / b[j].secs as f32;
                assert!(
                    (ratio - expected).abs() <= 0.12 * expected,
                    "块 {i}/{j} 面积比 {ratio:.3} 偏离时长比 {expected:.3} 过多"
                );
            }
        }
    }

    #[test]
    fn layout_is_stable_in_narrow_and_small_areas() {
        let apps: Vec<AppRow> = (0..20).map(|i| row(i + 1, 1000 - i * 30, "App")).collect();
        let b = blocks(&apps);
        for (w, h) in [
            (320.0, 236.0),
            (200.0, 120.0),
            (120.0, 60.0),
            (960.0, 280.0),
        ] {
            let rects = layout(&b, w, h);
            assert_eq!(rects.len(), b.len());
            for (i, r) in rects.iter().enumerate() {
                assert!(r.x >= -0.01 && r.y >= -0.01);
                assert!(
                    r.w > 0.0 && r.h > 0.0,
                    "w={w} h={h} 第 {i} 块尺寸为零：{r:?}"
                );
                assert!(r.x + r.w <= w + 0.01, "w={w} h={h} 越界");
                assert!(r.y + r.h <= h + 0.01, "w={w} h={h} 越界");
                for (j, other) in rects.iter().enumerate().skip(i + 1) {
                    assert!(!overlap(r, other), "w={w} h={h}: {i} 与 {j} 重叠");
                }
            }
        }
        assert!(layout(&b, 0.0, 100.0).is_empty());
        assert!(layout(&b, -10.0, 100.0).is_empty());
    }

    #[test]
    fn squarified_keeps_blocks_reasonably_square() {
        let apps: Vec<AppRow> = (0..12).map(|i| row(i + 1, 4000 - i * 250, "App")).collect();
        let b = blocks(&apps);
        let rects = layout(&b, 900.0, 280.0);
        for r in &rects {
            let ratio = (r.w / r.h).max(r.h / r.w);
            assert!(ratio < 4.0, "长宽比过大：{ratio}（{}×{}）", r.w, r.h);
        }
    }

    #[test]
    fn summary_uses_actual_apps_instead_of_the_combined_other_tile() {
        let mut apps = vec![row(1, 450, "One"), row(2, 250, "Two"), row(3, 200, "Three")];
        assert_eq!(summary(&[], Mode::Month), "");
        assert_eq!(summary(&apps, Mode::Day), "当天共使用 3 个应用");
        apps.extend((4..14).map(|id| row(id, 10, "Other")));
        assert_eq!(
            summary(&apps, Mode::Week),
            "该周共使用 13 个应用，前三个占总时长的 90%"
        );
    }
}
