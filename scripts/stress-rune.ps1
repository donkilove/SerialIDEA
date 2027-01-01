#Requires -Version 5.1
# One isolated headless test. Example: .\scripts\stress-rune.ps1 -Seconds 15 -SampleSeconds 1
[CmdletBinding()]
param(
    [Alias('SoakSeconds')][ValidateRange(3,86400)][int]$Seconds = 28800,
    [Alias('ExePath')][string]$TestExe,
    [switch]$Optimized,
    [ValidateRange(1,300)][int]$SampleSeconds = 5,
    [ValidateRange(1,3600)][int]$GraceSeconds = 120,
    [switch]$KeepExe
)
$ErrorActionPreference = 'Stop'
if ($Optimized -and $TestExe) { throw '-Optimized builds a new test binary. Omit -TestExe to use it.' }
$root = Split-Path -Parent $PSScriptRoot
. (Join-Path $root 'tests/stress/process.ps1')
. (Join-Path $root 'tests/stress/soak.ps1')
. (Join-Path $PSScriptRoot 'rune-build-info.ps1')

$caseName = 'tests::five_simulators_remain_independent_and_bounded_under_load'
$run = New-RuneRunDirectory 'stress'
$stopFile = Join-Path $run 'STOP'
$copy = Join-Path $run 'bin/soak.exe'
$prefix = Join-Path $run 'test'
$resourceCsv = Join-Path $run 'resources.csv'
$throughputCsv = Join-Path $run 'throughput.csv'
$child = $reader = $previous = $null
$metrics = New-RuneSoakMetrics
$summary = [ordered]@{
    Status = 'Interrupted'
    Error = $null
    Directory = $run
    Case = $caseName
    RequestedSeconds = $Seconds
    TestBuild = if ($TestExe) { 'external' } elseif ($Optimized) { 'cargo-test-opt2' } else { 'cargo-test' }
    SourceRevision = 'unknown'
    TestSha256 = $null
    StartedUtc = $null
    ProcessId = $null
    ExitCode = $null
    LogicalProcessors = [Environment]::ProcessorCount
    ResourceSamples = 0
    FirstSample = $null
    LastSample = $null
    PeakSampledWorkingSetBytes = 0L
    PeakSampledPrivateBytes = 0L
    PeakSampledThreads = 0
    MeanHostCpuPercent = $null
    Metrics = $metrics
}
Write-Host "To cancel this run, press Ctrl+C or create $stopFile"
try {
    if (!$TestExe) {
        $revision = Get-SerialIdeaRevision $root
        $cargo = (Get-Command cargo.exe -CommandType Application | Select-Object -First 1).Source
        $buildEnv = @{ CARGO_BUILD_JOBS = '1'; CARGO_TARGET_DIR = (Join-Path $root 'target') }
        if ($Optimized) {
            # Keep the devtools window and the ordinary test profile reusable.
            $buildEnv.CARGO_TARGET_DIR = Join-Path $root 'target/soak-opt'
            $buildEnv.CARGO_PROFILE_TEST_OPT_LEVEL = '2'
            $buildEnv.CARGO_PROFILE_TEST_DEBUG = '0'
        }
        $argsBuild = 'test --offline --locked -p serialidea-app --bin serialidea-rune --no-run --message-format=json-render-diagnostics'
        $build = Join-Path $run 'cargo'
        Write-Host "Building test binary. See $build.stderr.log"
        $child = Start-RuneProcess $cargo $argsBuild $root $buildEnv $build
        while (!$child.Process.WaitForExit(500)) {
            if ([IO.File]::Exists($stopFile)) { throw 'Stopped during build' }
        }
        if ($child.Process.ExitCode -ne 0) { throw "Cargo failed ($($child.Process.ExitCode)). See $build.stderr.log" }
        Stop-RuneProcess $child
        $child = $null
        $TestExe = Get-RuneTestArtifact "$build.stdout.log"
        if ($revision -eq (Get-SerialIdeaRevision $root)) { $summary.SourceRevision = $revision }
    }

    Copy-Item -LiteralPath $TestExe -Destination $copy
    Assert-RuneTestBinary $copy $caseName
    $summary.TestSha256 = (Get-FileHash -LiteralPath $copy -Algorithm SHA256).Hash
    $isolated = Get-RuneIsolatedEnvironment $run
    $isolated.SERIALIDEA_SOAK_SECONDS = [string]$Seconds
    if ([IO.File]::Exists($stopFile)) { throw 'Stopped before test' }
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $summary.StartedUtc = [datetime]::UtcNow.ToString('o')
    $testArgs = "--exact $caseName --test-threads=1 --nocapture --color never"
    $child = Start-RuneProcess $copy $testArgs (Split-Path -Parent $copy) $isolated $prefix
    $proc = $child.Process
    $summary.ProcessId = $proc.Id
    Write-Host "Running $caseName for $Seconds seconds (PID $($proc.Id))"
    $stream = [IO.File]::Open("$prefix.stderr.log", 'Open', 'Read', 'ReadWrite')
    $reader = [IO.StreamReader]::new($stream, [Text.Encoding]::UTF8)
    $next = 0
    while (!$proc.HasExited) {
        if ([IO.File]::Exists($stopFile)) { throw 'Stopped by STOP file' }
        if ($clock.Elapsed.TotalSeconds -gt $Seconds + $GraceSeconds) { throw 'Soak test exceeded its deadline' }
        Read-RuneSoakUpdates $reader $metrics $throughputCsv
        if ($clock.Elapsed.TotalSeconds -ge $next) {
            try {
                $sample = Get-RuneProcessSample $proc $clock $previous
            } catch {
                if ($proc.HasExited) { break }
                throw
            }
            $sample | Export-Csv -LiteralPath $resourceCsv -Append @runeCsvOptions
            if (!$previous) { $summary.FirstSample = $sample }
            $previous = $sample
            $summary.LastSample = $sample
            $summary.ResourceSamples++
            $summary.PeakSampledWorkingSetBytes = [math]::Max($summary.PeakSampledWorkingSetBytes, $sample.WorkingSetBytes)
            $summary.PeakSampledPrivateBytes = [math]::Max($summary.PeakSampledPrivateBytes, $sample.PrivateBytes)
            $summary.PeakSampledThreads = [math]::Max($summary.PeakSampledThreads, $sample.Threads)
            $next = $sample.ElapsedSeconds + $SampleSeconds
        }
        [void]$proc.WaitForExit(250)
    }
    $summary.ExitCode = $proc.ExitCode
    Stop-RuneProcess $child
    $child = $null
    Read-RuneSoakUpdates $reader $metrics $throughputCsv -End
    if ($summary.ExitCode -ne 0) { throw "Soak test failed ($($summary.ExitCode)). See $prefix.stderr.log" }
    Assert-RuneSoakResult $metrics "$prefix.stdout.log" $Seconds
    Assert-RuneProfileUntouched $isolated.APPDATA
    $summary.Status = 'Passed'
} catch {
    $summary.Status = if ([IO.File]::Exists($stopFile)) { 'Stopped' } else { 'Failed' }
    $summary.Error = $_.Exception.Message
    throw
} finally {
    try {
        Stop-RuneProcess $child
        # A killed process may have left a partial line. Keep it only in the raw log.
        if ($reader -and $child) { Read-RuneSoakUpdates $reader $metrics $throughputCsv }
    } finally {
        if ($reader) { $reader.Dispose() }
        [void]$metrics.Remove('Fragment')
        if ($summary.ResourceSamples -ge 2) {
            $delta = $previous.ElapsedSeconds - $summary.FirstSample.ElapsedSeconds
            $cpu = $previous.CpuSeconds - $summary.FirstSample.CpuSeconds
            $summary.MeanHostCpuPercent = [math]::Round(100 * $cpu / $delta / $summary.LogicalProcessors, 3)
        }
        $summary.EndedUtc = [datetime]::UtcNow.ToString('o')
        Write-RuneJson (Join-Path $run 'summary.json') $summary
        if (!$KeepExe -and [IO.File]::Exists($copy)) { Remove-Item -LiteralPath $copy -Force }
    }
}
[pscustomobject]$summary
