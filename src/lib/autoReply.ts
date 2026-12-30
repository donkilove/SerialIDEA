import { decodeBytes, formatPacketText } from "./format";
import { compileSafeRegex, testSafeRegex, validateSafeRegex } from "./safeRegex";
import type { AutoReplyRule, MatchMode, Packet, TextEncoding } from "../types/serial";

export const DEFAULT_AUTO_REPLY_RULES: AutoReplyRule[] = [
  {
    id: "ar-at-ok",
    name: "AT 握手回复 OK",
    enabled: true,
    matchMode: "text",
    matchPattern: "AT",
    replyPayload: "OK",
    replyMode: "T",
    replyChecksum: "N",
    replyEnding: 1,
    delayMs: 10,
  },
  {
    id: "ar-modbus-03",
    name: "Modbus 03 模拟从站回复",
    enabled: false,
    matchMode: "hex",
    matchPattern: "01 03",
    replyPayload: "01 03 02 00 64",
    replyMode: "H",
    replyChecksum: "C",
    replyEnding: 0,
    delayMs: 15,
  },
];

function normalizeHex(input: string): string | null {
  const cleaned = input.replace(/\s+/g, "").toUpperCase();
  if (cleaned.length === 0 || cleaned.length % 2 !== 0 || !/^[0-9A-F]+$/.test(cleaned)) {
    return null;
  }
  return cleaned;
}

export function validateMatchPattern(mode: MatchMode, pattern: string): string | null {
  if (!pattern.trim()) return "请输入匹配条件";
  if (mode === "hex" && normalizeHex(pattern) === null) {
    return "HEX 匹配需成对十六进制字符，例如 01 03";
  }
  if (mode === "regex") {
    const regexError = validateSafeRegex(pattern);
    if (regexError) return regexError.replace("正则表达式", "正则");
  }
  return null;
}

export function packetMatchesPattern(
  packet: Packet,
  mode: MatchMode,
  pattern: string,
  encoding: TextEncoding
): boolean {
  if (!pattern.trim()) return false;
  if (mode === "hex") {
    const needle = normalizeHex(pattern);
    if (!needle) return false;
    const hay = formatPacketText(packet.bytes, "H").replace(/\s+/g, "");
    return hay.includes(needle);
  }
  const decoded = decodeBytes(packet.bytes, encoding);
  if (mode === "regex") {
    const regex = compileSafeRegex(pattern);
    return regex ? testSafeRegex(regex, decoded) : false;
  }
  return decoded.includes(pattern);
}

export function matchAutoReplyRules(
  packet: Packet,
  rules: AutoReplyRule[],
  encoding: TextEncoding
): AutoReplyRule[] {
  return rules.filter(
    (rule) =>
      rule.enabled &&
      packetMatchesPattern(packet, rule.matchMode, rule.matchPattern, encoding)
  );
}
