
## daemon（EchoDaemon.exe，ROADMAP 2.5–2.9）

准备：`cargo build --release -p echo-daemon`，把 `target/release/EchoDaemon.exe` 和 `Echo.exe` 放在同一目录。可设环境变量 `ECHO_DATA_DIR` 指向临时目录，避免污染真实数据。日志在 `<数据目录>\logs\daemon.log`，数据库可用 `sqlite3 echo.db` 查看。

**启动 / 单实例 / 退出**
- [ ] 运行 EchoDaemon.exe：托盘出现波波图标；日志有「daemon 已启动，管道 就绪」；`sys_event` 有 `daemon_start`(7)，开机后第一次启动还有 `boot`(1)。
- [ ] 再运行一次：第二个进程立即退出（日志「已有实例在运行」），托盘只有一个图标。
- [ ] `EchoDaemon.exe --quit`：5 秒内原实例退出、托盘图标消失，退出码 0（`echo %ERRORLEVEL%`）；`sys_event` 有 `daemon_stop`(8)。没有实例在运行时 `--quit` 也立即返回 0。
- [ ] 任务管理器「详细信息」中 EchoDaemon.exe 的描述是「Echo 后台记录」，exe 图标是 app.ico。
- [ ] 结束 explorer.exe 再重新启动：托盘图标自动回来（TaskbarCreated）。

**托盘**
- [ ] 悬停：tooltip 为「Echo · 今天 X小时Y分」，约每分钟刷新。
- [ ] 左键单击（以及键盘选中后回车）：启动同目录 Echo.exe；Echo.exe 已开时激活已有窗口。
- [ ] 右键：原生菜单「打开 Echo / 今天 …（灰色）/ 暂停记录 ▸ 30 分钟·1 小时·直到明天 / 退出」，菜单在任务栏上方弹出，点菜单外会关闭。
- [ ] 暂停后再右键：显示「已暂停，HH:MM 恢复」（灰色）和「继续记录」；tooltip 为「Echo · 已暂停」；暂停期间 `focus_span`、`input_minute` 不增长。
- [ ] 暂停 30 分钟后重启 daemon：仍是暂停状态；到期自动恢复（5 秒内）。
- [ ] 23:00–6:00 托盘换成夜间（闭眼）图标，6:00 换回（可改系统时间验证）。

**前台追踪 / 应用信息**
- [ ] 依次切换 VS Code、浏览器、资源管理器各 1 分钟以上：`focus_span` 时间连续、应用正确；`app` 表有 `display_name`（FileDescription，中文系统优先中文描述）和 `icon`（32×32 PNG，导出后能打开、透明背景正确）。
- [ ] 打开「计算器」「设置」等 UWP 应用：记录的是真正的应用（如 CalculatorApp.exe），不是 ApplicationFrameHost.exe。
- [ ] 在 config.toml 的 `excluded_apps` 加入 `notepad.exe`，通过 UI 或管道发 `ReloadConfig`：之后使用记事本时没有 focus_span、按键不计数，记事本不出现在 LiveDelta 里，也不会被写进 `app` 表。
- [ ] 窗口标题没有出现在数据库和日志的任何地方。

**输入计数（隐私红线）**
- [ ] 打 100 个字符：`input_minute.keys` ≈ 100；按住一个键 5 秒只算 1 次。
- [ ] `key_hour` 只有「小时 × 键码 × 次数」，`shortcut_day` 只有白名单组合（Ctrl+C/V/Z/S…、Alt+Tab、Win+D 等）；Ctrl+Shift+C 不计入 Ctrl+C。数据库里找不到任何按键顺序或文本。
- [ ] 左 / 右 / 中键点击分别计数；滚轮滚 10 格 `scroll` ≈ 10（精确触控板按 120 累计）。
- [ ] 鼠标在 100% 和 150% 缩放的显示器上各移动一个屏幕宽度：`mouse_mm` 与「像素 / DPI × 25.4」吻合。
- [ ] 以管理员身份运行的窗口在前台时：时长照常记录，按键可能少计（UIPI，已知限制）。

**空闲 / 会话 / 电源**
- [ ] 不动键鼠超过 `idle_minutes`（默认 5）：`presence_span` 出现 state=0 的离开区间，起点是最后一次输入的时间；该段没有 focus_span。回来后立刻恢复记录。
- [ ] 全屏播放视频、或浏览器播放视频（请求保持亮屏）超过 5 分钟不动：不判定离开。
- [ ] Win+L 锁屏：`sys_event` 立即写入 `lock`(3)，区间立即落盘；解锁写 `unlock`(2)，锁屏期间没有 focus_span，也不会把 LockApp.exe 记成应用。
- [ ] 睡眠 / 唤醒：写入 `sleep`(4) / `wake`(5)，睡眠期间没有区间；现代待机机器若没有收到 PBT 消息，日志出现「检测到 … 秒的挂起」，同样不计睡眠时间。
- [ ] 关机 / 注销：写入 `shutdown`(6)，最后一分钟的数据也在库里。

**落盘 / 管道**
- [ ] 正常使用时约每 60 秒落盘一次（观察 `echo.db-wal` 修改时间）；UI 打开时读库不报 busy。
- [ ] 管道 `\\.\pipe\Echo.<域>.<用户名>`：`Status` 返回版本、pid、`last_flush`；`GetLiveDelta` 包含进行中的区间（end = now）且和库里已落盘的数据不重复；`Pause` / `Resume` / `Quit` 与托盘行为一致；发一行非法 JSON 返回 `Error`，连接不断开。
- [ ] 远程机器无法连接该管道（`PIPE_REJECT_REMOTE_CLIENTS`）。

**性能（记录进 docs/perf.md）**
- [ ] 连续运行 1 小时：工作集 < 8 MB，平均 CPU < 0.1%（高回报率鼠标快速移动时也要看一下峰值）。
- [ ] release exe < 3 MB（当前 1,831,424 字节）。
