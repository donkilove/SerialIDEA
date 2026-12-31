import { create } from "zustand";
import { useShallow } from "zustand/react/shallow";
import * as ipc from "../lib/ipc";
import { buildTimestampFilename, filterPackets, formatPacketText } from "../lib/format";
import { DEFAULT_HIGHLIGHT_RULES } from "../lib/highlight";
import { DEFAULT_AUTO_REPLY_RULES, validateMatchPattern } from "../lib/autoReply";
import { EMPTY_PLOT_SERIES, MAX_PLOT_SAMPLES, mergePlotSamples } from "../lib/plotter";
import {
  analysisPacketsForEvent,
  autoReplyRuleStillCurrent,
  batchTerminatesConnection,
  canDispatchAutoReply,
} from "../lib/batchGuards";
import {
  RxAnalysisStream,
  createStreamPatternState,
  findNewStreamMatch,
  type StreamPatternState,
} from "../lib/rxStream";
import type {
  AutoReplyRule,
  ChecksumMode,
  CommandPreset,
  CommandSequence,
  DataMode,
  FrameMode,
  HighlightRule,
  LeftToolPanel,
  Packet,
  PlotProtocol,
  PortInfo,
  RightToolPanel,
  SequenceRunState,
  SequenceStep,
  SessionBatch,
  SessionState,
  Settings,
  TextEncoding,
} from "../types/serial";

const MAX_LOG_ROWS = 4096;

const DEFAULT_SETTINGS: Settings = {
  port: "",
  baud: "115200",
  bits: "8",
  stop: "1",
  parity: "N",
  flow: "N",
  send_mode: "T",
  checksum: "N",
  view_mode: "T",
  text_encoding: "utf-8",
  ending: 1,
  follow: true,
  show_time: true,
  auto_reconnect: true,
  interval_ms: 500,
  frame_mode: "I",
  frame_timeout_ms: 20,
  frame_header: "",
  frame_footer: "",
  escape_text: false,
  presets: ["", "", "", "", "", "", "", ""],
};

let sessionSeq = 1;
const sessionClearEpochs = new Map<string, number>();
const clearingSessionCounts = new Map<string, number>();
const queuedBatches = new Map<string, SessionBatch[]>();
const clearSessionChains = new Map<string, Promise<void>>();
const plotterConfigChains = new Map<string, Promise<void>>();
let connectionGenerationSeq = Date.now();

function nextConnectionGeneration(): number {
  connectionGenerationSeq += 1;
  return connectionGenerationSeq;
}

function normalizeOptionalHexField(value: string): string | null {
  const digits = value.replace(/\s+/g, "").toUpperCase();
  if (digits.length === 0) return "";
  if (digits.length % 2 !== 0 || !/^[0-9A-F]+$/.test(digits)) return null;
  const pairs: string[] = [];
  for (let i = 0; i < digits.length; i += 2) {
    pairs.push(digits.slice(i, i + 2));
  }
  return pairs.join(" ");
}

function normalizeSettingsPort(value: string): string {
  const clean = value.replace(/[\r\n]/g, "");
  return clean === "模拟回环" ? "" : clean;
}

function isValidBaudString(value: string): boolean {
  return /^[1-9]\d*$/.test(value) && Number(value) <= 0xffffffff;
}

function createSession(
  settings: Settings,
  ports: PortInfo[],
  preferredPort?: string
): SessionState {
  const id = `session-${sessionSeq++}`;
  const availableNames = ports.map((p) => p.name);
  let port = preferredPort ?? settings.port;
  if (!port || (availableNames.length > 0 && !availableNames.includes(port))) {
    port = availableNames[0] ?? "";
  }
  return {
    id,
    title: port || `会话 ${sessionSeq - 1}`,
    port,
    baud: settings.baud || "115200",
    bits: settings.bits || "8",
    stop: settings.stop || "1",
    parity: settings.parity || "N",
    flow: settings.flow || "N",
    status: "disconnected",
    connectionGeneration: 0,
    dtr: false,
    rts: false,
    lines: { cts: null, dsr: null, ri: null, cd: null },
    packets: [],
    frozenPackets: null,
    selectedPacketId: null,
    rx: 0,
    tx: 0,
    lost: 0,
    expired: 0,
    rxRate: 0,
    txRate: 0,
    viewMode: settings.view_mode || "T",
    directionFilter: "all",
    textEncoding: settings.text_encoding === "gb18030" ? "gb18030" : "utf-8",
    sendMode: settings.send_mode || "T",
    checksum: settings.checksum || "N",
    ending: settings.ending ?? 1,
    follow: settings.follow ?? true,
    showTime: settings.show_time ?? true,
    autoReconnect: settings.auto_reconnect ?? true,
    frameMode: settings.frame_mode || "I",
    frameTimeoutMs: settings.frame_timeout_ms ?? 20,
    frameHeader: settings.frame_header ?? "",
    frameFooter: settings.frame_footer ?? "",
    escapeText: settings.escape_text ?? false,
    autoSend: false,
    intervalMs: settings.interval_ms || 500,
    intervalInput: String(settings.interval_ms || 500),
    input: "",
    sendHistory: [],
    historyIndex: -1,
    historyDraft: "",
    searchQuery: "",
    searchOpen: false,
    fileSending: false,
    fileProgress: null,
    filePath: null,
    captureActive: false,
    capturePath: null,
    autoReplyEnabled: false,
    autoReplyHits: {},
    sequenceRunning: false,
    sequenceState: null,
    plotProtocol: "auto",
    plotEpoch: 0,
    plotSeries: EMPTY_PLOT_SERIES,
    error: null,
  };
}

// Per-session timers and rate tracking live outside React state to avoid churn.
const autoSendTimers = new Map<string, number>();
const rateSnapshots = new Map<string, { rx: number; tx: number; ts: number }>();
const manualDisconnects = new Set<string>();
const reconnectingInFlight = new Set<string>();
const autoReplyTimers = new Map<string, Set<number>>();
const autoReplyTimerRules = new Map<number, string>();
const autoReplyCooldown = new Map<string, number>();
const autoReplyMatchers = new Map<string, StreamPatternState>();
const sequenceAborts = new Map<string, AbortController>();
const rxStreams = new Map<string, RxAnalysisStream>();
const rxListeners = new Map<string, Set<(stream: RxAnalysisStream) => void>>();

function subscribeSessionRx(
  sessionId: string,
  fn: (stream: RxAnalysisStream) => void
): () => void {
  let set = rxListeners.get(sessionId);
  if (!set) {
    set = new Set();
    rxListeners.set(sessionId, set);
  }
  set.add(fn);
  return () => {
    set?.delete(fn);
    if (set && set.size === 0) rxListeners.delete(sessionId);
  };
}

function abortSequence(sessionId: string) {
  const ctrl = sequenceAborts.get(sessionId);
  if (ctrl) {
    ctrl.abort();
    sequenceAborts.delete(sessionId);
  }
}

function sleepAbortable(ms: number, signal: AbortSignal): Promise<boolean> {
  if (ms <= 0) return Promise.resolve(!signal.aborted);
  return new Promise((resolve) => {
    if (signal.aborted) {
      resolve(false);
      return;
    }
    const timer = window.setTimeout(() => {
      signal.removeEventListener("abort", onAbort);
      resolve(true);
    }, ms);
    const onAbort = () => {
      window.clearTimeout(timer);
      resolve(false);
    };
    signal.addEventListener("abort", onAbort, { once: true });
  });
}

function clearAutoReplyTimers(sessionId: string) {
  const timers = autoReplyTimers.get(sessionId);
  if (timers) {
    for (const id of timers) {
      window.clearTimeout(id);
      autoReplyTimerRules.delete(id);
    }
    autoReplyTimers.delete(sessionId);
  }
  const prefix = `${sessionId}:`;
  for (const key of autoReplyCooldown.keys()) {
    if (key.startsWith(prefix)) autoReplyCooldown.delete(key);
  }
  for (const key of autoReplyMatchers.keys()) {
    if (key.startsWith(prefix)) autoReplyMatchers.delete(key);
  }
}

