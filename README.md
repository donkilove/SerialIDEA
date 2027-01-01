# SerialIDEA（串口IDEA）

面向 Windows 的串口调试工作台。`feat/rune-ui` 分支使用 **Rust + Rune + rune-kit** 实现原生界面，复用 `serialidea-core`。默认采用 CPU 渲染，原生程序不依赖 WebView2、Node.js 或前端开发服务器。原 Tauri 版本保留用于对照验证。

## 原生版快速开始

已构建便携版时，直接双击 `target\portable\serialidea-rune.exe` 可使用本机串口和模拟设备。程序不会自动打开硬件。想先体验多个模拟设备，在仓库根目录运行以下命令。

```powershell
.\target\portable\serialidea-rune.exe --simulate=all
```

从源码运行需要 Windows x64、Rustup、MSVC 和 Windows SDK。仓库通过 `rust-toolchain.toml` 固定 Rust 版本。第一次构建需要下载 Rust 依赖。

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

以上模式都使用独立模拟总线和内存配置。测试时可以点击设备名下方的“模拟拔出”和“模拟插入”触发断线与重连。详细说明见 [原生工作台与自动化测试](docs/RUNE_MIGRATION.md)。

## 特性亮点

- **便携运行**：原生版将界面、CPU 渲染器、图标和串口核心编译进一个 Windows EXE。开发版可单独启用 Rune 截图和交互回放工具。
- **OpenIDEA 风格工作台**：无边框自定义标题栏、左右极窄工具条、可折叠/拖拽 Islands 面板、`Ctrl+K` 随处搜索命令面板、高对比暗色主题与工作区/窗口布局持久化。
- **多标签串口会话**：支持同时开启多个硬件串口会话标签页（`Ctrl+T`），各自独立维护串口线程、配置、日志、热插拔自动重连与统计。
- **高速终端**：独立串口线程负责读写和分帧，原生版在进程内接收 Rust 事件批次，终端只排版可见区域及上下少量预读行。

## 旧版 Tauri 对照运行

前置条件：Rust stable（MSVC）、Node.js 20+、Windows 10/11（内置 WebView2 Runtime）。

```powershell
npm install
npm run tauri dev
```

构建轻量 Release 可执行文件或 NSIS 安装包：

```powershell
# 仅构建 Tauri Release 可执行文件
npx tauri build --no-bundle

# 构建完整安装包（NSIS）
npm run tauri build
```

## 核心功能

### 串口连接与热插拔恢复
- 自动枚举系统真实硬件串口（每 2 秒刷新），展示端口名及 USB/硬件描述；连接期间锁定设备与通信参数，开关串口自动清理驱动缓冲。
- 波特率支持任意正整数输入及常用档位快捷选择；数据位 `5 / 6 / 7 / 8`、停止位 `1 / 2`、校验 `None / Odd / Even`、流控 `无 / RTS-CTS / XON-XOFF`。
- 支持 **掉线自动重连**：意外断线或设备热插拔后自动等待回归并无感恢复连接（保留历史日志）。
- 连接后可切换 `DTR` / `RTS` 输出，每 250 ms 轮询 `CTS / DSR / RI / CD` 状态。

### 终端视图、分帧、高亮与帧检查器
- 支持 **文本（UTF-8 / GBK·GB18030）**、**HEX**、**HEX+ASCII 双栏对照**、**DEC** 四种视图，时间戳开关、自动滚动、冻结显示快照与 `Ctrl+F` 实时过滤。
- 支持三种接收分帧模式在线切换：**空闲超时合包（0–5000 ms）**、**按换行符 `\n` 分帧**、**原始直出**。
- 支持 **终端关键字/正则高亮规则**（内置 `ERROR/WARN/OK` 配色，支持自定义 5 色规则与持久化）。
- 点击任意数据帧，可在右侧「帧字节检查器」实时查看多进制、UTF-8/GBK、`XOR-8 / SUM-8 / LRC / CRC-8 / CRC-16(MODBUS & CCITT) / CRC-32` 校验及首字节 LE/BE 数值解码。
- 支持内存日志复制/多格式导出（`.txt` / `.bin`）以及绕过内存上限的后台 RX `.bin` 持续写盘抓包。

### 发送器、校验封装、波形与自动化
- 支持 UTF-8 / HEX / DEC 发送、10 种校验算法（含 LE/BE）、可选 **帧头/帧尾 HEX 封装**、**文本转义（`\r \n \t \0 \\ \xHH`）**、实时帧长预览与 `↑ / ↓` 发送历史翻阅。
- 支持分组树形「指令库」、8 个快捷槽位（`Ctrl+1..8` 载入、`Ctrl+Shift+1..8` 直发）、载入文本文件及 4096 B 分块流式发送任意文件。
- **实时波形示波器（`Alt+6`）**：原生 HiDPI Canvas，支持 CSV、键值对及 VOFA+ `FireWater` / `JustFloat`，支持缩放、暂停、通道显隐、悬停游标与 CSV 导出。
- **自动应答引擎（`Alt+7`）**：按文本 / HEX / 正则匹配 RX 后延时回复，带防回环节流与命中计数。
- **指令序列 / 产测流（`Alt+8`）**：多步编排、期望应答与超时 Pass/Fail 判定、有限或无限循环老化测试。

## 快捷键

| 快捷键 | 功能 |
| :--- | :--- |
| `F5` | 连接 / 断开当前标签页串口 |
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

全部用户配置统一存放在 `%APPDATA%\SerialIDEA\`（兼容自动回退读取旧版 `%APPDATA%\ComTester\`）：
- `settings.ini`：串口偏好、收发配置、分帧与封装选项、8 快捷槽位
- `commands.json`：分组指令库
- `highlights.json`：终端关键字/正则高亮规则
- `autoreply.json`：自动应答规则
- `sequences.json`：指令序列 / 产测流
- `layout.json`：工作区面板宽/高/展开态及主窗口尺寸位置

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

## 文档与路线图

- 原生版架构与验证：[docs/RUNE_MIGRATION.md](docs/RUNE_MIGRATION.md)
- 架构设计：[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)
- 演进清单：[TODO.md](TODO.md)
- 变更日志：[CHANGELOG.md](CHANGELOG.md)

## 许可证

本项目采用 **[MIT + No Capture License (MITNC-1.1)](LICENSE)**（`SPDX-License-Identifier: LicenseRef-MITNC-1.1`），详见根目录 [LICENSE](LICENSE)。
