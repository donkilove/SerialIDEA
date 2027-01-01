# Changelog

本项目遵循 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/) 风格记录主要变更。

## 未发布 · Rune 原生分支

- 新增可独立运行的 Windows 原生工作台，沿用串口核心与旧配置。提供深浅主题、多标签、终端、发送器、波形、规则和序列。
- 提供 12 种内存串口和抓包回放，支持一键启动五口演示。模拟模式与用户配置和系统设备隔离。
- 新增 Rune 场景、输入脚本、控件树、截图、长测和 Windows 实窗回归。便携构建附带源码版本、SHA-256 和验收记录。
- 旧 Tauri 应用仍可单独构建。详见[迁移说明](docs/RUNE_MIGRATION.md)。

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
