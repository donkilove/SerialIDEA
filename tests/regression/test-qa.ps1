#Requires -Version 5.1
# Deterministic runner checks. No Rust build, desktop, Pester or real ports.
param([string]$TestExe)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
. (Join-Path $PSScriptRoot '../stress/process.ps1')
. (Join-Path $PSScriptRoot '../stress/soak.ps1')
. (Join-Path $PSScriptRoot 'imports.ps1')
. (Join-Path $PSScriptRoot 'scene-geometry.ps1')
. (Join-Path $PSScriptRoot '../../scripts/rune-build-info.ps1')

function Assert-RuneRejection([scriptblock]$Action, [string]$Pattern) {
    try { & $Action } catch {
        if ($_.Exception.Message -match $Pattern) { return }
        throw
    }
    throw "Expected rejection: $Pattern"
}

$run = New-RuneRunDirectory 'selftest'
# A scrolled row can sit behind the toolbar in layout coordinates. Only the
# part inside the scroll port should participate in button overlap checks.
$bar = [pscustomobject]@{
    key='bar'; path='root/bar'; rect=@(5,0,25,24); role='button'
    opacity=1; layerOpacity=1; inert=$false; focusable=$true
}
$viewport = [pscustomobject]@{ path='root/log'; role='group'; rect=@(0,25,100,50); clips=$true }
$row = $bar.PSObject.Copy()
$row.path = 'root/log/row'
$row.key = 'row'
$row.rect = @(5,10,25,24)
$tree = [pscustomobject]@{ viewport=@(100,80); elements=@($bar,$viewport,$row) }
Assert-RuneSceneButtons $tree 'clip'
$row.path = 'root/log-2/row'
Assert-RuneRejection { Assert-RuneSceneButtons $tree 'overlap' } 'overlapping buttons'
$row.rect = @(5,40,25,24)
$row.key = 'bar'
Assert-RuneRejection { Assert-RuneSceneButtons $tree 'duplicate' } 'duplicate visible button'
$row.key = 'row'
$row.rect = @(85,40,25,24)
Assert-RuneRejection { Assert-RuneSceneButtons $tree 'overflow' } 'outside viewport'
$row.rect = @(5,40,0,24)
Assert-RuneRejection { Assert-RuneSceneButtons $tree 'size' } 'small hit area'
$row.inert = $true
Assert-RuneSceneButtons $tree 'inert'

Assert-RuneRejection {
    & (Join-Path $PSScriptRoot '../../scripts/stress-rune.ps1') -TestExe 'unused.exe' -Optimized
} 'Omit -TestExe'
$build = Join-Path $run 'build.json'
$hash = 'a' * 64
$revision = 'c' * 40
if ((Get-RuneBuildRevision $build $hash) -ne 'unknown') { throw 'Untracked binary received a revision' }
Write-RuneJson $build @{ Sha256 = $hash; Revision = $revision }
if ((Get-RuneBuildRevision $build $hash) -ne $revision) { throw 'Incorrect build metadata' }
if ((Get-RuneBuildRevision $build ('b' * 64)) -ne 'unknown') { throw 'Mismatched binary received a revision' }
[IO.File]::WriteAllText($build, '{')
if ((Get-RuneBuildRevision $build $hash) -ne 'unknown') { throw 'Bad build metadata accepted' }
$cargo = Join-Path $run 'cargo.jsonl'
$artifact = '{"reason":"compiler-artifact","profile":{"test":true},"target":{"kind":["bin"],"name":"serialidea-rune"},"executable":"test path.exe"}'
[IO.File]::WriteAllLines($cargo, [string[]]@(
    $artifact.Replace('true','false'),
    $artifact.Replace('serialidea-rune','different'),
    $artifact.Replace('bin','example'),
    $artifact
))
if ((Get-RuneTestArtifact $cargo) -ne 'test path.exe') { throw 'Wrong Cargo target' }
[IO.File]::AppendAllText($cargo, $artifact)
Assert-RuneRejection { Get-RuneTestArtifact $cargo } 'found 2'
Assert-RuneRejection { Assert-RuneTestBinary $cargo 'tests::missing' } 'Missing libtest'

