# Windows 原生文件对话框回归

在仓库根目录用 64 位 Windows PowerShell 5.1 或 pwsh 运行。默认读取本工作树的 `target\debug\serialidea-rune.exe`，可用 `-ExePath` 指定另一份可信的本地 SerialIDEA EXE。脚本不构建应用。只有显式选择 `-Check Dialogs` 才加载 [dialogs.cs](dialogs.cs)。

~~~powershell
powershell.exe -NoProfile -File .\tests\regression\desktop.ps1 -Check Dialogs
pwsh -NoProfile -File .\tests\regression\desktop.ps1 -Check Dialogs
~~~

## 执行和判定

[desktop.ps1](desktop.ps1) 在不切换到前台的私有 Win32 桌面上启动一个 `--simulate=loop` 副本。Rune 开启 `--inspect-socket` 会虚拟化文件选择，所以本项不传该参数。每次均核对原进程、主窗口、所属 `#32770` 对话框和标题，向唯一的文件名编辑框写入并回读本轮绝对路径，再点击确认或取消按钮。主窗口须恢复响应。

| 步骤 | 预期结果 |
| --- | --- |
| Open | 打开 1,292 字节的无 BOM、多行 UTF-8 中文文件，点击发送，默认附加 CRLF |
| OpenCancel | 填入另一份有效文件的路径后取消，再次发送应保留原草稿 |
| SendBinary | 通过“发送二进制文件”追加 `00 80 FF 55 AA 00 0D 0A`，末尾 LF 使模拟器按行出帧 |
| SaveCancel | 在“保存 RX 原始字节”框填入新路径后取消，专用导出目录须为空 |
| Save | 确认保存到另一个新路径。程序正常退出后目录内仅有目标 BIN。逐字节比对两份“中文文件 + CRLF”和末尾 8 字节，共 2,596 字节 |

每轮结果位于 `target\rune-qa\dialogs-日期时间-随机串\`。成功时 `summary.json` 中 `Status` 为 `Passed`，`Dialogs.Windows` 记录 5 次窗口操作，`Dialogs.SaveCancelEmpty` 和 `Dialogs.Verified` 均为真。此夹具对应的 `Dialogs.RxSha256` 为 `F381F87F86F80D9F56DBBD5C52CC9DF44E080E7B25BD8C334DA4254AA42EE38F`。

`desktop.csv` 记录窗口状态，`bin\` 下保留输入夹具和 `export\回环 数据.bin`。失败抛出终止错误，检查 `Error`、`Runs[0].Step` 和 `Runs[0].Forced`。

## 隔离与限制

- 使用独立的配置和临时目录、受限子进程令牌，仅为本轮目录增加 Restricted Code 权限。需要支持 Windows ACL 的文件系统和可创建私有桌面的会话。隔离失败即报错。脚本不切换桌面、不抓屏、不使用全局输入或剪贴板。
- 系统默认位置可能无法访问。仅对该文件框直接拥有的“位置不可用”或“Location is not available”提示发送关闭请求，次数见 `Dialogs.LocationWarnings`。其他提示不自动确认。
- Rune 控件按默认 1280 × 800 逻辑像素布局和实测 DPI 定位。布局、系统语言或文件名控件编号变化时先核对 `ExerciseDialogs` 和 `Choose`。本项通过实际回环字节验证[验收清单](../../docs/ACCEPTANCE_CHECKLIST.md) 6.1 和 6.4 的 RX 原始导出路径，未核对字体显示、真实硬件或 TXT 编码。
