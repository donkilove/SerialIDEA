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