$metrics = New-RuneSoakMetrics
$csv = Join-Path $run 'throughput.csv'
$stdout = Join-Path $run 'stdout.log'
[IO.File]::WriteAllText($stdout, 'test result: ok. 1 passed; 0 failed; 0 ignored')
function Send-RuneFragment([string]$Text, [switch]$End) {
    $reader = [IO.StringReader]::new($Text)
    try { Read-RuneSoakUpdates $reader $metrics $csv -End:$End }
    finally { $reader.Dispose() }
}

# Simulate a partial pipe write, CRLF, the old format and >32-bit counters.
Send-RuneFragment 't=10s frames=500 switches=25 fast_rx=921600 rate=92163 lost=0 exp'
if (Test-Path -LiteralPath $csv) { throw 'A partial record was published' }
Send-RuneFragment ('ired=19000 hits=10 hotplugs=1' + [char]13 + [char]10)
if ($metrics.Rows -ne 1 -or $null -ne $metrics.Latest.UiSkippedBatches -or !(Test-Path -LiteralPath $csv)) {
    throw 'Legacy record not available live, or unknown UI count reported as zero'
}
$final = 'completed 50000s frames=3000000 switches=125000 fast_rx=4608000000 min_sampled_rate=Some(90900) lost=0 expired=115195904 hotplugs=2500 ui_skipped=0 validated_frames=115200000'
Send-RuneFragment $final -End
Assert-RuneSoakResult $metrics $stdout 50000
$rows = @(Import-Csv -LiteralPath $csv -Encoding UTF8)
if ($rows.Count -ne 2 -or $rows[1].FastMeanBytesPerSecond -ne '92160' -or
    $metrics.Latest.FastMinSampledBytesPerSecond -ne 90900 -or $metrics.Latest.ValidatedFrames -ne 115200000 -or
    $metrics.Latest.UiSkippedBatches -ne 0 -or $metrics.LastAtReplyHits -ne 10) {
    throw 'Incorrect throughput, validation or queue counts'
}
Assert-RuneRejection { Assert-RuneSoakResult $metrics $stdout 3 } 'mismatched'
Assert-RuneRejection { ConvertFrom-RuneSoakLine 'completed 5s fast_rx=400000' } 'Malformed'
Assert-RuneRejection { ConvertFrom-RuneSoakLine $final.Replace('ui_skipped=0','ui_skipped=?') } 'Invalid ui_skipped'
$measured = ConvertFrom-RuneSoakLine "$final initial_rx=10000 elapsed_ms=50000100"
if ($measured.FastMeasuredBytes -ne 4607990000L -or $measured.FastMeanBytesPerSecond -ne 92159.62) {
    throw 'Startup traffic or teardown time is counted incorrectly'
}
Assert-RuneRejection { ConvertFrom-RuneSoakLine "$final initial_rx=9000000000 elapsed_ms=50000000" } 'Invalid measurement window'
Assert-RuneRejection { ConvertFrom-RuneSoakLine "$final elapsed_ms=50000000" } 'Invalid measurement window'
# Extra elapsed time cannot be ignored when checking 80,000 B/s. The
# startup count must not help a nominal-duration test pass either.
$window = "$final initial_rx=608000000 at_tx=4 hits=1 loop_rx=8 loop_tx=8"
foreach ($ms in 49999999, 50000000, 50000001) {
    $metrics.Latest = ConvertFrom-RuneSoakLine "$window elapsed_ms=$ms"
    if ($ms -eq 50000000) {
        Assert-RuneSoakResult $metrics $stdout 50000
    } else {
        Assert-RuneRejection { Assert-RuneSoakResult $metrics $stdout 50000 } 'FAST throughput'
    }
}
foreach ($bad in $final.Replace('lost=0','lost=42'), $final.Replace('ui_skipped=0','ui_skipped=7')) {
    $metrics.Completions = 0
    $metrics.LossObserved = $false
    Send-RuneFragment $bad -End
    Assert-RuneRejection { Assert-RuneSoakResult $metrics $stdout 50000 } 'loss|skips'
}
[IO.File]::WriteAllText($stdout, 'test result: ok. 0 passed; 0 failed;')
Assert-RuneRejection { Assert-RuneSoakResult $metrics $stdout 50000 } 'one passing'

