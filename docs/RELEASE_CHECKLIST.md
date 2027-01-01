# Windows 原生版发布核对表

这份清单用于判断某个候选包能否交付。保留[旧版功能清单](ACCEPTANCE_CHECKLIST.md)用于现场对照，逐项复测方法见[功能矩阵](FEATURE_MATRIX.md)。历史测量见[测量记录](PERFORMANCE.md)，正式附件及其校验文件见 [GitHub Releases](https://github.com/donkilove/SerialIDEA/releases)。

## 一　源码和构建

1. 使用已经合入 `main` 且包含旧版基线 `V0.0.4` 的干净提交。核对根 `Cargo.toml` 中的原生版本号、变更日志和下载链接。构建期间不要修改源码。保留 `src/` 和 `src-tauri/` 供旧版回归。
2. 在 64 位 PowerShell 下运行下列命令。若仅安装 Windows PowerShell 5.1，将示例中的 `pwsh` 改为 `powershell.exe`。需要 Windows SDK、MSVC x64 和仓库锁定的 Rust 工具链。涉及旧前端或共享核心时，另行安装 npm 依赖并运行 `scripts/check.ps1` 验证旧版。
3. 使用 `scripts/release-rune.ps1` 完整构建。脚本检查原生依赖、格式、严格 Clippy、Rust 测试、Rune 脚本、QA 自检、PE 导入、启动与私有桌面。若任一检查失败，先保留报告，再修复并完整重跑。

```powershell
git status --short --branch
git merge-base --is-ancestor V0.0.4 HEAD
if ($LASTEXITCODE) { throw 'Unexpected base' }
.\scripts\check-commits.ps1
$native = cargo metadata --locked --no-deps --format-version 1 | ConvertFrom-Json
if ($LASTEXITCODE) { throw 'Cannot read workspace version' }
$version = ($native.packages | Where-Object name -eq 'serialidea-app').version
if (!$version) { throw 'Missing application version' }
$env:CARGO_BUILD_JOBS = '1'
.\scripts\release-rune.ps1
```

## 二　确认拿到的是刚刚验证的文件

```powershell
$folder = '.\target\portable'
$exe = Join-Path $folder 'serialidea-rune.exe'
$release = Get-Content (Join-Path $folder 'release.json') -Encoding UTF8 -Raw | ConvertFrom-Json
$build = Get-Content (Join-Path $folder 'build.json') -Encoding UTF8 -Raw | ConvertFrom-Json
$sha = (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash
$line = (Get-Content (Join-Path $folder 'SHA256SUMS.txt') -Raw).Trim()
if ($line -ne "$sha  serialidea-rune.exe" -or $sha -ne $build.Sha256 -or $sha -ne $release.Sha256 -or
    $build.Bytes -ne (Get-Item -LiteralPath $exe).Length -or $release.Bytes -ne $build.Bytes) {
    throw 'Binary digest or size mismatch'
}
if (!$release.CheckedBuildSource -or !$release.FullSuiteDuringCheck -or !$release.BuiltDuringCheck -or
    $release.BuildRevision -ne $build.Revision -or $release.WorkspaceRevision -ne $build.Revision -or
    $release.Dependencies -ne 'Passed' -or $release.Startup -ne 'Passed' -or $release.Desktop -ne 'Passed') {
    throw 'Incomplete release provenance or checks'
}
$release | Select-Object Product, Version, BuildRevision, Sha256, Bytes, Dumpbin, MedianF5Ms
```

- `build.json` 绑定构建提交和 EXE 哈希。`release.json` 还记录验证时的工作树、完整检查状态及对应报告的目录名。`-UseExistingBuild` 和 `-SkipChecks` 可缩短开发复测，正式记录需重新完整构建。
- 核对应用图标、版本、两份许可资源、静态 CRT 和系统 DLL 依赖。检查 `dumpbin` 一致性。只需复制 EXE 运行，另外三个文件供维护者核验。
- 发布时使用 `BuildRevision` 标识对应源码。若之后只提交验证记录，仓库最新提交会前进，可用 `git diff <构建提交>..HEAD -- Cargo.toml Cargo.lock crates scripts tests` 检查是否还包含产品或测试变化。
- 哈希用于对照本地文件。交付前按使用方要求另行完成代码签名和可信分发。签名会改变文件字节，签名后需复核依赖和启动，并重新生成对应的发布哈希。

## 三　功能与性能

| 范围 | 核对事项 |
| --- | --- |
| 原生工作台 | 小窗口、深浅主题、缩放、多标签、快捷键、分隔条、虚拟终端、长帧、发送器、波形、指令库、自动应答、产测 |
| 串口模拟 | 12 种模拟口与自定义抓包回放，FAST 连续编号、LOOP 字节一致、AT 命中、WAVE 重连、FLOAT 波形 |
| 稳定性 | 1,000 轮拔插和 8 小时五口压测，核对完整时长、清零、切页、丢失字节、跳过批次、正常历史淘汰和资源趋势 |
| 真实窗口 | 便携 EXE 的独立运行、F5 响应、还原和关窗，实际系统文件框的载入、取消、发送及 RX 导出，开发版最小化期间定时收发和停发 |
| 数据与配置 | 旧配置迁移、无效输入、备份恢复和正常退出重启。用隔离配置验证，保留用户原文件 |
| 资源目标 | 单文件大小据实记录，窗口交互 500 ms 内，空闲峰值工作集 60 MiB、五口 120 MiB，空闲 CPU 低于整机的 1%。记录实际环境和超出项。窗口句柄出现或成功响应 F5 不能代替目视首帧 |

[测试指南](TESTING.md)列出命令。用例失败、时长不足、强制结束、跳过或未测均应在记录中单列。

## 四　需要目标环境的验收

- 在授权的专用设备上检查 USB 枚举、占用、立即重开、线路和硬件流控、物理拔插、取消等待、文件中断、协议实收与长时间连续通信。确认线缆和负载允许发送测试帧。
- 在目标系统仅复制 EXE，断网验证启动和文件对话框，检查中文字体、系统输入法候选窗、快捷键和焦点。按投放环境补测 LTSC、远程桌面、多显示器、不同 DPI 和拔除副屏。
- 用现场数据确认日志的保存策略。内存记录只有最近 4,096 帧。需要全量 RX 时在开始前开启持续抓包，并检查磁盘可用空间。
- 回退使用保留的旧版程序及已备份的配置。同一配置目录避免同时运行两个版本。发布核对不会自动合并分支、创建远端发布或触碰真实设备。

## 五　准备 GitHub 发布附件

完成前面的检查后，在同一个 PowerShell 会话内运行。沿用第 1 节读取的原生版本和第 2 节核对过的清单、文件路径及哈希。输出到单独的版本目录，保留本地构建记录。

```powershell
$info = (Get-Item -LiteralPath $exe).VersionInfo
if ($release.Version -ne $version -or $info.FileVersion -ne $version -or
    $info.ProductVersion -ne $version -or $release.BuildRevision -ne (git rev-parse HEAD)) {
    throw 'Version or source revision mismatch'
}
$tag = "V$version"
$dist = New-Item -ItemType Directory -Path ".\target\releases\$tag" -ErrorAction Stop
$name = "SerialIDEA-$tag-win-x64.exe"
$asset = Join-Path $dist.FullName $name
Copy-Item -LiteralPath $exe -Destination $asset -ErrorAction Stop
if ((Get-FileHash -LiteralPath $asset -Algorithm SHA256).Hash -ne $sha) {
    throw 'Release copy does not match the verified executable'
}
$checksum = Join-Path $dist.FullName 'SHA256SUMS.txt'
"$($sha.ToLowerInvariant())  $name" | Set-Content -Encoding ascii -LiteralPath $checksum
```

发布标签使用大写 `V` 加原生版本号，指向 `release.json` 中的 `BuildRevision`。保留此前的发布与标签。将版本目录中的 EXE 和 `SHA256SUMS.txt` 作为附件，说明运行环境、升级与回退、实测结果和未验证范围。发布后核对远端标签指向、附件名称、大小和 SHA-256。
