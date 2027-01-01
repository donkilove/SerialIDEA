# SerialIDEA（串口IDEA）

面向 Windows 的串口调试工作台。自 **V0.0.5** 起，`main` 默认开发和发布 **Rust + Rune + rune-kit** 原生版。程序复用 `serialidea-core`，采用 CPU 渲染，无需安装 WebView2、Node.js 或前端开发服务器。

## 下载与运行

**[下载 SerialIDEA V0.0.5 · Windows x64](https://github.com/donkilove/SerialIDEA/releases/download/V0.0.5/SerialIDEA-V0.0.5-win-x64.exe)** · [发行说明与校验文件](https://github.com/donkilove/SerialIDEA/releases/tag/V0.0.5)

从发行页下载 EXE，双击即可使用。需要校验时，在 PowerShell 运行 `Get-FileHash .\SerialIDEA-V0.0.5-win-x64.exe -Algorithm SHA256`，与同一发行页的 `SHA256SUMS.txt` 对照。

选择设备后按 `F5` 连接，也可双击设备。没有硬件时，可以点“试用模拟口”，或在下载目录打开 PowerShell 运行五口演示。

```powershell
.\SerialIDEA-V0.0.5-win-x64.exe --simulate=all
```

按 `Ctrl+Tab` 切换波形、高速日志、自动应答、回环和二进制波形。点击“模拟拔出”和“模拟插入”体验断线重连。该模式不连接物理串口，也不改写用户配置。

从旧版升级时，请先退出旧程序并备份 `%APPDATA%\SerialIDEA\`。两版共用配置目录。需要对照或回退时可下载 [V0.0.4 Tauri 版](https://github.com/donkilove/SerialIDEA/releases/tag/V0.0.4)。

## 从源码运行原生版

需要 Windows x64、Rustup、MSVC 和 Windows SDK。仓库通过 `rust-toolchain.toml` 固定 Rust 版本。第一次构建需要下载 Rust 依赖。构建便携版后，双击 `target\portable\serialidea-rune.exe` 启动，或用 [demo-rune.cmd](scripts/demo-rune.cmd) 打开五口演示。

```powershell
# 无硬件，自动连接三通道波形
cargo run --locked -p serialidea-app -- --simulate

# 常规启动，手动选择实际串口或模拟口
cargo run --locked -p serialidea-app

# 生成静态链接 MSVC 运行库的便携版
.\scripts\build-rune.ps1

# 检查代码、运行测试、回放交互并生成截图和控件树
.\scripts\check-rune.ps1
```

| 命令行参数 | 启动时的行为 |
| --- | --- |
| `--simulate` 或 `--simulate=wave` | 打开 `SIM:WAVE`，每秒 50 组文本波形 |
| `--simulate=fast` | 打开 `SIM:FAST`，按 921600 baud、8N1 产生连续编号的日志 |
| `--simulate=at` | 打开 `SIM:AT`，每秒收到一次 AT，并启用默认自动应答 |
| `--simulate=loop` | 打开 `SIM:LOOP`，按字节回环，适合测试 HEX、中文、文件和序列 |
| `--simulate=float` | 打开 `SIM:FLOAT`，使用 JustFloat 二进制波形 |
| `--simulate=all` | 同时连接以上五个设备，默认显示波形标签 |
| `--simulate=idle` | 仅展示模拟口，等待手动连接 |
| `--simulate=modbus` | Modbus RTU 从站，预填读保持寄存器请求，含 CRC 预览 |
| `--simulate=gbk` | 拆包发送中文，观察 GB18030 解码 |
| `--simulate=noise` | 异常字节、校验和非有限浮点测试数据 |
| `--simulate=burst` | 每批 256 行，测试突然刷屏 |
| `--simulate=flaky` | 自行掉线并经历两次重试失败后恢复 |
| `--simulate=long` | 长行和随后到达的短行 |
| `--simulate=replay` | 回放内置合成抓包 |
| `--replay ".\tests\fixtures\sim-replay.bin"` | 回放不超过 8 MiB 的 RX 原始抓包，读取完毕后自动连接模拟设备 |

以上模式都使用独立模拟总线和内存配置。主动选择的载入、回放、抓包和导出路径仍会实际读写。测试时可以点击设备名下方的“模拟拔出”和“模拟插入”触发断线与重连。详细说明见 [原生工作台与自动化测试](docs/RUNE_MIGRATION.md)。

## 日常使用

- **单文件运行**。程序内含界面、CPU 渲染器、图标和串口核心。开发版可额外启用 Rune 截图、控件树和交互回放。
- **工作台**。可切换深浅主题、调整分栏尺寸、拖动标签排序。用 `Ctrl+K` 搜索命令，双击分隔条最大化面板。
- **多标签会话**。各页独立维护连接、草稿、日志、筛选、高亮、波形和统计。改选端口后仍可导出旧记录，新端口打开成功才重置。
- **高速终端**。串口线程处理收发和分帧，Rune 只排版当前视口及少量预读行。历史保留最近 4,096 帧，长时间留存完整接收流可启用 RX 持续抓包。

## 核心功能

### 串口连接与热插拔恢复
- 自动枚举系统真实硬件串口（每 2 秒刷新），展示端口名及 USB/硬件描述；连接期间锁定设备与通信参数，开关串口自动清理驱动缓冲。
- 波特率支持任意正整数输入及常用档位快捷选择；数据位 `5 / 6 / 7 / 8`、停止位 `1 / 2`、校验 `None / Odd / Even`、流控 `无 / RTS-CTS / XON-XOFF`。
- 支持 **掉线自动重连**。原端口恢复后保留历史日志并提示重连成功。定时发送、抓包和序列需手动重新开启。
- 连接后可切换 `DTR` / `RTS` 输出，每 250 ms 轮询 `CTS / DSR / RI / CD` 状态。

### 终端视图、分帧、高亮与帧检查器
- 支持 **文本（UTF-8 / GBK·GB18030）**、**HEX**、**HEX+ASCII 双栏对照**、**DEC** 四种视图，时间戳开关、自动滚动、冻结显示快照与 `Ctrl+F` 实时过滤。
- 支持三种接收分帧模式在线切换：**空闲超时合包（0–5000 ms）**、**按换行符 `\n` 分帧**、**原始直出**。
- 支持 **终端关键字/正则高亮规则**（内置 `ERROR/WARN/OK` 配色，支持自定义 5 色规则与持久化）。
- 点击任意数据帧，可在右侧「帧字节检查器」实时查看多进制、UTF-8/GBK、`XOR-8 / SUM-8 / LRC / CRC-8 / CRC-16(MODBUS & CCITT) / CRC-32` 校验及首字节 LE/BE 数值解码。
- 在终端工具栏或按 `Alt+3` 可导出全部收发记录、仅 RX 文本、仅 RX 原始字节或当前视图。需要长期保存数据时可开启 RX 持续抓包，直接写入 `.bin` 文件。

### 发送器、校验封装、波形与自动化
- 支持 UTF-8 / HEX / DEC 发送、10 种校验选项（含 LE/BE）、可选 **帧头/帧尾 HEX 封装**、**文本转义（`\r \n \t \0 \\ \xHH`）**、实时帧长预览与 `↑ / ↓` 发送历史翻阅。
- 支持分组树形「指令库」、8 个快捷槽位（`Ctrl+1..8` 载入、`Ctrl+Shift+1..8` 直发）、载入文本文件及 按波特率以 256–4096 B 分块流式发送文件。
- **实时波形示波器（`Alt+6`）**。支持 CSV、键值对及 VOFA+ `FireWater` / `JustFloat`，可缩放、平移、暂停、调整通道样式、放置 A/B 游标并导出 CSV 和 PNG。图表保留最近 2,000 个点，最多显示 64 个通道。
- **自动应答引擎（`Alt+7`）**。按文本 / HEX / 正则匹配 RX 后延时回复，带防回环节流与命中计数。
- **指令序列 / 产测流（`Alt+8`）**。多步编排、期望应答与超时 Pass/Fail 判定、有限或无限循环老化测试。

## 快捷键

| 快捷键 | 功能 |
| :--- | :--- |
| `F5` | 选口、连接、断开或取消等待重连 |
| `F11` / `Esc` | 最大化终端或还原 / 退出当前弹层或最大化 |
| `Ctrl+K` | 打开随处搜索命令与指令面板 |
| `Ctrl+T` | 新建串口会话标签页 |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | 切换到下一个 / 上一个会话（原生版） |
| `Ctrl+W` | 关闭当前会话（原生版） |
| `Ctrl+S` | 保存参数与布局（原生版） |
| `Ctrl+F` | 终端内日志过滤 |
| `Ctrl+1..8` / `Ctrl+Shift+1..8` | 载入 / 直接发送快捷槽位 1–8 |
| `↑` / `↓` | 发送框翻阅历史发送记录 |
| `Enter` / `Shift+Enter` | 发送框发送 / 换行 |
| `Alt+1` / `Alt+2` / `Alt+3` | 切换「串口与参数 / 指令库 / 文件与抓包」面板 |
| `Alt+4` / `Alt+5` / `Alt+6` | 切换「底部发送区 / 帧检查器 / 实时波形」 |
| `Alt+7` / `Alt+8` | 切换「自动应答 / 指令序列产测流」面板 |

## 配置持久化

普通模式的配置保存在 `%APPDATA%\SerialIDEA\`，兼容从 `%APPDATA%\ComTester\` 读取旧配置。模拟模式不会覆盖这些文件。
- `settings.ini` 保存串口偏好、收发配置、分帧与封装选项、8 快捷槽位
- `commands.json` 保存分组指令库
- `highlights.json` 保存终端关键字/正则高亮规则
- `autoreply.json` 保存自动应答规则
- `sequences.json` 保存指令序列 / 产测流
- `layout.json` 保存面板尺寸、展开状态和主窗口位置
- `rune.json` 保存浅色主题、高亮默认开关和高级发送栏状态

## 验证与测试

```powershell
# 仅运行原生工作区默认成员的测试
cargo test --locked

# 更新自动化截图和控件树，输出到 target/rune-qa
.\scripts\check-rune.ps1 -ScenesOnly

# 五口并发运行 300 秒，反复切换会话和模拟热插拔
.\scripts\check-rune.ps1 -SoakSeconds 300

# 在 Windows 桌面启动便携版，检查真实窗口、进程模块和正常退出
.\scripts\smoke-rune.ps1 -Mode all -Seconds 30

# 同时检查旧前端和整个 Rust 工作区，安装 npm 依赖后使用
.\scripts\check.ps1

# 可选：连接 TX/RX 短接的真实硬件串口执行 10 帧回环测试
$env:SERIALIDEA_HW_PORT="COM10"
$env:SERIALIDEA_HW_BAUD="9600"
cargo test --locked -p serialidea-core hardware_loopback_round_trip -- --ignored --nocapture
```

## 旧版 Tauri 对照运行

需要 Rust stable（MSVC）、Node.js 20+、Windows 10/11（内置 WebView2 Runtime）。

```powershell
npm install
npm run tauri dev
```

也可构建旧版程序或 NSIS 安装包。

```powershell
# 仅构建 Tauri Release 可执行文件
npx tauri build --no-bundle

# 构建完整安装包（NSIS）
npm run tauri build
```

## 文档与路线图

- [测试与复现](docs/TESTING.md) · [测量记录](docs/PERFORMANCE.md) · [发布核对表](docs/RELEASE_CHECKLIST.md)
- [功能对照矩阵](docs/FEATURE_MATRIX.md) · [模拟数据说明](tests/fixtures/sim-README.md)
- [迁移与使用说明](docs/RUNE_MIGRATION.md)
- [架构设计](docs/ARCHITECTURE.md)
- [演进清单](TODO.md)
- [变更日志](CHANGELOG.md)

## 许可证

本项目采用 **[MIT + No Capture License (MITNC-1.1)](LICENSE)**（`SPDX-License-Identifier: LicenseRef-MITNC-1.1`），详见根目录 [LICENSE](LICENSE)。
