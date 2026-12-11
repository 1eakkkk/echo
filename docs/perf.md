# 性能记录

每个阶段结束时记录一次（ROADMAP「开发约定 · 性能」），目标见 ARCHITECTURE.md 第 5 节：
daemon 工作集 < 8 MB、平均 CPU < 0.1%、`EchoDaemon.exe` < 3 MB、界面打开时内存 < 60 MB。

| 阶段 | 日期 | 版本 / 提交 | daemon 工作集 (MB) | daemon 平均 CPU (%) | `EchoDaemon.exe` | `Echo.exe` | 安装包 | 界面打开时工作集 (MB) | 备注 |
|---|---|---|---|---|---|---|---|---|---|
| 2 · v0.1 |  |  |  |  |  |  |  |  |  |
| 3 · v0.2 |  |  |  |  |  |  |  |  |  |
| 4 · v0.3 |  |  |  |  |  |  |  |  |  |
| 5 · v0.4 |  |  |  |  |  |  |  |  |  |
| 6 · v0.5 |  |  |  |  |  |  |  |  |  |
| 7 · v1.0 |  |  |  |  |  |  |  |  |  |

## 测量方法

统一用**安装包安装后的 release 版**测量，不要用 `cargo run` 的调试构建。

**体积**：`scripts/package.ps1` 结束时会打印两个 exe 和安装包的体积；也可以：

```powershell
Get-Item "$env:LOCALAPPDATA\Programs\Echo\*.exe" | Select-Object Name, @{n='KB';e={[math]::Round($_.Length/1KB)}}
```

**daemon 工作集**：开机自启后正常使用 30 分钟以上、界面关闭的状态下取值：

```powershell
Get-Process EchoDaemon | Select-Object @{n='WorkingSet(MB)';e={[math]::Round($_.WorkingSet64/1MB,2)}}, @{n='Private(MB)';e={[math]::Round($_.PrivateMemorySize64/1MB,2)}}
```

**daemon 平均 CPU**：`CPU` 是累计的处理器秒数，取两次读数之差除以经过的秒数和逻辑核数：

```powershell
$p1 = (Get-Process EchoDaemon).CPU; $t1 = Get-Date
Start-Sleep -Seconds 600   # 期间正常使用电脑
$p2 = (Get-Process EchoDaemon).CPU; $t2 = Get-Date
$cores = [Environment]::ProcessorCount
'{0:N4} %' -f (($p2 - $p1) / ($t2 - $t1).TotalSeconds / $cores * 100)
```

**界面打开时工作集**：打开 Echo 停在主页 10 秒后：

```powershell
Get-Process Echo | Select-Object @{n='WorkingSet(MB)';e={[math]::Round($_.WorkingSet64/1MB,2)}}
```

备注栏写测量环境（Windows 版本、DPI、是否虚拟机）和异常情况。
