$ErrorActionPreference = "Stop"

$root = Split-Path -Parent $PSScriptRoot
Set-Location -LiteralPath $root

function Assert-LastExitCode([string]$step) {
    if ($LASTEXITCODE -ne 0) {
        Write-Error "$step failed with exit code $LASTEXITCODE"
        exit $LASTEXITCODE
    }
}

Write-Host "==> Frontend tests" -ForegroundColor Cyan
npm test
Assert-LastExitCode "Frontend tests"

Write-Host "==> Frontend production build" -ForegroundColor Cyan
npm run build
Assert-LastExitCode "Frontend production build"

Write-Host "==> Rust formatting" -ForegroundColor Cyan
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
Assert-LastExitCode "Rust formatting"

Write-Host "==> Rust Clippy" -ForegroundColor Cyan
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
Assert-LastExitCode "Rust Clippy"

Write-Host "==> Rust tests" -ForegroundColor Cyan
cargo test --manifest-path src-tauri/Cargo.toml
Assert-LastExitCode "Rust tests"
