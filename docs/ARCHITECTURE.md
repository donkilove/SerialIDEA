# SerialIDEA 架构设计

`feat/rune-ui` 分支的默认入口为 `crates/serialidea-app`。原生界面、模拟总线和无硬件回归测试见 [Rune 迁移说明](RUNE_MIGRATION.md)。本文以下部分保留 Tauri 对照版的模块分层、线程与 IPC 数据流。

## 1. 目录结构

```text
SerialIDEA/
├── index.html
├── package.json / vite.config.ts / tsconfig.json
├── docs/
│   └── ARCHITECTURE.md          # 本架构说明
├── src/                         # 前端（React 19 + TS + Tailwind v4 + Zustand）
│   ├── main.tsx / App.tsx / index.css
│   ├── types/serial.ts          # 与 Rust 后端一一对应的 IPC/会话类型
│   ├── lib/
│   │   ├── ipc.ts               # Tauri invoke / Channel / Dialog 薄封装
│   │   └── format.ts            # 多进制视图格式化、速率/字节格式化与增量筛选缓存
│   ├── store/
│   │   └── useWorkbenchStore.ts # 多标签会话与工作台布局单一状态源
│   ├── layout/                  # OpenIDEA Islands 工作台外壳
│   │   ├── TitleBar.tsx         # 无边框一体化标题栏与窗口控制
│   │   ├── ToolStripes.tsx      # 左右 40px 极窄工具条
│   │   └── StatusBar.tsx        # 底部 24px 状态栏
│   └── features/                # 各功能面板
│       ├── SessionTabs.tsx      # 多会话标签栏
│       ├── TerminalView.tsx     # 虚拟滚动终端 + 行内过滤
│       ├── ComposerPanel.tsx    # 发送器 + 定时发送 + 帧长预览
│       ├── PortsPanel.tsx       # 硬件串口发现 + 通信参数 + Modem 线路
│       ├── CommandsPanel.tsx    # 分组指令树 + 8 快捷槽位
│       ├── TransferPanel.tsx    # 流式文件发送 + RX 写盘抓包 + 日志导出
│       └── InspectorPanel.tsx   # 右侧帧字节检查器
├── crates/
│   └── serialidea-core/         # 零 UI 框架依赖的无头串口核心 crate
│       └── src/
│           ├── lib.rs           # 导出核心模块
│           ├── automation.rs    # 自动应答调度器与指令序列产测执行器
│           ├── codec.rs         # UTF-8/HEX/DEC 编解码、校验族、4096 帧日志缓冲
│           ├── highlight.rs     # 终端高亮分段、多编码格式化与帧字节检查器
│           ├── link.rs          # 独立串口 I/O 线程、有界队列、非阻塞文件发送与写盘抓包
│           ├── plotter.rs       # 文本遥测 / 多通道 JustFloat 流式波形解码、采样缓冲与 CSV 导出
│           ├── rx_stream.rs     # UTF-8/GB18030 流式解码与跨包文本/HEX/正则匹配
│           ├── session.rs       # 多会话 SessionManager、BatchSink/PortSink、定时发送、速率统计与掉线自动重连
│           └── settings.rs      # 配置运行时校验、备份恢复与原子持久化
└── src-tauri/                   # 极薄 Tauri 2 桌面宿主壳
    ├── Cargo.toml               # 仅依赖 serialidea-core + tauri
    ├── tauri.conf.json          # 无边框窗口与 NSIS 打包配置
    ├── capabilities/default.json
    └── src/
        ├── main.rs / lib.rs     # Tauri 启动与命令注册
        └── commands.rs          # Tauri Channel -> BatchSink 适配与 IPC 转发
```

## 2. 线程模型与高吞吐背压

为避免高频串口流量拖慢 WebView 渲染或造成内存膨胀，数据通路按三层解耦：

```mermaid
flowchart LR
    HW["真实串口设备<br/>(serialport)"] <--> IO["serial-io 独立线程<br/>(link.rs)"]
    IO -->|"有界 sync_channel(512)<br/>溢出统计 Lost"| PUMP["serial-pump 线程<br/>(session.rs, 20 ms 批聚合)"]
    PUMP -->|"写入规范日志 (4096 帧)"| LOG["Mutex&lt;Log&gt;"]
    PUMP -->|"tauri::ipc::Channel&lt;SessionBatch&gt;"| STORE["Zustand Store<br/>(useWorkbenchStore.ts)"]
    STORE -->|"仅渲染可视行"| VIRT["虚拟滚动终端<br/>(@tanstack/react-virtual)"]
    IO -->|"直写 .bin (绕过内存上限)"| DISK["RX 抓包文件"]
```

