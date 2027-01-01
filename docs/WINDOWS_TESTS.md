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

## 独立运行清单 5.1 的最小化定时发送

此项使用 [minimized.cs](../tests/regression/minimized.cs) 和 Rune 自带的实窗检查接口。先构建一次启用 `devtools` 的 Debug 程序，之后可对同一个 EXE 反复测试。默认的桌面检查仍然只运行空闲和五口场景。

```powershell
$env:CARGO_BUILD_JOBS = '1'
cargo build --offline --locked -p serialidea-app --features devtools --bin serialidea-rune

# 完整验收默认使用 target\debug\serialidea-rune.exe，最小化 15 秒
pwsh -NoProfile -File .\tests\regression\desktop.ps1 -Check Minimized

# 第二轮还原后多等 500 ms，覆盖不同的速率采样时刻
powershell.exe -NoProfile -File .\tests\regression\desktop.ps1 -Check Minimized -StopDelayMs 500
```

每轮仅启动一个 `--simulate=loop` 副本，沿用上面的私有桌面、隔离环境和退出检查。子进程附带 `--inspect-background` 和 `--inspect-socket`，探针通过随机命名的本地管道核对服务端 PID，操作 Rune 控件并读取实窗状态栏。全程不使用系统剪贴板、全局键鼠输入或系统串口。普通便携版缺少检查接口，不能用作本项的候选 EXE。

1. 输入单字节 `A`，选无结束符，设为 50 ms。点击定时发送，确认已连接、运行标识出现，且收发计数和两向速率都大于零。
2. 记录最小化前的计数，最小化后每约 100 ms 检查一次 `IsIconic`。保持期间不向 Rune 查询控件或注入输入。恢复原尺寸后再读状态栏。`-Seconds` 可设为 3–30，短测不替代 15 秒验收。
3. 恢复后可额外等待 `-StopDelayMs` 指定的 0–999 ms，默认立即点击停止。自请求停发起 1000 ms 内，运行标识必须消失，两向速率必须同时变为零。自点击起持续观察至少 1250 ms，要求收发累计值相等、计数不再增长且两向速率连续为零至少 300 ms。
4. 通过 Rune 虚拟文件框将完整 TX/RX 日志导出至本轮 `bin\loop.txt`。按核心日志时间戳统计从确认最小化到请求还原前的收发量，含起点、不含终点。每次 TX 必须只有一个 `A`。两向均须在实测最小化毫秒数除以 50 的 ±10% 内，15 秒约为 300 B，且不能有整秒无 TX。最后一帧 TX 时间不得晚于观察到定时标识消失的时刻，完整日志收发量须与最终状态栏一致。

