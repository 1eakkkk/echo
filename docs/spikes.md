# 技术验证结论（Spikes）

每节写：做了什么、结论、关键代码位置、还需要人工验证的点。S3 / S4 由 daemon 负责人补充。

> 状态说明：S1 / S2 / S5 的方案已经落进 `crates/echo-ui`，能编译、单元测试通过；**视觉和窗口行为还没有人工验证**（按约定不由开发代理运行 Echo.exe）。验证清单见各节末尾，以及 `docs/TESTING.md`「界面框架」一节。

## S1 Slint 自绘窗口

### 做法

保留系统边框（`WS_OVERLAPPEDWINDOW`），子类化 HWND，把标题栏并进客户区。这样系统阴影、边缘缩放、Aero Snap、Win11 贴靠布局都由系统提供，我们只画内容。

| 问题 | 做法 | 位置 |
| --- | --- | --- |
| 拿到 HWND 并在第一帧之前子类化 | winit 在事件循环启动后创建窗口并立即显示，中间没有回调。创建前装**线程级 CBT 钩子**（`SetWindowsHookExW(WH_CBT)`），在 `HCBT_CREATEWND` 按类名 `Echo.UI.Main` 认出主窗口后 `SetWindowSubclass`。类名由 `BackendSelector::with_winit_window_attributes_hook` 里的 `WindowAttributesExtWindows::with_class_name` 设置（只给第一个窗口）。兜底：300ms 后若仍未子类化，用 `WinitWindowAccessor::with_winit_window` + `raw_window_handle` 取 HWND，再子类化并 `SWP_FRAMECHANGED` | `src/window.rs`：`prepare` / `attributes_hook` / `cbt_proc` / `attach` |
| 去掉标题栏 | `WM_NCCALCSIZE`：先交给默认处理（左右下三边照旧），再把 `top` 恢复成原值；最大化时 `top += SM_CYSIZEFRAME + SM_CXPADDEDBORDER`（按窗口 DPI），避免内容溢出屏幕；自动隐藏的任务栏所在边留 2px | `nc_calc_size` |
| 命中测试 | `WM_NCHITTEST`：默认结果不是 HTCLIENT 就直接返回（左右下缩放边）；非最大化时顶部一条缩放边 = `HTTOP`；标题栏 40px 内：关闭 / 最小化 = HTCLIENT（Slint 处理），最大化 = `HTMAXBUTTON`（Win11 贴靠布局），其余 = `HTCAPTION`（拖动、双击最大化、右键系统菜单）。侧边栏顶部也属于可拖动区 | `hit_test` / `caption_hit`（有单测） |
| 最大化按钮的状态 | 鼠标消息不经过 Slint：`WM_NCMOUSEMOVE`（+`TrackMouseEvent(TME_LEAVE｜TME_NONCLIENT)`）/ `WM_NCMOUSELEAVE` / `WM_NCLBUTTONDOWN` / `WM_NCLBUTTONUP` 维护悬停、按下，抬起时切换最大化。状态通过 `Timer::single_shot(0)` 推给 `Chrome` 全局，避免在窗口过程里重入 Slint | `subclass_proc`、`sync_chrome` |
| 圆角、深色边框 | `DWMWA_WINDOW_CORNER_PREFERENCE = DWMWCP_ROUND`；深色主题时 `DWMWA_USE_IMMERSIVE_DARK_MODE` | `on_created` / `set_dark_frame` |
| 最小尺寸、DPI | winit 按标准标题栏算尺寸，所以 `WM_GETMINMAXINFO` 在默认处理之后改写 `ptMinTrackSize`（960×640 逻辑像素 + 边框）；`WM_DPICHANGED` 在默认处理之后改用系统建议的矩形 | `subclass_proc` |
| 记住位置 | 退出时 `GetWindowPlacement`（工作区坐标转屏幕坐标）+ 所在显示器 DPI + 是否最大化，写 `<数据目录>\ui-state.toml`。启动时：显示器还在就按 DPI 比例换算尺寸、塞回工作区；否则鼠标所在显示器居中 1200×780。第一次 `SWP_SHOWWINDOW` 时改写 WINDOWPOS；最大化的先摆成最大化矩形，随后 `SetWindowPlacement(SW_SHOWMAXIMIZED)` 并保留还原位置 | `src/placement.rs`、`src/ui_state.rs` |
| 单实例 | 命名 Mutex `Local\Echo.UI`；已存在就 `FindWindowW("Echo.UI.Main")`（最多等 2 秒）→ 还原 → `SetForegroundWindow`，然后退出 | `src/single_instance.rs` |
| 图标 | 资源 1（`assets/app.ico`），`WM_CREATE` 后按 DPI 加载大小图标并 `WM_SETICON`；忽略别人发来的空图标 | `on_created` |

标题栏按钮 46×40，关闭悬停 `Theme.close-hover`（`#C42B1C`），按钮画在 `ui/components/nav.slint` 的 `TitleBar`。

### 人工验证清单

