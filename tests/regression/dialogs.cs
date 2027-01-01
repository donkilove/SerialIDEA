// Compiled together with desktop.ps1. No inspector socket in this mode.
public sealed partial class RuneDesktopProbe {
    public sealed class DialogWindow {
        public string Step, Title, ClassName;
        public uint ProcessId;
        public int EditId, ButtonId;
        public bool PathChecked, Closed;
    }
    public sealed class DialogReport {
        public bool Restricted, SaveCancelEmpty, Verified;
        public int LocationWarnings, InputBytes, BinaryBytes, ExpectedBytes, ActualBytes;
        public string RxSha256;
        public readonly List<DialogWindow> Windows = new List<DialogWindow>();
    }
    public readonly DialogReport Dialogs = new DialogReport();

    const string Advapi = "advapi32.dll";
    [StructLayout(LayoutKind.Sequential)]
    struct Group { public IntPtr sid; public uint attributes; }
    [DllImport(Advapi, CharSet=CharSet.Unicode, SetLastError=true)]
    static extern bool ConvertStringSecurityDescriptorToSecurityDescriptor(string text, int rev,
        out IntPtr descriptor, IntPtr size);
    [DllImport(Kernel)] static extern IntPtr GetCurrentProcess();
    [DllImport(Kernel)] static extern IntPtr LocalFree(IntPtr ptr);
    [DllImport(Advapi, SetLastError=true)]
    static extern bool OpenProcessToken(IntPtr process, int access, out IntPtr token);
    [DllImport(Advapi, SetLastError=true)]
    static extern bool GetTokenInformation(IntPtr token, int info, IntPtr buffer, int length, out int size);
    [DllImport(Advapi, SetLastError=true)]
    static extern bool SetTokenInformation(IntPtr token, int info, ref IntPtr buffer, int length);
    [DllImport(Advapi, SetLastError=true)]
    static extern bool GetSecurityDescriptorDacl(IntPtr sd, out bool exists, out IntPtr dacl, out bool def);
    [DllImport(Advapi, CharSet=CharSet.Unicode, SetLastError=true)]
    static extern bool ConvertStringSidToSid(string text, out IntPtr sid);
    [DllImport(Advapi, SetLastError=true)]
    static extern bool CreateRestrictedToken(IntPtr token, uint flags, int disable, IntPtr disabled,
        int delete, IntPtr deleted, int count, Group[] restrict, out IntPtr result);
    [DllImport(Advapi)] static extern bool IsTokenRestricted(IntPtr token);
    [DllImport(Advapi, CharSet=CharSet.Unicode, SetLastError=true)]
    static extern bool CreateProcessAsUser(IntPtr token, string exe, StringBuilder line, IntPtr pa,
        IntPtr ta, bool inherit, int flags, byte[] environment, string cwd, ref Startup startup, out Child child);

    // Set only the new restricted token's default DACL. Its own objects need
    // the Restricted Code ACE too, or GUI startup can fail with 0xc0000142.
    static void InitDacl(IntPtr token) {
        string sid;
        using (var identity = System.Security.Principal.WindowsIdentity.GetCurrent())
            sid = identity.User.Value;
        IntPtr sd, acl;
        bool exists, def;
        Check(ConvertStringSecurityDescriptorToSecurityDescriptor(
            "D:P(A;;GA;;;" + sid + ")(A;;GA;;;RC)(A;;GA;;;SY)", 1, out sd, IntPtr.Zero), "Process ACL");
        try {
            Check(GetSecurityDescriptorDacl(sd, out exists, out acl, out def) && exists, "Default DACL");
            Check(SetTokenInformation(token, 6, ref acl, IntPtr.Size), "TokenDefaultDacl");
        } finally { LocalFree(sd); }
    }

