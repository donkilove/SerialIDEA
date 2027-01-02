# Changelog

本项目遵循 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/) 风格记录主要变更。

## [Unreleased]

### Added
- **连接中在线热切换波特率**：支持在串口已连接或等待重连状态下直接修改或下拉切换波特率（底层调用 `set_baud_rate` 热更新且自动同步重连配置与文件分块大小，不中断当前连接）。
- **指令库快捷键绑定与快捷槽位融合**：指令编辑表单新增 `快捷键（可选）` 下拉框，可将已创建指令直接绑定到 `#1`–`#8`（`Ctrl+1..8` 载入、`Ctrl+Shift+1..8` 按指令自身模式/校验/结束符直发）；快捷槽位新增右键双击清除绑定/草稿功能。

### Changed
- **统一工作区卡片圆角**：工作台 5 张主卡片（左侧面板、终端、示波器、发送器、帧检查器）统一采用 `8px` 圆角裁切，消除顶栏/底栏盖住父容器圆角的方角断层。
- **自动应答规则集与二级详情页**：将自动应答重设计为「一级规则集总览页 → 二级组内规则详情页 → 浮动下拉编辑表单」三层结构，常驻不可删除的 `默认规则集`；每个规则集支持独立整组开关（停用时完整记忆组内每条规则的单独勾选状态，重新开启即恢复）、组间/组内 6 点拖拽排序与直观的 `RX → TX` 紧凑规则卡片。
- **指令库与全局排序体验重构**：将“分组”统一为“指令集”并常驻不可删除的 `默认指令集`（默认全部收起、搜索时自动展开）；指令及规则/序列编辑表单统一改用浮动下拉菜单（指令集可输入下拉、数据类型与结束符等宽占满整行、校验与快捷键下拉，保存/取消紧贴表单下方）；全应用 6 处排序列表（指令集、指令、自动应答、高亮、序列、步骤）统一将 `↑ ↓` 升级为拖拽把手排序。
- **正式版默认隐藏模拟串口**：普通双击启动仅枚举真实硬件串口，不再混入 `SIM:*` 虚拟设备与“试用模拟口”入口；通过 `--simulate` / `--replay` 命令行显式启用模拟模式。
- **串口参数与示波器采样点数改用浮动下拉菜单**：串口设备、波特率、数据位、停止位、校验位、流控以及示波器采样点数（`50`–`2000 点`）统一升级为浮动 Popover 弹出层，不再撑开下方布局，并对齐波特率输入与下拉按钮宽度。
- **终端与工作台交互全面优化**：宽窗恢复三段式 `[全部 | RX | TX]` 方向筛选（窄窗自动折叠为轮换键）；统一 `ending`、`checksum`、`timeout-presets` 为左键弹出式主题菜单并修复波特率下拉切换；终端高亮升级为胶囊徽标与左侧色条，支持右键快捷开关本页高亮；优化标题栏连接/断开对比度、窄窗定时发送激活图标与检查器排版，并将终端工具栏抓包/导出按钮显示阈值由 `730` 下调至 `680`。
- **仓库收敛为纯 Rust 工作区**：退役并移除旧版 Tauri + React 前端（`src/`、`src-tauri/`、`package.json`、`vite.config.ts` 等），精简 `Cargo.lock` 并同步全部文档与验收清单；旧版基线永久归档于标签 [`V0.0.4`](https://github.com/donkilove/SerialIDEA/releases/tag/V0.0.4)。

## [V0.0.5](https://github.com/donkilove/SerialIDEA/releases/tag/V0.0.5) - 2027-01-01

### Windows 原生工作台

- 默认桌面端从 Tauri + React 切换到 Rust + Rune。Windows x64 用户下载单个 EXE 即可运行，无需 WebView2。旧前端保留用于对照。
- 支持深浅主题、多标签、虚拟滚动终端、发送器、字节检查器和实时波形。终端可直接开始或停止 RX 抓包，导出四种日志。窄窗口可用 `Alt+3`。
- 提供 12 种模拟串口及原始 RX 抓包回放。`--simulate=all` 同时打开五个模拟设备，可在没有硬件时验证高速刷屏、重连、波形和自动应答。
- 新增 Rune 交互脚本、控件树、截图和 Windows 窗口回归。原生界面诊断与 Windows 文件版本统一使用发布版本号。

### 升级与回退

新旧版共用 `%APPDATA%\SerialIDEA\`。升级前先关闭旧程序并备份该目录。模拟模式不写入这些配置。回退时可使用 [V0.0.4](https://github.com/donkilove/SerialIDEA/releases/tag/V0.0.4) 和对应的配置备份。

[使用说明](docs/RUNE_MIGRATION.md) · [功能对照](docs/FEATURE_MATRIX.md) · [完整改动](https://github.com/donkilove/SerialIDEA/compare/V0.0.4...V0.0.5)

---

以下历史条目沿用当时的内部包版本号。对外发布记录以 [GitHub Releases](https://github.com/donkilove/SerialIDEA/releases) 的标签为准。

## [0.2.0] - 2026-12-25

### Changed
- **项目正式定名为 SerialIDEA（串口IDEA）**（原名 ComTester），采用 **MITNC-1.1**（`LicenseRef-MITNC-1.1`）协议发布，配置目录升级至 `%APPDATA%\SerialIDEA` 并自动兼容读取旧目录。
- **桌面技术栈迁移**：从纯 Rust + GPUI 迁移至 **Tauri 2 + Rust + React 19 + TypeScript + Tailwind CSS v4 + Zustand**，Release 单文件体积优化至 ~3.5 MB。
- **界面重构为 OpenIDEA 风格串口 IDE**：引入无边框一体化标题栏、左右极窄工具条、可折叠/拖拽 Islands 面板、多标签页会话、虚拟滚动终端、`Ctrl+K` 随处搜索命令面板与极简底部状态栏。
- **Rust 后端升级为多会话架构**：重构为 `SessionManager` + 20 ms 批合并 `tauri::ipc::Channel` 事件推送。

### Added
- 分组树形「指令库与预设」（持久化至 `%APPDATA%\ComTester\commands.json`），支持记录各指令独立编码/校验/结束符与一键发送，同时保留 8 个快捷槽位。
- 右侧「帧字节检查器」：点击任意终端帧即可实时查看 UTF-8/HEX/DEC、XOR-8/SUM-8/CRC-16(MODBUS) 与 LE/BE 数值解码。
- 发送器实时帧长与尾部字节预览、终端 `Ctrl+F` 实时过滤、完整 IDE 快捷键体系。
- 项目架构文档 [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)。

### Removed
- 移除内置「模拟回环」虚拟端口，聚焦真实硬件串口调试。
- 清理旧 GPUI 根工程构建配置与残留编译目录。

## [0.1.0] - 初始基线

### Added
- 基于 Rust + GPUI 的单窗口串口调试工具原型，实现串口连接、流控与线路状态、UTF-8/HEX/DEC 收发、XOR/SUM/CRC-16 校验、定时发送、8 槽位预设、文件流式发送、RX 写盘记录与 INI 设置记忆。
