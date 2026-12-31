import type { MatchMode, TextEncoding } from "../types/serial";
import {
  compileSafeRegex,
  findRegexSpan,
  type SafeRegex,
} from "./safeRegex";

const MAX_STREAM_BYTES = 64 * 1024;
const MAX_STREAM_TEXT = 64 * 1024;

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
  textPrefix: string;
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
  regex: SafeRegex | null;
  hexNeedle: number[] | null;
}

function createDecoder(encoding: TextEncoding): TextDecoder {
  try {
    return new TextDecoder(encoding, { fatal: false });
  } catch {
    return new TextDecoder("utf-8", { fatal: false });
  }
}

function lastCodePoint(text: string): string {
  if (!text) return "";
  const last = text.charCodeAt(text.length - 1);
  if (
    last >= 0xdc00 &&
    last <= 0xdfff &&
    text.length > 1
  ) {
    const previous = text.charCodeAt(text.length - 2);
    if (previous >= 0xd800 && previous <= 0xdbff) return text.slice(-2);
  }
  return text.slice(-1);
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
  private textPrefix = "";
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

    if (chunk.length >= MAX_STREAM_BYTES) {
      const start = chunk.length - MAX_STREAM_BYTES;
      this.byteData = Array.from(chunk.slice(start));
      this.byteEnd += chunk.length;
      this.byteBase = this.byteEnd - this.byteData.length;
    } else {
      for (let i = 0; i < chunk.length; i++) {
        this.byteData.push(chunk[i]);
      }
      this.byteEnd += chunk.length;
      if (this.byteData.length > MAX_STREAM_BYTES) {
        const dropped = this.byteData.length - MAX_STREAM_BYTES;
        this.byteData.splice(0, dropped);
        this.byteBase += dropped;
      }
    }

    this.textData += this.decoder.decode(new Uint8Array(chunk), { stream: true });
    this.textEnd = this.textBase + this.textData.length;
    if (this.textData.length > MAX_STREAM_TEXT) {
      const trimmed = trimTextBuffer(
        this.textData,
        this.textData.length - MAX_STREAM_TEXT
      );
      this.textPrefix = lastCodePoint(this.textData.slice(0, trimmed.dropped));
      this.textData = trimmed.text;
      this.textBase += trimmed.dropped;
      this.textEnd = this.textBase + this.textData.length;
    }
  }

  appendMany(chunks: readonly (readonly number[])[]): void {
    let total = 0;
    for (let i = 0; i < chunks.length; i++) total += chunks[i].length;
    if (total === 0) return;
    if (chunks.length === 1) {
      this.append(chunks[0]);
      return;
    }
    const merged = new Uint8Array(total);
    let offset = 0;
    for (let i = 0; i < chunks.length; i++) {
      const chunk = chunks[i];
      for (let j = 0; j < chunk.length; j++) {
        merged[offset++] = chunk[j];
      }
    }
    this.append(merged as unknown as readonly number[]);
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
      textPrefix: this.textPrefix,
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
  let regex: SafeRegex | null = null;
  if (mode === "regex") {
    regex = compileSafeRegex(pattern);
    if (!regex) {
      throw new Error("正则表达式无效或不受支持");
    }
  }
  return {
    token: stream.token,
    mode,
    pattern,
    byteCursor: cursor.byte,
    textCursor: cursor.text,
    lastMatchStart: -1,
    regex,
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
    // A packet is one notification boundary. Consume the whole snapshot after
    // a hit so that a second historical match cannot fire on an unrelated
    // packet later.
    state.byteCursor = snapshot.byteEnd;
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
      state.textCursor = snapshot.textEnd;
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

  // A trim makes the retained window look like the start of the stream. Keep
  // the preceding real code point as context so start anchors cannot match a
  // fake boundary and \b / \B still observe the actual adjacent character.
  const prefix = snapshot.textStart > 0 ? snapshot.textPrefix : "";
  const matchText = prefix + snapshot.text;
  const textOffset = prefix.length;
  const relativeFloor =
    textOffset + Math.max(0, state.textCursor - snapshot.textStart);
  const span = findRegexSpan(regex, matchText, relativeFloor, (candidate) => {
    const localStart = candidate.start - textOffset;
    const localEnd = candidate.end - textOffset;
    if (localStart < 0 || localEnd < 0) return false;
    const absoluteStart = snapshot.textStart + localStart;
    const absoluteEnd = snapshot.textStart + localEnd;
    const isNew = candidate.end === candidate.start
      ? absoluteStart >= state.textCursor
      : absoluteEnd > state.textCursor;
    return isNew && absoluteStart > state.lastMatchStart;
  });
  if (span) {
    const absoluteStart = snapshot.textStart + span.start - textOffset;
    state.textCursor = snapshot.textEnd;
    state.lastMatchStart = absoluteStart;
    return true;
  }

  // Do not walk historical matches again on every packet. The cursor remains
  // at the earliest possible start of an unfinished cross-packet match, and
  // advances to the packet end only after a hit.
  state.textCursor = Math.max(state.textCursor, snapshot.textStart);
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
  if (state.mode === "regex") {
    if (!state.regex) {
      state.regex = compileSafeRegex(state.pattern);
      if (!state.regex) return false;
    }
    return matchRegex(state, snapshot);
  }
  return matchTextLiteral(state, snapshot);
}
