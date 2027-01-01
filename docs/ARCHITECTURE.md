# SerialIDEA 架构设计

## 原生工作台（主线）

默认工作区成员是 `serialidea-app`、`serialidea-ui` 和 `serialidea-core`。使用 `cargo run --locked -p serialidea-app -- --simulate=all` 即可独立启动五口演示。应用与串口核心在同一进程，控件直接读取 Rust 状态。Windows 便携版采用 Rune CPU 渲染和原生系统文件框。依赖树、PE 导入和运行模块分别由[发布流程](RELEASE_CHECKLIST.md)检查。

```text
SerialIDEA/
├── Cargo.toml
├── crates/
│   ├── serialidea-core/src/   串口驱动、模拟总线、会话、分帧、规则、波形、配置
│   ├── serialidea-ui/
│   │   ├── workbench/         窗口、标签、分栏、命令与键盘路由
│   │   ├── terminal/          虚拟行、冻结、筛选、选区、书签和高亮
│   │   ├── composer/          编辑、编码预览、历史和发送操作
│   │   ├── plotter/           视窗、量程、通道、游标和图像
│   │   ├── panels/            设备、文件、规则、指令、序列和检查器
│   │   ├── components/        公共控件与图标
│   │   └── theme/             字体与深浅色语义
│   └── serialidea-app/src/    入口、动作分发、后台任务、配置保存与事件合并
├── tests/
│   ├── scenes/                初始状态与场景断言
│   ├── scripts/               输入回放与 Rust 交互测试
│   ├── fixtures/              合成数据和协议向量
│   ├── regression/            Windows 实窗和便携文件验证
│   └── stress/                长时间运行、采样与结果判定
└── scripts/                   构建、检查、启动演示与压力测试
```

### 一次收发经过哪些模块

1. 工作台的 `Workbench` 保存界面模型。按钮、菜单、快捷键通过 `Action` 调用应用层 `Driver`。保存的设置、发送草稿和正在运行的任务各有独立的生命周期。
2. `SessionManager` 在核心中管理设备。物理口与[模拟器](../crates/serialidea-core/src/simulator.rs)都实现串口读写接口。接收路径在分帧前记录原始抓包字节，分帧后更新日志、应答、序列和波形。自动回复和定时发送在核心运行，窗口最小化时仍可继续。
3. [事件队列](../crates/serialidea-app/src/events.rs)按批次接收会话更新。队列从空转为非空时唤醒 Rune。每轮取走当前队列后释放锁，再更新界面。待处理会话批次上限为 256。过载时按连接、控制、进度、显示的优先顺序保留消息，并累计跳批数。
4. 标签索引可以因排序或关页改变。更新按稳定 ID 和连接代次路由。终端清空、清图分别使用版本号，异步操作还检查设备变化、重连次数或编辑请求。自动重连保留旧日志，清掉残缺的协议片段。手动换口在打开成功后才丢弃旧日志。
5. 终端保留最近 4,096 帧，虚拟列表仅挂载视口附近的行。冻结、筛选和拖选使用可见记录。完整日志导出取确认时的核心历史。当前视图导出取界面快照。需要长期留存的 RX 数据应在接收前开启持续抓包。

### 启动、保存和退出

普通模式读取 SerialIDEA 配置，兼容旧 ComTester 目录和备份。端口发现只向未选择的空闲页推荐设备。连接由用户触发。`--simulate`、`--replay` 及自动化场景使用独立配置和内存设备。由用户指定的抓包、导出和回放文件仍会读写磁盘。

[配置后台任务](../crates/serialidea-app/src/preferences.rs)在连续修改停止 350 ms 后合并写入，显式保存及正常退出会刷新待写内容。导出到临时文件成功后再替换目标，退出时等待已确认的后台作业。启用异常恢复的便携程序在 Rune 捕获窗口异常时先停止会话、禁用自动动作，再显示诊断页面。详见[可靠性说明](RELIABILITY.md)。

[原生使用与迁移](RUNE_MIGRATION.md) · [模块分工](MODULE_OWNERSHIP.md) · [AI 调试与测试](TESTING.md)

---

## Tauri 对照版

以下各节保留旧版模块、线程和 IPC 数据流，便于核对相同输入在两套界面中的行为。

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
