#Requires -Version 5.1
# Rebuild the portable binary, check it outside the repo, and checksum only
# the verified file. Keep metadata beside the EXE; it needs no sidecar files.
[CmdletBinding()]
param(
    [switch]$SkipChecks,
    [switch]$UseExistingBuild,
    [ValidateRange(1,300)][int]$StartupSeconds = 5
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$portable = Join-Path $root 'target/portable'
$exe = Join-Path $portable 'serialidea-rune.exe'
$qa = Join-Path $root 'tests/regression'
$utf8 = [Text.UTF8Encoding]::new($false)

. (Join-Path $PSScriptRoot 'rune-build-info.ps1')

Push-Location -LiteralPath $root
try {
    $checkRevision = Get-SerialIdeaRevision $root
    if (!$SkipChecks) {
        & (Join-Path $PSScriptRoot 'check-rune.ps1')
        & (Join-Path $qa 'test-qa.ps1')
    }
    if (!$UseExistingBuild) {
        & (Join-Path $PSScriptRoot 'build-rune.ps1') | Out-Host
    }
    $item = Get-Item -LiteralPath $exe
    $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $exe).Hash
    $buildRevision = Get-RuneBuildRevision (Join-Path $portable 'build.json') $hash
    $report = & (Join-Path $qa 'test-portable.ps1') -ExePath $exe -Seconds $StartupSeconds
    if ($report.Status -ne 'Passed' -or $report.Dependencies -ne 'Passed' -or $report.Startup -ne 'Passed') {
        throw 'Standalone validation incomplete. No release checksum written.'
    }
    $probe = & (Join-Path $qa 'startup.ps1') -ExePath $exe -Trials 3
    $desktop = & (Join-Path $qa 'desktop.ps1') -ExePath $exe
    $trials = @(Import-Csv -LiteralPath $probe.Report -Encoding UTF8)
    if ($trials.Count -ne 3 -or @($trials | Where-Object { $_.Sha256 -ne $hash }).Count -or
        $desktop.Status -ne 'Passed' -or $desktop.Runs.Count -ne 2 -or
        @($desktop.Runs | Where-Object { $_.ExitCode -ne 0 -or $_.Forced }).Count) {
        throw 'Interactive or desktop validation incomplete. No release checksum written.'
    }
    if ($report.Sha256 -ne $hash -or $desktop.Sha256 -ne $hash -or
        (Get-FileHash -Algorithm SHA256 -LiteralPath $exe).Hash -ne $hash) {
        throw 'Portable binary changed while being validated. Rebuild before release.'
    }
    $workspaceRevision = Get-SerialIdeaRevision $root
    $record = [ordered]@{
        Product = $item.VersionInfo.ProductName
        Version = $item.VersionInfo.ProductVersion
        Name = $item.Name
        ValidatedUtc = [DateTime]::UtcNow.ToString('o')
        WorkspaceRevision = $workspaceRevision
        BuildRevision = $buildRevision
        CheckedBuildSource = (!$SkipChecks -and $buildRevision -match '^[0-9a-f]{40}$' -and
            $buildRevision -eq $workspaceRevision -and $checkRevision -eq $buildRevision)
        BuiltDuringCheck = !$UseExistingBuild
        FullSuiteDuringCheck = !$SkipChecks
        Target = 'x86_64-pc-windows-msvc'
        Bytes = $item.Length
        Sha256 = $hash
        WindowDetectedMs = $report.WindowDetectedMs
        FirstF5Ms = $probe.FirstF5Ms
        MedianF5Ms = $probe.MedianF5Ms
        MaxF5Ms = $probe.MaxF5Ms
        Startup = $report.Startup
        Desktop = $desktop.Status
        DesktopReport = Split-Path -Leaf $desktop.Directory
        PortableReport = Split-Path -Leaf $report.Directory
        StartupReport = Split-Path -Leaf (Split-Path -Parent $probe.Report)
        Dependencies = $report.Dependencies
        Dumpbin = $report.Dumpbin
        Imports = $report.Imports
    }
    [IO.File]::WriteAllText((Join-Path $portable 'release.json'), ($record | ConvertTo-Json -Depth 5), $utf8)
    [IO.File]::WriteAllText((Join-Path $portable 'SHA256SUMS.txt'), "$($hash.ToLowerInvariant())  $($item.Name)" + [Environment]::NewLine, $utf8)
    if ($item.Length -gt 20MB) { Write-Warning 'The 20 MiB optimization target was not reached.' }
    [pscustomobject]$record
} finally {
    Pop-Location
}
