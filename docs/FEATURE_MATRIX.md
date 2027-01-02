# SerialIDEA Windows 原生迁移功能矩阵

原生版集成核对 · 2027-01-01 · [V0.0.4 验收清单](ACCEPTANCE_CHECKLIST.md) 第 0 节及全部 37 个编号

| 对照点 | 提交与范围 |
| --- | --- |
| 旧版 | `2a150f7b45f8d06c2350e344195280e2a07dba64`。以当时的 React、Tauri 命令和 Rust 核心行为为准 |
| 原生集成版 | `ce9e4038e282f8a87514cfba1cecc6ff6da49332`，Rune `a9c429f`。已合入主题、文件、自动化、终端、示波器和会话六项改动 |
| 补查 1 | `7212840bda1b2a26c2401155fbf180592657a2cc`。接入预设直发测试，新增等待中关闭重连的用例，更新启动配色与五口计时 |
| 补查 2 | `f1d8466b7659bc33667097425f5a35619da68762`。新增 15 个交互场景，见第 0 节 |
| 补查 3 | `b6b075ac319bc125951e7e7dc59e26601cfef47d`。异步发现后的选口、新建页和设备双击，见 1.4、2.1、2.2 |
| 集成复测 | `8a6c0ba`。在上述基础上补齐换口保留、逐页高亮、异常恢复、重连通知、检查器和筛选恢复，加入 Windows 实窗与配置重启检查 |
| 终端快捷操作 | `0bcfb31`。补齐终端工具栏抓包和导出菜单，见 6.3–6.4 |
| 交互打磨与筛选恢复 | `44b42f4`、`d6a6691`。恢复宽窗三段式 `[全部 \| RX \| TX]` 方向筛选、统一左键弹出菜单、补齐右键高亮快捷开关与紧凑导出阈值（`680`） |

旧版 `src/` 与 `src-tauri/` 已于 `93e0b23` 从 `main` 退役移除，历史源码与二进制归档于标签 `V0.0.4`。共享核心与原生工作台持续在 `main` 演进，下方分阶段记录用于对照追溯。

**已接** 表示已从界面或快捷键追到实现，**有差异** 表示行为、范围或入口有变化，**待实测** 表示仍需目标环境，**实窗通过** 仅适用于相应的 Windows 窗口操作。表中数字和字节是复测判据。每轮实际运行范围、环境及结果另见[测量记录](PERFORMANCE.md)。

## 集成结果与待验范围

| 类型 | 清单 | 当前状态及证据 |
| --- | --- | --- |
| 模拟验证 | 1.1、4.3、4.6、9.1、9.3 | 故障页停止会话，零命中一键恢复，无选择时检查可见末帧。重连有短时提示，改选设备后的日志保留至新连接成功，高亮按标签隔离 |
| 实窗验证 | 1.2、5.1、6.1–6.4、9.3 | Windows 私有桌面已验证最小尺寸、最小化定时收发与归零、切页、实际文件选择及取消、原始 RX 导出。文件取消重发与持续抓包另有模拟测试，见[实窗回归](WINDOWS_TESTS.md) |
| 配置和交付 | 10.1–10.2 | 独立进程读写合成的旧配置并重启。便携版检查 PE、受限 PATH 启动、F5 与正常退出。窗口实际跨屏、目标机字体和离线环境见[发布核对表](RELEASE_CHECKLIST.md) |
| 现场验收 | 1.1–1.2、2.1–2.5、3.4、7.2、9.1–9.2 | 仍需目视冷启、实体键盘与输入法、多屏 DPI、物理串口发现和占用、线路与流控、重开与拔插、真实协议设备连续运行 |

旧版组件名（归档于标签 `V0.0.4`）对应当时 `src/features/` 或 `src/layout/` 的同名 `.tsx` 文件，`App` 指 `src/App.tsx`，`S` 指 `src/store/useWorkbenchStore.ts`。原生 `U/`、`A/`、`C/` 分别从 [serialidea-ui](../crates/serialidea-ui/)、[serialidea-app/src](../crates/serialidea-app/src/)、[serialidea-core/src](../crates/serialidea-core/src/) 起算，省略 `.rs`。`::` 后标出函数、类型或动作名。

## 0　候选包、隔离环境与 12 个模拟口

- **候选包**　[scripts/build-rune.ps1](../scripts/build-rune.ps1) 复制 `target/portable/serialidea-rune.exe`。[scripts/release-rune.ps1](../scripts/release-rune.ps1) 另在依赖、启动检查和哈希复核后生成 `SHA256SUMS.txt`、`release.json`。核对候选 EXE 与对应清单，记录实际构建提交及哈希。
- **复测环境**　模拟用 `serialidea-rune.exe --simulate=loop`，将 `loop` 换成下表短名。`--simulate` 默认打开 WAVE，`--simulate=idle` 只选中 WAVE、等待手动连接。`--simulate=all` 按表中前五口顺序连接并回到 WAVE，**不会同时打开 12 口**。见 `A/main::initial_state`、`start_demo` 和 `C/simulator::names`、`standard_names`。
- **文件与配置**　只用合成夹具，备 1–10 KB UTF-8 中文文本、50–200 KB 已知字节文件和独立输出目录。模拟模式隔离硬件及配置，手动选定的文件仍会读写。普通模式会枚举系统设备，仅在专用环境使用，将子进程的 `APPDATA`、`LOCALAPPDATA` 指向独立临时目录。在 `%APPDATA%\SerialIDEA` 验证配置读写，另备专用 USB 串口回环适配器。每项从干净状态开始，比较字节前清日志，除指定选项外关闭校验、头尾、转义和结束符，等 RX 到齐再读数。

| 模拟端口 | 短名 | 操作与预期 |
| --- | --- | --- |
| `SIM:WAVE` | `wave` | 50 Hz 三通道文本，查图例、暂停、双游标与拔插 |
| `SIM:FAST` | `fast` | 随波特率生成高速日志，查增量筛选、淘汰和三项吞吐指标 |
| `SIM:AT` | `at` | 每秒发起 AT 握手。演示启动自动开启会话应答，手动选口时需自行开启 |
| `SIM:LOOP` | `loop` | 原样回环，默认原始分帧。核发送字节、文件、应答和序列 |
| `SIM:FLOAT` | `float` | 50 Hz 三通道 JustFloat，查二进制解码 |
| `SIM:MODBUS` | `modbus` | 从站 01。直接发送预填读请求，核 8 B 请求、25 B 回复及尾部 `63 D1` |
| `SIM:GBK` | `gbk` | 默认换行、文本、GB18030。改原始后检查跨三次读取的“温度” |
| `SIM:NOISE` | `noise` | 非法编码、坏帧和非有限浮点，查 HEX 原始字节、切视图与解析稳定性 |
| `SIM:BURST` | `burst` | 每批 256 行，连续编号，第 17 批开始淘汰旧帧 |
| `SIM:FLAKY` | `flaky` | 延迟响应、掉线、两次重开失败后恢复，核保留历史及取消重连 |
| `SIM:LONG` | `long` | 64 KiB 长行跨帧，后接 `SHORT OK`。查整帧阅读、分页和复制 |
| `SIM:REPLAY` | `replay` | 内置 [298 B 合成抓包](../tests/fixtures/sim-replay.bin) 单次播放，断开再连从头开始。可在串口面板断开时载入或用 `--replay=tests/fixtures/sim-replay.bin`。限非空、最多 8 MiB，保留字节，不还原原始时间与分包 |

[夹具与协议向量](../tests/fixtures/sim-README.md)给出各源的详细输入。入口见 `A/driver::choose`、`A/replay::read` 和 `U/panels/mod::left`。

<details>
<summary>仓库用例 · 7 项</summary>

