# Echo v0.4.0

## 在自己的设备之间同步

在「设置 → 多端同步」选择存储服务和独立的同步目录，先预览合并结果，再保存并启用。默认关闭，无需注册 Echo 账号。

- 可选标准 WebDAV、WebDAV 兼容模式、阿里云盘、夸克网盘、天翼云盘、中国移动云盘、腾讯微云、FTP、FTPS 和 SMB。夸克与微云支持浏览器授权，部分网盘需要手动提供令牌。
- 可以合并各台设备的每日使用汇总、成就和部分外观与提醒设置。合并前保留本机快照，可在设置中回滚。生日、记录范围、字体和手柄统计留在本机。
- **请使用私有目录。** 远端 JSON 可读，包含应用名、前台起止时间和键鼠计数。本机登录凭据由 Windows DPAPI 保护，远端文件没有端到端加密。普通 FTP 和 HTTP 会明文传输，建议优先选用 HTTPS 或 FTPS。

各渠道的登录方式、同步范围和停用后的数据处理见[多端同步说明](https://github.com/Mystic-Stars/echo/blob/v0.4.0/docs/SYNC.md)。

## 看看时间花在哪里

- 在「屏幕使用」按日、周、月查看时长拼图。色块越大，应用占用的时间越多。悬停或用 Tab 聚焦可读出详情，点选应用可查看每段使用时间。
- 在「设置 → 记录」排除整个文件夹和子文件夹。白名单中的程序也遵守这条规则，已有历史保留。
- 键盘热力图可以切换八种配列。快捷键可以直接按键录入并查看占比，默认只统计名单内的组合。开启「统计所有组合键」后，每天最多统计 256 种组合。Echo 不保存输入文字或按键顺序。
- 连接支持 XInput 的手柄后，按 `Ctrl+4` 查看按键热力图、扳机次数、估算的摇杆行程和常用应用。Xbox、PS 和 Switch 选项只切换按键标识。通知管理改用 `Ctrl+5`。
- 在「设置 → 外观与通用」用拾色器或色值设置强调色，搜索本机字体，选择四档文字大小。

## 修复与升级

- 修复其他应用占用全局热键时可能漏计的问题，同一次按下只统计一次。
- 修复管理员权限运行的后台从托盘打开普通权限界面失败的问题。
- 已有配置损坏时，后台会保留上一次生效的规则。重新启动时若仍无法读取配置，Echo 会提示修复 `config.toml` 并停止采集，避免使用空排除名单。
- 安装包适用于 Windows 10 1903 及以上版本和 Windows 11 的 x64 设备，可直接覆盖安装。启动后会将数据库升级到第 5 版。建议升级前先退出界面和后台，备份 `%LOCALAPPDATA%\Echo` 数据目录。旧版无法直接打开升级后的数据库。
- 可下载 `SHA256SUMS.txt` 核对安装包。手柄统计也可通过 Echo JSON 导出和合并导入。

感谢 [likou123](https://github.com/likou123)（[#21](https://github.com/Mystic-Stars/echo/pull/21)）、[jdysw](https://github.com/jdysw)（[#25](https://github.com/Mystic-Stars/echo/pull/25)、[#26](https://github.com/Mystic-Stars/echo/pull/26)、[#28](https://github.com/Mystic-Stars/echo/pull/28)、[#30](https://github.com/Mystic-Stars/echo/pull/30)）、[1eakkkk](https://github.com/1eakkkk)（[#32](https://github.com/Mystic-Stars/echo/pull/32)）、[Lumid0uce](https://github.com/Lumid0uce)（[#34](https://github.com/Mystic-Stars/echo/pull/34)、[#43](https://github.com/Mystic-Stars/echo/pull/43)、[#44](https://github.com/Mystic-Stars/echo/pull/44)）和 [Skatoul](https://github.com/Skatoul)（[#36](https://github.com/Mystic-Stars/echo/pull/36)）的贡献。

[查看 v0.3.0 到 v0.4.0 的全部改动](https://github.com/Mystic-Stars/echo/compare/v0.3.0...v0.4.0)
