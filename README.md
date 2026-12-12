# Echo

> **你和 Windows 的每一天，都值得被记住。**

Echo 是一款 Windows 上的数字生活日记。它安静地记录你每天用了哪些应用、敲了多少次键盘、鼠标走了多远，再用好看、温暖的方式讲给你听。它会在每天第一次见面时道一声早安，在你坐久了时提醒你歇一歇，也会为你的里程碑庆祝。

陪你一起的是吉祥物 **波波 (Bobo)**：一团有了生命的回声。

- 原生 Rust + Slint，界面按需启动；后台常驻工作集目标 < 8 MB
- 数据只保存在本地，只计数、不记录输入内容
- 仅支持 Windows 10 1903+ / Windows 11，按用户安装

## 开发进度

主要功能已有实现，当前重点是删除与排除规则、统计一致性和安装版验收。下一项任务见[开发路线图](docs/ROADMAP.md)。

```powershell
powershell -NoProfile -File scripts/check.ps1    # 格式、Clippy、工作区测试
powershell -NoProfile -File scripts/package.ps1  # 需 Inno Setup 6.3+
```

打包和升级验证见[安装说明](installer/README.md)。Toast 和 `echo://` 依赖安装时注册的系统入口，不能只靠运行构建目录里的 exe 验收。

## 文档

| 文档 | 内容 |
|---|---|
| [docs/PRODUCT.md](docs/PRODUCT.md) | 产品方案：定位、功能、仪式、提醒、报告、成就、隐私 |
| [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | 技术架构：进程模型、采集、数据模型、界面技术、安装 |
| [docs/DESIGN.md](docs/DESIGN.md) | 设计系统：原则、颜色、字体、组件、页面内容 |
| [docs/TESTING.md](docs/TESTING.md) | Windows 手动验收清单与回归场景 |
| [docs/perf.md](docs/perf.md) | 安装版性能目标、测量方法和记录 |
| [docs/spikes.md](docs/spikes.md) | 窗口、字体、后台采集、Toast、出图与仪式卡片的技术决策 |
| [design/mascot/BRIEF.md](design/mascot/BRIEF.md) | 吉祥物「波波」设定 |