$issues = @(Get-RuneImportIssues @('user32.dll','kernel32.dll','combase.dll','api-ms-win-core-synch-l1-2-0.dll'))
if ($issues.Count) { throw "System imports rejected: $issues" }
foreach ($dll in 'vcruntime140_1.dll','msvcp140.dll','api-ms-win-crt-runtime-l1-1-0.dll','ucrtbase.dll','WebView2Loader.dll','vendor.dll') {
    if (!(Get-RuneImportIssues @($dll))) { throw "Missed $dll" }
}
Assert-RuneRejection { Get-RunePeImports $cargo } 'DOS header'
$hostExe = (Get-Process -Id $PID).Path
if (!@(Get-RunePeImports $hostExe).Count) { throw 'Failed to read host PE imports' }

# Optional end-to-end test: inspect both CSVs before allowing the child to exit.
if ($TestExe) {
    $source = (Get-Item -LiteralPath $TestExe).FullName
    $scriptPath = (Get-Item -LiteralPath (Join-Path $PSScriptRoot '../../scripts/stress-rune.ps1')).FullName
    $runner = [PowerShell]::Create()
    try {
        [void]$runner.AddCommand($scriptPath).AddParameter('TestExe', $source).AddParameter('Seconds', 60)
        $handle = $runner.BeginInvoke()
        $timer = [Diagnostics.Stopwatch]::StartNew()
        $folder = $null
        do {
            if ($handle.AsyncWaitHandle.WaitOne(250)) { throw "Early soak exit: $($runner.Streams.Error)" }
            if ($timer.Elapsed.TotalSeconds -gt 45) { throw 'Timed out waiting for live CSV records' }
            if (!$folder) {
                foreach ($message in $runner.Streams.Information) {
                    if ($message.ToString() -match '^Rune QA artifacts: (.+)$') { $folder = $Matches[1]; break }
                }
            }
            $live = $false
            if ($folder) {
                $path = Join-Path $folder 'throughput.csv'
                $live = [IO.File]::Exists($path) -and @(Import-Csv -LiteralPath $path).Count -gt 0
            }
        } until ($live)
        if (!@(Import-Csv -LiteralPath (Join-Path $folder 'resources.csv')).Count) { throw 'Missing live resource samples' }
        [IO.File]::WriteAllText((Join-Path $folder 'STOP'), '')
        if (!$handle.AsyncWaitHandle.WaitOne(15000)) { throw 'STOP ignored' }
        $report = Get-Content -LiteralPath (Join-Path $folder 'summary.json') -Encoding UTF8 -Raw | ConvertFrom-Json
        if ($report.Status -ne 'Stopped' -or !$report.Metrics.Rows -or $report.Metrics.Completions -or
            [IO.File]::Exists((Join-Path $folder 'bin/soak.exe')) -or ![IO.File]::Exists($source) -or
            (Get-Process -Id $report.ProcessId -ErrorAction SilentlyContinue)) {
            throw "Unexpected state after cancellation. See $folder"
        }
        Write-Host "Verified live CSV and STOP in $folder"
    } finally {
        $runner.Dispose()
    }
}
Write-Host "Passed Rune QA runner checks on PowerShell $($PSVersionTable.PSVersion)"
