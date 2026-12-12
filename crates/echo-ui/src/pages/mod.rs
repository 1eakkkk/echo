//! 每个页面一个模块，各自只碰自己的 `<Page>Data` 全局，互不依赖，方便并行开发。
//!
//! 约定：`pub fn setup(ui: &AppWindow, ctx: &Rc<AppCtx>)` —— 只做连接（设置初值、挂回调、
//! 订阅 `ctx.on_page_shown`），耗时的查询放到页面第一次显示时。

use std::rc::Rc;

use crate::AppWindow;
use crate::app::AppCtx;

pub mod achievement;
pub mod home;
pub mod keyboard;
pub mod notifications;
pub mod report;
pub mod screen;
pub mod settings;

pub fn setup_all(ui: &AppWindow, ctx: &Rc<AppCtx>) {
    home::setup(ui, ctx);
    screen::setup(ui, ctx);
    keyboard::setup(ui, ctx);
    notifications::setup(ui, ctx);
    settings::setup(ui, ctx);
    report::setup(ui, ctx);
    achievement::setup(ui, ctx);
}
