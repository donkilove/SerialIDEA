# Native regression suite. Uses only Cargo and Rune's own input/snapshot tools.
param(
    [switch]$ScenesOnly,
    [string[]]$Filter = @("*"),
    [switch]$KeepGoing,
    [ValidateRange(3,86400)][int]$SoakSeconds = 3
)
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$targetDir = Join-Path $root "target"
$artifactDir = Join-Path $targetDir "rune-qa"
$exe = Join-Path $targetDir "debug/serialidea-rune.exe"
. (Join-Path $root "tests/regression/scene-geometry.ps1")

function Assert-NativeResult([string]$Step) {
    if ($LASTEXITCODE -ne 0) { throw "$Step failed ($LASTEXITCODE)" }
}

function Get-SceneName($Case) {
    if ($Case.name) { return $Case.name }
    if ($Case.script) { return $Case.script }
    return $Case.scene
}

# Rune paints the three Windows caption glyphs outside the application tree.
# Sample a 20-point square at the center of each 46-point button in the
# 44-point title bar. Test the foreground separately from the background.
function Assert-RuneCaption([string]$File, [double]$Scale, [bool]$Light) {
    $bitmap = [Drawing.Bitmap]::new($File)
    try {
        foreach ($offset in 23,69,115) {
            $cx = $bitmap.Width - [int]($offset * $Scale)
            $cy = [int](22 * $Scale)
            $r = [int](10 * $Scale)
            $bg = $bitmap.GetPixel($cx, [int](5 * $Scale)).GetBrightness()
            $ink = 0
            for ($y = $cy-$r; $y -lt $cy+$r; $y++) {
                for ($x = $cx-$r; $x -lt $cx+$r; $x++) {
                    $fg = $bitmap.GetPixel($x,$y).GetBrightness()
                    $delta = if ($Light) { $bg-$fg } else { $fg-$bg }
                    if ($delta -gt 0.45) { $ink++ }
                }
            }
            if ($ink -lt 5) { throw "Unreadable caption glyph at offset $offset in $File" }
        }
    } finally {
        $bitmap.Dispose()
    }
}

