//! 设置页：目前只有「外观」（强调色、主题）。

use std::rc::Rc;

use slint::ComponentHandle;

use crate::app::AppCtx;
use crate::{AppWindow, SettingsData, theme};

pub fn setup(ui: &AppWindow, ctx: &Rc<AppCtx>) {
    let data = ui.global::<SettingsData>();
    {
        let cfg = ctx.config();
        data.set_accent_index(cfg.appearance.accent.index() as i32);
        data.set_theme_index(theme::theme_mode_index(cfg.appearance.theme));
    }

    let (weak, c) = (ui.as_weak(), ctx.clone());
    data.on_set_accent(move |i| {
        let Some(ui) = weak.upgrade() else { return };
        ui.global::<SettingsData>().set_accent_index(i);
        c.update_config(|cfg| cfg.appearance.accent = theme::accent_from_index(i));
        theme::apply(&ui, &c.config().appearance);
    });

    let (weak, c) = (ui.as_weak(), ctx.clone());
    data.on_set_theme(move |i| {
        let Some(ui) = weak.upgrade() else { return };
        ui.global::<SettingsData>().set_theme_index(i);
        c.update_config(|cfg| cfg.appearance.theme = theme::theme_mode_from_index(i));
        theme::apply(&ui, &c.config().appearance);
    });
}
