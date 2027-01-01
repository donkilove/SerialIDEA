#Requires -Version 5.1
# Exercise a local SerialIDEA EXE on a private, never displayed Win32 desktop.
[CmdletBinding()]
param(
    [string]$ExePath,
    [ValidateSet('Desktop', 'Minimized', 'Dialogs')][string]$Check = 'Desktop',
    [ValidateRange(3, 30)][int]$Seconds = 15,
    [ValidateRange(0, 999)][int]$StopDelayMs = 0
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot '../stress/process.ps1')
$timed = $Check -eq 'Minimized'
$dialogs = $Check -eq 'Dialogs'
if (!$timed -and ($PSBoundParameters.ContainsKey('Seconds') -or $PSBoundParameters.ContainsKey('StopDelayMs'))) {
    throw 'Seconds and StopDelayMs require -Check Minimized.'
}
if (!$PSBoundParameters.ContainsKey('ExePath')) {
    $build = if ($timed -or $dialogs) { 'debug' } else { 'portable' }
    $ExePath = Join-Path $PSScriptRoot "../../target/$build/serialidea-rune.exe"
}
if (!$env:SystemRoot -or ![Environment]::Is64BitProcess) {
    throw 'Run with 64-bit Windows PowerShell or pwsh on Windows.'
}

