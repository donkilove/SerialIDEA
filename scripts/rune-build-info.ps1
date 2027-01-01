# Record the source and hash at build time. A later verification can be run
# from another checkout or against a manually supplied executable.
function Get-SerialIdeaRevision([string]$Root) {
    $git = Get-Command git.exe -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
    if (!$git -or !(Test-Path -LiteralPath (Join-Path $Root '.git'))) { return 'unknown' }
    $options = @('-c', "safe.directory=$($Root.Replace('\','/'))", '-C', $Root)
    $revision = & $git.Source @options rev-parse HEAD 2>$null
    if ($LASTEXITCODE -or $revision -notmatch '^[0-9a-f]{40}$') { return 'unknown' }
    $changes = & $git.Source @options status --porcelain 2>$null
    if ($LASTEXITCODE) { return 'unknown' }
    if ($changes) { return "$revision-dirty" }
    return $revision
}

function Get-RuneBuildRevision([string]$Manifest, [string]$Sha256) {
    if (![IO.File]::Exists($Manifest) -or $Sha256 -notmatch '^[0-9a-f]{64}$') { return 'unknown' }
    try {
        $meta = [IO.File]::ReadAllText($Manifest) | ConvertFrom-Json -ErrorAction Stop
        if ($meta.Sha256 -eq $Sha256 -and $meta.Revision -match '^[0-9a-f]{40}(-dirty)?$') {
            return $meta.Revision
        }
    } catch {
        Write-Verbose "Build metadata could not be read: $_"
    }
    return 'unknown'
}
