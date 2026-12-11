//! 数据目录：默认 `%LOCALAPPDATA%\Echo`，可用环境变量 `ECHO_DATA_DIR` 覆盖（测试用）。
//!
//! ```text
//! <data_dir>\echo.db
//! <data_dir>\config.toml
//! <data_dir>\logs\
//! ```

use std::io;
use std::path::PathBuf;

/// 覆盖数据目录的环境变量。
pub const DATA_DIR_ENV: &str = "ECHO_DATA_DIR";

pub const DB_FILE: &str = "echo.db";
pub const CONFIG_FILE: &str = "config.toml";
pub const LOGS_DIR: &str = "logs";

/// 数据目录（不保证存在，需要时调用 [`ensure_dirs`]）。
pub fn data_dir() -> io::Result<PathBuf> {
    if let Some(dir) = std::env::var_os(DATA_DIR_ENV).filter(|v| !v.is_empty()) {
        return Ok(PathBuf::from(dir));
    }
    match std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
        Some(base) => Ok(PathBuf::from(base).join("Echo")),
        None => Err(io::Error::new(
            io::ErrorKind::NotFound,
            "环境变量 LOCALAPPDATA 不存在",
        )),
    }
}

pub fn db_path() -> io::Result<PathBuf> {
    Ok(data_dir()?.join(DB_FILE))
}

pub fn config_path() -> io::Result<PathBuf> {
    Ok(data_dir()?.join(CONFIG_FILE))
}

pub fn logs_dir() -> io::Result<PathBuf> {
    Ok(data_dir()?.join(LOGS_DIR))
}

/// 创建数据目录和 `logs\`，返回数据目录。
pub fn ensure_dirs() -> io::Result<PathBuf> {
    let dir = data_dir()?;
    std::fs::create_dir_all(dir.join(LOGS_DIR))?;
    Ok(dir)
}