# ProcessStartInfo does not expose STARTUPINFO.lpDesktop. Hidden alone cannot
# prevent a GUI program from activating a window when it shows its first frame.
# Load the optional native-dialog helper only on request. Both variants can
# coexist in one PowerShell session, in either invocation order.
$probeType = if ($dialogs) { 'NativeDialogs.RuneDesktopProbe' } else { 'RuneDesktopProbe' }
if (!($probeType -as [type])) {
    $source = @'
using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.IO.Pipes;
using System.Runtime.InteropServices;
using System.Runtime.Serialization.Json;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;

public sealed partial class RuneDesktopProbe {
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    struct Startup {
        public int size;
        public IntPtr reserved;
        public string desktop;
        public IntPtr title;
        public int x, y, width, height, columns, rows, fill, flags;
        public short show, bytes;
        public IntPtr data, stdin, stdout, stderr;
    }
    [StructLayout(LayoutKind.Sequential)]
    struct Child {
        public IntPtr process, thread;
        public uint pid, tid;
    }
    [StructLayout(LayoutKind.Sequential)]
    struct Rect { public int left, top, right, bottom; }
    [StructLayout(LayoutKind.Sequential)]
    struct MinMax {
        public int x, y, maxWidth, maxHeight, maxX, maxY;
        public int minTrackWidth, minTrackHeight, maxTrackWidth, maxTrackHeight;
    }

    const string User = "user32.dll", Kernel = "kernel32.dll";
    delegate bool Visit(IntPtr hwnd, IntPtr context);
    [DllImport(User, CharSet=CharSet.Unicode, SetLastError=true)]
    static extern IntPtr CreateDesktop(string name, IntPtr device, IntPtr mode, int flags, int access, IntPtr sa);
    [DllImport(User, SetLastError=true)] static extern bool CloseDesktop(IntPtr desktop);
    [DllImport(User, SetLastError=true)] static extern bool SetThreadDesktop(IntPtr desktop);
    [DllImport(User, SetLastError=true)] static extern bool EnumDesktopWindows(IntPtr desktop, Visit visit, IntPtr arg);
    [DllImport(User, SetLastError=true)] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
    [DllImport(Kernel, CharSet=CharSet.Unicode, SetLastError=true)]
    static extern bool CreateProcess(string exe, StringBuilder line, IntPtr pa, IntPtr ta, bool inherit,
        int flags, byte[] environment, string cwd, ref Startup startup, out Child child);
    [DllImport(Kernel)] static extern bool CloseHandle(IntPtr handle);
    [DllImport(Kernel, SetLastError=true)] static extern int WaitForSingleObject(IntPtr handle, int ms);
    [DllImport(Kernel, SetLastError=true)] static extern bool GetExitCodeProcess(IntPtr process, out int code);
    [DllImport(Kernel, SetLastError=true)] static extern bool TerminateProcess(IntPtr process, int code);
    [DllImport(User)] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport(User, CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr hwnd, StringBuilder text, int size);
    [DllImport(User)] static extern uint GetDpiForWindow(IntPtr hwnd);
    [DllImport(User)] static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport(User)] static extern bool IsIconic(IntPtr hwnd);
    [DllImport(User)] static extern bool IsZoomed(IntPtr hwnd);
    [DllImport(User, SetLastError=true)] static extern bool GetWindowRect(IntPtr hwnd, out Rect rect);
    [DllImport(User, SetLastError=true)] static extern bool GetClientRect(IntPtr hwnd, out Rect rect);
    [DllImport(User, SetLastError=true)] static extern bool ShowWindowAsync(IntPtr hwnd, int command);
    [DllImport(User, SetLastError=true)]
    static extern bool SetWindowPos(IntPtr hwnd, IntPtr after, int x, int y, int w, int h, int flags);
    [DllImport(User, EntryPoint="PostMessageW", SetLastError=true)]
    static extern bool PostMessage(IntPtr hwnd, int msg, IntPtr w, IntPtr l);
    [DllImport(User, EntryPoint="SendMessageTimeoutW", SetLastError=true)]
    static extern IntPtr SendMessageTimeout(IntPtr hwnd, int msg, IntPtr w, ref MinMax info,
        int flags, int ms, out IntPtr result);

    public sealed class Sample {
        public string Mode, Step, State, Caption;
        public uint ProcessId, Dpi;
        public int ClientWidth, ClientHeight, WindowWidth, WindowHeight, MinTrackWidth, MinTrackHeight;
        public long ElapsedMs;
        public int? ExitCode;
    }
    public readonly List<Sample> Samples = new List<Sample>();
    public string Step = "Launch";
    public int? ExitCode;
    public uint ProcessId { get { return child.pid; } }
    public long? CloseMs;
    public bool Forced;
    public Sample Last;
    readonly Stopwatch clock = new Stopwatch();
    Child child;
    IntPtr window;
    string mode;

    static void Check(bool ok, string operation) {
        if (!ok) {
            int code = Marshal.GetLastWin32Error();
            throw new Win32Exception(code, operation + " failed (Win32 " + code + ")");
        }
    }
    bool Exited(int ms) {
        int wait = WaitForSingleObject(child.process, ms);
        Check(wait == 0 || wait == 258, "Waiting for child");
        if (wait != 0) return false;
        int code;
        Check(GetExitCodeProcess(child.process, out code), "GetExitCodeProcess");
        ExitCode = code;
        return true;
    }
    void Alive() {
        if (Exited(0)) throw new InvalidOperationException("Unexpected child exit: " + ExitCode);
    }
    bool Owns(IntPtr hwnd) {
        uint pid;
        return hwnd != IntPtr.Zero && GetWindowThreadProcessId(hwnd, out pid) != 0 && pid == child.pid;
    }
    // Recheck both the original process handle and the HWND owner for EACH call,
    // including each individual mouse message, the response probe and WM_CLOSE.
    IntPtr Owned() {
        Alive();
        if (!Owns(window)) throw new InvalidOperationException("Window owner changed");
        return window;
    }
    static string Text(IntPtr hwnd) {
        var text = new StringBuilder(256);
        GetWindowText(hwnd, text, text.Capacity);
        return text.ToString();
    }
    string Title(string port) {
        return "SerialIDEA \u00b7 SIM:" + port + " \u00b7 " +
            (mode == "idle" ? "\u672a\u8fde\u63a5" : "\u5df2\u8fde\u63a5");
    }
    void FindWindow(IntPtr desktop, string port) {
        Step = "Startup";
        while (clock.ElapsedMilliseconds < 30000) {
            Alive();
            // An empty desktop can return false with ERROR_SUCCESS during startup.
            bool enumerated = EnumDesktopWindows(desktop, delegate(IntPtr hwnd, IntPtr arg) {
                if (Owns(hwnd) && Text(hwnd) == Title(port)) window = hwnd;
                return true;
            }, IntPtr.Zero);
            Check(enumerated || Marshal.GetLastWin32Error() == 0, "EnumDesktopWindows");
            if (window != IntPtr.Zero) return;
            Thread.Sleep(30);
        }
        throw new TimeoutException("Missing simulated " + port + " window on private desktop");
    }

    void Post(int message, int w, int l) {
        Check(PostMessage(Owned(), message, new IntPtr(w), new IntPtr(l)), "PostMessage");
    }
    MinMax Tracking() {
        var info = new MinMax();
        IntPtr result;
        // WM_GETMINMAXINFO also provides a bounded round trip through Rune's
        // window procedure. SMTO_BLOCK | ABORTIFHUNG | ERRORONEXIT.
        Check(SendMessageTimeout(Owned(), 0x24, IntPtr.Zero, ref info, 0x23, 3000, out result)
              != IntPtr.Zero, "WM_GETMINMAXINFO");
        return info;
    }
    Sample Observe() {
        Rect outer, client;
        Check(GetWindowRect(Owned(), out outer), "GetWindowRect");
        Check(GetClientRect(Owned(), out client), "GetClientRect");
        var sample = new Sample {
            Mode = mode, Step = Step, ProcessId = child.pid, Dpi = GetDpiForWindow(Owned()),
            State = !IsWindowVisible(Owned()) ? "Hidden" : IsIconic(Owned()) ? "Minimized" :
                IsZoomed(Owned()) ? "Maximized" : "Normal",
            WindowWidth = outer.right - outer.left, WindowHeight = outer.bottom - outer.top,
            ClientWidth = client.right, ClientHeight = client.bottom,
            Caption = Text(Owned()), ElapsedMs = clock.ElapsedMilliseconds
        };
        if (sample.Dpi == 0) throw new InvalidOperationException("No window DPI");
        return sample;
    }
    Sample Wait(string state, string port, int width = 0, int height = 0) {
        var deadline = clock.ElapsedMilliseconds + 8000;
        do {
            Thread.Sleep(40);
            Last = Observe();
            if (Last.State != state || Last.Caption != Title(port)) continue;
            if (width != 0 && (Last.ClientWidth != width || Last.ClientHeight != height)) continue;
            if (state != "Minimized" && (Last.ClientWidth <= 0 || Last.ClientHeight <= 0)) continue;
            MinMax track = Tracking();
            Last.MinTrackWidth = track.minTrackWidth;
            Last.MinTrackHeight = track.minTrackHeight;
            Samples.Add(Last);
            return Last;
        } while (clock.ElapsedMilliseconds < deadline);
        throw new TimeoutException(String.Format("Expected {0} {1} {2}x{3}, got {4} '{5}' {6}x{7}",
            state, Title(port), width, height, Last.State, Last.Caption, Last.ClientWidth, Last.ClientHeight));
    }
    void Resize(int w, int h) {
        // SWP_ASYNCWINDOWPOS | NOACTIVATE | NOZORDER | NOMOVE
        Check(SetWindowPos(Owned(), IntPtr.Zero, 0, 0, w, h, 0x4016), "SetWindowPos");
    }
    static int Px(int dip, uint dpi) {
        return (int)Math.Round(dip * dpi / 96.0, MidpointRounding.AwayFromZero);
    }
    void Tabs(Sample normal) {
        // Geometry::fit + tabs() at 1280 DIP in the isolated default layout:
        // rail 44 + left pane 262 + splitter 6, stride (924 - 104) / 5.
        // Stay inside the label, away from the close button. No cursor movement.
        string[] names = { "WAVE", "FAST", "AT", "LOOP", "FLOAT" };
        for (int n = 1; n <= names.Length; n++) {
            int index = n % names.Length;
            Step = "Tab-" + names[index];
            int point = Px(312 + index * 164 + 60, normal.Dpi) | (Px(63, normal.Dpi) << 16);
            Post(0x200, 0, point); // WM_MOUSEMOVE
            Post(0x201, 1, point); // WM_LBUTTONDOWN
            Post(0x202, 0, point); // WM_LBUTTONUP
            Wait("Normal", names[index], normal.ClientWidth, normal.ClientHeight);
        }
    }
    void Exercise(Sample start) {
        Step = "Minimize";
        Check(ShowWindowAsync(Owned(), 7), "SW_SHOWMINNOACTIVE");
        Wait("Minimized", "WAVE");
        Step = "RestoreMinimized";
        Check(ShowWindowAsync(Owned(), 4), "SW_SHOWNOACTIVATE");
        Sample normal = Wait("Normal", "WAVE", start.ClientWidth, start.ClientHeight);

        Step = "Shrink";
        int frameW = normal.WindowWidth - normal.ClientWidth;
        int frameH = normal.WindowHeight - normal.ClientHeight;
        uint dpi = normal.Dpi;
        Resize(Px(1080, dpi) + frameW, Px(700, dpi) + frameH);
        Wait("Normal", "WAVE", Px(1080, dpi), Px(700, dpi));
        Step = "Maximize";
        Post(0x112, 0xf030, 0); // WM_SYSCOMMAND / SC_MAXIMIZE, private desktop only
        Wait("Maximized", "WAVE");
        Step = "RestoreMaximized";
        Check(ShowWindowAsync(Owned(), 4), "SW_SHOWNOACTIVATE");
        normal = Wait("Normal", "WAVE", Px(1080, dpi), Px(700, dpi));

        Step = "Minimum";
        if (normal.MinTrackWidth != Px(960, dpi) + frameW || normal.MinTrackHeight != Px(620, dpi) + frameH)
            throw new InvalidOperationException(String.Format(
                "Expected a 960x620 DIP minimum at {0} DPI, got {1}x{2} client pixels",
                dpi, normal.MinTrackWidth - frameW, normal.MinTrackHeight - frameH));
        // SetWindowPos can bypass interactive tracking constraints. Verify
        // the declared track size AND the client area at that exact size.
        Resize(normal.MinTrackWidth, normal.MinTrackHeight);
        Wait("Normal", "WAVE", Px(960, dpi), Px(620, dpi));
        Step = "Grow";
        Resize(Px(1280, dpi) + frameW, Px(800, dpi) + frameH);
        normal = Wait("Normal", "WAVE", Px(1280, dpi), Px(800, dpi));
        if (mode == "all") Tabs(normal);
    }

    void Close() {
        Step = "Close";
        long requested = clock.ElapsedMilliseconds;
        Post(0x10, 0, 0); // WM_CLOSE
        if (!Exited(10000)) throw new TimeoutException("WM_CLOSE did not stop the child");
        CloseMs = clock.ElapsedMilliseconds - requested;
        if (ExitCode != 0) throw new InvalidOperationException("Exit code " + ExitCode);
        Samples.Add(new Sample { Mode = mode, Step = Step, State = "Exited", ProcessId = child.pid,
            ElapsedMs = clock.ElapsedMilliseconds, ExitCode = ExitCode });
    }

    void Probe(IntPtr desktop, string name, string exe, byte[] environment) {
        // Only this fresh worker thread joins the private desktop. The user's
        // input desktop and PowerShell's original thread are never switched.
        Check(SetThreadDesktop(desktop), "SetThreadDesktop");
        Check(SetThreadDpiAwarenessContext(new IntPtr(-4)) != IntPtr.Zero, "Per-monitor DPI v2");
        var startup = new Startup {
            size = Marshal.SizeOf(typeof(Startup)), desktop = name,
            flags = 1, show = 0 // STARTF_USESHOWWINDOW, SW_HIDE
        };
        var command = new StringBuilder("\"" + exe + "\" --simulate=" + mode);
        clock.Start();
        // CREATE_NO_WINDOW | CREATE_UNICODE_ENVIRONMENT. No inherited handles.
#if NATIVE_DIALOGS
        // An inspector socket makes Rune substitute virtual file dialogs.
        StartRestricted(exe, command, environment, ref startup);
#else
        if (mode == "loop") command.Append(@" --inspect-background --inspect-socket \\.\pipe\" + name);
        Check(CreateProcess(exe, command, IntPtr.Zero, IntPtr.Zero, false, 0x08000400,
            environment, Path.GetDirectoryName(exe), ref startup, out child), "CreateProcess");
#endif
        CloseHandle(child.thread);
        try {
            string port = mode == "loop" ? "LOOP" : "WAVE";
            FindWindow(desktop, port);
            if (!IsWindowVisible(Owned()))
                Check(ShowWindowAsync(Owned(), 4), "SW_SHOWNOACTIVATE");
            Sample start = Wait("Normal", port);
#if NATIVE_DIALOGS
            ExerciseDialogs(desktop, start, Path.GetDirectoryName(exe));
#else
            if (mode == "loop") ExerciseTimer(name, start);
            else Exercise(start);
#endif
            Close();
#if NATIVE_DIALOGS
            CheckDialogs(Path.GetDirectoryName(exe));
#else
            if (mode == "loop") CheckHistory(Path.Combine(Path.GetDirectoryName(exe), "loop.txt"));
#endif
        } finally {
            try {
                if (!Exited(0)) {
                    Forced = true;
                    Check(TerminateProcess(child.process, 1) || Exited(0), "Stopping owned child");
                    if (!Exited(5000)) throw new TimeoutException("Child cleanup timed out");
                }
            } finally { CloseHandle(child.process); }
        }
    }

    public void Run(string exe, string simulation, byte[] environment) {
        if (simulation != "idle" && simulation != "all" && simulation != "loop")
            throw new ArgumentException("simulation");
        mode = simulation;
        string name = "RuneQA-" + Guid.NewGuid().ToString("N");
        // READOBJECTS | CREATEWINDOW | CREATEMENU | ENUMERATE | WRITEOBJECTS.
        // No DESKTOP_SWITCHDESKTOP access, and no fallback to the user's desktop.
        IntPtr desktop = CreateDesktop(name, IntPtr.Zero, IntPtr.Zero, 0, 0xc7, IntPtr.Zero);
        Check(desktop != IntPtr.Zero, "CreateDesktop");
        try {
            Exception failure = null;
            var worker = new Thread(delegate() {
                try { Probe(desktop, name, exe, environment); }
                catch (Exception error) { failure = error; }
            });
            worker.Start();
            worker.Join();
            if (failure != null)
                throw new InvalidOperationException(mode + "/" + Step + ": " + failure.Message, failure);
        } finally { Check(CloseDesktop(desktop), "CloseDesktop"); }
    }
}
'@
    $references = @{}
    if ($PSVersionTable.PSVersion.Major -lt 6) {
        $references.ReferencedAssemblies = 'System', 'System.Core', 'System.Runtime.Serialization', 'System.Xml'
    }
    if ($dialogs) {
        $dialogSource = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'dialogs.cs') -Encoding UTF8 -Raw
        $source = '#define NATIVE_DIALOGS', 'namespace NativeDialogs {', $source, $dialogSource, '}' -join [Environment]::NewLine
    } else {
        $timerSource = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'minimized.cs') -Encoding UTF8 -Raw
        $source += [Environment]::NewLine + $timerSource
    }
    Add-Type -TypeDefinition $source @references
}

