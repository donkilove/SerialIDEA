# Launch a verified copy on an isolated bus. Requires a Windows desktop.
[CmdletBinding()]
param(
    [ValidateSet("all","wave","fast","at","loop","float","idle","modbus","gbk","noise","burst","long","flaky","replay")][string]$Mode = "all",
    [ValidateRange(3,86400)][int]$Seconds = 15,
    [string]$ExePath
)
$ErrorActionPreference = 'Stop'
if (!$PSBoundParameters.ContainsKey('ExePath')) {
    $ExePath = Join-Path $PSScriptRoot '../target/portable/serialidea-rune.exe'
}
. (Join-Path $PSScriptRoot '../tests/stress/process.ps1')
. (Join-Path $PSScriptRoot 'rune-build-info.ps1')
$exe = Get-Item -LiteralPath $ExePath
$run = New-RuneRunDirectory "window-$Mode"
$copy = Join-Path $run 'bin/serialidea-rune.exe'
$out = Join-Path $run 'samples.csv'
$modules = Join-Path $run 'modules.txt'
$isolated = Get-RuneIsolatedEnvironment $run
$child = $first = $last = $null
$report = [ordered]@{
    Status = 'Interrupted'
    Error = $null
    Mode = $Mode
    Directory = $run
    Sha256 = (Get-FileHash -Algorithm SHA256 -LiteralPath $exe.FullName).Hash
    BuildRevision = 'unknown'
    StartedUtc = $null
    RequestedSeconds = $Seconds
    WindowDetectedMs = $null
    ExitCode = $null
    LogicalProcessors = [Environment]::ProcessorCount
    MeanHostCpuPercent = $null
    FirstWorkingSetMiB = $null
    LastWorkingSetMiB = $null
    PeakSampledWorkingSetMiB = 0.0
    PeakSampledPrivateMiB = 0.0
    SampleCount = 0
    Samples = $out
    Modules = $modules
}
try {
    $report.BuildRevision = Get-RuneBuildRevision (Join-Path $exe.DirectoryName 'build.json') $report.Sha256
    Copy-Item -LiteralPath $exe.FullName -Destination $copy
    if ((Get-FileHash -Algorithm SHA256 -LiteralPath $copy).Hash -ne $report.Sha256) {
        throw 'EXE changed while being copied'
    }
    $watch = [Diagnostics.Stopwatch]::StartNew()
    $report.StartedUtc = [datetime]::UtcNow.ToString('o')
    $child = Start-RuneProcess $copy "--simulate=$Mode" (Split-Path -Parent $copy) $isolated (Join-Path $run 'window')
    $process = $child.Process
    do {
        if ($process.WaitForExit(50)) { throw "Unexpected exit $($process.ExitCode)" }
        $process.Refresh()
        if ($watch.Elapsed.TotalSeconds -gt 15) { throw 'Timed out waiting for main window' }
    } until ($process.MainWindowHandle -ne 0)
    $report.WindowDetectedMs = $watch.ElapsedMilliseconds
    $expected = if ($Mode -in 'all','idle') { 'WAVE' } else { $Mode }
    for ($i = 0; $i -lt $Seconds; $i++) {
        if ($process.WaitForExit(1000)) { throw "Unexpected exit $($process.ExitCode)" }
        $process.Refresh()
        if (!$process.Responding) { throw 'Native window stopped responding' }
        if ($process.MainWindowTitle -notlike "*SIM:$expected*") {
            throw "Unexpected active simulator: $($process.MainWindowTitle)"
        }
        $last = [pscustomobject]@{
            Seconds = [math]::Round($watch.Elapsed.TotalSeconds, 3)
            WorkingSetMiB = [math]::Round($process.WorkingSet64 / 1MB, 2)
            PrivateMiB = [math]::Round($process.PrivateMemorySize64 / 1MB, 2)
            CpuSeconds = $process.TotalProcessorTime.TotalSeconds
            Threads = $process.Threads.Count
            Handles = $process.HandleCount
        }
        if (!$first) { $first = $last }
        $last | Export-Csv -LiteralPath $out -Append @runeCsvOptions
        $report.SampleCount++
        $report.FirstWorkingSetMiB = $first.WorkingSetMiB
        $report.LastWorkingSetMiB = $last.WorkingSetMiB
        $report.PeakSampledWorkingSetMiB = [math]::Max($last.WorkingSetMiB, $report.PeakSampledWorkingSetMiB)
        $report.PeakSampledPrivateMiB = [math]::Max($last.PrivateMiB, $report.PeakSampledPrivateMiB)
    }
    $libraries = @($process.Modules | ForEach-Object { $_.ModuleName } | Sort-Object -Unique)
    if (!$libraries.Count) { throw 'No modules enumerated. Use a 64-bit PowerShell session.' }
    $libraries | Set-Content -LiteralPath $modules -Encoding UTF8
    $unexpected = $libraries -match '^(WebView2Loader|msedgewebview2|libcef|vcruntime140(_1)?|msvcp140(_[0-9]+)?)\.dll$'
    if ($unexpected) { throw "Unexpected runtime modules $unexpected" }
    if (!$process.CloseMainWindow() -or !$process.WaitForExit(8000)) {
        throw 'Native test window could not close normally'
    }
    $report.ExitCode = $process.ExitCode
    if ($report.ExitCode) { throw "Application exited with code $($report.ExitCode)" }
    Assert-RuneProfileUntouched $isolated.APPDATA
    $elapsed = $last.Seconds - $first.Seconds
    $cpu = 100 * ($last.CpuSeconds - $first.CpuSeconds) / ($elapsed * $report.LogicalProcessors)
    $report.MeanHostCpuPercent = [math]::Round($cpu, 3)
    # Preserve legacy paths as the most recent successful run for this mode.
    $artifacts = Split-Path -Parent $run
    Copy-Item -LiteralPath $out -Destination (Join-Path $artifacts "window-$Mode.csv") -Force
    Copy-Item -LiteralPath $modules -Destination (Join-Path $artifacts "window-$Mode-modules.txt") -Force
    $report.Status = 'Passed'
} catch {
    $report.Status = 'Failed'
    $report.Error = $_.Exception.Message
    throw
} finally {
    try {
        Stop-RuneProcess $child
        if ([IO.File]::Exists($copy)) { Remove-Item -LiteralPath $copy -Force }
    } finally {
        $report.EndedUtc = [datetime]::UtcNow.ToString('o')
        Write-RuneJson (Join-Path $run 'summary.json') $report
    }
}
[pscustomobject]$report
