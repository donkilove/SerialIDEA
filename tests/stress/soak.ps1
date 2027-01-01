# Cargo's executable field is authoritative, even when multiple hashes coexist.
function Get-RuneTestArtifact([string]$Log) {
    $paths = @(foreach ($line in [IO.File]::ReadLines($Log)) {
        if ($line -notmatch '"executable"\s*:\s*"') { continue }
        $item = $line | ConvertFrom-Json
        if ($item.reason -eq 'compiler-artifact' -and $item.profile.test -and
            $item.target.name -eq 'serialidea-rune' -and $item.target.kind -contains 'bin') {
            $item.executable
        }
    })
    if ($paths.Count -ne 1) { throw "Expected one serialidea-rune test executable, found $($paths.Count). See $Log" }
    return $paths[0]
}

# Do not launch a normal desktop binary with libtest arguments: it would start
# the hardware workbench. Verify the exact test name in the copy before launch.
function Assert-RuneTestBinary([string]$Path, [string]$TestName) {
    $reader = [IO.StreamReader]::new($Path, [Text.Encoding]::ASCII, $false)
    try {
        $buffer = [char[]]::new(65536)
        $tail = ''
        while (($count = $reader.ReadBlock($buffer, 0, $buffer.Length)) -gt 0) {
            $chunk = $tail + [string]::new($buffer, 0, $count)
            if ($chunk.Contains($TestName)) { return }
            $tail = $chunk.Substring([math]::Max(0, $chunk.Length - $TestName.Length))
        }
        throw "Missing libtest case $TestName. Supply a test exe, not the desktop app."
    } finally {
        $reader.Dispose()
    }
}

function New-RuneSoakMetrics {
    return [ordered]@{
        Rows = 0
        Latest = $null
        LastAtReplyHits = $null
        LossObserved = $false
        Completions = 0
        Fragment = ''
    }
}

function ConvertFrom-RuneSoakLine([string]$Line) {
    if ($Line -notmatch '^(t=|completed )(\d+)s\s+') { return }
    $final = $Matches[1] -eq 'completed '
    $seconds = [long]$Matches[2]
    $fields = @{}
    foreach ($field in [regex]::Matches($Line, '(?:^|\s)(\w+)=(?:Some\((\d+)\)|(\d+))(?=\s|$)')) {
        $key = $field.Groups[1].Value
        $fields[$key] = [long]($field.Groups[2].Value + $field.Groups[3].Value)
    }
    foreach ($key in 'frames', 'switches', 'fast_rx', 'lost', 'expired', 'hotplugs') {
        if (!$fields.ContainsKey($key)) { throw "Malformed soak line, missing $key in $Line" }
    }
    foreach ($key in 'ui_skipped', 'validated_frames', 'elapsed_ms', 'initial_rx') {
        if ($Line -match "\s$key=" -and !$fields.ContainsKey($key)) { throw "Invalid $key in $Line" }
    }
    if (!$seconds) { throw "Invalid measurement time in $Line" }
    $elapsed = 1000L * $seconds
    $measured = $fields.fast_rx
    if ($fields.ContainsKey('initial_rx') -or $fields.ContainsKey('elapsed_ms')) {
        if (!$fields.ContainsKey('initial_rx') -or !$fields['elapsed_ms'] -or $fields.initial_rx -gt $fields.fast_rx) {
            throw "Invalid measurement window in $Line"
        }
        $elapsed = $fields.elapsed_ms
        $measured -= $fields.initial_rx
    }
    [pscustomobject]@{
        Seconds = $seconds
        Completed = $final
        Frames = $fields.frames
        Switches = $fields.switches
        Hotplugs = $fields.hotplugs
        FastRxBytes = $fields.fast_rx
        FastInitialBytes = $fields['initial_rx']
        MeasuredMilliseconds = $elapsed
        FastMeasuredBytes = $measured
        FastMeanBytesPerSecond = [math]::Round(1000.0 * $measured / $elapsed, 2)
        FastRateBytesPerSecond = $fields['rate']
        FastMinSampledBytesPerSecond = $fields['min_sampled_rate']
        FastCoreLostBytes = $fields.lost
        UiSkippedBatches = $fields['ui_skipped']
        FastHistoryEvictedPackets = $fields.expired
        ValidatedFrames = $fields['validated_frames']
        AtReplyHits = $fields['hits']
        AtTxBytes = $fields['at_tx']
        LoopRxBytes = $fields['loop_rx']
        LoopTxBytes = $fields['loop_tx']
    }
}

# Never parse an unterminated write while the test is running. Keep only the
# last record and a trailing fragment in memory, even on a full-day run.
function Read-RuneSoakUpdates($Reader, $State, [string]$Csv, [switch]$End) {
    $text = $State.Fragment + $Reader.ReadToEnd()
    if ($End) { $text += [char]10 }
    $boundary = $text.LastIndexOf([char]10) + 1
    $State.Fragment = $text.Substring($boundary)
    if (!$boundary) { return }
    foreach ($line in $text.Substring(0, $boundary).Split([char]10)) {
        $row = ConvertFrom-RuneSoakLine $line
        if (!$row) { continue }
        $row | Export-Csv -LiteralPath $Csv -Append @runeCsvOptions
        $State.Rows++
        $State.Latest = $row
        if ($null -ne $row.AtReplyHits) { $State.LastAtReplyHits = $row.AtReplyHits }
        if ($row.FastCoreLostBytes -gt 0 -or $row.UiSkippedBatches -gt 0) { $State.LossObserved = $true }
        if ($row.Completed) { $State.Completions++ }
    }
}

function Assert-RuneSoakResult($State, [string]$Stdout, [int]$Seconds) {
    $last = $State.Latest
    if ([IO.File]::ReadAllText($Stdout) -notmatch '(?m)^test result: ok\. 1 passed; 0 failed;') {
        throw 'Expected exactly one passing libtest case'
    }
    if ($State.Completions -ne 1 -or !$last.Completed -or $last.Seconds -ne $Seconds) {
        throw "Missing or mismatched completed line for $Seconds seconds"
    }
    if ($State.LossObserved) { throw 'Core byte loss or UI batch skips detected. See throughput.csv' }
    if ($last.MeasuredMilliseconds -lt 1000L * $Seconds -or
        $last.FastMeasuredBytes -lt 80L * $last.MeasuredMilliseconds -or
        !$last.Switches -or ($Seconds -gt 10 -and !$last.Hotplugs)) {
        throw 'Missing FAST throughput, tab switches or expected reconnection'
    }
    if ($null -ne $last.FastInitialBytes -and (
        $null -eq $last.UiSkippedBatches -or !$last.ValidatedFrames -or
        $last.ValidatedFrames -ne ($last.FastHistoryEvictedPackets + 4096L) -or
        !$last.AtReplyHits -or !$last.AtTxBytes -or !$last.LoopRxBytes -or
        $last.LoopRxBytes -ne $last.LoopTxBytes -or $last.LoopRxBytes % 8 -ne 0
    )) {
        throw 'Missing FAST validation, AT replies or loopback traffic'
    }
}