- [ ] 100% / 150% / 200% DPI 下：标题栏高度、按钮宽度、命中区域和画出来的一致；文字不糊。
- [ ] 两台不同 DPI 的显示器之间拖动窗口：跨过去后尺寸按比例变化、内容不错位，无闪烁的系统标题栏。
- [ ] 悬停最大化按钮：Win11 弹出贴靠布局菜单；按钮高亮同步；移开后高亮消失。
- [ ] 双击标题栏空白处最大化 / 还原；拖到屏幕顶部最大化、拖到左右半屏；Win+方向键。
- [ ] 最大化后内容不溢出屏幕（顶部按钮完整可见）；自动隐藏任务栏时最大化仍能唤出任务栏。
- [ ] 四边和四角都能拖动缩放；顶部边缘非最大化时可缩放；最小 960×640。
- [ ] 右键标题栏出现系统菜单；Alt+Space 也行。
- [ ] Win11 圆角、阴影；Win10 直角但有阴影。
- [ ] 关闭后重新打开：位置、大小、最大化状态恢复；拔掉副屏后打开：出现在主屏。
- [ ] 已经开着时再启动 Echo.exe：激活原窗口，不出现第二个。

### 风险

- CBT 钩子依赖 winit 用我们给的类名注册窗口类；若升级 slint / winit 后失效，会走 300ms 兜底（首帧可能闪一下系统标题栏），日志会有警告。
- winit 首次显示用 `SW_SHOWNOACTIVATE`，我们在显示后 `SetForegroundWindow`；若系统拒绝前台切换，窗口会在任务栏闪烁。

## S2 字体与渲染器

### 字体

- `build.rs` 扫描 `assets/fonts/*.ttf|otf|ttc`，为每个文件生成 `include_bytes!`（`$OUT_DIR/embedded_fonts.rs`）。
- 启动时 `src/fonts.rs` 用 slint 1.18 的 `slint::fontique_011::shared_collection().register_fonts(Blob, None)` 注册（需要 `unstable-fontique-011` feature）。
- 只有 **HarmonyOS Sans SC 的 Regular / Medium / Bold 三个字重都在**时才把 `Theme.font-family` 设为它，否则整套界面回退到系统的 **Microsoft YaHei UI**（避免两套字体混排）。
- 把官方字体文件放进 `assets/fonts/` 重新编译即可生效，不用改代码。
- 现状：仓库里只有拉丁版 `HarmonyOS_Sans_Regular.ttf`，不满足条件，所以**当前界面用微软雅黑 UI**。
- 数字：大数字用 `TabularNumber` 组件，逐位定宽排列（用最宽数字的宽度），不依赖字体的 `tnum` 特性，换字体也不会跳动。

**授权待办**：HarmonyOS Sans 的授权协议需要人工核对是否允许随安装包再分发、是否需要附带许可文本；确认前不要把 SC 字体文件提交进仓库。

### 渲染器

| | FemtoVG（默认） | Skia | 软件渲染 |
| --- | --- | --- | --- |
| 质量 | 抗锯齿好，阴影、圆角裁剪、变换都支持 | 最好 | 没有阴影、圆角裁剪、旋转缩放 |
| 体积 | 小（纯 Rust + OpenGL） | 大（+十几 MB） | 最小 |
| 构建 | 离线可构建 | `skia-bindings` 构建时从 GitHub **下载预编译库**，离线 / 受限网络无法构建 | 离线 |
| 内存 | 有 GL 上下文开销 | 更高 | 最低 |

结论：默认 `renderer-femtovg` + `renderer-software`。winit 后端按 FemtoVG → 软件渲染的顺序尝试，创建 GL 失败时自动回退（`try_create_window_with_fallback_renderer`）。也可用环境变量 `SLINT_BACKEND=winit-software` 强制。Skia 只保留为可选 feature（`--no-default-features --features renderer-skia,renderer-software`），**没有构建过**。

Release `Echo.exe` 体积：约 10.7 MB（FemtoVG + 软件渲染，插画和图标全部嵌入；opt-level "s"）。

## S5 离屏出图（报告分享图）

### 推荐方案

单独起一个子进程：`Echo.exe --render-report <参数> --out <png 路径>`。原因：`slint::platform::set_platform` 每个进程只能调用一次，而且必须在创建任何窗口之前；主界面已经用了 winit 后端，所以出图要在新进程里换成软件渲染平台。

1. 自定义 `Platform`：`create_window_adapter` 返回 `slint::platform::software_renderer::MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer)`，然后 `slint::platform::set_platform(Box::new(...))`。
2. 注册字体（同 `fonts::register`），创建报告组件（单独的 `ReportCard` 组件，复用 `Theme` 和组件库），设置数据。
3. `window.set_size(PhysicalSize::new(w, h))`；需要 2× 图时派发 `WindowEvent::ScaleFactorChanged { scale_factor: 2.0 }`；`component.show()`。
4. `component.window().take_snapshot()` → `SharedPixelBuffer<Rgba8Pixel>`（`i-slint-core` 1.18.1 `api.rs` 已确认存在）。
5. 用 `png` crate 编码写文件，子进程退出码表示成败，主进程再把文件放进剪贴板或另存为。

### 限制

软件渲染器没有阴影和圆角裁剪：报告卡片要设计成不依赖阴影（用描边和底色区分层次）。旋转、缩放动画在报告里也用不上。

### 待做

在阶段 3 实现报告页时落地 `--render-report`；本阶段只确认了 API。
