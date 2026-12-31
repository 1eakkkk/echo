# 字体

默认构建使用 Windows 的 **Microsoft YaHei UI**，可在「设置 → 外观与通用」中选择本机安装的其他字体。

## 现有

| 文件 | 说明 |
|---|---|
| `HarmonyOS_Sans_Regular.ttf` | 拉丁版 Regular（1031 个字形，**不含中文**），复制自本机用户字体目录 |

核对结果：字体 name 表里只有版权声明 `Copyright 2021 Huawei Device Co., Ltd. All Rights Reserved.`，
**没有内嵌许可说明（name ID 13/14 为空）**；OS/2 `fsType = 8`（允许可编辑嵌入）。
字体元数据不替代再分发授权。发布前需核对华为官方许可及署名要求。
**若随软件分发，请将官方许可原文放到本目录（`LICENSE-HarmonyOS-Sans.txt`），补全[随安装包分发的声明](../../installer/THIRD-PARTY-NOTICES.txt)及关于页；若无法确认许可，应从构建中排除字体文件。**

## 使用简体中文字体时

如选择随程序分发 HarmonyOS Sans，需在核对授权后使用华为官方的 **SC（简体中文）** 版本。请放入下列文件，文件名保持官方包里的原名：

| 文件名 | 字重 | 用途 |
|---|---|---|
| `HarmonyOS_Sans_SC_Regular.ttf` | 400 | 正文 |
| `HarmonyOS_Sans_SC_Medium.ttf` | 500 | 标题、按钮、侧边栏选中项 |
| `HarmonyOS_Sans_SC_Bold.ttf` | 700 | 大数字、页面标题 |

[build.rs](../../crates/echo-ui/build.rs) 只在这三个 SC 文件齐全时嵌入它们。目录里的其他字体（包括现有的拉丁版 Regular）不会打包。
[fonts.rs](../../crates/echo-ui/src/fonts.rs) 在启动时注册并核对字重。没有完整字体时使用 Microsoft YaHei UI。
