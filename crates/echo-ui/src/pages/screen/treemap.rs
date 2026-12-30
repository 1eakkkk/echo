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
    pub other: bool,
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
            percent: app.percent.clone(),
            other: false,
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
            other: true,
        });
    }
    out
}

/// 拼图下方的一句俏皮话：日 / 周 / 月各有一套说法，再按第一名应用的时长分 4 档
/// （用得多 / 一般 / 少 / 很少），由 `seed` 在同一档里挑一句。
/// `seed` 只跟期间和第一名应用有关（见 [`quip_seed`]），所以 5 秒一次的定时刷新不会让文案
/// 跳来跳去，换日期 / 换模式 / 换头名才会换一句。
pub fn quip(blocks: &[TreemapBlock], seed: u64, mode: Mode) -> String {
    let Some(top) = blocks.iter().find(|b| !b.other) else {
        return String::new();
    };
    let tier = tier(top.secs, mode);
    let lines = lines(mode, tier);
    let idx = (mix(seed) % lines.len() as u64) as usize;
    lines[idx]
        .replace("{name}", &top.name)
        .replace("{time}", &top.duration)
}

/// 时长档位：0 = 用得多，1 = 一般，2 = 少，3 = 很少。周 / 月的门槛按天累计放大，
/// 这样同一个时长在不同模式下说的话才符合直觉。
fn tier(secs: i64, mode: Mode) -> usize {
    let (long, mid, light) = match mode {
        Mode::Day => (3 * 3600, 3600, 600),
        Mode::Week => (7 * 3600, 2 * 3600, 30 * 60),
        Mode::Month => (20 * 3600, 6 * 3600, 3600),
    };
    if secs >= long {
        0
    } else if secs >= mid {
        1
    } else if secs >= light {
        2
    } else {
        3
    }
}

const DAY_LONG: &[&str] = &[
    "「{name}」陪了你 {time}，钻石级的真爱没跑了。",
    "在「{name}」上花了 {time}，今天的附魔书和偏爱都给它了。",
    "和「{name}」相处了 {time}，这交情比钻石还硬。",
    "「{name}」独占 {time}，今天的头号心头好，末影龙都抢不走。",
    "今天和「{name}」待了 {time}，说一句真爱不过分吧，经验值都刷满了。",
    "「{name}」今天刷了 {time} 的存在感，比刷怪塔还勤快。",
    "{time} 都交给了「{name}」，今天的偏爱明明白白，比黑曜石还硬。",
    "「{name}」陪你度过了 {time}，Echo 都替你记进存档了。",
];
const DAY_MID: &[&str] = &[
    "「{name}」以 {time} 拿下今日头名，在生存模式里混得挺熟。",
    "「{name}」占了 {time}，算是今天的常驻村民了。",
    "和「{name}」待了 {time}，不多不少，刚好合一把铁镐的耐久。",
    "今天最常用的是「{name}」，{time}，稳稳占着主手栏第一格。",
    "「{name}」今天陪你 {time}，配得上一个「常驻主手」。",
    "今日冠军「{name}」，成绩 {time}，发挥比附魔台还稳。",
    "「{name}」用 {time} 拿了个第一，今天这块地没白耕。",
    "跟「{name}」打了 {time} 的交道，算是今天的熟面孔村民了。",
];
const DAY_LIGHT: &[&str] = &[
    "「{name}」只用了 {time}，浅浅挖两格，刚刚好。",
    "最常用的「{name}」也就 {time}，今天很省耐久嘛。",
    "「{name}」拿了 {time} 的头名，露个脸就走，跟末影人似的。",
    "今天冠军是「{name}」，{time}，轻装上阵，背包都没塞满。",
    "「{name}」占了 {time} 就拿了第一，今天的竞争大概开了和平模式。",
    "和「{name}」相处 {time}，点到为止，像空背包一样清爽。",
    "「{name}」以 {time} 稳居榜首，今天走的是极简风，背包空空。",
    "今天最常打开的是「{name}」，{time}，耐久几乎没掉。",
];
const DAY_TINY: &[&str] = &[
    "最常用的「{name}」也才 {time}，今天几乎没怎么碰电脑，工作台都快落灰了。",
    "「{name}」靠 {time} 拿下第一，今天大家都很佛系，怪物都没刷几只。",
    "总共才一小会儿，「{name}」用 {time} 就成了今日冠军，一块牛排还没烤熟呢。",
    "「{name}」以 {time} 登顶，今天的屏幕时间约等于零，红石电路都没通电。",
    "今日头名「{name}」，{time}，看来今天忙着去下界了。",
    "「{name}」只露了 {time} 的脸，今天和电脑不太熟，连个火把都没点亮。",
    "屏幕上总共没亮多久，「{name}」凭 {time} 拿走第一名，连一把石镐都还没合出来。",
    "「{name}」用 {time} 夺冠，今天的 Echo 几乎没等到你，差点以为你去下界了。",
];

