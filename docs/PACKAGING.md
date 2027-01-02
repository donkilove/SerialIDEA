# Windows x64 单文件打包

从仓库根目录用 64 位 PowerShell 构建。需要仓库指定的 Rust 工具链、MSVC x64 和 Windows SDK。依赖已缓存时可加 `-Offline`，首次获取依赖时去掉此开关。

```powershell
$env:CARGO_BUILD_JOBS = '1'
.\scripts\build-rune.ps1 -Offline
$exe = Get-Item -LiteralPath .\target\portable\serialidea-rune.exe
$exe.VersionInfo | Select-Object ProductName, ProductVersion, FileVersion
Get-FileHash -LiteralPath $exe.FullName -Algorithm SHA256
```

可独立运行的文件是 `target\portable\serialidea-rune.exe`。构建脚本为 `x86_64-pc-windows-msvc` 启用静态 CRT，使用锁定依赖构建 `serialidea-app`。发布流程应直接读取上述路径。Cargo 中间产物位于 `target\x86_64-pc-windows-msvc\rune-portable`。

便携配置 `rune-portable` 继承 `release` 的单代码生成单元、完整 LTO 和去符号，显式选择 `panic = "unwind"` 以启用 Rune 窗口内的异常恢复。默认用 `opt-level = "z"` 缩减代码段。CPU 渲染会持续使用软件光栅器，因此对 `rune-cpu-boot` 单独设 `opt-level = 3`。默认 `[profile.release]` 使用 `"s"` 和 `panic = "abort"`，因此制作可交付的原生便携包时应始终使用发布/构建脚本（选择 `rune-portable`）。

`build.json` 和 `release.json` 中的 `Bytes` 记录实际文件大小。当前优先保留窗口异常恢复、字体和原生系统对话框，不设包体发布门槛。完整发布与来源检查见[发布核对表](RELEASE_CHECKLIST.md)，各版本的实测结果见[测量记录](PERFORMANCE.md)。

## 版本与文件名

从 `V0.0.5` 开始，原生应用和界面包继承根 [Cargo.toml](../Cargo.toml) 的 `workspace.package.version`。构建脚本将其中的版本号写入 Windows 文件与产品版本资源。共享核心 `serialidea-core` 保留独立的包版本。

本地文件名保持为 `serialidea-rune.exe`，便于脚本复用。对外发布时将已验证的文件复制为 `SerialIDEA-V<版本>-win-x64.exe`，校验文件中的名称也要一同更新。具体命令见[发布核对表](RELEASE_CHECKLIST.md)。

## 单文件验收

```powershell
$report = & .\tests\regression\test-portable.ps1 -ExePath $exe.FullName
$report | Format-List Status, Dependencies, Dumpbin, Startup, ExitCode, WindowDetectedMs, Directory
$idle = & .\scripts\smoke-rune.ps1 -Mode idle -Seconds 30
$idle | Format-List
Import-Csv -LiteralPath $idle.Samples | Select-Object -Last 1
```

- [单文件回归](../tests/regression/README.md) 检查普通和延迟导入表，条件允许时用 `dumpbin` 交叉验证。它将 EXE 单独复制到新目录，限制 PATH 为系统目录，用 `--simulate=all` 检查窗口响应、运行时模块、正常退出和配置隔离。无桌面时可用 `-Check Dependencies` 仅查依赖。
- 空闲脚本用 `--simulate=idle` 启动隔离的程序副本，按秒采样工作集、私有内存、CPU 时间、线程和句柄数。每轮在 `target\rune-qa\window-模式-日期时间-随机串\` 下保留 `summary.json`、`samples.csv` 和 `modules.txt`。通过后另更新 `window-idle.csv` 和 `window-idle-modules.txt` 这两个兼容路径。
- 核对 [资源定义](../crates/serialidea-app/resources/serialidea.rc) 中的图标、版本、项目许可和 Rune 许可。两个 RCDATA 资源的 ID 分别为 101、102。应用使用系统字体，目标机应有中文字体及等宽字体。用 `--simulate=wave` 复核中文、等宽收发记录、图标和波形显示。
- 保留 CPU 渲染、原生文件对话框和模拟设备。截图、控件树和输入脚本沿用 [开发版回归流程](RUNE_MIGRATION.md)，由 `--features devtools` 启用。

## 历史对照实验

应用基线为 `49ccbae`，环境为 Windows x64、8 个逻辑处理器、Rust 1.99.1 和 Rune `a9c429f`。三版均使用静态 CRT、CPU 渲染、完整 LTO 和相同依赖特性。当时尚未启用窗口异常恢复，三版使用 `panic = "abort"`。下表用各版构建后的第一次单文件回归和一次 30 秒空闲采样。

| 指标 | 基线 `s` | 全量 `z` | 便携配置 |
| --- | ---: | ---: | ---: |
| EXE 字节数 | 21,320,192 | 17,245,184 | 17,491,456 |
| EXE 大小（MiB） | 20.333 | 16.446 | 16.681 |
| 五口模拟窗口检出（ms） | 107 | 85 | 91 |
| 空闲窗口检出（ms） | 164 | 142 | 162 |
| 空闲末工作集（MiB） | 48.21 | 47.17 | 47.37 |
| 空闲末私有内存（MiB） | 18.82 | 18.71 | 18.94 |
| 空闲进程平均占整机 CPU | 0.01% | 0.02% | 0.01% |

当时的便携版缩小 **3,828,736 字节（17.96%）**。三版的 17 项直接导入一致，均与 `dumpbin` 匹配，运行时模块检查通过且正常退出。产品和文件版本均为 `0.2.0`，两幅图标和两份许可的资源内容与源文件逐字节一致。

为检查绘制开销，每个候选版分别与基线按“基线、候选、候选、基线”交错跑两轮 `smoke-rune.ps1 -Mode wave -Seconds 12`。每版取 4 次整机 CPU 占比的中位数。全量 `z` 为 4.83%（同轮基线 3.84%），便携配置为 4.28%（同轮基线 4.06%）。保留光栅器速度优化使包体增加 246,272 字节，缩小了本次测到的波形 CPU 差距。

另用独立 EXE 副本和空白配置，按上述顺序交错启动 `--simulate=idle` 各 10 次。以 5 ms 间隔轮询主窗口句柄，基线和便携版的检出中位数分别为 68.40 和 63.85 ms。检出 1 秒后，进程累计 CPU 时间中位数分别为 109.38 和 195.31 ms。系统文件缓存未清空，窗口检出不代表首帧完成。共用机器负载有波动，模拟模式也跳过了用户配置和硬件枚举。不能据此断言冷启动或空闲 CPU 有稳定改善，集成新功能后需在目标机复测。