- 模拟口目录与热插拔　[`catalog_preserves_demo_order_and_tracks_hotplug_without_touching_hardware`](../crates/serialidea-core/tests/simulator_sessions.rs)
- 启动参数隔离　[`startup_flags_isolate_device_access_and_keep_scenes_deterministic`](../tests/scripts/native.rs)
- 命令行回放与更换文件　[`replay_cli_and_file_replacement_are_byte_exact_and_session_scoped`](../tests/scripts/sources.rs)
- Modbus 预填读请求　[`modbus_demo_has_a_valid_query_and_no_extra_line_ending`](../tests/scripts/sources.rs)
- 噪声和长行　[`noise_is_binary_and_long_line_flushes_before_the_next_normal_line`](../crates/serialidea-core/tests/simulator_sessions.rs)
- 突发与历史淘汰　[`burst_wraps_history_with_contiguous_frames_and_zero_core_loss`](../crates/serialidea-core/tests/simulator_sessions.rs)
- 延迟响应与两次失败后恢复　[`flaky_delays_ping_disconnects_fails_twice_and_recovers_in_same_session`](../crates/serialidea-core/tests/simulator_sessions.rs)

</details>

<details>
<summary>补查 2 · 15 个交互场景及断言范围</summary>

`tests/scenes/operations.checks.json` 的 `script` 字段对应 `tests/scripts/<脚本名>.json`。[check-rune.ps1](../scripts/check-rune.ps1) 的 `Test-RuneScene` 检查截图尺寸、控件位置和界面树文本。标有 `live` 的 6 项按实时时钟驱动隔离模拟器，仍需另测 Windows 实窗和实际线路。

| 清单 | 脚本名 | 核对内容 |
| --- | --- | --- |
| 3.1–3.4 | `command-filter`、`command-error`、`slot-save` | 折叠后搜 GMR、非法 HEX 保留编辑表单、保存到第 8 槽的提示 |
| 3.2、3.4 | `command-send`、`loop-history` | LOOP 指令直发收发各 8 B，含 `C5 CD`。历史场景发送 TEST 后按 ↑ 恢复内容，收发各 6 B |
| 4.4、8.1 | `highlight-form`、`reply-edit`、`reply-add` | 高亮表单显示 ALARM，应答表单与新增列表显示 PING 和 PONG。规则执行另见第 8 节 |
| 5.1 | `timer-run`、`timer-stop` | 收发计数非零，运行、停止时“定时发送”标识出现、消失。未测最小化及速率归零时间 |
| 8.3 | `sequence-add`、`sequence-edit`、`sequence-order`、`sequence-live` | 新建时从输入框带入，编辑已有步，调整顺序。LOOP 场景断言 3 轮共 6 次通过、0 次失败，收发各 54 B |
| 9.2 | `port-cancel` | 模拟拔出后关重连再插回，显示未连接，无等待与拔出提示 |

</details>

## 1　窗口与工作台

| 清单与旧版入口 | 状态 | 原生实现与差异 | 复测路径与判据 |
| --- | --- | --- | --- |
| 1.1 冷启动 `src/main.tsx` | 待实测 | `A/main::spec`、`main` 设置字体、渲染与生命周期。便携版 `recoverable` 用 `U/workbench/recovery::recovery_view` 接管 Rune 可捕获的异常。`A/driver::suspend` 停止会话，作废旧回调，提供不含原始报文的诊断 | 记录窗口出现、F5 成功与目视首帧，旧清单要求 1–2 秒且无黑白屏。故障注入时查停发、日志和草稿保留，缺少有效会话、未确认停机或连续异常时不可继续 |
| 1.2 标题栏 `TitleBar` | 待实测 | `U/workbench/mod::title` 提供拖动区，`A/main` 使用 Rune 标题栏，最小客户区 960×620 | 实窗拖动、双击最大化和还原、最小化、四边缩至下限、关闭。跨屏检查不同 DPI 下的命中位置和重绘 |
| 1.3 八面板 `App`、`ToolStripes` | 已接 | `U/workbench/shell::PANELS`、`Panel::toggle` 保持 Alt+1 至 8 顺序，依次为串口、指令、传输、发送器、检查器、示波器、应答、序列 | `idle` 逐一用快捷键和窄条展开、收起。标题栏布局菜单可最大化已展开的面板，Esc 还原 |
| 1.3 分隔条 `App` | 有差异 | `U/workbench/mod::workspace`、`splitter` 将波形放到终端下方。左、右、发送、波形拖动下限从 210/220/116/150 调为 220/230/125/150，展开封装后发送区下限为 162。`U/workbench/shell::Geometry::fit` 再按剩余空间分配 | 四栏全开并展开封装，缩至最小窗口，拖到两端。双击分隔条最大化面板，F11 最大化终端或还原，核原尺寸及关键按钮仍可达 |
| 1.4 会话标签 `SessionTabs`、`S.addSession` | 已接 | `U/workbench/mod::tabs`、`tab_menu` 与 `A/driver::create_tab`、`handle`。补查 3 中新页跳过其他页已选端口，普通模式先硬件后模拟，隔离模式仅选模拟。用尽后留空，旧版退回首口。窄标签悬停看波特率，支持拖动及右键排序 | `all` 按 Ctrl+T 或点加号至溢出。Ctrl+Tab、Ctrl+Shift+Tab 循环，拖动后核活动页。× 或 Ctrl+W 关活动中间页选左邻，末页关闭后补新页 |
| 1.4 命令搜索 `CommandPalette` | 已接 | `U/workbench/palette::rank`、`matches`、`input_key`、`pick`。旧版子串查询扩为模糊排序，可搜名称、组、负载、快捷键。已接清空、完整 TXT、RX BIN、三个方向及八面板 | Ctrl+K 搜 `Modbus RTU`、`GMR`、`仅 RX`，用 ↑↓ 和 Enter 执行选中项。断开时选指令仅载入，LOOP 已连时直发。输入法组词、Esc、点外部、再按 Ctrl+K 均不应误发 |
| 补充　主题与底栏 `StatusBar` | 已接 | `U/workbench/shell::change_theme`、`U/theme/mod::themed` 新增深浅色。`U/workbench/mod::footer`、`status_detail` 恢复跟随、流控、视图、结束符、分帧和任务状态，窄窗可悬停端口看详情 | 标题栏或命令面板切色，核终端复用行、高亮、波形、弹层与禁用按钮。切换底栏和终端跟随应同步。长错误可展开、复制和清除 |

<details>
<summary>仓库用例 · 8 项</summary>

- 1.3 八面板和槽位快捷键　[`all_panel_and_slot_shortcuts_route_through_the_same_controls`](../tests/scripts/shell_tests.rs)
- 1.3 最大化及取消拖动　[`maximization_and_cancelled_resize_preserve_persisted_geometry`](../tests/scripts/shell_tests.rs)
- 1.4 命令选中与输入法　[`palette_arrows_select_the_displayed_command_and_ime_cannot_send`](../tests/scripts/shell_tests.rs)
- 1.4 标签排序与右键菜单　[`reordering_and_context_menu_preserve_the_active_session`](../tests/scripts/shell_tests.rs)
- 1.4 搜索分组、负载和快捷键　[`fuzzy_search_matches_unicode_groups_payloads_and_shortcuts`](../crates/serialidea-ui/workbench/palette.rs)
- 1.4 关闭中间页选左邻，草稿独立　[`closing_middle_tab_selects_left_neighbor_without_reusing_its_draft`](../tests/scripts/native.rs)
- 深浅主题文字与主按钮对比度　[`text_and_primary_actions_remain_legible_in_both_themes`](../crates/serialidea-ui/theme/mod.rs)
- 底栏通知与跟随　[`notice_details_and_follow_actions_are_local_to_the_active_tab`](../tests/scripts/shell_tests.rs)

</details>

## 2　串口发现、连接与线路

