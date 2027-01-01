#Requires -Version 5.1
# Run from release-rune.ps1 via &. The success stream contains one report.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][Alias('Exe')][string]$ExePath,
    [ValidateSet('All','Dependencies','Startup')][string]$Check = 'All',
    [ValidateRange(1,300)][int]$Seconds = 5,
    [ValidateRange(1,180)][int]$StartupTimeoutSeconds = 30,
    [string]$DumpbinPath,
    [switch]$NoDumpbin
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot '../stress/process.ps1')
. (Join-Path $PSScriptRoot 'imports.ps1')

function Test-RuneStandaloneWindow($Report) {
    $isolated = Get-RuneIsolatedEnvironment $run
    $isolated.PATH = [Environment]::SystemDirectory + ';' + $env:SystemRoot
    $watch = [Diagnostics.Stopwatch]::StartNew()
    $child = Start-RuneProcess $copy '--simulate=all' $bin $isolated (Join-Path $run 'startup')
    $proc = $child.Process
    try {
        do {
            if ($proc.WaitForExit(50)) { throw "Exited before window creation ($($proc.ExitCode))" }
            $proc.Refresh()
            if ($watch.Elapsed.TotalSeconds -gt $StartupTimeoutSeconds) { throw 'No main window before timeout' }
        } until ($proc.MainWindowHandle -ne [IntPtr]::Zero)
        $Report.WindowDetectedMs = $watch.ElapsedMilliseconds
        $previous = $null
        for ($i = 0; $i -lt $Seconds; $i++) {
            if ($proc.WaitForExit(1000)) { throw "Unexpected exit ($($proc.ExitCode))" }
            $sample = Get-RuneProcessSample $proc $watch $previous
            if (!$proc.Responding -or $proc.MainWindowHandle -eq [IntPtr]::Zero) { throw 'Window stopped responding' }
            $sample | Export-Csv -LiteralPath (Join-Path $run 'resources.csv') -Append @runeCsvOptions
            $previous = $sample
        }
        $modules = @($proc.Modules | Select-Object ModuleName, FileName | Sort-Object FileName -Unique)
        $modules | Export-Csv -LiteralPath (Join-Path $run 'modules.csv') @runeCsvOptions
        if (!$modules.Count) { throw 'No modules enumerated. Use a 64-bit PowerShell session.' }
        # System DLLs may load ucrtbase/msvcrt/msvcp_win themselves.
        $unexpected = foreach ($module in $modules) {
            if ($module.FileName -eq $copy) { continue }
            $name = $module.ModuleName
            $inSystem = $module.FileName.StartsWith([Environment]::SystemDirectory + '\', 'OrdinalIgnoreCase')
            $inSxs = $module.FileName.StartsWith($env:SystemRoot + '\WinSxS\', 'OrdinalIgnoreCase')
            if ((!$inSystem -and !$inSxs) -or $name -match '^(webview2|msedge|libcef|vcruntime|msvcp\d|msvcr\d|concrt\d|vcomp\d|vccorlib\d)') {
                $name
            }
        }
        if ($unexpected) { throw "Unexpected runtime modules: $unexpected. Inspect modules.csv" }
        if (!$proc.CloseMainWindow() -or !$proc.WaitForExit(10000)) { throw 'Window did not close normally' }
        $Report.ExitCode = $proc.ExitCode
        if ($Report.ExitCode -ne 0) { throw "Application exited with $($Report.ExitCode)" }
        Assert-RuneProfileUntouched $isolated.APPDATA
        $Report.Startup = 'Passed'
    } finally {
        Stop-RuneProcess $child
    }
}

if (!$env:SystemRoot -or ![Environment]::Is64BitProcess) { throw 'Run with 64-bit Windows PowerShell or pwsh on Windows' }
if ($DumpbinPath -and $NoDumpbin) { throw 'Choose either -DumpbinPath or -NoDumpbin' }
$run = New-RuneRunDirectory 'portable'
$bin = Join-Path $run 'bin'
$copy = Join-Path $bin 'app.exe'
$result = [ordered]@{
    Status = 'Interrupted'
    Error = $null
    Directory = $run
    Sha256 = $null
    Dependencies = 'NotRun'
    Imports = @()
    Issues = @()
    Dumpbin = 'NotRun'
    Startup = 'NotRun'
    WindowDetectedMs = $null
    ExitCode = $null
}
try {
    Copy-Item -LiteralPath $ExePath -Destination $copy
    $result.Sha256 = (Get-FileHash -LiteralPath $copy -Algorithm SHA256).Hash
    if ($Check -ne 'Startup') {
        $result.Dependencies = 'Failed'
        $imports = @(Get-RunePeImports $copy | Sort-Object -Unique)
        $result.Imports = $imports
        $result.Issues = @(Get-RuneImportIssues $imports)
        if (!$DumpbinPath -and !$NoDumpbin) { $DumpbinPath = Find-RuneDumpbin }
        if ($DumpbinPath) {
            $result.Dumpbin = 'Failed'
            $tool = (Get-Item -LiteralPath $DumpbinPath).FullName
            $listed = @(Get-RuneDumpbinImports $tool $run | Sort-Object -Unique)
            if (!$listed.Count -or (Compare-Object $imports $listed)) {
                throw 'PE imports disagree with dumpbin. See dumpbin.stdout.log'
            }
            $result.Dumpbin = 'Matched'
        } elseif ($NoDumpbin) {
            $result.Dumpbin = 'Disabled'
        } else {
            $result.Dumpbin = 'Unavailable'
            Write-Warning 'dumpbin.exe not found. Used PE import and delay-import tables. Install MSVC tools or supply -DumpbinPath for cross-checking.'
        }
        if ($result.Issues.Count) { throw ($result.Issues -join ', ') }
        $result.Dependencies = 'Passed'
    }
    if ($Check -ne 'Dependencies') {
        $result.Startup = 'Failed'
        Test-RuneStandaloneWindow $result
    }
    $result.Status = 'Passed'
} catch {
    $result.Error = $_.Exception.Message
    $result.Status = 'Failed'
    throw
} finally {
    Write-RuneJson (Join-Path $run 'summary.json') $result
    if ([IO.File]::Exists($copy)) { Remove-Item -LiteralPath $copy -Force }
}
[pscustomobject]$result
