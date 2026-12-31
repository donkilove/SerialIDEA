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
const MAX_AUTO_BUFFER = 64 * 1024;
const MAX_TEXT_LINE = 64 * 1024;
const JUSTFLOAT_TAIL = [0x00, 0x00, 0x80, 0x7f];
const utf8Decoder = new TextDecoder("utf-8", { fatal: false });
const strictUtf8Decoder = new TextDecoder("utf-8", { fatal: true });

function pushBytes(target: number[], source: readonly number[]): void {
  for (let i = 0; i < source.length; i++) {
    target.push(source[i]);
  }
}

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
interface ParsedJustFloatFrame {
  channels: string[];
  values: number[];
  start: number;
  end: number;
}

function parseJustFloatFramesFrom(
  bytes: number[],
  start: number
): ParsedJustFloatFrame[] {
  const frames: ParsedJustFloatFrame[] = [];
  let frameStart = start;

  for (let i = start; i <= bytes.length - 4; i++) {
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
            start: frameStart,
            end: i + 4,
          });
        }
      }
      frameStart = i + 4;
      i += 3;
    }
  }
  return frames;
}

function parseJustFloatFrames(bytes: number[]): ParsedJustFloatFrame[] {
  return parseJustFloatFramesFrom(bytes, 0);
}

function parseJustFloat(bytes: number[]): { channels: string[]; values: number[] }[] {
  return parseJustFloatFrames(bytes).map(({ channels, values }) => ({ channels, values }));
}

/**
 * Strip printable banner/log bytes before probing JustFloat. A valid frame
 * starts at a JustFloat boundary, so blindly parsing offset 0 can reinterpret
 * an aligned banner (for example "ABC\n") as floating-point channel data.
 */
function completeNonNumericLinePrefixLength(bytes: number[]): number {
  const lastNewline = bytes.lastIndexOf(0x0a);
  if (lastNewline < 0) return 0;
  const completeBytes = bytes.slice(0, lastNewline + 1);
  let completeText: string;
  try {
    completeText = strictUtf8Decoder.decode(new Uint8Array(completeBytes));
  } catch {
    return 0;
  }
  if (!isPrintableText(completeText)) return 0;
  if (completeText.split("\n").some((line) => parseTextLine(line) !== null)) {
    return 0;
  }
  return completeBytes.length;
}

function printablePrefixLength(bytes: number[]): number {
  let end = 0;
  while (end < bytes.length) {
    const byte = bytes[end];
    if (byte === 0x0a || byte === 0x0d || byte === 0x09) {
      end += 1;
      continue;
    }
    if (byte < 0x20) break;
    if (byte >= 0x80) {
      let width = 0;
      if ((byte & 0xe0) === 0xc0) width = 2;
      else if ((byte & 0xf0) === 0xe0) width = 3;
      else if ((byte & 0xf8) === 0xf0) width = 4;
      if (width === 0 || end + width > bytes.length) break;
      let valid = true;
      for (let offset = 1; offset < width; offset++) {
        if ((bytes[end + offset] & 0xc0) !== 0x80) {
          valid = false;
          break;
        }
      }
      if (!valid) break;
      end += width;
      continue;
    }
    end += 1;
  }
  return end;
}

