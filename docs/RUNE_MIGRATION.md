# SerialIDEA 原生工作台与模拟串口

自 `V0.0.5` 起，`main` 使用 Rune 原生工作台。迁移以 [V0.0.4](https://github.com/donkilove/SerialIDEA/releases/tag/V0.0.4) 为对照基线。原生版与模拟设备均基于 `serialidea-core`；旧版 Tauri 前端（`src/` 与 `src-tauri/`）已从 `main` 退役清理，历史源码与二进制归档在标签 `V0.0.4`。

## 五分钟体验

在 Windows x64 上下载 [V0.0.5 便携版](https://github.com/donkilove/SerialIDEA/releases/tag/V0.0.5)，在下载目录运行第一条命令。从源码构建的用户在仓库根目录运行第二条即可。

```powershell
.\SerialIDEA-V0.0.5-win-x64.exe --simulate=all
# 或使用本地构建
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

### 单口故障演练与录制数据回放

除上述五个常用口，还可以单独指定以下七个模拟口。应用里的设备选择菜单也可手动切换。内置回放使用固定字节，所有模拟设备均由该进程独占。具体字节和边界见[模拟夹具](../tests/fixtures/sim-README.md)。

| 参数 | 观察什么 |
| --- | --- |
| `--simulate=modbus` | 查询 1 号从站的保持寄存器。选择该口会切到 HEX，输入为空时预填 6 字节请求，由发送器追加两字节 Modbus CRC。不要重复添加 CRC |
| `--simulate=gbk` | GB18030 的中文字符拆包到达，原始分帧下对照字节和“温度=25.6℃ 湿度=60%” |
| `--simulate=noise` | 非法文本、损坏的校验、非有限浮点与截断字节。通过 HEX 和字节检查器核对原始内容 |
| `--simulate=burst` | 每批 256 行，观察终端的跟随、冻结、搜索和历史淘汰 |
| `--simulate=flaky` | 设备自行掉线，模拟两次重开失败再恢复。试着在等待期间取消重连 |
| `--simulate=long` | 长文本跨分帧阈值。点开一帧，检查多页字节、复制和随后到达的短帧 |
| `--simulate=replay` | 从头发送一次内置抓包，保持连接。断开重开可以再播一次 |

有原始 RX 抓包时可以通过菜单载入，也可以用命令行直接回放。只在本机使用可以处理的文件。单次上限 8 MiB，读取在后台完成。回放保留字节顺序，文件本身没有记录原设备的时序、串口参数或 TX。不会将本地输入回发到硬件。

```powershell
.\target\portable\serialidea-rune.exe --replay ".\tests\fixtures\sim-replay.bin"
```

### 日志、应答与工作台状态

- 手动断开后，改选串口仍可查看和导出旧日志。底栏标注原来的数据来源。新端口打开成功才清除旧日志和波形。自动重连保留历史，断线前后的片段分开解析，图线断开。
- 每个标签有自己的跟随、筛选、标记、冻结、编码、曲线、高亮开关与规则。最后明确修改的高亮开关和规则分别作为新标签及下次启动的默认值。指令、应答规则、序列、快捷槽、主题和面板布局共享。自动应答是否开启、命中次数以及运行中的序列属于会话。
- 正常模式保留原来的设备配置和窗口位置，不恢复运行中的发送任务。模拟或回放进程只保存本次运行的界面状态。与旧版共用同一份配置时，建议先关闭另一版再修改，避免同时写入。
- 在终端工具栏点“导出终端记录”，可保存最近 4,096 帧中的全部收发记录、仅 RX 文本或仅 RX 原始字节。“当前视图”会保留当前筛选和冻结范围。要保存完整接收流，先开启 RX 持续写盘，结束后点击停止。窄窗口下用 Alt+3 打开“文件与抓包”，也能完成这些操作。
- 便携版捕获到 Rune 窗口回调异常时会尝试断开所有会话，暂停窗口动作。可以复制不含原始报文的诊断。仅在确认会话已停止、标签仍可用时手动回到工作台。返回后需自行检查发送内容并重新连接。进程被系统终止时无法恢复内存里的草稿。

## 构建与运行

需要 Rustup、MSVC x64 工具链和 Windows SDK。仓库固定 Rust 版本，`Cargo.lock` 和根清单固定 Rune 与 rune-kit 的 Git 版本。首次编译需要取得依赖。原生构建不需要安装前端 npm 依赖。

```powershell
cargo run --locked -p serialidea-app -- --simulate=all
.\scripts\build-rune.ps1
.\scripts\smoke-rune.ps1 -Mode all -Seconds 30
```

便携构建显式指定 `x86_64-pc-windows-msvc` 目标和 `+crt-static`，使用 CPU 渲染，输出 `target\portable\serialidea-rune.exe`。图标、版本、项目许可和 Rune 许可嵌入 EXE。系统字体和 Windows 串口驱动仍由目标机器提供。打包以该脚本的产物为准，普通 Cargo Release 构建可能动态链接 MSVC 运行库。

`smoke-rune.ps1` 在独立的子进程配置目录中启动便携版，按秒记录工作集、私有内存、CPU 时间和线程数，检查主窗口响应及加载的运行库，最后发送正常关闭请求。每次运行的摘要、采样和模块清单分别保存到 `target\rune-qa\window-模式-日期时间-随机串\` 里的 `summary.json`、`samples.csv` 和 `modules.txt`。窗口出现时间仅表示检测到 Windows 主窗口句柄的耗时。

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

工作区包含三个纯 Rust 原生 crate（`serialidea-core`、`serialidea-ui`、`serialidea-app`）。`cargo test --locked` 与 `.\scripts\check-rune.ps1` 无需任何 Node.js / npm 依赖。

### 数据保真与容量

- 模拟口在打开设备的边界接入，接收数据会经过和硬件相同的分帧、自动应答及波形解析流程。测试可用 `Simulator::inject` 对已打开的端口注入二进制帧。每口待接收队列上限为 1 MiB，超出会报错。拔出会使旧句柄失效，即使立即重新插入也会识别断开。
- 连接代次区分新旧连接。日志和波形各有清空版本号，清空后迟到的旧数据会被忽略。自动重连会保留日志和在线修改的分帧参数。断开会停止定时发送、文件任务及序列执行。
- 核心日志保留最近 4,096 帧，图表保留 2,000 个采样点，最多 64 个通道，单个通道名最多 128 字节。超限时提示，原始串口数据照常记录。终端只排版可见区域和少量预读行。冻结和筛选独立维护显示行，原始接收继续。持续保存完整 RX 数据可用终端工具栏或 Alt+3 开启二进制抓包。
- `expired` 表示环形日志淘汰的历史帧数，`lost` 表示串口事件队列丢失的字节数。UI 另有 256 批次的有界队列，过载时优先保留连接状态，并报告跳过的显示批次。三者应分别检查。

## 自动化与验证边界

- [自动化测试指南](TESTING.md)列出快速回归、单场景回放、控件树、实窗探针和多小时压测。测试工具由 `devtools` 特性显式启用，便携版保留模拟设备和抓包回放。
- [功能对照矩阵](FEATURE_MATRIX.md)按旧版验收清单列出功能、差异和复测路径。[工作台设计规范](DESIGN_SYSTEM.md)说明布局、主题和键盘交互。
- [打包说明](PACKAGING.md)和[发布核对表](RELEASE_CHECKLIST.md)说明如何核对构建来源、依赖和独立运行。[测量记录](PERFORMANCE.md)列出每次实际测试的版本、参数和结果。
- 使用模拟总线可以检查应用内的完整数据通路。实际 USB 转串口驱动、硬件流控、电气时序、物理拔插、Windows 中文输入法候选窗、远程桌面和离线工控机需要在对应环境复核。默认测试不会打开物理串口。
