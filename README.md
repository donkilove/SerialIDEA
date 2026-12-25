# ComTester

一个 Windows 优先的现代串口调试 IDE，采用 **Tauri 2 + Rust + React / TypeScript / Tailwind CSS + Zustand** 构建，工作台风格参考 OpenIDEA（JetBrains New UI / Islands）。

## 技术栈

- **桌面与核心后端（Rust + Tauri 2）**：复用系统原生 WebView2，轻量打包；串口 I/O 运行在独立线程，通过有界队列与 20 ms 批量 `tauri::ipc::Channel` 推送至界面。
- **前端界面（React 19 + TypeScript + Tailwind CSS v4 + Zustand）**：无边框自定义标题栏、左右极窄工具条、可折叠/拖拽分栏面板、`@tanstack/react-virtual` 虚拟滚动终端与帧字节检查器。

## 运行与构建

需要 Rust stable（MSVC）工具链与 Node.js（以及 Windows 10/11 自带的 WebView2 Runtime）：

```powershell
npm install
npm run tauri dev
```

构建轻量 Release 版本与安装包：

```powershell
npm run tauri build
```

## 当前功能

### 串口连接（多标签页会话）

- 支持同时创建多个串口会话标签页（`Ctrl+T`），各自独立管理端口、通信参数、日志与发送状态。
- 自动发现系统真实硬件串口（约每 2 秒刷新），展示端口名及 USB/设备描述；连接期间锁定端口、波特率、数据位、停止位、校验和流控配置。
- 波特率支持任意正整数输入及常用档位快捷选择；数据位 5/6/7/8、停止位 1/2、校验 None/Odd/Even、流控 无/RTS-CTS/XON-XOFF。
- 支持连接后切换 DTR、RTS 输出，并每 250 ms 轮询 CTS、DSR、RI、CD 线路状态。

### 发送与指令库

- 支持 **文本（UTF-8）**、**HEX**、**DEC** 三种编码，实时预览实际发送帧长与尾部字节。
- 行结束符支持 无 / CRLF / LF / CR；自动校验支持 无 / XOR-8 / SUM-8 / CRC-16/MODBUS（低字节在前，位于负载和行结束符之间）。
- 支持 `Enter` 发送、`Shift+Enter` 换行，以及 `1–3600000 ms` 自定义周期定时发送。
- 左侧「指令库与预设」支持按分组树形管理命名指令（记住各自编码/校验/结束符，悬停一键发送），同时保留 8 个快捷槽位（左键载入、右键保存）。
- 支持载入 UTF-8 文本文件到发送框，以及任意大小文件的 4096 字节分块流式发送（带进度条与随时取消）。

### 终端视图、帧检查器与记录

- 支持 UTF-8 / HEX / DEC 视图即时切换、时间戳开关、自动滚动、冻结显示快照（后台持续接收计数）与 `Ctrl+F` 终端内实时过滤。
- 点击任意数据帧，可在右侧「帧字节检查器」实时查看多进制表示、XOR-8 / SUM-8 / CRC-16/MODBUS 校验及 LE/BE 数值解包（`u16`/`i16`/`u32`/`f32`）。
- 内存日志单会话最多保留 4096 帧并统计丢弃/截断；支持复制到剪贴板，以及导出完整记录（`.txt`）、仅 RX 文本（`.txt`）、仅 RX 原始字节（`.bin`）。
- 支持「RX 持续写盘抓包」：后台串口线程直接将接收原始字节落盘到 `.bin` 文件，不受内存 4096 帧上限影响。

### 快捷键与设置记忆

- `F5`：连接 / 断开当前串口；`Ctrl+K`：随处搜索命令与指令；`Ctrl+T`：新建会话；`Ctrl+F`：日志过滤；`Alt+1/2/3/4/5`：切换串口/指令/传输/发送/检查器面板。
- 串口偏好与 8 槽位预设保存在 `%APPDATA%\ComTester\settings.ini`；分组指令库保存在 `%APPDATA%\ComTester\commands.json`。

## 验证

```powershell
npm run build
cargo test --manifest-path src-tauri/Cargo.toml
```