| 清单与旧版入口 | 状态 | 原生实现与差异 | 复测路径与判据 |
| --- | --- | --- | --- |
| 2.1 发现与默认口 `S.createSession`、`applyPortsList` | 已接 | 补查 3，`A/driver::workbench`、`setup`、`A/events::update_ports`。普通模式约每 2 秒异步枚举，只给未连接且未选口的页依次填入其他页未选的硬件口，不自动打开。旧版启动时若已有设备但记忆口不在列表会改选首口，原生保留记忆口 | 专用机空配置启动，从 Alt+1 展开选口列表看无硬件提示，空页可点“试用模拟口”。插入 USB 后不点刷新，计时至名称、描述出现，目标约 2 秒。复查记忆口失效、已选模拟口、等待重连均不改选。隔离模式的 100 ms 轮询不能验证硬件时延 |
| 2.2 刷新与选口 `TitleBar`、`PortsPanel` | 已接 | `U/workbench/mod::ports_menu`、`U/panels/mod::left`、`U/panels/ports::port_options` 支持刷新与滚动选口，系统口优先。`A/driver::handle` 将手动刷新交给后台线程 | `idle` 从标题栏和 Alt+1 分别选 LOOP，单选后仍未连接。点连接或按 F5 打开，再按断开。手动刷新并滚至末口，验证模拟拔出和插回 |
| 2.2 双击直连 `PortsPanel` | 已接 | 补查 3，`U/panels/ports::detected_devices`、`connect_selected`、`view`。未连接时收起下拉框，固定区域显示硬件数和最多三行，可滚动。单击行选中，双击行或已选在线设备的描述连接，模拟口也支持双击描述 | `idle` 单击 WAVE 描述应保持未连接，双击应只开一次。专用机有四个以上端口时滚至第四行，单击核名称，再双击核实际打开的端口。按 9.3 核对改选和成功连接两个时间点 |
| 2.2 参数锁定 `PortsPanel` | 已接 | `U/panels/ports::view`、`U/terminal/state::config`、`A/driver::connect`。正整数波特率或八档常用值，5–8 位、1/2 停止位、N/O/E、无流控、RTS/CTS、XON/XOFF | 测 0、非数字和 115200 8N1 无流控。打开中、已连接、等待重连均锁定选口和线路参数，断开后恢复。打开中可 F5 取消 |
| 2.3 Modem `PortsPanel` | 已接 | `U/panels/ports::line_toggle`、`C/link::set_rts`、`A/events::apply`。DTR/RTS 可控，硬件流控接管 RTS。CTS、DSR、RI、CD 分高、低、未知 | LOOP 无流控下 RTS→CTS、DTR→DSR，RI 低、CD 高，断开显示横线。另在支持相应信号的设备上实测四输入、两输出和硬件流控 |
| 2.4 占用与首开失败 `S.connect` | 已接 | `C/session::pump_events` 区分从未打开和断线后重试。`A/events::apply` 将首开错误归为未连接，保留错误详情 | 两页抢同一 LOOP，后开页应报占用，退出打开中且不自动重试。另用外部工具占用专用 COM 口，核驱动报错及释放后可手动打开 |
| 2.5 快速重开 `S.disconnect` | 待实测 | `C/session::close_session`、`ActiveConnection::stop_and_wait`、`C/link::shutdown` 回收线程和串口句柄。链路关闭等待上限 2 秒 | LOOP 先做连接、发一帧、断开、立即再连 5 轮。专用 Windows 物理回环口重复，逐轮记耗时和拒绝访问错误 |

<details>
<summary>仓库用例 · 6 项</summary>

补查 3 的发现用例只注入端口列表。点击用例只打开模拟口，真实硬件行的滚动和双击仍需手测。

- 2.1 系统口优先与滚动　[`system_ports_come_first_and_a_wheel_reaches_the_last_virtual_port`](../crates/serialidea-ui/panels/ports.rs)
- 2.1 补查 3　用模拟列表验证空页回填、保留选择及等待状态　[`discovering_system_ports_never_redirects_or_opens_the_current_device`](../tests/scripts/native.rs)
- 2.2 标题栏选口及锁定　[`title_picker_never_connects_on_selection_and_locks_when_busy`](../tests/scripts/shell_tests.rs)
- 2.2 补查 3　双击 WAVE 描述、单击虚构硬件行　[`device_click_selects_once_and_double_click_opens_only_the_simulated_device`](../tests/scripts/native.rs)
- 2.3 线路隔离和硬件流控　[`line_controls_are_per_tab_and_hardware_flow_owns_rts`](../crates/serialidea-core/tests/session_reliability.rs)
- 2.4 首开占用与重试占用　[`first_open_busy_is_terminal_but_retry_busy_preserves_the_original_session`](../crates/serialidea-core/tests/session_reliability.rs)

</details>

## 3　发送、快捷槽与指令库

| 清单与旧版入口 | 状态 | 原生实现与差异 | 复测路径与判据 |
| --- | --- | --- | --- |
| 3.1 三种模式 `ComposerPanel` | 已接 | `U/composer/state::select_send_mode` 恢复点文本设 CRLF、点 HEX/DEC 设无结束符。`C/codec::encode_with_options` 校验输入 | LOOP 文本发 `AT` 为 4 B，切 HEX 发 `01 03 00 00 00 0A` 为 6 B，DEC `65, 66 67` 为 `41 42 43`。奇数位 `01 0`、DEC `256` 报错且 TX 不增 |
| 3.2 校验与预览 `ComposerPanel`、`preview_payload` | 已接 | `U/composer/mod::toolbar` 支持左键轮换、右键选项。含无、XOR、SUM、LRC、MAXIM、Modbus、XMODEM、CRC32，后三种各有 LE/BE。`U/composer/state::wire_preview` 显示长度，有校验、结束符或封装时显示末 6 B | 上项六字节分别选 Modbus LE、BE。预览和回环都应为 8 B，末两字节依次为 `C5 CD`、`CD C5` |
| 3.3 头尾与转义 `S.send` | 已接 | `U/composer/mod::wrap_options`、`C/codec::encode_with_options`。依次为头、负载、仅覆盖负载的校验、尾、结束符。整帧上限 64 KiB | 文本、无结束符、无校验，头 `AA 55`、尾 `0D 0A`，开转义发 `HI\x01\r\n`，应为 `AA 55 48 49 01 0D 0A 0D 0A`。再试残缺 `\x1`、非法头尾及超长帧 |
| 3.4 输入与历史 `S.navigateHistory` | 已接 | `U/composer/mod::editor`、`U/composer/state::history_key`、`remember`。每页 50 条去重历史，定时启动不记入，输入法组合中不发送 | Shift+Enter 换行，Enter 发送。发 A/B/A 再写草稿，首行 ↑↑、末行 ↓↓ 依次得到 A/B/A/草稿。实键核中文候选确认和多行中间移动 |
| 3.4 八个快捷槽 `S.saveQuickSlot`、`loadQuickSlot` | 已接 | Alt+2，`U/panels/library/commands::slots`、`U/workbench/shell::slot_key`、`A/driver::handle`。右键或保存按钮存内容，跨页共享。拒空和超 64 KiB，普通模式写成功后才同步 | 点槽或 Ctrl+1…8 仅换内容，加 Shift 直发。跨页复查空输入不能覆盖。实键测数字与 Shift 后符号，AltGr 不应误发 |
| 补充　指令库 `CommandsPanel`、`S.applyCommandPreset` | 已接 | `U/panels/library/commands::commands`、`A/library::commands` 可从发送器新建，支持增改删、分组折叠、搜索、组间及组内排序。列表显示模式与内容预览。空组回落“常用指令”。`U/workbench/model::use_command` 载入内容、模式、校验和结束符 | 先折叠再搜组名或负载，核载入、直发指向正确项。存无效 HEX 应保留编辑内容及原库。断开重开面板后查保存内容 |
| 3.5 中文编码 `TerminalView`、`S.updateSession` | 已接 | `A/driver::handle` 的 `Encoding` 切换 UTF-8/GB18030，窄栏显示 GBK，同时影响接收匹配。两版发送文本均编码为 UTF-8 | HEX 发 `CE C2 B6 C8`，文本视图切 GB18030 应见“温度”。此时用文本发“温度”，无结束符时仍是 `E6 B8 A9 E5 BA A6` |

**直发与手发的字节差别**　旧版 `S.send` 收到覆盖负载就跳过手动封装。原生 `A/driver::send` 处理直发时，槽位使用发送器当前模式、校验、结束符，指令使用自身三项设置，两者均跳过手动头尾和转义。发送器预览对应再次手发。在文本模式将 `A` 存入槽位，无结束符，设帧头 `AA`，直发应为 `41`，载入再手发为 `AA 41`。定时发送与手发采用相同封装。

<details>
<summary>仓库用例 · 9 项</summary>

