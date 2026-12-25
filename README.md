# ComTester

一个 Windows 优先、轻量级的现代串口调试 IDE，采用 **Tauri 2 + Rust + React / TypeScript / Tailwind CSS v4 + Zustand** 构建，工作台风格参考 OpenIDEA（JetBrains New UI / Islands）。

## 特性亮点

- **极简体积**：复用 Windows 系统原生 WebView2，开启 `LTO + opt-level="s" + strip`，Release 单文件 `comtester.exe` 约 **3.4 MB**。
- **OpenIDEA 风格工作台**：无边框自定义标题栏、左右极窄工具条、可折叠/拖拽 Islands 面板、`Ctrl+K` 随处搜索命令面板与极简状态栏。
- **多标签串口会话**：支持同时开启多个硬件串口会话标签页（`Ctrl+T`），各自独立维护串口线程、配置、日志、统计与发送器。
- **高吞吐低卡顿**：串口 I/O 运行在 Rust 独立线程，数据在后端按 20 ms 批量合并后通过 `tauri::ipc::Channel` 推送至前端虚拟滚动终端。

## 环境与运行

前置条件：Rust stable（MSVC）、Node.js 20+、Windows 10/11（内置 WebView2 Runtime）。

```powershell
npm install
npm run tauri dev
```

构建轻量 Release 可执行文件或 NSIS 安装包：

```powershell
# 仅构建 Release 单文件（输出至 src-tauri/target/release/comtester.exe）
npx tauri build --no-bundle

# 构建完整安装包（NSIS）
npm run tauri build
```

## 核心功能

### 串口连接与线路控制
- 自动枚举系统真实硬件串口（每 2 秒刷新），展示端口名及 USB/硬件描述；连接期间锁定设备与通信参数，防止误改。
- 波特率支持任意正整数输入及常用档位快捷选择；数据位 `5 / 6 / 7 / 8`、停止位 `1 / 2`、校验 `None / Odd / Even`、流控 `无 / RTS-CTS / XON-XOFF`。
- 连接后可切换 `DTR` / `RTS` 输出，每 250 ms 轮询 `CTS / DSR / RI / CD` 状态。

### 发送器与指令库
- 支持 **UTF-8 文本**、**HEX**、**DEC** 三种发送编码，输入时实时预览最终帧长与尾部字节。
- 支持行结束符（无 / `CRLF` / `LF` / `CR`）与自动校验（无 / `XOR-8` / `SUM-8` / `CRC-16/MODBUS`，低字节在前，位于负载和结束符之间）。
- 支持 `Enter` 发送、`Shift+Enter` 换行、`1–3600000 ms` 自定义周期定时发送。
- 左侧「指令库与预设」支持按分组树形管理命名指令（记住各自编码/校验/结束符，悬停一键发送），同时保留 8 个快捷槽位（左键载入、右键保存）。
- 支持载入 UTF-8 文本文件到发送框，以及任意大小文件的 `4096 B` 分块流式发送（带进度条与随时取消）。

### 终端视图、帧检查器与数据记录
- 虚拟滚动终端支持 `UTF-8 / HEX / DEC` 即时切换、时间戳开关、自动滚动、冻结显示快照（后台持续接收计数）、`Ctrl+F` 实时过滤，以及可实时调节的 **接收空闲超时合包**（默认 `20 ms`，支持 `0 / 10 / 20 / 50 / 100 / 200 / 500 ms`）。
- 点击任意数据帧，可在右侧「帧字节检查器」实时查看多进制表示、`XOR-8 / SUM-8 / CRC-16` 校验及首字节 LE/BE 数值解码（`u16 / i16 / u32 / f32`）。
- 单会话内存日志上限 4096 帧并统计丢弃/截断；支持复制到剪贴板，以及导出完整 TX/RX（`.txt`）、仅 RX 文本（`.txt`）、仅 RX 原始字节（`.bin`）。
- 支持「RX 持续写盘抓包」：后台串口线程直接落盘至 `.bin`，不受内存 4096 帧上限限制。

## 快捷键

| 快捷键 | 功能 |
| :--- | :--- |
| `F5` | 连接 / 断开当前标签页串口 |
| `Ctrl+K` | 打开随处搜索命令与指令面板 |
| `Ctrl+T` | 新建串口会话标签页 |
| `Ctrl+F` | 终端内日志过滤 |
| `Enter` / `Shift+Enter` | 发送框发送 / 换行 |
| `Alt+1` / `Alt+2` / `Alt+3` | 切换左侧「串口与参数 / 指令库 / 文件与抓包」面板 |
| `Alt+4` | 折叠 / 展开底部发送面板 |
| `Alt+5` | 折叠 / 展开右侧「帧字节检查器」 |

## 配置持久化

- `%APPDATA%\ComTester\settings.ini`：保存上次串口、通信参数、收发偏好、定时周期与 8 个快捷槽位（兼容旧版配置，启动时始终以未连接状态打开）。
- `%APPDATA%\ComTester\commands.json`：保存左侧分组指令库。

## 验证与测试

```powershell
# 前端类型检查与生产打包
npm run build

# Rust 格式检查与单元测试
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo test --manifest-path src-tauri/Cargo.toml

# 可选：连接 TX/RX 短接的真实硬件串口执行回环测试
$env:COMTESTER_HW_PORT="COM10"
cargo test --manifest-path src-tauri/Cargo.toml hardware_loopback_round_trip -- --ignored --nocapture
```

## 文档索引与演进边界

- 架构设计与扩展说明见 [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)
- 版本变更记录见 [CHANGELOG.md](CHANGELOG.md)
- 当前尚未包含的能力（留待后续按需演进）：1.5 停止位（受 `serialport` 抽象限制）、TCP/UDP 网络会话、实时波形/示波器绘图、自定义帧头帧尾/转义输入与 X/Y/ZMODEM 协议。