    // Environment variables alone do not isolate shell access to the profile.
    // Restrict the current token to standard shared resources, the logon SID
    // (window station) and Restricted Code (the disposable test directory).
    void StartRestricted(string exe, StringBuilder command, byte[] environment, ref Startup startup) {
        Step = "RestrictedLaunch";
        if (mode != "loop") throw new InvalidOperationException("Dialogs requires SIM:LOOP");
        IntPtr token = IntPtr.Zero, limited = IntPtr.Zero, logon = Marshal.AllocHGlobal(256);
        string[] allowed = { "S-1-1-0", "S-1-5-32-545", "S-1-5-12" };
        var groups = new Group[allowed.Length + 1];
        try {
            // TOKEN_QUERY | DUPLICATE | ASSIGN_PRIMARY | ADJUST_DEFAULT
            Check(OpenProcessToken(GetCurrentProcess(), 0x8b, out token), "OpenProcessToken");
            int size;
            Check(GetTokenInformation(token, 28, logon, 256, out size), "TokenLogonSid");
            // TOKEN_GROUPS has one SID_AND_ATTRIBUTES after the aligned count.
            if (Marshal.ReadInt32(logon) != 1) throw new InvalidOperationException("Expected one logon SID");
            groups[allowed.Length].sid = Marshal.ReadIntPtr(logon, IntPtr.Size);
            for (int i = 0; i < allowed.Length; i++)
                Check(ConvertStringSidToSid(allowed[i], out groups[i].sid), "ConvertStringSidToSid");
            Check(CreateRestrictedToken(token, 1, 0, IntPtr.Zero, 0, IntPtr.Zero, groups.Length, groups,
                out limited), "CreateRestrictedToken");
            if (!IsTokenRestricted(limited)) throw new InvalidOperationException("Expected a restricted token");
            InitDacl(limited);
            Check(CreateProcessAsUser(limited, exe, command, IntPtr.Zero, IntPtr.Zero, false, 0x08000400,
                environment, Path.GetDirectoryName(exe), ref startup, out child), "CreateProcessAsUser");
            Dialogs.Restricted = true;
        } finally {
            if (limited != IntPtr.Zero) CloseHandle(limited);
            if (token != IntPtr.Zero) CloseHandle(token);
            for (int i = 0; i < allowed.Length; i++)
                if (groups[i].sid != IntPtr.Zero) LocalFree(groups[i].sid);
            Marshal.FreeHGlobal(logon);
        }
    }

