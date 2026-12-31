import { Channel, invoke } from "@tauri-apps/api/core";
import { open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
import type {
  AutoReplyRule,
  ByteInspection,
  ChecksumMode,
  CommandPreset,
  CommandSequence,
  DataMode,
  FlowMode,
  FrameMode,
  HighlightRule,
  HighlightedLine,
  MatchMode,
  ParityMode,
  PlotProtocol,
  PlotterSnapshot,
  PortInfo,
  SessionBatch,
  Settings,
  TextEncoding,
  ViewMode,
  WorkbenchLayout,
} from "../types/serial";

export async function listPorts(): Promise<PortInfo[]> {
  return invoke<PortInfo[]>("list_ports");
}

export async function subscribePorts(
  onPorts: (ports: PortInfo[]) => void
): Promise<void> {
  const channel = new Channel<PortInfo[]>();
  channel.onmessage = onPorts;
  return invoke<void>("subscribe_ports", { onPorts: channel });
}

export async function loadSettings(): Promise<Settings> {
  return invoke<Settings>("load_settings");
}

export async function saveSettings(settings: Settings): Promise<void> {
  return invoke<void>("save_settings", { settings });
}

export async function loadCommands(): Promise<CommandPreset[]> {
  return invoke<CommandPreset[]>("load_commands");
}

export async function saveCommands(commands: CommandPreset[]): Promise<void> {
  return invoke<void>("save_commands", { commands });
}

export async function loadHighlights(): Promise<HighlightRule[]> {
  return invoke<HighlightRule[]>("load_highlights");
}

export async function saveHighlights(rules: HighlightRule[]): Promise<void> {
  return invoke<void>("save_highlights", { rules });
}

export async function highlightTexts(
  texts: string[]
): Promise<HighlightedLine[]> {
  return invoke<HighlightedLine[]>("highlight_texts", { texts });
}

export async function loadAutoReplies(): Promise<AutoReplyRule[]> {
  return invoke<AutoReplyRule[]>("load_auto_replies");
}

export async function saveAutoReplies(rules: AutoReplyRule[]): Promise<void> {
  return invoke<void>("save_auto_replies", { rules });
}

export async function loadSequences(): Promise<CommandSequence[]> {
  return invoke<CommandSequence[]>("load_sequences");
}

export async function saveSequences(sequences: CommandSequence[]): Promise<void> {
  return invoke<void>("save_sequences", { sequences });
}

export async function loadLayout(): Promise<WorkbenchLayout> {
  return invoke<WorkbenchLayout>("load_layout");
}

export async function savePanelLayout(panel: WorkbenchLayout): Promise<void> {
  return invoke<void>("save_panel_layout", { panel });
}

export async function connectSession(
  sessionId: string,
  generation: number,
  config: {
    port: string;
    baud: number;
    bits: number;
    stop: number;
    parity: ParityMode;
    flow: FlowMode;
    frame_mode: FrameMode;
    frame_timeout_ms: number;
    preserve_log?: boolean;
    auto_reconnect?: boolean;
    text_encoding?: TextEncoding;
  },
  onBatch: (batch: SessionBatch) => void
): Promise<void> {
  const channel = new Channel<SessionBatch>();
  channel.onmessage = onBatch;
  return invoke<void>("connect_session", {
    sessionId,
    generation,
    config,
    onEvent: channel,
  });
}

export async function setSessionAutoReconnect(
  sessionId: string,
  enabled: boolean
): Promise<void> {
  return invoke<void>("set_session_auto_reconnect", { sessionId, enabled });
}

export async function disconnectSession(sessionId: string): Promise<void> {
  return invoke<void>("disconnect_session", { sessionId });
}

export async function closeSessionBackend(sessionId: string): Promise<void> {
  return invoke<void>("close_session", { sessionId });
}

export async function previewPayload(
  input: string,
  mode: DataMode,
  checksum: ChecksumMode,
  ending: number,
  options?: { headerHex?: string; footerHex?: string; escapeText?: boolean }
): Promise<number[]> {
  return invoke<number[]>("preview_payload", {
    input,
    mode,
    checksum,
    ending,
    headerHex: options?.headerHex ?? "",
    footerHex: options?.footerHex ?? "",
    escapeText: options?.escapeText ?? false,
  });
}

export async function sendPayload(
  sessionId: string,
  input: string,
  mode: DataMode,
  checksum: ChecksumMode,
  ending: number,
  options?: { headerHex?: string; footerHex?: string; escapeText?: boolean }
): Promise<number> {
  return invoke<number>("send_payload", {
    sessionId,
    input,
    mode,
    checksum,
    ending,
    headerHex: options?.headerHex ?? "",
    footerHex: options?.footerHex ?? "",
    escapeText: options?.escapeText ?? false,
  });
}

export async function startAutoSend(
  sessionId: string,
  input: string,
  mode: DataMode,
  checksum: ChecksumMode,
  ending: number,
  intervalMs: number,
  options?: { headerHex?: string; footerHex?: string; escapeText?: boolean }
): Promise<void> {
  return invoke<void>("start_auto_send", {
    sessionId,
    input,
    mode,
    checksum,
    ending,
    headerHex: options?.headerHex ?? "",
    footerHex: options?.footerHex ?? "",
    escapeText: options?.escapeText ?? false,
    intervalMs,
  });
}

export async function stopAutoSend(sessionId: string): Promise<void> {
  return invoke<void>("stop_auto_send", { sessionId });
}

export async function inspectBytes(bytes: number[]): Promise<ByteInspection> {
  return invoke<ByteInspection>("inspect_bytes", { bytes });
}

export async function validateMatchPattern(
  mode: MatchMode,
  pattern: string
): Promise<void> {
  return invoke<void>("validate_match_pattern", { mode, pattern });
}

export async function validateHighlightPattern(
  pattern: string,
  isRegex: boolean
): Promise<void> {
  return invoke<void>("validate_highlight_pattern", { pattern, isRegex });
}

export async function setModemLine(
  sessionId: string,
  line: "DTR" | "RTS",
  enabled: boolean
): Promise<void> {
  return invoke<void>("set_modem_line", { sessionId, line, enabled });
}

export async function setFraming(
  sessionId: string,
  mode: FrameMode,
  timeoutMs: number
): Promise<void> {
  return invoke<void>("set_framing", { sessionId, mode, timeoutMs });
}

export async function sendFile(sessionId: string, path: string): Promise<void> {
  return invoke<void>("send_file", { sessionId, path });
}

export async function cancelFile(sessionId: string): Promise<void> {
  return invoke<void>("cancel_file", { sessionId });
}

export async function startCapture(sessionId: string, path: string): Promise<void> {
  return invoke<void>("start_capture", { sessionId, path });
}

export async function stopCapture(sessionId: string): Promise<void> {
  return invoke<void>("stop_capture", { sessionId });
}

export async function clearSessionLog(sessionId: string): Promise<number> {
  return invoke<number>("clear_session_log", { sessionId });
}

export async function configurePlotter(
  sessionId: string,
  enabled: boolean,
  protocol: PlotProtocol
): Promise<PlotterSnapshot> {
  return invoke<PlotterSnapshot>("configure_plotter", {
    sessionId,
    enabled,
    protocol,
  });
}

export async function clearPlotter(sessionId: string): Promise<number> {
  return invoke<number>("clear_plotter", { sessionId });
}

export async function exportPlotterCsv(
  sessionId: string,
  path: string
): Promise<number> {
  return invoke<number>("export_plotter_csv", { sessionId, path });
}

export async function setSessionEncoding(
  sessionId: string,
  encoding: TextEncoding
): Promise<void> {
  return invoke<void>("set_session_encoding", { sessionId, encoding });
}

export async function setSessionAutoReply(
  sessionId: string,
  enabled: boolean
): Promise<void> {
  return invoke<void>("set_session_auto_reply", { sessionId, enabled });
}

export async function resetAutoReplyHits(sessionId: string): Promise<void> {
  return invoke<void>("reset_auto_reply_hits", { sessionId });
}

export async function startSequence(
  sessionId: string,
  sequence: CommandSequence
): Promise<void> {
  return invoke<void>("start_sequence", { sessionId, sequence });
}

export async function stopSequence(sessionId: string): Promise<void> {
  return invoke<void>("stop_sequence", { sessionId });
}

export async function loadTextFile(path: string): Promise<string> {
  return invoke<string>("load_text_file", { path });
}

export async function saveTextFile(
  path: string,
  contents: string
): Promise<number> {
  return invoke<number>("save_text_file", { path, contents });
}

export async function getLogSnapshot(
  sessionId: string,
  mode: ViewMode,
  showTime: boolean
): Promise<string> {
  return invoke<string>("get_log_snapshot", { sessionId, mode, showTime });
}

export async function exportLog(
  sessionId: string,
  path: string,
  mode: ViewMode,
  showTime: boolean,
  rxOnly: boolean,
  rawBinary: boolean,
  encoding: TextEncoding = "utf-8"
): Promise<number> {
  return invoke<number>("export_log", {
    sessionId,
    path,
    mode,
    showTime,
    rxOnly,
    rawBinary,
    encoding,
  });
}

export async function pickOpenFile(title: string): Promise<string | null> {
  const result = await openDialog({
    title,
    multiple: false,
    directory: false,
  });
  return typeof result === "string" ? result : null;
}

export async function pickSaveFile(
  title: string,
  defaultPath: string
): Promise<string | null> {
  const result = await saveDialog({
    title,
    defaultPath,
  });
  return typeof result === "string" ? result : null;
}