const WEEK_LONG: &[&str] = &[
    "这周「{name}」陪了你 {time}，钻石级的真爱没跑了。",
    "本周在「{name}」上花了 {time}，这周的附魔书和偏爱都给它了。",
    "和「{name}」相处了 {time}，这一周的交情比下界合金还硬。",
    "「{name}」一周独占 {time}，本周头号心头好，末影龙都抢不走。",
    "这周光「{name}」就用了 {time}，妥妥的本周主角，生存存档全靠它撑场。",
    "「{name}」以 {time} 领跑这一周，其他应用只能争第二，差距堪比钻石镐挖泥土。",
    "一周里和「{name}」待了 {time}，已经处成出生点的老朋友了。",
    "「{name}」把这周的 {time} 收入囊中，Echo 都替你记进存档了。",
];
const WEEK_MID: &[&str] = &[
    "本周「{name}」以 {time} 拿下头名，在生存模式里混得挺熟。",
    "「{name}」这周占了 {time}，算是本周的常驻村民了。",
    "这周和「{name}」待了 {time}，不多不少，刚好合一把铁镐的耐久。",
    "本周最常用的是「{name}」，{time}，稳稳占着主手栏第一格。",
    "「{name}」这周陪你 {time}，配得上一个「常驻主手」。",
    "一周下来「{name}」排在前面，{time}，发挥比附魔台还稳。",
    "「{name}」用 {time} 拿了本周第一，这周的方块没白挖。",
    "和「{name}」一周打了 {time} 的交道，算是熟面孔村民了。",
];
const WEEK_LIGHT: &[&str] = &[
    "这周最常用的「{name}」只用了 {time}，浅浅挖两格，刚刚好。",
    "本周「{name}」也就 {time}，这周很省耐久嘛。",
    "「{name}」以 {time} 拿了本周头名，露个脸就走，跟末影人似的。",
    "「{name}」占了 {time} 就拿了本周第一，竞争大概开了和平模式。",
    "这周和「{name}」相处 {time}，点到为止，像空背包一样清爽。",
    "本周「{name}」凭 {time} 稳居榜首，走的是极简风，背包空空。",
    "「{name}」这周只花了 {time}，算是本周的轻量冠军，比羽毛还轻。",
    "一周里最常打开的是「{name}」，{time}，耐久几乎没掉。",
];
const WEEK_TINY: &[&str] = &[
    "这周最常用的「{name}」也才 {time}，几乎没怎么碰电脑，工作台都快落灰了。",
    "「{name}」靠 {time} 拿下本周第一，这周大家都很佛系，怪物都没刷几只。",
    "一周总共才一小会儿，「{name}」用 {time} 就成了本周冠军，一块牛排还没烤熟呢。",
    "「{name}」以 {time} 登顶，这周的屏幕时间约等于零，红石电路都没通电。",
    "本周头名「{name}」，{time}，看来这周忙着去下界了。",
    "「{name}」这周只露了 {time} 的脸，和电脑不太熟，连个火把都没点亮。",
    "屏幕上这周总共没亮多久，「{name}」凭 {time} 就拿走第一名，连一把石镐都还没合出来。",
    "「{name}」用 {time} 拿了本周冠军，Echo 几乎没等到你，差点以为你去下界了。",
];

