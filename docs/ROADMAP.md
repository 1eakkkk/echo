# Echo 执行路线图

> 这是开发的执行顺序。每个阶段都有明确的**交付物**和**验收标准**；做完一个阶段，在本文档里把对应条目勾上，再进入下一个阶段。
>
> 需求看 [PRODUCT.md](PRODUCT.md)，技术方案看 [ARCHITECTURE.md](ARCHITECTURE.md)，界面规范看 [DESIGN.md](DESIGN.md)。

## 环境

| 工具 | 状态 | 备注 |
|---|---|---|
| Rust | ✅ 1.94，`x86_64-pc-windows-msvc` | |
| Git | ✅ 2.42 | |
| codex CLI | ✅ | 用于生成插画，见 CLAUDE.md |
| Inno Setup 6 | ❌ 未安装 | 做安装包前安装：`winget install JRSoftware.InnoSetup` |
| Visual Studio Build Tools | 需确认 | MSVC 链接器和 Windows SDK；`rusqlite` 的 bundled 特性要编译 C 代码 |

依赖版本：开工时取各 crate 当时的最新稳定版（`slint` 1.x、`windows-sys`、`windows`、`rusqlite` 等），写入 workspace 的 `[workspace.dependencies]` 统一管理。

---

## 阶段 0：工程骨架

- [x] 0.1 建立 Cargo workspace：`crates/echo-core`、`crates/echo-daemon`、`crates/echo-ui`，按 ARCHITECTURE.md 第 3 节设置 release profile 和 `[[bin]]` 名称（`EchoDaemon.exe` / `Echo.exe`）。
- [x] 0.2 `rustfmt.toml`、clippy 规则（`-D warnings`），以及 `scripts/check.ps1`（依次跑 fmt、clippy、test）。
- [x] 0.3 `echo-core`：路径工具（数据目录 `%LOCALAPPDATA%\Echo`）和一个约 50 行的滚动文件日志。

**验收**：`cargo build --release` 通过，两个 exe 都能运行（此时还是空壳）；`scripts/check.ps1` 全绿。

---

## 阶段 1：技术验证（Spike）

每个 spike 都是 `spikes/` 下的独立小程序，目的是尽早暴露风险。结论写进 `docs/spikes.md`（做了什么、结果、数据、采用的做法）。

- [x] **S1 Slint 自绘窗口**（方案已定，待用户手动验证，见 docs/spikes.md）：
  - 用 `WM_NCCALCSIZE` 实现无系统标题栏，同时保留系统阴影、边缘缩放、Aero Snap，以及最大化按钮悬停时的贴靠布局菜单（`HTMAXBUTTON`）。
  - Win11 圆角；100% / 150% / 200% DPI 下的效果；多显示器之间拖动窗口。
  - 获取 HWND 的方式（Slint 的 winit 后端 accessor），以及窗口子类化的方式。
- [x] **S2 字体**（方案已定，待用户手动验证；字体授权待核对）：
  - 加载打包的 HarmonyOS Sans SC，检查中英文混排、字重，以及数字是否等宽。
  - 核对字体授权条款，确认可以随安装包分发。
  - 对比 Skia 渲染器和 FemtoVG 渲染器的文字质量和内存占用，选定一个。
- [ ] **S3 后台采集**：
  - 在仅消息窗口上用 Raw Input（`RIDEV_INPUTSINK`）接收键鼠输入，加上 `SetWinEventHook` 前台切换回调和 `GetLastInputInfo` 空闲检测。
  - 持续运行 1 小时，测量工作集内存和 CPU 占用。
  - 验证管理员权限窗口在前台时的行为（UIPI），以及 UWP 应用（`ApplicationFrameHost`）的识别。
- [x] **S4 Toast 通知**：注册 AUMID 后，未打包的程序能发出带波波插画和按钮的 Toast，并能接收按钮点击（激活回调或协议启动）。（采用协议激活 `echo://`；**需安装后人工验证**，见 docs/spikes.md S4）
- [x] **S5 离屏出图**（方案已定，待用户手动验证；`--render-report` 随报告页落地）：把一个 Slint 组件渲染成 PNG（`Window::take_snapshot` 或软件渲染器），作为报告分享图的技术基础。

**验收**：5 个 spike 都有结论；不可行的地方在 ARCHITECTURE.md 里改成替代方案。

---

## 阶段 2：v0.1「开始记录」

目标：能通过安装包装好，后台稳定采集，打开界面能看到今天的数据。

**echo-core**
- [x] 2.1 SQLite schema 与迁移机制（`meta.schema_version`），WAL 模式；按 ARCHITECTURE.md 第 4 节建表。
- [x] 2.2 写入 API（批量事务）和今日查询 API（今日时长、时间色带区间、Top 应用、键鼠合计）。
- [x] 2.3 一天起点的日期换算（默认 4:00）；单元测试覆盖跨午夜、跨起点、夏令时无关等情况。
- [x] 2.4 `config.toml` 的读写（带默认值）。

**echo-daemon**
- [x] 2.5 单实例、消息循环、托盘图标和右键菜单（打开 / 暂停 / 退出）。
- [x] 2.6 前台应用追踪，以及应用信息提取（exe 路径、FileDescription、32px 图标转 PNG）。
- [x] 2.7 Raw Input 计数（按键忽略长按重复；鼠标距离按 DPI 换算成毫米）、空闲检测、锁屏 / 睡眠事件。
- [x] 2.8 内存累加，每 60 秒落盘一次；锁屏、睡眠、退出时立即落盘。
- [x] 2.9 命名管道服务：`get_live_delta`、`reload_config`、`pause`、`quit`。（release `EchoDaemon.exe` 1.75 MB / 1,831,424 字节；手动验证清单见 `docs/TESTING.md` 的 daemon 一节）

