//! 提醒与仪式调度（阶段 4 实现：久坐、护眼、深夜、应用额度、早安 / 收工仪式）。
//!
//! 现在只有每分钟一次的 tick 钩子，daemon 在分钟变化时调用 [`Scheduler::on_minute`]。

use echo_core::config::Config;

/// 每分钟 tick 时能拿到的上下文。
pub struct Tick<'a> {
    pub now: i64,
    /// 正在记录且没有离开
    pub active: bool,
    pub config: &'a Config,
}

#[derive(Default)]
pub struct Scheduler {
    last_minute: i64,
}

impl Scheduler {
    pub fn on_minute(&mut self, tick: &Tick<'_>) {
        self.last_minute = tick.now;
        let _ = (tick.active, tick.config);
    }
}
