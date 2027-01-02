// Compiled with desktop.ps1 on Windows PowerShell 5.1 and pwsh. Rune's live
// inspector drives the real controls without OS input, clipboard or file dialogs.
public sealed partial class RuneDesktopProbe {
    public sealed class Reading {
        public string Step;
        public long ElapsedMs, Frame;
        public int Tx, Rx, TxRate, RxRate, LostBytes, SkippedBatches;
        public int? ExpiredFrames;
        public bool Running;
    }
    public sealed class TimerReport {
        public int Seconds, StopDelayMs, IntervalMs = 50;
        public long MinimizedMs, StopClickMs, LastChangeMs, StoppedMs, LastNonzeroMs, ZeroMs, LastTxToZeroMs;
        public int TxDelta, RxDelta, UiTxDelta, UiRxDelta;
        public long MaxTxGapMs;
        public double ExpectedBytes { get { return MinimizedMs / (double)IntervalMs; } }
        public bool VolumePassed { get {
            return Seconds > 0 && MinimizedMs >= Seconds * 1000 && Math.Abs(TxDelta - ExpectedBytes) <= ExpectedBytes * 0.1
                && Math.Abs(RxDelta - ExpectedBytes) <= ExpectedBytes * 0.1;
        } }
        public string MinimizedFromLocal, MinimizedUntilLocal, StopClickLocal, LastTxLocal, LastRxLocal, ZeroLocal;
        public bool WithinOneSecond { get { return ZeroMs > 0 && ZeroMs <= 1000; } }
        public readonly List<Reading> Readings = new List<Reading>();
    }
    public readonly TimerReport Timer = new TimerReport();
    static string LocalTime() { return DateTime.Now.ToString("HH:mm:ss.fff", System.Globalization.CultureInfo.InvariantCulture); }

    // Only the fields needed from Rune's newline-delimited JSON-RPC replies.
    public sealed class Element { public string text, label; }
    public sealed class Result {
        public long frame;
        public int dispatched;
        public Element[] candidates;
    }
    public sealed class RpcError { public string message; }
    public sealed class Reply { public int id; public Result result; public RpcError error; }

    [DllImport(Kernel, SetLastError=true)]
    static extern bool GetNamedPipeServerProcessId(Microsoft.Win32.SafeHandles.SafePipeHandle pipe, out uint pid);

    sealed class Inspector : IDisposable {
        readonly NamedPipeClientStream pipe;
        readonly StreamReader reader;
        readonly StreamWriter writer;
        readonly DataContractJsonSerializer json = new DataContractJsonSerializer(typeof(Reply));
        int id;

        public Inspector(string name, uint pid) {
            pipe = new NamedPipeClientStream(".", name, PipeDirection.InOut, PipeOptions.Asynchronous);
            try {
                pipe.Connect(5000);
                uint server;
                Check(GetNamedPipeServerProcessId(pipe.SafePipeHandle, out server), "Inspector PID");
                if (server != pid) throw new InvalidOperationException("Wrong inspector process");
                reader = new StreamReader(pipe, Encoding.UTF8);
                writer = new StreamWriter(pipe, new UTF8Encoding(false)) { AutoFlush = true };
            } catch { pipe.Dispose(); throw; }
        }
        public void Dispose() { pipe.Dispose(); }

        // All parameters below are fixed test literals. Limit each I/O wait even
        // if the child stops processing messages partway through the exercise.
        Result Call(string method, string parameters) {
            string line = "{'jsonrpc':'2.0','id':" + (++id) + ",'method':'" + method +
                "','params':{" + parameters + "}}";
            if (!writer.WriteLineAsync(line.Replace('\'', '"')).Wait(5000))
                throw new TimeoutException("Inspector write: " + method);
            var incoming = reader.ReadLineAsync();
            if (!incoming.Wait(5000)) throw new TimeoutException("Inspector read: " + method);
            if (incoming.Result == null) throw new EndOfStreamException("Inspector closed");
            Reply reply;
            using (var bytes = new MemoryStream(Encoding.UTF8.GetBytes(incoming.Result)))
                reply = (Reply)json.ReadObject(bytes);
            if (reply.error != null) throw new InvalidOperationException(method + ": " + reply.error.message);
            if (reply.id != id || reply.result == null) throw new InvalidDataException("Unexpected inspector reply");
            return reply.result;
        }
        public Result Find(string query) { return Call("find", query); }
        public void Input(string events) {
            if (Call("input", "'events':[" + events + "],'timeout':3").dispatched == 0)
                throw new InvalidOperationException("No input dispatched");
        }
        public void Click(string key) { Input("{'key':'" + key + "'}"); }
        public Element Control(string key) {
            var matches = Find("'key':'" + key + "'").candidates;
            if (matches.Length != 1) throw new InvalidDataException("Missing or ambiguous control: " + key);
            return matches[0];
        }
    }

