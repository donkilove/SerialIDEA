# SerialIDEA 原生工作台与模拟串口

此分支为 `feat/rune-ui`，从 `2a150f7b45f8d06c2350e344195280e2a07dba64` 开始。原生版、模拟设备和原 Tauri 版共用 `serialidea-core`。旧版的 `src/` 与 `src-tauri/` 暂时保留，方便对照同一份输入数据和配置。

## 五分钟体验

在 Windows x64 上，从项目根目录运行便携版。构建命令见下文。

```powershell
.\target\portable\serialidea-rune.exe --simulate=all
```

标题栏出现“模拟环境”时，应用仅枚举内存中的模拟设备，使用默认指令、规则、快捷槽位和布局。普通启动会同时列出系统串口和模拟口，读取现有的 `%APPDATA%\SerialIDEA` 配置，等待用户手动连接。普通模式下选用模拟口不会把该端口或波特率写成下次启动的硬件设置。普通模式下的指令库、规则、快捷槽位和布局仍会保存。

| 切换到 | 可以验证的操作 | 预期结果 |
| --- | --- | --- |
| `SIM:WAVE` | 点击“模拟拔出”，等到“等待重连”后点击“模拟插入” | 每秒 50 组 CH1 / CH2 / CH3，旧日志保留，恢复后“重连”计数加一 |
| `SIM:FAST` | 查看底栏，按 Ctrl+F 输入 `ERROR`，冻结再恢复 | 默认 921600、8N1，理论有效速率 92,160 B/s，帧号递增。冻结时 RX 继续增长 |
| `SIM:AT` | 打开 Alt+7，观察“AT 握手回复 OK” | 每秒收到一次 `AT\r\n`，默认规则延时 10 ms 后回复 `OK\r\n`，命中计数增加 |
| `SIM:LOOP` | 输入“温度”并按 Enter，或用 Alt+8 执行“串口回环自检流” | 默认 CRLF 结尾，中文示例的 TX 与 RX 各 8 字节。回环序列可检查期望应答和超时 |
| `SIM:FLOAT` | 点击通道、缩放、暂停和恢复波形 | 每秒 50 组小端 f32，三路值后跟 JustFloat 帧尾。暂停图表时后台继续采样 |

Ctrl+Tab 和 Ctrl+Shift+Tab 可循环切换标签，Ctrl+T 新建，Ctrl+W 关闭，F5 连接或断开。单独体验时，把 `--simulate=all` 里的 `all` 换成 `wave`、`fast`、`at`、`loop` 或 `float`。仅传 `--simulate` 默认进入波形，`--simulate=idle` 等待手动连接。手动打开 AT 口时需要自行启用自动应答。模拟环境仍允许用户明确选择文件进行读取、抓包或导出。

## 构建与运行

需要 Rustup、MSVC x64 工具链和 Windows SDK。仓库固定 Rust 版本，`Cargo.lock` 和根清单固定 Rune 与 rune-kit 的 Git 版本。首次编译需要取得依赖。原生构建不需要安装前端 npm 依赖。

```powershell
cargo run --locked -p serialidea-app -- --simulate=all
.\scripts\build-rune.ps1
.\scripts\smoke-rune.ps1 -Mode all -Seconds 30
```

便携构建显式指定 `x86_64-pc-windows-msvc` 目标和 `+crt-static`，使用 CPU 渲染，输出 `target\portable\serialidea-rune.exe`。图标、版本、项目许可和 Rune 许可嵌入 EXE。系统字体和 Windows 串口驱动仍由目标机器提供。打包以该脚本的产物为准，普通 Cargo Release 构建可能动态链接 MSVC 运行库。

`smoke-rune.ps1` 在独立的子进程配置目录中启动便携版，按秒记录工作集、私有内存、CPU 时间和线程数，检查主窗口响应及加载的运行库，最后发送正常关闭请求。结果在 `target\rune-qa\window-<模式>.csv` 和对应的 `-modules.txt`。窗口出现时间仅表示检测到 Windows 主窗口句柄的耗时。

## 代码边界

| 路径 | 职责 |
| --- | --- |
| `crates/serialidea-core/src/simulator.rs` | 实现 `serialport::SerialPort`，按时钟生成数据，独占打开，模拟断开、重插、线路状态和字节注入 |
| `crates/serialidea-core/src/link.rs`、`session.rs` | 选择设备驱动，复用读写线程、分帧、事件泵、会话、日志、重连、抓包和自动化 |
| `crates/serialidea-app/src/main.rs`、`driver.rs` | 命令行隔离、窗口生命周期、配置、标签和动作分发 |
| `crates/serialidea-app/src/events.rs`、`files.rs`、`library.rs` | 合并跨线程唤醒、应用事件批次、文件任务和库编辑验证 |
| `crates/serialidea-ui/workbench/` | 工作台、标签、可拖动分隔条、快捷键、命令面板和视图状态 |
| `crates/serialidea-ui/terminal/`、`composer/`、`plotter/` | 虚拟列表、发送与输入法组合、实时曲线和游标 |
| `crates/serialidea-ui/panels/`、`components/`、`theme/` | 功能面板、公共控件、图标、字体与颜色 |
| `tests/scenes/`、`tests/scripts/`、`tests/fixtures/` | 场景入口和验收清单、输入脚本及端到端测试、固定串口样本 |

默认工作区成员为三个原生 crate。`cargo test --locked` 使用默认成员。`.\scripts\check.ps1` 额外验证旧前端和整个工作区，需预先安装旧版的 npm 依赖。

### 数据保真与容量

