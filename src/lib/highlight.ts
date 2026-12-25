import type { HighlightColor, HighlightRule } from "../types/serial";

export const DEFAULT_HIGHLIGHT_RULES: HighlightRule[] = [
  {
    id: "hl-error",
    pattern: "\\b(ERROR|FAIL|FAILED|FATAL|ERR)\\b",
    isRegex: true,
    color: "red",
    enabled: true,
  },
  {
    id: "hl-warn",
    pattern: "\\b(WARN|WARNING|TIMEOUT)\\b",
    isRegex: true,
    color: "amber",
    enabled: true,
  },
  {
    id: "hl-ok",
    pattern: "\\b(OK|PASS|SUCCESS|READY)\\b",
    isRegex: true,
    color: "green",
    enabled: true,
  },
];

export const HIGHLIGHT_STYLES: Record<
  HighlightColor,
  { badge: string; dot: string; rowBorder: string; label: string }
> = {
  red: {
    badge: "bg-[#54252d] text-[#ff9aa4] rounded-[3px] px-1 font-semibold",
    dot: "bg-[#ff707e]",
    rowBorder: "border-l-2 border-l-[#ff707e]/75",
    label: "红",
  },
  amber: {
    badge: "bg-[#4f3b1f] text-[#ffd089] rounded-[3px] px-1 font-semibold",
    dot: "bg-[#f5b971]",
    rowBorder: "border-l-2 border-l-[#f5b971]/75",
    label: "黄",
  },
  green: {
    badge: "bg-[#1e442f] text-[#7ef0ab] rounded-[3px] px-1 font-semibold",
    dot: "bg-[#5cd68d]",
    rowBorder: "border-l-2 border-l-[#5cd68d]/75",
    label: "绿",
  },
  blue: {
    badge: "bg-[#233d6b] text-[#96cbff] rounded-[3px] px-1 font-semibold",
    dot: "bg-[#6b9bfa]",
    rowBorder: "border-l-2 border-l-[#6b9bfa]/75",
    label: "蓝",
  },
  purple: {
    badge: "bg-[#3f2c59] text-[#d5b3ff] rounded-[3px] px-1 font-semibold",
    dot: "bg-[#c084fc]",
    rowBorder: "border-l-2 border-l-[#c084fc]/75",
    label: "紫",
  },
};

export interface CompiledHighlightRule {
  id: string;
  color: HighlightColor;
  regex: RegExp;
}

function escapeRegex(literal: string): string {
  return literal.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

export function compileHighlightRules(
  rules: HighlightRule[]
): CompiledHighlightRule[] {
  const out: CompiledHighlightRule[] = [];
  for (const rule of rules) {
    if (!rule.enabled || !rule.pattern.trim()) continue;
    try {
      const source = rule.isRegex ? rule.pattern : escapeRegex(rule.pattern);
      const regex = new RegExp(source, "gi");
      out.push({ id: rule.id, color: rule.color, regex });
    } catch {
      // Ignore malformed user regex gracefully
    }
  }
  return out;
}

export function validateHighlightPattern(
  pattern: string,
  isRegex: boolean
): string | null {
  if (!pattern.trim()) return "请输入关键字或正则表达式";
  if (!isRegex) return null;
  try {
    new RegExp(pattern, "gi");
    return null;
  } catch (err) {
    return `正则表达式无效：${err instanceof Error ? err.message : String(err)}`;
  }
}

export interface HighlightSegment {
  text: string;
  color: HighlightColor | null;
}

export function splitHighlightedText(
  text: string,
  compiled: CompiledHighlightRule[]
): { segments: HighlightSegment[]; primaryColor: HighlightColor | null } {
  if (compiled.length === 0 || text.length === 0) {
    return { segments: [{ text, color: null }], primaryColor: null };
  }

  interface MatchSpan {
    start: number;
    end: number;
    color: HighlightColor;
    priority: number;
  }

  const spans: MatchSpan[] = [];
  let primaryColor: HighlightColor | null = null;

  for (let p = 0; p < compiled.length; p++) {
    const rule = compiled[p];
    rule.regex.lastIndex = 0;
    let m: RegExpExecArray | null;
    let guard = 0;
    while ((m = rule.regex.exec(text)) !== null && guard < 64) {
      guard++;
      const matched = m[0];
      if (matched.length === 0) {
        rule.regex.lastIndex++;
        continue;
      }
      if (primaryColor === null) primaryColor = rule.color;
      spans.push({
        start: m.index,
        end: m.index + matched.length,
        color: rule.color,
        priority: p,
      });
    }
  }

  if (spans.length === 0) {
    return { segments: [{ text, color: null }], primaryColor: null };
  }

  spans.sort((a, b) => a.start - b.start || a.priority - b.priority);

  const segments: HighlightSegment[] = [];
  let cursor = 0;
  for (const span of spans) {
    if (span.start < cursor) continue;
    if (span.start > cursor) {
      segments.push({ text: text.slice(cursor, span.start), color: null });
    }
    segments.push({ text: text.slice(span.start, span.end), color: span.color });
    cursor = span.end;
  }
  if (cursor < text.length) {
    segments.push({ text: text.slice(cursor), color: null });
  }

  return { segments, primaryColor };
}