    Reading ReadStatus(Inspector inspector) {
        if (Text(Owned()) != Title("LOOP") || !IsWindowVisible(Owned()) || IsIconic(Owned()))
            throw new InvalidOperationException("Expected a restored connected LOOP window");
        var found = inspector.Find("'within':'status-bar','role':'text'");
        var r = new Reading { Step = Step, ElapsedMs = clock.ElapsedMilliseconds, Frame = found.frame,
            Tx = -1, Rx = -1 };
        foreach (var item in found.candidates) {
            string text = item.text ?? "";
            var counter = Regex.Match(text, @"^(TX|RX) (\d+) B\s+(\d+) B/s$");
            if (counter.Success) {
                int total = int.Parse(counter.Groups[2].Value), rate = int.Parse(counter.Groups[3].Value);
                if (counter.Groups[1].Value == "TX") { r.Tx = total; r.TxRate = rate; }
                else { r.Rx = total; r.RxRate = rate; }
            }
            if (text == "定时发送") r.Running = true;
            var loss = Regex.Match(text, @"^(丢失|界面跳过|累计淘汰) (\d+) ");
            if (loss.Success) {
                int count = int.Parse(loss.Groups[2].Value);
                switch (loss.Groups[1].Value) {
                    case "丢失": r.LostBytes = count; break;
                    case "界面跳过": r.SkippedBatches = count; break;
                    case "累计淘汰": r.ExpiredFrames = count; break;
                }
            }
        }
        if (r.Tx < 0 || r.Rx < 0) throw new InvalidDataException("Missing LOOP byte counters or rates");
        Timer.Readings.Add(r);
        return r;
    }

    Reading WaitRunning(Inspector inspector, Reading previous) {
        long deadline = clock.ElapsedMilliseconds + 6000;
        do {
            Reading r = ReadStatus(inspector);
            if (r.Running && r.Tx > previous.Tx && r.Rx > previous.Rx && r.TxRate > 0 && r.RxRate > 0)
                return r;
            Thread.Sleep(30);
        } while (clock.ElapsedMilliseconds < deadline);
        throw new TimeoutException("Missing active timer, increasing counts or nonzero LOOP rates");
    }

    void HoldMinimized(Sample start) {
        Step = "Minimize";
        Check(ShowWindowAsync(Owned(), 7), "SW_SHOWMINNOACTIVE");
        Wait("Minimized", "LOOP");
        Step = "HoldMinimized";
        // Keep Rune passive here. No inspector queries or synthetic frames.
        Timer.MinimizedFromLocal = LocalTime();
        long begin = clock.ElapsedMilliseconds;
        long end = begin + Timer.Seconds * 1000;
        while (clock.ElapsedMilliseconds < end) {
            Thread.Sleep((int)Math.Min(100, Math.Max(1, end - clock.ElapsedMilliseconds)));
            if (!IsIconic(Owned())) throw new InvalidOperationException("LOOP restored early");
        }
        Last = Observe();
        if (Last.State != "Minimized" || Last.Caption != Title("LOOP"))
            throw new InvalidOperationException("LOOP left its minimized connected state");
        Samples.Add(Last);
        Timer.MinimizedMs = Last.ElapsedMs - begin;
        Timer.MinimizedUntilLocal = LocalTime();
        Step = "RestoreMinimized";
        Check(ShowWindowAsync(Owned(), 4), "SW_SHOWNOACTIVATE");
        Wait("Normal", "LOOP", start.ClientWidth, start.ClientHeight);
    }

    void StopTimer(Inspector inspector, Reading previous) {
        Step = "StopTimer";
        if (!previous.Running || previous.TxRate == 0 || previous.RxRate == 0)
            throw new InvalidOperationException("LOOP stopped before the stop click");
        Timer.LastChangeMs = previous.ElapsedMs;
        Timer.StopClickLocal = LocalTime();
        Timer.StopClickMs = clock.ElapsedMilliseconds;
        inspector.Click("auto-send");
        long deadline = Timer.StopClickMs + 4000;
        do {
            Reading r = ReadStatus(inspector);
            long delay = r.ElapsedMs - Timer.StopClickMs;
            if (r.Tx != previous.Tx || r.Rx != previous.Rx) {
                // A batch already sent can reach the UI after AutoSendState.
                // Check actual TX timestamps against the observed stop below.
                if (r.Tx < previous.Tx || r.Rx < previous.Rx)
                    throw new InvalidOperationException("LOOP counters decreased");
                Timer.LastChangeMs = r.ElapsedMs;
            }
            if (r.TxRate != 0 || r.RxRate != 0) Timer.LastNonzeroMs = delay;
            if (!r.Running) {
                if (Timer.StoppedMs == 0) Timer.StoppedMs = r.ElapsedMs;
                if (r.TxRate == 0 && r.RxRate == 0) {
                    if (Timer.ZeroMs == 0) {
                        Timer.ZeroMs = delay;
                        Timer.ZeroLocal = LocalTime();
                    }
                    if (r.Tx == r.Rx && r.ElapsedMs - Timer.LastChangeMs >= 300 &&
                        delay >= Math.Max(1250, Timer.ZeroMs + 300)) return;
                } else if (Timer.ZeroMs != 0) throw new InvalidOperationException("Rates rebounded");
            } else if (Timer.StoppedMs != 0) throw new InvalidOperationException("Timer restarted");
            previous = r;
            Thread.Sleep(25);
        } while (clock.ElapsedMilliseconds < deadline);
        throw new TimeoutException("Expected a stopped timer, equal stable totals and zero TX/RX rates");
    }

