# SerialIDEA 协作约定

## 工作范围

- `main` 默认开发和发布 Rust + Rune 原生工作台。新任务从当前主线建立短期分支，按模块开发和验证。旧版对照基线为 `V0.0.4`（`2a150f7b45f8d06c2350e344195280e2a07dba64`），保留 `src/`、`src-tauri/` 供回归对照。
- `serialidea-core` 负责串口和协议业务，`serialidea-ui` 负责 Rune 组件和视图状态，`serialidea-app` 负责生命周期、调度、持久化与平台集成。复用现有核心和历史配置格式。
- 多代理协作时各自使用独立 worktree 与短期分支。仅修改分配的模块。共享接口有变化时先协调，交付时列出提交、文件、实测结果和剩余风险。由集成者统一合入、构建和验收。
- 不在测试中连接用户的真实端口或覆盖用户的配置。优先使用 `--simulate`、独立的临时目录和确定性夹具。关闭测试自己创建的进程，避免影响用户实例。
- 参考 `docs/ACCEPTANCE_CHECKLIST.md` 核对原有功能，补充对应回归用例。明确区分模拟测试、实际窗口验证和真实硬件验证。截图与运行记录写入 `target/rune-qa/`，不将构建产物、个人路径或通信数据提交到仓库。

## Git 提交格式

以 `6e34ce7cf271097776beed4952a4ae635f22edac` 为准。每次提交都使用中文，标题采用 `type(scope): 中文动宾式摘要`，冒号和紧随的空格使用半角。标题与正文之间空一行。正文按下列五个字段连续书写，使用全角冒号，变更逐条以 `- ` 开头。

```text
type(scope): 中文动宾式摘要

背景：说明问题、触发条件或需求。
变更：
- 说明具体改动及影响范围
- 说明对应的验证或兼容性处理
规格：关联的规格或需求文档，无则填无
测试：本次实际执行的命令、结果与跳过项
风险：限制、未覆盖场景或回退注意事项
```

- 选择与改动匹配的类型和模块，例如 `fix(reliability)`、`feat(terminal)`、`test(simulator)` 或 `docs(workflow)`。一个提交处理一件完整的事。
- 禁止复制其他提交的测试成绩。未运行时写明原因，风险确实为空时可填“无”。提交前检查暂存范围和空白错误，提交后用 `git log -1 --format=%B` 确认中文、空行和字段顺序。
- 使用 UTF-8 无 BOM 保存提交消息。PowerShell 可用 `[IO.File]::WriteAllText` 和 `[Text.UTF8Encoding]::new($false)` 写入临时文件，再用 `git commit -F` 读取。
- 在仓库根目录运行 `./scripts/check-commits.ps1` 可只读检查本轮提交。默认范围为 `ec360f9..HEAD`，覆盖约定生效后的提交。检查单条可传 `-Since HEAD~1 -Until HEAD`。脚本核对结构和编码，提交者仍需核实正文内容与本次实际验证相符。不要为套用新约定改写旧历史。

## 校验

按改动范围运行格式检查、受影响的 Rust 测试和严格 Clippy。原生全量检查使用 `scripts/check-rune.ps1`，便携构建使用 `scripts/build-rune.ps1`。会影响旧版共享核心的修改还应验证旧版构建与测试。对串口吞吐分别报告核心丢失、界面队列丢弃和有界历史淘汰。

## 版本与发布

原生应用、界面诊断和 Windows 版本资源使用根 `Cargo.toml` 的 `workspace.package.version`，更新时同步 `Cargo.lock`、README 与变更日志。旧版 Tauri 和共享核心独立编号。按 [发布核对表](docs/RELEASE_CHECKLIST.md) 从干净的主线提交构建。发布标签使用大写 `V` 前缀，附件沿用 `SerialIDEA-V<版本>-win-x64.exe` 和 `SHA256SUMS.txt`。
