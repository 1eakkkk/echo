//! 外观设置。保存后统一从实际配置刷新选中项，主窗口、卡片与报告共用主题计算。

use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use echo_core::config::{Appearance, FontSize, format_hex_color, parse_hex_color};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::app::AppCtx;
use crate::{AppWindow, SettingsData, Theme, fonts, theme};

const DEFAULT_LABEL: &str = "默认字体";

fn family_label(appearance: &Appearance) -> SharedString {
    let family = fonts::resolve_family(appearance.font_family.as_deref());
    if family == fonts::default_family() {
        DEFAULT_LABEL.into()
    } else {
        family.into()
    }
}

pub(super) fn load(data: &SettingsData<'_>, appearance: &Appearance) {
    data.set_accent_index(appearance.accent.index() as i32);
    let custom = appearance
        .custom_accent
        .as_deref()
        .and_then(parse_hex_color);
    data.set_custom_accent_active(custom.is_some());
    if let Some(rgb) = custom {
        data.set_custom_accent_hex(format_hex_color(rgb).into());
    }
    data.set_custom_accent_error(SharedString::default());
    data.set_theme_index(theme::theme_mode_index(appearance.theme));
    data.set_font_size_index(appearance.font_size.index() as i32);
    data.set_font_label(family_label(appearance));
}

fn update(ui: &AppWindow, ctx: &AppCtx, edit: impl FnOnce(&mut Appearance)) {
    let saved = ctx.update_config(|cfg| edit(&mut cfg.appearance));
    let appearance = &ctx.config().appearance;
    let data = ui.global::<SettingsData>();
    load(&data, appearance);
    data.set_appearance_failed(!saved);
    if saved {
        theme::apply(ui, appearance);
    }
    if !data.get_custom_accent_active() {
        let color = ui.global::<Theme>().get_accent();
        data.set_custom_accent_hex(
            format_hex_color((color.red(), color.green(), color.blue())).into(),
        );
    }
}

// 按需生成菜单。当前值单独显示，过滤时不会和列表下标错位。
fn filter_fonts(ui: &AppWindow, query: &str) {
    let data = ui.global::<SettingsData>();
    let query = query.trim().to_lowercase();
    let default = fonts::default_family();
    let labels: Vec<SharedString> = std::iter::once(DEFAULT_LABEL.into())
        .chain(
            fonts::installed_families()
                .iter()
                .filter(|name| !name.eq_ignore_ascii_case(default))
                .map(|name| SharedString::from(name.as_str())),
        )
        .filter(|label| query.is_empty() || label.to_lowercase().contains(&query))
        .collect();
    let selected = data.get_font_label();
    data.set_font_index(
        labels
            .iter()
            .position(|name| *name == selected)
            .map_or(-1, |i| i as i32),
    );
    data.set_font_options(ModelRc::new(VecModel::from(labels)));
}

pub(super) fn setup(ui: &AppWindow, ctx: &Rc<AppCtx>) {
    let data = ui.global::<SettingsData>();
    data.set_default_font_name(fonts::default_family().into());
    let accent_gen = Arc::new(AtomicU64::new(0));

    let (weak, c, epoch) = (ui.as_weak(), ctx.clone(), accent_gen.clone());
    data.on_set_accent(move |i| {
        let Some(ui) = weak.upgrade() else { return };
        epoch.fetch_add(1, Ordering::Relaxed);
        update(&ui, &c, |a| {
            a.accent = theme::accent_from_index(i);
            a.custom_accent = None;
        });
    });

    let (weak, c, epoch) = (ui.as_weak(), ctx.clone(), accent_gen.clone());
    data.on_set_custom_accent(move |hex| {
        let Some(ui) = weak.upgrade() else { return };
        epoch.fetch_add(1, Ordering::Relaxed);
        let Some(rgb) = parse_hex_color(&hex) else {
            ui.global::<SettingsData>()
                .set_custom_accent_error("请输入六位颜色代码，例如 #F27A3E".into());
            return;
        };
        update(&ui, &c, |a| a.custom_accent = Some(format_hex_color(rgb)));
    });

    // 颜色选择器异步返回，期间发生的预设切换或手动编辑优先。
    let (weak, epoch) = (ui.as_weak(), accent_gen.clone());
    data.on_pick_custom_accent(move || {
        let Some(ui) = weak.upgrade() else { return };
        let data = ui.global::<SettingsData>();
        if data.get_picking_color() {
            return;
        }
        let initial = ui.global::<Theme>().get_accent();
        let rgb = (initial.red(), initial.green(), initial.blue());
        let expected = epoch.load(Ordering::Relaxed);
        let (weak, epoch) = (ui.as_weak(), epoch.clone());
        data.set_picking_color(true);
        let result = std::thread::Builder::new()
            .name("color-picker".into())
            .spawn(move || {
                let picked = theme::pick_color_dialog(rgb);
                let _ = weak.upgrade_in_event_loop(move |ui| {
                    let data = ui.global::<SettingsData>();
                    data.set_picking_color(false);
                    if let Some(rgb) = picked
                        && epoch.load(Ordering::Relaxed) == expected
                    {
                        data.invoke_set_custom_accent(format_hex_color(rgb).into());
                    }
                });
            });
        if result.is_err() {
            data.set_picking_color(false);
            data.set_custom_accent_error("无法打开拾色器，请输入颜色代码。".into());
        }
    });
    data.on_edit_accent(move || {
        accent_gen.fetch_add(1, Ordering::Relaxed);
    });

    let (weak, c) = (ui.as_weak(), ctx.clone());
    data.on_set_theme(move |i| {
        if let Some(ui) = weak.upgrade() {
            update(&ui, &c, |a| a.theme = theme::theme_mode_from_index(i));
        }
    });

    data.set_font_size_options(ModelRc::new(VecModel::from(
        FontSize::ALL
            .iter()
            .map(|s| SharedString::from(s.label()))
            .collect::<Vec<_>>(),
    )));
    let weak = ui.as_weak();
    data.on_filter_fonts(move |query| {
        if let Some(ui) = weak.upgrade() {
            filter_fonts(&ui, &query);
        }
    });

    let (weak, c) = (ui.as_weak(), ctx.clone());
    data.on_set_font(move |i| {
        let Some(ui) = weak.upgrade() else { return };
        let Some(name) = ui
            .global::<SettingsData>()
            .get_font_options()
            .row_data(i as usize)
        else {
            return;
        };
        let family = (name != DEFAULT_LABEL).then(|| name.to_string());
        update(&ui, &c, |a| a.font_family = family);
        filter_fonts(&ui, "");
    });

    let (weak, c) = (ui.as_weak(), ctx.clone());
    data.on_set_font_size(move |i| {
        if let Some(ui) = weak.upgrade() {
            update(&ui, &c, |a| a.font_size = FontSize::from_index(i as usize));
        }
    });
}