- 3.1–3.2 最小窗口下的模式、预览与回环字节　[`send_modes_preview_and_popup_options_reach_the_wire_at_minimum_size`](../tests/scripts/send_tests.rs)
- 3.3 非法封装及转义　[`invalid_wrap_and_escapes_do_not_send_or_pollute_history`](../tests/scripts/send_tests.rs)
- 3.3 计算封装后整帧上限　[`wire_limit_counts_decoded_payload_checksum_wrap_and_ending`](../crates/serialidea-core/src/codec.rs)
- 3.4 槽位和指令直发　[`slot_and_command_direct_send_preserve_legacy_wire_bytes`](../tests/scripts/presets.rs)
- 3.4 分组搜索与右键存槽　[`search_reveals_collapsed_commands_and_right_click_saves_without_loading`](../crates/serialidea-app/src/library/tests/interaction.rs)
- 3.4 输入法组合与显式提交　[`ime_does_not_transmit_until_explicit_submit_and_loopback_preserves_bytes`](../tests/scripts/native.rs)
- 3.4 历史去重与草稿恢复　[`history_is_bounded_deduplicated_and_restores_the_edited_draft`](../crates/serialidea-ui/composer/tests.rs)
- 3.4 空槽和无效槽位　[`empty_and_invalid_slots_cannot_change_other_tabs_or_send`](../tests/scripts/presets.rs)
- 3.4 补查 1　指令直发跳过手动封装和转义　[`library_direct_send_uses_the_saved_wire_without_manual_wrapping_or_escapes`](../tests/scripts/automation_tests.rs)

</details>

## 4　终端与字节检查器

| 清单与旧版入口 | 状态 | 原生实现与差异 | 复测路径与判据 |
| --- | --- | --- | --- |
| 4.1 视图 `TerminalView` | 已接 | `U/terminal/mod::toolbar` 提供文本、HEX、HEX+ASCII、DEC、时间戳，宽窗下提供三段式 `[全部 \| RX \| TX]` 方向筛选（窄窗自动折叠为轮换键）。中央宽度不足 490 时单键轮换视图；方向需 310，编码、时间和高亮需 375，标准布局给中央区至少留 380 | `fast` 积累数百帧，最小窗同时开左右栏，反复换视图及方向。用 LOOP 混发控制字节和 ASCII，核双列与复制 |
| 4.2 在线分帧 `S.setFraming` | 有差异 | 分帧从终端移到 Alt+1。`U/panels/ports::view`、`C/session::set_framing`、`C/link::RxAssembler`。旧预设改为手输 0–5000 ms 后回车或应用，等待重连时也可更新 | LOOP 发 `61 0A 62 0A`，换行应拆成两帧，原始按读块，空闲 20 ms 合并间隔内数据，0 按原始输出。5001 应拒绝，纠正后重连查保留 |
| 4.3 搜索 `src/lib/format.ts`、`App` | 已接 | `U/workbench/mod::show_search`、`U/terminal/filter::accepts`、`U/terminal/state::push`。重复 Ctrl+F 保留词，按方向过滤，可搜时间、RX/TX、正文和双列。支持正则、增量更新及上一条/下一条 | 搜时间戳片段，再用 `fast` 搜 `ERROR`。核命中帧数/来源帧数、滚过 4096 帧后的更新、Enter 和 Shift+Enter 定位。非法正则应有错误提示 |
| 4.3 恢复全部 `TerminalView` | 已接 | `U/terminal/mod::restore_all` 在无匹配时提供“恢复显示全部”，清空关键字、正则与方向，保持当前冻结状态和搜索栏 | 选 RX 后搜不存在的词，点击恢复，核对 TX 和 RX 同时可见。冻结时仍为原有快照。完全空的日志与筛选零结果应有不同的引导 |
| 3.5、4.3 跨包中文 | 已接 | `U/terminal/raw::RawText` 按 TX/RX 分开解码。原始分帧的文本视图将字符归到收齐字节的帧。普通词能跨包，终端正则逐帧匹配。旧终端按包解码 | `idle` 选 GBK，改原始再连接。前三次读到 `CE`、`C2 B6`、`C8 …`，应能搜“温度”定位到第三帧。切 HEX 或逐帧检查时保留原字节 |
| 4.4 视口高亮 `TerminalView`、`S.resetHighlightRules` | 已接 | 终端笔形按钮左键打开左栏编辑、右键一键开关本页高亮。`U/panels/library/rules::highlights`、`A/library::highlights` 校验、排序、重编译、恢复默认并开启。`U/terminal/packet::marked` 以胶囊徽标与左侧色条标记匹配行 | 发 `ERROR WARN OK AA 55 TEMP=42`，核红、琥珀、绿。新增蓝色字面 `AA 55`、紫色正则 `TEMP=\d+`。拒绝 `(` 和 `(?<=a)b`。切单条和总开关、删除、恢复三组默认，快速滚动并换主题 |
| 4.5 跟随与冻结 `S.toggleFreeze` | 已接 | `U/terminal/interaction::scrolled`、`toggle_follow`、`U/terminal/state::freeze`。上滚暂停跟随，回到底部恢复。冻结保留快照，后台继续收数 | `fast` 冻结并等待历史换一轮，画面应稳定，RX 仍增。拖选历史后恢复，开启跟随应回到最新帧。波形暂停另测 |
| 4.5 复制与阅读 `S.copyLog` | 有差异 | 工具栏复制当前全部匹配帧，`U/terminal/state::format_rows` 给时间加方括号、末行也换行。`U/terminal/clipboard::context` 支持选区、HEX、转义 ASCII、原始字节 | 拖选或 Shift 扩选，列表获焦时 Ctrl+C 复制选区、Ctrl+A 全选。右键复制原始字节，纯文本粘贴为 HEX。Ctrl+B 加书签，F2/Shift+F2 导航。双击长帧展开，核尾部，Esc 返回 |
| 4.5 清空 `S.clearLog` | 已接 | `C/session::clear_log`、`U/terminal/state::clear` 清除日志、冻结、选帧、书签、计数及速率。`A/events::apply` 过滤旧会话和清空前的迟到批次 | LOOP 收 A、冻结、连续清两次，再发 B 只见 B。另在高速流下重复，核旧帧不回流，波形有独立清空动作 |
| 4.6 检查器 `InspectorPanel` | 已接 | `U/terminal/state::inspected_frame` 优先选中帧。没有选择或选中帧被筛掉、淘汰时显示可见末帧。`U/panels/mod::inspector` 的 HEX/DEC 每页 96 字节，UTF-8/GB18030 每页 192 个字符 | 按 Alt+5，核对空态、末帧跟随、选中固定和筛掉后的回退。用 64 KiB 长帧检查分页，四种格式均应可复制整帧。新帧不得复用旧页码 |
| 4.6 校验和数值 `inspect_bytes` | 已接 | `U/panels/mod::inspect_frame`、`C/highlight::inspect_bytes`。支持逐项复制，显示 u16/u32/f32 双字节序及 i16 LE | 无结束符发 `123456789`，核 XOR/SUM/LRC/MAXIM 为 `31 DD 23 A1`，Modbus LE、CCITT、CRC32 为 `37 4B`、`31C3`、`CBF43926`。`00 00 80 3F` 的 f32 LE 为 1，单字节缺项应为横线 |

<details>
<summary>仓库用例 · 12 项</summary>

- 3.5、4.3 模拟 GBK 三次读取　[`raw_gbk_stream_decodes_and_filters_across_three_physical_reads`](../tests/scripts/sources.rs)
- 4.1、4.3 筛选、时间与双列　[`filter_compiles_once_handles_errors_metadata_encodings_and_split_columns`](../crates/serialidea-ui/terminal/tests.rs)
- 4.1 窄窗切视图、方向和复制　[`narrow_mode_cycle_and_direction_filter_change_display_and_copy_together`](../crates/serialidea-ui/terminal/tests.rs)
- 4.2 在线和离线分帧变更　[`reconnect_keeps_the_latest_live_framing_including_changes_while_offline`](../crates/serialidea-core/tests/virtual_serial.rs)
- 4.3 搜索定位和书签　[`search_keys_bookmarks_and_reveal_work_on_virtual_rows`](../crates/serialidea-ui/terminal/tests.rs)
- 4.4 恢复默认高亮　[`small_panel_rule_defaults_modes_and_highlight_reset`](../crates/serialidea-app/src/library/tests/interaction.rs)
- 4.5 历史滚动与冻结恢复　[`filtered_snapshot_survives_an_entire_ring_turnover_then_resumes_at_the_new_tail`](../tests/scripts/native.rs)
- 4.5 反向拖选和菜单快照　[`drag_reverse_copy_all_formats_and_keep_menu_snapshot_during_eviction`](../crates/serialidea-ui/terminal/tests.rs)
- 4.5 清空及断线后的旧批次　[`rejects_stale_session_and_epochs_and_stops_on_manual_disconnect`](../tests/scripts/native.rs)
- 4.5 拖选取消与主题切换后的行刷新　[`drag_cancellation_restores_the_range_and_theme_invalidates_reused_rows`](../crates/serialidea-ui/terminal/tests.rs)
- 4.6 长帧分页与整帧复制　[`paged_inspector_can_navigate_a_long_frame_and_copy_all_bytes`](../tests/scripts/native.rs)
- 4.6 标准校验向量　[`formats_views_and_inspects_standard_vectors`](../crates/serialidea-core/src/highlight.rs)

