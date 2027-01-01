# Read the x64 PE32+ import and delay-import directories without loading the
# program. Offsets are relative to IMAGE_OPTIONAL_HEADER64 and IMAGE_SECTION_HEADER.
function Get-RunePeImports([string]$Path) {
    $image = [IO.File]::ReadAllBytes($Path)
    if ([BitConverter]::ToUInt16($image, 0) -ne 0x5A4D) { throw 'Missing DOS header' }
    $pe = [BitConverter]::ToInt32($image, 60)
    $optional = $pe + 24
    if ([BitConverter]::ToUInt32($image, $pe) -ne 0x4550 -or
        [BitConverter]::ToUInt16($image, $pe + 4) -ne 0x8664 -or
        [BitConverter]::ToUInt16($image, $optional) -ne 0x20B) {
        throw 'Expected an x64 Windows PE32+ image'
    }
    $sectionCount = [BitConverter]::ToUInt16($image, $pe + 6)
    $optionalSize = [BitConverter]::ToUInt16($image, $pe + 20)
    if ($optionalSize -lt 224 -or [BitConverter]::ToUInt32($image, $optional + 108) -lt 14) {
        throw 'Cannot inspect both import directories'
    }
    $sections = for ($i = 0; $i -lt $sectionCount; $i++) {
        $offset = $optional + $optionalSize + 40 * $i
        @{
            Address = [BitConverter]::ToUInt32($image, $offset + 12)
            Size = [BitConverter]::ToUInt32($image, $offset + 16)
            Start = [BitConverter]::ToUInt32($image, $offset + 20)
        }
    }
    function Resolve-RuneRva([long]$Address, [long]$Size) {
        foreach ($section in $sections) {
            $delta = $Address - $section.Address
            if ($delta -ge 0 -and $delta + $Size -le $section.Size -and
                $section.Start + $delta + $Size -le $image.Length) {
                return [int]($section.Start + $delta)
            }
        }
        throw "Unmapped PE address $Address"
    }

    foreach ($index in 1, 13) {
        $directory = $optional + 112 + 8 * $index
        $rva = [BitConverter]::ToUInt32($image, $directory)
        $size = [BitConverter]::ToUInt32($image, $directory + 4)
        if (!$rva -and !$size) { continue }
        $width, $nameField = if ($index -eq 1) { 20, 12 } else { 32, 4 }
        if (!$rva -or $size -lt $width) { throw "Invalid import directory $index" }
        $start = Resolve-RuneRva $rva $size
        $terminated = $false
        for ($p = $start; $p + $width -le $start + $size; $p += $width) {
            $nameRva = [BitConverter]::ToUInt32($image, $p + $nameField)
            if (!$nameRva) {
                if ($image[$p..($p + $width - 1)] -ne 0) { throw 'Invalid import terminator' }
                $terminated = $true
                break
            }
            if ($index -eq 13 -and [BitConverter]::ToUInt32($image, $p) -ne 1) {
                throw 'Unsupported delay-import descriptor'
            }
            $pos = Resolve-RuneRva $nameRva 1
            $end = [Array]::IndexOf($image, [byte]0, $pos)
            if ($end -le $pos -or $end - $pos -gt 255) { throw 'Invalid PE import name' }
            [Text.Encoding]::ASCII.GetString($image, $pos, $end - $pos).ToLowerInvariant()
        }
        if (!$terminated) { throw "Unterminated import directory $index" }
    }
}

function Find-RuneDumpbin {
    $tool = Get-Command dumpbin.exe -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($tool) { return $tool.Source }
    $vswhere = Join-Path ([Environment]::GetFolderPath('ProgramFilesX86')) 'Microsoft Visual Studio/Installer/vswhere.exe'
    if (Test-Path -LiteralPath $vswhere) {
        & $vswhere -latest -products '*' -find 'VC\Tools\MSVC\*\bin\Hostx64\x64\dumpbin.exe' |
            Sort-Object -Descending | Select-Object -First 1
    }
}

function Get-RuneDumpbinImports([string]$Dumpbin, [string]$Directory) {
    $log = Join-Path $Directory 'dumpbin'
    $bin = Join-Path $Directory 'bin'
    $child = Start-RuneProcess $Dumpbin '/nologo /dependents app.exe' $bin @{} $log
    try {
        if (!$child.Process.WaitForExit(30000) -or $child.Process.ExitCode -ne 0) {
            throw "dumpbin failed. Inspect $log.stderr.log and $log.stdout.log"
        }
    } finally {
        Stop-RuneProcess $child
    }
    foreach ($line in [IO.File]::ReadLines("$log.stdout.log")) {
        if ($line -match '^\s*([a-z0-9._-]+\.(?:dll|drv))\s*$') { $Matches[1].ToLowerInvariant() }
    }
}

# An installed VC redistributable can reside in System32. Location alone cannot
# prove that a standalone executable uses the static CRT.
function Get-RuneImportIssues([string[]]$Imports) {
    $system = @(
        'advapi32', 'avrt', 'bcrypt', 'bcryptprimitives', 'cabinet', 'cfgmgr32',
        'combase', 'comctl32', 'comdlg32', 'crypt32', 'cryptbase', 'd2d1', 'd3d11', 'd3d12',
        'dcomp', 'dbghelp', 'dnsapi', 'dwmapi', 'dwrite', 'dxgi', 'gdi32', 'gdiplus',
        'hid', 'imm32', 'iphlpapi', 'kernel32', 'kernelbase', 'mpr', 'msimg32',
        'ncrypt', 'netapi32', 'normaliz', 'ntdll', 'ole32', 'oleaut32', 'opengl32',
        'powrprof', 'propsys', 'psapi', 'rpcrt4', 'runtimeobject', 'secur32',
        'setupapi', 'shcore', 'shell32', 'shlwapi', 'user32', 'userenv', 'usp10',
        'uxtheme', 'version', 'windowscodecs', 'winhttp', 'winmm',
        'wintrust', 'ws2_32', 'wtsapi32'
    )
    if (!$Imports.Count) { 'No imports detected' }
    foreach ($dll in $Imports) {
        if ($dll -match '^(api-ms-win-crt-|ucrtbase|msvcr|msvcp|vcruntime|vccorlib|vcomp|concrt)') {
            "Dynamic CRT: $dll"
        } elseif ($dll -match '^api-ms-win-(core|security|shell|user|ntuser|gdi)-[a-z0-9-]+-l\d+-\d+-\d+\.dll$') {
            continue
        } elseif ($dll -ne 'winspool.drv' -and ($dll -notmatch '^([a-z0-9_]+)\.dll$' -or $system -notcontains $Matches[1])) {
            "Unapproved import: $dll"
        } elseif (![IO.File]::Exists((Join-Path ([Environment]::SystemDirectory) $dll))) {
            "Missing system library: $dll"
        }
    }
}