- 模拟口在打开设备的边界接入，接收数据会经过和硬件相同的分帧、自动应答及波形解析流程。测试可用 `Simulator::inject` 对已打开的端口注入二进制帧。每口待接收队列上限为 1 MiB，超出会报错。拔出会使旧句柄失效，即使立即重新插入也会识别断开。
- 连接代次区分新旧连接。日志和波形各有清空版本号，清空后迟到的旧数据会被忽略。自动重连会保留日志和在线修改的分帧参数。断开会停止定时发送、文件任务及序列执行。
- 核心日志保留最近 4,096 帧，图表保留 2,000 个采样点。终端只排版可见区域和少量预读行。冻结和筛选独立维护显示行，原始接收继续。持续保存完整 RX 数据可在 Alt+3 开启二进制抓包。
- `expired` 表示环形日志淘汰的历史帧数，`lost` 表示串口事件队列丢失的字节数。UI 另有 256 批次的有界队列，过载时优先保留连接状态，并报告跳过的显示批次。三者应分别检查。

## AI 回归与截图

```powershell
# 格式、依赖树、严格 Clippy、Rust 测试、交互回放和截图
.\scripts\check-rune.ps1

# 原生五口压力测试，约每 400 ms 切换标签，在第 10 秒起每 20 秒拔插波形口
.\scripts\check-rune.ps1 -SoakSeconds 300

# 只构建开发工具版并重新生成截图和控件树
.\scripts\check-rune.ps1 -ScenesOnly
```

`tests/scripts/native.rs` 通过 Rune Runtime 注入按键、鼠标和输入法事件，验证字节、计数、图表和各会话状态。五口测试会检查高速口末尾 4,096 帧的连续编号、丢失计数、波形通道、热插拔次数、自动应答和空闲回环口。`tests/scenes/checks.json` 定义截图尺寸、缩放、控件边界、预期文本及不应出现的控件。脚本会检查控件树警告和 PNG 尺寸，在 `target\rune-qa` 输出同名的 PNG 与 JSON。

| 场景 | 使用方式 |
| --- | --- |
| `empty`、`dashboard`、`sessions`、`fast`、`inspector`、`reply`、`offline` | 固定数据用于检查布局、高亮和静态状态。预置的已连接标记不代表设备实际在线 |
| `tabs`、`filter`、`plot`、`palette` | 在固定场景上执行脚本，核对标签切换、日志过滤、波形交互和命令面板 |
| `loopback`、`reconnect`、`live-tabs`、`live-all`、`live-fast` | 使用模拟驱动和真实时钟。帧号、收发量和时间会浮动，按状态、字节和关键控件验收。高速场景必须实际填满环形日志并开始淘汰旧帧 |

开发工具版可以单独回放失败场景。以下命令运行五口模拟和一次拔插，输出不同的截图及控件树。

```powershell
cargo build --locked -p serialidea-app --features devtools
$exe = ".\target\debug\serialidea-rune.exe"
New-Item -ItemType Directory -Force target\rune-qa | Out-Null
& $exe --scene live-all --realtime --at 1.2 --size 1366x768 --scale 1 --settle --snap target\rune-qa\live-all.png --tree target\rune-qa\live-all.json
& $exe --scene live --script tests\scripts\reconnect.json --realtime --at 1.5 --size 1280x800 --scale 1 --settle --snap target\rune-qa\reconnect.png --tree target\rune-qa\reconnect.json
```

新增场景时，先在 `tests/scenes/mod.rs` 注册初始状态，用稳定的控件 key 编写 `tests/scripts/*.json`，在 `checks.json` 添加断言。真实串口时序交给 `--realtime` 的模拟驱动，中文组合输入、重连后的数据隔离、格式与字节比对放到 Rust 测试。开发工具通过 `devtools` 显式启用，便携版保留模拟设备，省去场景和回放工具。

## 2027 年 1 月 1 日的本机验证

本次使用 Windows x64、8 个逻辑处理器、Rust 1.99.1 和默认 CPU 渲染。便携版大小 21,254,144 字节，约 20.27 MiB。MSVC 导入表只列出系统 DLL。默认依赖树不含 Tauri、Wry、WebView2 和 Rune 回放工具。

| 检查 | 结果 |
| --- | --- |
| 代码与旧版回归 | 格式和严格 Clippy 通过，Rust 95 项通过，1 项真实串口测试跳过。原前端 6 项测试和生产构建通过 |
| 界面 | 17 个场景通过，包含 960×620 小窗口及 150% 缩放。1366×768 高速实时场景挂载 30 行，最新帧号与淘汰计数一致 |
| 五口无头压力测试 | 300 秒内切换 733 次，波形口拔插并重连 15 次。高速口累计接收 27,713,294 B，丢失 0 B，历史日志淘汰 671,838 帧。末尾 4,096 帧编号连续 |
| 便携版五口窗口 | 300 次按秒采样，工作集从 61.16 MiB 增至 96.87 MiB，最后约两分钟从 94.89 MiB 增至 96.87 MiB |
| 便携版高速口窗口 | 120 次按秒采样，工作集从 60.34 MiB 增至 72.27 MiB |

两轮便携版窗口测试均保持响应、正常退出，未检测到 WebView2、CEF 和外置 VC 运行库模块，未写入测试配置。两轮采样部分重叠，期间还执行了开发构建和回归。上述结果用于复现和对照，无法推断全天内存变化或目标工控机性能。

## 验证范围

模拟设备覆盖应用内的数据流和界面交互。真实 USB 转串口驱动、硬件流控、电气时序、物理拔插、Windows 中文输入法候选窗、远程桌面和旧版 Windows 工控机仍需在对应环境确认。README 提供单独启用的真实串口回环测试，默认测试不会打开物理串口。
