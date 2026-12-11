//! 主页页（施工中）。页面开发者从这里开始：在 `ui/pages/home.slint` 的 `HomeData` 里
//! 加属性 / 回调，在这里填数据。

use std::rc::Rc;

use slint::ComponentHandle;

use crate::app::AppCtx;
use crate::{AppWindow, HomeData, Page};

pub fn setup(ui: &AppWindow, ctx: &Rc<AppCtx>) {
    let weak = ui.as_weak();
    ctx.on_page_shown(move |page| {
        if page != Page::Home {
            return;
        }
        let Some(ui) = weak.upgrade() else { return };
        // TODO(阶段 3)：查询数据并写入 HomeData
        ui.global::<HomeData>().set_loading(false);
    });
}