const MONTH_LONG: &[&str] = &[
    "这个月「{name}」陪了你 {time}，钻石级的真爱没跑了。",
    "本月在「{name}」上花了 {time}，这个月的附魔书和偏爱都给它了。",
    "和「{name}」相处了 {time}，一个月的交情比下界合金还硬。",
    "「{name}」一个月独占 {time}，本月头号心头好，末影龙都抢不走。",
    "这个月光「{name}」就用了 {time}，妥妥的本月主角，生存存档全靠它撑场。",
    "「{name}」以 {time} 领跑这个月，其他应用只能争第二，差距堪比钻石镐挖泥土。",
    "一个月里和「{name}」待了 {time}，已经处成出生点的老朋友了。",
    "「{name}」把这一个月的 {time} 收入囊中，Echo 都替你记进存档了。",
];
const MONTH_MID: &[&str] = &[
    "本月「{name}」以 {time} 拿下头名，在生存模式里混得挺熟。",
    "「{name}」这个月占了 {time}，算是本月的常驻村民了。",
    "这个月和「{name}」待了 {time}，不多不少，刚好合一把铁镐的耐久。",
    "本月最常用的是「{name}」，{time}，稳稳占着主手栏第一格。",
    "「{name}」这个月陪你 {time}，配得上一个「常驻主手」。",
    "一个月下来「{name}」排在前面，{time}，发挥比附魔台还稳。",
    "「{name}」用 {time} 拿了本月第一，这个月的方块没白挖。",
    "和「{name}」一个月打了 {time} 的交道，算是熟面孔村民了。",
];
const MONTH_LIGHT: &[&str] = &[
    "这个月最常用的「{name}」只用了 {time}，浅浅挖两格，刚刚好。",
    "本月「{name}」也就 {time}，这个月很省耐久嘛。",
    "「{name}」以 {time} 拿了本月头名，露个脸就走，跟末影人似的。",
    "「{name}」占了 {time} 就拿了本月第一，竞争像开了和平模式。",
    "这个月和「{name}」相处 {time}，点到为止，像空背包一样清爽。",
    "本月「{name}」凭 {time} 稳居榜首，走的是极简风，背包空空。",
    "「{name}」这个月只花了 {time}，算是本月的轻量冠军，比羽毛还轻。",
    "一个月里最常打开的是「{name}」，{time}，耐久几乎没掉。",
];
const MONTH_TINY: &[&str] = &[
    "这个月最常用的「{name}」也才 {time}，几乎没怎么碰电脑，工作台都快落灰了。",
    "「{name}」靠 {time} 拿下本月第一，这个月大家都很佛系，怪物都没刷几只。",
    "一个月总共才一小会儿，「{name}」用 {time} 就成了本月冠军，一块牛排还没烤熟呢。",
    "「{name}」以 {time} 登顶，这个月的屏幕时间约等于零，红石电路都没通电。",
    "本月头名「{name}」，{time}，看来这个月忙着去下界了。",
    "「{name}」这个月只露了 {time} 的脸，和电脑不太熟，连个火把都没点亮。",
    "屏幕上这个月总共没亮多久，「{name}」凭 {time} 就拿走第一名，连一把石镐都还没合出来。",
    "「{name}」用 {time} 拿了本月冠军，Echo 几乎没等到你，差点以为你去下界了。",
];

