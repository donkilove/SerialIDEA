# 无硬件验证与 AI 调试

在 Windows x64 上从仓库根目录运行。推荐 64 位 PowerShell。使用仓库锁定的 Rust 工具链、MSVC 和 Windows SDK。原生回归无需 Node.js。首次编译会拉取依赖，缓存齐全后可在本次 PowerShell 会话设置 `$env:CARGO_NET_OFFLINE='true'`。内存较小时可设 `$env:CARGO_BUILD_JOBS='1'`。

## 先选验证范围

| 目的 | 命令 | 检查什么 |
| --- | --- | --- |
| 体验五个模拟会话 | `.\scripts\demo-rune.cmd` | 需要先有便携 EXE，打开 WAVE、FAST、AT、LOOP 和 FLOAT |
| 回放示例抓包 | `.\target\portable\serialidea-rune.exe --replay ".\tests\fixtures\sim-replay.bin"` | 程序自动打开 REPLAY，断开再连接可重复播放同一组字节 |
| 只验证 Rust | `cargo test --locked -- --test-threads=2` | 默认成员为 core、ui、app。手动硬件测试和千轮拔插默认忽略 |
| 原生完整检查 | `.\scripts\check-rune.ps1 -KeepGoing` | 运行依赖树、格式、严格 Clippy、Rust、全部场景断言。场景失败后继续收集其余结果，最终仍以错误结束 |
| 重放一组场景 | `.\scripts\check-rune.ps1 -ScenesOnly -Filter 'live-*','reconnect','try-wave'` | 构建 devtools 并按输出名筛选，使用通配符时保留引号 |
| 回归旧版 | `.\scripts\check.ps1` | 需先准备旧版 npm 依赖，执行 Vitest、TypeScript、Vite 和整个 Rust 工作区检查 |
| 检查提交消息 | `.\scripts\check-commits.ps1` | 只读核对约定生效后的中文提交，具体格式见 [AGENTS.md](../AGENTS.md) |
| 测试并构建便携版 | `.\scripts\release-rune.ps1` | 见[发布核对表](RELEASE_CHECKLIST.md)，打包并检查依赖、启动、窗口和哈希 |

默认用例只连接内存总线。跨进程重启回归使用单独的临时配置根目录。演练自定义文件时使用合成数据和本次测试的专用输出目录，模拟模式下手动选择的文件依然会真正读写。不要将用户报文、截图和本机绝对路径写进仓库。

## 失败后如何定位

1. 先查 `target\rune-qa\scene-report.csv` 的 `Name`、`Scene`、`Script` 和 `Error`。同名场景文件和汇总表会在下一轮覆盖，先保留失效样本。并发跑不同场景套件时用分开的工作树。
2. 打开同名 `.png` 和 `.json`。前者看排版与颜色，后者检查实际挂载的控件、文本、位置和警告。按逻辑坐标判断命中区域，图片像素等于逻辑尺寸乘缩放。长终端只挂载视口附近的行，避免按历史总量断言控件数。脚本会扣除滚动容器裁掉的区域，检查可见按钮是否越界、重名或大面积重叠。标题栏的三个窗口按钮由 Rune 绘制，深浅色代表场景另按实际 PNG 检查图标亮度差。
3. 按原场景的尺寸、缩放、时钟和脚本复跑。若只在实时模式失败，先检查收发字节、序号和状态转移。用有上限的 `wait` 等待目标控件，保留最终文本和数值断言。
4. 将确定性边界写进 Rust 测试。对用户能看到的行为，再加一条 Rune 脚本和控件树断言。最后执行完整检查，确认其他面板和最小窗口仍可使用。

以下命令单独调试重连。开发工具只在 `--features devtools` 下启用。固定场景可去掉 `--realtime`，依赖虚拟设备线程的场景需要它。

```powershell
cargo build --locked -p serialidea-app --features devtools
$exe = '.\target\debug\serialidea-rune.exe'
New-Item -ItemType Directory -Force target\rune-qa | Out-Null
& $exe --scene live --script tests\scripts\reconnect.json --realtime --at 1.5 --size 1280x800 --scale 1 --settle --snap target\rune-qa\reconnect.png --tree target\rune-qa\reconnect.json
$tree = Get-Content target\rune-qa\reconnect.json -Raw -Encoding UTF8 | ConvertFrom-Json
$tree.elements | Where-Object { $_.key -in 'reconnected','graph','connect' } | Select-Object key,text,rect
```