每轮记录在 `target\rune-qa\minimized-日期时间-随机串\`。除下列通用文件外，`rates.csv` 逐次记录状态栏采样。查看 `summary.json` 的 `Timer` 即可区分计数偏差和归零超时。即使超过 1 秒，探针仍会继续观测到稳定或超时，并以失败报告该轮。

| 字段 | 含义 |
| --- | --- |
| `MinimizedMs`、`TxDelta`、`RxDelta`、`VolumePassed`、`MaxTxGapMs` | Win32 最小化时长、区间内收发字节、数量判定和最长发送空档，时间单位为毫秒 |
| `UiTxDelta`、`UiRxDelta` | 最小化前后状态栏差值，包含窗口转换和重绘延迟，仅供对照 |
| `StopClickLocal`、`LastTxLocal`、`LastRxLocal`、`ZeroLocal` | 请求停止、最后发送、最后接收和首次看到两向归零的本地时刻 |
| `StopClickMs`、`LastChangeMs`、`StoppedMs` | 从启动计时开始到请求停止、最后观察到计数变化、首次看到定时标识消失的毫秒数。已发送批次可能稍后才显示 |
| `LastNonzeroMs`、`ZeroMs`、`WithinOneSecond` | 从请求停止到最后一次非零采样、首次双向归零采样的毫秒数和 1 秒判定。计时用单调时钟，包含界面刷新和查询耗时 |
| `LastTxToZeroMs` | 从日志最后一次 TX 到观察到归零的毫秒数，按本地时刻计算，用于区分停发操作延迟和速率刷新延迟 |
| `LostBytes`、`SkippedBatches`、`ExpiredFrames` | 每次采样分别记录核心丢失字节、界面跳过批次和有界历史淘汰帧数。状态栏未显示淘汰数时该值为空 |

### 定时发送修复前的对照

2027-01-01 在 Windows 10.0.26300、120 DPI 下，以 `ee3e532` 的同一份 Debug EXE 运行两次。下表时间均为毫秒，收发量只统计最小化区间。

| PowerShell | 还原后额外等待 | 最小化时长 | TX / RX 字节 | 最长 TX 空档 | 请求停止至最后一次非零 | 请求停止至归零 | 末次 TX 至归零 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 7.7.0 | 0 | 15005 | 300 / 300 | 66 | 1472 | 1614 | 1448 |
| 5.1 | 500 | 15009 | 300 / 300 | 93 | 1901 | 2047 | 1867 |

两轮停发后最终收发总量分别为各 333 B 和各 350 B，与完整日志一致。核心丢失 0 B、界面跳过 0 批、历史淘汰 0 帧。两次子进程均正常退出，检查均因超过 1000 ms 归零时限而失败。

### 修复后复测

速率改用 750 ms 滑动窗口，约每 160 ms 取一次样。定时任务结束后继续刷新到空闲状态。保留相同输入、最小化时长和两个停发时机，使用包含修复的 Debug 版执行，两轮的 `WithinOneSecond` 均为真。下表时间单位为毫秒。

| PowerShell | 还原后额外等待 | 最小化时长 | TX / RX 字节 | 最长 TX 空档 | 请求停止至最后一次非零 | 请求停止至归零 | 末次 TX 至归零 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 7.7.0 | 0 | 15015 | 300 / 300 | 66 | 314 | 393 | 301 |
| 5.1 | 500 | 15001 | 299 / 299 | 66 | 187 | 266 | 312 |

## 系统文件对话框

```powershell
.\tests\regression\desktop.ps1 -Check Dialogs -ExePath .\target\portable\serialidea-rune.exe
```

此项在私有桌面用受限子进程执行。只操作属于测试窗口的实际 Windows 系统文件框，测试输入、导出和配置都位于本轮专用目录。测试过程中不启用会接管文件选择的 Rune 调试接口。执行条件及逐步预期见[对话框探针说明](../tests/regression/DIALOGS.md)。

候选版 `9525333` 实测五次文件选择均成功返回主窗口。第一次打开 1,292 字节中文文本并发送。第二次取消载入，原草稿仍可完整重发。随后发送 8 字节二进制，取消保存时没有留下文件，确认导出后只有目标文件。RX BIN 实得 2,596 字节，与两份中文文本各加 CRLF 及最后 8 字节完全一致。受限进程打开默认目录时出现 2 次系统位置不可用提示，探针核对归属和标题后关闭该提示，随后通过测试目录的绝对路径完成操作。同名覆盖、写入失败和目标系统的默认目录仍需按实际部署环境复查。

## 结果与人工复核

- `SHA256SUMS.txt` 记录本次运行的候选文件 SHA-256。退出后清理运行副本，保留原始 EXE。
- `desktop.csv` 记录已通过的步骤、PID、标题、DPI、外框及客户区物理像素、最小跟踪尺寸和自启动以来的毫秒数。默认检查包含空闲 9 行、五口 14 行。独立定时检查包含 LOOP 5 行。
- `summary.json` 含总状态、系统与 PowerShell 版本、哈希、步骤记录、退出码和关闭耗时 `CloseMs`。若中途失败，先查看 `Error`、`Step` 和 `LastWindow`。仅在失败清理时才可能按原进程句柄强制结束子进程，`Forced` 会标明这一点。

按[验收清单](ACCEPTANCE_CHECKLIST.md)第 1、5、9 节另行手测。程序化 `SetWindowPos` 可以越过鼠标拖拽的跟踪限制，需手动拖动边缘确认最小尺寸下限。还需检查标题栏按钮和拖动、首帧与重绘、跨屏 DPI 变化、快捷键切页、各页数据隔离和定时发送冲突保护。实窗探针仅使用内存模拟串口，真实硬件和长稳吞吐需另测。