</details>

## 5　定时发送与速率

| 清单与旧版入口 | 状态 | 原生实现与差异 | 复测路径与判据 |
| --- | --- | --- | --- |
| 5.1 后台定时 `S.toggleAutoSend` | 实窗通过 | `A/driver::send` 编码一次，`C/session::start_auto_send` 用独立线程按间隔调度，`stop_auto_send` 取消并回收 | 实窗 LOOP，单字节 A、无结束符、50 ms。记起始 TX，最小化 15 秒再还原，增量应接近 300 B。停止后查 TX 不再增长 |
| 5.1 速率归零 `StatusBar` | 实窗通过 | `C/session::RateTracker::sample` 用 750 ms 滑动窗口，约每 160 ms 更新，停止后继续采样至空闲。收发分别统计 | 还原后立即或延迟 500 ms 停发。核对最后 TX、两向归零均在要求内，计数不再增且速率不反弹。详见[实窗回归](WINDOWS_TESTS.md) |
| 5.2 间隔与互斥 `ComposerPanel`、`S.runSequence` | 已接 | `U/composer/mod::timer` 在窄窗仍显示间隔，运行中只读，停止后校验 1–3600000 ms。`C/session::send_file`、`start_sequence` 都会取消定时。原生在序列或文件执行期间还拦截手发 | 停止后试 0、abc、3600001，启动应拒绝并提示范围。分两次开定时后发文件、跑序列，核旧帧停发。两任务互斥，结束后可重开定时 |

<details>
<summary>仓库用例 · 4 项</summary>

以下是核心与输入测试。另用[实窗定时探针](../tests/regression/minimized.cs)记录完整 15 秒的最小化发送量和归零时间。

- 5.1 定时启停　[`auto_send_dispatches_periodically_and_stops_immediately`](../crates/serialidea-core/src/session.rs)
- 5.1 空闲与清空时的速率　[`rate_tracker_computes_throughput_and_zeroes_on_idle_or_clear`](../crates/serialidea-core/src/session.rs)
- 5.2 非法间隔和运行中只读　[`history_draft_slot_recall_and_read_only_timer_use_real_inputs`](../tests/scripts/send_tests.rs)
- 5.2 文件打开失败释放定时及传输状态　[`a_file_open_failure_stops_the_timer_and_releases_the_transfer_slot`](../crates/serialidea-core/tests/session_reliability.rs)

</details>

## 6　文件传输、持续抓包与日志导出

| 清单与旧版入口 | 状态 | 原生实现与差异 | 复测路径与判据 |
| --- | --- | --- | --- |
| 6.1 载入文本 `S.loadTextIntoComposer` | 已接 | 发送器和 Alt+3 均可载入。`U/composer/files::FileTask::choose`、`A/files::Jobs::run`、`Loaded::apply` 异步读取 UTF-8 全文，保留模式及结束符，核对原会话、请求和草稿 | 从 HEX 模式载入中文多行，核完整内容和模式。取消、无效 UTF-8、载入中改稿或换设备均不得覆盖新输入。超过 64 KiB 的文本可载入，作为单个文本帧发送会超限 |
| 6.2 流式发送 `ComposerPanel`、`TransferPanel` | 已接 | `U/composer/files::shortcuts`、`progress` 和 `U/panels/files::panel` 显示进度、停止。`C/link::file_chunk_size_for_baud`、`step_file_transfer` 分 256–4096 B 块直发原文件，跳过所有发送器附加项 | LOOP 发 50–200 KB 文件，观察进度、RX 回显和响应性。中途停止，再重发并比较抓包字节。若模拟已发完，专用低速回环口另验取消及状态释放 |
| 6.3 持续抓包 `S.toggleCapture` | 已接 | 终端宽度达到 680 个逻辑像素时，可用工具栏按钮开始或停止抓包。Alt+3 始终提供抓包入口和目标路径，底栏显示状态。`C/link::record_received` 在分帧前持续写原始 RX | 选新文件，等“记录中”再发已知字节。收齐后停写，文件仅含 RX。另用 BURST 验超过 4096 帧仍连续写入，检查写入失败提示 |
| 6.4 三种历史导出 `S.exportSessionLog` | 已接 | 旧版 `src-tauri/src/commands.rs`（`V0.0.4` 归档）的 `export_log` 和原生 `A/files::write_log` 均读取核心历史。终端导出菜单与 Alt+3 共用四个导出操作。三种历史格式为完整 TXT、仅 RX 文本、仅 RX BIN。Ctrl+K 提供完整 TXT 和 RX BIN | 三种均取确认路径时核心最近 **4096 帧**，先按收发合计截取，再筛 RX。终端冻结、方向、搜索和界面跳批不限定此范围。需要长时完整 RX 时用 6.3 |
| 6.4 当前视图与编码 `S.copyLog` | 已接 | 新增“当前视图 · TXT”，用 `U/terminal/state::view_snapshot` 固定确认时的筛选与冻结范围，在后台逐行写出。历史 TXT 使用 `C/codec::text_lines`，按当前视图、时间和解码设置写 UTF-8。原始文本对两个方向分别续接多字节字符 | 用 3.5 的“温度”复核两种 TXT 与界面，再按 `CE`、`C2 B6`、`C8` 分三次收发，核字符出现在补齐的帧。BIN 应逐字节保留 `CE C2 B6 C8` |
| 补充　对话框与退出 | 已接 | `U/composer/files::FileTask::choose` 生成带时间戳的默认名，校验设备变化与重连次数。`A/files::Jobs::run` 复核页和连接代次，`export` 先写临时文件再替换，`Jobs::drop` 等待后台任务 | 实窗验取消、中文路径、同名覆盖和不可写目录。确认前切换到另一页或重连，旧回调应拒绝。导出确认后立即清空、关页或退出，文件应保留确认时快照 |

**区分导出范围的最小复测**　LOOP 用文本视图、原始分帧，关闭时间、结束符和自动应答。清空后发 A，等回显，选仅 RX、搜 A 并冻结。再发 B，等 RX 合计为 2 B。此时分别保存到新文件。

| 选择项 | 预期结果 |
| --- | --- |
| 完整 TX/RX 记录 · TXT | 4 行，TX A、RX A、TX B、RX B |
| 仅 RX 文本 · TXT | 2 行，RX A、RX B |
| 仅 RX 原始字节 · BIN | 2 B，`41 42` |
| 当前视图 · TXT 或工具栏复制 | 1 行，RX A。清词、恢复全部方向并解冻后才是 4 行 |

<details>
<summary>仓库用例 · 8 项</summary>

以下用例使用临时文件、无头界面或注入的对话框返回值。另有[系统文件框实测](../tests/regression/DIALOGS.md)，覆盖中文文本载入、取消保留草稿、发送二进制、取消导出和确认 RX BIN 后逐字节比对。