关键不变式：
1. **单会话隔离**：每个会话拥有独立的 `LinkHandle`、`serial-io` 线程、`serial-pump` 线程与 `Log` 环形缓冲，关闭标签页时通过 `AtomicBool` 与 `Drop` 干净释放端口句柄。
2. **有界通道 + 20 ms 合并**：`serial-io` 向 `serial-pump` 写事件采用非阻塞 `try_send`，满队时准确累计丢失字节；`serial-pump` 每 20 ms（或累计 128 帧 / 状态切换事件）向前端发一次 `SessionBatch`，将高频刷屏压到最多 ~50 次 IPC/秒。
3. **重 IO 留在 Rust**：4096 B 分块文件发送、长时间 `.bin` 抓包写盘与大日志导出全部在 Rust 侧完成，不经过 JS 字符串拼接或堆内存。
4. **连接代际隔离**：每次连接携带唯一 generation，`SessionBatch` 原样返回该值。前端忽略旧 generation 的事件，Rust 日志也拒绝已失效的事件泵继续写入。
5. **日志清理屏障**：`Log::clear` 会推进 clear epoch；`SessionBatch` 携带当前 epoch，`Packets` 同时给出终端显示帧与不受清空影响的 RX 分析帧。前端按 epoch 丢弃旧显示批次；同一会话的并发清空操作串行执行，并以计数屏障阻止批次队列提前释放。
6. **跨包分析流**：自动应答与序列通过每会话 `RxAnalysisStream` 共享有界原始字节和流式文本缓冲，每条规则持有独立游标，可在 UTF-8/GB18030 多字节字符和 HEX/正则模式跨 `Packet` 边界时保持匹配状态。
7. **波形流解析**：`PlotStreamDecoder` 为文本遥测保留未完成行，为 VOFA+ JustFloat 保留未完成二进制帧；自动模式锁定协议后按原始包段时间分别解析，避免补全旧半帧时把同包新帧记为旧时间。
8. **配置加载与恢复**：`settings.rs` 对 INI、指令、高亮、自动应答、序列和窗口布局执行统一的运行时校验，包括数量、长度、枚举、ID 唯一性、HEX、线格式可编码性与正则合法性。读取顺序为新版主文件、新版备份、旧版主文件、旧版备份；结构损坏时回退，可安全迁移的规则接受禁用式迁移，备份晋升复用可加载性、大小和语义校验。
9. **原子持久化**：所有配置文件先写入同目录临时文件并执行 `flush` + `sync_all`，Windows 使用带 `REPLACE_EXISTING | WRITE_THROUGH` 的 `MoveFileExW` 替换主文件；覆盖前只保留通过加载边界校验的上一份 `.bak`，超过 4 MiB 的主文件不会被晋升为备份，主文件已删除时同步清理陈旧备份。

## 3. 体积控制策略

- **Rust 端**：`[profile.release]` 启用 `opt-level = "s"`、`lto = true`、`codegen-units = 1`、`strip = true`、`panic = "abort"`；引入受限大小/DFA 上限的 `regex` 校验配置规则。
- **前端端**：使用 Vite + React 19 + Tailwind CSS v4 按需编译，图标用 Tree-shake 友好的 `lucide-react`，系统字体栈优先；终端高亮、规则校验与字节检查全部由 Rust `serialidea-core` 单引擎执行，前端已彻底移除 `re2js` 正则库，只对当前可视视口行按需批处理并做 LRU 缓存。
- **运行时**：Windows 10/11 直接使用系统自带 Evergreen WebView2 Runtime。

## 4. 后续扩展预留位

- **多协议会话（TCP / UDP）**：可将 `SessionManager` 内的 `link::open` 抽象为 `Transport` trait，前端 `SessionTabs` 与 `TerminalView` 无需大改即可共用。
- **实时波形 / 示波器**：可在左侧工具条新增 `plotter` 面板或中央分屏视图，复用 `SessionBatch` 的原始字节流接入 Canvas / uPlot 绘图。
- **自定义协议解析与分包**：可在 `core/codec.rs` 扩展帧定界（帧头/帧尾/空闲超时）与插件化字段解码器，并直接在右侧 `InspectorPanel` 呈现结构化字段树。
