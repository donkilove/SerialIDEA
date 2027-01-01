# Launch only our portable binary, on an isolated bus. Requires a Windows desktop.
param(
    [ValidateSet("all","wave","fast","at","loop","float","idle","modbus","gbk","noise","burst","long","flaky","replay")][string]$Mode = "all",
    [ValidateRange(3,86400)][int]$Seconds = 15
)
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$exe = Get-Item -LiteralPath (Join-Path $root "target/portable/serialidea-rune.exe")
$artifacts = New-Item -ItemType Directory -Path (Join-Path $root "target/rune-qa") -Force
$sandbox = Join-Path $artifacts.FullName ("smoke-" + [guid]::NewGuid().ToString("N"))
$previousRoaming = $env:APPDATA
$previousLocal = $env:LOCALAPPDATA
$watch = [Diagnostics.Stopwatch]::StartNew()
try {
    $env:APPDATA = $sandbox
    $env:LOCALAPPDATA = $sandbox
    $process = Start-Process -FilePath $exe.FullName -ArgumentList "--simulate=$Mode" -WindowStyle Hidden -PassThru
} finally {
    $env:APPDATA = $previousRoaming
    $env:LOCALAPPDATA = $previousLocal
}
try {
    do {
        if ($process.WaitForExit(50)) { throw "Unexpected exit $($process.ExitCode)" }
        $process.Refresh()
        if ($watch.Elapsed.TotalSeconds -gt 15) { throw "Timed out waiting for main window" }
    } until ($process.MainWindowHandle -ne 0)
    $windowMs = $watch.ElapsedMilliseconds
    $samples = for ($i = 0; $i -lt $Seconds; $i++) {
        if ($process.WaitForExit(1000)) { throw "Unexpected exit $($process.ExitCode)" }
        $process.Refresh()
        if (!$process.Responding) { throw "Native window stopped responding" }
        [pscustomobject]@{
            Seconds = [math]::Round($watch.Elapsed.TotalSeconds, 3)
            WorkingSetMiB = [math]::Round($process.WorkingSet64 / 1MB, 2)
            PrivateMiB = [math]::Round($process.PrivateMemorySize64 / 1MB, 2)
            CpuSeconds = $process.TotalProcessorTime.TotalSeconds
            Threads = $process.Threads.Count
        }
    }
    $out = Join-Path $artifacts.FullName "window-$Mode.csv"
    $csvOptions = @{}
    if ($PSVersionTable.PSVersion.Major -lt 6) { $csvOptions.NoTypeInformation = $true }
    $samples | Export-Csv -LiteralPath $out -Encoding UTF8 @csvOptions
    $libraries = $process.Modules | ForEach-Object { $_.ModuleName } | Sort-Object -Unique
    $libraries | Set-Content -LiteralPath (Join-Path $artifacts.FullName "window-$Mode-modules.txt") -Encoding UTF8
    $unexpected = $libraries -match "^(WebView2Loader|msedgewebview2|libcef|vcruntime140(_1)?)\.dll$"
    if ($unexpected) { throw "Unexpected runtime modules $unexpected" }
} finally {
    if (!$process.HasExited) {
        if (!$process.CloseMainWindow() -or !$process.WaitForExit(8000)) {
            if (!$process.HasExited) { $process.Kill(); $process.WaitForExit() }
            throw "Native test window could not close normally"
        }
    }
}
if ($process.ExitCode -ne 0) { throw "Application exited with code $($process.ExitCode)" }
if (Test-Path -LiteralPath (Join-Path $sandbox "SerialIDEA")) { throw "Simulation wrote a profile" }
$elapsed = $samples[-1].Seconds - $samples[0].Seconds
$cpu = 100 * ($samples[-1].CpuSeconds - $samples[0].CpuSeconds) / ($elapsed * [Environment]::ProcessorCount)
[pscustomobject]@{
    Mode = $Mode
    WindowDetectedMs = $windowMs
    ExitCode = $process.ExitCode
    MeanHostCpuPercent = [math]::Round($cpu,2)
    FirstWorkingSetMiB = $samples[0].WorkingSetMiB
    LastWorkingSetMiB = $samples[-1].WorkingSetMiB
    PeakSampledWorkingSetMiB = ($samples | Measure-Object -Property WorkingSetMiB -Maximum).Maximum
    Samples = $out
}