- 6.1 异步载入与草稿保护　[`load_returns_to_the_original_draft_only_while_its_device_and_ticket_match`](../tests/scripts/send_tests.rs)
- 6.1 取消、非法 UTF-8 与超长文本　[`load_dialog_cancel_invalid_utf8_and_large_text_preserve_whole_input`](../tests/scripts/send_tests.rs)
- 6.2–6.3 取消、重发与逐字节抓包　[`streamed_file_can_be_cancelled_then_restarted_and_captured_byte_for_byte`](../tests/scripts/send_tests.rs)
- 6.3–6.4 终端工具栏抓包、四种导出、切页及断线保护　[交互测试](../tests/scripts/terminal_exports.rs) · [菜单场景](../tests/scripts/terminal-exports.json)
- 6.4 核心历史与界面筛选隔离　[`full_and_rx_exports_ignore_freeze_search_direction_and_display_loss`](../tests/scripts/send_tests.rs)
- 6.4 跨包解码和 RX 原始字节　[`raw_exports_decode_each_direction_across_packets_and_keep_rx_bytes`](../tests/scripts/send_tests.rs)
- 6.4 退出时写完已确认的快照　[`immediate_clear_close_and_exit_preserve_the_confirmed_export_snapshot`](../tests/scripts/send_tests.rs)
- 6.4 保留帧及写失败保护　[`export_writes_all_retained_frames_and_replaces_only_on_success`](../crates/serialidea-app/src/files/tests.rs)
- 6.4 四种显示模式的日志字节兼容　[`streamed_files_match_legacy_log_bytes_in_every_view`](../crates/serialidea-app/src/files/tests.rs)

</details>

## 7　实时波形

| 清单与旧版入口 | 状态 | 原生实现与差异 | 复测路径与判据 |
| --- | --- | --- | --- |
| 7.1 文本协议 `PlotterView` | 已接 | Alt+6，`U/plotter/controls::toolbar` 保留窄窗协议键，轮换自动、文本、JustFloat。`C/plotter::parse_text_line` 支持键值、CSV 和 FireWater | LOOP 展开图，文本加 LF，分组多次发 `temp:25.5,hum=60.1`、`1.2, 3.4, 5.6` 和 `telemetry: 1,2`，核通道名称、数值及实时曲线 |
| 7.2 JustFloat `PlotterView` | 已接 | `C/plotter::PlotStreamDecoder::append` 支持分片，`A/driver::choose` 为 FLOAT 预选 JustFloat 及原始分帧 | `float` 看三通道。另起 LOOP 指定 JustFloat，HEX 无结束符反复发送 `00 00 80 3F 00 00 00 40 00 00 80 7F`，应得到 1 和 2。真实 MCU 另测 |
| 7.3 悬停、缩放、图例 `PlotterView` | 有差异 | `U/plotter/graph::grid` 绘十字线，`U/plotter/state::WINDOWS` 提供 50/100/200/300/500/1000/2000 点，默认 200，旧默认 300。`U/plotter/mod::readouts`、`statistics` 按空间显示端点、读数及统计 | `wave` 悬停看数值，点图例隐藏再恢复。滚轮以指针为中心缩放，拖动回看历史，返回最新。窄窗和双侧栏下再测控制项 |
| 7.3 暂停、收起与清空 `S.configureSessionPlotter` | 有差异 | 旧版只对活动页启用。原生 `A/driver::handle` 的 `SetPlot` 作用于已有连接的各页，协议、暂停和导航逐页保留。`C/session::configure_plotter` 启用或换协议可回放最近一次清图之后保留的 RX。重连时丢弃旧半包，曲线留出断点 | `all` 暂停 WAVE，切到 FLOAT 再回，核快照不漂移、RX 仍增。恢复后清图、清终端，核无旧批次回流或卡顿。另验收起再展开、切协议解除暂停 |
| 7.3 实时与暂停 CSV `PlotterView.handleExportCsv` | 已接 | 示波器和 Alt+3 均可导出。`A/files::Jobs::run` 实时读核心 `plot_series`，暂停读冻结快照。`C/plotter::PlotSeries::to_csv` 导出全部保留采样，最多 2000 点、64 个通道，含隐藏通道。通道名最长 128 字节，包含逗号或引号时按 CSV 转义 | 用三列 CSV 输入超过 50 点，缩为 50、隐藏一路。核表头 `seq,time,CH1,CH2,CH3`，行数含窗口外采样。暂停后持续输入，两次导出应相同，恢复后再导应更新 |
| 补充　测量、量程与 PNG | 已接 | `U/plotter/state::drag`、`U/plotter/chart::measurement`、`interval` 支持 A/B 游标和差值。`A/image_export::start` 后台保存当前画面，含主题、量程、图例和测量 | 依次单击放 A/B，拖动核 Δ#、Δt、ΔY。手填量程下限应小于上限，切换通道颜色、粗细、隐藏和主题。核 PNG 对应当前窗口，切页后旧对话框不得写错会话 |
| 补充　超宽与高速波形 | 已接 | 文本、FireWater 和 JustFloat 共用通道上限。超出时提示，核心原始日志不裁剪，每批待显示波形只留最近 2000 点 | 发送 65 路和超长名称，核对提示及原始字节。清图后收起、展开或切协议，不应复活旧数据。断线前后各送半包，不得拼成一个样本 |

<details>
<summary>仓库用例 · 8 项</summary>

- 7.1 键值、FireWater 和 CSV　[`parses_key_value_firewater_and_csv_lines`](../crates/serialidea-core/src/plotter.rs)
- 7.2 跨字节边界的 JustFloat　[`parses_justfloat_and_splits_across_byte_boundaries`](../crates/serialidea-core/src/plotter.rs)
- 7.3 最小窗口的波形控件　[`minimum_workbench_with_both_sidebars_and_composer_keeps_plot_controls_inside`](../crates/serialidea-ui/plotter/tests.rs)
- 7.3 缩放、平移和游标隔离　[`rune_pointer_wheel_pan_drag_markers_and_resume_are_tab_local`](../crates/serialidea-ui/plotter/tests.rs)
- 7.3 实时和暂停 CSV　[`csv_export_keeps_hidden_channels_and_uses_the_paused_or_live_series`](../tests/scripts/send_tests.rs)
- 7.3 PNG、CSV 快照和过期对话框　[`png_and_csv_export_capture_frozen_trace_and_reject_stale_dialogs`](../tests/scripts/plot_exports.rs)
- 7.3 量程边界和裁剪　[`range_validates_extremes_and_clips_crossings_without_false_plateaus`](../crates/serialidea-ui/plotter/tests.rs)
- 7.3 暂停时清图及过期采样　[`resizing_the_workbench_and_clearing_a_paused_plot_reject_old_samples`](../tests/scripts/native.rs)

</details>

## 8　自动应答与产测序列

| 清单与旧版入口 | 状态 | 原生实现与差异 | 复测路径与判据 |
| --- | --- | --- | --- |
| 8.1 规则编辑 `AutoReplyPanel.handleSave` | 已接 | Alt+7，`U/panels/library/rules::rule_editor`、`A/library::replies`。新规则默认启用、延迟 10 ms、可省名。匹配支持文本、HEX、正则，回复支持文本、HEX、DEC。列表显示收发模式、校验和结束符，支持排序。延迟范围 0–10000 ms，越界时旧版取边界值，原生拒绝保存 | 新建三类规则，分别设 0、50 ms。试奇数 HEX、非法正则、无效回复和超范围延迟，核中文提示、保留编辑内容、原规则未改变。换回复模式复查结束符 |
| 8.1 应答与计数 `S.setSessionAutoReply` | 已接 | `C/automation::ingest_rx`、`take_due_replies` 与 `C/session::dispatch_ready_replies`。全局规则，逐页开关及命中数。每规则至多一条待发，40 ms 冷却并抑制近期回显，防止回环上多条应答互相触发。成功入发送队列计一次 | 启用本会话，隔开触发，检查延迟、TX、命中与重置。设长延迟后分别关会话开关、禁用、删除或修改规则，旧待发应取消，迟到的计数也不能恢复已清零或删除的记录。计数不能替代线上实际回复确认 |
| 8.2 跨包匹配 `AutoReplyPanel` | 已接 | `C/rx_stream::RxAnalysisStream`、`StreamPatternState::find_new_match` 在有界接收流中匹配，文本、HEX、正则均可跨包。与 4.3 终端显示搜索范围不同 | LOOP 原始或空闲 10 ms。设 `PING`→`PONG`、50 ms、无结束符，先发 `PI`，等 RX 再发 `NG`，应只回一次。另测 `AA` 和 `55` 两包、正则 `ID=\d+` 分两包 |
| 8.3 创建与排序 `SequencePanel.moveStep` | 已接 | Alt+8，`U/panels/library/sequences::edit_sequence`、`edit_step`、`A/library/sequences::change`。支持自动命名，默认失败即停。新步骤默认启用，延迟 150 ms、超时 1000 ms，可从发送器带入。每组最多 256 步。循环 0–9999，0 为无限 | 新建两组，增改删步骤和序列，试上下移动、禁用、搜索、非法期望。延迟 0–3600000 ms，超时 50–3600000 ms。查看 TX 顺序，停用步骤不计入结果 |
| 8.3 执行与失败策略 `S.runSequence` | 已接 | `C/automation::run_sequence_loop`、`U/panels/library/sequences::summary` 按序列 ID 显示步骤、详情、轮次、通过与失败。修改方案后旧汇总失效 | LOOP 四步都发 `HELLO`，期望依次为空、文本 `HELLO`、正则 `HE[L]+O`、文本 `NO_MATCH`，末步超时 400 ms。两轮继续应 6 过 2 败，失败即停应首轮 3 过 1 败 |
| 8.3 运行保护与停止 `S.stopSequence` | 已接 | `U/workbench/model::sequence_locked`、`A/library/sequences::change` 拦截运行页切换执行方案和跨页修改运行项。停止按钮固定在面板底部，`C/session::stop_sequence` 取消等待并回收 | 设无限循环，最小窗运行长等待。试原页改删及另一页删同一序列。等待中停止不新增通过或失败，步后延迟中停止保留已通过结果且不发下一步。停后可编辑重跑 |

