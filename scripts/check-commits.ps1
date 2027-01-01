#Requires -Version 5.1
# Check only the migration commits made after the new convention took effect.
# Read-only. No hooks, commits, checkout, or persistent Git settings.
[CmdletBinding()]
param(
    [ValidatePattern('^[a-zA-Z0-9_][a-zA-Z0-9_./~-]*$')]
    [string]$Since = 'ec360f9c2440cbcb4f2351daf3a48ee6b7b1bb85',
    [ValidatePattern('^[a-zA-Z0-9_][a-zA-Z0-9_./~-]*$')]
    [string]$Until = 'HEAD'
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$git = (Get-Command git.exe -CommandType Application | Select-Object -First 1).Source
$gitArgs = @('-c', "safe.directory=$($root.Replace('\','/'))", '-C', $root, '-c', 'i18n.logOutputEncoding=utf-8')

function Test-SerialIdeaMessage([string]$Message) {
    $lines = $Message.TrimEnd([char[]]@(10,13)) -split '\r?\n'
    if ($lines.Count -lt 8) { return 'incomplete message' }
    if ($lines[0] -cnotmatch '^[a-z][a-z0-9-]*\([a-z0-9][a-z0-9./_-]*\): \S.*$' -or
        $lines[0] -notmatch '[\u3400-\u9fff]') { return 'expected type(scope) and Chinese summary' }
    if ($lines[1] -ne '') { return 'expected blank line after subject' }
    # UTF-16 escapes keep the script ASCII-compatible for Windows PowerShell 5.
    if ($lines[2] -notmatch '^\u80cc\u666f\uff1a.*\S') { return 'missing background' }
    if ($lines[3] -notmatch '^\u53d8\u66f4\uff1a$') { return 'missing change list' }
    for ($i = 4; $i -lt ($lines.Count - 3); $i++) {
        if ($lines[$i] -notmatch '^- \S') { return "invalid change item at line $($i + 1)" }
    }
    if ($lines[-3] -notmatch '^\u89c4\u683c\uff1a.*\S') { return 'missing specification' }
    if ($lines[-2] -notmatch '^\u6d4b\u8bd5\uff1a.*\S') { return 'missing tests' }
    if ($lines[-1] -notmatch '^\u98ce\u9669\uff1a.*\S') { return 'missing risks' }
    if ($Message.Contains([char]0xfeff) -or $Message.Contains([char]0xfffd)) { return 'invalid encoding or BOM' }
}

$prior = [Console]::OutputEncoding
try {
    [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
    & $git @gitArgs merge-base --is-ancestor $Since $Until
    if ($LASTEXITCODE) { throw 'Start revision must exist and be an ancestor of the end revision.' }
    $log = & $git @gitArgs log --reverse --format='%H%x1f%B%x1e' "$Since..$Until" --
    if ($LASTEXITCODE) { throw 'Cannot read commit range.' }
    $count = 0
    $failed = @()
    foreach ($entry in (($log -join [char]10) -split [char]30)) {
        if (!$entry.Trim()) { continue }
        $hash,$message = $entry.TrimStart([char[]]@(10,13)) -split [char]31,2
        $issue = Test-SerialIdeaMessage $message
        if ($issue) { $failed += "$hash - $issue" }
        $count++
    }
    if (!$count) { throw 'The requested commit range is empty.' }
    if ($failed.Count) { throw ($failed -join [Environment]::NewLine) }
    Write-Host "Checked $count SerialIDEA commit messages in $Since..$Until"
} finally {
    [Console]::OutputEncoding = $prior
}
