# Build the standalone x64 Windows binary without changing Cargo defaults for
# the other workspace members. No Node.js, WebView2, or Tauri build step.
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$target = "x86_64-pc-windows-msvc"
$previousFlags = $env:RUSTFLAGS
$previousEncodedFlags = $env:CARGO_ENCODED_RUSTFLAGS
Push-Location -LiteralPath $root
try {
    if ($previousEncodedFlags) {
        $env:CARGO_ENCODED_RUSTFLAGS = $previousEncodedFlags + [char]31 + "-Ctarget-feature=+crt-static"
    } else {
        $env:RUSTFLAGS = "$previousFlags -Ctarget-feature=+crt-static".Trim()
    }
    cargo build --locked -p serialidea-app --release --target $target --target-dir target
    if ($LASTEXITCODE -ne 0) { throw "Native release build failed ($LASTEXITCODE)" }
    $exe = Get-Item -LiteralPath "target/$target/release/serialidea-rune.exe"
    $dest = New-Item -ItemType Directory -Path "target/portable" -Force
    Copy-Item -LiteralPath $exe.FullName -Destination $dest.FullName -Force
    Get-Item -LiteralPath "target/portable/serialidea-rune.exe" | Select-Object FullName, Length
} finally {
    $env:RUSTFLAGS = $previousFlags
    $env:CARGO_ENCODED_RUSTFLAGS = $previousEncodedFlags
    Pop-Location
}