function resetAutoReplyRuleMatchers(ruleId: string) {
  for (const [sessionId, timers] of autoReplyTimers) {
    for (const timerId of timers) {
      if (autoReplyTimerRules.get(timerId) !== ruleId) continue;
      window.clearTimeout(timerId);
      timers.delete(timerId);
      autoReplyTimerRules.delete(timerId);
    }
    if (timers.size === 0) autoReplyTimers.delete(sessionId);
  }
  const suffix = `:${ruleId}`;
  for (const key of autoReplyMatchers.keys()) {
    if (key.endsWith(suffix)) autoReplyMatchers.delete(key);
  }
  for (const key of autoReplyCooldown.keys()) {
    if (key.endsWith(suffix)) autoReplyCooldown.delete(key);
  }
}

function resetSessionRxState(sessionId: string) {
  rxStreams.delete(sessionId);
  const prefix = `${sessionId}:`;
  for (const key of autoReplyMatchers.keys()) {
    if (key.startsWith(prefix)) autoReplyMatchers.delete(key);
  }
}

function getSessionRxStream(
  sessionId: string,
  generation: number,
  encoding: TextEncoding
): RxAnalysisStream {
  const current = rxStreams.get(sessionId);
  if (
    current &&
    current.generation === generation &&
    current.encoding === encoding
  ) {
    return current;
  }
  const stream = new RxAnalysisStream(generation, encoding);
  rxStreams.set(sessionId, stream);
  return stream;
}

function getAutoReplyMatcher(
  sessionId: string,
  stream: RxAnalysisStream,
  rule: AutoReplyRule
): StreamPatternState | null {
  const key = `${sessionId}:${rule.id}`;
  const current = autoReplyMatchers.get(key);
  if (
    current &&
    current.token === stream.token &&
    current.mode === rule.matchMode &&
    current.pattern === rule.matchPattern
  ) {
    return current;
  }
  try {
    const matcher = createStreamPatternState(stream, rule.matchMode, rule.matchPattern);
    autoReplyMatchers.set(key, matcher);
    return matcher;
  } catch {
    return null;
  }
}

function stopAutoSendTimer(sessionId: string) {
  const handle = autoSendTimers.get(sessionId);
  if (handle !== undefined) {
    window.clearInterval(handle);
    autoSendTimers.delete(sessionId);
  }
}

export interface WorkbenchStore {
  initialized: boolean;
  ports: PortInfo[];
  settings: Settings;
  commands: CommandPreset[];
  highlightRules: HighlightRule[];
  highlightEnabled: boolean;
  autoReplyRules: AutoReplyRule[];
  sequences: CommandSequence[];
  sessions: SessionState[];
  activeSessionId: string;

  // OpenIDEA-style workbench layout
  leftPanel: LeftToolPanel;
  leftWidth: number;
  rightPanel: RightToolPanel;
  rightWidth: number;
  composerOpen: boolean;
  composerHeight: number;
  plotterOpen: boolean;
  plotterHeight: number;
  commandPaletteOpen: boolean;
  toast: { text: string; tone: "info" | "error" | "success" } | null;

  // Lifecycle
  init: () => Promise<void>;
  refreshPorts: () => Promise<void>;
  tickRates: () => void;

  // Layout controls
  toggleLeftPanel: (panel: Exclude<LeftToolPanel, null>) => void;
  setLeftWidth: (width: number) => void;
  toggleRightPanel: (panel: Exclude<RightToolPanel, null>) => void;
  setRightWidth: (width: number) => void;
  setComposerOpen: (open: boolean) => void;
  setComposerHeight: (height: number) => void;
  setPlotterOpen: (open: boolean) => void;
  setPlotterHeight: (height: number) => void;
  setCommandPaletteOpen: (open: boolean) => void;
  showToast: (text: string, tone?: "info" | "error" | "success") => void;

  // Multi-session tabs
  addSession: (port?: string) => void;
  setActiveSession: (sessionId: string) => void;
  closeSession: (sessionId: string) => Promise<void>;

  // Session config & state mutations
  updateSession: (
    sessionId: string,
    patch: Partial<SessionState>,
    persist?: boolean
  ) => void;
  connect: (sessionId: string) => Promise<void>;
  disconnect: (sessionId: string) => Promise<void>;
  toggleConnect: (sessionId: string) => Promise<void>;
  setLine: (sessionId: string, line: "DTR" | "RTS", enabled: boolean) => Promise<void>;
  setFraming: (sessionId: string, mode: FrameMode, timeoutMs: number) => Promise<void>;
  send: (
    sessionId: string,
    overridePayload?: { input: string; mode: DataMode; checksum: ChecksumMode; ending: number },
    options?: { recordHistory?: boolean }
  ) => Promise<boolean>;
  navigateHistory: (sessionId: string, direction: "prev" | "next") => void;
  toggleAutoSend: (sessionId: string) => Promise<void>;
  clearLog: (sessionId: string) => Promise<void>;
  toggleFreeze: (sessionId: string) => void;
  copyLog: (sessionId: string) => Promise<void>;
  exportSessionLog: (sessionId: string, kind: "all" | "rx-text" | "rx-raw") => Promise<void>;
  loadTextIntoComposer: (sessionId: string) => Promise<void>;
  startFileSend: (sessionId: string) => Promise<void>;
  cancelFileSend: (sessionId: string) => Promise<void>;
  toggleCapture: (sessionId: string) => Promise<void>;

  // Quick slots (8 legacy-compatible presets) & Command Library
  saveQuickSlot: (sessionId: string, slot: number) => Promise<boolean>;
  loadQuickSlot: (sessionId: string, slot: number, sendNow?: boolean) => Promise<void>;
  addCommandPreset: (preset: Omit<CommandPreset, "id">) => Promise<boolean>;
  deleteCommandPreset: (id: string) => Promise<boolean>;
  applyCommandPreset: (sessionId: string, preset: CommandPreset, sendNow: boolean) => Promise<void>;

  // Terminal keyword highlight rules
  setHighlightEnabled: (enabled: boolean) => void;
  addHighlightRule: (rule: Omit<HighlightRule, "id">) => Promise<boolean>;
  toggleHighlightRule: (id: string) => Promise<boolean>;
  deleteHighlightRule: (id: string) => Promise<boolean>;
  resetHighlightRules: () => Promise<boolean>;

  // Auto-reply engine
  setSessionAutoReply: (sessionId: string, enabled: boolean) => void;
  addAutoReplyRule: (rule: Omit<AutoReplyRule, "id">) => Promise<boolean>;
  toggleAutoReplyRule: (id: string) => Promise<boolean>;
  deleteAutoReplyRule: (id: string) => Promise<boolean>;
  resetAutoReplyHits: (sessionId: string) => void;

  // Command sequences / test runner
  saveSequencesList: (sequences: CommandSequence[]) => Promise<boolean>;
  runSequence: (sessionId: string, sequenceId: string) => Promise<void>;
  stopSequence: (sessionId: string) => void;

  // Rust-backed real-time plotter
  configureSessionPlotter: (
    sessionId: string,
    enabled: boolean,
    protocol?: PlotProtocol
  ) => Promise<void>;
  clearSessionPlotter: (sessionId: string) => Promise<void>;

  // Internal batch handler
  handleBatch: (batch: SessionBatch) => void;
}

let toastTimer: number | null = null;
let layoutSaveTimer: number | null = null;