<details>
<summary>仓库用例 · 8 项</summary>

- 8.1 无效编辑不修改规则　[`invalid_input_keeps_edits_and_does_not_mutate_any_live_rule`](../crates/serialidea-app/src/library/tests.rs)
- 8.1–8.2 分包应答、实际字节及逐页计数　[`simulated_split_replies_use_session_counts_and_actual_encoded_bytes`](../crates/serialidea-app/src/library/tests.rs)
- 8.1–8.2 更新规则撤销待发　[`changing_rules_or_sessions_invalidates_partial_and_pending_replies`](../crates/serialidea-core/src/automation.rs)
- 8.2 HEX 与正则跨包　[`matches_hex_and_regex_across_packet_boundaries`](../crates/serialidea-core/src/rx_stream.rs)
- 8.3 逐步状态和失败策略　[`loopback_reports_each_step_and_the_two_failure_policies`](../crates/serialidea-app/src/library/tests/interaction.rs)
- 8.3 运行时保持可停、拦截跨页修改　[`running_sequence_keeps_stop_reachable_and_rejects_mutations_across_tabs`](../crates/serialidea-app/src/library/tests/interaction.rs)
- 8.3 步后延迟中停止　[`stopping_during_a_step_delay_keeps_its_pass_and_skips_the_next_step`](../crates/serialidea-app/src/library/tests/interaction.rs)
- 8.3 排序、启用和汇总归属　[`step_order_enablement_and_summary_are_bound_to_the_selected_sequence`](../crates/serialidea-app/src/library/tests/interaction.rs)

</details>

## 9　掉线、重连与多会话

| 清单与旧版入口 | 状态 | 原生实现与差异 | 复测路径与判据 |
| --- | --- | --- | --- |
| 9.1 掉线与恢复 `S.handleBatch` | 已接 | `C/session::pump_events`、`process_reconnects_for_ports` 按原端口名重开，重试失败仍等待。`A/events::offline`、`apply` 清运行标志、线路和速率，自动重连保留历史 | WAVE 启用重连，分别在定时、序列、发文件和抓包期间模拟拔出。核任务停止，5 秒后插回，旧日志仍在，可继续收发。核序列中断后无“运行中”残留。再测 FLAKY 两次失败后恢复 |
| 9.1 成功提示 `S.showToast` | 已接 | `A/events::apply` 重连成功后清错误、累加次数。`U/workbench/shell::reconnected` 显示约 2.5 秒的“端口 已自动重连”，不占焦点。关页、代次变化或再次掉线时撤销 | WAVE 模拟拔出、插入，切去其他标签编辑，核对端口提示、原页续收与草稿。实物拔出等 5 秒再插回，计时至同名口恢复，目标约 2 秒。设备改号时需重新选口 |
| 9.2 取消等待 `PortsPanel` | 已接 | `A/driver::connect` 处理取消按钮或 F5，`C/session::set_session_auto_reconnect` 处理关闭开关，覆盖等待和正在重开两种状态 | 两轮进入等待，分别点取消和关开关，插回后保持未连接。补查 1 的开关用例还核对错误清除、RX 不增、手动连接后重连次数为零。另在插回瞬间取消或关页，再并发刷新，核无重复打开或残留等待 |
| 9.3 并发与释放 `S.closeSession` | 已接 | `A/events::apply` 按页 ID、连接代次分发，日志和波形另有独立清空版本。`A/driver::handle` 关页调用 `C/session::remove_session` | `all` 各页设不同搜索、方向、冻结、草稿及会话应答，交替核对日志、速率、图和计数。打开中和已连时分别关页，另一页立即复用同口 |
| 9.3 断开后换口 `S.updateSession` | 已接 | `A/driver::handle` 和 `A/events::apply` 分开处理选口与打开。改选后标识旧数据来源，保留原会话日志和导出能力。新口打开失败时仍可导出，成功时才重置。模拟转硬件会清发送草稿、恢复硬件表单 | LOOP 发 A，手动断开后选 WAVE，未连接及占用失败时查看旧日志并导出 RX。成功打开 WAVE 后换成新记录。自动重连仍保留历史 |
| 9.3 高亮与共享边界 `S.highlightRules` | 有差异 | 旧版全局高亮改为逐页独立。各页修改开关和规则时分别更新新页及重启的默认值。已有页保持自己的配置。主题、面板布局、指令库、槽位、应答规则及序列定义共享 | A 修改规则，B 关高亮，复查两页搜索、书签、波形暂停和应答开关互不干扰。新建 C 应用 A 的最新规则和 B 的关闭状态。在 A 保存并重启，不应把开关改回去 |

**吞吐记录分三项**　高负载时同时记录端口、波特率、时长及编号连续性。持续抓包、核心历史和界面视图的数据路径不同，单看状态栏一项无法判断端到端是否完整。

| 指标 | 单位与范围 | 证据与判据 |
| --- | --- | --- |
| `lost` | 核心丢失字节，按会话 | `C/link::Output::data_at`、`C/session::pump_events`。记录丢失字节，并与已知输入或回环字节核对 |
| `skipped_batches` | 界面队列丢弃批数，本次运行所有会话累计 | `A/events::Sender::push`、`drain`。队列上限 256 批，优先保连接事件。压测输出名为 `ui_skipped`，按测试前后增量记录 |
| `expired` | 核心有界历史淘汰帧数，按会话 | `C/codec::Log::push` 超过 4096 帧后淘汰最旧帧，正常滚动也会增加。底栏宽度至少 1060 且无通知时显示累计淘汰 |

补查 1 中，五口用例等各页就绪后记录 FAST 的 `initial_rx` 和起始时刻。[soak.ps1](../tests/stress/soak.ps1) 的 `ConvertFrom-RuneSoakLine` 按 `(fast_rx - initial_rx) × 1000 / elapsed_ms` 算平均 B/s，排除预热阶段的收数。

<details>
<summary>仓库用例 · 9 项</summary>

五口并发用例默认 3 秒，通过 `SERIALIDEA_SOAK_SECONDS` 延长后才会触发第 10 秒起的周期拔插。人工积压用例与五口压测分开记录。

- 9.1 拔出后终止任务　[`unplug_stops_capture_sequence_and_timer_before_automatic_reopen`](../crates/serialidea-core/tests/session_reliability.rs)
- 9.1 拔插保留历史及拒绝旧数据　[`unplug_monitor_reconnect_preserves_log_and_rejects_stale_rx`](../crates/serialidea-core/tests/virtual_serial.rs)
- 9.2 按钮、开关和关页取消　[`cancelling_by_button_toggle_or_tab_close_never_reopens_the_port`](../crates/serialidea-core/tests/session_reliability.rs)
- 9.2 并发刷新时只发起一次重开　[`concurrent_refreshes_claim_one_reconnect_and_leave_the_other_tab_live`](../crates/serialidea-core/tests/session_reliability.rs)
- 9.2 补查 1　等待中关闭开关、恢复后手动连接　[`disabling_reconnect_clears_waiting_and_does_not_autostart_after_restore`](../tests/scripts/native.rs)
- 9.3 打开中关页及复用　[`close_during_open_allows_immediate_reuse_by_another_tab`](../crates/serialidea-core/tests/session_reliability.rs)
- 9.3 界面积压下的控制状态　[`renderer_backpressure_preserves_connections_and_latest_automation_state`](../tests/scripts/native.rs)
- 9.3 五口并发、回环和历史容量　[`five_simulators_remain_independent_and_bounded_under_load`](../tests/scripts/native.rs)
- 9.3 跨页定时、分帧、历史与线路　[`timed_send_framing_history_and_modem_lines_are_local_to_each_tab`](../tests/scripts/native.rs)