function findAutoJustFloatFrames(
  bytes: number[]
): { frames: ParsedJustFloatFrame[]; start: number } | null {
  const linePrefix = completeNonNumericLinePrefixLength(bytes);
  if (linePrefix > 0) {
    const frames = parseJustFloatFramesFrom(bytes, linePrefix);
    if (frames.length > 0 && frames[0].start === linePrefix) {
      return { frames, start: linePrefix };
    }
  }

  // A printable prefix can also be part of a real float payload. Prefer a
  // validated frame at offset 0 before stripping anything. An all-zero first
  // float is ambiguous with leading padding, so resolve it with later frames.
  const direct = parseJustFloatFramesFrom(bytes, 0);
  const startsWithZeroFloat =
    bytes.length >= 4 && bytes.slice(0, 4).every((byte) => byte === 0);
  if (direct.length > 0 && direct[0].start === 0) {
    const directIsConsistent =
      direct.length >= 2 &&
      direct.every((frame) => frame.values.length === direct[0].values.length);
    if (!startsWithZeroFloat || directIsConsistent) {
      return { frames: direct, start: 0 };
    }
  }

  const printablePrefix = printablePrefixLength(bytes);
  if (printablePrefix > 0) {
    const frames = parseJustFloatFramesFrom(bytes, printablePrefix);
    if (frames.length > 0 && frames[0].start === printablePrefix) {
      return { frames, start: printablePrefix };
    }
  }

  // Resynchronize only when the frame boundary is unambiguous. With two or more
  // tails, the gap between consecutive tails uniquely defines the channel count
  // for both single- and multi-channel JustFloat streams. With a single tail,
  // accept only when there is exactly one valid frame-start candidate.
  const tails: number[] = [];
  for (let i = 4; i <= bytes.length - 4; i++) {
    if (isJustFloatTail(bytes, i)) {
      tails.push(i);
      i += 3;
    }
  }
  if (tails.length === 0) return null;

  if (tails.length >= 2) {
    for (let t = 0; t < tails.length - 1; t++) {
      const firstTail = tails[t];
      const secondTail = tails[t + 1];
      const payloadLen = secondTail - (firstTail + 4);
      if (payloadLen < 4 || payloadLen % 4 !== 0) continue;
      const expectedChannels = payloadLen / 4;

      const candidateStart = firstTail - payloadLen;
      if (candidateStart >= 0) {
        const frames = parseJustFloatFramesFrom(bytes, candidateStart);
        if (
          frames.length >= 2 &&
          frames[0].start === candidateStart &&
          frames.every((frame) => frame.channels.length === expectedChannels)
        ) {
          return { frames, start: candidateStart };
        }
      }

      const secondStart = firstTail + 4;
      const framesFromSecond = parseJustFloatFramesFrom(bytes, secondStart);
      if (
        framesFromSecond.length >= 1 &&
        framesFromSecond[0].start === secondStart &&
        framesFromSecond.every((frame) => frame.channels.length === expectedChannels)
      ) {
        return { frames: framesFromSecond, start: secondStart };
      }
    }
    return null;
  }

  const tail = tails[0];
  let uniqueMatch: { frames: ParsedJustFloatFrame[]; start: number } | null = null;
  for (let start = tail - 4; start >= 0; start -= 4) {
    const frames = parseJustFloatFramesFrom(bytes, start);
    if (frames.length === 0 || frames[0].start !== start) continue;
    if (uniqueMatch !== null) return null;
    uniqueMatch = { frames, start };
  }
  return uniqueMatch;
}

