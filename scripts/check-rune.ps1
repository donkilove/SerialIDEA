# Native regression suite. Uses only Cargo and Rune's own input/snapshot tools.
param(
    [switch]$ScenesOnly,
    [ValidateRange(3,86400)][int]$SoakSeconds = 3
)
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$targetDir = Join-Path $root "target"
$artifactDir = Join-Path $targetDir "rune-qa"
$exe = Join-Path $targetDir "debug/serialidea-rune.exe"

function Assert-NativeResult([string]$Step) {
    if ($LASTEXITCODE -ne 0) { throw "$Step failed ($LASTEXITCODE)" }
}

function Test-RuneScene($Case) {
    $name = $Case.name
    if (!$name) { $name = $Case.script }
    if (!$name) { $name = $Case.scene }
    $size = if ($Case.size) { $Case.size } else { "1280x800" }
    $scale = if ($Case.scale) { $Case.scale } else { "1" }
    $output = Join-Path $artifactDir $name
    $argv = @("--scene",$Case.scene,"--size",$size,"--scale",$scale,
              "--snap","$output.png","--tree","$output.json","--settle")
    if ($Case.script) {
        $argv += @("--script","tests/scripts/$($Case.script).json")
    }
    if ($Case.at) { $argv += @("--at",$Case.at) }
    if ($Case.live) { $argv += "--realtime" }
    Write-Host "==> $name ($size @ $scale)" -ForegroundColor Cyan
    $start = [datetime]::UtcNow
    & $exe @argv
    Assert-NativeResult $name
    foreach ($file in @("$output.png","$output.json")) {
        $item = Get-Item -LiteralPath $file
        if ($item.LastWriteTimeUtc -lt $start.AddSeconds(-1) -or $item.Length -lt 1024) {
            throw "$name did not generate $file"
        }
    }
    $tree = Get-Content -LiteralPath "$output.json" -Encoding UTF8 -Raw | ConvertFrom-Json
    if ($tree.warnings.Count) { throw "$name warnings $($tree.warnings | ConvertTo-Json -Compress)" }
    $w,$h = $size.Split("x") | ForEach-Object { [int]$_ }
    if ($tree.viewport[0] -ne $w -or $tree.viewport[1] -ne $h -or $tree.scale -ne [double]$scale) {
        throw "$name viewport or scale mismatch"
    }
    $png = [IO.File]::ReadAllBytes("$output.png")
    $pxW = [Net.IPAddress]::NetworkToHostOrder([BitConverter]::ToInt32($png,16))
    $pxH = [Net.IPAddress]::NetworkToHostOrder([BitConverter]::ToInt32($png,20))
    if ($png[0] -ne 137 -or $pxW -ne ($w * [double]$scale) -or $pxH -ne ($h * [double]$scale)) {
        throw "$name invalid PNG dimensions $pxW x $pxH"
    }
    $controls = @{}
    $texts = @()
    $visibleRows = 0
    foreach ($element in $tree.elements) {
        if ($element.text) { $texts += $element.text }
        if (!$element.key) { continue }
        $controls[$element.key] = $element
        if ($element.key -match "^packet-[0-9]+$") { $visibleRows++ }
    }
    if ($visibleRows -gt 96) { throw "$name mounted $visibleRows terminal rows" }
    foreach ($key in (@("terminal","tabs","composer","send","payload","palette") + $Case.keys)) {
        $node = $controls[$key]
        if (!$node) { throw "$name missing control $key" }
        $x,$y,$width,$height = $node.rect
        if ($width -le 0 -or $height -le 0 -or $x -lt -1 -or $y -lt -1 -or ($x+$width) -gt ($w+1) -or ($y+$height) -gt ($h+1)) {
            throw "$name control $key outside viewport ($($node.rect))"
        }
    }
    foreach ($key in $Case.absent) {
        if ($controls.ContainsKey($key)) { throw "$name unexpected control $key" }
    }
    foreach ($str in $Case.texts) {
        if ($texts -cnotcontains $str) { throw "$name missing text $str" }
    }
    foreach ($pattern in $Case.patterns) {
        if (!($texts -cmatch $pattern)) { throw "$name missing pattern $pattern" }
    }
    if ($Case.checkSequence) {
        # The driver starts at #00000000 and never clears this scene. The
        # newest rendered sequence must track the backend's rolling counter.
        $rows = @($texts -cmatch '^#[0-9]{8} ')
        $expired = @($texts -cmatch $Case.checkSequence.expired)
        if ($rows.Count -lt 2 -or $expired.Count -ne 1 -or ($texts -cmatch $Case.checkSequence.loss)) {
            throw "$name incomplete high-rate data"
        }
        $last = [int]($expired[0] -replace '[^0-9]', '') + 4096 - 1
        foreach ($i in 0..($rows.Count - 1)) {
            $seq = [int]$rows[$i].Substring(1,8)
            if ($seq -ne ($last - $rows.Count + 1 + $i)) {
                throw "$name stale or discontinuous row $seq, expected tail $last"
            }
        }
    }
    foreach ($child in @("open-empty","send","payload","graph")) {
        if (!$controls.ContainsKey($child)) { continue }
        $parent = switch ($child) { "open-empty" {"terminal"} "graph" {"plotter"} default {"composer"} }
        $cx,$cy,$cw,$ch = $controls[$child].rect
        $px,$py,$pw,$ph = $controls[$parent].rect
        if ($cx -lt ($px-1) -or $cy -lt ($py-1) -or ($cx+$cw) -gt ($px+$pw+1) -or ($cy+$ch) -gt ($py+$ph+1)) {
            throw "$name control $child overflows $parent"
        }
    }
    Write-Host "    OK $visibleRows rows mounted, $pxW x $pxH PNG" -ForegroundColor Green
}

Push-Location -LiteralPath $root
try {
    New-Item -ItemType Directory -Path $artifactDir -Force | Out-Null
    if (!$ScenesOnly) {
        $deps = cargo tree --locked -p serialidea-app --edges normal --prefix none
        Assert-NativeResult "native dependency tree"
        $webDeps = $deps -match '^(tauri|tauri-runtime(-wry)?|wry|webview2-com(-sys)?|cef|rune-tooling) v'
        if ($webDeps) { throw "Unexpected native release dependencies $webDeps" }
        $deps | Set-Content -LiteralPath (Join-Path $artifactDir "native-deps.txt") -Encoding UTF8
        cargo fmt --all -- --check
        Assert-NativeResult "rustfmt"
        cargo clippy --locked -p serialidea-core -p serialidea-ui -p serialidea-app --features devtools --all-targets -- -D warnings
        Assert-NativeResult "Clippy"
        $previous = $env:SERIALIDEA_SOAK_SECONDS
        try {
            $env:SERIALIDEA_SOAK_SECONDS = "$SoakSeconds"
            cargo test --locked -p serialidea-core -p serialidea-ui -p serialidea-app --features devtools -- --show-output
            Assert-NativeResult "native tests"
        } finally {
            $env:SERIALIDEA_SOAK_SECONDS = $previous
        }
    }
    cargo build --locked -p serialidea-app --features devtools --target-dir $targetDir
    Assert-NativeResult "native tooling build"
    $cases = Get-Content -LiteralPath "tests/scenes/checks.json" -Encoding UTF8 -Raw | ConvertFrom-Json
    foreach ($case in $cases) { Test-RuneScene $case }
    Write-Host "Passed $($cases.Count) Rune scenes. Artifacts in $artifactDir" -ForegroundColor Green
} finally {
    Pop-Location
}
