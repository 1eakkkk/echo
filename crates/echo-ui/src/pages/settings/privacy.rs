//! 隐私概览。从磁盘和实际 SQLCipher 连接确认状态，保存失败时不先行显示成功。
use echo_core::{Db, paths};
use slint::ComponentHandle;
use std::rc::Rc;

use crate::app::AppCtx;
use crate::{AppWindow, SettingsData};

pub(super) fn setup(ui: &AppWindow, ctx: &Rc<AppCtx>) {
    let d = ui.global::<SettingsData>();
    let weak = ui.as_weak();
    d.on_open_data_folder(move || {
        let Some(ui) = weak.upgrade() else { return };
        let ok = paths::data_dir().is_ok_and(|dir| {
            dir.is_dir()
                && std::process::Command::new("explorer.exe")
                    .arg(dir)
                    .spawn()
                    .is_ok()
        });
        ui.global::<SettingsData>().set_privacy_folder_error(
            if ok {
                ""
            } else {
                "无法打开数据目录，请检查目录权限。"
            }
            .into(),
        );
    });

    let (weak, c) = (ui.as_weak(), ctx.clone());
    d.on_change_encryption(move || {
        let Some(ui) = weak.upgrade() else { return };
        let d = ui.global::<SettingsData>();
        if !d.get_confirm_encryption() || !d.get_database_ready() || d.get_data_busy() {
            return;
        }
        let enable = !d.get_database_encrypted();
        d.set_database_busy(true);
        d.set_database_failed(false);
        d.set_database_message("".into());
        // UI 缓存和旧查询线程可能各自持有独立的只读 WAL 连接。
        c.release_database();
        super::invalidate_statistics();
        let weak = ui.as_weak();
        c.pipe.enqueue(move |pipe| {
            let result = super::guarded(|| crate::maintenance::change_database(pipe, enable));
            let verified = database_status();
            let _ = weak.upgrade_in_event_loop(move |ui| {
                let d = ui.global::<SettingsData>();
                d.set_database_busy(false);
                d.set_confirm_encryption(false);
                let problem = match result {
                    Ok(((), warning)) => warning,
                    Err(e) => Some(format!("转换失败。{e}")),
                };
                show_status(&ui, verified, problem);
                super::invalidate_statistics();
                super::refresh_after_changes(&ui);
            });
        });
    });
}

fn database_status() -> Result<bool, String> {
    let path = paths::db_path().map_err(|e| e.to_string())?;
    if !path.is_file() {
        return Err("尚未找到数据库，请先启动后台记录程序。".into());
    }
    Db::open_readonly(&path)
        .and_then(|db| db.is_encrypted())
        .map_err(|e| e.to_string())
}

fn show_status(ui: &AppWindow, result: Result<bool, String>, warning: Option<String>) {
    let d = ui.global::<SettingsData>();
    d.set_database_ready(result.is_ok());
    d.set_database_encrypted(matches!(result, Ok(true)));
    let error = result.err().or(warning);
    d.set_database_failed(error.is_some());
    d.set_database_message(error.unwrap_or_default().into());
}

pub(super) fn refresh(ui: &AppWindow, ctx: &AppCtx) {
    let d = ui.global::<SettingsData>();
    let cfg = ctx.read_config();
    d.set_privacy_config_error(cfg.is_none());
    d.set_privacy_checks(cfg.as_ref().is_some_and(|c| c.update.auto_check));
    d.set_privacy_scope(
        match &cfg {
            None => "待确认",
            Some(c) if c.record.allowlist_enabled => "白名单",
            Some(_) => "排除名单",
        }
        .into(),
    );
    let (status, detail, locked) = match cfg.as_ref().map(|c| &c.sync) {
        None => ("待确认", "配置不可读，无法确认同步状态。".to_owned(), false),
        Some(s) if !s.enabled || !s.is_configured() => (
            "未启用",
            if s.is_configured() {
                "已停止同步。此前的远端文件仍由你在存储服务中管理。"
            } else {
                "统计默认只存本机。Echo 不收集遥测数据。"
            }
            .to_owned(),
            false,
        ),
        Some(s) if s.end_to_end => {
            if matches!(
                echo_sync::store::load_credentials(s),
                Ok(Some((_, Some(_))))
            ) {
                (
                    "端到端加密",
                    format!("{} 收到加密文件。旧明文需另行清理。", s.provider.label()),
                    true,
                )
            } else {
                (
                    "需要密钥",
                    "无法读取恢复密钥，已停止同步。请重新配置。".to_owned(),
                    false,
                )
            }
        }
        Some(s) => (
            "未加密",
            format!(
                "{} 可读取应用名、使用时段、键鼠统计和部分设置。",
                s.provider.label()
            ),
            false,
        ),
    };
    d.set_privacy_sync(status.into());
    d.set_privacy_sync_detail(detail.into());
    d.set_privacy_sync_locked(locked);

    if d.get_database_busy() {
        return;
    }
    let weak = ui.as_weak();
    ctx.pipe.enqueue(move |_| {
        let verified = database_status();
        let _ = weak.upgrade_in_event_loop(move |ui| {
            let d = ui.global::<SettingsData>();
            if !d.get_database_busy() {
                let previous = (d.get_database_ready() && d.get_database_failed())
                    .then(|| d.get_database_message().to_string());
                show_status(&ui, verified, previous);
            }
        });
    });
}
