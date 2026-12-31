export type DataMode = "T" | "H" | "D";
export type ViewMode = "T" | "H" | "S" | "D";
export type DirectionFilter = "all" | "rx" | "tx";
export type TextEncoding = "utf-8" | "gb18030";
export type ParityMode = "N" | "O" | "E";
export type FlowMode = "N" | "H" | "S";
export type ChecksumMode =
  | "N"
  | "X"
  | "S"
  | "L"
  | "8"
  | "C"
  | "M"
  | "K"
  | "k"
  | "3"
  | "4";
export type FrameMode = "I" | "N" | "R";
export type ConnectionStatus = "disconnected" | "opening" | "connected" | "reconnecting";
export type PlotProtocol = "auto" | "text" | "justfloat";

export interface PlotSample {
  seq: number;
  time: string;
  values: (number | null)[];
}

export interface PlotSeries {
  channels: string[];
  samples: PlotSample[];
}

export interface PlotterSnapshot {
  plot_epoch: number;
  series: PlotSeries;
}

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
  | { kind: "opened"; reconnected: boolean }
  | {
      kind: "packets";
      packets: Packet[];
      analysis_packets: Packet[];
      rx: number;
      tx: number;
      lost: number;
      expired: number;
    }
  | { kind: "rates"; rx_rate: number; tx_rate: number }
  | { kind: "lines"; lines: LineStates }
  | { kind: "fileProgress"; sent: number; total: number }
  | { kind: "fileFinished"; cancelled: boolean; error: string | null }
  | { kind: "captureState"; active: boolean; error: string | null }
  | {
      kind: "plotSamples";
      channels: string[];
      samples: PlotSample[];
      plot_epoch: number;
    }
  | { kind: "autoReplyHits"; hits: Record<string, number> }
  | { kind: "autoSendState"; active: boolean; error: string | null }
  | { kind: "sequenceStatus"; running: boolean; state: SequenceRunState | null }
  | { kind: "reconnecting"; message: string | null }
  | { kind: "error"; message: string }
  | { kind: "closed" };

export interface ByteInspection {
  length: number;
  utf8: string;
  gb18030: string;
  hex: string;
  dec: string;
  xor8: string;
  sum8: string;
  lrc: string;
  crc8Maxim: string;
  crc16Le: string;
  crc16Ccitt: string;
  crc32: string;
  u16Le: number | null;
  u16Be: number | null;
  i16Le: number | null;
  u32Le: number | null;
  u32Be: number | null;
  f32Le: number | null;
  f32Be: number | null;
}

export interface SessionBatch {
  session_id: string;
  generation: number;
  clear_epoch: number;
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
  frame_header: string;
  frame_footer: string;
  escape_text: boolean;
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
  connectionGeneration: number;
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
  directionFilter: DirectionFilter;
  textEncoding: TextEncoding;
  sendMode: DataMode;
  checksum: ChecksumMode;
  ending: number;
  follow: boolean;
  showTime: boolean;
  autoReconnect: boolean;
  frameMode: FrameMode;
  frameTimeoutMs: number;
  frameHeader: string;
  frameFooter: string;
  escapeText: boolean;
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
  autoReplyEnabled: boolean;
  autoReplyHits: Record<string, number>;
  sequenceRunning: boolean;
  sequenceState: SequenceRunState | null;
  plotProtocol: PlotProtocol;
  plotEpoch: number;
  plotSeries: PlotSeries;
  error: string | null;
}

export type StepRunStatus = "idle" | "running" | "pass" | "fail";

export interface SequenceStep {
  id: string;
  name: string;
  enabled: boolean;
  payload: string;
  mode: DataMode;
  checksum: ChecksumMode;
  ending: number;
  delayMs: number;
  expectMode: MatchMode;
  expectPattern: string;
  timeoutMs: number;
}

export interface CommandSequence {
  id: string;
  name: string;
  loops: number;
  stopOnFail: boolean;
  steps: SequenceStep[];
}

export interface SequenceRunState {
  sequenceId: string;
  currentLoop: number;
  totalLoops: number;
  passCount: number;
  failCount: number;
  stepStatuses: Record<string, { status: StepRunStatus; detail?: string }>;
  summary: string;
}

export type MatchMode = "text" | "hex" | "regex";

export interface AutoReplyRule {
  id: string;
  name: string;
  enabled: boolean;
  matchMode: MatchMode;
  matchPattern: string;
  replyPayload: string;
  replyMode: DataMode;
  replyChecksum: ChecksumMode;
  replyEnding: number;
  delayMs: number;
}

export type HighlightColor = "red" | "amber" | "green" | "blue" | "purple";

export interface HighlightRule {
  id: string;
  pattern: string;
  isRegex: boolean;
  color: HighlightColor;
  enabled: boolean;
}

export interface HighlightSegment {
  text: string;
  color: HighlightColor | null;
}

export interface HighlightedLine {
  segments: HighlightSegment[];
  primaryColor: HighlightColor | null;
}

export type LeftToolPanel =
  | "ports"
  | "commands"
  | "transfer"
  | "autoreply"
  | "sequence"
  | null;
export type RightToolPanel = "inspector" | null;

export interface WorkbenchLayout {
  leftPanel: LeftToolPanel;
  leftWidth: number;
  rightPanel: RightToolPanel;
  rightWidth: number;
  composerOpen: boolean;
  composerHeight: number;
  plotterOpen: boolean;
  plotterHeight: number;
}
