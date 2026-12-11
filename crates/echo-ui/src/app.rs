//! `AppCtx`：各页面共享的上下文（只读数据库、配置、daemon 管道客户端、页面切换事件）。
//!
//! 界面进程只读数据库；要改的东西（设置）写 config.toml，再通知 daemon 重新加载。

use std::cell::{Ref, RefCell};
use std::io;
use std::path::PathBuf;
use std::rc::Rc;

use echo_core::Db;
use echo_core::config::Config;
use echo_core::ipc::{Request, Response};

use crate::Page;

type PageListener = Box<dyn Fn(Page)>;

#[allow(
    dead_code,
    reason = "数据库 / 管道是给页面开发者用的公共接口，页面接入前暂未使用"
)]
pub struct AppCtx {
    config_path: Option<PathBuf>,
    config: RefCell<Config>,
    db_path: Option<PathBuf>,
    /// 第一次用到时才打开；打不开（daemon 还没建库）时下次再试
    db: RefCell<Option<Db>>,
    pub pipe: PipeClient,
    page_listeners: RefCell<Vec<PageListener>>,
}

impl AppCtx {
    pub fn load() -> Rc<Self> {
        let config_path = echo_core::paths::config_path().ok();
        let config = config_path
            .as_deref()
            .map(Config::load_or_default)
            .unwrap_or_default();
        Rc::new(AppCtx {
            config_path,
            config: RefCell::new(config),
            db_path: echo_core::paths::db_path().ok(),
            db: RefCell::new(None),
            pipe: PipeClient::new(),
            page_listeners: RefCell::new(Vec::new()),
        })
    }

    /// 当前配置（只读借用，别跨回调持有）。
    pub fn config(&self) -> Ref<'_, Config> {
        self.config.borrow()
    }

    /// 修改配置：写回 config.toml，并通知 daemon 重新加载。保存失败返回 false（内存里的修改仍然生效）。
    pub fn update_config(&self, f: impl FnOnce(&mut Config)) -> bool {
        let snapshot = {
            let mut cfg = self.config.borrow_mut();
            f(&mut cfg);
            cfg.clone()
        };
        let Some(path) = &self.config_path else {
            return false;
        };
        match snapshot.save(path) {
            Ok(()) => {
                if let Err(e) = self.pipe.request(&Request::ReloadConfig) {
                    echo_core::log_info!("通知 daemon 重新加载配置失败（可能没在运行）：{e}");
                }
                true
            }
            Err(e) => {
                echo_core::log_error!("保存配置失败：{e}");
                false
            }
        }
    }

    #[allow(dead_code, reason = "页面接入数据后使用")]
    /// 用只读数据库做查询。数据库还不存在 / 打不开时返回 `None`（页面应显示空状态）。
    pub fn with_db<R>(&self, f: impl FnOnce(&Db) -> R) -> Option<R> {
        let mut slot = self.db.borrow_mut();
        if slot.is_none() {
            let path = self.db_path.as_ref()?;
            match Db::open_readonly(path) {
                Ok(db) => *slot = Some(db),
                Err(e) => {
                    echo_core::log_warn!("打开数据库失败：{e}");
                    return None;
                }
            }
        }
        slot.as_ref().map(f)
    }

    /// 页面被切换到前台时回调（第一次显示时加载数据、每次进入时刷新等）。
    pub fn on_page_shown(&self, f: impl Fn(Page) + 'static) {
        self.page_listeners.borrow_mut().push(Box::new(f));
    }

    pub(crate) fn page_shown(&self, page: Page) {
        for f in self.page_listeners.borrow().iter() {
            f(page);
        }
    }
}

/// 与 daemon 的命名管道客户端（占位）。
///
/// 协议见 `echo_core::ipc`：一行一个 JSON。管道名按用户区分（`pipe_name_for_current_user`）。
/// 真正的连接（ROADMAP 阶段 3）接入前，`request` 一律返回 `NotConnected`，页面按「daemon 未运行」处理。
#[allow(dead_code, reason = "管道客户端接入前暂未使用")]
pub struct PipeClient {
    name: String,
}

impl PipeClient {
    fn new() -> Self {
        PipeClient {
            name: echo_core::ipc::pipe_name_for_current_user(),
        }
    }

    #[allow(dead_code, reason = "管道客户端接入前暂未使用")]
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn request(&self, _req: &Request) -> io::Result<Response> {
        Err(io::Error::new(
            io::ErrorKind::NotConnected,
            "管道客户端尚未接入",
        ))
    }
}