fn lines(mode: Mode, tier: usize) -> &'static [&'static str] {
    match (mode, tier) {
        (Mode::Day, 0) => DAY_LONG,
        (Mode::Day, 1) => DAY_MID,
        (Mode::Day, 2) => DAY_LIGHT,
        (Mode::Day, _) => DAY_TINY,
        (Mode::Week, 0) => WEEK_LONG,
        (Mode::Week, 1) => WEEK_MID,
        (Mode::Week, 2) => WEEK_LIGHT,
        (Mode::Week, _) => WEEK_TINY,
        (Mode::Month, 0) => MONTH_LONG,
        (Mode::Month, 1) => MONTH_MID,
        (Mode::Month, 2) => MONTH_LIGHT,
        (Mode::Month, _) => MONTH_TINY,
    }
}

/// 文案的随机种子：期间第一天 + 模式 + 第一名应用。同一个期间、同一个头名保持稳定。
pub fn quip_seed(first: time::Date, mode: u8, top: Option<Option<i64>>) -> u64 {
    let day = first.to_julian_day() as u64;
    let app = top.flatten().unwrap_or(0) as u64;
    day.wrapping_mul(1_000_003) ^ (u64::from(mode) << 32) ^ app.wrapping_mul(0x9E37_79B9_7F4A_7C15)
}

