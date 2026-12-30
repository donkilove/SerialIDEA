import type { Packet } from "../types/serial";

export type PlotProtocol = "auto" | "text" | "justfloat";

export interface PlotSample {
  seq: number;
  time: string;
  values: number[];
}

export interface PlotSeries {
  channels: string[];
  samples: PlotSample[];
}

export interface PlotFrame {
  channels: string[];
  values: number[];
  time: string;
}

export const PLOT_COLORS = [
  "#5cd68d", // green
  "#7cc0ff", // sky blue
  "#f5b971", // amber
  "#ff707e", // coral red
  "#c084fc", // purple
  "#38bdf8", // cyan
  "#facc15", // yellow
  "#fb7185", // rose
];

const MAX_PLOT_SAMPLES = 2000;
const JUSTFLOAT_TAIL = [0x00, 0x00, 0x80, 0x7f];
const utf8Decoder = new TextDecoder("utf-8", { fatal: false });

function isJustFloatTail(bytes: number[], offset: number): boolean {
  return (
    bytes[offset] === JUSTFLOAT_TAIL[0] &&
    bytes[offset + 1] === JUSTFLOAT_TAIL[1] &&
    bytes[offset + 2] === JUSTFLOAT_TAIL[2] &&
    bytes[offset + 3] === JUSTFLOAT_TAIL[3]
  );
}

/**
 * Parse VOFA+ JustFloat binary frames: [f32_0, f32_1, ..., 0x00, 0x00, 0x80, 0x7F].
 */
function parseJustFloat(bytes: number[]): { channels: string[]; values: number[] }[] {
  const frames: { channels: string[]; values: number[] }[] = [];
  let frameStart = 0;

  for (let i = 0; i <= bytes.length - 4; i++) {
    if (isJustFloatTail(bytes, i)) {
      const payloadLen = i - frameStart;
      if (payloadLen >= 4 && payloadLen % 4 === 0) {
        const chCount = payloadLen / 4;
        const arr = new Uint8Array(bytes.slice(frameStart, i));
        const view = new DataView(arr.buffer);
        const values: number[] = [];
        let valid = true;
        for (let c = 0; c < chCount; c++) {
          const v = view.getFloat32(c * 4, true);
          if (!Number.isFinite(v)) {
            valid = false;
            break;
          }
          values.push(v);
        }
        if (valid && values.length > 0) {
          frames.push({
            channels: values.map((_, idx) => `CH${idx + 1}`),
            values,
          });
        }
      }
      frameStart = i + 4;
      i += 3;
    }
  }
  return frames;
}

