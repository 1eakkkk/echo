<div align="center">

<img src="docs/screenshots/bobo-hero.png" alt="Echo 吉祥物波波" width="160">

# Echo

**你和 Windows 的每一天，都值得被记住。**

[![Release](https://img.shields.io/github/v/release/Mystic-Stars/echo)](https://github.com/Mystic-Stars/echo/releases)
[![License: GPL v3](https://img.shields.io/badge/license-GPL--3.0-blue)](LICENSE)
[![Platform](https://img.shields.io/badge/platform-Windows%2010%201903%2B%20%2F%2011-0078D4)](https://github.com/Mystic-Stars/echo)
[![CI](https://github.com/Mystic-Stars/echo/actions/workflows/ci.yml/badge.svg)](https://github.com/Mystic-Stars/echo/actions/workflows/ci.yml)

[下载安装](https://github.com/Mystic-Stars/echo/releases) · [官网](https://mystic-stars.github.io/echo) · [问题反馈](https://github.com/Mystic-Stars/echo/issues)

</div>

## 安装

1. 前往 [Releases](https://github.com/Mystic-Stars/echo/releases) 下载最新的 `Echo-Setup-<版本>.exe`（可用 `SHA256SUMS.txt` 校验）
2. 双击运行，按向导完成安装——按用户安装，不需要管理员权限
3. 安装完成后 Echo 自动在后台运行（托盘图标），从开始菜单打开界面

要求 Windows 10 1903+ / Windows 11。升级直接覆盖安装，数据保留；卸载时可选择是否删除记录。

## 界面截图

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/home-dark.png">
  <img src="docs/screenshots/home-light.png" alt="主页">
</picture>

<table>
  <tr>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/screen-dark.png">
        <img src="docs/screenshots/screen-light.png" alt="屏幕使用">
      </picture>
    </td>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/keyboard-dark.png">
        <img src="docs/screenshots/keyboard-light.png" alt="键盘统计">
      </picture>
    </td>
  </tr>
  <tr>
    <td>
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/notifications-dark.png">
        <img src="docs/screenshots/notifications-light.png" alt="通知管理">
      </picture>
    </td>
    <td>
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/report-dark.png">
        <img src="docs/screenshots/report-light.png" alt="周报">
      </picture>
    </td>
  </tr>
  <tr>
    <td>
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/gamepad-dark.png">
        <img src="docs/screenshots/gamepad-light.png" alt="手柄统计">
      </picture>
    </td>
    <td>
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/achievements-dark.png">
        <img src="docs/screenshots/achievements-light.png" alt="成就">
      </picture>
    </td>
  </tr>
</table>

## 功能

[v0.3.0 改动与使用说明](docs/CHANGELOG-0.3.0.md) · [v0.2.2](docs/CHANGELOG-0.2.2.md)

- **屏幕时间**：日 / 周 / 月趋势、应用排行、时长拼图、日历热力图，看视频和全屏游戏自动继续计时
- **键鼠统计**：可切换八种键盘配列的实时热力图、快捷键白名单或全部组合统计、按键录入与排行占比、点击与滚轮次数、鼠标里程
- **手柄统计**：支持 XInput 手柄，按日、周、月查看按键热力图、常用按键、扳机次数、摇杆估算行程和常玩应用。可切换 Xbox、PS 或 Switch 按键标识
- **报告**：周报、月报、年度回响，可导出 PNG 分享
- **成就与仪式**：早安 / 收工卡片、可单独关闭的成就通知、里程碑、公历与农历生日，吉祥物波波全程陪伴
- **提醒**：久坐、护眼 20-20-20、深夜、应用额度，全屏与游戏时自动免打扰
- 在「设置 → 记录 → 统计与提醒时区」选择跟随系统或固定 UTC 偏移。例如选择 UTC+08:00 北京后，即使 Windows 改了时区，Echo 仍按北京时间划分每天的统计和安排提醒。
- **外观**：支持浅色、深色和跟随系统，可用色值或拾色器自定义强调色，也可选择本机字体和四档文字大小
- **多端同步（可选）**：在「设置 → 多端同步」选择存储服务并配置同步目录，把多台 Windows 设备每天的使用汇总、成就和外观 / 提醒设置合并起来；支持标准 WebDAV、WebDAV 兼容模式、阿里云盘、夸克网盘、天翼云盘、中国移动云盘、腾讯微云、FTP、FTPS、SMB（夸克 / 微云可调用系统默认浏览器完成授权并自动获取凭据），并在合并云端改动前自动保存本机快照、支持一键回滚

## 隐私

- 键盘统计使用 Raw Input 和只读的 Windows 低级键盘钩子，补记被注册为全局热键的组合。只保存按键及组合次数，不保存输入文本和按键顺序。
- 数据默认只存本机：无账号、无遥测，离线可用
- 默认联网仅用于检查更新（只请求 GitHub Releases，可在设置中关闭）；只有你在「设置 → 多端同步」中主动选择存储服务并启用后，才会把每日汇总、成就和部分外观 / 提醒设置同步到你自己的存储服务
- 多端同步只上传每日使用汇总（不含应用路径、窗口标题、按键内容或按键顺序）；凭据用 Windows DPAPI 加密保存在本机
- 在「设置 → 记录」中切换排除名单和白名单。开启白名单后，只统计名单内应用的使用时间和键鼠、手柄输入。可以搜索使用过的应用，也可以直接输入文件名，例如 Code.exe。
- 「排除文件夹」在两种名单模式下都生效。所选目录和子目录中的程序不再新增时长和输入记录，历史数据保留。
- 可暂停、导出、合并 Echo JSON 或清除记录。在「设置 → 隐私与数据 → 导入数据」还可以[迁移 KeyStats 和 Tai 的历史](docs/IMPORT.md)。清除记录时保留导入前备份和同步快照。再次同步会下载其他设备的汇总，详见[同步范围与隐私说明](docs/SYNC.md)。

## 常见问题

**Echo 会影响电脑性能吗？**
不会。后台进程为原生 Rust 编写，常驻内存目标不到 8 MB，平均 CPU 占用低于 0.1%；界面只在打开时运行，关闭即退出。

**为什么必须安装使用？**
开机自启、系统通知和卡片弹窗依赖安装时注册的系统入口，所以不提供免安装版。安装不需要管理员权限。

**数据存在哪里？可以带走吗？**
全部在 `%LOCALAPPDATA%\Echo\` 下，可在设置中导出 CSV / JSON。换机备份与恢复已在[路线图](docs/ROADMAP.md)中。

## 参与开发

Echo 使用 Rust + [Slint](https://slint.dev) 构建。构建命令、目录结构和提交规范见 [CLAUDE.md](CLAUDE.md)，
技术方案见 [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)，当前进度与发布计划见 [docs/ROADMAP.md](docs/ROADMAP.md)。
欢迎到 [Issues](https://github.com/Mystic-Stars/echo/issues) 反馈问题和建议。

## 致谢与许可

Echo 以 [GPL-3.0](LICENSE) 许可证开源。

- 开发与插画在 **Astra 6.3** 与 **Opus 5.5** 协助下完成
- 在 [LINUX DO](https://linux.do) 开源推广，欢迎各位佬友来交流、提 Issue 和 PR
- [Slint](https://slint.dev) — 界面框架（GPL-3.0）
- [Lucide](https://lucide.dev) — 界面图标（ISC）
- [SQLite](https://sqlite.org) — 本地数据库（公有领域）
- [HarmonyOS Sans](https://developer.huawei.com/consumer/cn/design/resource/) — 界面字体

完整第三方声明见 [installer/THIRD-PARTY-NOTICES.txt](installer/THIRD-PARTY-NOTICES.txt)。

---

<div align="center">

波波 (Bobo) 是 Echo 的吉祥物——一团有了生命的回声。

**你和 Windows 的每一天，都值得被记住。**

</div>
