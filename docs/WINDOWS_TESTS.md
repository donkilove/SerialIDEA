# Windows 原生窗口回归

在仓库根目录用 64 位 Windows PowerShell 5.1 或 pwsh 运行 [desktop.ps1](../tests/regression/desktop.ps1)。需要能创建 Win32 桌面的 Windows 会话和一个可信的本地 SerialIDEA 原生 EXE。脚本不构建、下载或更新应用。

```powershell
# 默认检查本工作树的 target\portable\serialidea-rune.exe
powershell.exe -NoProfile -File .\tests\regression\desktop.ps1

# 指定已有候选文件
pwsh -NoProfile -File .\tests\regression\desktop.ps1 -ExePath .\target\debug\serialidea-rune.exe
```

在其他 PowerShell 脚本里可用 `$report = & .\tests\regression\desktop.ps1 -ExePath $exe`。成功返回一个对象，失败抛出终止错误。每轮创建独立的 `target\rune-qa\desktop-日期时间-随机串\`，控制台会打印目录。用 `$report.Directory` 定位本次结果。

## 自动检查

同一 EXE 副本先运行 `--simulate=idle`，再运行 `--simulate=all`。每个子进程使用各自的 APPDATA、LOCALAPPDATA、USERPROFILE、TEMP 和 TMP。探针用 Hidden 启动，在新建且不切到前台的 Win32 桌面上检查真实 Rune 窗口。每次操作前核对启动时持有的进程句柄和窗口 PID。无法创建私有桌面时直接失败。脚本不切换用户桌面、不移动系统指针、不发送全局键鼠事件、不抓屏。

| 步骤 | 通过条件 |
| --- | --- |
| 启动 | 30 秒内找到本进程的 WAVE 窗口。空闲模式标题为未连接，五口模式为已连接 |
| 最小化与恢复 | 观察到最小化标志，恢复后回到原客户区尺寸 |
| 缩小、最大化与还原 | 客户区缩到 1080 × 700 个逻辑像素，出现最大化标志，随后恢复到缩小后的尺寸 |
| 最小尺寸与放大 | 读取 `WM_GETMINMAXINFO`，扣除边框后核对 960 × 620 个逻辑像素。按声明的最小外框调整，复测客户区，再放大到 1280 × 800 |
| 五口切页 | 向该窗口的标签区域发送客户区鼠标消息，逐一确认已连接的 WAVE → FAST → AT → LOOP → FLOAT → WAVE 标题 |
| 退出 | 向该窗口发送 `WM_CLOSE` 后 10 秒内进程返回 0，隔离目录中未产生 SerialIDEA 或 ComTester 配置 |

每个窗口状态等待最多 8 秒，单次窗口过程响应检查限时 3 秒。尺寸按窗口 DPI 换算。切页位置取自 [默认工作台布局](../crates/serialidea-ui/workbench/mod.rs) 和 [分栏尺寸](../crates/serialidea-ui/workbench/shell.rs)。若标签结构或默认布局变化，需同步核对探针中的 `Tabs`。只有标题实际变化才算切页成功。

## 结果与人工复核

- `SHA256SUMS.txt` 记录本次运行的候选文件 SHA-256。退出后清理运行副本，保留原始 EXE。
- `desktop.csv` 记录已通过的步骤、PID、标题、DPI、外框及客户区物理像素、最小跟踪尺寸和自启动以来的毫秒数。完整通过包含空闲 9 行、五口 14 行。
- `summary.json` 含总状态、系统与 PowerShell 版本、哈希、步骤记录、退出码和关闭耗时 `CloseMs`。若中途失败，先查看 `Error`、`Step` 和 `LastWindow`。仅在失败清理时才可能按原进程句柄强制结束子进程，`Forced` 会标明这一点。

按[验收清单](ACCEPTANCE_CHECKLIST.md)第 1、5、9 节另行手测。程序化 `SetWindowPos` 可以越过鼠标拖拽的跟踪限制，需手动拖动边缘确认最小尺寸下限。还需检查标题栏按钮和拖动、首帧与重绘、跨屏 DPI 变化、快捷键切页、各页数据隔离和最小化期间的定时发送。此探针仅使用内存模拟串口，不测真实硬件、吞吐量或丢失计数。
