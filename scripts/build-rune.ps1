# Build the standalone x64 Windows binary without changing Cargo defaults for
# the other workspace members. No Node.js, WebView2, or Tauri build step.
param([switch]$Offline)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
. (Join-Path $PSScriptRoot 'rune-build-info.ps1')
$target = "x86_64-pc-windows-msvc"
$profileName = "rune-portable"
$cargoOptions = @()
if ($Offline) { $cargoOptions += "--offline" }
$previousFlags = $env:RUSTFLAGS
$previousEncodedFlags = $env:CARGO_ENCODED_RUSTFLAGS
Push-Location -LiteralPath $root
try {
    $revision = Get-SerialIdeaRevision $root
    if ($previousEncodedFlags) {
        $env:CARGO_ENCODED_RUSTFLAGS = $previousEncodedFlags + [char]31 + "-Ctarget-feature=+crt-static"
    } else {
        $env:RUSTFLAGS = "$previousFlags -Ctarget-feature=+crt-static".Trim()
    }
    cargo @cargoOptions build --locked -p serialidea-app --profile $profileName --target $target --target-dir target
    if ($LASTEXITCODE -ne 0) { throw "Native release build failed ($LASTEXITCODE)" }
    $exe = Get-Item -LiteralPath "target/$target/$profileName/serialidea-rune.exe"
    if ($exe.Length -gt 20MB) {
        Write-Warning "Portable EXE exceeds 20 MiB ($($exe.Length) bytes)."
    }
    $dest = New-Item -ItemType Directory -Path "target/portable" -Force
    # Do not leave a checksum for a different binary in the same directory.
    foreach ($name in 'release.json','SHA256SUMS.txt','build.json') {
        $stale = Join-Path $dest.FullName $name
        if ([IO.File]::Exists($stale)) { Remove-Item -LiteralPath $stale -Force }
    }
    Copy-Item -LiteralPath $exe.FullName -Destination $dest.FullName -Force
    if ($revision -ne (Get-SerialIdeaRevision $root)) { $revision = 'unknown' }
    $meta = [ordered]@{
        Revision = $revision
        BuiltUtc = [DateTime]::UtcNow.ToString('o')
        Target = $target
        Profile = $profileName
        Sha256 = (Get-FileHash -Algorithm SHA256 -LiteralPath $exe.FullName).Hash
    }
    [IO.File]::WriteAllText((Join-Path $dest.FullName 'build.json'), ($meta | ConvertTo-Json), [Text.UTF8Encoding]::new($false))
    Get-Item -LiteralPath "target/portable/serialidea-rune.exe" | Select-Object FullName, Length
} finally {
    $env:RUSTFLAGS = $previousFlags
    $env:CARGO_ENCODED_RUSTFLAGS = $previousEncodedFlags
    Pop-Location
}
