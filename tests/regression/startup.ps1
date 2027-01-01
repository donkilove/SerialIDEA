#Requires -Version 5.1
# Time until an isolated RX session reacts to F5. All messages go only to the
# window created by this script. There is no focus change or global input.
[CmdletBinding()]
param(
    [string]$ExePath,
    [ValidateRange(1,30)][int]$Trials = 5
)
$ErrorActionPreference = 'Stop'
if (!$PSBoundParameters.ContainsKey('ExePath')) {
    $ExePath = Join-Path $PSScriptRoot '../../target/portable/serialidea-rune.exe'
}
. (Join-Path $PSScriptRoot '../stress/process.ps1')
if (!('RuneWindowProbe' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class RuneWindowProbe {
    [DllImport("user32.dll")]
    private static extern uint GetWindowThreadProcessId(IntPtr window, out uint pid);
    [DllImport("user32.dll", EntryPoint="PostMessageW", SetLastError=true)]
    private static extern bool PostMessage(IntPtr window, uint msg, IntPtr key, IntPtr flags);
    public static void F5(IntPtr window, uint expected) {
        uint pid;
        if (GetWindowThreadProcessId(window, out pid) == 0 || pid != expected)
            throw new InvalidOperationException("Unexpected window owner");
        var key = new IntPtr(0x74);
        if (!PostMessage(window, 0x100, key, new IntPtr(0x003f0001)) ||
            !PostMessage(window, 0x101, key, new IntPtr(unchecked((int)0xc03f0001))))
            throw new InvalidOperationException("Could not post the test key");
    }
}
'@
}
$dir = New-RuneRunDirectory 'startup'
$exe = (Get-Item -LiteralPath $ExePath).FullName
$log = Join-Path $dir 'startup.csv'
$sha = (Get-FileHash -Algorithm SHA256 -LiteralPath $exe).Hash
$envMap = Get-RuneIsolatedEnvironment $dir
# Unicode escaped here to allow PowerShell 5.1 to parse a BOM-free script.
$offline = -join [char[]](0x672a,0x8fde,0x63a5)
$online = -join [char[]](0x5df2,0x8fde,0x63a5)
function Wait-RuneCaption($Process, [string]$State, $Watch) {
    while ($Watch.Elapsed.TotalSeconds -lt 20) {
        $Process.Refresh()
        if ($Process.HasExited) { throw "Unexpected exit $($Process.ExitCode)" }
        if ($Process.MainWindowHandle -ne [IntPtr]::Zero -and $Process.MainWindowTitle -like "*SIM:WAVE*$State") {
            return $Watch.ElapsedMilliseconds
        }
        [Threading.Thread]::Sleep(5)
    }
    throw "No simulated session response. Last title '$($Process.MainWindowTitle)'"
}
$samples = for ($n = 1; $n -le $Trials; $n++) {
    $child = $null
    try {
        $watch = [Diagnostics.Stopwatch]::StartNew()
        $child = Start-RuneProcess $exe '--simulate=idle' $dir $envMap (Join-Path $dir "trial-$n")
        $proc = $child.Process
        do {
            $proc.Refresh()
            if ($proc.HasExited -or $watch.Elapsed.TotalSeconds -ge 20) { throw "Main window unavailable" }
            if ($proc.MainWindowHandle -ne [IntPtr]::Zero) { break }
            [Threading.Thread]::Sleep(5)
        } while ($true)
        $window = $watch.ElapsedMilliseconds
        $title = Wait-RuneCaption $proc $offline $watch
        [RuneWindowProbe]::F5($proc.MainWindowHandle, $proc.Id)
        $connected = Wait-RuneCaption $proc $online $watch
        [RuneWindowProbe]::F5($proc.MainWindowHandle, $proc.Id)
        $closed = Wait-RuneCaption $proc $offline $watch
        if (!$proc.CloseMainWindow() -or !$proc.WaitForExit(8000) -or $proc.ExitCode -ne 0) {
            throw 'Test window did not close normally'
        }
        [pscustomobject]@{
            Trial=$n; WindowDetectedMs=$window; CaptionReadyMs=$title
            F5ConnectedMs=$connected; F5DisconnectedMs=$closed; Sha256=$sha
        }
    } finally {
        if ($child) { Stop-RuneProcess $child }
    }
}
$samples | Export-Csv -LiteralPath $log @runeCsvOptions
$sorted = @($samples | Sort-Object F5ConnectedMs)
[pscustomobject]@{
    FirstF5Ms=$samples[0].F5ConnectedMs
    MedianF5Ms=($sorted[[math]::Floor(($Trials-1)/2)].F5ConnectedMs + $sorted[[math]::Floor($Trials/2)].F5ConnectedMs)/2
    MaxF5Ms=$sorted[-1].F5ConnectedMs
    Trials=$Trials
    Report=$log
}