/// splitmix64 的混合函数：把相邻的种子打散成看起来随机的下标。
fn mix(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// 计算每块的像素位置；`width` / `height` 是拼图区域大小。块之间留 [`GAP`] 的间隙。
/// 区域太小时返回空 vec 或宽高为 0 的块（界面侧按尺寸决定是否画文字）。
pub fn layout(blocks: &[TreemapBlock], width: f32, height: f32) -> Vec<Rect> {
    if width <= 0.0 || height <= 0.0 {
        return Vec::new();
    }
    let weights: Vec<f64> = blocks
        .iter()
        .map(|b| b.secs.max(0) as f64)
        .filter(|w| *w > 0.0)
        .collect();
    if weights.len() != blocks.len() {
        // 理论上 blocks 里不会有时长为 0 的项；防御一下，按原顺序跳过它们会导致下标错位
        return Vec::new();
    }
    let raw = squarify(&weights, f64::from(width), f64::from(height));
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
fn squarify(weights: &[f64], width: f64, height: f64) -> Vec<RawRect> {
    let mut out = Vec::with_capacity(weights.len());
    let total: f64 = weights.iter().sum();
    if weights.is_empty() || total <= 0.0 || width <= 0.0 || height <= 0.0 {
        return out;
    }
    // 把权重换算成面积（总面积 = width × height）
    let scale = width * height / total;
    let areas: Vec<f64> = weights.iter().map(|w| w * scale).collect();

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
        while end < areas.len() && areas[end] > 0.0 {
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
        assert!(b[..12].iter().all(|x| !x.other && x.app_id.is_some()));
        let other = b.last().unwrap();
        assert!(other.other && other.app_id.is_none());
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
        assert!(b.iter().all(|x| !x.other));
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
        assert!(b[1].other);
        assert_eq!(b[1].secs, 90);
    }

    #[test]
    fn first_app_is_kept_even_when_everything_is_tiny() {
        // 100 个应用各 10 秒：每个都只占 1%，第一名仍保留，其余全部并入「其他」
        let apps: Vec<AppRow> = (0..100).map(|i| row(i + 1, 10, "Many")).collect();
        let b = blocks(&apps);
        assert_eq!(b.len(), 2);
        assert_eq!(b[0].app_id, Some(1));
        assert!(b[1].other);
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

    fn block(name: &str, secs: i64) -> TreemapBlock {
        TreemapBlock {
            app_id: Some(1),
            name: name.into(),
            secs,
            share: 1.0,
            duration: format_duration(secs),
            percent: "100%".into(),
            other: false,
        }
    }

    #[test]
    fn quip_is_empty_without_blocks() {
        for mode in [Mode::Day, Mode::Week, Mode::Month] {
            assert_eq!(quip(&[], 1, mode), "");
        }
    }

    #[test]
    fn quip_mentions_top_app_and_duration() {
        let b = block("微信", 4 * 3600 + 15 * 60);
        for mode in [Mode::Day, Mode::Week, Mode::Month] {
            for seed in 0..20 {
                let q = quip(&b_slice(&b), seed, mode);
                assert!(q.contains("「微信」"), "{q}");
                assert!(q.contains("4 小时 15 分"), "{q}");
            }
        }
    }

    fn b_slice(b: &TreemapBlock) -> Vec<TreemapBlock> {
        vec![b.clone()]
    }

    #[test]
    fn quip_matches_the_period_wording() {
        // 周 / 月不能出现「今天」「今日」，日可以说
        let long = block("微信", 25 * 3600);
        let week = block("微信", 10 * 3600);
        for seed in 0..200u64 {
            let q = quip(&b_slice(&long), seed, Mode::Month);
            assert!(!q.contains("今天") && !q.contains("今日"), "月：{q}");
            let q = quip(&b_slice(&week), seed, Mode::Week);
            assert!(!q.contains("今天") && !q.contains("今日"), "周：{q}");
        }
    }

    #[test]
    fn quip_varies_with_seed_and_stays_within_its_tone() {
        for mode in [Mode::Day, Mode::Week, Mode::Month] {
            let top = block("微信", 40 * 3600);
            let mut got = std::collections::HashSet::new();
            for seed in 0..64u64 {
                got.insert(quip(&b_slice(&top), seed, mode));
            }
            assert!(got.len() > 1, "同一个档位里应能随机挑到不同文案");
            assert_eq!(quip(&b_slice(&top), 7, mode), quip(&b_slice(&top), 7, mode));
        }

        // 同样 5 小时：日算用得多、周算一般、月算少
        let five = block("微信", 5 * 3600);
        let mut seen = std::collections::HashSet::new();
        for seed in 0..64u64 {
            seen.insert(quip(&b_slice(&five), seed, Mode::Day));
            seen.insert(quip(&b_slice(&five), seed, Mode::Week));
            seen.insert(quip(&b_slice(&five), seed, Mode::Month));
        }
        assert!(seen.len() > 3, "不同模式的文案应各不相同");
        assert_eq!(tier(5 * 3600, Mode::Day), 0);
        assert_eq!(tier(5 * 3600, Mode::Week), 1);
        assert_eq!(tier(5 * 3600, Mode::Month), 2);
        let tiny = block("记事本", 3 * 60);
        assert_eq!(tier(tiny.secs, Mode::Day), 3);
        for seed in 0..64u64 {
            let q = quip(&b_slice(&tiny), seed, Mode::Day);
            assert!(
                q.contains("「记事本」") && q.contains(&tiny.duration),
                "{q}"
            );
            assert!(
                DAY_TINY.iter().any(|t| {
                    t.replace("{name}", "记事本")
                        .replace("{time}", &tiny.duration)
                        == q
                }),
                "时间很少时应落在 DAY_TINY 这一档：{q}"
            );
        }
    }

    #[test]
    fn quip_ignores_the_other_block() {
        let mut b = block("微信", 4 * 3600);
        b.other = false;
        let mut other = block("其他", 10);
        other.other = true;
        other.app_id = None;
        let alone = quip(std::slice::from_ref(&b), 11, Mode::Day);
        let q = quip(&[b, other], 11, Mode::Day);
        assert!(q.contains("「微信」"), "{q}");
        // 有没有「其他」块，文案必须完全一样（文案只取第一块的名称与时长分档）
        assert_eq!(q, alone, "加上「其他」块不应改变文案");
    }

    #[test]
    fn every_quip_pool_has_at_least_eight_lines_per_mode() {
        for mode in [Mode::Day, Mode::Week, Mode::Month] {
            for t in 0..4 {
                assert!(lines(mode, t).len() >= 8, "{mode:?} 第 {t} 档文案太少");
            }
        }
    }
}
