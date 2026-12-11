//! 键盘统计页（施工中）。页面开发者从这里开始：在 `ui/pages/keyboard.slint` 的 `KeyboardData` 里
//! 加属性 / 回调，在这里填数据。

use std::rc::Rc;

use slint::ComponentHandle;

use crate::app::AppCtx;
use crate::{AppWindow, KeyboardData, Page};

pub fn setup(ui: &AppWindow, ctx: &Rc<AppCtx>) {
    let weak = ui.as_weak();
    ctx.on_page_shown(move |page| {
        if page != Page::Keyboard {
            return;
        }
        let Some(ui) = weak.upgrade() else { return };
        // TODO(阶段 3)：查询数据并写入 KeyboardData
        ui.global::<KeyboardData>().set_loading(false);
    });
}
