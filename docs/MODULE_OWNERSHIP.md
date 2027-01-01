# 原生版模块分工与接口

代码合并后以模块边界为准。临时工作树按下表分工，开发和验证都在自己的分支提交，集成者在 `feat/rune-ui` 审阅后按依赖顺序合入。所有提交使用仓库根目录 `AGENTS.md` 的中文格式。

| 责任范围 | 文件或目录 | 交付检查 |
| --- | --- | --- |
| 旧版差异审计 | `docs/FEATURE_MATRIX.md` | 每项能力指向旧版来源、原生实现及验收证据 |
| 串口与会话 | `serialidea-core/src/{session,link}.rs`、`serialidea-ui/panels/ports.rs` | 拔插、取消重连、并发释放、端口控制 |
| 模拟端口 | `serialidea-core/src/simulator.rs`、模拟夹具 | 与硬件共用读写路径，独立虚拟总线 |
| 工作台与设计 | `serialidea-ui/{workbench,components,theme}` | 标签、分栏、焦点、键盘与不同缩放比例 |
| 终端 | `serialidea-ui/terminal` | 行缓存、选择、跟随、过滤、冻结、长帧 |
| 发送与文件 | `serialidea-ui/{composer,panels/files.rs}`、`serialidea-app/src/files.rs` | 预览与实发一致、会话归属、导出字节 |
| 示波器 | `serialidea-ui/plotter`、`serialidea-core/src/plotter.rs` | 通道、解析、游标与导出 |
| 规则与自动化 | 两个 `library.rs`、核心 `automation.rs`、`rx_stream.rs` | 校验、规则变更、跨包、取消与运行结果 |
| 集成 | `serialidea-app/src/{main,driver,events}.rs`、`workbench/model.rs`、`settings.rs` | 旧配置、消息队列、应用生命周期与窗口 |
| 验收 | `tests/`、`scripts/*-rune.ps1` | 交互、截图、压力、资源、发布验证 |

## 协作边界

- 视图通过 `Action` 请求外部效果。串口操作由 `SessionManager` 处理。UI 不直接打开设备或轮询文件系统。
- 标签排序可以改变数组索引。异步操作使用稳定的会话 ID 和连接代次，返回时检查归属。数据清空和波形清空各有独立的代次。
- 共享模型对外导出 `Tab`、`Trace`、`FileTask`。涉及动作枚举、初始化或回调的变更在合入前核对消费者。单次变更同时提供相应的回归用例。
- 同一界面的工具条与内容区要保持按键标识稳定。修改可见文案、交互或标识后同步更新语义断言，并检查实际 PNG。
- 分支测试可以只覆盖该模块。发布前在合并后的同一工作树上重跑完整套件，记录二进制校验值、运行时间和未覆盖场景。