function hasIncompleteUtf8Suffix(bytes: number[]): boolean {
  if (bytes.length === 0) return false;
  let leadIndex = bytes.length - 1;
  let continuations = 0;
  while (
    leadIndex >= 0 &&
    bytes[leadIndex] >= 0x80 &&
    bytes[leadIndex] <= 0xbf &&
    continuations < 3
  ) {
    leadIndex -= 1;
    continuations += 1;
  }
  if (leadIndex < 0) return false;
  const lead = bytes[leadIndex];
  let width = 0;
  if ((lead & 0xe0) === 0xc0) width = 2;
  else if ((lead & 0xf0) === 0xe0) width = 3;
  else if ((lead & 0xf8) === 0xf0) width = 4;
  if (width === 0) return false;
  return continuations + 1 < width;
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
    const detected = findAutoJustFloatFrames(bytes);
    if (detected) {
      return detected.frames.map(({ channels, values }) => ({ channels, values }));
    }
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
  private pendingDecoderTime = "";
  private binaryBuffer: number[] = [];
  private binaryTime = "";
  private autoBuffer: number[] = [];
  private autoSegments: { bytes: number[]; time: string }[] = [];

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

    pushBytes(this.autoBuffer, packet.bytes);
    this.autoSegments.push({ bytes: [...packet.bytes], time: packet.time });

    while (this.autoBuffer.length > 0) {
      const detected = findAutoJustFloatFrames(this.autoBuffer);
      if (detected) {
        if (detected.start > 0) this.dropAutoPrefix(detected.start);
        this.mode = "justfloat";
        return this.takeAutoSegments().flatMap((segment) =>
          this.appendBinary(segment.time, segment.bytes)
        );
      }

      const lastNewline = this.autoBuffer.lastIndexOf(0x0a);
      if (lastNewline >= 0) {
        const completeBytes = this.autoBuffer.slice(0, lastNewline + 1);
        let completeText: string;
        try {
          completeText = strictUtf8Decoder.decode(new Uint8Array(completeBytes));
        } catch {
          completeText = "";
        }

        if (isPrintableText(completeText) && completeText.length > 0) {
          if (completeText.split("\n").some((line) => parseTextLine(line) !== null)) {
            this.mode = "text";
            return this.takeAutoSegments().flatMap((segment) =>
              this.appendText(segment.time, segment.bytes)
            );
          }

          // A banner or log line is not valid telemetry. Drop it before any
          // JustFloat probe so aligned text cannot masquerade as float data.
          this.dropAutoPrefix(completeBytes.length);
          continue;
        }
      }

      let decoded = "";
      let printable = true;
      try {
        decoded = strictUtf8Decoder.decode(new Uint8Array(this.autoBuffer));
        printable = isPrintableText(decoded);
      } catch {
        printable = false;
      }

      if (!printable) {
        if (this.autoBuffer.length < 256) return [];
        this.mode = "justfloat";
        return this.takeAutoSegments().flatMap((segment) =>
          this.appendBinary(segment.time, segment.bytes)
        );
      }

      if (this.autoBuffer.length < MAX_AUTO_BUFFER) return [];

      // An endless printable banner without a valid numeric line must not grow
      // without bound. Discard it and continue in unknown-protocol mode.
      this.autoBuffer = [];
      this.autoSegments = [];
      return [];
    }

    return [];
  }

  private takeAutoSegments(): { time: string; bytes: number[] }[] {
    const segments = this.autoSegments;
    this.autoBuffer = [];
    this.autoSegments = [];
    return segments;
  }

  private dropAutoPrefix(count: number): void {
    this.autoBuffer.splice(0, count);
    let remaining = count;
    while (remaining > 0 && this.autoSegments.length > 0) {
      const segment = this.autoSegments[0];
      if (segment.bytes.length <= remaining) {
        remaining -= segment.bytes.length;
        this.autoSegments.shift();
      } else {
        segment.bytes.splice(0, remaining);
        remaining = 0;
      }
    }
  }

  private appendText(time: string, bytes: number[]): PlotFrame[] {
    if (bytes.length === 0) return [];
    const hadFullPartialLine = this.textLine.length > 0;
    const hadPendingDecoder = !hadFullPartialLine && this.pendingDecoderTime !== "";
    const lineStartTime =
      this.textLineTime || this.pendingDecoderTime || time;
    const decoded = this.textDecoder.decode(new Uint8Array(bytes), { stream: true });
    const endedWithIncompleteUtf8 = hasIncompleteUtf8Suffix(bytes);
    if (!decoded) {
      if (!hadFullPartialLine) {
        this.pendingDecoderTime ||= time;
      }
      return [];
    }
    this.pendingDecoderTime = "";
    const combined = this.textLine + decoded;
    const lines = combined.split("\n");
    const tail = lines.pop() ?? "";

    const frames: PlotFrame[] = [];
    let completeLength = 0;
    for (let index = 0; index < lines.length; index++) {
      const line = lines[index];
      completeLength += line.length + 1;
      const parsed = parseTextLine(line);
      if (parsed) {
        const frameTime =
          index === 0 && (hadFullPartialLine || hadPendingDecoder)
            ? lineStartTime
            : time;
        frames.push({ ...parsed, time: frameTime });
      }
    }

    this.textLine = tail;
    if (tail.length > 0) {
      const remainingText = combined.slice(completeLength);
      if (!hadFullPartialLine && completeLength === 0) {
        this.textLineTime = hadPendingDecoder ? lineStartTime : time;
      } else if (remainingText.length === decoded.length) {
        // All decoded text belongs to a partial line that started in this packet.
        this.textLineTime = time;
      } else if (lines.length > 0) {
        // A new partial line starts after completed lines in this packet.
        this.textLineTime = time;
      }
    } else {
      this.textLineTime = "";
    }

    if (this.textLine.length > MAX_TEXT_LINE) {
      let start = this.textLine.length - MAX_TEXT_LINE;
      const code = this.textLine.charCodeAt(start - 1);
      if (code >= 0xd800 && code <= 0xdbff) start += 1;
      this.textLine = this.textLine.slice(start);
      this.textLineTime = time;
    }
    if (this.textLine.length === 0 && endedWithIncompleteUtf8) {
      this.pendingDecoderTime = time;
    }
    return frames;
  }

  private appendBinary(time: string, bytes: number[]): PlotFrame[] {
    if (bytes.length === 0) return [];
    if (!this.binaryTime) this.binaryTime = time;
    let previousLength = this.binaryBuffer.length;
    pushBytes(this.binaryBuffer, bytes);
    if (this.binaryBuffer.length > 64 * 1024) {
      this.binaryBuffer.splice(0, this.binaryBuffer.length - 64 * 1024);
      this.binaryTime = time;
      previousLength = 0;
    }

    const parsed = parseJustFloatFrames(this.binaryBuffer);
    const frames = parsed.map((frame) => ({
      channels: frame.channels,
      values: frame.values,
      time: frame.start < previousLength ? this.binaryTime : time,
    }));
    const consumed = parsed.length > 0 ? parsed[parsed.length - 1].end : 0;
    if (consumed > 0) {
      this.binaryBuffer.splice(0, consumed);
      this.binaryTime = this.binaryBuffer.length > 0 ? time : "";
    }
    return frames;
  }
}

function isPrintableText(text: string): boolean {
  return Array.from(text).every(
    (char) => char === "\r" || char === "\n" || char === "\t" || char >= " "
  );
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