    void ExerciseTimer(string name, Sample start) {
        Step = "ConfigureTimer";
        using (var inspector = new Inspector(name, child.pid)) {
            // Open the ending dropdown and pick "无结束符".
            if (inspector.Control("ending").label != "行结束符 无结束符") {
                inspector.Click("ending");
                inspector.Click("ending-0");
            }
            inspector.Input("{'focus_key':'payload'},{'type':'type','text':'A'}");
            inspector.Input("{'focus_key':'interval'},{'type':'key','name':'a','cmd':true}," +
                "{'type':'type','text':'50'}");
            var initial = ReadStatus(inspector);
            if (initial.Running || initial.Tx != 0 || initial.Rx != 0 || initial.TxRate != 0 || initial.RxRate != 0 ||
                inspector.Control("ending").label != "行结束符 无结束符" ||
                inspector.Control("interval").text != "50" || inspector.Control("payload").text != "A")
                throw new InvalidOperationException("Expected empty LOOP with A, no ending and 50 ms");

            Step = "StartTimer";
            inspector.Click("auto-send");
            Reading before = WaitRunning(inspector, initial);
            HoldMinimized(start);
            Reading after = WaitRunning(inspector, before);
            Timer.UiTxDelta = after.Tx - before.Tx;
            Timer.UiRxDelta = after.Rx - before.Rx;
            if (Timer.StopDelayMs > 0) {
                Step = "BeforeStop";
                Thread.Sleep(Timer.StopDelayMs);
                after = ReadStatus(inspector);
            }
            StopTimer(inspector, after);
            // The real-window inspector keeps file dialogs virtual. The child's
            // working directory contains only this run's copy of the executable.
            Step = "ExportHistory";
            inspector.Click("transfer");
            inspector.Click("export-text");
            inspector.Input("{'type':'file-dialog','path':'loop.txt'}");
        }
    }

    // Log timestamps are local time of day, without a date. Runs last well
    // under 12 hours, so the nearest signed interval handles midnight too.
    static long Difference(string from, string to) {
        var culture = System.Globalization.CultureInfo.InvariantCulture;
        var delta = TimeSpan.ParseExact(to, @"hh\:mm\:ss\.fff", culture)
            - TimeSpan.ParseExact(from, @"hh\:mm\:ss\.fff", culture);
        if (delta.TotalHours < -12) delta += TimeSpan.FromDays(1);
        if (delta.TotalHours > 12) delta -= TimeSpan.FromDays(1);
        return (long)delta.TotalMilliseconds;
    }

    void CheckHistory(string path) {
        // Closing the app joins its export worker. Count only the packets inside
        // the measured window, independent of render delays and UI queue skips.
        Step = "CheckHistory";
        long duration = Difference(Timer.MinimizedFromLocal, Timer.MinimizedUntilLocal);
        if (Math.Abs(duration - Timer.MinimizedMs) > 50)
            throw new InvalidOperationException("Clock changed during minimization");
        int tx = 0, rx = 0;
        long previous = 0;
        foreach (string line in File.ReadLines(path)) {
            var row = Regex.Match(line, @"^(\d\d:\d\d:\d\d\.\d{3})  (TX|RX)  (A+)$");
            if (!row.Success) throw new InvalidDataException("Unexpected LOOP log format or payload");
            string time = row.Groups[1].Value;
            long at = Difference(Timer.MinimizedFromLocal, time);
            bool inside = at >= 0 && at < duration;
            if (row.Groups[2].Value == "TX") {
                if (row.Groups[3].Length != 1) throw new InvalidDataException("Expected single-byte TX");
                tx++;
                Timer.LastTxLocal = time;
                if (inside) {
                    Timer.TxDelta++;
                    Timer.MaxTxGapMs = Math.Max(Timer.MaxTxGapMs, at - previous);
                    previous = at;
                }
            } else {
                rx += row.Groups[3].Length;
                Timer.LastRxLocal = time;
                if (inside) Timer.RxDelta += row.Groups[3].Length;
            }
        }
        Timer.MaxTxGapMs = Math.Max(Timer.MaxTxGapMs, duration - previous);
        var final = Timer.Readings[Timer.Readings.Count - 1];
        if (tx != final.Tx || rx != final.Rx || tx == 0 || tx != rx)
            throw new InvalidOperationException("LOOP log and stopped status totals disagree");
        Timer.LastTxToZeroMs = Difference(Timer.LastTxLocal, Timer.ZeroLocal);
        if (Difference(Timer.StopClickLocal, Timer.LastTxLocal) > Timer.StoppedMs - Timer.StopClickMs)
            throw new InvalidOperationException("LOOP still transmitted after the timer indicator disappeared");
    }
}
