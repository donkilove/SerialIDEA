import { describe, expect, it } from "vitest";
import type { AutoReplyRule, Packet } from "../types/serial";
import {
  matchAutoReplyRules,
  packetMatchesPattern,
  validateMatchPattern,
} from "./autoReply";

const packet: Packet = {
  id: 1,
  time: "12:00:00.000",
  tx: false,
  bytes: Array.from(new TextEncoder().encode("AT+READY")),
};

describe("auto-reply matching", () => {
  it("validates HEX and regex patterns", () => {
    expect(validateMatchPattern("hex", "01 03")).toBeNull();
    expect(validateMatchPattern("hex", "013")).toContain("成对");
    expect(validateMatchPattern("regex", "(")).toContain("正则无效");
    expect(validateMatchPattern("regex", "(?=OK)")).toContain("不受支持");
  });

  it("matches text, HEX and case-insensitive regex", () => {
    expect(packetMatchesPattern(packet, "text", "AT+", "utf-8")).toBe(true);
    expect(packetMatchesPattern(packet, "hex", "41 54", "utf-8")).toBe(true);
    expect(packetMatchesPattern(packet, "regex", "at\\+ready$", "utf-8")).toBe(true);
    expect(packetMatchesPattern(packet, "text", "missing", "utf-8")).toBe(false);
  });

  it("returns only enabled matching rules", () => {
    const rules: AutoReplyRule[] = [
      {
        id: "enabled",
        name: "enabled",
        enabled: true,
        matchMode: "text",
        matchPattern: "READY",
        replyPayload: "OK",
        replyMode: "T",
        replyChecksum: "N",
        replyEnding: 0,
        delayMs: 0,
      },
      {
        id: "disabled",
        name: "disabled",
        enabled: false,
        matchMode: "text",
        matchPattern: "AT",
        replyPayload: "OK",
        replyMode: "T",
        replyChecksum: "N",
        replyEnding: 0,
        delayMs: 0,
      },
    ];

    expect(matchAutoReplyRules(packet, rules, "utf-8").map((rule) => rule.id)).toEqual([
      "enabled",
    ]);
  });
});
