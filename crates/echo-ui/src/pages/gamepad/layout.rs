//! 标准手柄热力图布局定义（18.0u × 11.5u，与 `gamepad-heatmap.slint` 的 360 × 230 轮廓 1:20 严格对齐）。
//!
//! 仅改变显示标签（Xbox / PlayStation / Switch），底层始终映射同一个 0–15 逻辑键码。

use echo_core::model::GamepadButton;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LayoutPreset {
    #[default]
    Xbox,
    PlayStation,
    Switch,
}

impl LayoutPreset {
    pub fn from_index(i: i32) -> Self {
        match i {
            1 => Self::PlayStation,
            2 => Self::Switch,
            _ => Self::Xbox,
        }
    }

    pub fn index(self) -> i32 {
        match self {
            Self::Xbox => 0,
            Self::PlayStation => 1,
            Self::Switch => 2,
        }
    }
}

pub struct ControlDef {
    pub button: GamepadButton,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub round: bool,
    pub stick: bool,
    pub shoulder: bool,
    /// `(Xbox, PlayStation, Switch)` 简短键帽标签
    pub labels: [&'static str; 3],
    /// 排行列表里的简洁角色说明（不与左侧键帽重复）
    pub role: &'static str,
    /// `(Xbox, PlayStation, Switch)` 完整显示名（tooltip 与「最常按」）
    pub names: [&'static str; 3],
}

impl ControlDef {
    pub fn label(&self, preset: LayoutPreset) -> &'static str {
        self.labels[preset.index() as usize]
    }

    pub fn name(&self, preset: LayoutPreset) -> &'static str {
        self.names[preset.index() as usize]
    }
}

