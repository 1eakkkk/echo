//! [`view::Card`] → Slint 的 `ReportCardData`（界面和离屏出图共用）。

use std::rc::Rc;

use slint::{ModelRc, SharedString, VecModel};

use super::view::{self, Card, Kind, Pose};
use crate::{BoboPose, ReportBar, ReportCardData, ReportCardKind, ReportRow};

fn model<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::from(Rc::new(VecModel::from(items)))
}

fn kind(k: Kind) -> ReportCardKind {
    match k {
        Kind::Cover => ReportCardKind::Cover,
        Kind::Highlights => ReportCardKind::Highlights,
        Kind::Total => ReportCardKind::Total,
        Kind::Apps => ReportCardKind::Apps,
        Kind::Busiest => ReportCardKind::Busiest,
        Kind::Latest => ReportCardKind::Latest,
        Kind::Keyboard => ReportCardKind::Keyboard,
        Kind::Mouse => ReportCardKind::Mouse,
        Kind::Summary => ReportCardKind::Summary,
    }
}

fn pose(p: Pose) -> BoboPose {
    match p {
        Pose::Glasses => BoboPose::Glasses,
        Pose::Wave => BoboPose::Wave,
        Pose::Celebrate => BoboPose::Celebrate,
    }
}

fn row(r: view::Row) -> ReportRow {
    ReportRow {
        label: r.label.into(),
        value: r.value.into(),
        sub: r.sub.into(),
        color_id: r.color_id,
        initial: r.initial.into(),
        share: r.share,
        keys: model(r.keys.into_iter().map(SharedString::from).collect()),
    }
}

pub fn to_slint(c: Card) -> ReportCardData {
    ReportCardData {
        kind: kind(c.kind),
        eyebrow: c.eyebrow.into(),
        index: c.index.into(),
        lead: c.lead.into(),
        hero_text: c.hero_text.into(),
        n1: c.n1,
        n1_decimals: c.n1_decimals,
        u1: c.u1.into(),
        show_n2: c.show_n2,
        n2: c.n2,
        u2: c.u2.into(),
        detail: c.detail.into(),
        chip: c.chip.into(),
        note: c.note.into(),
        rows: model(c.rows.into_iter().map(row).collect()),
        bars: model(
            c.bars
                .into_iter()
                .map(|b| ReportBar {
                    value: b.value,
                    label: b.label.into(),
                    highlight: b.highlight,
                })
                .collect(),
        ),
        marker: c.marker,
        ticks: model(c.ticks.into_iter().map(SharedString::from).collect()),
        bobo: pose(c.bobo),
        footer: c.footer.into(),
    }
}