</details>

## 10　配置恢复与离线交付

| 清单与旧版入口 | 状态 | 原生实现与差异 | 复测路径与判据 |
| --- | --- | --- | --- |
| 10.1 设备设置 `S.persistFromSession` | 已接 | `A/driver::observe_device` 在切页、关页、换口前采集硬件表单。`A/preferences::DeviceDraft::settings` 对无效字段保留上次有效值。模拟口和空口跳过硬件设置更新。`A/driver::save` 会先刷新待写内容再返回输入错误 | 临时配置中改硬件页 A 的波特率、收发模式、编码、分帧、跟随、时间、自动重连和封装，切到模拟页 B 后保存重开，核 A 的有效修改仍在。另把间隔、帧头改坏并拖动分栏，Ctrl+S 应提示无效字段，其余有效值和布局仍保存 |
| 10.1 库、槽位、备份 `S.init` | 已接 | `C/settings::read_config_contents` 依次读取 SerialIDEA 和 ComTester，每处先主文件再 `.bak`。沿用 `settings.ini`（含槽位）、`commands.json`、`highlights.json`、`autoreply.json`、`sequences.json` 和 `layout.json` | 仅用合成旧配置。增改各库、含中文换行的槽位及序列顺序，退出重启比对。再试损坏主文件、有效备份、仅有旧目录及写入失败，核旧库可恢复 |
| 10.1 外观与面板 `S.scheduleLayoutSave` | 有差异 | 旧面板延迟 250 ms 写。`A/preferences::worker` 在连续改动停止 350 ms 后写，Ctrl+S 或正常退出显式刷新。`C/settings::NativePreferences` 独立写 `rune.json`，保存浅色模式、高亮总开关和封装栏展开状态。补查 1 在 `A/main::main` 创建窗口时同步 Rune 配色 | 切浅色，改四栏开关及尺寸，快速拖动后立即退出再开。停在高亮编辑侧栏时，`WorkbenchLayout::clamped` 将其保存为串口栏。两版均不恢复整组工作会话及运行中的任务 |
| 10.1 窗口还原 `src-tauri/src/lib.rs` | 待实测 | `A/main::centered_options` 按物理像素恢复仅有宽高的旧布局。完整位置传给 Rune，保留负坐标。`remember_placement` 在最小化、最大化时记录还原框，避免覆盖正常尺寸 | 独立进程读写和合成位置测试覆盖旧布局与备份恢复。另需在多屏上核对最大化、负坐标、拔副屏、跨 DPI 和居中显示。模拟模式不读写用户配置 |
| 10.2 单文件与产线 | 待实测 | 原生目标为 x64 MSVC 静态 CRT，不再需要旧版的 WebView2 安装步骤。依赖检查入口为 [imports.ps1](../tests/regression/imports.ps1) 的 `Get-RunePeImports` | 在干净、无 WebView2 的离线专用机只复制已核哈希的 EXE。核启动、中文字体及输入法，再接授权的产线设备，记驱动、协议、波特率、时长、异常和吞吐三项 |

<details>
<summary>仓库用例 · 4 项</summary>

配置用例采用隔离目录或内存数据，不能据此判定多屏窗口恢复或现场兼容性。

- 10.1 硬件表单、模拟隔离与外观保存　[`simulation_never_overwrites_existing_hardware_preferences`](../tests/scripts/native.rs)
- 10.1 库文件往返与写失败　[`library_files_round_trip_and_failed_writes_keep_the_old_model`](../crates/serialidea-app/src/library/tests.rs)
- 10.1 主文件损坏回退　[`invalid_primary_json_falls_back_to_next_candidate`](../crates/serialidea-core/src/settings.rs)
- 10.1 布局边界与未知面板　[`workbench_layout_clamps_bounds_and_unknown_panels`](../crates/serialidea-core/src/settings.rs)

</details>

## 集成回归与现场验收

[测试指南](TESTING.md)给出逐项复现命令。[测量记录](PERFORMANCE.md)按实际构建、运行方式及测量口径列出结果。实物、系统输入法、多屏和离线环境由[发布核对表](RELEASE_CHECKLIST.md)单列，未将模拟结果计作硬件验收。

<details>
<summary>补充回归用例 · 15 项</summary>

- 窗口异常后停机及返回　[`rendering_failure_stops_serial_workers_and_can_return_to_the_retained_log`](../tests/scripts/recovery.rs)
- 零命中恢复　[`restore_all_clears_direction_query_and_regex_without_thawing_or_closing_search`](../tests/scripts/inspector.rs)
- 检查器回退至可见末帧　[`inspector_tracks_visible_tail_until_selection_and_falls_back_on_filter_or_eviction`](../tests/scripts/inspector.rs)
- 停发与最后一次回显　[`timer_stop_accounts_for_the_last_inflight_echo_without_a_rate_rebound`](../crates/serialidea-core/src/session.rs)
- 清图边界　[`clearing_the_plot_does_not_replay_old_log_rows_when_toggling_or_changing_protocol`](../crates/serialidea-core/src/session.rs)
- 超宽波形与日志　[`oversized_channel_warning_survives_replay_and_clears_without_affecting_log_bytes`](../tests/scripts/quality_additions.rs)
- 重连半包与回放　[`live_and_rebuilt_plot_do_not_concatenate_partial_samples_across_reconnect`](../tests/scripts/quality_additions.rs)
- CSV 通道名转义　[`firewater_csv_keeps_embedded_delimiters_inside_their_column`](../crates/serialidea-core/src/plotter.rs)
- 多规则回环　[`delayed_echo_does_not_rearm_itself_or_chain_to_a_second_rule`](../crates/serialidea-core/src/automation.rs)
- 删除后拒绝过期计数　[`queued_hits_never_restore_deleted_rule_counters`](../tests/scripts/quality_additions.rs)
- 后台重连提示　[`background_reconnect_is_announced_without_changing_the_active_tab_or_draft`](../tests/scripts/quality_additions.rs)
- 切换端口仍可导出　[`choosing_a_device_preserves_exportable_history_until_a_successful_open`](../tests/scripts/quality_additions.rs)
- 新标签的默认高亮　[`new_tabs_inherit_only_the_last_successful_edit_of_each_setting`](../tests/scripts/highlight_tabs.rs)
- 配置迁移及重启　[`normal_exit_migrates_and_restores_preferences`](../tests/scripts/relaunch.rs)
- 位置与旧版尺寸　[`placement_restores_unpositioned_layout_and_preserves_normal_bounds_when_minimized`](../tests/scripts/relaunch.rs)

</details>

| 验证层次 | 最终需要记录的内容 | 结果 |
| --- | --- | --- |
| 静态核对与模拟 | 候选提交、命令、选用的测试函数、模拟口、时长、通过与失败项、三项吞吐指标 | 待填 |
| Windows 实窗 | 系统版本、DPI、首帧、标题栏、输入法和实键、最小化计时、系统对话框、剪贴板、重启恢复。可参照[窗口回归](WINDOWS_TESTS.md)和 [desktop.ps1](../tests/regression/desktop.ps1) 的 `Exercise`、`Tabs` 在隔离桌面检查尺寸和五口切页，另需目视及实键确认 | 待填 |
| 专用硬件 | 适配器和驱动、线路能力、波特率、占用、快速重开、物理拔插与取消、文件中断、真实协议和错误复现步骤 | 待填 |
| 离线交付 | EXE 哈希、依赖检查、离线机环境、连续运行时长及遗留问题处置 | 待填 |
