import type { MatchMode, TextEncoding } from "../types/serial";

const MAX_STREAM_BYTES = 64 * 1024;
const MAX_STREAM_TEXT = 64 * 1024;
const REGEX_OVERLAP_CHARS = 4096;

let streamTokenSeq = 0;

export interface StreamCursor {
  byte: number;
  text: number;
}

export interface StreamSnapshot {
  token: number;
  generation: number;
  encoding: TextEncoding;
  bytes: readonly number[];
  byteStart: number;
  byteEnd: number;
  text: string;
  textStart: number;
  textEnd: number;
}

export interface StreamPatternState {
  token: number;
  mode: MatchMode;
  pattern: string;
  byteCursor: number;
  textCursor: number;
  lastMatchStart: number;
  regex: RegExp | null;
  hexNeedle: number[] | null;
}

function createDecoder(encoding: TextEncoding): TextDecoder {
  try {
    return new TextDecoder(encoding, { fatal: false });
  } catch {
    return new TextDecoder("utf-8", { fatal: false });
  }
}

function trimTextBuffer(text: string, excess: number): { text: string; dropped: number } {
  let dropped = Math.min(excess, text.length);
  if (dropped > 0 && dropped < text.length) {
    const code = text.charCodeAt(dropped - 1);
    if (code >= 0xd800 && code <= 0xdbff) dropped += 1;
  }
  return { text: text.slice(dropped), dropped };
}

export class RxAnalysisStream {
  readonly token = ++streamTokenSeq;
  readonly generation: number;
  readonly encoding: TextEncoding;

  private decoder: TextDecoder;
  private byteData: number[] = [];
  private byteBase = 0;
  private byteEnd = 0;
  private textData = "";
  private textBase = 0;
  private textEnd = 0;

  constructor(generation: number, encoding: TextEncoding) {
    this.generation = generation;
    this.encoding = encoding;
    this.decoder = createDecoder(encoding);
  }

  cursor(): StreamCursor {
    return { byte: this.byteEnd, text: this.textEnd };
  }

  append(chunk: readonly number[]): void {
    if (chunk.length === 0) return;

    this.byteData.push(...chunk);
    this.byteEnd += chunk.length;
    if (this.byteData.length > MAX_STREAM_BYTES) {
      const dropped = this.byteData.length - MAX_STREAM_BYTES;
      this.byteData.splice(0, dropped);
      this.byteBase += dropped;
    }

    this.textData += this.decoder.decode(new Uint8Array(chunk), { stream: true });
    this.textEnd = this.textBase + this.textData.length;
    if (this.textData.length > MAX_STREAM_TEXT) {
      const trimmed = trimTextBuffer(
        this.textData,
        this.textData.length - MAX_STREAM_TEXT
      );
      this.textData = trimmed.text;
      this.textBase += trimmed.dropped;
      this.textEnd = this.textBase + this.textData.length;
    }
  }

  snapshot(): StreamSnapshot {
    return {
      token: this.token,
      generation: this.generation,
      encoding: this.encoding,
      bytes: this.byteData,
      byteStart: this.byteBase,
      byteEnd: this.byteEnd,
      text: this.textData,
      textStart: this.textBase,
      textEnd: this.textEnd,
    };
  }
}

function normalizeHexPattern(pattern: string): number[] | null {
  const cleaned = pattern.replace(/\s+/g, "").toUpperCase();
  if (cleaned.length === 0 || cleaned.length % 2 !== 0 || !/^[0-9A-F]+$/.test(cleaned)) {
    return null;
  }
  const out: number[] = [];
  for (let i = 0; i < cleaned.length; i += 2) {
    out.push(Number.parseInt(cleaned.slice(i, i + 2), 16));
  }
  return out;
}

export function createStreamPatternState(
  stream: RxAnalysisStream,
  mode: MatchMode,
  pattern: string
): StreamPatternState {
  const cursor = stream.cursor();
  return {
    token: stream.token,
    mode,
    pattern,
    byteCursor: cursor.byte,
    textCursor: cursor.text,
    lastMatchStart: -1,
    regex: mode === "regex" ? new RegExp(pattern, "gi") : null,
    hexNeedle: mode === "hex" ? normalizeHexPattern(pattern) : null,
  };
}