**echo-ui**
- [x] 2.10 自绘窗口（采用 S1 的结论）、`Theme` 单例（全部 token，包括 6 个强调色预设和深色模式）。
- [x] 2.11 基础组件：按钮、开关、分段控件、卡片、横条、tooltip、滚动容器。
- [x] 2.12 侧边栏 + 页面路由；四个未完成页面先放「建设中」空状态（波波插画）。
- [x] 2.13 主页：问候、今日屏幕时间 + 时间色带、三个统计卡、最常用应用、本周迷你柱状图；通过管道获取实时增量，每 5 秒刷新一次。

**资源**
- [x] 2.14 字体、Lucide 图标放进 `assets/`；生成第一批波波插画（招手、空状态），要求透明底。（已一次生成全部 9 张情境插画；字体只有拉丁版 HarmonyOS Sans Regular，**还缺 SC 版 Regular / Medium / Bold，需用户从官方下载放入 `assets/fonts/`**，见该目录 README）
- [x] 2.15 App 图标和托盘图标：重新绘制成 SVG，再导出 `.ico`（16 / 20 / 24 / 32 / 48 / 256）。（SVG 在 `design/icons/`，导出工具 `cargo run --release --manifest-path tools/icon-gen/Cargo.toml -- icons`）

**安装包**
- [x] 2.16 `installer/echo.iss`：按用户安装、开始菜单快捷方式 + AUMID、开机自启、安装后启动、卸载前通知 daemon 退出、卸载时询问是否删除数据。（**未实际编译，待装 Inno Setup 后验证**；向导图 `cargo run --release --manifest-path tools/icon-gen/Cargo.toml -- wizard`，验证清单见 `installer/README.md`）
- [x] 2.17 `scripts/package.ps1`：release 构建 → 打包，输出 `dist/Echo-Setup-<版本>.exe`。（**未实际编译，待装 Inno Setup 后验证**）

**验收**
- 在一台干净的 Windows 上，通过安装包安装 → 重启电脑 → 自动开始记录 → 打开主页能看到正确的数据 → 卸载后不留残余（选择删除数据时）。
- 连续运行 7 天，没有崩溃、没有数据丢失。
- 满足 ARCHITECTURE.md 第 5 节的性能预算（daemon 工作集 < 8 MB、CPU < 0.1%）。

---

## 阶段 3：v0.2「看见自己」

- [x] 屏幕使用页：日 / 周 / 月视图、应用表格、单个应用详情、日历热力图。
- [x] 键盘统计页：键盘热力图、快捷键排行、按小时分布、鼠标分区。
- [x] 设置页：强调色切换（立即生效）、主题、一天起点、离开判定、排除应用、暂停、导出 CSV/JSON、删除全部数据。
- [x] 「换算」系统（`echo-core/convert.rs`）及文案库（主页、键盘统计、报告已接入）。

**验收**：所有数据都能浏览；切换强调色和深色模式时，所有页面都没有硬编码的颜色。

## 阶段 4：v0.3「每天见面」

- [x] 通知管理页（带预览）。
- [x] 提醒调度：久坐、护眼、深夜、应用额度；免打扰规则。（daemon 侧完成：调度、Toast、稍后提醒、仪式触发 `--card`、成就通知、通知历史；验证清单见 docs/TESTING.md「提醒与仪式」）
- [x] 仪式卡片小窗（`Echo.exe --card <kind>`）：早安、收工；`ritual_log` 防止同一天重复触发。
- [x] 对应的波波插画：捧茶、裹毯子、招手。

## 阶段 5：v0.4「报告」

- [x] 周报、月报（竖版卡片组）+ PNG 导出；周一早安卡片附带入口。（报告页、主页「上周周报已生成」入口、`--render-report` 离屏出图在 echo-ui；**PNG 导出待用户验证**，见 TESTING.md「报告」；早安卡片里的入口随仪式卡片小窗一起做）

## 阶段 6：v0.5「成就」

- [x] 成就引擎（落盘时增量评估）+ 首批 20 个成就 + 徽章墙 + 解锁时的庆祝动画。（引擎、评估、Toast、「待庆祝」列表由 echo-core / echo-daemon 完成；主页入口、成就墙、启动时的庆祝卡片在 echo-ui）

## 阶段 7：v1.0「年度回响」

- [ ] 年度回响、节日彩蛋、检查更新、代码签名、正式发布。（节日彩蛋已完成：`echo_core::festival` + 主页问候区 + 设置页生日；年度回响视图已完成：报告页的第三种，12 月 15 日开放，可导出 PNG）

---

## 开发约定

- **提交**：一个任务一次提交，信息格式 `type(scope): 描述`（例如 `feat(daemon): raw input 计数`），type 取 `feat / fix / refactor / docs / chore / test`。
- **测试**：`echo-core` 的逻辑都要有单元测试；daemon 和 UI 涉及 Win32 的部分写手动验证清单，放在对应 PR 或 `docs/spikes.md` 里。
- **性能**：每个阶段结束时，记录一次 daemon 的工作集内存、CPU 和二进制体积，填进 `docs/perf.md`。
- **隐私红线**：任何改动都不能记录按键内容或按键顺序，也不能引入网络请求（检查更新除外，而且要可以关闭）。
