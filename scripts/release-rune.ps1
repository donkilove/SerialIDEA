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

function Get-SerialIdeaRevision {
    $git = Get-Command git.exe -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
    if (!$git) { return 'unknown' }
    $revision = & $git.Source -c "safe.directory=$($root.Replace('\','/'))" -C $root rev-parse HEAD 2>$null
    if ($LASTEXITCODE -or !$revision) { return 'unknown' }
    $changes = & $git.Source -c "safe.directory=$($root.Replace('\','/'))" -C $root status --porcelain 2>$null
    if ($LASTEXITCODE) { return 'unknown' }
    if ($changes) { return "$revision-dirty" }
    return $revision
}

Push-Location -LiteralPath $root
try {
    if (!$SkipChecks) {
        & (Join-Path $PSScriptRoot 'check-rune.ps1')
        & (Join-Path $qa 'test-qa.ps1')
    }
    if (!$UseExistingBuild) {
        & (Join-Path $PSScriptRoot 'build-rune.ps1') | Out-Host
    }
    $item = Get-Item -LiteralPath $exe
    $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $exe).Hash
    $report = & (Join-Path $qa 'test-portable.ps1') -ExePath $exe -Seconds $StartupSeconds
    if ($report.Status -ne 'Passed' -or $report.Dependencies -ne 'Passed' -or $report.Startup -ne 'Passed') {
        throw 'Standalone validation incomplete. No release checksum written.'
    }
    $probe = & (Join-Path $qa 'startup.ps1') -ExePath $exe -Trials 3
    if ($report.Sha256 -ne $hash -or (Get-FileHash -Algorithm SHA256 -LiteralPath $exe).Hash -ne $hash) {
        throw 'Portable binary changed while being validated. Rebuild before release.'
    }
    $record = [ordered]@{
        Product = $item.VersionInfo.ProductName
        Version = $item.VersionInfo.ProductVersion
        Name = $item.Name
        ValidatedUtc = [DateTime]::UtcNow.ToString('o')
        WorkspaceRevision = Get-SerialIdeaRevision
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
