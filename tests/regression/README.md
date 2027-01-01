# Windows 单文件回归

使用 64 位 Windows PowerShell 5.1 或 pwsh，从仓库根目录执行。测试脚本本身不构建应用。仅传入可信的 SerialIDEA x64 桌面 EXE。启动检查要求可创建窗口的桌面会话。

~~~powershell
$exe = '.\target\portable\serialidea-rune.exe'
$report = & .\tests\regression\test-portable.ps1 -ExePath $exe
$report | Format-List
~~~

从 `scripts/release-rune.ps1` 调用时，将 `$exe` 指向已生成的单文件。成功只返回一个对象，失败抛出终止错误，调用方应直接传播异常。脚本不会退出调用方的 PowerShell 进程。无需检查上一条外部命令的 `$LASTEXITCODE`。

~~~powershell
$check = Join-Path $PSScriptRoot '..\tests\regression\test-portable.ps1'
$report = & $check -ExePath $exe -Seconds 5
Write-Host "Portable QA $($report.Status)  $($report.Directory)"
~~~

| 参数 | 行为 |
| --- | --- |
| -Check All | 默认。依赖检查通过后启动同一个副本 |
| -Check Dependencies | 仅解析依赖，无桌面时可用。不会运行待测程序 |
| -Check Startup | 仅做独立启动与运行时模块检查，不能替代导入检查 |
| -DumpbinPath | 指定 dumpbin.exe。默认从 PATH、Visual Studio 的 vswhere 依次查找 |
| -NoDumpbin | 单独验证内置 PE 解析路径。不与 -DumpbinPath 同用 |
| -StartupTimeoutSeconds、-Seconds | 默认等主窗口最多 30 秒，随后观察响应 5 秒，正常关闭另等至多 10 秒 |

每次创建独立的 `target\rune-qa\portable-日期时间-随机串` 目录。`summary.json` 包含散列、导入名、异常项、dumpbin 状态、窗口出现耗时和退出码。副本退出后删除。日志、资源 CSV 和模块 CSV 留在本轮目录中。

## 判定范围

1. 直接读取 x64 PE32+ 普通和延迟导入表。按系统库与 Windows API 集合检查，拒绝未批准的依赖以及直接导入 VC、UCRT 等动态运行库。即使开发机的 System32 安装了可再发行包也不能通过。新增系统依赖需核实后更新 [imports.ps1](imports.ps1) 中的列表。
2. 若可用，再用 `dumpbin /dependents` 交叉核对，两份清单必须一致。找不到工具时给出安装 MSVC 工具或指定路径的提示，并在报告中记为 `Unavailable`，仍执行内置检查。显式禁用记为 `Disabled`。此检查提供无直接动态 CRT 依赖的二进制证据，构建脚本仍需启用 `+crt-static`。
3. 从仅含单个 EXE 的目录用 `--simulate=all` 启动，子进程限定系统 PATH，单独设置 APPDATA、LOCALAPPDATA、USERPROFILE 和临时目录。观察真实主窗口响应，枚举加载模块，调用正常关闭，确认进程返回零且未写应用配置。失败时仅清理自己的子进程。若机器注入了第三方模块，请查阅 `modules.csv` 并在干净桌面复核。
4. Windows 自身可能间接加载 `msvcrt`、`ucrtbase` 或 `msvcp_win`。运行时按模块路径及名称检查，静态 CRT 判定依据 EXE 的直接导入。启动时未触发的动态加载、其他 Windows 版本、无 WebView2 的离线产线机及真实硬件仍需按[验收清单](../../docs/ACCEPTANCE_CHECKLIST.md)另测。

## 脚本自检

~~~powershell
powershell.exe -NoProfile -File .\tests\regression\test-qa.ps1
pwsh -NoProfile -File .\tests\regression\test-qa.ps1
~~~

自检覆盖 Cargo 产物选择、日志拆行、旧格式、长跑计数、丢失分类、零用例误通过和 PE 依赖策略。它不代替 [五口短测与长稳](../stress/README.md) 或上述实际窗口检查。

还可传入现成的 Rust 测试 EXE，实测压测脚本的实时输出和中止。该检查在收到首条吞吐采样后创建本轮 STOP 文件，核对两份 CSV、摘要、子进程退出、源文件保留和临时副本清理。

~~~powershell
.\tests\regression\test-qa.ps1 -TestExe $testExe
~~~