| 典型场景 | 预期 |
| --- | --- |
| `unassigned`、`try-wave` | 未选口的表单可操作，试用模拟口后真实接收三路数据 |
| `dashboard`、`light`、`compact-125`、`compact-tabs-200` | 固定数据验证主题、小窗口和 DPI，比对时不依赖当前时间 |
| `live-fast`、`filter`、`inspect-restore`、`long-frame` | 高速连续序号、冻结、零命中恢复、长帧分页和复制 |
| `live-all`、`live-tabs`、`reconnect`、`port-cancel` | 后台多口、自动回复、断线提示、重连及取消 |
| `timer-run`、`timer-stop`、`sequence-live` | LOOP 执行定时收发，完整产测三轮共六项通过、收发各 54 字节 |
| `plot-*`、`source-*` | 曲线游标、量程、暂停和七种扩展模拟源，见[夹具说明](../tests/fixtures/sim-README.md) |

注册初始状态使用 [tests/scenes/mod.rs](../tests/scenes/mod.rs)。在 `tests/scripts/*.json` 使用稳定的控件 key，避免依赖固定像素。将对应断言加入任一 `tests/scenes/*checks.json`，按 `name`、`script`、`scene` 的顺序决定唯一输出名。固定的“已连接”画面用于布局检查。实时收发由 `live` 场景和 [Rust 交互测试](../tests/scripts/native.rs) 覆盖。

## 高速与断线回归

```powershell
# 独立检查 1,000 次模拟拔插，执行回归时不会启用硬件用例
cargo test --locked -p serialidea-core --test session_stress simulated_unplug_reconnect_1000 -- --ignored --exact --nocapture --test-threads=1

# 一分钟先导，保存本轮专用测试程序后可复用
$short = .\scripts\stress-rune.ps1 -Optimized -Seconds 60 -SampleSeconds 5 -KeepExe
$testExe = Join-Path $short.Directory 'bin\soak.exe'
.\tests\regression\test-qa.ps1 -TestExe $testExe
.\scripts\stress-rune.ps1 -TestExe $testExe -Seconds 28800 -SampleSeconds 5
```

长测在 Rune 无头运行时里进行，使用真实模拟驱动、事件队列和交互，另用实窗探针测渲染开销。约每 400 ms 切页，FAST 逐帧验证序号。WAVE 从第 10 秒起每 20 秒模拟一次拔插。AT 触发自动回复。LOOP 每 200 ms 收发带空字节的 8 字节帧。FLOAT 校验三通道 JustFloat。

每次测试的 `stress-*` 目录相互独立。通过 `resources.csv`、`throughput.csv` 和 `test.stderr.log` 看中途样本，退出后检查 `summary.json`、退出码和完成行。需要提前停止时，只在目标运行目录创建 `STOP`。中止的一轮不计作通过。构建优化测试程序、统计判据和失败清理详见[长稳脚本](../tests/stress/README.md)。

分别报告核心丢失字节 `lost`、界面跳过批次 `ui_skipped`、有界历史淘汰帧 `expired`。前两项应为零。FAST 达到 4,096 帧上限后第三项会持续增长。对没有清空过的高速会话，累计逐帧验证数应等于淘汰帧数加保留帧数。

## Windows 窗口和文件

```powershell
$exe = (Resolve-Path .\target\portable\serialidea-rune.exe).Path
.\tests\regression\test-portable.ps1 -ExePath $exe
.\tests\regression\startup.ps1 -ExePath $exe -Trials 5
.\tests\regression\desktop.ps1 -ExePath $exe
.\tests\regression\desktop.ps1 -Check Dialogs -ExePath $exe

# 最小化定时测试使用开发工具版，读取控件状态
cargo build --locked -p serialidea-app --features devtools
.\tests\regression\desktop.ps1 -Check Minimized -Seconds 15 -StopDelayMs 0
.\tests\regression\desktop.ps1 -Check Minimized -Seconds 15 -StopDelayMs 500
```

[实窗说明](WINDOWS_TESTS.md)记录缩放、最小化、标签切换和速率归零的判据。[系统文件对话框检查](../tests/regression/DIALOGS.md)另用受限的模拟回环进程检查取消、确认及导出字节。需要能创建私有桌面的 Windows 会话。Rune 组合输入回归不能证明系统输入法候选窗口的位置，实际 USB 设备、电气线路和多显示器仍应独立验收。

## 性能复测

在同一机器上逐档运行，避开编译和其他重负载。保存每轮的二进制哈希、运行时间、日志和 CSV。窗口显示、第一次成功响应 F5 及人眼看到的首帧是三个不同的指标。结果与环境见[测量记录](PERFORMANCE.md)。

```powershell
foreach ($mode in 'idle','all','fast') {
    .\scripts\smoke-rune.ps1 -Mode $mode -Seconds 300
}
```
