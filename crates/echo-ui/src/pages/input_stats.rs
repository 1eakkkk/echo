//! 键盘与手柄统计共用的日期、换算文案、百分比和分时图。

use echo_core::{convert, daytime};
use time::Date;

use super::screen::period::{Mode, Period as Span};

/// 两页共用日、周、月的下标顺序。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Period {
    Today,
    Week,
    Month,
}

impl Period {
    pub fn from_index(i: i32) -> Self {
        match i {
            1 => Period::Week,
            2 => Period::Month,
            _ => Period::Today,
        }
    }

    /// 换算文案里替换「今天」的词
    fn word(self) -> &'static str {
        match self {
            Period::Today => "今天",
            Period::Week => "本周",
            Period::Month => "这个月",
        }
    }
}

/// 期间的首尾逻辑日（周从周一开始；周、月包含今天之后的日子，没有数据而已）。
pub fn period_days(period: Period, today: Date) -> (Date, Date) {
    match period {
        Period::Today => (today, today),
        Period::Week => {
            let days = daytime::week_days(today);
            (days[0], days[6])
        }
        Period::Month => daytime::month_bounds(today),
    }
}

/// 切换到相邻的统计期间。回到今天时清空锚点，恢复实时刷新。
pub fn shift(period: Period, current: Option<Date>, today: Date, delta: i32) -> Option<Date> {
    if delta == 0 {
        return None;
    }
    let mode = match period {
        Period::Today => Mode::Day,
        Period::Week => Mode::Week,
        Period::Month => Mode::Month,
    };
    let span = Span::containing(mode, current.unwrap_or(today));
    let next = if delta < 0 { span.prev() } else { span.next() };
    if next.first.year() < 1970 {
        return current;
    }
    (next.last < today).then_some(next.first)
}

fn md(d: Date) -> String {
    format!("{}月{}日", u8::from(d.month()), d.day())
}

pub fn range_label(period: Period, first: Date, last: Date) -> String {
    match period {
        Period::Today => format!("今天 · {}", md(first)),
        Period::Week => format!("本周 · {} – {}", md(first), md(last)),
        Period::Month => format!("{} 年 {} 月", first.year(), u8::from(first.month())),
    }
}

/// 占比：一位小数（`3.2%`），太小时 `<0.1%`。
pub fn percent(share: f64) -> String {
    let p = share * 100.0;
    if p <= 0.0 {
        "0%".to_string()
    } else if p < 0.1 {
        "<0.1%".to_string()
    } else {
        let s = format!("{p:.1}");
        format!("{}%", s.strip_suffix(".0").unwrap_or(&s))
    }
}

/// 换算文案默认是按「今天」写的，周 / 月视图换成对应的词。
pub fn retime(line: String, period: Period) -> String {
    if period == Period::Today {
        line
    } else {
        line.replacen("今天", period.word(), 1)
    }
}

fn hour_range(h: usize) -> String {
    format!("{h}:00–{}:00", h + 1)
}

#[derive(Debug, Clone, PartialEq)]
pub struct HourView {
    /// 相对最忙那个小时（0–1）
    pub value: f32,
    pub tip: String,
}

pub fn hourly_chart(hourly: &[i64; 24]) -> (Vec<HourView>, String) {
    let hour_max = hourly.iter().copied().max().unwrap_or(0);
    let hours = hourly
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
        let h = hourly.iter().position(|&n| n == hour_max).unwrap_or(0);
        format!("最忙 {}", hour_range(h))
    } else {
        String::new()
    };

    (hours, peak_hour)
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::date;

    #[test]
    fn period_navigation_returns_to_live_on_the_current_period() {
        let today = date!(2027 - 01 - 01);
        for period in [Period::Today, Period::Week, Period::Month] {
            let previous = shift(period, None, today, -1).unwrap();
            assert!(previous < today);
            assert_eq!(shift(period, Some(previous), today, 1), None);
            assert_eq!(shift(period, Some(previous), today, 0), None);
        }
    }
}
