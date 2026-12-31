import { RE2JS, type Matcher } from "re2js";

const MAX_REGEX_LENGTH = 4096;
const MAX_REGEX_PROGRAM_SIZE = 20_000;
const MAX_REGEX_REPEAT = 128;
const MAX_REGEX_REPEAT_BUDGET = 128;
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
    return "正则表达式包含不受支持的语法（例如八进制/反向引用、\\p 属性、\\Q...\\E、\\B{...}、字符类集合运算或超大重复次数）";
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
  const chars = Array.from(pattern);
  let inClass = false;
  let classHasContent = false;
  let classAfterCaret = false;
  let repeatBudget = 0;

  for (let i = 0; i < chars.length; i++) {
    const char = chars[i];
    if (char === "\\") {
      const escaped = chars[i + 1];
      if (!escaped) return false;
      // RE2JS accepts octal escapes and ICU word-boundary extensions, while
      // Rust regex does not. Unicode properties also exceed the backend's
      // bounded compiled-program size for otherwise valid patterns.
      if (/[0-9]/.test(escaped)) return false;
      if ("QEpP".includes(escaped)) return false;
      if ((escaped === "b" || escaped === "B") && chars[i + 2] === "{") {
        return false;
      }
      if (inClass) {
        classHasContent = true;
        classAfterCaret = false;
      }
      i += 1;
      continue;
    }

    if (inClass) {
      if (!classHasContent && !classAfterCaret && char === "^") {
        classAfterCaret = true;
        continue;
      }
      if (char === "]" && classHasContent) {
        inClass = false;
        classHasContent = false;
        classAfterCaret = false;
        continue;
      }
      if (char === "[") return false;
      const next = chars[i + 1];
      if (
        (char === "&" && next === "&") ||
        (char === "-" && next === "-") ||
        (char === "~" && next === "~")
      ) {
        return false;
      }
      classHasContent = true;
      classAfterCaret = false;
      continue;
    }

    if (char === "[") {
      inClass = true;
      classHasContent = false;
      classAfterCaret = false;
      continue;
    }
    if (char === "{") {
      let cursor = i + 1;
      const minStart = cursor;
      while (cursor < chars.length && /[0-9]/.test(chars[cursor])) cursor += 1;
      if (cursor > minStart) {
        const min = Number(chars.slice(minStart, cursor).join(""));
        let max = min;
        let hasMax = false;
        if (chars[cursor] === ",") {
          const maxStart = ++cursor;
          while (cursor < chars.length && /[0-9]/.test(chars[cursor])) cursor += 1;
          if (cursor > maxStart) {
            max = Number(chars.slice(maxStart, cursor).join(""));
            hasMax = true;
          }
        }
        if (chars[cursor] === "}") {
          if (min > MAX_REGEX_REPEAT || (hasMax && max > MAX_REGEX_REPEAT)) {
            return false;
          }
          repeatBudget += hasMax ? max : min;
          if (repeatBudget > MAX_REGEX_REPEAT_BUDGET) return false;
        }
      }
    }
    if (char === "(" && chars[i + 1] === "?") {
      const flag = chars[i + 2];
      if (flag && "imsUx-".includes(flag)) return false;
    }
  }
  return true;
}