/// 16 个标准手柄控件的位置、形状和三套键帽标签（画布 18u × 11.5u）。
pub const CONTROLS: &[ControlDef] = &[
    // 顶部扳机与肩键（紧贴机身顶部肩弧）
    ControlDef {
        button: GamepadButton::LeftTrigger,
        x: 3.1,
        y: 0.28,
        w: 2.7,
        h: 0.96,
        round: false,
        stick: false,
        shoulder: true,
        labels: ["LT", "L2", "ZL"],
        role: "左扳机",
        names: ["左扳机 LT", "左扳机 L2", "左扳机 ZL"],
    },
    ControlDef {
        button: GamepadButton::RightTrigger,
        x: 12.2,
        y: 0.28,
        w: 2.7,
        h: 0.96,
        round: false,
        stick: false,
        shoulder: true,
        labels: ["RT", "R2", "ZR"],
        role: "右扳机",
        names: ["右扳机 RT", "右扳机 R2", "右扳机 ZR"],
    },
    ControlDef {
        button: GamepadButton::LeftShoulder,
        x: 2.55,
        y: 1.36,
        w: 3.55,
        h: 0.92,
        round: false,
        stick: false,
        shoulder: true,
        labels: ["LB", "L1", "L"],
        role: "左肩键",
        names: ["左肩键 LB", "左肩键 L1", "左肩键 L"],
    },
    ControlDef {
        button: GamepadButton::RightShoulder,
        x: 11.9,
        y: 1.36,
        w: 3.55,
        h: 0.92,
        round: false,
        stick: false,
        shoulder: true,
        labels: ["RB", "R1", "R"],
        role: "右肩键",
        names: ["右肩键 RB", "右肩键 R1", "右肩键 R"],
    },
    // 左摇杆（嵌入圆心 4.5u, 4.7u 的 2.5u 凹槽内）
    ControlDef {
        button: GamepadButton::LeftThumb,
        x: 3.55,
        y: 3.75,
        w: 1.9,
        h: 1.9,
        round: true,
        stick: true,
        shoulder: false,
        labels: ["LS", "L3", "L3"],
        role: "左摇杆按下",
        names: ["左摇杆按下 LS", "左摇杆按下 L3", "左摇杆按下 L3"],
    },
    // 十字键（嵌入圆心 6.7u, 6.7u 的 2.7u 圆盘内，与中心桥接连成一体）
    ControlDef {
        button: GamepadButton::DpadUp,
        x: 6.32,
        y: 5.56,
        w: 0.76,
        h: 0.82,
        round: false,
        stick: false,
        shoulder: false,
        labels: ["↑", "↑", "↑"],
        role: "十字键 · 上",
        names: ["十字键 上", "十字键 上", "十字键 上"],
    },
    ControlDef {
        button: GamepadButton::DpadDown,
        x: 6.32,
        y: 7.02,
        w: 0.76,
        h: 0.82,
        round: false,
        stick: false,
        shoulder: false,
        labels: ["↓", "↓", "↓"],
        role: "十字键 · 下",
        names: ["十字键 下", "十字键 下", "十字键 下"],
    },
    ControlDef {
        button: GamepadButton::DpadLeft,
        x: 5.56,
        y: 6.32,
        w: 0.82,
        h: 0.76,
        round: false,
        stick: false,
        shoulder: false,
        labels: ["←", "←", "←"],
        role: "十字键 · 左",
        names: ["十字键 左", "十字键 左", "十字键 左"],
    },
    ControlDef {
        button: GamepadButton::DpadRight,
        x: 7.02,
        y: 6.32,
        w: 0.82,
        h: 0.76,
        round: false,
        stick: false,
        shoulder: false,
        labels: ["→", "→", "→"],
        role: "十字键 · 右",
        names: ["十字键 右", "十字键 右", "十字键 右"],
    },
    // 中央功能键（关于 x = 9.0u 对称）
    ControlDef {
        button: GamepadButton::Back,
        x: 7.12,
        y: 4.55,
        w: 1.48,
        h: 0.76,
        round: true,
        stick: false,
        shoulder: false,
        labels: ["View", "Share", "−"],
        role: "视图 / 返回",
        names: ["视图键 View", "创建键 Share", "减号键 −"],
    },
    ControlDef {
        button: GamepadButton::Start,
        x: 9.4,
        y: 4.55,
        w: 1.48,
        h: 0.76,
        round: true,
        stick: false,
        shoulder: false,
        labels: ["Menu", "Opt", "+"],
        role: "菜单 / 暂停",
        names: ["菜单键 Menu", "选项键 Options", "加号键 +"],
    },
    // 右侧动作键菱形（圆心 13.5u, 4.7u，与左摇杆对称）
    ControlDef {
        button: GamepadButton::North,
        x: 12.95,
        y: 3.15,
        w: 1.1,
        h: 1.1,
        round: true,
        stick: false,
        shoulder: false,
        labels: ["Y", "△", "X"],
        role: "动作键 · 上",
        names: ["Y 键", "△ 键", "X 键"],
    },
    ControlDef {
        button: GamepadButton::South,
        x: 12.95,
        y: 5.15,
        w: 1.1,
        h: 1.1,
        round: true,
        stick: false,
        shoulder: false,
        labels: ["A", "×", "B"],
        role: "动作键 · 下",
        names: ["A 键", "× 键", "B 键"],
    },
    ControlDef {
        button: GamepadButton::West,
        x: 11.95,
        y: 4.15,
        w: 1.1,
        h: 1.1,
        round: true,
        stick: false,
        shoulder: false,
        labels: ["X", "□", "Y"],
        role: "动作键 · 左",
        names: ["X 键", "□ 键", "Y 键"],
    },
    ControlDef {
        button: GamepadButton::East,
        x: 13.95,
        y: 4.15,
        w: 1.1,
        h: 1.1,
        round: true,
        stick: false,
        shoulder: false,
        labels: ["B", "○", "A"],
        role: "动作键 · 右",
        names: ["B 键", "○ 键", "A 键"],
    },
    // 右摇杆（嵌入圆心 11.3u, 6.7u 的 2.5u 凹槽内）
    ControlDef {
        button: GamepadButton::RightThumb,
        x: 10.35,
        y: 5.75,
        w: 1.9,
        h: 1.9,
        round: true,
        stick: true,
        shoulder: false,
        labels: ["RS", "R3", "R3"],
        role: "右摇杆按下",
        names: ["右摇杆按下 RS", "右摇杆按下 R3", "右摇杆按下 R3"],
    },
];

pub fn find(button: u8) -> Option<&'static ControlDef> {
    CONTROLS.iter().find(|c| c.button.code() == button)
}