function Test-RuneScene($Case) {
    $name = Get-SceneName $Case
    $size = if ($Case.size) { $Case.size } else { "1280x800" }
    $scale = if ($Case.scale) { $Case.scale } else { "1" }
    $output = Join-Path $artifactDir $name
    $argv = @("--scene",$Case.scene,"--size",$size,"--scale",$scale,
              "--snap","$output.png","--tree","$output.json","--settle")
    if ($Case.scene -like "light*") { $argv += @("--theme", "light") }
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
    if ($Case.scene -like "light*" -or $name -eq "theme-flip" -or $name -eq "dashboard") {
        Assert-RuneCaption "$output.png" ([double]$scale) ($name -ne "dashboard")
    }
    Assert-RuneSceneButtons $tree $name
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
    $base = @("terminal","tabs","composer","send","payload","palette")
    if ($null -ne $Case.require) { $base = @($Case.require) }
    foreach ($key in ($base + @($Case.keys))) {
        if (!$key) { continue }
        $node = $controls[$key]
        if (!$node) { throw "$name missing control $key" }
        $x,$y,$width,$height = $node.rect
        if ($width -le 0 -or $height -le 0 -or $x -lt -1 -or $y -lt -1 -or ($x+$width) -gt ($w+1) -or ($y+$height) -gt ($h+1)) {
            throw "$name control $key outside viewport ($($node.rect))"
        }
    }
    if ($Case.scrollBody) {
        $view = $controls[$Case.scrollBody.viewport]
        $content = $controls[$Case.scrollBody.content]
        if (!$view -or !$content -or $content.text.Length -ne $Case.scrollBody.chars) {
            throw "$name missing or truncated scroll content"
        }
        $vx,$vy,$vw,$vh = $view.rect
        $cx,$cy,$cw,$ch = $content.rect
        if ($cx -lt ($vx-1) -or ($cx+$cw) -gt ($vx+$vw+1) -or $cy -ge ($vy+$vh) -or ($cy+$ch) -le $vy -or $ch -le $vh) {
            throw "$name scroll content does not fit horizontally or intersect the viewport"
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
    foreach ($pattern in $Case.excludes) {
        if ($texts -cmatch $pattern) { throw "$name found forbidden text matching $pattern" }
    }
    foreach ($pair in $Case.separate) {
        $a,$b = $pair
        if (!$controls[$a] -or !$controls[$b]) { throw "$name missing node $a or $b" }
        $ax,$ay,$aw,$ah = $controls[$a].rect
        $bx,$by,$bw,$bh = $controls[$b].rect
        if (($ax+$aw) -gt ($bx+1) -and ($ay+$ah) -gt ($by+1) -and ($bx+$bw) -gt ($ax+1) -and ($by+$bh) -gt ($ay+1)) {
            throw "$name hit areas of $a and $b overlap"
        }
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
        $unexpected = $deps -match '^(tauri|tauri-runtime(-wry)?|wry|webview2-com(-sys)?|cef|rune-(tooling|devtools|preview)) v'
        if ($unexpected) { throw "Unexpected native release dependencies $unexpected" }
        $deps | Set-Content -LiteralPath (Join-Path $artifactDir "native-deps.txt") -Encoding UTF8
        $tools = cargo tree --locked -p serialidea-app --features devtools --edges normal --prefix none
        Assert-NativeResult "development dependency tree"
        if (!($tools -match '^rune-devtools v')) { throw "Missing Rune devtools in the development build" }
        $tools | Set-Content -LiteralPath (Join-Path $artifactDir "devtools-deps.txt") -Encoding UTF8
        cargo fmt --all -- --check
        Assert-NativeResult "rustfmt"
        cargo clippy --locked -p serialidea-core -p serialidea-ui -p serialidea-app --features devtools --all-targets -- -D warnings
        Assert-NativeResult "Clippy"
        $previous = $env:SERIALIDEA_SOAK_SECONDS
        try {
            $env:SERIALIDEA_SOAK_SECONDS = "$SoakSeconds"
            cargo test --locked -p serialidea-core -p serialidea-ui -p serialidea-app --features devtools -- --show-output --test-threads=2
            Assert-NativeResult "native tests"
        } finally {
            $env:SERIALIDEA_SOAK_SECONDS = $previous
        }
    }
    cargo build --locked -p serialidea-app --features devtools --target-dir $targetDir
    Assert-NativeResult "native tooling build"
    $manifest = @(Get-ChildItem -LiteralPath "tests/scenes" -Filter "*checks.json" -File | Sort-Object Name)
    $names = @{}
    $cases = @(
        foreach ($file in $manifest) {
            $list = Get-Content -LiteralPath $file.FullName -Encoding UTF8 -Raw | ConvertFrom-Json
            foreach ($case in $list) {
                $name = Get-SceneName $case
                if ($name -notmatch '^[a-z0-9_-]+$' -or $names.ContainsKey($name)) { throw "Invalid or duplicate scene output $name in $file" }
                $names[$name] = $true
                if ($Filter | Where-Object { $name -like $_ }) { $case }
            }
        }
    )
    if (!$cases.Count) { throw "No Rune scene matches $Filter" }
    $report = Join-Path $artifactDir "scene-report.csv"
    $failed = @()
    $passed = 0
    $first = $true
    $csvOptions = @{}
    if ($PSVersionTable.PSVersion.Major -lt 6) { $csvOptions.NoTypeInformation = $true }
    foreach ($case in $cases) {
        $timer = [Diagnostics.Stopwatch]::StartNew()
        $name = Get-SceneName $case
        $problem = ""
        try {
            Test-RuneScene $case
            $passed++
        } catch {
            $problem = $_.Exception.Message
            $failed += $name
            Write-Host "    FAIL $problem" -ForegroundColor Red
        }
        [pscustomobject]@{
            Name=$name; Scene=$case.scene; Script=$case.script
            Passed=(!$problem); DurationMs=$timer.ElapsedMilliseconds; Error=$problem
        } | Export-Csv -LiteralPath $report -Encoding UTF8 -Append:(!$first) @csvOptions
        $first = $false
        if ($problem -and !$KeepGoing) { break }
    }
    if ($failed.Count) { throw "Failed $($failed -join ', '). See $report" }
    Write-Host "Passed $passed Rune scenes. Artifacts in $artifactDir" -ForegroundColor Green
} finally {
    Pop-Location
}