$run = New-RuneRunDirectory $Check.ToLowerInvariant()
$copy = Join-Path $run 'bin/serialidea-rune.exe'
$csv = Join-Path $run 'desktop.csv'
$result = [ordered]@{
    Status = 'Interrupted'
    Error = $null
    Directory = $run
    Sha256 = $null
    PowerShell = $PSVersionTable.PSVersion.ToString()
    Windows = [Environment]::OSVersion.VersionString
    Runs = @()
}
try {
    $exe = Get-Item -LiteralPath $ExePath
    if ($exe.PSIsContainer -or $exe.Extension -ne '.exe') { throw 'Specify a local SerialIDEA EXE.' }
    [IO.File]::Copy($exe.FullName, $copy)
    $result.Sha256 = (Get-FileHash -LiteralPath $copy -Algorithm SHA256).Hash
    [IO.File]::WriteAllText((Join-Path $run 'SHA256SUMS.txt'),
        "$($result.Sha256)  $($exe.Name)" + [Environment]::NewLine, [Text.UTF8Encoding]::new($false))

    if ($dialogs) {
        # The extra access check on the restricted token needs a matching
        # inherited ACE only here, under this run's private directory.
        $acl = Get-Acl -LiteralPath $run
        $restricted = [Security.Principal.SecurityIdentifier]::new('S-1-5-12')
        $acl.AddAccessRule([Security.AccessControl.FileSystemAccessRule]::new(
            $restricted, 'Modify', 'ContainerInherit,ObjectInherit', 'None', 'Allow'))
        Set-Acl -LiteralPath $run -AclObject $acl
    }
    $modes = if ($timed -or $dialogs) { 'loop' } else { 'idle', 'all' }
    foreach ($mode in $modes) {
        $envMap = Get-RuneIsolatedEnvironment $run
        $envMap.USERPROFILE = Join-Path $envMap.USERPROFILE $mode
        $envMap.TEMP = $envMap.TMP = Join-Path $envMap.TEMP $mode
        $envMap.APPDATA = Join-Path $envMap.USERPROFILE 'Roaming'
        $envMap.LOCALAPPDATA = Join-Path $envMap.USERPROFILE 'Local'
        if ($dialogs) {
            $envMap.ProgramData = Join-Path $run 'ProgramData'
            $envMap.PUBLIC = Join-Path $run 'Public'
            foreach ($folder in 'Desktop', 'Documents') {
                [void][IO.Directory]::CreateDirectory((Join-Path $envMap.USERPROFILE $folder))
            }
        }
        foreach ($path in $envMap.Values) { [void][IO.Directory]::CreateDirectory($path) }
        $envMap.SystemRoot = $env:SystemRoot
        $envMap.WINDIR = $env:SystemRoot
        $envMap.PATH = [Environment]::SystemDirectory + ';' + $env:SystemRoot
        # Explicit double-NUL terminated Unicode environment for the child only.
        $entries = foreach ($key in ($envMap.Keys | Sort-Object)) { "$key=$($envMap[$key])" }
        $block = [Text.Encoding]::Unicode.GetBytes(($entries -join [char]0) + [char]0 + [char]0)
        $probe = ($probeType -as [type])::new()
        if ($dialogs) { $result.Dialogs = $probe.Dialogs }
        if ($timed) {
            $probe.Timer.Seconds = $Seconds
            $probe.Timer.StopDelayMs = $StopDelayMs
            $result.Timer = $probe.Timer
        }
        try {
            $probe.Run($copy, $mode, $block)
            if ($timed) {
                $timer = $probe.Timer
                $probe.Step = 'CheckVolume'
                if (!$timer.VolumePassed) {
                    throw "Expected $($timer.ExpectedBytes) bytes +/-10%, observed TX $($timer.TxDelta), RX $($timer.RxDelta)."
                }
                if ($timer.MaxTxGapMs -ge 1000) { throw "No TX for $($timer.MaxTxGapMs) ms while minimized." }
                $probe.Step = 'CheckRates'
                if (!$timer.WithinOneSecond) {
                    throw "LOOP rates reached zero after $($timer.ZeroMs) ms (limit 1000 ms, last TX to zero $($timer.LastTxToZeroMs) ms)."
                }
            }
        } finally {
            $result.Runs += [ordered]@{
                Mode = $mode
                ProcessId = $probe.ProcessId
                Step = $probe.Step
                CloseMs = $probe.CloseMs
                ExitCode = $probe.ExitCode
                Forced = $probe.Forced
                LastWindow = $probe.Last
                Samples = $probe.Samples.ToArray()
            }
            if ($probe.Samples.Count) {
                $probe.Samples | Export-Csv -LiteralPath $csv -Append @runeCsvOptions
            }
            if ($timed -and $probe.Timer.Readings.Count) {
                $probe.Timer.Readings | Export-Csv -LiteralPath (Join-Path $run 'rates.csv') @runeCsvOptions
            }
            foreach ($profilePath in $envMap.APPDATA, $envMap.LOCALAPPDATA, $envMap.USERPROFILE) {
                Assert-RuneProfileUntouched $profilePath
            }
        }
    }
    $result.Status = 'Passed'
} catch {
    $result.Error = $_.Exception.Message
    $result.Status = 'Failed'
    throw
} finally {
    Write-RuneJson (Join-Path $run 'summary.json') $result
    if ([IO.File]::Exists($copy)) { Remove-Item -LiteralPath $copy -Force }
}
[pscustomobject]$result