const NUMBER_RE = /^[+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?$/;
const KV_RE = /([A-Za-z_][\w.-]*)\s*[:=]\s*([+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?)/g;

/**
 * Parse text-based numeric telemetry:
 * - VOFA+ FireWater: `prefix: 1.2, 3.4, 5.6` or `1.2, 3.4, 5.6`
 * - Key-Value: `temp:25.4, hum=60.2` or `x=1.0 y=2.0 z=-0.5`
 */
function parseTextLine(
  rawLine: string
): { channels: string[]; values: number[] } | null {
  const line = rawLine.trim();
  if (!line) return null;

  // 1) Check VOFA+ FireWater prefix `name: 1.2, 3.4, 5.6` where multiple numbers follow a single colon
  const colonIdx = line.indexOf(":");
  const eqIdx = line.indexOf("=");
  if (colonIdx > 0 && (eqIdx === -1 || colonIdx < eqIdx)) {
    const rest = line.slice(colonIdx + 1).trim();
    const parts = rest.split(/[\s,;]+/).filter(Boolean);
    if (parts.length >= 2 && parts.every((p) => NUMBER_RE.test(p))) {
      const prefix = line.slice(0, colonIdx).trim();
      const values = parts.map(Number);
      if (values.every(Number.isFinite)) {
        return {
          channels: values.map((_, idx) =>
            prefix ? `${prefix}${idx + 1}` : `CH${idx + 1}`
          ),
          values,
        };
      }
    }
  }

  // 2) Check Key-Value pairs (`temp:25.4, vol=3.3`)
  const kvChannels: string[] = [];
  const kvValues: number[] = [];
  KV_RE.lastIndex = 0;
  let m: RegExpExecArray | null;
  while ((m = KV_RE.exec(line)) !== null) {
    const num = Number(m[2]);
    if (Number.isFinite(num)) {
      kvChannels.push(m[1]);
      kvValues.push(num);
    }
  }
  if (kvValues.length > 0) {
    return { channels: kvChannels, values: kvValues };
  }

  // 3) Pure CSV / whitespace-separated numbers (`12.3, 45.6, 78.9`)
  const tokens = line.split(/[\s,;]+/).filter(Boolean);
  if (tokens.length > 0 && tokens.every((t) => NUMBER_RE.test(t))) {
    const values = tokens.map(Number);
    if (values.every(Number.isFinite)) {
      return {
        channels: values.map((_, idx) => `CH${idx + 1}`),
        values,
      };
    }
  }

  return null;
}

export function extractPlotFrames(
  bytes: number[],
  protocol: PlotProtocol
): { channels: string[]; values: number[] }[] {
  if (bytes.length === 0) return [];

  if (protocol === "justfloat") {
    return parseJustFloat(bytes);
  }

  if (protocol === "auto") {
    const jf = parseJustFloat(bytes);
    if (jf.length > 0) return jf;
  }

  const text = utf8Decoder.decode(new Uint8Array(bytes));
  const lines = text.split(/\r?\n/);
  const out: { channels: string[]; values: number[] }[] = [];
  for (const line of lines) {
    const parsed = parseTextLine(line);
    if (parsed) out.push(parsed);
  }
  return out;
}

export function appendPlotSamples(
  current: PlotSeries,
  time: string,
  frames: { channels: string[]; values: number[] }[]
): PlotSeries {
  if (frames.length === 0) return current;

  const channels = [...current.channels];
  const samples = [...current.samples];
  let seq = samples.length > 0 ? samples[samples.length - 1].seq : 0;

  for (const frame of frames) {
    // Map each incoming channel name onto existing channel indices
    const row: number[] = new Array(channels.length).fill(Number.NaN);
    for (let i = 0; i < frame.values.length; i++) {
      const name = frame.channels[i] || `CH${i + 1}`;
      let chIdx = channels.indexOf(name);
      if (chIdx === -1) {
        chIdx = channels.length;
        channels.push(name);
        row.push(frame.values[i]);
      } else {
        row[chIdx] = frame.values[i];
      }
    }
    seq += 1;
    samples.push({ seq, time, values: row });
  }

  const trimmed =
    samples.length > MAX_PLOT_SAMPLES
      ? samples.slice(-MAX_PLOT_SAMPLES)
      : samples;

  return { channels, samples: trimmed };
}

export class PlotStreamDecoder {
  readonly protocol: PlotProtocol;
  private mode: "unknown" | "text" | "justfloat";
  private textDecoder = new TextDecoder("utf-8", { fatal: false });
  private textLine = "";
  private textLineTime = "";
  private binaryBuffer: number[] = [];
  private binaryTime = "";
  private autoBuffer: number[] = [];
  private autoTime = "";

  constructor(protocol: PlotProtocol) {
    this.protocol = protocol;
    this.mode = protocol === "auto" ? "unknown" : protocol;
  }

  append(packet: Packet): PlotFrame[] {
    if (this.protocol !== "auto") {
      return this.mode === "justfloat"
        ? this.appendBinary(packet.time, packet.bytes)
        : this.appendText(packet.time, packet.bytes);
    }

    if (this.mode === "text") return this.appendText(packet.time, packet.bytes);
    if (this.mode === "justfloat") return this.appendBinary(packet.time, packet.bytes);

    if (!this.autoTime) this.autoTime = packet.time;
    this.autoBuffer.push(...packet.bytes);
    const decoded = new TextDecoder("utf-8", { fatal: false }).decode(
      new Uint8Array(this.autoBuffer)
    );
    const printable = Array.from(decoded).every(
      (char) => char === "\r" || char === "\n" || char === "\t" || char >= " "
    );
    const hasTail = parseJustFloat(this.autoBuffer).length > 0;
    if (!printable && !hasTail && this.autoBuffer.length < 64) return [];

    const useBinary = hasTail || !printable;
    const buffered = this.autoBuffer;
    const bufferedTime = this.autoTime;
    this.autoBuffer = [];
    this.autoTime = "";
    if (useBinary) {
      this.mode = "justfloat";
      return this.appendBinary(bufferedTime, buffered);
    }
    this.mode = "text";
    return this.appendText(bufferedTime, buffered);
  }

  private appendText(time: string, bytes: number[]): PlotFrame[] {
    if (bytes.length === 0) return [];
    const hadPartialLine = this.textLine.length > 0;
    const lineStartTime = this.textLineTime || time;
    this.textLine += this.textDecoder.decode(new Uint8Array(bytes), { stream: true });
    const lines = this.textLine.split("\n");
    const tail = lines.pop() ?? "";
    this.textLine = tail;

    const frames: PlotFrame[] = [];
    for (const line of lines) {
      const parsed = parseTextLine(line);
      if (parsed) frames.push({ ...parsed, time: lineStartTime });
    }

    if (tail.length > 0) {
      this.textLineTime = lines.length > 0 || !hadPartialLine ? time : lineStartTime;
    } else {
      this.textLineTime = "";
    }
    return frames;
  }

  private appendBinary(time: string, bytes: number[]): PlotFrame[] {
    if (bytes.length === 0) return [];
    if (!this.binaryTime) this.binaryTime = time;
    this.binaryBuffer.push(...bytes);
    if (this.binaryBuffer.length > 64 * 1024) {
      this.binaryBuffer.splice(0, this.binaryBuffer.length - 64 * 1024);
      this.binaryTime = time;
    }

    const frames = parseJustFloat(this.binaryBuffer).map((frame) => ({
      ...frame,
      time: this.binaryTime,
    }));
    const consumed = lastJustFloatFrameEnd(this.binaryBuffer);
    if (consumed > 0) {
      this.binaryBuffer.splice(0, consumed);
      this.binaryTime = time;
    }
    return frames;
  }
}

function lastJustFloatFrameEnd(bytes: number[]): number {
  let end = 0;
  for (let i = 0; i <= bytes.length - 4; i++) {
    if (isJustFloatTail(bytes, i)) {
      end = i + 4;
      i += 3;
    }
  }
  return end;
}

export function appendNewPacketSamples(
  current: PlotSeries,
  packets: Packet[],
  afterId: number,
  protocol: PlotProtocol,
  decoder = new PlotStreamDecoder(protocol)
): { series: PlotSeries; processedThroughId: number } {
  const latestId = packets.length > 0 ? packets[packets.length - 1].id : afterId;
  if (latestId <= afterId) {
    return { series: current, processedThroughId: afterId };
  }

  let start = packets.length;
  while (start > 0 && packets[start - 1].id > afterId) start -= 1;

  let series = current;
  for (let i = start; i < packets.length; i++) {
    const packet = packets[i];
    if (packet.tx || packet.id <= afterId) continue;
    const frames = decoder.append(packet);
    for (const frame of frames) {
      series = appendPlotSamples(series, frame.time, [frame]);
    }
  }

  return {
    series,
    processedThroughId: Math.max(afterId, latestId),
  };
}

export function buildPlotCsv(series: PlotSeries): string {
  const header = ["seq", "time", ...series.channels].join(",");
  const lines = series.samples.map((s) => {
    const vals = series.channels.map((_, idx) => {
      const v = s.values[idx];
      return v !== undefined && Number.isFinite(v) ? String(v) : "";
    });
    return [s.seq, s.time, ...vals].join(",");
  });
  return `${header}\n${lines.join("\n")}\n`;
}