export const useWorkbenchStore = create<WorkbenchStore>((set, get) => {
  const scheduleLayoutSave = () => {
    if (layoutSaveTimer !== null) window.clearTimeout(layoutSaveTimer);
    layoutSaveTimer = window.setTimeout(() => {
      layoutSaveTimer = null;
      const st = get();
      if (!st.initialized) return;
      void ipc
        .savePanelLayout({
          leftPanel: st.leftPanel,
          leftWidth: Math.round(st.leftWidth),
          rightPanel: st.rightPanel,
          rightWidth: Math.round(st.rightWidth),
          composerOpen: st.composerOpen,
          composerHeight: Math.round(st.composerHeight),
          plotterOpen: st.plotterOpen,
          plotterHeight: Math.round(st.plotterHeight),
        })
        .catch(() => {});
    }, 250);
  };
  const persistFromSession = (session: SessionState) => {
    const prev = get().settings;
    const nextPort = normalizeSettingsPort(session.port) || normalizeSettingsPort(prev.port);
    const nextHeader = normalizeOptionalHexField(session.frameHeader);
    const nextFooter = normalizeOptionalHexField(session.frameFooter);
    const next: Settings = {
      ...prev,
      port: nextPort,
      baud: isValidBaudString(session.baud) ? session.baud : prev.baud,
      bits: session.bits,
      stop: session.stop,
      parity: session.parity,
      flow: session.flow,
      send_mode: session.sendMode,
      checksum: session.checksum,
      view_mode: session.viewMode,
      text_encoding: session.textEncoding,
      ending: session.ending,
      follow: session.follow,
      show_time: session.showTime,
      auto_reconnect: session.autoReconnect,
      interval_ms: Math.max(1, Math.min(3_600_000, Math.round(session.intervalMs || prev.interval_ms))),
      frame_mode: session.frameMode,
      frame_timeout_ms: Math.max(0, Math.min(5000, Math.round(session.frameTimeoutMs))),
      frame_header: nextHeader !== null ? nextHeader : prev.frame_header,
      frame_footer: nextFooter !== null ? nextFooter : prev.frame_footer,
      escape_text: session.escapeText,
    };
    set({ settings: next });
    void ipc.saveSettings(next).catch((err) => {
      if (get().settings === next) set({ settings: prev });
      get().showToast(String(err), "error");
    });
  };

  const initialSession = createSession(DEFAULT_SETTINGS, []);

  return {
    initialized: false,
    ports: [],
    settings: DEFAULT_SETTINGS,
    commands: [],
    highlightRules: DEFAULT_HIGHLIGHT_RULES,
    highlightEnabled: true,
    autoReplyRules: DEFAULT_AUTO_REPLY_RULES,
    sequences: [],
    sessions: [initialSession],
    activeSessionId: initialSession.id,

    leftPanel: "ports",
    leftWidth: 292,
    rightPanel: null,
    rightWidth: 308,
    composerOpen: true,
    composerHeight: 186,
    plotterOpen: false,
    plotterHeight: 240,
    commandPaletteOpen: false,
    toast: null,

    showToast: (text, tone = "info") => {
      if (toastTimer !== null) window.clearTimeout(toastTimer);
      set({ toast: { text, tone } });
      toastTimer = window.setTimeout(() => {
        set({ toast: null });
        toastTimer = null;
      }, 3200);
    },

    init: async () => {
      if (get().initialized) return;
      try {
        const [
          ports,
          settings,
          commands,
          highlightRules,
          autoReplyRules,
          sequences,
          layout,
        ] = await Promise.all([
          ipc.listPorts(),
          ipc.loadSettings(),
          ipc.loadCommands(),
          ipc.loadHighlights(),
          ipc.loadAutoReplies(),
          ipc.loadSequences(),
          ipc.loadLayout(),
        ]);
        const first = createSession(settings, ports);
        set({
          initialized: true,
          ports,
          settings,
          commands,
          highlightRules,
          autoReplyRules,
          sequences,
          leftPanel: layout.leftPanel,
          leftWidth: layout.leftWidth,
          rightPanel: layout.rightPanel,
          rightWidth: layout.rightWidth,
          composerOpen: layout.composerOpen,
          composerHeight: layout.composerHeight,
          plotterOpen: layout.plotterOpen,
          plotterHeight: layout.plotterHeight,
          sessions: [first],
          activeSessionId: first.id,
        });
      } catch (err) {
        set({ initialized: true });
        get().showToast(`初始化失败：${String(err)}`, "error");
      }
    },

    refreshPorts: async () => {
      try {
        const ports = await ipc.listPorts();
        const availableNames = ports.map((p) => p.name);
        set((state) => ({
          ports,
          sessions: state.sessions.map((s) => {
            if (s.status !== "disconnected") return s;
            if (!s.port && availableNames.length > 0) {
              return { ...s, port: availableNames[0], title: availableNames[0] };
            }
            return s;
          }),
        }));

        // Trigger auto-reconnect for sessions waiting on a hardware port that has reappeared.
        const waiting = get().sessions.filter(
          (s) =>
            s.status === "reconnecting" &&
            !reconnectingInFlight.has(s.id) &&
            availableNames.includes(s.port)
        );
        for (const s of waiting) {
          const baud = Number.parseInt(s.baud, 10);
          const bits = Number.parseInt(s.bits, 10);
          const stop = Number.parseInt(s.stop, 10);
          if (!Number.isInteger(baud) || baud <= 0) continue;
          reconnectingInFlight.add(s.id);
          manualDisconnects.delete(s.id);
          const generation = nextConnectionGeneration();
          get().updateSession(s.id, { connectionGeneration: generation });
          void ipc
            .connectSession(
              s.id,
              generation,
              {
                port: s.port,
                baud,
                bits,
                stop,
                parity: s.parity,
                flow: s.flow,
                frame_mode: s.frameMode,
                frame_timeout_ms: s.frameTimeoutMs,
                preserve_log: true,
              },
              (batch) => get().handleBatch(batch)
            )
            .catch(() => {
              reconnectingInFlight.delete(s.id);
            });
        }
      } catch {
        // Ignore transient enumeration failures
      }
    },

    tickRates: () => {
      const now = performance.now();
      set((state) => ({
        sessions: state.sessions.map((s) => {
          if (s.status !== "connected") {
            rateSnapshots.delete(s.id);
            if (s.rxRate === 0 && s.txRate === 0) return s;
            return { ...s, rxRate: 0, txRate: 0 };
          }
          const prev = rateSnapshots.get(s.id);
          if (!prev) {
            rateSnapshots.set(s.id, { rx: s.rx, tx: s.tx, ts: now });
            return s;
          }
          const dt = Math.max((now - prev.ts) / 1000, 0.001);
          const rxRate = Math.max(0, Math.round((s.rx - prev.rx) / dt));
          const txRate = Math.max(0, Math.round((s.tx - prev.tx) / dt));
          rateSnapshots.set(s.id, { rx: s.rx, tx: s.tx, ts: now });
          if (rxRate === s.rxRate && txRate === s.txRate) return s;
          return { ...s, rxRate, txRate };
        }),
      }));
    },

    toggleLeftPanel: (panel) => {
      set((s) => ({ leftPanel: s.leftPanel === panel ? null : panel }));
      scheduleLayoutSave();
    },

    setLeftWidth: (width) => {
      set({ leftWidth: Math.min(440, Math.max(210, width)) });
      scheduleLayoutSave();
    },

    toggleRightPanel: (panel) => {
      set((s) => ({ rightPanel: s.rightPanel === panel ? null : panel }));
      scheduleLayoutSave();
    },

    setRightWidth: (width) => {
      set({ rightWidth: Math.min(460, Math.max(220, width)) });
      scheduleLayoutSave();
    },

    setComposerOpen: (open) => {
      set({ composerOpen: open });
      scheduleLayoutSave();
    },

    setComposerHeight: (height) => {
      set({ composerHeight: Math.min(360, Math.max(116, height)) });
      scheduleLayoutSave();
    },

    setPlotterOpen: (open) => {
      set({ plotterOpen: open });
      scheduleLayoutSave();
    },

    setPlotterHeight: (height) => {
      set({ plotterHeight: Math.min(480, Math.max(150, height)) });
      scheduleLayoutSave();
    },

    setCommandPaletteOpen: (open) => set({ commandPaletteOpen: open }),

    addSession: (port) => {
      const { settings, ports, sessions } = get();
      // Try picking an unused port first if no explicit port was requested
      let chosen = port;
      if (!chosen) {
        const used = new Set(sessions.map((s) => s.port));
        const unused = ports.find((p) => !used.has(p.name));
        chosen = unused?.name ?? ports[0]?.name ?? "";
      }
      const next = createSession(settings, ports, chosen);
      set({
        sessions: [...sessions, next],
        activeSessionId: next.id,
      });
    },

    setActiveSession: (sessionId) => set({ activeSessionId: sessionId }),

    closeSession: async (sessionId) => {
      stopAutoSendTimer(sessionId);
      clearAutoReplyTimers(sessionId);
      abortSequence(sessionId);
      resetSessionRxState(sessionId);
      rateSnapshots.delete(sessionId);
      sessionClearEpochs.delete(sessionId);
      clearingSessionCounts.delete(sessionId);
      queuedBatches.delete(sessionId);
      clearSessionChains.delete(sessionId);
      plotterConfigChains.delete(sessionId);
      manualDisconnects.add(sessionId);
      reconnectingInFlight.delete(sessionId);
      await ipc.closeSessionBackend(sessionId).catch(() => {});
      manualDisconnects.delete(sessionId);
      rxListeners.delete(sessionId);
      const { sessions, activeSessionId, settings, ports } = get();
      if (sessions.length <= 1) {
        const fresh = createSession(settings, ports);
        set({ sessions: [fresh], activeSessionId: fresh.id });
        return;
      }
      const idx = sessions.findIndex((s) => s.id === sessionId);
      const remaining = sessions.filter((s) => s.id !== sessionId);
      const nextActive =
        activeSessionId === sessionId
          ? remaining[Math.max(0, idx - 1)].id
          : activeSessionId;
      set({ sessions: remaining, activeSessionId: nextActive });
    },

    updateSession: (sessionId, patch, persist = false) => {
      let updated: SessionState | undefined;
      set((state) => ({
        sessions: state.sessions.map((s) => {
          if (s.id !== sessionId) return s;
          const next = { ...s, ...patch };
          if (patch.port !== undefined && patch.port) {
            next.title = patch.port;
          }
          updated = next;
          return next;
        }),
      }));
      if (persist && updated) {
        persistFromSession(updated);
      }
    },

    connect: async (sessionId) => {
      const session = get().sessions.find((s) => s.id === sessionId);
      if (!session || session.status !== "disconnected") return;
      if (!session.port.trim()) {
        get().updateSession(sessionId, { error: "请先选择真实串口设备" });
        return;
      }
      const baud = Number.parseInt(session.baud, 10);
      if (!Number.isInteger(baud) || baud <= 0) {
        get().updateSession(sessionId, { error: "波特率需为正整数" });
        return;
      }
      const bits = Number.parseInt(session.bits, 10);
      const stop = Number.parseInt(session.stop, 10);

      manualDisconnects.delete(sessionId);
      reconnectingInFlight.delete(sessionId);
      const generation = nextConnectionGeneration();
      get().updateSession(
        sessionId,
        {
          status: "opening",
          connectionGeneration: generation,
          error: null,
          dtr: false,
          rts: false,
          lines: { cts: null, dsr: null, ri: null, cd: null },
        },
        true
      );

      try {
        await ipc.connectSession(
          sessionId,
          generation,
          {
            port: session.port,
            baud,
            bits,
            stop,
            parity: session.parity,
            flow: session.flow,
            frame_mode: session.frameMode,
            frame_timeout_ms: session.frameTimeoutMs,
            preserve_log: false,
          },
          (batch) => get().handleBatch(batch)
        );
      } catch (err) {
        get().updateSession(sessionId, {
          status: "disconnected",
          error: String(err),
        });
      }
    },

    disconnect: async (sessionId) => {
      stopAutoSendTimer(sessionId);
      clearAutoReplyTimers(sessionId);
      abortSequence(sessionId);
      resetSessionRxState(sessionId);
      rateSnapshots.delete(sessionId);
      manualDisconnects.add(sessionId);
      reconnectingInFlight.delete(sessionId);
      get().updateSession(sessionId, {
        connectionGeneration: nextConnectionGeneration(),
      });
      await ipc.disconnectSession(sessionId).catch(() => {});
      get().updateSession(sessionId, {
        status: "disconnected",
        autoSend: false,
        sequenceRunning: false,
        fileSending: false,
        fileProgress: null,
        captureActive: false,
        rxRate: 0,
        txRate: 0,
        error: null,
      });
    },

    toggleConnect: async (sessionId) => {
      const session = get().sessions.find((s) => s.id === sessionId);
      if (!session) return;
      if (session.status === "disconnected") {
        await get().connect(sessionId);
      } else {
        await get().disconnect(sessionId);
      }
    },

    setLine: async (sessionId, line, enabled) => {
      const session = get().sessions.find((s) => s.id === sessionId);
      if (!session || session.status !== "connected") return;
      try {
        await ipc.setModemLine(sessionId, line, enabled);
        get().updateSession(sessionId, {
          ...(line === "DTR" ? { dtr: enabled } : { rts: enabled }),
          error: null,
        });
      } catch (err) {
        get().updateSession(sessionId, { error: String(err) });
      }
    },

    setFraming: async (sessionId, mode, timeoutMs) => {
      const clamped = Math.max(0, Math.min(5000, Math.round(timeoutMs)));
      get().updateSession(
        sessionId,
        { frameMode: mode, frameTimeoutMs: clamped },
        true
      );
      const session = get().sessions.find((s) => s.id === sessionId);
      if (session && session.status === "connected") {
        try {
          await ipc.setFraming(sessionId, mode, clamped);
        } catch (err) {
          get().updateSession(sessionId, { error: String(err) });
        }
      }
    },

    send: async (sessionId, overridePayload, options) => {
      const session = get().sessions.find((s) => s.id === sessionId);
      if (!session) return false;
      if (session.fileSending) {
        get().updateSession(sessionId, {
          error: "文件发送进行中，请等待完成或先停止文件发送",
        });
        return false;
      }
      if (session.status !== "connected") {
        get().updateSession(sessionId, { error: "请先连接串口" });
        return false;
      }
      const payload = overridePayload ?? {
        input: session.input,
        mode: session.sendMode,
        checksum: session.checksum,
        ending: session.ending,
      };
      const wrapOpts = overridePayload
        ? undefined
        : {
            headerHex: session.frameHeader,
            footerHex: session.frameFooter,
            escapeText: session.escapeText,
          };
      try {
        await ipc.sendPayload(
          sessionId,
          payload.input,
          payload.mode,
          payload.checksum,
          payload.ending,
          wrapOpts
        );
        const shouldRecord = options?.recordHistory ?? true;
        if (shouldRecord && payload.input.length > 0) {
          const deduped = [
            payload.input,
            ...session.sendHistory.filter((item) => item !== payload.input),
          ].slice(0, 50);
          get().updateSession(sessionId, {
            sendHistory: deduped,
            historyIndex: -1,
            historyDraft: "",
            error: null,
          });
        } else if (session.error) {
          get().updateSession(sessionId, { error: null });
        }
        return true;
      } catch (err) {
        get().updateSession(sessionId, { error: String(err) });
        return false;
      }
    },

    navigateHistory: (sessionId, direction) => {
      const session = get().sessions.find((s) => s.id === sessionId);
      if (!session || session.sendHistory.length === 0) return;

      if (direction === "prev") {
        const nextIndex = Math.min(
          session.sendHistory.length - 1,
          session.historyIndex + 1
        );
        if (nextIndex === session.historyIndex) return;
        const draft =
          session.historyIndex === -1 ? session.input : session.historyDraft;
        get().updateSession(sessionId, {
          input: session.sendHistory[nextIndex],
          historyIndex: nextIndex,
          historyDraft: draft,
          error: null,
        });
      } else {
        if (session.historyIndex === -1) return;
        const nextIndex = session.historyIndex - 1;
        if (nextIndex < 0) {
          get().updateSession(sessionId, {
            input: session.historyDraft,
            historyIndex: -1,
            error: null,
          });
        } else {
          get().updateSession(sessionId, {
            input: session.sendHistory[nextIndex],
            historyIndex: nextIndex,
            error: null,
          });
        }
      }
    },

    toggleAutoSend: async (sessionId) => {
      const session = get().sessions.find((s) => s.id === sessionId);
      if (!session) return;
      if (session.autoSend) {
        stopAutoSendTimer(sessionId);
        get().updateSession(sessionId, { autoSend: false });
        return;
      }
      if (session.fileSending) {
        get().updateSession(sessionId, {
          error: "文件发送进行中，请等待完成或先停止文件发送",
        });
        return;
      }
      if (session.status !== "connected") {
        get().updateSession(sessionId, { error: "请先连接串口" });
        return;
      }
      const parsed = Number.parseInt(session.intervalInput.trim(), 10);
      if (!Number.isInteger(parsed) || parsed < 1 || parsed > 3_600_000) {
        get().updateSession(sessionId, {
          error: "间隔需为 1–3600000 毫秒的正整数",
        });
        return;
      }
      try {
        await ipc.previewPayload(
          session.input,
          session.sendMode,
          session.checksum,
          session.ending,
          {
            headerHex: session.frameHeader,
            footerHex: session.frameFooter,
            escapeText: session.escapeText,
          }
        );
      } catch (err) {
        get().updateSession(sessionId, { error: String(err) });
        return;
      }

      get().updateSession(
        sessionId,
        { autoSend: true, intervalMs: parsed, error: null },
        true
      );

      stopAutoSendTimer(sessionId);
      const timer = window.setInterval(async () => {
        const cur = get().sessions.find((s) => s.id === sessionId);
        if (!cur || !cur.autoSend || cur.status !== "connected") {
          stopAutoSendTimer(sessionId);
          return;
        }
        const ok = await get().send(sessionId, undefined, {
          recordHistory: false,
        });
        if (!ok) {
          stopAutoSendTimer(sessionId);
          get().updateSession(sessionId, { autoSend: false });
        }
      }, parsed);
      autoSendTimers.set(sessionId, timer);
    },

    clearLog: async (sessionId) => {
      const previousCount = clearingSessionCounts.get(sessionId) ?? 0;
      clearingSessionCounts.set(sessionId, previousCount + 1);
      const previousClear = clearSessionChains.get(sessionId) ?? Promise.resolve();
      const task = previousClear.catch(() => {}).then(
        async () => {
          const epoch = await ipc.clearSessionLog(sessionId).catch((err) => {
            get().showToast(`清空日志失败：${String(err)}`, "error");
            return null;
          });
          if (epoch !== null) {
            sessionClearEpochs.set(
              sessionId,
              Math.max(sessionClearEpochs.get(sessionId) ?? 0, epoch)
            );
            rateSnapshots.delete(sessionId);
            get().updateSession(sessionId, {
              packets: [],
              frozenPackets: null,
              selectedPacketId: null,
              rx: 0,
              tx: 0,
              lost: 0,
              expired: 0,
              rxRate: 0,
              txRate: 0,
            });
          }
        }
      );
      clearSessionChains.set(sessionId, task);
      try {
        await task;
      } finally {
        const remaining = (clearingSessionCounts.get(sessionId) ?? 1) - 1;
        if (remaining > 0) {
          clearingSessionCounts.set(sessionId, remaining);
        } else {
          clearingSessionCounts.delete(sessionId);
          clearSessionChains.delete(sessionId);
          const queued = queuedBatches.get(sessionId) ?? [];
          queuedBatches.delete(sessionId);
          for (const batch of queued) get().handleBatch(batch);
        }
      }
    },

    toggleFreeze: (sessionId) => {
      const session = get().sessions.find((s) => s.id === sessionId);
      if (!session) return;
      get().updateSession(sessionId, {
        frozenPackets: session.frozenPackets ? null : [...session.packets],
      });
    },

    copyLog: async (sessionId) => {
      const session = get().sessions.find((s) => s.id === sessionId);
      if (!session) return;
      try {
        const source = session.frozenPackets ?? session.packets;
        const rows = filterPackets(
          source,
          session.directionFilter,
          session.searchQuery,
          session.viewMode,
          session.textEncoding
        );
        const text = rows
          .map((pkt) => {
            const dir = pkt.tx ? "TX" : "RX";
            const body = formatPacketText(
              pkt.bytes,
              session.viewMode,
              session.textEncoding
            );
            return session.showTime ? `${pkt.time}  ${dir}  ${body}` : `${dir}  ${body}`;
          })
          .join("\n");
        await navigator.clipboard.writeText(text);
        get().showToast(`已复制 ${rows.length} 条记录`, "success");
      } catch (err) {
        get().showToast(`复制失败：${String(err)}`, "error");
      }
    },

    exportSessionLog: async (sessionId, kind) => {
      const session = get().sessions.find((s) => s.id === sessionId);
      if (!session) return;
      const defaultName =
        kind === "all"
          ? buildTimestampFilename("serialidea-log", "txt")
          : kind === "rx-text"
            ? buildTimestampFilename("serialidea-rx", "txt")
            : buildTimestampFilename("serialidea-rx", "bin");
      const title =
        kind === "all"
          ? "保存完整收发记录"
          : kind === "rx-text"
            ? "保存 RX 文本记录"
            : "保存 RX 原始二进制 (.bin)";
      const path = await ipc.pickSaveFile(title, defaultName);
      if (!path) return;
      try {
        let written: number;
        if (kind !== "rx-raw" && session.viewMode === "T" && session.textEncoding === "gb18030") {
          const source = kind === "all" ? session.packets : session.packets.filter((p) => !p.tx);
          const text =
            source
              .map((pkt) => {
                const dir = pkt.tx ? "TX" : "RX";
                const body = formatPacketText(pkt.bytes, "T", "gb18030");
                return session.showTime
                  ? `${pkt.time}  ${dir}  ${body}`
                  : `${dir}  ${body}`;
              })
              .join("\n") + (source.length > 0 ? "\n" : "");
          written = await ipc.saveTextFile(path, text);
        } else {
          written = await ipc.exportLog(
            sessionId,
            path,
            session.viewMode,
            session.showTime,
            kind !== "all",
            kind === "rx-raw"
          );
        }
        get().showToast(`已导出 ${written} 字节`, "success");
      } catch (err) {
        get().updateSession(sessionId, { error: String(err) });
      }
    },

    loadTextIntoComposer: async (sessionId) => {
      const path = await ipc.pickOpenFile("选择要载入的 UTF-8 文本文件");
      if (!path) return;
      try {
        const contents = await ipc.loadTextFile(path);
        get().updateSession(sessionId, { input: contents, error: null });
        set({ composerOpen: true });
      } catch (err) {
        get().updateSession(sessionId, { error: String(err) });
      }
    },

    startFileSend: async (sessionId) => {
      const session = get().sessions.find((s) => s.id === sessionId);
      if (!session || session.status !== "connected" || session.fileSending) return;
      const path = await ipc.pickOpenFile("选择要发送的文件");
      if (!path) return;
      stopAutoSendTimer(sessionId);
      resetSessionRxState(sessionId);
      get().updateSession(sessionId, {
        fileSending: true,
        autoSend: false,
        fileProgress: { sent: 0, total: 0 },
        filePath: path,
        error: null,
      });
      try {
        await ipc.sendFile(sessionId, path);
      } catch (err) {
        get().updateSession(sessionId, {
          fileSending: false,
          fileProgress: null,
          error: String(err),
        });
      }
    },

    cancelFileSend: async (sessionId) => {
      await ipc.cancelFile(sessionId).catch(() => {});
    },

    toggleCapture: async (sessionId) => {
      const session = get().sessions.find((s) => s.id === sessionId);
      if (!session || session.status !== "connected") return;
      if (session.captureActive) {
        try {
          await ipc.stopCapture(sessionId);
        } catch (err) {
          get().updateSession(sessionId, { error: String(err) });
        }
        return;
      }
      const path = await ipc.pickSaveFile(
        "选择 RX 持续写入目标文件 (.bin)",
        buildTimestampFilename("serialidea-rx", "bin")
      );
      if (!path) return;
      get().updateSession(sessionId, { capturePath: path, error: null });
      try {
        await ipc.startCapture(sessionId, path);
      } catch (err) {
        get().updateSession(sessionId, {
          capturePath: null,
          captureActive: false,
          error: String(err),
        });
      }
    },

    saveQuickSlot: async (sessionId, slot) => {
      const session = get().sessions.find((s) => s.id === sessionId);
      if (!session) return false;
      if (!session.input) {
        get().updateSession(sessionId, { error: "发送内容为空，无法保存预设" });
        return false;
      }
      const prevSettings = get().settings;
      const presets = [...prevSettings.presets];
      while (presets.length < 8) presets.push("");
      presets[slot] = session.input;
      const nextSettings = { ...prevSettings, presets };
      set({ settings: nextSettings });
      try {
        await ipc.saveSettings(nextSettings);
        get().showToast(`已保存到槽位 #${slot + 1}`, "success");
        return true;
      } catch (err) {
        if (get().settings === nextSettings) set({ settings: prevSettings });
        get().showToast(String(err), "error");
        return false;
      }
    },

    loadQuickSlot: async (sessionId, slot, sendNow = false) => {
      const value = get().settings.presets[slot];
      if (!value) {
        get().updateSession(sessionId, { error: `槽位 #${slot + 1} 为空` });
        return;
      }
      get().updateSession(sessionId, {
        input: value,
        historyIndex: -1,
        error: null,
      });
      set({ composerOpen: true });
      if (sendNow) {
        const cur = get().sessions.find((s) => s.id === sessionId);
        if (cur) {
          await get().send(sessionId, {
            input: value,
            mode: cur.sendMode,
            checksum: cur.checksum,
            ending: cur.ending,
          });
        }
      } else {
        get().showToast(`已载入槽位 #${slot + 1}`, "info");
      }
    },

    addCommandPreset: async (preset) => {
      const prev = get().commands;
      const next: CommandPreset = {
        ...preset,
        id: `cmd-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`,
      };
      const commands = [...prev, next];
      set({ commands });
      try {
        await ipc.saveCommands(commands);
        return true;
      } catch (err) {
        if (get().commands === commands) set({ commands: prev });
        get().showToast(String(err), "error");
        return false;
      }
    },

    deleteCommandPreset: async (id) => {
      const prev = get().commands;
      const commands = prev.filter((c) => c.id !== id);
      set({ commands });
      try {
        await ipc.saveCommands(commands);
        return true;
      } catch (err) {
        if (get().commands === commands) set({ commands: prev });
        get().showToast(String(err), "error");
        return false;
      }
    },

    applyCommandPreset: async (sessionId, preset, sendNow) => {
      get().updateSession(sessionId, {
        input: preset.payload,
        sendMode: preset.mode,
        checksum: preset.checksum,
        ending: preset.ending,
        error: null,
      });
      set({ composerOpen: true });
      if (sendNow) {
        await get().send(sessionId, {
          input: preset.payload,
          mode: preset.mode,
          checksum: preset.checksum,
          ending: preset.ending,
        });
      }
    },

    setHighlightEnabled: (enabled) => set({ highlightEnabled: enabled }),

    addHighlightRule: async (rule) => {
      const prev = get().highlightRules;
      const next: HighlightRule = {
        ...rule,
        id: `hl-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`,
      };
      const highlightRules = [...prev, next];
      set({ highlightRules });
      try {
        await ipc.saveHighlights(highlightRules);
        return true;
      } catch (err) {
        if (get().highlightRules === highlightRules) set({ highlightRules: prev });
        get().showToast(String(err), "error");
        return false;
      }
    },

    toggleHighlightRule: async (id) => {
      const prev = get().highlightRules;
      const highlightRules = prev.map((r) =>
        r.id === id ? { ...r, enabled: !r.enabled } : r
      );
      set({ highlightRules });
      try {
        await ipc.saveHighlights(highlightRules);
        return true;
      } catch (err) {
        if (get().highlightRules === highlightRules) set({ highlightRules: prev });
        get().showToast(String(err), "error");
        return false;
      }
    },

    deleteHighlightRule: async (id) => {
      const prev = get().highlightRules;
      const highlightRules = prev.filter((r) => r.id !== id);
      set({ highlightRules });
      try {
        await ipc.saveHighlights(highlightRules);
        return true;
      } catch (err) {
        if (get().highlightRules === highlightRules) set({ highlightRules: prev });
        get().showToast(String(err), "error");
        return false;
      }
    },

    resetHighlightRules: async () => {
      const prev = get().highlightRules;
      const highlightRules = DEFAULT_HIGHLIGHT_RULES.map((r) => ({ ...r }));
      set({ highlightRules, highlightEnabled: true });
      try {
        await ipc.saveHighlights(highlightRules);
        return true;
      } catch (err) {
        if (get().highlightRules === highlightRules) set({ highlightRules: prev });
        get().showToast(String(err), "error");
        return false;
      }
    },

    setSessionAutoReply: (sessionId, enabled) => {
      if (!enabled) {
        clearAutoReplyTimers(sessionId);
        if ((rxListeners.get(sessionId)?.size ?? 0) === 0) {
          resetSessionRxState(sessionId);
        }
      }
      get().updateSession(sessionId, { autoReplyEnabled: enabled });
    },

    addAutoReplyRule: async (rule) => {
      const prev = get().autoReplyRules;
      const next: AutoReplyRule = {
        ...rule,
        id: `ar-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`,
      };
      const autoReplyRules = [...prev, next];
      set({ autoReplyRules });
      try {
        await ipc.saveAutoReplies(autoReplyRules);
        return true;
      } catch (err) {
        if (get().autoReplyRules === autoReplyRules) set({ autoReplyRules: prev });
        get().showToast(String(err), "error");
        return false;
      }
    },

    toggleAutoReplyRule: async (id) => {
      const prev = get().autoReplyRules;
      const autoReplyRules = prev.map((r) =>
        r.id === id ? { ...r, enabled: !r.enabled } : r
      );
      set({ autoReplyRules });
      try {
        await ipc.saveAutoReplies(autoReplyRules);
        resetAutoReplyRuleMatchers(id);
        return true;
      } catch (err) {
        if (get().autoReplyRules === autoReplyRules) set({ autoReplyRules: prev });
        get().showToast(String(err), "error");
        return false;
      }
    },

    deleteAutoReplyRule: async (id) => {
      const prev = get().autoReplyRules;
      const autoReplyRules = prev.filter((r) => r.id !== id);
      set({ autoReplyRules });
      try {
        await ipc.saveAutoReplies(autoReplyRules);
        resetAutoReplyRuleMatchers(id);
        return true;
      } catch (err) {
        if (get().autoReplyRules === autoReplyRules) set({ autoReplyRules: prev });
        get().showToast(String(err), "error");
        return false;
      }
    },

    resetAutoReplyHits: (sessionId) => {
      get().updateSession(sessionId, { autoReplyHits: {} });
    },

    saveSequencesList: async (sequences) => {
      const prev = get().sequences;
      set({ sequences });
      try {
        await ipc.saveSequences(sequences);
        return true;
      } catch (err) {
        if (get().sequences === sequences) set({ sequences: prev });
        get().showToast(String(err), "error");
        return false;
      }
    },

    stopSequence: (sessionId) => {
      abortSequence(sessionId);
      const cur = get().sessions.find((s) => s.id === sessionId);
      if (cur && cur.sequenceRunning) {
        get().updateSession(sessionId, {
          sequenceRunning: false,
          sequenceState: cur.sequenceState
            ? { ...cur.sequenceState, summary: "已手动停止" }
            : null,
        });
      }
    },

    runSequence: async (sessionId, sequenceId) => {
      const session = get().sessions.find((s) => s.id === sessionId);
      const seq = get().sequences.find((q) => q.id === sequenceId);
      if (!session || !seq) return;
      if (session.status !== "connected") {
        get().updateSession(sessionId, { error: "请先连接串口后再运行序列" });
        return;
      }
      if (session.fileSending) {
        get().updateSession(sessionId, { error: "文件发送期间无法运行序列" });
        return;
      }
      const enabledSteps = seq.steps.filter((st) => st.enabled);
      if (enabledSteps.length === 0) {
        get().showToast("该序列没有已启用的步骤", "error");
        return;
      }

      abortSequence(sessionId);
      stopAutoSendTimer(sessionId);
      const ctrl = new AbortController();
      sequenceAborts.set(sessionId, ctrl);
      const { signal } = ctrl;

      const totalLoops = seq.loops; // 0 = infinite
      let passCount = 0;
      let failCount = 0;
      let loop = 0;

      const updateRun = (nextState: SequenceRunState, running = true) => {
        get().updateSession(sessionId, {
          sequenceRunning: running,
          autoSend: false,
          sequenceState: nextState,
        });
      };

      const initStatuses = (): SequenceRunState["stepStatuses"] => {
        const map: SequenceRunState["stepStatuses"] = {};
        for (const st of seq.steps) map[st.id] = { status: "idle" };
        return map;
      };

      let statuses = initStatuses();

      const executeStep = async (
        step: SequenceStep
      ): Promise<{ ok: boolean; detail: string }> => {
        const hasExpect = step.expectPattern.trim().length > 0;
        const startTs = performance.now();

        if (!hasExpect) {
          const sent = await get().send(
            sessionId,
            {
              input: step.payload,
              mode: step.mode,
              checksum: step.checksum,
              ending: step.ending,
            },
            { recordHistory: false }
          );
          if (!sent) return { ok: false, detail: "发送失败" };
          return { ok: true, detail: "已发送" };
        }

        const patternError = validateMatchPattern(step.expectMode, step.expectPattern);
        if (patternError) return { ok: false, detail: patternError };

        const currentSession = get().sessions.find((candidate) => candidate.id === sessionId);
        if (!currentSession || currentSession.status !== "connected") {
          return { ok: false, detail: "连接已断开" };
        }
        const stream = getSessionRxStream(
          sessionId,
          currentSession.connectionGeneration,
          currentSession.textEncoding
        );
        const matcher = createStreamPatternState(
          stream,
          step.expectMode,
          step.expectPattern
        );

        // Subscribe BEFORE sending so fast hardware loopback responses are never missed.
        return new Promise<{ ok: boolean; detail: string }>((resolve) => {
          let settled = false;
          const cleanup = () => {
            unsub();
            window.clearTimeout(timer);
            signal.removeEventListener("abort", onAbort);
          };
          const finish = (ok: boolean, detail: string) => {
            if (settled) return;
            settled = true;
            cleanup();
            resolve({ ok, detail });
          };
          const onAbort = () => finish(false, "已停止");
          const unsub = subscribeSessionRx(sessionId, (updatedStream) => {
            if (findNewStreamMatch(updatedStream, matcher)) {
              const elapsed = Math.max(1, Math.round(performance.now() - startTs));
              finish(true, `${elapsed}ms`);
            }
          });
          const timeoutMs = Math.max(50, step.timeoutMs || 1000);
          const timer = window.setTimeout(
            () => finish(false, `超时 ${timeoutMs}ms`),
            timeoutMs
          );
          signal.addEventListener("abort", onAbort, { once: true });

          void get()
            .send(
              sessionId,
              {
                input: step.payload,
                mode: step.mode,
                checksum: step.checksum,
                ending: step.ending,
              },
              { recordHistory: false }
            )
            .then((sent) => {
              if (!sent) finish(false, "发送失败");
            });
        });
      };

      let abortedOnFail = false;

      while (!signal.aborted && (totalLoops === 0 || loop < totalLoops)) {
        loop += 1;
        statuses = initStatuses();

        for (const step of enabledSteps) {
          if (signal.aborted) break;
          statuses = { ...statuses, [step.id]: { status: "running" } };
          updateRun({
            sequenceId: seq.id,
            currentLoop: loop,
            totalLoops,
            passCount,
            failCount,
            stepStatuses: statuses,
            summary: `执行中 · 第 ${loop}${totalLoops > 0 ? `/${totalLoops}` : ""} 轮`,
          });

          const result = await executeStep(step);
          if (signal.aborted) break;

          if (result.ok) {
            passCount += 1;
            statuses = {
              ...statuses,
              [step.id]: { status: "pass", detail: result.detail },
            };
          } else {
            failCount += 1;
            statuses = {
              ...statuses,
              [step.id]: { status: "fail", detail: result.detail },
            };
          }

          updateRun({
            sequenceId: seq.id,
            currentLoop: loop,
            totalLoops,
            passCount,
            failCount,
            stepStatuses: statuses,
            summary: `执行中 · 第 ${loop}${totalLoops > 0 ? `/${totalLoops}` : ""} 轮`,
          });

          if (!result.ok && seq.stopOnFail) {
            abortedOnFail = true;
            break;
          }

          if (step.delayMs > 0) {
            const ok = await sleepAbortable(step.delayMs, signal);
            if (!ok) break;
          }
        }

        if (abortedOnFail) break;
      }

      if (sequenceAborts.get(sessionId) === ctrl) {
        sequenceAborts.delete(sessionId);
      }

      const finalSummary = signal.aborted
        ? "已停止"
        : abortedOnFail
          ? `第 ${loop} 轮失败中止`
          : `完成 ${loop} 轮（✓ ${passCount} / ✗ ${failCount}）`;

      updateRun(
        {
          sequenceId: seq.id,
          currentLoop: loop,
          totalLoops,
          passCount,
          failCount,
          stepStatuses: statuses,
          summary: finalSummary,
        },
        false
      );
    },

    configureSessionPlotter: async (sessionId, enabled, protocol) => {
      const target = get().sessions.find((s) => s.id === sessionId);
      const nextProtocol = protocol ?? target?.plotProtocol ?? "auto";
      if (protocol !== undefined) {
        get().updateSession(sessionId, { plotProtocol: nextProtocol });
      }
      const prevChain = plotterConfigChains.get(sessionId) ?? Promise.resolve();
      const task = prevChain.catch(() => {}).then(async () => {
        try {
          const snapshot = await ipc.configurePlotter(sessionId, enabled, nextProtocol);
          if (!enabled) return;
          set((state) => ({
            sessions: state.sessions.map((s) => {
              if (s.id !== sessionId) return s;
              if (snapshot.plot_epoch < s.plotEpoch) return s;
              return {
                ...s,
                plotProtocol: nextProtocol,
                plotEpoch: snapshot.plot_epoch,
                plotSeries:
                  snapshot.series.samples.length === 0 && snapshot.series.channels.length === 0
                    ? EMPTY_PLOT_SERIES
                    : snapshot.series,
              };
            }),
          }));
        } catch (err) {
          if (enabled) get().showToast(`配置波形失败：${String(err)}`, "error");
        }
      });
      plotterConfigChains.set(sessionId, task);
      await task;
    },

    clearSessionPlotter: async (sessionId) => {
      try {
        const nextEpoch = await ipc.clearPlotter(sessionId);
        set((state) => ({
          sessions: state.sessions.map((s) =>
            s.id === sessionId
              ? {
                  ...s,
                  plotEpoch: Math.max(s.plotEpoch, nextEpoch),
                  plotSeries: EMPTY_PLOT_SERIES,
                }
              : s
          ),
        }));
      } catch (err) {
        get().showToast(`清空波形失败：${String(err)}`, "error");
      }
    },

    handleBatch: (batch) => {
      if ((clearingSessionCounts.get(batch.session_id) ?? 0) > 0) {
        const queued = queuedBatches.get(batch.session_id) ?? [];
        queued.push(batch);
        queuedBatches.set(batch.session_id, queued);
        return;
      }
      const current = get().sessions.find((s) => s.id === batch.session_id);
      if (!current || current.connectionGeneration !== batch.generation) return;
      const acceptsDisplay = batch.clear_epoch >= (sessionClearEpochs.get(batch.session_id) ?? 0);

      let reconnectedPort: string | null = null;
      let resetRxStream = false;
      let fileTransferFinished = false;
      const terminatesConnection = batchTerminatesConnection(batch.events);
      const listeners = rxListeners.get(batch.session_id);
      const shouldInspectRx =
        (listeners?.size ?? 0) > 0 ||
        (current.autoReplyEnabled &&
          !current.fileSending &&
          get().autoReplyRules.some((rule) => rule.enabled));
      const rxReceived: { pkt: Packet; encoding: TextEncoding; autoReply: boolean }[] = [];
      set((state) => ({
        sessions: state.sessions.map((s) => {
          if (s.id !== batch.session_id) return s;
          let next = { ...s };
          for (const ev of batch.events) {
            switch (ev.kind) {
              case "opened": {
                const wasReconnecting = next.status === "reconnecting";
                reconnectingInFlight.delete(s.id);
                manualDisconnects.delete(s.id);
                rateSnapshots.delete(s.id);
                if (wasReconnecting) {
                  reconnectedPort = next.port;
                  next = {
                    ...next,
                    status: "connected",
                    dtr: false,
                    rts: false,
                    lines: { cts: null, dsr: null, ri: null, cd: null },
                    error: null,
                  };
                } else {
                  resetRxStream = true;
                  next = {
                    ...next,
                    status: "connected",
                    packets: [],
                    frozenPackets: null,
                    selectedPacketId: null,
                    plotSeries: EMPTY_PLOT_SERIES,
                    rx: 0,
                    tx: 0,
                    lost: 0,
                    expired: 0,
                    rxRate: 0,
                    txRate: 0,
                    error: null,
                  };
                }
                break;
              }
              case "packets": {
                if (acceptsDisplay && ev.packets.length > 0) {
                  const combined =
                    next.packets.length + ev.packets.length > MAX_LOG_ROWS
                      ? [...next.packets, ...ev.packets].slice(-MAX_LOG_ROWS)
                      : [...next.packets, ...ev.packets];
                  next.packets = combined;
                }
                if (shouldInspectRx) {
                  for (const pkt of analysisPacketsForEvent(ev)) {
                    if (!pkt.tx) {
                      rxReceived.push({
                        pkt,
                        encoding: next.textEncoding,
                        autoReply: next.autoReplyEnabled && !next.fileSending,
                      });
                    }
                  }
                }
                if (acceptsDisplay) {
                  next.rx = ev.rx;
                  next.tx = ev.tx;
                  next.lost = ev.lost;
                  next.expired = ev.expired;
                }
                break;
              }
              case "lines":
                next.lines = ev.lines;
                break;
              case "fileProgress":
                next.fileProgress = { sent: ev.sent, total: ev.total };
                break;
              case "fileFinished":
                fileTransferFinished = true;
                next.fileSending = false;
                next.fileProgress = null;
                if (ev.cancelled) {
                  next.error = "文件发送已停止";
                } else if (ev.error) {
                  next.error = ev.error;
                }
                break;
              case "captureState":
                next.captureActive = ev.active;
                if (!ev.active) next.capturePath = null;
                if (ev.error) next.error = ev.error;
                break;
              case "plotSamples":
                if (ev.plot_epoch < next.plotEpoch) break;
                if (ev.plot_epoch > next.plotEpoch) {
                  next.plotEpoch = ev.plot_epoch;
                  next.plotSeries = {
                    channels: ev.channels,
                    samples:
                      ev.samples.length > MAX_PLOT_SAMPLES
                        ? ev.samples.slice(-MAX_PLOT_SAMPLES)
                        : ev.samples,
                  };
                } else {
                  next.plotSeries = mergePlotSamples(
                    next.plotSeries,
                    ev.channels,
                    ev.samples
                  );
                }
                break;
              case "error": {
                stopAutoSendTimer(s.id);
                clearAutoReplyTimers(s.id);
                abortSequence(s.id);
                resetSessionRxState(s.id);
                rateSnapshots.delete(s.id);
                reconnectingInFlight.delete(s.id);
                const shouldReconnect =
                  !manualDisconnects.has(s.id) &&
                  next.autoReconnect &&
                  (next.status === "connected" || next.status === "reconnecting");
                next = {
                  ...next,
                  status: shouldReconnect ? "reconnecting" : "disconnected",
                  autoSend: false,
                  fileSending: false,
                  fileProgress: null,
                  captureActive: false,
                  capturePath: null,
                  sequenceRunning: false,
                  sequenceState: next.sequenceState
                    ? { ...next.sequenceState, summary: "连接中断" }
                    : null,
                  rxRate: 0,
                  txRate: 0,
                  error: shouldReconnect
                    ? `${ev.message}（等待设备回归自动重连...）`
                    : ev.message,
                };
                break;
              }
              case "closed": {
                stopAutoSendTimer(s.id);
                clearAutoReplyTimers(s.id);
                abortSequence(s.id);
                resetSessionRxState(s.id);
                rateSnapshots.delete(s.id);
                reconnectingInFlight.delete(s.id);
                const shouldReconnect =
                  !manualDisconnects.has(s.id) &&
                  next.autoReconnect &&
                  (next.status === "connected" || next.status === "reconnecting");
                next = {
                  ...next,
                  status: shouldReconnect ? "reconnecting" : "disconnected",
                  autoSend: false,
                  fileSending: false,
                  fileProgress: null,
                  captureActive: false,
                  capturePath: null,
                  sequenceRunning: false,
                  sequenceState: next.sequenceState
                    ? { ...next.sequenceState, summary: "连接中断" }
                    : null,
                  rxRate: 0,
                  txRate: 0,
                };
                break;
              }
            }
          }
          return next;
        }),
      }));
      if (reconnectedPort) {
        get().showToast(`${reconnectedPort} 已自动重连`, "success");
      }

      if (resetRxStream) {
        resetSessionRxState(batch.session_id);
      }

      if (rxReceived.length > 0 && !terminatesConnection) {
        const rules = get().autoReplyRules.filter((rule) => rule.enabled);
        const now = performance.now();

        // Coalesce contiguous packets with identical encoding/autoReply flags so
        // stream decoding and regex scanning run once per batch instead of per packet.
        const groups: {
          encoding: TextEncoding;
          autoReply: boolean;
          chunks: number[][];
        }[] = [];
        for (const item of rxReceived) {
          const prev = groups[groups.length - 1];
          if (prev && prev.encoding === item.encoding && prev.autoReply === item.autoReply) {
            prev.chunks.push(item.pkt.bytes);
          } else {
            groups.push({
              encoding: item.encoding,
              autoReply: item.autoReply,
              chunks: [item.pkt.bytes],
            });
          }
        }

        for (const group of groups) {
          const stream = getSessionRxStream(batch.session_id, batch.generation, group.encoding);
          const matchers = group.autoReply
            ? rules.flatMap((rule) => {
                const matcher = getAutoReplyMatcher(batch.session_id, stream, rule);
                return matcher ? [{ rule, matcher }] : [];
              })
            : [];

          stream.appendMany(group.chunks);

          // Notify active sequence step listeners with the reassembled stream.
          if (listeners && listeners.size > 0) {
            for (const fn of Array.from(listeners)) {
              fn(stream);
            }
          }

          for (const { rule, matcher } of matchers) {
            if (!findNewStreamMatch(stream, matcher)) continue;

            // Prevent runaway feedback storms on hardware loopback (min 40ms cooldown per rule).
            const key = `${batch.session_id}:${rule.id}`;
            const last = autoReplyCooldown.get(key) ?? 0;
            if (now - last < Math.max(40, rule.delayMs)) continue;
            autoReplyCooldown.set(key, now);

            const dispatch = () => {
              const cur = get().sessions.find((x) => x.id === batch.session_id);
              if (!canDispatchAutoReply(cur, batch.generation)) return;
              if (!autoReplyRuleStillCurrent(get().autoReplyRules, rule)) return;
              void get()
                .send(
                  batch.session_id,
                  {
                    input: rule.replyPayload,
                    mode: rule.replyMode,
                    checksum: rule.replyChecksum,
                    ending: rule.replyEnding,
                  },
                  { recordHistory: false }
                )
                .then((ok) => {
                  if (!ok) return;
                  set((st) => ({
                    sessions: st.sessions.map((x) =>
                      x.id === batch.session_id
                        ? {
                            ...x,
                            autoReplyHits: {
                              ...x.autoReplyHits,
                              [rule.id]: (x.autoReplyHits[rule.id] ?? 0) + 1,
                            },
                          }
                        : x
                    ),
                  }));
                });
            };

            if (rule.delayMs > 0) {
              let setRef = autoReplyTimers.get(batch.session_id);
              if (!setRef) {
                setRef = new Set();
                autoReplyTimers.set(batch.session_id, setRef);
              }
              const timerId = window.setTimeout(() => {
                setRef?.delete(timerId);
                autoReplyTimerRules.delete(timerId);
                dispatch();
              }, rule.delayMs);
              setRef.add(timerId);
              autoReplyTimerRules.set(timerId, rule.id);
            } else {
              dispatch();
            }
          }
        }
      }

      if (fileTransferFinished && !terminatesConnection) {
        resetSessionRxState(batch.session_id);
      }
    },
  };
});

export function useActiveSession<T>(selector: (session: SessionState) => T): T {
  const activeSessionId = useWorkbenchStore((state) => state.activeSessionId);
  return useWorkbenchStore(
    useShallow((state) => {
      const session =
        state.sessions.find((candidate) => candidate.id === activeSessionId) ??
        state.sessions[0];
      return selector(session);
    })
  );
}
