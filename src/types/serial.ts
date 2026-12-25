export type DataMode = "T" | "H" | "D";
export type ViewMode = "T" | "H" | "S" | "D";
export type TextEncoding = "utf-8" | "gb18030";
export type ParityMode = "N" | "O" | "E";
export type FlowMode = "N" | "H" | "S";
export type ChecksumMode = "N" | "X" | "S" | "C";
export type FrameMode = "I" | "N" | "R";
export type ConnectionStatus = "disconnected" | "opening" | "connected" | "reconnecting";

export interface PortInfo {
  name: string;
  description: string;
}

export interface LineStates {
  cts: boolean | null;
  dsr: boolean | null;
  ri: boolean | null;
  cd: boolean | null;
}

export interface Packet {
  id: number;
  time: string;
  tx: boolean;
  bytes: number[];
}

export type SessionEvent =
  | { kind: "opened" }
  | {
      kind: "packets";
      packets: Packet[];
      rx: number;
      tx: number;
      lost: number;
      expired: number;
    }
  | { kind: "lines"; lines: LineStates }
  | { kind: "fileProgress"; sent: number; total: number }
  | { kind: "fileFinished"; cancelled: boolean; error: string | null }
  | { kind: "captureState"; active: boolean; error: string | null }
  | { kind: "error"; message: string }
  | { kind: "closed" };

export interface SessionBatch {
  session_id: string;
  events: SessionEvent[];
}

export interface Settings {
  port: string;
  baud: string;
  bits: string;
  stop: string;
  parity: ParityMode;
  flow: FlowMode;
  send_mode: DataMode;
  checksum: ChecksumMode;
  view_mode: ViewMode;
  text_encoding: TextEncoding;
  ending: number;
  follow: boolean;
  show_time: boolean;
  auto_reconnect: boolean;
  interval_ms: number;
  frame_mode: FrameMode;
  frame_timeout_ms: number;
  presets: string[];
}

export interface CommandPreset {
  id: string;
  group: string;
  name: string;
  payload: string;
  mode: DataMode;
  checksum: ChecksumMode;
  ending: number;
}

export interface SessionState {
  id: string;
  title: string;
  port: string;
  baud: string;
  bits: string;
  stop: string;
  parity: ParityMode;
  flow: FlowMode;
  status: ConnectionStatus;
  dtr: boolean;
  rts: boolean;
  lines: LineStates;
  packets: Packet[];
  frozenPackets: Packet[] | null;
  selectedPacketId: number | null;
  rx: number;
  tx: number;
  lost: number;
  expired: number;
  rxRate: number;
  txRate: number;
  viewMode: ViewMode;
  textEncoding: TextEncoding;
  sendMode: DataMode;
  checksum: ChecksumMode;
  ending: number;
  follow: boolean;
  showTime: boolean;
  autoReconnect: boolean;
  frameMode: FrameMode;
  frameTimeoutMs: number;
  autoSend: boolean;
  intervalMs: number;
  intervalInput: string;
  input: string;
  sendHistory: string[];
  historyIndex: number;
  historyDraft: string;
  searchQuery: string;
  searchOpen: boolean;
  fileSending: boolean;
  fileProgress: { sent: number; total: number } | null;
  filePath: string | null;
  captureActive: boolean;
  capturePath: string | null;
  error: string | null;
}

export type HighlightColor = "red" | "amber" | "green" | "blue" | "purple";

export interface HighlightRule {
  id: string;
  pattern: string;
  isRegex: boolean;
  color: HighlightColor;
  enabled: boolean;
}

export type LeftToolPanel = "ports" | "commands" | "transfer" | null;
export type RightToolPanel = "inspector" | null;