function resetForNewStream(
  state: StreamPatternState,
  snapshot: StreamSnapshot
): void {
  state.token = snapshot.token;
  state.byteCursor = snapshot.byteStart;
  state.textCursor = snapshot.textStart;
  state.lastMatchStart = -1;
}

function matchHex(
  state: StreamPatternState,
  snapshot: StreamSnapshot
): boolean {
  const needle = state.hexNeedle;
  if (!needle || needle.length === 0) return false;

  const overlap = needle.length - 1;
  const searchStart = Math.max(state.byteCursor - overlap, snapshot.byteStart);
  const localStart = Math.max(0, searchStart - snapshot.byteStart);
  const lastStart = snapshot.bytes.length - needle.length;

  for (let i = localStart; i <= lastStart; i++) {
    let matched = true;
    for (let j = 0; j < needle.length; j++) {
      if (snapshot.bytes[i + j] !== needle[j]) {
        matched = false;
        break;
      }
    }
    if (!matched) continue;
    const absoluteStart = snapshot.byteStart + i;
    const absoluteEnd = absoluteStart + needle.length;
    if (absoluteEnd <= state.byteCursor) continue;
    state.byteCursor = absoluteEnd;
    state.lastMatchStart = absoluteStart;
    return true;
  }

  state.byteCursor = Math.max(state.byteCursor, snapshot.byteEnd - overlap);
  return false;
}

function matchTextLiteral(
  state: StreamPatternState,
  snapshot: StreamSnapshot
): boolean {
  if (!state.pattern) return false;
  const overlap = Math.max(0, state.pattern.length - 1);
  const searchStart = Math.max(state.textCursor - overlap, snapshot.textStart);
  const localStart = Math.max(0, searchStart - snapshot.textStart);
  let found = snapshot.text.indexOf(state.pattern, localStart);

  while (found >= 0) {
    const absoluteStart = snapshot.textStart + found;
    const absoluteEnd = absoluteStart + state.pattern.length;
    if (absoluteEnd > state.textCursor) {
      state.textCursor = absoluteEnd;
      state.lastMatchStart = absoluteStart;
      return true;
    }
    found = snapshot.text.indexOf(state.pattern, found + 1);
  }

  state.textCursor = Math.max(state.textCursor, snapshot.textEnd - overlap);
  return false;
}

function matchRegex(
  state: StreamPatternState,
  snapshot: StreamSnapshot
): boolean {
  const regex = state.regex;
  if (!regex || !state.pattern) return false;

  regex.lastIndex = 0;
  let match: RegExpExecArray | null;
  while ((match = regex.exec(snapshot.text)) !== null) {
    if (match[0].length === 0) {
      regex.lastIndex += 1;
      continue;
    }
    const absoluteStart = snapshot.textStart + match.index;
    const absoluteEnd = absoluteStart + match[0].length;
    if (absoluteEnd > state.textCursor && absoluteStart > state.lastMatchStart) {
      state.textCursor = absoluteEnd;
      state.lastMatchStart = absoluteStart;
      return true;
    }
  }

  state.textCursor = Math.max(
    state.textCursor,
    snapshot.textEnd - Math.min(REGEX_OVERLAP_CHARS, snapshot.text.length)
  );
  return false;
}

export function findNewStreamMatch(
  stream: RxAnalysisStream,
  state: StreamPatternState
): boolean {
  const snapshot = stream.snapshot();
  if (state.token !== snapshot.token) {
    resetForNewStream(state, snapshot);
  }

  if (!state.hexNeedle && state.mode === "hex") {
    state.hexNeedle = normalizeHexPattern(state.pattern);
  }

  if (state.mode === "hex") return matchHex(state, snapshot);
  if (state.mode === "regex") return matchRegex(state, snapshot);
  return matchTextLiteral(state, snapshot);
}
