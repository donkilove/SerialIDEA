# SerialIDEA 架构设计

本文档描述 SerialIDEA（串口IDEA）自 `V0.0.5` 起采用的 **纯 Rust + Rune + rune-kit 原生桌面工作台** 模块分层、线程与事件流，以及后续扩展位。旧版 Tauri + React 架构归档于标签 [`V0.0.4`](https://github.com/donkilove/SerialIDEA/releases/tag/V0.0.4)。

## 1. 目录结构

```text
SerialIDEA/
├── Cargo.toml / Cargo.lock / rust-toolchain.toml
├── AGENTS.md / README.md / CHANGELOG.md / TODO.md / LICENSE
├── docs/
│   ├── ARCHITECTURE.md          # 本架构说明
│   ├── RUNE_MIGRATION.md        # 原生工作台与模拟串口说明
│   ├── FEATURE_MATRIX.md        # 功能对照矩阵（相对 V0.0.4 基线）
│   ├── TESTING.md               # 无硬件验证与调试指南
│   ├── PERFORMANCE.md           # 实测记录
│   └── RELEASE_CHECKLIST.md     # 便携版发布核对表
├── crates/
│   ├── serialidea-core/         # 零 UI 框架依赖的无头串口核心 crate
│   │   └── src/
│   │       ├── lib.rs           # 导出核心模块
│   │       ├── automation.rs    # 自动应答调度器与指令序列产测执行器
│   │       ├── codec.rs         # UTF-8/HEX/DEC 编解码、校验族、4096 帧日志缓冲
│   │       ├── highlight.rs     # 终端高亮分段、多编码格式化与帧字节检查器
│   │       ├── link.rs          # 独立串口 I/O 线程、有界队列、非阻塞文件发送与写盘抓包
│   │       ├── plotter.rs       # 文本遥测 / 多通道 JustFloat 流式波形解码、采样缓冲与 CSV 导出
│   │       ├── rx_stream.rs     # UTF-8/GB18030 流式解码与跨包文本/HEX/正则匹配
│   │       ├── session.rs       # 多会话 SessionManager、BatchSink/PortSink、定时发送、速率统计与掉线自动重连
│   │       ├── settings.rs      # 配置运行时校验、备份恢复与原子持久化
│   │       └── simulator.rs     # 12 种内存模拟串口与原始抓包回放
│   ├── serialidea-ui/           # Rune + rune-kit 纯 Rust 原生工作台组件与视图状态
│   │   ├── workbench/           # 标题栏、标签页拖拽排序、分栏布局、命令面板、快捷键与异常恢复页
│   │   ├── terminal/            # 虚拟滚动终端、三段式方向筛选、书签、长帧阅读器、跨包中文与高亮
│   │   ├── composer/            # 发送器、下拉选框、封装转义、帧长预览与定时发送
│   │   ├── plotter/             # 实时示波器、A/B 双游标、手动量程与 PNG 导出
│   │   ├── panels/              # 串口与参数、指令库、文件抓包、高亮/自动应答/指令序列、帧检查器
│   │   ├── components/          # 公共基础控件与矢量图标
│   │   └── theme/               # 深色 / 浅色双主题语义色板
│   └── serialidea-app/          # 桌面应用宿主、生命周期、后台文件任务与 Windows 资源集成
│       ├── build.rs             # 嵌入图标、版本与许可证资源
│       └── src/
│           ├── main.rs          # 命令行隔离（--simulate / --replay）、窗口启动与主题初始化
│           ├── driver.rs        # SessionManager 驱动、会话标签调度与动作分发
│           ├── events.rs        # 跨线程有界事件队列（256 批）与 UI 唤醒合并
│           ├── files.rs         # 后台文件载入、日志导出与原子落盘
│           ├── image_export.rs  # 波形 PNG 后台导出
│           ├── library.rs       # 指令库、规则与序列的编辑校验与持久化
│           ├── preferences.rs   # 原生偏好（rune.json）持久化
│           └── replay.rs        # 原始抓包回放读取
├── scripts/                     # check-rune.ps1 / build-rune.ps1 / release-rune.ps1 / smoke-rune.ps1 / stress-rune.ps1
└── tests/                       # 93 个 Rune 交互场景、控件树几何检查、实窗回归与长稳压测
```

## 2. 线程模型与高吞吐背压

为避免高频串口流量拖慢界面渲染或造成内存膨胀，数据通路按三层解耦：

```mermaid
flowchart LR
    HW["硬件串口 / 模拟总线<br/>(serialport / simulator.rs)"] <--> IO["serial-io 独立线程<br/>(link.rs)"]
    IO -->|"有界 sync_channel(512)<br/>溢出统计 Lost"| PUMP["serial-pump 线程<br/>(session.rs, 20 ms 批聚合)"]
    PUMP -->|"写入规范日志 (4096 帧)"| LOG["Mutex&lt;Log&gt;"]
    PUMP -->|"BatchSink → 有界 256 批队列"| APP["serialidea-app 驱动<br/>(events.rs / driver.rs)"]
    APP -->|"仅排版可视视口行"| UI["Rune CPU 原生工作台<br/>(serialidea-ui)"]
    IO -->|"直写 .bin (绕过内存上限)"| DISK["RX 抓包文件"]
```

关键不变式：
1. **单会话隔离**：每个会话拥有独立的 `LinkHandle`、`serial-io` 线程、`serial-pump` 线程与 `Log` 环形缓冲，关闭标签页时通过 `AtomicBool` 与 `Drop` 干净释放端口句柄。
2. **三项吞吐指标分离**：核心事件队列丢失字节（`lost`）、界面有界队列跳过显示批次（`ui_skipped`）与 4,096 帧有界历史正常淘汰（`expired`）分别独立统计，过载时优先保留连接状态与自动化事件。
3. **重 IO 留在后台线程**：分块文件发送、长时间 `.bin` 抓包写盘、大日志导出与 PNG 渲染均在后台线程完成，不阻塞 UI 线程。
4. **连接代际与清理屏障**：每次连接携带唯一 `generation`，日志与波形各自维护清空版本号，杜绝旧连接事件串流与清空后旧帧回流。
5. **跨包分析与波形流解析**：`RxAnalysisStream` 与 `PlotStreamDecoder` 在核心层有界处理跨 `Packet` 边界的 UTF-8/GB18030 多字节字符、HEX/正则匹配以及文本遥测 / VOFA+ `JustFloat` 波形帧。
6. **配置校验与原子持久化**：所有配置文件统一通过 `settings.rs` 校验，先写临时文件并 `flush` + `sync_all`，再在 Windows 上通过 `MoveFileExW` 原子替换并维护 `.bak` 回退备份。

## 3. 构建与分发策略

- **零外部运行时依赖**：Windows x64 便携构建（`scripts/build-rune.ps1`）使用 `[profile.rune-portable]`（`opt-level = "z"`、`lto = true`、`codegen-units = 1`、`strip = true`、`panic = "unwind"` 供窗口恢复钩子使用，软件光栅化 `rune-cpu-boot` 单独 `opt-level = 3`）并静态链接 MSVC CRT（`+crt-static`）。
- **单文件便携交付**：无需安装 WebView2 Runtime 或 Node.js，离线产线机复制单个 `SerialIDEA-V<版本>-win-x64.exe` 即可运行。

## 4. 后续扩展预留位

- **多协议会话（TCP / UDP）**：可将 `SessionManager` 内的 `link::open` 抽象为 `Transport` trait，复用现有标签页、终端、指令库、示波器与帧检查器。
- **XMODEM / YMODEM 协议传输**：在 `serialidea-core` 传输层扩展分包校验协议，复用后台文件任务队列。
- **自定义协议字段解码器**：在 `serialidea-core::codec` / `highlight` 扩展插件化帧解析，直接在右侧 `Inspector` 面板呈现结构化字段。
