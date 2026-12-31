import { RE2JS, type Matcher } from "re2js";

const MAX_REGEX_LENGTH = 4096;
const MAX_REGEX_PROGRAM_SIZE = 20_000;
const MAX_MATCHES_PER_SCAN = 512;

export type SafeRegex = RE2JS;

export interface RegexSpan {
  start: number;
  end: number;
}

export type RegexSpanPredicate = (span: RegexSpan) => boolean;

export function compileSafeRegex(pattern: string): SafeRegex | null {
  if (!pattern || !isSupportedRegexSubset(pattern)) return null;
  if (new TextEncoder().encode(pattern).length > MAX_REGEX_LENGTH) return null;
  try {
    const regex = RE2JS.compile(pattern, RE2JS.CASE_INSENSITIVE);
    if (regex.programSize() > MAX_REGEX_PROGRAM_SIZE) return null;
    return regex;
  } catch {
    return null;
  }
}

export function validateSafeRegex(pattern: string): string | null {
  if (!pattern.trim()) return "请输入匹配条件";
  if (!isSupportedRegexSubset(pattern)) {
    return "正则表达式包含不受支持的语法（例如 \\Q...\\E 或内联 x 标志）";
  }
  if (new TextEncoder().encode(pattern).length > MAX_REGEX_LENGTH) {
    return `正则表达式不能超过 ${MAX_REGEX_LENGTH} 个 UTF-8 字节`;
  }
  try {
    const regex = RE2JS.compile(pattern, RE2JS.CASE_INSENSITIVE);
    if (regex.programSize() > MAX_REGEX_PROGRAM_SIZE) {
      return `正则表达式过于复杂（程序大小 ${regex.programSize()}，上限 ${MAX_REGEX_PROGRAM_SIZE}）`;
    }
    return null;
  } catch (err) {
    return `正则表达式无效或不受支持：${err instanceof Error ? err.message : String(err)}`;
  }
}

export function findRegexSpans(
  regex: SafeRegex,
  text: string,
  start = 0,
  limit = MAX_MATCHES_PER_SCAN
): RegexSpan[] {
  const spans: RegexSpan[] = [];
  let matcher: Matcher;
  try {
    matcher = regex.matcher(text);
  } catch {
    return spans;
  }

  let from = Math.max(0, start);
  while (spans.length < limit && from <= text.length) {
    if (!matcher.find(from)) break;
    const matchStart = matcher.start();
    const matchEnd = matcher.end();
    if (matchStart < 0 || matchEnd < matchStart) break;
    spans.push({ start: matchStart, end: matchEnd });
    // RE2JS does not expose a global lastIndex. Advance manually so zero-width
    // matches cannot stall the scan.
    from = matchEnd > matchStart ? matchEnd : matchStart + 1;
  }
  return spans;
}

export function findRegexSpan(
  regex: SafeRegex,
  text: string,
  start: number,
  predicate: RegexSpanPredicate
): RegexSpan | null {
  let matcher: Matcher;
  try {
    matcher = regex.matcher(text);
  } catch {
    return null;
  }

  let from = Math.max(0, start);
  while (from <= text.length) {
    if (!matcher.find(from)) break;
    const span = { start: matcher.start(), end: matcher.end() };
    if (span.start < 0 || span.end < span.start) break;
    if (predicate(span)) return span;
    from = span.end > span.start ? span.end : span.start + 1;
  }
  return null;
}

export function testSafeRegex(regex: SafeRegex, text: string): boolean {
  try {
    return regex.test(text);
  } catch {
    return false;
  }
}

export function quoteSafeRegex(literal: string): string {
  return RE2JS.quote(literal);
}

function isSupportedRegexSubset(pattern: string): boolean {
  if (pattern.includes("\\Q") || pattern.includes("\\E")) return false;
  for (let i = 0; i < pattern.length - 2; i++) {
    if (pattern[i] !== "(" || pattern[i + 1] !== "?") continue;
    const flag = pattern[i + 2];
    if ("imsUx-".includes(flag)) return false;
  }
  return true;
}