    [DllImport(User, CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr hwnd, StringBuilder name, int size);
    [DllImport(User)] static extern IntPtr GetWindow(IntPtr hwnd, int command);
    [DllImport(User)] static extern int GetDlgCtrlID(IntPtr hwnd);
    [DllImport(User)] static extern IntPtr GetDlgItem(IntPtr hwnd, int id);
    [DllImport(User)] static extern bool IsChild(IntPtr parent, IntPtr hwnd);
    [DllImport(User)] static extern bool EnumChildWindows(IntPtr parent, Visit visit, IntPtr arg);
    [DllImport(User)] static extern bool IsWindowEnabled(IntPtr hwnd);
    [DllImport(User, EntryPoint="SendMessageTimeoutW", CharSet=CharSet.Unicode, SetLastError=true)]
    static extern IntPtr SendText(IntPtr hwnd, int msg, IntPtr w, StringBuilder text,
        int flags, int ms, out IntPtr result);

    static string ClassOf(IntPtr hwnd) {
        var name = new StringBuilder(128);
        GetClassName(hwnd, name, name.Capacity);
        return name.ToString();
    }

    void ClickAt(int x, int y) {
        Sample view = Observe();
        if (!IsWindowEnabled(Owned()) || view.Caption != Title("LOOP") || view.State != "Normal" ||
            view.ClientWidth != Px(1280, view.Dpi) || view.ClientHeight != Px(800, view.Dpi))
            throw new InvalidOperationException("Expected enabled 1280x800 DIP LOOP window");
        int point = Px(x, view.Dpi) | (Px(y, view.Dpi) << 16);
        Post(0x200, 0, point);
        Post(0x201, 1, point);
        Post(0x202, 0, point);
    }

    bool IsDialog(IntPtr hwnd, IntPtr owner) {
        return Owns(hwnd) && IsWindowVisible(hwnd) && ClassOf(hwnd) == "#32770" &&
            GetWindow(hwnd, 4) == owner; // GW_OWNER
    }

    IntPtr FindDialog(IntPtr desktop, IntPtr owner) {
        Alive();
        IntPtr found = IntPtr.Zero;
        int count = 0;
        Check(EnumDesktopWindows(desktop, delegate(IntPtr hwnd, IntPtr arg) {
            if (IsDialog(hwnd, owner)) { found = hwnd; count++; }
            return true;
        }, IntPtr.Zero), "EnumDesktopWindows");
        if (count > 1) throw new InvalidOperationException("Ambiguous dialog");
        return found;
    }

    IntPtr WaitPicker(IntPtr desktop, string title) {
        long end = clock.ElapsedMilliseconds + 12000;
        IntPtr dismissed = IntPtr.Zero, previous = IntPtr.Zero;
        long ready = 0;
        do {
            Thread.Sleep(60);
            IntPtr dialog = FindDialog(desktop, Owned());
            if (dialog != previous) ready = 0;
            previous = dialog;
            if (dialog == IntPtr.Zero || !Owns(dialog) || Text(dialog) != title) continue;
            IntPtr warning = FindDialog(desktop, dialog);
            if (warning != IntPtr.Zero || !IsWindowEnabled(dialog)) ready = 0;
            if (warning != IntPtr.Zero && warning != dismissed) {
                // The shell's initial location can be private to the unrestricted user.
                // Only close this specific notice, never confirm a secondary prompt.
                if (!Owns(warning)) continue;
                string text = Text(warning);
                if (text != "位置不可用" && text != "Location is not available")
                    throw new InvalidOperationException("Unexpected secondary dialog");
                if (!IsDialog(dialog, Owned()) || !IsDialog(warning, dialog))
                    throw new InvalidOperationException("Warning owner changed");
                Check(PostMessage(warning, 0x10, IntPtr.Zero, IntPtr.Zero), "Close location warning");
                dismissed = warning;
                Dialogs.LocationWarnings++;
            } else if (warning == IntPtr.Zero && IsWindowEnabled(dialog) && !IsWindowEnabled(Owned())) {
                // The initial location warning can arrive after the picker first appears.
                if (ready == 0) ready = clock.ElapsedMilliseconds;
                if (clock.ElapsedMilliseconds - ready >= 550) return dialog;
            }
        } while (clock.ElapsedMilliseconds < end);
        throw new TimeoutException("Expected native file dialog: " + title);
    }

    IntPtr Control(IntPtr dialog, IntPtr control, string kind, int id) {
        if (!IsDialog(dialog, Owned()) || !IsWindowEnabled(dialog) || !Owns(control) ||
            !IsChild(dialog, control) || !IsWindowVisible(control) || !IsWindowEnabled(control) ||
            GetDlgCtrlID(control) != id || ClassOf(control) != kind)
            throw new InvalidOperationException("Missing or changed file dialog control: " + kind + " " + id);
        return control;
    }

    void Choose(IntPtr desktop, string step, int y, string title, string path, bool cancel) {
        Step = step;
        ClickAt(145, y);
        IntPtr dialog = WaitPicker(desktop, title);
        if (!IsDialog(dialog, Owned())) throw new InvalidOperationException("Dialog owner changed");
        uint pid;
        GetWindowThreadProcessId(dialog, out pid);
        var item = new DialogWindow { Step = step, Title = Text(dialog), ProcessId = pid, ClassName = ClassOf(dialog) };
        if (item.ProcessId != child.pid || item.Title != title || item.ClassName != "#32770")
            throw new InvalidOperationException("Unexpected native dialog");
        Dialogs.Windows.Add(item);
        IntPtr edit = IntPtr.Zero;
        int count = 0, editId = 0;
        EnumChildWindows(dialog, delegate(IntPtr hwnd, IntPtr arg) {
            if (!Owns(hwnd) || !IsWindowVisible(hwnd) || ClassOf(hwnd) != "Edit") return true;
            // ComboBoxEx32 (Open) or DirectUI's file-name combo (Save).
            int control = GetDlgCtrlID(hwnd);
            if (control == 1148 || control == 1001) {
                edit = hwnd;
                editId = control;
                count++;
            }
            return true;
        }, IntPtr.Zero);
        if (count != 1) throw new InvalidOperationException("Expected one file name editor");
        item.EditId = editId;
        var buffer = new StringBuilder(path, path.Length + 16);
        IntPtr result;
        Check(SendText(Control(dialog, edit, "Edit", editId), 0x0c, IntPtr.Zero, buffer, 0x23, 3000, out result)
            != IntPtr.Zero && result != IntPtr.Zero, "File name WM_SETTEXT");
        Thread.Sleep(150);
        buffer.Clear();
        Check(SendText(Control(dialog, edit, "Edit", editId), 0x0d, new IntPtr(buffer.Capacity), buffer,
            0x23, 3000, out result) != IntPtr.Zero, "File name WM_GETTEXT");
        if (buffer.ToString() != path) throw new InvalidOperationException("File name readback mismatch");
        item.PathChecked = true;
        int id = cancel ? 2 : 1; // IDCANCEL / IDOK
        if (!IsDialog(dialog, Owned()) || Text(dialog) != title)
            throw new InvalidOperationException("Dialog changed before click");
        IntPtr button = Control(dialog, GetDlgItem(dialog, id), "Button", id);
        Check(PostMessage(button, 0xf5, IntPtr.Zero, IntPtr.Zero), "BM_CLICK");
        item.ButtonId = id;
        long end = clock.ElapsedMilliseconds + 10000;
        do {
            Thread.Sleep(60);
            if (FindDialog(desktop, Owned()) == IntPtr.Zero && IsWindowEnabled(Owned())) {
                Wait("Normal", "LOOP", Last.ClientWidth, Last.ClientHeight);
                item.Closed = true;
                return;
            }
        } while (clock.ElapsedMilliseconds < end);
        throw new TimeoutException("Native dialog stayed open");
    }

    const string LoadTitle = "选择要载入的 UTF-8 文本文件", SaveTitle = "保存 RX 原始字节";
    const string Output = "回环 数据.bin", Cancelled = "取消 保存.bin";
    byte[] expected;

    void ExerciseDialogs(IntPtr desktop, Sample start, string dir) {
        Step = "Prepare";
        string outputDir = Directory.CreateDirectory(Path.Combine(dir, "export")).FullName;
        if (Directory.GetFileSystemEntries(outputDir).Length != 0)
            throw new InvalidOperationException("Expected an empty export directory");
        string input = Path.Combine(dir, "中文 样本.txt");
        string other = Path.Combine(dir, "取消 载入.txt");
        string raw = Path.Combine(dir, "原始 数据.bin");
        var text = new StringBuilder();
        for (int i = 0; i < 40; i++) text.Append("串口回环 · 温度 25.5 °C\n");
        text.Append("最后一行");
        byte[] utf8 = Encoding.UTF8.GetBytes(text.ToString());
        File.WriteAllBytes(input, utf8);
        File.WriteAllBytes(other, Encoding.UTF8.GetBytes("取消后不应载入"));
        Dialogs.InputBytes = utf8.Length;
        // End in LF so the isolated simulator's line framing flushes the tail.
        byte[] binary = { 0x00, 0x80, 0xff, 0x55, 0xaa, 0x00, 0x0d, 0x0a };
        File.WriteAllBytes(raw, binary);
        Dialogs.BinaryBytes = binary.Length;
        var wire = new List<byte>();
        for (int i = 0; i < 2; i++) {
            wire.AddRange(utf8);
            wire.Add(13);
            wire.Add(10);
        }
        wire.AddRange(binary);
        expected = wire.ToArray();
        Dialogs.ExpectedBytes = expected.Length;

        // Default 1280x800 layout: third rail button, transfer panel rows
        // (load, send, export-binary) and the composer's primary send button.
        // Allow Rune's next frame and asynchronous file jobs between actions.
        Resize(Px(1280, start.Dpi) + start.WindowWidth - start.ClientWidth,
               Px(800, start.Dpi) + start.WindowHeight - start.ClientHeight);
        Wait("Normal", "LOOP", Px(1280, start.Dpi), Px(800, start.Dpi));
        Thread.Sleep(400);
        ClickAt(22, 147); // transfer
        Thread.Sleep(400);
        Choose(desktop, "Open", 135, LoadTitle, input, false);
        Thread.Sleep(600);
        ClickAt(1180, 700); // send with the default CRLF
        Thread.Sleep(400);
        Choose(desktop, "OpenCancel", 135, LoadTitle, other, true);
        Thread.Sleep(400);
        ClickAt(1180, 700); // cancellation must preserve the same draft
        Thread.Sleep(500);
        Choose(desktop, "SendBinary", 176, "选择要发送的文件", raw, false);
        Thread.Sleep(600);
        Choose(desktop, "SaveCancel", 465, SaveTitle, Path.Combine(outputDir, Cancelled), true);
        Thread.Sleep(400);
        if (Directory.GetFileSystemEntries(outputDir).Length != 0)
            throw new InvalidDataException("Cancel wrote a file");
        Dialogs.SaveCancelEmpty = true;
        string output = Path.Combine(outputDir, Output);
        Choose(desktop, "Save", 465, SaveTitle, output, false);
        long end = clock.ElapsedMilliseconds + 6000;
        while (!File.Exists(output)) {
            Alive();
            if (clock.ElapsedMilliseconds >= end) throw new TimeoutException("No binary export");
            Thread.Sleep(50);
        }
    }

    void CheckDialogs(string dir) {
        // The app joins its file workers on close. Check again for late writes.
        Step = "CheckBytes";
        string outputDir = Path.Combine(dir, "export");
        string[] files = Directory.GetFileSystemEntries(outputDir);
        if (files.Length != 1 || files[0] != Path.Combine(outputDir, Output))
            throw new InvalidDataException("Unexpected export or missing RX file");
        byte[] actual = File.ReadAllBytes(files[0]);
        Dialogs.ActualBytes = actual.Length;
        using (var sha = System.Security.Cryptography.SHA256.Create())
            Dialogs.RxSha256 = BitConverter.ToString(sha.ComputeHash(actual)).Replace("-", "");
        if (actual.Length != expected.Length) throw new InvalidDataException("Wrong RX byte count: " + actual.Length);
        for (int i = 0; i < actual.Length; i++)
            if (actual[i] != expected[i]) throw new InvalidDataException("RX mismatch at offset " + i);
        Dialogs.Verified = true;
    }
}
