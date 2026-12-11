# 字体

界面字体是 **HarmonyOS Sans**（DESIGN.md 第 2、12 节）。

## 现有

| 文件 | 说明 |
|---|---|
| `HarmonyOS_Sans_Regular.ttf` | 拉丁版 Regular（1031 个字形，**不含中文**），复制自本机用户字体目录 |

核对结果：字体 name 表里只有版权声明 `Copyright 2021 Huawei Device Co., Ltd. All Rights Reserved.`，
**没有内嵌许可说明（name ID 13/14 为空）**；OS/2 `fsType = 8`（允许可编辑嵌入）。
HarmonyOS Sans 官方以《HarmonyOS Sans 字体许可协议》免费提供、允许商用和随软件分发（不得单独出售字体本身）。
**发布前请从官方下载包里取出许可协议原文，放到本目录（`LICENSE-HarmonyOS-Sans.txt`）并在关于页列出。**

## 还缺（需要用户从华为官方下载后放入，不要从第三方站点获取）

界面以中文为主，必须使用 **SC（简体中文）** 版本。请放入下列文件，文件名保持官方包里的原名：

| 文件名 | 字重 | 用途 |
|---|---|---|
| `HarmonyOS_Sans_SC_Regular.ttf` | 400 | 正文 |
| `HarmonyOS_Sans_SC_Medium.ttf` | 500 | 标题、按钮、侧边栏选中项 |
| `HarmonyOS_Sans_SC_Bold.ttf` | 700 | 大数字、页面标题 |

拉丁版的 `HarmonyOS_Sans_Medium.ttf` / `HarmonyOS_Sans_Bold.ttf` 可选（SC 版已包含拉丁字符，一般不需要）。
到齐后 UI 通过 Slint 的 `import "../../assets/fonts/xxx.ttf";` 注册，`font-family: "HarmonyOS Sans SC"`。
缺少时回退到系统的 Microsoft YaHei UI。
