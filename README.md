# SerialIDEA（串口IDEA）

一个 Windows 优先、轻量级的现代串口调试 IDE，采用 **Tauri 2 + Rust + React / TypeScript / Tailwind CSS v4 + Zustand** 构建，工作台风格参考 OpenIDEA（JetBrains New UI / Islands）。

## 特性亮点

- **极简体积**：复用 Windows 系统原生 WebView2，开启 `LTO + opt-level="s" + strip`，集成全套串口 IDE 能力后 Release 单文件 `serialidea.exe` 约 **3.5 MB**。
- **OpenIDEA 风格工作台**：无边框自定义标题栏、左右极窄工具条、可折叠/拖拽 Islands 面板、`Ctrl+K` 随处搜索命令面板、高对比暗色主题与工作区/窗口布局持久化。
- **多标签串口会话**：支持同时开启多个硬件串口会话标签页（`Ctrl+T`），各自独立维护串口线程、配置、日志、热插拔自动重连与统计。
- **高吞吐低卡顿**：串口 I/O 运行在 Rust 独立线程，数据在后端按分帧模式组装并按 20 ms 批量合并通过 `tauri::ipc::Channel` 推送至前端虚拟滚动终端。

## 环境与运行

前置条件：Rust stable（MSVC）、Node.js 20+、Windows 10/11（内置 WebView2 Runtime）。

```powershell
npm install
npm run tauri dev
```

构建轻量 Release 可执行文件或 NSIS 安装包：

```powershell
# 仅构建 Release 单文件（输出至 src-tauri/target/release/serialidea.exe）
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
- 支持三种接收分帧模式在线切换：**空闲超时合包（10–500 ms）**、**按换行符 `\n` 分帧**、**原始直出**。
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
# 前端类型检查与生产打包
npm run build

# Rust 格式检查与单元测试
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo test --manifest-path src-tauri/Cargo.toml

# 可选：连接 TX/RX 短接的真实硬件串口执行 10 帧回环测试
$env:SERIALIDEA_HW_PORT="COM10"
$env:SERIALIDEA_HW_BAUD="9600"
cargo test --manifest-path src-tauri/Cargo.toml hardware_loopback_round_trip -- --ignored --nocapture
```

## 文档与路线图

- 架构设计：[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)
- 演进清单：[TODO.md](TODO.md)
- 变更日志：[CHANGELOG.md](CHANGELOG.md)

## 许可证

本项目采用 **[MIT + No Capture License (MITNC-1.1)](LICENSE)**（`SPDX-License-Identifier: LicenseRef-MITNC-1.1`），详见根目录 [LICENSE](LICENSE)。
