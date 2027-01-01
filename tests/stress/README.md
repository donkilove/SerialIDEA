# Rune 五口长稳测试

从仓库根目录运行。Windows PowerShell 5.1 和 pwsh 均可。默认时长为 **8 小时**，计时从 Rust 用例就绪后开始，编译时间另计。

~~~powershell
.\scripts\stress-rune.ps1 -Optimized
~~~

首次建议先跑 15 秒，观察一次模拟拔插。以下第一条命令会构建并保留测试副本，最后一条命令复用它跑满 8 小时。

~~~powershell
$short = .\scripts\stress-rune.ps1 -Optimized -Seconds 15 -SampleSeconds 1 -KeepExe
$testExe = Join-Path $short.Directory 'bin\soak.exe'
.\scripts\stress-rune.ps1 -TestExe $testExe
~~~

`-Optimized` 用独立的 `target/soak-opt` 编译测试程序，只为编译子进程设置 `CARGO_PROFILE_TEST_OPT_LEVEL=2` 与 `CARGO_PROFILE_TEST_DEBUG=0`，保留测试断言。省略此参数时使用 `target` 下的普通测试配置。两种方式都用单任务运行下列命令，从 Cargo 输出中只接受一个匹配的测试产物。首次构建前应准备好离线依赖。

`summary.json` 记录测试程序的 `TestSha256`、构建方式 `TestBuild` 和构建时的 `SourceRevision`。构建前后源版本不一致时记为 `unknown`，有未提交改动时版本附带 `-dirty`。自选 `-TestExe` 和 `-Optimized` 互斥。复用已有测试程序时不会把当前检出版本误认为该程序的源码版本，请保留首次构建报告供对应哈希。

~~~powershell
cargo test --offline --locked -p serialidea-app --bin serialidea-rune --no-run --message-format=json-render-diagnostics
~~~

- **-TestExe** 接受可信的 Rust 单元测试 EXE，例如上述保留的副本，或 Cargo 给出的 `target\debug\deps\serialidea_rune-*.exe` 具体路径。请勿传入普通桌面程序。脚本在运行前检查用例名，执行时指定 `--exact` 和 `--test-threads=1`。自选 EXE 模式不需要 Cargo。
- **-Seconds** 范围 3 至 86400，默认 28800。**-SampleSeconds** 控制进程采样，范围 1 至 300，默认 5。原生吞吐日志约每 10 秒一条，另有结束行。3 秒冒烟只有结束行，不覆盖重连。
- **-GraceSeconds** 默认为 120，限制启动测试进程到退出相对于用例时长的额外开销。**-KeepExe** 保留副本，否则结束时只删除本轮副本。源文件始终保留，其他工作树和当前工作树均可继续构建。

## 边跑边看与中止

每轮会打印独立的 `target\rune-qa\stress-日期时间-随机串` 目录。在另一个 PowerShell 窗口运行以下命令，按提示粘贴目录路径。CSV 按完整记录实时追加，首条吞吐采样写出后才会出现 `throughput.csv`。

~~~powershell
$run = Read-Host 'Run directory'
Get-Content -LiteralPath (Join-Path $run 'resources.csv') -Tail 3
Get-Content -LiteralPath (Join-Path $run 'throughput.csv') -Tail 3
Get-Content -LiteralPath (Join-Path $run 'test.stderr.log') -Tail 5 -Wait
~~~

按 Ctrl+C 结束上面的查看命令。要停止压测，可在压测窗口按 Ctrl+C，或从另一个窗口创建本轮的 STOP 文件。

~~~powershell
New-Item -ItemType File -Path (Join-Path $run 'STOP')
~~~

脚本只管理自己启动的进程。STOP、超时和用例失败都会保留已写记录并抛错。查看 `summary.json` 中的 `Status`、`Error` 和 `ExitCode`。强制终止 PowerShell 宿主或断电可能来不及执行清理和写入摘要。

## 数据口径

| 文件 | 内容 |
| --- | --- |
| resources.csv | UTC 时间、相对进程启动的秒数、工作集与私有字节、线程数、句柄数、累计 CPU 秒、两次采样间按逻辑处理器数归一化的主机 CPU 百分比。首行无区间 CPU |
| throughput.csv | 用例报告的秒数、帧数、切换、拔插、FAST 收包、速率、丢失和历史淘汰。Completed 为 True 的行是最终记录 |
| summary.json | 判定、测试程序 SHA-256、首末及采样峰值、首末采样间平均 CPU、最新吞吐记录和最近一次 AT 应答命中数 |
| test.stdout.log、test.stderr.log | libtest 原始判定、采样行和报错。自动构建还生成 cargo.stdout.log、cargo.stderr.log |

- `FastRxBytes` 是 FAST 累计接收字节。扣除计时前的 `FastInitialBytes` 得到 `FastMeasuredBytes`。平均速率取后者乘 1,000 再除以实测毫秒数 `MeasuredMilliseconds`，包括最后一次等待收发对齐的耗时。只有旧版日志缺少计时窗口时，才按累计量与报告秒数计算。`FastRateBytesPerSecond` 和 `FastMinSampledBytesPerSecond` 来自原生 `rate` 和 `min_sampled_rate`。以上数据仅对应 FAST。
- **FastCoreLostBytes** 对应 `lost`，单位是 FAST 核心队列丢失的字节。**UiSkippedBatches** 对应 `ui_skipped`，单位是界面队列跳过的显示批次。**FastHistoryEvictedPackets** 对应 `expired`，单位是 4096 条有界历史淘汰的包。前两项任一非零会失败。历史正常滚动不会计入丢失。
- `ValidatedFrames` 记录 `validated_frames`。`AtReplyHits` 记录 `hits`。若用例追加 `at_tx`、`loop_rx`、`loop_tx`，对应列记录实际累计字节。旧版缺失字段在 CSV 中留空，在 JSON 中记为 `null`，不能视为零。结束行未提供 `hits` 时，`Metrics.LastAtReplyHits` 保留最近周期值。
- 脚本要求仅一个测试通过，最终时长一致，有标签切换，超过 10 秒有重连，且 FAST 均值至少 80000 B/s。原生用例另行校验历史、连续性和各会话状态。进程资源数据供趋势分析，未设置任意内存或 CPU 合格线。

## 覆盖边界与接口

实际执行 [native.rs](../scripts/native.rs) 的 `tests::five_simulators_remain_independent_and_bounded_under_load`，子进程专用 `SERIALIDEA_SOAK_SECONDS` 指定秒数。它使用 Rune 无头运行时和 `--simulate=all`，覆盖[验收清单](../../docs/ACCEPTANCE_CHECKLIST.md)中的并发、收发与热插拔逻辑。WAVE 在第 10 秒首次断开再重连，之后约每 20 秒一次。每 400 毫秒轮换标签。FAST 持续接收，AT 自动应答，FLOAT 接收波形。LOOP 每 200 毫秒发送含 NUL、非 ASCII 和换行的 8 字节二进制载荷，逐字节验证 TX 与 RX，结束前停发并等到收发总数相等。FAST 在数据进入界面缓存前逐帧核对序号及累计字节。

原生用例在 stderr 输出 `t=…s` 的周期行和 `completed …s` 的完成行，字段用空格分隔。结束时要求 FAST 验证帧数等于累计历史淘汰数加 4,096，AT 有命中与发送，LOOP 双向字节相等且为 8 的正整数倍。窗口启动与二进制依赖检查见[独立回归](../regression/README.md)。实际硬件收发与物理拔插仍须单独验收。
