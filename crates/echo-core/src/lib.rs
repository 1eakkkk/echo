//! Echo 的纯逻辑层：数据库、统计、日期换算、配置和 IPC 协议。
//!
//! 这里没有任何 Win32 依赖，所有逻辑都可以直接单元测试。
//!
//! 隐私红线：本 crate 的任何结构都只保存「计数」，不保存按键内容或按键顺序。

pub mod config;
pub mod daytime;
pub mod db;
pub mod ipc;
pub mod log;
pub mod model;
pub mod paths;
pub mod stats;

pub use db::{Db, DbError};
