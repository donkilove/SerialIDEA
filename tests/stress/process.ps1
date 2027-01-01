# Shared by the headless soak and the portable window check. Dot-source in script scope.
$runeCsvOptions = @{ Encoding = 'UTF8' }
if ($PSVersionTable.PSVersion.Major -lt 6) { $runeCsvOptions.NoTypeInformation = $true }

function New-RuneRunDirectory([string]$Kind) {
    $root = Join-Path $PSScriptRoot '../../target/rune-qa'
    $id = (Get-Date -Format 'yyyyMMdd-HHmmss') + '-' + [guid]::NewGuid().ToString('N').Substring(0, 8)
    $dir = [IO.Directory]::CreateDirectory((Join-Path $root "$Kind-$id")).FullName
    foreach ($name in 'bin', 'profile', 'temp') {
        [void][IO.Directory]::CreateDirectory((Join-Path $dir $name))
    }
    Write-Host "Rune QA artifacts: $dir"
    return $dir
}

function Write-RuneJson([string]$Path, $Value) {
    $json = $Value | ConvertTo-Json -Depth 8
    [IO.File]::WriteAllText($Path, $json, [Text.UTF8Encoding]::new($false))
}

function Get-RuneIsolatedEnvironment([string]$Directory) {
    $profileDir = Join-Path $Directory 'profile'
    $tempDir = Join-Path $Directory 'temp'
    return @{
        APPDATA = $profileDir
        LOCALAPPDATA = $profileDir
        USERPROFILE = $profileDir
        TEMP = $tempDir
        TMP = $tempDir
    }
}

# Keep the streams separate: libtest writes its verdict to stdout and metrics to
# stderr. Concurrent byte copies avoid pipe deadlocks and console code-page loss.
function Start-RuneProcess {
    param(
        [string]$Exe, [string]$Arguments, [string]$WorkingDirectory,
        [hashtable]$Environment, [string]$LogPrefix
    )
    $info = [Diagnostics.ProcessStartInfo]::new()
    $info.FileName = $Exe
    $info.Arguments = $Arguments
    $info.WorkingDirectory = $WorkingDirectory
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.WindowStyle = [Diagnostics.ProcessWindowStyle]::Hidden
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    foreach ($key in $Environment.Keys) {
        $info.EnvironmentVariables[$key] = $Environment[$key]
    }
    $child = [pscustomobject]@{
        Process = [Diagnostics.Process]::new()
        Started = $false
        Disposed = $false
        Logs = @()
        Copies = @()
    }
    $child.Process.StartInfo = $info
    try {
        foreach ($suffix in 'stdout', 'stderr') {
            $child.Logs += [IO.FileStream]::new("$LogPrefix.$suffix.log", 'CreateNew', 'Write', 'ReadWrite', 1)
        }
        $child.Started = $child.Process.Start()
        if (!$child.Started) { throw "Could not start $Exe" }
        $child.Copies += $child.Process.StandardOutput.BaseStream.CopyToAsync($child.Logs[0])
        $child.Copies += $child.Process.StandardError.BaseStream.CopyToAsync($child.Logs[1])
        return $child
    } catch {
        Stop-RuneProcess $child
        throw
    }
}

function Stop-RuneProcess($Child) {
    if (!$Child -or $Child.Disposed) { return }
    $proc = $Child.Process
    try {
        if ($Child.Started -and !$proc.HasExited) {
            # A Cargo proxy may have a compiler or linker holding the pipes.
            # Always use the owned process handle or its PID, never an image name.
            try {
                if ([IO.Path]::GetFileName($proc.StartInfo.FileName) -eq 'cargo.exe') {
                    if ($PSVersionTable.PSVersion.Major -ge 7) {
                        $proc.Kill($true)
                    } else {
                        $taskkill = Join-Path ([Environment]::SystemDirectory) 'taskkill.exe'
                        & $taskkill /PID $proc.Id /T /F | Out-Null
                        if ($LASTEXITCODE -and !$proc.HasExited) { $proc.Kill() }
                    }
                } else {
                    $proc.Kill()
                }
            } catch { if (!$proc.HasExited) { throw } }
            if (!$proc.WaitForExit(5000)) { throw "Failed to stop child $($proc.Id)" }
        }
        foreach ($task in $Child.Copies) {
            if (!$task.Wait(10000)) { throw 'Timed out draining child logs' }
        }
    } finally {
        foreach ($stream in $Child.Logs) { $stream.Dispose() }
        $proc.Dispose()
        $Child.Disposed = $true
    }
}

function Assert-RuneProfileUntouched([string]$ProfilePath) {
    foreach ($name in 'SerialIDEA', 'ComTester') {
        if (Test-Path -LiteralPath (Join-Path $ProfilePath $name)) { throw "Simulation wrote a $name profile" }
    }
}

function Get-RuneProcessSample($Process, $Clock, $Previous) {
    $Process.Refresh()
    $elapsed = [math]::Round($Clock.Elapsed.TotalSeconds, 3)
    $cpu = $Process.TotalProcessorTime.TotalSeconds
    $percent = $null
    if ($Previous -and $elapsed -gt $Previous.ElapsedSeconds) {
        $seconds = $elapsed - $Previous.ElapsedSeconds
        $percent = [math]::Round(100 * ($cpu - $Previous.CpuSeconds) / $seconds / [Environment]::ProcessorCount, 3)
    }
    [pscustomobject]@{
        TimeUtc = [datetime]::UtcNow.ToString('o')
        ElapsedSeconds = $elapsed
        WorkingSetBytes = $Process.WorkingSet64
        PrivateBytes = $Process.PrivateMemorySize64
        Threads = $Process.Threads.Count
        Handles = $Process.HandleCount
        CpuSeconds = $cpu
        HostCpuPercent = $percent
    }
}
